//! Server Unix domain socket macOS, padanan `pipa.rs` Windows: banyak klien
//! sekaligus, satu baris JSON per pesan (lihat `phoron_inti::protokol` dan
//! `daemon/PROTOKOL.md`). Framing, tenggat halo, batas tulis, dan logika
//! perintah dipakai bersama lewat `layan.rs`, jadi di kabel perilakunya sama.
//!
//! Alamatnya `phoron_inti::protokol::alamat_daemon()` (bawaan
//! `<akar>/tmp/phorond<akhiran>.sock`). Socket dibuat SESUDAH daemon memegang
//! kunci instans tunggal (`unix::ambil_kunci`); karena itu socket lama yang
//! masih ada di jalur itu pasti basi (daemon sebelumnya mati paksa) dan aman
//! dihapus.
//!
//! Tiap klien dilayani dua utas seperti di Windows: pembaca dan penulis. Di
//! socket unix baca dan tulis dari dua utas pada deskriptor yang sama memang
//! berjalan bersamaan, jadi tidak perlu padanan OVERLAPPED.
//!
//! Keamanan (padanan DACL `keamanan.rs`):
//! - berkas socket di-chmod 0600 tepat sesudah bind. Sengaja tanpa `umask`:
//!   umask berlaku untuk seluruh proses dan akan ikut mengubah izin berkas
//!   yang sedang ditulis utas lain (log, config).
//! - setiap sambungan diperiksa `getpeereid`: hanya uid yang sama dengan
//!   daemon, atau root, yang dilayani. Ini penjaga yang sesungguhnya; chmod
//!   hanya lapisan kedua (dan menutup celah sempit antara bind dan chmod).
//!
//! SIGPIPE: runtime Rust sudah mengabaikan SIGPIPE sebelum `main`, dan tiap
//! sambungan di macOS diberi `SO_NOSIGPIPE`. Menulis ke klien yang sudah
//! menutup sambungan jadi galat `EPIPE` biasa, bukan proses mati.

use crate::layan::{Arah, KeadaanKlien, Pemotong, BATAS_HALO, BATAS_TULIS};
use crate::pelaksana::{aman, Pelaksana};
use crate::penyiar::{Keluaran, Penyiar, PANJANG_ANTREAN};
use crate::siklus::Alasan;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Izin berkas socket: hanya pemilik yang boleh menyambung.
pub(crate) const MODE_SOKET: u32 = 0o600;

/// Satu sambungan klien milik server.
pub(crate) struct Pipa {
    s: UnixStream,
    penulis_selesai: Mutex<bool>,
    cv: Condvar,
}

impl Pipa {
    fn baru(s: UnixStream) -> Pipa {
        Pipa { s, penulis_selesai: Mutex::new(false), cv: Condvar::new() }
    }

    /// Putuskan klien dari utas mana pun: `read` yang menunggu di utas
    /// pembaca kembali 0 dan `write` di utas penulis gagal, jadi keduanya
    /// berhenti sendiri. Data yang sudah terkirim tetap bisa dibaca klien.
    pub(crate) fn putus(&self) {
        let _ = self.s.shutdown(Shutdown::Both);
    }

    fn tandai_penulis_selesai(&self) {
        *self.penulis_selesai.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.cv.notify_all();
    }

    /// Tunggu utas penulis selesai sampai `sampai`. `true` bila selesai.
    pub(crate) fn tunggu_penulis(&self, sampai: Instant) -> bool {
        let mut selesai = self.penulis_selesai.lock().unwrap_or_else(|e| e.into_inner());
        while !*selesai {
            let sisa = sampai.saturating_duration_since(Instant::now());
            if sisa.is_zero() {
                return false;
            }
            selesai = self.cv.wait_timeout(selesai, sisa).unwrap_or_else(|e| e.into_inner()).0;
        }
        true
    }
}

// Tanpa Drop eksplisit: UnixStream menutup deskriptornya sendiri. Berbeda
// dengan DisconnectNamedPipe, close() tidak membuang data yang sudah berada
// di penyangga klien, jadi `protokol_beda` atau `pamit` terakhir tetap
// terbaca sebelum klien melihat EOF.

/// Mulai server. Socket dibuat di utas pemanggil supaya kegagalan (jalur
/// terlalu panjang, folder tak bisa ditulis) langsung terlapor; menerima
/// sambungan berjalan di utas latar sampai proses keluar.
///
/// Syarat: pemanggil sudah memegang kunci instans tunggal.
pub fn mulai(jalur: &Path, pelaksana: Arc<dyn Pelaksana>, penyiar: Penyiar) -> io::Result<()> {
    let pendengar = buka(jalur)?;
    std::thread::Builder::new()
        .name("pipa-terima".into())
        .spawn(move || {
            if aman(|| terima_terus(pendengar, pelaksana, penyiar)).is_none() {
                // Tanpa utas ini tidak ada UI yang bisa menyambung lagi.
                crate::baki::minta_keluar_karena(Alasan::Panik);
            }
        })?;
    Ok(())
}

/// Hapus socket basi, bind, lalu chmod 0600. Berkas di jalur itu yang BUKAN
/// socket tidak disentuh: itu bukan milik daemon, dan bind gagal dengan pesan
/// yang jelas.
pub(crate) fn buka(jalur: &Path) -> io::Result<UnixListener> {
    if let Some(d) = jalur.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d)?;
    }
    match std::fs::symlink_metadata(jalur) {
        Ok(m) if m.file_type().is_socket() => std::fs::remove_file(jalur)?,
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} sudah ada dan bukan socket", jalur.display()),
            ))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    // Jalur lebih dari 103 byte (batas sun_path macOS) ditolak bind dengan
    // InvalidInput; akar Phoron sengaja pendek (`~/Phoron`), atau pakai
    // PHORON_PIPE untuk jalur lain.
    let pendengar = UnixListener::bind(jalur)?;
    if let Err(e) = std::fs::set_permissions(jalur, std::fs::Permissions::from_mode(MODE_SOKET)) {
        drop(pendengar);
        let _ = std::fs::remove_file(jalur);
        return Err(e);
    }
    Ok(pendengar)
}

/// Uid pengguna di ujung lain sambungan.
pub(crate) fn uid_lawan(s: &UnixStream) -> Option<u32> {
    let fd = s.as_raw_fd();
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        let (mut uid, mut gid): (libc::uid_t, libc::gid_t) = (0, 0);
        // SAFETY: fd sah selama `s` hidup; kedua pointer menunjuk variabel lokal.
        if unsafe { libc::getpeereid(fd, &mut uid, &mut gid) } == 0 {
            return Some(uid);
        }
        None
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // Linux tidak ditargetkan, tapi jangan sampai tidak terkompilasi.
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut n = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: penyangga sebesar ucred, panjangnya diberikan.
        let r = unsafe {
            libc::getsockopt(fd, libc::SOL_SOCKET, libc::SO_PEERCRED, &mut cred as *mut _ as *mut libc::c_void, &mut n)
        };
        if r == 0 { Some(cred.uid) } else { None }
    }
}

/// Uid yang boleh dilayani daemon ber-uid `sendiri`: pengguna yang sama, atau
/// root (alat administrasi). Pengguna lain di Mac yang sama ditolak.
pub(crate) fn uid_diizinkan(uid: u32, sendiri: u32) -> bool {
    uid == sendiri || uid == 0
}

/// Setelan per sambungan: tanpa SIGPIPE dan batas waktu tulis.
fn siapkan(s: &UnixStream) -> io::Result<()> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        let satu: libc::c_int = 1;
        // SAFETY: opsi bertipe int, pointer ke variabel lokal.
        let r = unsafe {
            libc::setsockopt(
                s.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_NOSIGPIPE,
                &satu as *const libc::c_int as *const libc::c_void,
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    // Padanan BATAS_TULIS per WriteFile di Windows: satu write() yang tidak
    // maju selama ini gagal dengan WouldBlock.
    s.set_write_timeout(Some(BATAS_TULIS))
}

fn terima_terus(pendengar: UnixListener, pelaksana: Arc<dyn Pelaksana>, penyiar: Penyiar) {
    static NOMOR: AtomicU64 = AtomicU64::new(1);
    // SAFETY: tanpa argumen, tidak pernah gagal.
    let sendiri = unsafe { libc::geteuid() };
    loop {
        let s = match pendengar.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                // Mis. deskriptor habis (EMFILE). Coba lagi pelan, seperti
                // pembuatan instans pipe yang gagal di Windows.
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
        };
        match uid_lawan(&s) {
            Some(uid) if uid_diizinkan(uid, sendiri) => {}
            // Ditutup tanpa jawaban apa pun.
            _ => continue,
        }
        if siapkan(&s).is_err() {
            continue;
        }
        let id = NOMOR.fetch_add(1, Ordering::Relaxed);
        layani(id, Arc::new(Pipa::baru(s)), pelaksana.clone(), penyiar.clone());
    }
}

fn layani(id: u64, pipa: Arc<Pipa>, pelaksana: Arc<dyn Pelaksana>, penyiar: Penyiar) {
    let (tx, rx) = sync_channel::<Keluaran>(PANJANG_ANTREAN);
    let p_tulis = pipa.clone();
    let ok_tulis = std::thread::Builder::new()
        .name(format!("pipa-tulis-{id}"))
        .stack_size(64 * 1024)
        .spawn(move || {
            let p = p_tulis.clone();
            if aman(|| utas_penulis(p_tulis, rx)).is_none() {
                p.putus();
                p.tandai_penulis_selesai();
            }
        });
    if ok_tulis.is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name(format!("pipa-baca-{id}"))
        .spawn(move || {
            if aman(|| utas_pembaca(id, &pipa, &tx, &*pelaksana, &penyiar)).is_none() {
                pipa.putus();
            }
            penyiar.lepas(id);
            // Penulis menuntaskan sisa antrean lalu berhenti saat semua
            // pengirim (tx di sini dan di Penyiar) sudah dilepas.
        });
}

fn utas_penulis(pipa: Arc<Pipa>, rx: Receiver<Keluaran>) {
    while let Ok(k) = rx.recv() {
        let teks = match k {
            Keluaran::Baris(t) => t,
            Keluaran::Akhir => break,
        };
        // write_all mengulang sendiri untuk EINTR dan tulisan sebagian; tiap
        // write() dibatasi BATAS_TULIS lewat SO_SNDTIMEO.
        if (&pipa.s).write_all(teks.as_bytes()).is_err() {
            pipa.putus();
            break;
        }
    }
    pipa.tandai_penulis_selesai();
}

fn utas_pembaca(id: u64, pipa: &Arc<Pipa>, tx: &SyncSender<Keluaran>, pelaksana: &dyn Pelaksana, penyiar: &Penyiar) {
    let mut keadaan = KeadaanKlien { id, sudah_halo: false };
    let mut pemotong = Pemotong::baru();
    let mut potong = vec![0u8; 16 * 1024];
    let tenggat_halo = Instant::now() + BATAS_HALO;
    let mut tanpa_batas = false;
    loop {
        // Sebelum halo setiap baca dibatasi sisa tenggat; sesudahnya tanpa
        // batas (UI boleh diam berjam-jam sambil menunggu kabar).
        if !keadaan.sudah_halo {
            let sisa = tenggat_halo.saturating_duration_since(Instant::now());
            if sisa.is_zero() || pipa.s.set_read_timeout(Some(sisa)).is_err() {
                return;
            }
        } else if !tanpa_batas {
            if pipa.s.set_read_timeout(None).is_err() {
                return;
            }
            tanpa_batas = true;
        }
        let n = match (&pipa.s).read(&mut potong) {
            Ok(0) => return,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            // WouldBlock/TimedOut = tenggat halo lewat; sisanya sambungan rusak.
            Err(_) => return,
        };
        if let Arah::Putus = pemotong.masukkan(&potong[..n], &mut keadaan, tx, pelaksana, penyiar, pipa) {
            return;
        }
    }
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn hanya_uid_sendiri_dan_root() {
        assert!(uid_diizinkan(501, 501));
        assert!(uid_diizinkan(0, 501));
        assert!(!uid_diizinkan(502, 501));
    }

    #[test]
    fn socket_0600_dan_basi_diganti() {
        let d = std::env::temp_dir().join(format!("phs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let j = d.join("a.sock");
        // Socket basi: bind lalu tutup meninggalkan berkasnya.
        drop(UnixListener::bind({
            std::fs::create_dir_all(&d).unwrap();
            &j
        })
        .unwrap());
        assert!(j.exists());
        let l = buka(&j).expect("socket basi harus diganti");
        let mode = std::fs::metadata(&j).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, MODE_SOKET);
        let s = UnixStream::connect(&j).unwrap();
        let (dari_server, _) = l.accept().unwrap();
        // SAFETY: tanpa argumen.
        assert_eq!(uid_lawan(&dari_server), Some(unsafe { libc::geteuid() }));
        drop((s, dari_server, l));

        // Berkas biasa di jalur socket tidak dihapus.
        let biasa = d.join("b.sock");
        std::fs::write(&biasa, "bukan socket").unwrap();
        assert!(buka(&biasa).is_err());
        assert_eq!(std::fs::read_to_string(&biasa).unwrap(), "bukan socket");
        let _ = std::fs::remove_dir_all(&d);
    }
}

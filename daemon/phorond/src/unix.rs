//! Siklus hidup daemon macOS: instans tunggal, sinyal keluar, utas utama, dan
//! jalur keluar tunggal. Padanan `baki.rs` + mutex/event di `main.rs`
//! Windows, TANPA ikon baki: menu bar milik UI (`Phoron.app`), daemon macOS
//! tidak punya GUI (lihat daemon/MAC.md).
//!
//! Di `main.rs` modul ini dipasang dengan nama `baki`, supaya modul bersama
//! (`layan`, `soket_unix`, `pelaksana`) memanggil `crate::baki::minta_keluar`
//! yang sama di kedua OS.
//!
//! Utas utama menunggu pada self-pipe. Yang menulis ke sana:
//! - penangan SIGTERM/SIGINT/SIGHUP (launchd, `kill`, Ctrl+C, terminal
//!   ditutup). Penangan hanya memanggil write(2), yang aman di dalam sinyal;
//! - `minta_keluar` dari utas lain (perintah `keluar`, panik utas penerima);
//! - kait uji `uji:panik-utama`.
//!
//! Sengaja bukan `sigwait` dengan sinyal yang diblok: mask sinyal hanya
//! menurun ke utas yang dibuat SESUDAH diblok, sedangkan pustaka sistem
//! (libdispatch dari Security.framework) bisa membuat utas sendiri; sinyal
//! yang jatuh ke utas tanpa blok akan mematikan proses tanpa jalur rapi.

use crate::pelaksana::{aman, Pelaksana};
use crate::penyiar::Penyiar;
use crate::siklus::{self, Alasan};
use phoron_inti::protokol::Kabar;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Batas tunggu klien menerima `Kabar::Pamit` sebelum proses keluar.
const BATAS_PAMIT: Duration = Duration::from_secs(2);

/// Batas `--tunggu-pid`, sama dengan `admin::BATAS_TUNGGU_PID` Windows.
pub const BATAS_TUNGGU_PID: Duration = Duration::from_secs(phoron_inti::engine::BATAS_TUTUP.as_secs() + 60);

/// Isi byte di self-pipe.
const BYTE_KELUAR: u8 = b'k';
const BYTE_UJI_PANIK: u8 = b'p';

/// Yang dibutuhkan utas utama dari bagian lain daemon.
pub struct Bersama {
    pub pelaksana: Arc<dyn Pelaksana>,
    pub penyiar: Penyiar,
    /// Jalur socket; dihapus di akhir jalur keluar rapi.
    pub soket: PathBuf,
    /// Daemon uji (berakhiran): kait uji aktif.
    pub uji: bool,
}

static BERSAMA: OnceLock<Bersama> = OnceLock::new();
static KUNCI: OnceLock<File> = OnceLock::new();
static KELUAR_DIMINTA: AtomicBool = AtomicBool::new(false);
static SEDANG_KELUAR: AtomicBool = AtomicBool::new(false);
static PIPA_BACA: AtomicI32 = AtomicI32::new(-1);
static PIPA_TULIS: AtomicI32 = AtomicI32::new(-1);

// ------------------------------------------------------- permintaan keluar

/// Minta daemon keluar lewat jalur rapi. Aman dipanggil dari utas mana pun,
/// juga sebelum utas utama mulai menunggu (permintaannya diingat). Gerbang
/// keluar langsung ditutup: perintah baru tidak sampai lagi ke Pelaksana.
pub fn minta_keluar() {
    minta_keluar_karena(Alasan::Biasa);
}

pub fn minta_keluar_karena(alasan: Alasan) {
    siklus::tutup_gerbang(alasan);
    KELUAR_DIMINTA.store(true, Ordering::SeqCst);
    bangunkan(BYTE_KELUAR);
}

/// Hanya uji (`PelaksanaUji`): minta utas utama panik.
pub fn uji_panik_utama() {
    bangunkan(BYTE_UJI_PANIK);
}

/// Dipakai `main` sesudah panik di utas utama: tempuh jalur keluar rapi bila
/// utas utama sudah berjalan, lalu keluar dengan `KELUAR_PANIK`.
pub fn keluar_sesudah_panik() -> ! {
    siklus::tutup_gerbang(Alasan::Panik);
    if BERSAMA.get().is_some() {
        keluar_rapi();
    }
    std::process::exit(siklus::KELUAR_PANIK);
}

/// Tulis satu byte ke self-pipe. Hanya write(2): dipanggil juga dari dalam
/// penangan sinyal. Pipe penuh (EAGAIN) berarti sudah ada byte yang menunggu.
fn bangunkan(b: u8) {
    let fd = PIPA_TULIS.load(Ordering::SeqCst);
    if fd >= 0 {
        // SAFETY: fd milik proses ini dan tidak pernah ditutup; 1 byte dari
        // variabel lokal.
        unsafe { libc::write(fd, &b as *const u8 as *const libc::c_void, 1) };
    }
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
fn errno_ptr() -> *mut libc::c_int {
    // SAFETY: mengembalikan pointer errno utas ini.
    unsafe { libc::__error() }
}

#[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
fn errno_ptr() -> *mut libc::c_int {
    // SAFETY: mengembalikan pointer errno utas ini.
    unsafe { libc::__errno_location() }
}

extern "C" fn penangan_sinyal(_sinyal: libc::c_int) {
    // errno dikembalikan seperti semula: penangan bisa memotong utas mana pun
    // tepat di antara syscall dan pemeriksaan errno-nya.
    let p = errno_ptr();
    // SAFETY: pointer errno utas ini selalu sah.
    let simpan = unsafe { *p };
    bangunkan(BYTE_KELUAR);
    unsafe { *p = simpan };
}

/// Buat self-pipe dan pasang penangan SIGTERM, SIGINT, dan SIGHUP. Dipanggil
/// sekali, sedini mungkin sesudah kunci instans didapat: SIGTERM selama
/// Engine masih memuat tetap berakhir di jalur rapi begitu utas utama siap.
pub fn pasang_sinyal() -> io::Result<()> {
    let mut fds = [-1 as libc::c_int; 2];
    // SAFETY: array dua int.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    for fd in fds {
        // FD_CLOEXEC: httpd/mysqld/node yang dilahirkan tidak ikut memegangnya.
        // SAFETY: fd baru dari pipe().
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    // Ujung tulis tidak boleh memblokir penangan sinyal.
    // SAFETY: fd baru dari pipe().
    unsafe {
        let f = libc::fcntl(fds[1], libc::F_GETFL);
        libc::fcntl(fds[1], libc::F_SETFL, f | libc::O_NONBLOCK);
    }
    PIPA_BACA.store(fds[0], Ordering::SeqCst);
    PIPA_TULIS.store(fds[1], Ordering::SeqCst);
    for sinyal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: struktur sigaction diisi lengkap; penangan hanya write(2).
        let r = unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = penangan_sinyal as extern "C" fn(libc::c_int) as libc::sighandler_t;
            sa.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut sa.sa_mask);
            libc::sigaction(sinyal, &sa, std::ptr::null_mut())
        };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

// ------------------------------------------------------- instans tunggal

/// Berkas kunci instans tunggal di samping socket: `phorond<akhiran>.sock`
/// -> `phorond<akhiran>.lock`.
pub fn jalur_kunci(soket: &Path) -> PathBuf {
    let k = soket.with_extension("lock");
    if k == soket { soket.with_extension("lock.kunci") } else { k }
}

/// Ambil kunci instans tunggal (`flock` eksklusif, tanpa menunggu).
/// `Ok(false)` = daemon lain sudah memegangnya.
///
/// Kunci melekat pada deskriptor yang dibuka di sini, dibuka O_CLOEXEC oleh
/// std, jadi anak yang dilahirkan tidak ikut memegangnya; kernel melepasnya
/// sendiri saat proses berakhir, juga bila mati paksa (padanan mutex
/// bernama). PID daemon ditulis ke dalamnya untuk `kill -TERM $(cat ...)`.
pub fn ambil_kunci(jalur: &Path) -> io::Result<bool> {
    use std::io::{Seek, Write};
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;

    if let Some(d) = jalur.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(jalur)?;
    loop {
        // SAFETY: fd sah selama `f` hidup.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            break;
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::EWOULDBLOCK) => return Ok(false),
            _ => return Err(e),
        }
    }
    // Isi PID hanya ditulis pemegang kunci. Gagal menulis tidak membatalkan
    // kunci: isinya cuma kemudahan.
    let _ = f.set_len(0).and_then(|_| f.rewind()).and_then(|_| writeln!(f, "{}", std::process::id()));
    let _ = KUNCI.set(f);
    Ok(true)
}

/// Tunggu proses `pid` berakhir paling lama `batas` (`--tunggu-pid`). `true`
/// bila sudah berakhir.
pub fn tunggu_pid(pid: u32, batas: Duration) -> bool {
    let sampai = Instant::now() + batas;
    while phoron_inti::process_job::masih_hidup(pid) {
        if Instant::now() >= sampai {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

// ------------------------------------------------------- utas utama

fn bersama() -> &'static Bersama {
    BERSAMA.get().expect("unix::jalankan belum dipanggil")
}

/// Jalur keluar tunggal: perintah `keluar`, SIGTERM/SIGINT/SIGHUP, dan panik
/// di utas utama berakhir di sini. Tidak kembali, KECUALI bila jalur keluar
/// sudah berjalan (panik di dalam jalur ini sendiri); pemanggilnya lalu
/// mengakhiri proses dengan `KELUAR_PANIK`.
fn keluar_rapi() {
    if SEDANG_KELUAR.swap(true, Ordering::SeqCst) {
        return;
    }
    siklus::tutup_gerbang(Alasan::Biasa);
    let b = bersama();
    if aman(|| b.pelaksana.sebelum_keluar()).is_none() {
        siklus::tutup_gerbang(Alasan::Panik);
    }
    // macOS tidak mematikan anak saat induknya berakhir (tidak ada padanan
    // Job Object KILL_ON_JOB_CLOSE): grup proses yang masih tercatat di job
    // daemon dimatikan di sini.
    if aman(phoron_inti::process_job::tutup_job_daemon).is_none() {
        siklus::tutup_gerbang(Alasan::Panik);
    }
    if !siklus::tanpa_pamit() {
        b.penyiar.siar(&Kabar::Pamit(siklus::alasan_pamit()));
    }
    b.penyiar.tutup_semua(BATAS_PAMIT);
    // Kunci masih dipegang sampai proses berakhir, jadi tidak ada daemon lain
    // yang sempat memakai jalur ini.
    let _ = std::fs::remove_file(&b.soket);
    std::process::exit(siklus::kode_keluar());
}

/// Jalankan utas utama sampai daemon keluar. Padanan `baki::jalankan`
/// Windows tanpa ikon dan loop pesan.
pub fn jalankan(b: Bersama) -> ! {
    if BERSAMA.set(b).is_err() {
        panic!("unix::jalankan dipanggil dua kali");
    }
    let fd = PIPA_BACA.load(Ordering::SeqCst);
    loop {
        if KELUAR_DIMINTA.load(Ordering::SeqCst) {
            keluar_rapi();
        }
        if fd < 0 {
            // Tanpa self-pipe (pasang_sinyal gagal): hanya perintah `keluar`
            // yang bisa mengakhiri daemon; periksa benderanya berkala.
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        let mut b = 0u8;
        // SAFETY: fd milik proses ini; 1 byte ke variabel lokal.
        let n = unsafe { libc::read(fd, &mut b as *mut u8 as *mut libc::c_void, 1) };
        if n == 1 {
            match b {
                BYTE_KELUAR => keluar_rapi(),
                BYTE_UJI_PANIK if bersama().uji => panic!("panik uji di utas utama"),
                _ => {}
            }
            continue;
        }
        // SAFETY: pointer errno utas ini.
        if n < 0 && unsafe { *errno_ptr() } == libc::EINTR {
            continue;
        }
        // EOF/galat: mustahil selama ujung tulis tidak ditutup. Jangan
        // berputar tanpa henti; tempuh jalur keluar.
        break;
    }
    keluar_rapi();
    std::process::exit(siklus::kode_keluar());
}

// ------------------------------------------------------- admin

/// Padanan `admin.rs` Windows. Di macOS tidak ada daemon root: port 80/443
/// boleh di-bind pengguna biasa, hosts disunting lewat pembantu sekali jalan
/// (`hosts::sinkron_lewat_admin`, dialog sandi macOS) dan CA dipercayai di
/// keychain login. Jadi `mulai_ulang_admin` selalu gagal dengan pesan jelas.
pub(crate) mod admin {
    use crate::pelaksana::Pelaksana;
    use phoron_inti::protokol::Pesan;

    pub const PESAN_TIDAK_DIDUKUNG: &str = "Menjalankan ulang Phoron sebagai administrator tidak dipakai di macOS. Aksi yang butuh hak administrator (berkas hosts) meminta sandi macOS sendiri.";

    pub fn mulai_ulang(_p: &dyn Pelaksana) -> Result<(), Pesan> {
        Err(Pesan::baru(PESAN_TIDAK_DIDUKUNG))
    }
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn kunci_di_samping_socket() {
        assert_eq!(jalur_kunci(Path::new("/a/tmp/phorond.sock")), Path::new("/a/tmp/phorond.lock"));
        assert_eq!(jalur_kunci(Path::new("/a/tmp/phorond-uji.x.sock")), Path::new("/a/tmp/phorond-uji.x.lock"));
        assert_eq!(jalur_kunci(Path::new("/a/soket")), Path::new("/a/soket.lock"));
        assert_ne!(jalur_kunci(Path::new("/a/b.lock")), Path::new("/a/b.lock"));
    }

    #[test]
    fn mulai_ulang_admin_selalu_gagal() {
        let p = crate::pelaksana::PelaksanaSementara::baru(Penyiar::baru());
        assert_eq!(admin::mulai_ulang(&p).unwrap_err().kunci, admin::PESAN_TIDAK_DIDUKUNG);
    }

    #[test]
    fn tunggu_pid_proses_selesai() {
        let mut c = std::process::Command::new("/bin/sh").args(["-c", "exit 0"]).spawn().unwrap();
        let pid = c.id();
        let _ = c.wait();
        assert!(tunggu_pid(pid, Duration::from_secs(5)));
    }
}

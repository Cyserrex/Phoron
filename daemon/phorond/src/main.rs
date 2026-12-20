//! phorond: daemon Phoron. Memegang semua layanan (Apache/Nginx, php-cgi,
//! MySQL, proyek Node) dan, di Windows, ikon baki. UI hanya klien yang
//! menyambung lewat pipe, jadi layanan tetap hidup saat UI keluar.
//! Lihat `daemon/RENCANA.md` dan `daemon/PROTOKOL.md`.
//!
//! macOS: daemon tanpa GUI (tanpa baki; menu bar milik `Phoron.app`), klien
//! menyambung lewat Unix domain socket (`soket_unix.rs`), instans tunggal
//! lewat `flock`, dan SIGTERM/SIGINT menempuh jalur keluar rapi (`unix.rs`).
//! Argumennya sama; `--pipe <jalur>` di sana jalur socket utuh.
//!
//! Argumen:
//! - `--baki`            mulai tanpa membuka UI (autostart Windows memakai ini);
//!                       tanpa argumen = mulai lalu buka UI.
//! - `--akar <folder>`   akar instalasi Phoron (`paths::set_root`).
//! - `--pipe-uji <akhiran>` beri akhiran pada nama mutex, pipe, dan sinyal
//!                       keluar, sama seperti env `PHORON_NAMA_UJI`. Hanya
//!                       untuk uji: daemon uji tidak boleh bertabrakan dengan
//!                       Phoron yang sedang dipakai.
//! - `--pipe <nama>`     nama pipe lain (tanpa `\\.\pipe\`), sama seperti env
//!                       `PHORON_PIPE` yang diturunkan KlienDaemon C#.
//! - `--tunggu-pid <pid>` tunggu proses itu berakhir (maks 120 detik,
//!                       `admin::BATAS_TUNGGU_PID`) sebelum mengambil mutex:
//!                       dipakai daemon pengganti ber-Administrator
//!                       (`MulaiUlangAdmin`).
//! - `--nyalakan <a|b|..>` daftar layanan untuk `Pelaksana::nyalakan_awal`.
//! - `--sinkron-hosts [<akar>]` pembantu ber-Administrator: tulis blok hosts
//!                       semua situs lalu keluar dengan kode
//!                       `phoron_inti::hosts::KELUAR_*`. Tanpa mutex, baki,
//!                       maupun pipe (padanan `Phoron.exe --sinkron-hosts`).

// Build release tanpa jendela konsol. Build debug (dipakai uji) tetap
// berkonsol supaya keluaran panik terlihat saat menelusuri masalah.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod admin;
#[cfg(windows)]
mod baki;
#[cfg(windows)]
mod keamanan;
mod layan;
#[cfg(windows)]
mod nama;
mod pelaksana;
mod pelaksana_engine;
mod penyiar;
#[cfg(windows)]
mod pipa;
mod siklus;
#[cfg(unix)]
mod soket_unix;
#[cfg(unix)]
mod unix;
// Modul bersama memanggil `crate::baki`, `crate::pipa`, dan `crate::admin`
// tanpa peduli OS; di macOS ketiganya diisi padanan unix.
#[cfg(unix)]
use soket_unix as pipa;
#[cfg(unix)]
use unix as baki;
#[cfg(unix)]
use unix::admin;

#[cfg(windows)]
use keamanan::{sa_atau_null, Deskriptor, Label};
#[cfg(windows)]
use nama::{lebar, Nama};
use pelaksana::{aman, Pelaksana, PelaksanaSementara, PelaksanaUji};
use penyiar::Penyiar;
use phoron_inti::paths;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(windows)]
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, SetProcessShutdownParameters, WaitForSingleObject, INFINITE,
};

/// Level shutdown tertinggi yang boleh dipakai aplikasi (rentang 0x100-0x3FF;
/// makin tinggi makin dulu diberi tahu).
#[cfg(windows)]
pub(crate) const LEVEL_SHUTDOWN: u32 = 0x3FF;

/// Minta Windows memberi tahu daemon PALING DULU saat log off/restart,
/// sebelum httpd/php-cgi/mysqld miliknya (semuanya level bawaan 0x280).
///
/// Tanpa ini urutannya tidak dijamin, dan yang terukur (01-12-2026): Windows
/// mematikan anak httpd lebih dulu (kode 0x40010004), httpd induk dan php-cgi
/// induk (PHP_FCGI_CHILDREN) mencoba melahirkan pengganti di sesi yang sedang
/// dibongkar -> popup "php-cgi.exe - Application Error 0xc0000142" dan
/// "create child process failed" di apache-error.log. Dengan level tertinggi,
/// WM_ENDSESSION sampai ke daemon dulu; `keluar_rapi` mematikan seluruh pohon
/// web server (TerminateProcess) sebelum Windows menyentuh anak-anaknya.
#[cfg(windows)]
pub(crate) fn naikkan_level_shutdown() -> bool {
    // SAFETY: tanpa pointer; hanya mengubah atribut proses ini.
    unsafe { SetProcessShutdownParameters(LEVEL_SHUTDOWN, 0) != 0 }
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Argumen {
    pub baki: bool,
    pub akar: Option<PathBuf>,
    pub akhiran: Option<String>,
    pub pipe: Option<String>,
    pub tunggu_pid: Option<u32>,
    pub nyalakan: Vec<String>,
    /// `Some(akar opsional)` = mode pembantu `--sinkron-hosts`.
    pub sinkron_hosts: Option<Option<PathBuf>>,
}

pub(crate) fn urai_argumen(args: impl IntoIterator<Item = String>) -> Argumen {
    let mut a = Argumen::default();
    let mut it = args.into_iter().peekable();
    while let Some(s) = it.next() {
        match s.to_ascii_lowercase().as_str() {
            "--baki" => a.baki = true,
            "--akar" => a.akar = it.next().map(PathBuf::from),
            "--pipe-uji" => a.akhiran = it.next(),
            "--pipe" => a.pipe = it.next(),
            "--tunggu-pid" => a.tunggu_pid = it.next().and_then(|p| p.trim().parse().ok()),
            "--nyalakan" => {
                if let Some(d) = it.next() {
                    a.nyalakan.extend(d.split('|').filter(|s| !s.is_empty()).map(String::from));
                }
            }
            "--sinkron-hosts" => {
                let akar = match it.peek() {
                    Some(n) if !n.starts_with("--") => it.next().map(PathBuf::from),
                    _ => None,
                };
                a.sinkron_hosts = Some(akar);
            }
            // Argumen tak dikenal diabaikan: pintasan lama atau versi UI
            // yang lebih baru tidak boleh membuat daemon menolak mulai.
            _ => {}
        }
    }
    a
}

/// Panic hook: tulis berkas crash untuk SETIAP panik, termasuk yang nanti
/// ditangkap (`pelaksana::tangani_aman`). Tidak mengakhiri proses: panik yang
/// tertangkap jadi `Galat::Gagal`, panik di utas utama menempuh jalur keluar
/// rapi (`baki::keluar_sesudah_panik` / prosedur jendela).
fn pasang_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let utas = std::thread::current().name().unwrap_or("?").to_string();
        let isi = format!(
            "phorond {} menemui galat tak terduga\r\nwaktu: {}\r\nutas: {}\r\n{}\r\n\r\n{}\r\n",
            phoron_inti::VERSI,
            phoron_inti::waktu::Saat::sekarang().ke_o(),
            utas,
            info,
            std::backtrace::Backtrace::force_capture(),
        );
        // Sengaja tidak lewat paths::logs(): itu memegang kunci singgahan yang
        // bisa saja sedang dipegang utas yang panik.
        let folder = paths::root().join("logs");
        let _ = std::fs::create_dir_all(&folder);
        tulis_crash(&folder, &phoron_inti::waktu::cap_lokal_berkas(), &isi);
        pangkas_crash(&folder);
        eprintln!("{info}");
    }));
}

/// Tulis `crash-phorond-<cap>.txt`, atau `-2`, `-3`, ... bila detik itu sudah
/// punya catatan. Panik jarang datang sendirian: utas yang panik meninggalkan
/// kunci beracun dan utas lain menyusul di detik yang sama. Dulu yang belakangan
/// menimpa yang pertama, padahal yang pertama itulah penyebabnya.
///
/// `create_new`, bukan memeriksa lalu menulis: dua utas bisa panik bersamaan.
fn tulis_crash(folder: &std::path::Path, cap: &str, isi: &str) {
    use std::io::{ErrorKind, Write};
    for n in 1..100 {
        let nama = if n == 1 { format!("crash-phorond-{cap}.txt") } else { format!("crash-phorond-{cap}-{n}.txt") };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(folder.join(nama)) {
            Ok(mut f) => {
                let _ = f.write_all(isi.as_bytes());
                return;
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => return,
        }
    }
}

/// Sebanyak ini `crash-phorond-*.txt` disimpan; sama dengan batas berkas crash
/// UI (`Crash.LaporanMaks` di Phoron.Core).
const CRASH_MAKS: usize = 20;

/// Buang berkas crash daemon yang tertua di atas [`CRASH_MAKS`]. Dipanggil dari
/// panic hook, jadi tidak boleh panik: setiap kegagalan diabaikan. Nama
/// berkasnya memuat waktu `yyyyMMdd-HHmmss`, jadi urutan nama = urutan waktu.
fn pangkas_crash(folder: &std::path::Path) {
    let Ok(isi) = std::fs::read_dir(folder) else { return };
    let mut berkas: Vec<PathBuf> = isi
        .filter_map(|e| e.ok())
        .filter(|e| {
            let nama = e.file_name();
            let nama = nama.to_string_lossy();
            nama.starts_with("crash-phorond-") && nama.ends_with(".txt")
        })
        .map(|e| e.path())
        .collect();
    berkas.sort();
    for lama in berkas.iter().take(berkas.len().saturating_sub(CRASH_MAKS)) {
        let _ = std::fs::remove_file(lama);
    }
}

/// `true` bila daemon ini pemilik mutex instans tunggal.
#[cfg(windows)]
fn ambil_mutex(nama: &str) -> bool {
    let w = lebar(nama);
    let d = Deskriptor::baru(Label::Sedang);
    let h = unsafe { CreateMutexW(sa_atau_null(&d), 1, w.as_ptr()) };
    let e = unsafe { GetLastError() };
    if h.is_null() {
        // ERROR_ACCESS_DENIED: mutexnya ada, milik daemon berhak lain.
        return e != ERROR_ACCESS_DENIED;
    }
    // Pegangan sengaja tidak ditutup: mutex hidup selama proses hidup.
    e != ERROR_ALREADY_EXISTS
}

/// Pengawas sinyal `Phoron.KeluarSekarang`. Event AUTO-reset, sama seperti
/// yang dibuat UI WPF lama (`ObjekAntarProses.BuatEvent`): jenisnya ditentukan
/// pembuat pertama, dan manual-reset yang tersinyal akan tetap tersinyal
/// selama ada pemegang pegangan - phorond baru yang dijalankan pemasang
/// sesudah pembaruan lalu langsung keluar lagi. Berlabel Low dengan SID
/// pengguna, supaya pemasang dan proses berhak lain tetap bisa memberi sinyal.
#[cfg(windows)]
fn awasi_sinyal_keluar(nama: &str) {
    let w = lebar(nama);
    let d = Deskriptor::baru(Label::Rendah);
    let h: HANDLE = unsafe { CreateEventW(sa_atau_null(&d), 0, 0, w.as_ptr()) };
    if h.is_null() {
        return;
    }
    let h = h as isize;
    let _ = std::thread::Builder::new()
        .name("sinyal-keluar".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            if unsafe { WaitForSingleObject(h as HANDLE, INFINITE) } == WAIT_OBJECT_0 {
                baki::minta_keluar();
            }
        });
}

/// `--sinkron-hosts [<akar>]` di macOS: tulis blok hosts lalu keluar dengan
/// kode `hosts::KELUAR_*`, sama dengan jalur Windows di `main`. Dijalankan
/// sebagai root lewat `osascript ... with administrator privileges` oleh
/// `hosts::sinkron_lewat_admin` (lihat MAC.md); tanpa kunci, sinyal, maupun
/// socket.
#[cfg(unix)]
fn jalankan_sinkron_hosts(arg: &Argumen) -> Option<i32> {
    let akar = arg.sinkron_hosts.as_ref()?;
    if let Some(a) = akar.as_ref().or(arg.akar.as_ref()) {
        paths::set_root(a);
    }
    // Pembantu root ini hanya butuh daftar nama situs, bukan sandi basis
    // data. Settings::load membuka sandi lewat rahasia::buka; dengan backend
    // memori Keychain pengguna tidak disentuh dari proses root (sandi terbaca
    // kosong, dan pembantu ini tidak pernah menyimpan setelan). Proses masih
    // berutas tunggal di titik ini, jadi set_var aman.
    std::env::set_var("PHORON_RAHASIA", "memori");
    Some(aman(phoron_inti::hosts::sinkron_hosts_saja).unwrap_or(phoron_inti::hosts::KELUAR_GALAT))
}

#[cfg(unix)]
fn main() {
    pasang_panic_hook();
    let arg = urai_argumen(std::env::args().skip(1));
    if let Some(kode) = jalankan_sinkron_hosts(&arg) {
        std::process::exit(kode);
    }
    // Panik di utas utama tetap menempuh jalur keluar rapi.
    if std::panic::catch_unwind(move || jalankan(arg)).is_err() {
        baki::keluar_sesudah_panik();
    }
}

/// Jalur socket daemon unix: `--pipe <jalur>` menang, lalu env
/// `PHORON_PIPE`, lalu `<akar>/tmp/phorond<akhiran>.sock`
/// (`protokol::alamat_daemon`). Akar harus sudah disetel.
#[cfg(unix)]
fn jalur_soket(pipe: Option<&str>, akhiran: &str) -> PathBuf {
    match pipe.map(str::trim) {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => phoron_inti::protokol::alamat_daemon(Some(akhiran)),
    }
}

#[cfg(unix)]
fn jalankan(arg: Argumen) {
    if let Some(a) = &arg.akar {
        paths::set_root(a);
    }
    let akhiran = arg
        .akhiran
        .clone()
        .or_else(|| std::env::var("PHORON_NAMA_UJI").ok())
        .unwrap_or_default();
    // Berbeda dengan Windows, socket lain (`--pipe`/PHORON_PIPE) TIDAK
    // menjadikan daemon ini daemon uji: di macOS itu cara sah memindahkan
    // socket ke jalur pendek (batas sun_path 104 byte).
    let uji = !akhiran.is_empty();
    let soket = jalur_soket(arg.pipe.as_deref(), &akhiran);
    // Paling awal: SIGTERM yang datang selagi menunggu kunci atau memuat
    // Engine diingat di self-pipe dan ditangani begitu utas utama siap,
    // bukan mematikan proses tanpa jalur rapi.
    if let Err(e) = unix::pasang_sinyal() {
        eprintln!("phorond: penangan sinyal tidak terpasang: {e}");
    }

    if let Some(pid) = arg.tunggu_pid {
        unix::tunggu_pid(pid, unix::BATAS_TUNGGU_PID);
    }
    // Kunci DULU, baru socket basi dihapus (di dalam pipa::mulai): daemon
    // kedua tidak pernah menyentuh socket milik daemon yang sedang hidup.
    match unix::ambil_kunci(&unix::jalur_kunci(&soket)) {
        Ok(true) => {}
        // Daemon sudah berjalan. Tanpa UI untuk dimunculkan: cukup keluar.
        Ok(false) => return,
        Err(e) => {
            eprintln!("phorond: kunci instans tidak bisa diambil: {e}");
            std::process::exit(siklus::KELUAR_PIPE_GAGAL);
        }
    }
    // Sisa daemon sebelumnya yang mati paksa (macOS tidak mematikan anak
    // bersama induknya).
    let _ = aman(phoron_inti::process_job::bersihkan_sisa);

    let penyiar = Penyiar::baru();
    let (pelaksana, nyala_otomatis) = buat_pelaksana(uji, &penyiar);
    if let Err(e) = pipa::mulai(&soket, pelaksana.clone(), penyiar.clone()) {
        eprintln!("phorond: socket {} tidak bisa dibuat: {e}", soket.display());
        std::process::exit(siklus::KELUAR_PIPE_GAGAL);
    }
    mulai_nyalakan(&arg, &pelaksana, nyala_otomatis);
    unix::jalankan(unix::Bersama { pelaksana, penyiar, soket, uji });
}

/// Pelaksana daemon dan setelan "nyalakan layanan saat Phoron dibuka".
///
/// Engine Rust sungguhan. Daemon uji (nama berakhiran) memakai pelaksana
/// sementara kecuali diminta lain: Engine memindai folder bin sungguhan dan
/// uji siklus hidup tidak membutuhkannya.
fn buat_pelaksana(uji: bool, penyiar: &Penyiar) -> (Arc<dyn Pelaksana>, bool) {
    let pakai_engine = !uji || std::env::var("PHORON_UJI_ENGINE").as_deref() == Ok("1");
    let mut nyala_otomatis = false;
    let dasar: Box<dyn Pelaksana> = if pakai_engine {
        let e = pelaksana_engine::PelaksanaEngine::baru(penyiar.clone());
        nyala_otomatis = e.mulai_otomatis();
        Box::new(e)
    } else {
        Box::new(PelaksanaSementara::baru(penyiar.clone()))
    };
    let pelaksana: Arc<dyn Pelaksana> = if uji && std::env::var("PHORON_UJI_PELAKSANA").as_deref() == Ok("1") {
        Arc::new(PelaksanaUji::bungkus(dasar))
    } else {
        Arc::from(dasar)
    };
    (pelaksana, nyala_otomatis)
}

/// Sesudah pipe/socket siap: `--nyalakan` (daemon pengganti) atau setelan
/// nyala otomatis, masing-masing di utas sendiri.
fn mulai_nyalakan(arg: &Argumen, pelaksana: &Arc<dyn Pelaksana>, nyala_otomatis: bool) {
    if !arg.nyalakan.is_empty() {
        let p = pelaksana.clone();
        let daftar = arg.nyalakan.clone();
        let _ = std::thread::Builder::new().name("nyalakan-awal".into()).spawn(move || {
            if !siklus::gerbang_tertutup() {
                let _ = aman(|| p.nyalakan_awal(&daftar));
            }
        });
    }
    // Setelan "nyalakan layanan saat Phoron dibuka". Tidak dipakai bila daemon
    // ini pengganti ber-Administrator: daftar --nyalakan sudah menyebut persis
    // apa yang tadi hidup. Penandanya --tunggu-pid, bukan daftar yang kosong:
    // daftar memang kosong bila tadi tidak ada yang hidup, dan dulu pengganti
    // lalu menyalakan semua layanan yang sengaja dimatikan pengguna.
    if nyala_otomatis && arg.nyalakan.is_empty() && arg.tunggu_pid.is_none() {
        let p = pelaksana.clone();
        let _ = std::thread::Builder::new().name("nyala-otomatis".into()).spawn(move || {
            if !siklus::gerbang_tertutup() {
                let _ = pelaksana::tangani_aman(&*p, phoron_inti::protokol::Perintah::NyalakanSemua);
            }
        });
    }
}

#[cfg(windows)]
fn main() {
    pasang_panic_hook();
    let arg = urai_argumen(std::env::args().skip(1));
    if let Some(akar) = &arg.sinkron_hosts {
        if let Some(a) = akar.as_ref().or(arg.akar.as_ref()) {
            paths::set_root(a);
        }
        let kode = aman(phoron_inti::hosts::sinkron_hosts_saja).unwrap_or(phoron_inti::hosts::KELUAR_GALAT);
        std::process::exit(kode);
    }
    // Panik di utas utama di luar prosedur jendela (prosedur menangkap
    // paniknya sendiri) tetap menempuh jalur keluar rapi.
    if std::panic::catch_unwind(move || jalankan(arg)).is_err() {
        baki::keluar_sesudah_panik();
    }
}

#[cfg(windows)]
fn jalankan(arg: Argumen) {
    if let Some(a) = &arg.akar {
        paths::set_root(a);
    }
    let akhiran = arg
        .akhiran
        .clone()
        .or_else(|| std::env::var("PHORON_NAMA_UJI").ok())
        .unwrap_or_default();
    let pipe = arg.pipe.clone().or_else(|| std::env::var("PHORON_PIPE").ok()).unwrap_or_default();
    let nama = Nama::dari(&akhiran, &pipe);
    admin::simpan_argumen(admin::ArgUlang { akar: arg.akar.clone(), akhiran: nama.akhiran.clone(), pipe });

    if let Some(pid) = arg.tunggu_pid {
        // Daemon lama masih menjalankan sebelum_keluar; mutex dan pipenya baru
        // lepas saat prosesnya berakhir.
        admin::tunggu_pid(pid, admin::BATAS_TUNGGU_PID);
    }

    if !ambil_mutex(&nama.mutex) {
        // Daemon sudah berjalan. Menjalankan phorond lagi (mis. dari pintasan)
        // artinya "tampilkan Phoron".
        if !arg.baki && !nama.uji() {
            baki::buka_ui();
        }
        return;
    }
    // Hanya daemon pemilik layanan; kegagalan didiamkan (urutan bawaan
    // Windows tetap jalan, hanya tanpa jaminan).
    let _ = naikkan_level_shutdown();

    let penyiar = Penyiar::baru();
    let (pelaksana, nyala_otomatis) = buat_pelaksana(nama.uji(), &penyiar);

    if pipa::mulai(&nama.pipe, pelaksana.clone(), penyiar.clone()).is_err() {
        std::process::exit(siklus::KELUAR_PIPE_GAGAL);
    }
    awasi_sinyal_keluar(&nama.sinyal_keluar);
    mulai_nyalakan(&arg, &pelaksana, nyala_otomatis);
    let buka = !arg.baki && !nama.uji();
    baki::jalankan(baki::Bersama { pelaksana, penyiar, nama }, buka);
}

#[cfg(test)]
mod uji {
    use super::*;

    fn a(s: &[&str]) -> Argumen {
        urai_argumen(s.iter().map(|x| x.to_string()))
    }

    #[test]
    fn argumen_dikenali() {
        assert_eq!(a(&[]), Argumen::default());
        assert_eq!(
            a(&["--baki", "--akar", r"D:\Phoron", "--pipe-uji", "-u1", "--lain"]),
            Argumen {
                baki: true,
                akar: Some(PathBuf::from(r"D:\Phoron")),
                akhiran: Some("-u1".into()),
                ..Argumen::default()
            }
        );
        assert_eq!(a(&["--BAKI"]).baki, true);
    }

    #[cfg(windows)]
    #[test]
    fn level_shutdown_tertinggi() {
        use windows_sys::Win32::System::Threading::GetProcessShutdownParameters;
        assert!(naikkan_level_shutdown());
        let (mut level, mut bendera) = (0u32, 0u32);
        // SAFETY: kedua pointer menunjuk variabel lokal.
        assert!(unsafe { GetProcessShutdownParameters(&mut level, &mut bendera) } != 0);
        assert_eq!(level, LEVEL_SHUTDOWN, "daemon harus diberi tahu sebelum anak-anaknya (0x280)");
        assert!(level > 0x280);
    }

    #[test]
    fn panik_di_detik_yang_sama_tidak_saling_menimpa() {
        let d = std::env::temp_dir().join(format!("phorond-kembar-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let cap = "20260101-120000";
        tulis_crash(&d, cap, "penyebab");
        // Delapan utas sekaligus: masing-masing harus dapat berkasnya sendiri.
        std::thread::scope(|s| {
            for i in 0..8 {
                let d = &d;
                s.spawn(move || tulis_crash(d, cap, &format!("susulan {i}")));
            }
        });
        assert_eq!(std::fs::read_to_string(d.join(format!("crash-phorond-{cap}.txt"))).unwrap(), "penyebab");
        let mut isi: Vec<String> =
            std::fs::read_dir(&d).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect();
        isi.sort();
        isi.dedup();
        assert_eq!(isi.len(), 9, "{isi:?}");
        // Folder yang tidak bisa ditulis: diam, tidak panik.
        tulis_crash(&d.join("tidak-ada"), cap, "x");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn crash_daemon_dipangkas_yang_tertua_lebih_dulu() {
        let d = std::env::temp_dir().join(format!("phorond-pangkas-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for i in 0..CRASH_MAKS + 5 {
            std::fs::write(d.join(format!("crash-phorond-20260101-{i:06}.txt")), "x").unwrap();
        }
        // Berkas lain di folder logs tidak pernah disentuh.
        std::fs::write(d.join("crash-20250101-000000.log"), "x").unwrap();
        std::fs::write(d.join("phoron.log"), "x").unwrap();

        pangkas_crash(&d);

        let mut sisa: Vec<String> =
            std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        sisa.sort();
        let daemon: Vec<_> = sisa.iter().filter(|n| n.starts_with("crash-phorond-")).collect();
        assert_eq!(daemon.len(), CRASH_MAKS);
        assert_eq!(daemon[0], "crash-phorond-20260101-000005.txt", "yang dibuang harus yang tertua");
        assert!(sisa.iter().any(|n| n == "crash-20250101-000000.log"));
        assert!(sisa.iter().any(|n| n == "phoron.log"));
        // Folder yang tidak ada: diam, tidak panik.
        pangkas_crash(&d.join("tidak-ada"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn argumen_mulai_ulang_dan_pembantu() {
        let x = a(&["--baki", "--tunggu-pid", "123", "--nyalakan", "web|db||node:D:\\a", "--pipe", "p-1"]);
        assert_eq!(x.tunggu_pid, Some(123));
        assert_eq!(x.nyalakan, vec!["web", "db", "node:D:\\a"]);
        assert_eq!(x.pipe.as_deref(), Some("p-1"));
        assert_eq!(a(&["--tunggu-pid", "bukan"]).tunggu_pid, None);

        assert_eq!(a(&["--sinkron-hosts"]).sinkron_hosts, Some(None));
        assert_eq!(a(&["--sinkron-hosts", r"C:\Phoron"]).sinkron_hosts, Some(Some(PathBuf::from(r"C:\Phoron"))));
        let y = a(&["--sinkron-hosts", "--akar", r"D:\x"]);
        assert_eq!(y.sinkron_hosts, Some(None));
        assert_eq!(y.akar, Some(PathBuf::from(r"D:\x")));
    }
}

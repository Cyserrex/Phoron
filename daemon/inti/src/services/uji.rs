//! Uji layanan. Uji `nyata_*` memakai paket SUNGGUHAN di C:\laragon\bin dan
//! C:\xampp (hanya dibaca; config, data, dan log selalu di sandbox) dan
//! dilewati bila paketnya tidak ada. Port uji selalu acak dan bebas.

use super::*;
use crate::config::{self, Opsi};
use crate::model::{BinKind, Site};
use crate::{bin, paths};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use crate::shell::RunResult;

// ------------------------------------------------------------ pembantu

type Rekaman = Arc<Mutex<Vec<Peristiwa>>>;

fn rekam() -> (Layanan, Rekaman) {
    let r: Rekaman = Arc::new(Mutex::new(Vec::new()));
    let r2 = r.clone();
    (Layanan::baru(move |p| kunci(&r2).push(p)), r)
}

/// Semua baris log, sudah jadi teks Indonesia.
fn log(r: &Rekaman) -> Vec<String> {
    kunci(r)
        .iter()
        .filter_map(|p| match p {
            Peristiwa::Log(p) => Some(config::teks(p)),
            _ => None,
        })
        .collect()
}

fn ada_log(r: &Rekaman, isi: &str) -> bool {
    log(r).iter().any(|b| b.contains(isi))
}

fn hitung_log(r: &Rekaman, isi: &str) -> usize {
    log(r).iter().filter(|b| b.contains(isi)).count()
}

fn status_terakhir(r: &Rekaman) -> Option<StatusLayanan> {
    kunci(r).iter().rev().find_map(|p| match p {
        Peristiwa::Status(s) => Some(s.clone()),
        _ => None,
    })
}

/// Port bebas di luar rentang efemeral OS (49152-65535 di macOS dan
/// Windows). Port dari bind(0) dilepas lagi sebelum dipakai, dan OS bisa
/// memberikannya ke uji lain atau sambungan keluar di sela itu - terukur di
/// CI macOS ("Port 49200 sedang dipakai proses tak dikenal"). Rentang 3xxxx
/// tidak pernah dibagikan OS; penghitung membuat tiap uji mendapat nomor lain.
fn port_bebas() -> u16 {
    use std::sync::atomic::{AtomicU16, Ordering};
    static BERIKUT: AtomicU16 = AtomicU16::new(0);
    let awal = 31000 + (std::process::id() % 4000) as u16;
    for _ in 0..2000 {
        let p = awal + BERIKUT.fetch_add(1, Ordering::Relaxed) % 4000;
        if TcpListener::bind(("127.0.0.1", p)).is_ok() {
            return p;
        }
    }
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

fn tunggu(syarat: impl Fn() -> bool, ms: u64) -> bool {
    let mulai = Instant::now();
    while mulai.elapsed() < Duration::from_millis(ms) {
        if syarat() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    syarat()
}

fn jalur(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// PID proses yang exe-nya berada di bawah salah satu folder ini (macOS:
/// libproc). Folder dinormalkan dulu: `opt/<formula>` Homebrew adalah
/// symlink ke Cellar, sedangkan proc_pidpath memberi jalur aslinya. Juga
/// dipakai uji Engine.
#[cfg(unix)]
pub(crate) fn proses_di(folder: &[&str]) -> Vec<(u32, u32, String)> {
    let awalan: Vec<String> = folder
        .iter()
        .flat_map(|f| {
            let asli = fs::canonicalize(f).map(|p| jalur(&p)).unwrap_or_else(|_| f.to_string());
            [f.to_string(), asli]
        })
        .map(|f| format!("{}/", f.trim_end_matches('/')))
        .collect();
    daftar_proses()
        .into_iter()
        .filter_map(|(pid, induk)| {
            let j = port::jalur_proses(pid);
            awalan.iter().any(|a| j.starts_with(a.as_str())).then_some((pid, induk, j))
        })
        .collect()
}

/// (pid, pid induk) seluruh proses yang terbaca lewat libproc.
#[cfg(target_os = "macos")]
fn daftar_proses() -> Vec<(u32, u32)> {
    // SAFETY: panggilan pertama hanya menanyakan jumlah; kedua menulis paling
    // banyak `ukuran` byte; proc_pidinfo mengisi struct berukuran tepat.
    unsafe {
        let n = libc::proc_listallpids(std::ptr::null_mut(), 0);
        if n <= 0 {
            return Vec::new();
        }
        let mut pids: Vec<libc::pid_t> = vec![0; n as usize + 64];
        let ukuran = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
        let n = libc::proc_listallpids(pids.as_mut_ptr().cast(), ukuran);
        if n <= 0 {
            return Vec::new();
        }
        pids.truncate((n as usize).min(pids.len()));
        pids.into_iter()
            .filter(|p| *p > 0)
            .filter_map(|p| {
                let mut i: libc::proc_bsdshortinfo = std::mem::zeroed();
                let uk = std::mem::size_of::<libc::proc_bsdshortinfo>() as libc::c_int;
                let r = libc::proc_pidinfo(p, libc::PROC_PIDT_SHORTBSDINFO, 0, (&mut i as *mut libc::proc_bsdshortinfo).cast(), uk);
                (r == uk).then_some((p as u32, i.pbsi_ppid))
            })
            .collect()
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn daftar_proses() -> Vec<(u32, u32)> {
    Vec::new()
}

/// PID proses yang exe-nya berada di bawah salah satu folder ini.
#[cfg(windows)]
fn proses_di(folder: &[&str]) -> Vec<(u32, u32, String)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let awalan: Vec<String> = folder.iter().map(|f| format!("{}\\", f.to_lowercase())).collect();
    let mut hasil = Vec::new();
    // SAFETY: snapshot dan handle dibuka lalu ditutup; buffer berukuran tepat.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return hasil;
        }
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ada = Process32FirstW(snap, &mut pe) != 0;
        while ada {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pe.th32ProcessID);
            if !h.is_null() {
                let mut buf = [0u16; 1024];
                let mut n = buf.len() as u32;
                if QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) != 0 {
                    let j = String::from_utf16_lossy(&buf[..n as usize]).to_lowercase();
                    if awalan.iter().any(|a| j.starts_with(a.as_str())) {
                        hasil.push((pe.th32ProcessID, pe.th32ParentProcessID, j));
                    }
                }
                CloseHandle(h);
            }
            ada = Process32NextW(snap, &mut pe) != 0;
        }
        CloseHandle(snap);
    }
    hasil
}

/// Penjaga uji nyata: (1) proses baru dari folder paket yang masih hidup
/// sesudah uji selesai, (2) berkas di folder paket yang ditulisi uji.
/// Sekalian menyalakan "dengar hanya di 127.0.0.1" untuk config yang ditulis
/// utas uji ini, supaya Windows Firewall tidak memunculkan dialog.
struct Penjaga {
    folder: Vec<String>,
    awal: Vec<u32>,
    paket: crate::uji_paket::JagaPaket,
}

/// Waktu lahir proses, untuk mengenali PID yang sudah dipakai proses lain.
#[cfg(windows)]
fn lahir(pid: u32) -> Option<u64> {
    process_job::lahir(pid)
}

#[cfg(not(windows))]
fn lahir(_pid: u32) -> Option<u64> {
    None
}

/// Semua proses ini harus mati dalam `ms`. Ditunggu, bukan diperiksa sekali
/// sesudah jeda tetap: di runner CI yang sibuk, proses yang sudah dihentikan
/// bisa baru benar-benar berakhir sesaat kemudian. PID yang sudah dipakai
/// proses lain (waktu lahirnya berbeda) dihitung mati. Bila gagal, yang
/// tersisa disebut beserta exe-nya.
fn pastikan_mati(proses: &[(u32, Option<u64>)], ms: u64) {
    let sisa = || -> Vec<u32> {
        proses.iter().filter(|(p, l)| process_job::masih_hidup(*p) && lahir(*p) == *l).map(|x| x.0).collect()
    };
    if tunggu(|| sisa().is_empty(), ms) {
        return;
    }
    let sisa = sisa();
    let akar = if cfg!(windows) { "C:" } else { "" };
    let rinci: Vec<Info> = proses_di(&[akar]).into_iter().filter(|x| sisa.contains(&x.0)).collect();
    assert!(sisa.is_empty(), "masih hidup sesudah {ms} ms: {sisa:?}; (pid, induk, exe): {rinci:?}");
}

/// (pid, pid induk, jalur exe).
type Info = (u32, u32, String);

/// Folder paket yang dipakai uji nyata - hanya boleh dibaca.
const FOLDER_PAKET: &[&str] = &[
    r"C:\laragon\bin\apache",
    r"C:\laragon\bin\php",
    r"C:\laragon\bin\mysql",
    r"C:\laragon\bin\nginx",
    r"C:\xampp\apache",
    r"C:\xampp\mysql",
    r"C:\xampp\php",
];

impl Penjaga {
    fn baru(folder: &[&str]) -> Penjaga {
        config::uji_dengar_lokal(true);
        let paket = crate::uji_paket::JagaPaket::baru(&crate::uji_paket::yang_ada(FOLDER_PAKET));
        let folder: Vec<String> = folder.iter().map(|s| s.to_string()).collect();
        let f: Vec<&str> = folder.iter().map(String::as_str).collect();
        let awal = proses_di(&f).into_iter().map(|x| x.0).collect();
        Penjaga { folder, awal, paket }
    }

    fn yatim(&self) -> Vec<Info> {
        let f: Vec<&str> = self.folder.iter().map(String::as_str).collect();
        proses_di(&f).into_iter().filter(|p| !self.awal.contains(&p.0)).collect()
    }

    fn pastikan_bersih(&self) {
        let ok = tunggu(|| self.yatim().is_empty(), 10_000);
        let sisa = self.yatim();
        // Bereskan dulu supaya uji yang gagal tidak meninggalkan proses.
        for p in &sisa {
            shell::kill_tree(p.0);
        }
        config::uji_dengar_lokal(false);
        assert!(ok, "proses yatim tertinggal: {sisa:?}");
        self.paket.pastikan_utuh();
    }
}

fn paket(dir: &str) -> Option<BinPackage> {
    let akar = Path::new(dir).parent().and_then(Path::parent).map(jalur).unwrap_or_default();
    bin::identify(dir, &akar)
}

/// Ambil satu halaman lewat HTTP/1.0; isi tubuh saja.
fn ambil(port: u16, jalan: &str) -> Option<String> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(15))).ok()?;
    write!(s, "GET {jalan} HTTP/1.0\r\nHost: localhost\r\n\r\n").ok()?;
    let mut b = Vec::new();
    s.read_to_end(&mut b).ok()?;
    let t = String::from_utf8_lossy(&b).into_owned();
    Some(t)
}

const APACHE: &str = r"C:\laragon\bin\apache\httpd-2.4.54-win64-VS16";
const PHP81: &str = r"C:\laragon\bin\php\php-8.1.10-Win32-vs16-x64";
const NGINX: &str = r"C:\laragon\bin\nginx\nginx-1.22.0";
const MYSQL8: &str = r"C:\laragon\bin\mysql\mysql-8.0.30-winx64";
/// MySQL 5.7 - versi yang dipakai pemilik Phoron sendiri. Bukan bawaan
/// Laragon 6; CI memasangnya dari arsip resmi MySQL.
const MYSQL57: &str = r"C:\laragon\bin\mysql\mysql-5.7.38-winx64";
const XAMPP_MYSQL: &str = r"C:\xampp\mysql";

/// PHP 7.4 thread-safe x64 di Laragon, patch berapa pun (padanan di
/// engine/uji.rs): arsip resmi hanya menyimpan 7.4.33, bukan 7.4.22.
fn php74_laragon() -> Option<String> {
    let mut v: Vec<String> = fs::read_dir(r"C:\laragon\bin\php")
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("php-7.4.") && !n.to_lowercase().contains("nts") && n.to_lowercase().contains("x64"))
        .collect();
    v.sort();
    v.pop().map(|n| format!(r"C:\laragon\bin\php\{n}"))
}

/// Profil web uji dengan situs berisi uji.php; port acak.
fn profil_web(d: &Path, web_server: &str, web: &BinPackage, php: &BinPackage) -> Profile {
    let www = d.join("www");
    fs::create_dir_all(&www).unwrap();
    fs::write(www.join("uji.php"), "<?php echo 'phoron-uji ' . PHP_VERSION . ' ' . php_sapi_name();").unwrap();
    let mut p = Profile {
        name: "Uji layanan".into(),
        file_name: "uji-layanan".into(),
        php_id: php.id.clone(),
        web_server: web_server.into(),
        http_port: port_bebas() as i32,
        https_port: port_bebas() as i32,
        project_roots: vec![jalur(&www)],
        ..Profile::default()
    };
    if web_server == "nginx" {
        p.nginx_id = web.id.clone();
    } else {
        p.apache_id = web.id.clone();
    }
    p
}

fn opsi_uji() -> Opsi {
    Opsi { php_ini_ke_folder_php: false, log_akses: false, beranda_di_akar: false, opcache: true, akses_jaringan: false, mysql_cepat: false }
}

// ------------------------------------------------------------ uji unit

#[test]
fn baris_penting() {
    assert!(penting("[ERROR] [MY-010119] Aborting"));
    assert!(penting("AH00072: make_sock: could not bind to address; Permission DENIED"));
    assert!(penting("PHP Warning:  Module 'x' already loaded"));
    assert!(penting("Cannot load modules/x.so"));
    assert!(!penting("[System] [MY-010931] ready for connections"));
    assert!(!penting(""));
}

#[cfg(windows)]
#[test]
fn env_php_cgi() {
    let (_g, d) = paths::sandbox_uji("svc-env");
    let mut php = BinPackage::baru(BinKind::Php, "php-8.3", r"C:\php83", "8.3.12");
    php.kunci = "php-8.3@x".into();
    let e = env_for(Some(&php), Some(r"D:\ini"));
    assert!(e["PATH"].starts_with(r"C:\php83;"));
    assert_eq!(e["PHPRC"], r"D:\ini");
    // Tanpa folder: folder yang ditulis config, menurut KUNCI paket.
    let e = env_for(Some(&php), None);
    assert_eq!(e["PHPRC"], config::folder_php_ini(&php, false));
    assert!(e["PHPRC"].ends_with(r"etc\php\php-8.3@x"));
    assert!(env_for(None, None).is_empty());

    let e = Layanan::env_php_cgi_profil(&php, None);
    assert_eq!((e["PHP_FCGI_MAX_REQUESTS"].as_str(), e["PHP_FCGI_CHILDREN"].as_str()), ("0", "4"));
    let mut k = config::Kolam::baru(php.clone(), vec!["mbstring".into()], Vec::new(), Vec::new());
    k.folder_ini = r"E:\kolam".into();
    let e = Layanan::env_php_cgi_kolam(&k);
    assert_eq!((e["PHP_FCGI_MAX_REQUESTS"].as_str(), e["PHP_FCGI_CHILDREN"].as_str()), ("0", "2"));
    assert_eq!(e["PHPRC"], r"E:\kolam");
    let _ = fs::remove_dir_all(&d);
}

/// macOS: PATH dipisah ':' dengan folder PHP di depan dan Homebrew di
/// belakangnya, PHP_INI_SCAN_DIR kosong, PHPRC sama seperti Windows.
#[cfg(unix)]
#[test]
fn env_php_cgi() {
    let (_g, d) = paths::sandbox_uji("svc-env");
    let akar = d.join("php83");
    fs::create_dir_all(akar.join("bin")).unwrap();
    let mut php = BinPackage::baru(BinKind::Php, "php-8.3", &jalur(&akar), "8.3.12");
    php.kunci = "php-8.3@x".into();
    let e = env_for(Some(&php), Some("/ini"));
    let path: Vec<&str> = e["PATH"].split(':').collect();
    assert_eq!(path[0], jalur(&akar.join("bin")), "PATH: {}", e["PATH"]);
    assert!(!e["PATH"].contains(';'));
    for p in prefix_homebrew() {
        assert!(path.contains(&jalur(&p.join("bin")).as_str()), "bin Homebrew tidak di PATH: {}", e["PATH"]);
    }
    assert_eq!(path.iter().filter(|x| **x == path[0]).count(), 1, "PATH berduplikat");
    assert_eq!(e["PHPRC"], "/ini");
    assert_eq!(e["PHP_INI_SCAN_DIR"], "");
    let e = env_for(Some(&php), None);
    assert_eq!(e["PHPRC"], config::folder_php_ini(&php, false));
    assert!(Path::new(&e["PHPRC"]).ends_with(Path::new("etc").join("php").join("php-8.3@x")));
    assert!(env_for(None, None).is_empty());

    let e = Layanan::env_php_cgi_profil(&php, None);
    assert_eq!((e["PHP_FCGI_MAX_REQUESTS"].as_str(), e["PHP_FCGI_CHILDREN"].as_str()), ("0", "4"));
    let mut k = config::Kolam::baru(php.clone(), vec!["mbstring".into()], Vec::new(), Vec::new());
    k.folder_ini = "/kolam".into();
    let e = Layanan::env_php_cgi_kolam(&k);
    assert_eq!((e["PHP_FCGI_MAX_REQUESTS"].as_str(), e["PHP_FCGI_CHILDREN"].as_str()), ("0", "2"));
    assert_eq!(e["PHPRC"], "/kolam");
    assert_eq!(e["PHP_INI_SCAN_DIR"], "");
}

#[cfg(windows)]
#[test]
fn kode_akhir_sesi_bukan_mati_sendiri() {
    // 0x40010004 = dimatikan Windows saat log off/restart (nilai di phoron.log).
    assert!(dimatikan_akhir_sesi(1073807364));
    assert!(!dimatikan_akhir_sesi(0));
    assert!(!dimatikan_akhir_sesi(1));
    // Crash sungguhan (0xC0000005) tetap dinyalakan ulang.
    assert!(!dimatikan_akhir_sesi(0xC000_0005u32 as i32));
}

/// macOS: SIGTERM/SIGHUP (log out, launchd) = akhir sesi; SIGKILL dan crash
/// tetap dinyalakan ulang. Proses yang mati karena sinyal dilaporkan dengan
/// nama sinyalnya, bukan -1.
#[cfg(unix)]
#[test]
fn kode_akhir_sesi_bukan_mati_sendiri() {
    use std::os::unix::process::ExitStatusExt;
    let p = proses_palsu("php-cgi");
    for (sinyal, akhir) in [(libc::SIGTERM, true), (libc::SIGHUP, true), (libc::SIGKILL, false), (libc::SIGSEGV, false), (0, false)] {
        p.sinyal.store(sinyal, Ordering::SeqCst);
        assert_eq!(akhir_sesi(&p), akhir, "sinyal {sinyal}");
    }
    // Status mentah wait(): 9 = dibunuh SIGKILL; 0x0100 = exit(1).
    let s = std::process::ExitStatus::from_raw(9);
    assert_eq!(urai_status(Some(s)), (-1, libc::SIGKILL));
    assert_eq!(teks_kode(-1, libc::SIGKILL), "SIGKILL");
    assert_eq!(teks_kode(-1, libc::SIGTERM), "SIGTERM");
    assert_eq!(teks_kode(-1, 77), "sinyal 77");
    assert_eq!(urai_status(Some(std::process::ExitStatus::from_raw(0x0100))), (1, 0));
    assert_eq!(teks_kode(1, 0), "1");
    assert_eq!(urai_status(None), (-1, 0));
}

#[test]
fn berkas_pid_web_dihapus() {
    let (_g, d) = paths::sandbox_uji("svc-pid");
    let tmp = paths::tmp();
    fs::create_dir_all(&tmp).unwrap();
    fs::write(tmp.join("httpd.pid"), "123").unwrap();
    fs::write(tmp.join("nginx.pid"), "9").unwrap();
    fs::write(tmp.join("lain.txt"), "x").unwrap();
    web::hapus_berkas_pid();
    assert!(!tmp.join("httpd.pid").exists());
    assert!(!tmp.join("nginx.pid").exists());
    assert!(tmp.join("lain.txt").exists(), "berkas lain di tmp ikut terhapus");
    // Sudah tidak ada: didiamkan.
    web::hapus_berkas_pid();
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn batas_bangkit_per_menit() {
    let t0 = Instant::now();
    let mut v = Vec::new();
    assert!(boleh_bangkit(&mut v, t0));
    assert!(boleh_bangkit(&mut v, t0 + Duration::from_secs(1)));
    assert!(boleh_bangkit(&mut v, t0 + Duration::from_secs(2)));
    assert!(!boleh_bangkit(&mut v, t0 + Duration::from_secs(3)), "keempat dalam semenit ditolak");
    assert_eq!(v.len(), 3);
    // Yang pertama sudah lewat semenit: satu jatah kembali.
    assert!(boleh_bangkit(&mut v, t0 + Duration::from_secs(61)));
    assert!(!boleh_bangkit(&mut v, t0 + Duration::from_secs(61)));
}

#[test]
fn init_berhasil_hanya_bila_tuntas() {
    let d = std::env::temp_dir().join(format!("phoron-rs-svc-init-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(d.join("mysql")).unwrap();
    let dd = jalur(&d);
    let r = |kode: i32, habis: bool| RunResult { exit_code: kode, timed_out: habis, ..RunResult::default() };
    assert!(init_berhasil(&r(0, false), &dd));
    assert!(!init_berhasil(&r(0, true), &dd), "terputus selalu gagal");
    // Folder mysql\ saja tidak cukup.
    assert!(!init_berhasil(&r(1, false), &dd));
    assert!(!tabel_sistem_ada(&dd));
    fs::write(d.join("mysql").join("global_priv.MAD"), b"").unwrap();
    assert!(init_berhasil(&r(1, false), &dd), "MariaDB yang keluar bukan 0 sesudah selesai");
    fs::remove_file(d.join("mysql").join("global_priv.MAD")).unwrap();
    fs::write(d.join("mysql.ibd"), b"").unwrap();
    assert!(tabel_sistem_ada(&dd));
    assert!(!init_berhasil(&r(1, true), &dd));
    let _ = fs::remove_dir_all(&d);
}

/// "mysql_install_db" palsu yang selalu gagal di folder bin paket `akar`.
/// Windows: findstr dengan argumen asing. macOS: skrip `mariadb-install-db`
/// yang keluar 1 (nama itu juga yang membuat paketnya dikenali MariaDB).
fn install_db_palsu(akar: &Path) {
    let bin = akar.join("bin");
    fs::create_dir_all(&bin).unwrap();
    #[cfg(windows)]
    {
        let sistem = std::env::var("SystemRoot").unwrap();
        fs::copy(Path::new(&sistem).join("System32").join("findstr.exe"), bin.join("mysql_install_db.exe")).unwrap();
    }
    #[cfg(unix)]
    skrip(&bin, "mariadb-install-db", "echo \"gagal palsu: $*\" >&2\nexit 1");
}

#[test]
fn init_gagal_dipindah() {
    let (_g, d) = paths::sandbox_uji("svc-initgagal");
    let akar = d.join("bin").join("mariadb-palsu");
    install_db_palsu(&akar);
    let m = BinPackage::baru(BinKind::MySql, "mariadb-palsu", &jalur(&akar), "10.4.0");
    let p = Profile { mysql_id: m.id.clone(), mysql_port: port_bebas() as i32, ..Profile::default() };
    config::write_my_ini(&p, &m, false).unwrap();
    let data_dir = config::mysql_data_dir(&m);

    let (l, r) = rekam();
    assert!(!l.start_db(&p, Some(&m)));
    let s = l.status();
    assert_eq!(s.db, ServiceState::Gagal);
    assert_eq!(s.galat_db.unwrap().kunci, "Gagal menyiapkan folder data{0}:\n{1}");
    assert!(!Path::new(&data_dir).exists(), "sisa init gagal tidak dipindah");
    let sisih: Vec<_> = fs::read_dir(paths::data())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("mariadb-palsu.gagal-"))
        .collect();
    assert_eq!(sisih.len(), 1);
    assert!(ada_log(&r, "Sisa percobaan yang gagal dipindah ke"));
    assert!(ada_log(&r, "Folder data mariadb-palsu belum ada"));

    // Folder yang sudah berisi sesuatu bukan buatan kita: tidak dipindah.
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(Path::new(&data_dir).join("punya-orang.txt"), b"x").unwrap();
    assert!(!l.start_db(&p, Some(&m)));
    assert!(Path::new(&data_dir).join("punya-orang.txt").is_file());
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn exe_hilang_berakhir_gagal() {
    let (_g, d) = paths::sandbox_uji("svc-exehilang");
    let ap = BinPackage::baru(BinKind::Apache, "httpd-hilang", &jalur(&d.join(r"bin\httpd-hilang")), "2.4.54");
    let p = Profile { apache_id: ap.id.clone(), http_port: port_bebas() as i32, ..Profile::default() };
    let (l, r) = rekam();
    for _ in 0..2 {
        // Kedua kalinya juga harus berjalan: start yang gagal tidak boleh
        // tertinggal sebagai "start yang masih berjalan".
        assert!(!l.start_web(&p, Some(&ap), None, &config::Hasil::default()));
        let s = l.status();
        assert_eq!(s.web, ServiceState::Gagal, "tersangkut di {:?}", s.web);
        assert_eq!(s.galat_web.unwrap().kunci, "Web server tidak bisa dinyalakan: {0}");
    }
    assert_eq!(hitung_log(&r, "Web server tidak bisa dinyalakan: "), 2);
    // Kabar: Menyalakan lalu Gagal.
    let urut: Vec<ServiceState> = kunci(&r)
        .iter()
        .filter_map(|x| match x {
            Peristiwa::Status(s) => Some(s.web),
            _ => None,
        })
        .collect();
    assert_eq!(urut, vec![ServiceState::Menyalakan, ServiceState::Gagal, ServiceState::Menyalakan, ServiceState::Gagal]);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn port_terpakai_disebut_pemegangnya() {
    let l0 = TcpListener::bind("127.0.0.1:0").unwrap();
    let dipakai = l0.local_addr().unwrap().port();
    let ap = BinPackage::baru(BinKind::Apache, "httpd", r"Z:\tidak-ada", "2.4.54");
    let my = BinPackage::baru(BinKind::MySql, "mysql", r"Z:\tidak-ada", "8.0.30");
    let p = Profile {
        apache_id: "httpd".into(),
        mysql_id: "mysql".into(),
        http_port: dipakai as i32,
        mysql_port: dipakai as i32,
        ..Profile::default()
    };
    let (l, r) = rekam();
    assert!(!l.start_web(&p, Some(&ap), None, &config::Hasil::default()));
    let g = l.status().galat_web.unwrap();
    assert_eq!(g.kunci, "Port {0} sedang dipakai {1} (PID {2}). Matikan dulu aplikasi itu atau ganti port profil.");
    assert_eq!(g.args[0], dipakai.to_string());
    assert_eq!(g.args[2], std::process::id().to_string());

    // HTTPS ikut diperiksa bila config membukanya.
    let q = Profile { http_port: port_bebas() as i32, https_port: dipakai as i32, ..p.clone() };
    let cfg = config::Hasil { ssl_enabled: true, ..config::Hasil::default() };
    assert!(!l.start_web(&q, Some(&ap), None, &cfg));
    assert!(l.status().galat_web.unwrap().kunci.ends_with(" HTTPS memakai port itu, dan Apache menolak start kalau salah satu portnya terpakai."));

    assert!(!l.start_db(&p, Some(&my)));
    assert_eq!(
        l.status().galat_db.unwrap().kunci,
        "Port {0} sedang dipakai {1} (PID {2}). Matikan dulu, atau ubah port MySQL profil ini."
    );
    assert!(ada_log(&r, &format!("Port {dipakai} sedang dipakai")));
    drop(l0);
}

/// "Nyalakan semua" lalu "Matikan semua" selagi MySQL masih menyala: giliran
/// dipotret di awal aksi, Stop menaikkannya, dan start yang datang sesudahnya
/// batal tanpa menyentuh apa pun. Paket web None sengaja: start yang SUNGGUH
/// berjalan berakhir dengan galat "Profil belum menunjuk web server".
#[test]
fn stop_membatalkan_start_yang_belum_antre() {
    let (l, r) = rekam();
    let awal = l.giliran_kini(ServiceKind::Web);
    l.stop_web();
    assert!(!l.start_web_sejak(&Profile::default(), None, None, &config::Hasil::default(), Some(awal)));
    assert_eq!(l.web_state(), ServiceState::Berhenti);
    assert!(l.status().galat_web.is_none());

    let kini = l.giliran_kini(ServiceKind::Web);
    assert!(!l.start_web_sejak(&Profile::default(), None, None, &config::Hasil::default(), Some(kini)));
    assert_eq!(l.status().galat_web.unwrap().kunci, "Profil belum menunjuk web server.");

    let awal_db = l.giliran_kini(ServiceKind::Db);
    l.stop_db(None, None);
    assert!(!l.start_db_sejak(&Profile::default(), None, Some(awal_db)));
    assert!(!ada_log(&r, "Profil belum menunjuk versi MySQL."));
}

#[test]
fn tanpa_paket_dan_stop_tanpa_proses() {
    let (l, r) = rekam();
    assert!(!l.start_web(&Profile::default(), None, None, &config::Hasil::default()));
    assert_eq!(l.status().galat_web.unwrap().kunci, "Profil belum menunjuk web server.");
    // MySQL tanpa paket: dikeluhkan, keadaan tidak diubah.
    assert!(!l.start_db(&Profile::default(), None));
    assert_eq!(l.db_state(), ServiceState::Berhenti);
    assert!(ada_log(&r, "Profil belum menunjuk versi MySQL."));

    l.stop_db(None, None);
    assert_eq!(l.db_state(), ServiceState::Berhenti);
    assert!(!ada_log(&r, "Meminta MySQL berhenti"));
    l.stop_web();
    let s = status_terakhir(&r).unwrap();
    assert_eq!(s.web, ServiceState::Berhenti);
    assert!(s.galat_web.is_none(), "galat lama ikut terhapus saat berhenti");
    assert!(ada_log(&r, "Web server dimatikan."));
    l.stop_all();
    assert_eq!((l.web_state(), l.db_state()), (ServiceState::Berhenti, ServiceState::Berhenti));
}

#[test]
fn event_mysql_yang_tidak_ada() {
    assert!(!minta_mysql_berhenti(std::process::id()));
    assert!(!minta_mysql_berhenti(u32::MAX - 3));
}

#[test]
fn sisa_tidak_dicari_saat_layanan_jalan() {
    let l0 = TcpListener::bind("127.0.0.1:0").unwrap();
    let dipakai = l0.local_addr().unwrap().port();
    let p = Profile { apache_id: "httpd".into(), http_port: dipakai as i32, ..Profile::default() };
    let (l, _r) = rekam();
    // Pemegang port ini proses uji, bukan proses jenis milik Phoron.
    assert!(l.sisa_proses(&p, false).is_empty());
    assert!(l.hentikan_sisa(&p, None, false).is_empty());
    assert!(!port::is_free(dipakai), "proses yang bukan milik Phoron tidak boleh disentuh");
    l.ubah(ServiceKind::Db, ServiceState::Jalan, None);
    assert!(l.sisa_proses(&p, false).is_empty());
    drop(l0);
}

#[test]
fn ekor_log_apache_tanpa_baris_kosong() {
    let (_g, d) = paths::sandbox_uji("svc-ekor");
    assert_eq!(web::ekor_log_apache(6), "");
    let mut isi = Vec::new();
    for i in 1..=8 {
        isi.extend_from_slice(format!("baris {i}\r\n").as_bytes());
    }
    isi.extend_from_slice(b"  \r\n\xff\xfe rusak\r\n");
    fs::write(paths::logs().join("apache-error.log"), &isi).unwrap();
    let e = web::ekor_log_apache(6);
    assert_eq!(e, "baris 5\r\nbaris 6\r\nbaris 7\r\nbaris 8\r\n\u{fffd}\u{fffd} rusak");
    let _ = fs::remove_dir_all(&d);
}

// ------------------------------------------------------------ uji nyata

/// Apache + PHP 8.1 (mod_php) dari Laragon: halaman PHP lewat HTTP, dua start
/// serentak = satu httpd, httpd yang dibunuh dari luar = Gagal, stop bersih.
#[test]
fn nyata_apache_php() {
    let (Some(ap), Some(php)) = (paket(APACHE), paket(PHP81)) else {
        eprintln!("dilewati: paket Laragon tidak ada");
        return;
    };
    let (_g, d) = paths::sandbox_uji("svc-apache");
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = profil_web(&d, "apache", &ap, &php);
    // Log akses MENYALA: ditulis ke logs Phoron, bukan ke logs\ paket.
    let opsi = Opsi { log_akses: true, ..opsi_uji() };
    let cfg = config::build(&p, Some(&php), Some(&ap), None, None, &[], &opsi, Vec::new()).unwrap();
    assert!(!cfg.php_fastcgi, "PHP 8.1 TS memakai mod_php");
    let port = p.http_port as u16;

    let (l, r) = rekam();
    // Dua start serentak: yang kedua menunggu yang pertama.
    let l2 = l.clone();
    let (p2, ap2, php2, cfg2) = (p.clone(), ap.clone(), php.clone(), cfg.clone());
    let t = std::thread::spawn(move || l2.start_web(&p2, Some(&ap2), Some(&php2), &cfg2));
    let a = l.start_web(&p, Some(&ap), Some(&php), &cfg);
    let b = t.join().unwrap();
    assert!(a && b, "log: {:#?}", log(&r));
    assert_eq!(hitung_log(&r, "Apache 2.4.54 jalan di port"), 1, "dua start melahirkan dua httpd");
    assert_eq!(l.web_state(), ServiceState::Jalan);

    let halaman = ambil(port, "/uji.php").unwrap_or_default();
    assert!(halaman.contains("phoron-uji 8.1.10 apache2handler"), "halaman: {halaman}");
    let akses = paths::logs().join("apache-access.log");
    assert!(
        tunggu(|| fs::read_to_string(&akses).is_ok_and(|s| s.contains("GET /uji.php")), 5000),
        "log akses tidak ditulis ke logs Phoron"
    );

    // Mati sendiri sesudah jalan: dibunuh dari luar.
    let pid = l.web_pid();
    assert!(pid > 0);
    shell::kill_tree(pid);
    assert!(tunggu(|| l.web_state() == ServiceState::Gagal, 10_000));
    assert_eq!(l.status().galat_web.unwrap().kunci, "{0} berhenti sendiri (kode {1}). Lihat logs\\apache-error.log.");
    assert_eq!(l.web_pid(), 0);

    // Nyala lagi, lalu stop yang disengaja: TIDAK dilaporkan berhenti sendiri.
    assert!(l.start_web(&p, Some(&ap), Some(&php), &cfg));
    assert!(ambil(port, "/uji.php").unwrap_or_default().contains("phoron-uji"));
    let pid = l.web_pid();
    let mut proses = vec![pid];
    proses.extend(process_job::keturunan(pid));
    let proses: Vec<_> = proses.into_iter().map(|p| (p, lahir(p))).collect();
    l.stop_web();
    assert_eq!(l.web_state(), ServiceState::Berhenti);
    // Beri pengawas waktu untuk (keliru) melapor sebelum log-nya dihitung.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(hitung_log(&r, "berhenti sendiri"), 1, "stop yang disengaja dilaporkan berhenti sendiri");
    pastikan_mati(&proses, 5000);
    assert!(tunggu(|| port::is_free(port), 5000));
    assert_eq!(status_terakhir(&r).unwrap().web, ServiceState::Berhenti);
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

/// Penunggu yang longgar tetap harus menangkap proses yang sungguh tertinggal.
#[cfg(windows)]
#[test]
fn pastikan_mati_menangkap_yang_tertinggal() {
    let mut anak = std::process::Command::new("ping")
        .args(["-n", "30", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let pid = anak.id();
    let asli = (pid, lahir(pid));
    let hasil = std::panic::catch_unwind(|| pastikan_mati(&[asli], 200));
    // PID yang sama dengan waktu lahir lain = proses lain: dihitung mati.
    let dipakai_ulang = std::panic::catch_unwind(|| pastikan_mati(&[(pid, Some(1))], 200));
    let _ = anak.kill();
    let _ = anak.wait();
    let pesan = *hasil.expect_err("proses yang masih hidup lolos").downcast::<String>().unwrap();
    assert!(pesan.contains(&pid.to_string()) && pesan.to_lowercase().contains("ping.exe"), "{pesan}");
    assert!(dipakai_ulang.is_ok());
    pastikan_mati(&[asli], 5000);
}

/// Stop datang di tengah start (selama jeda pemeriksaan): start mundur diam,
/// tidak ada "berhenti seketika", tidak ada httpd yang tertinggal.
#[test]
fn nyata_stop_di_tengah_start() {
    let (Some(ap), Some(php)) = (paket(APACHE), paket(PHP81)) else { return };
    let (_g, d) = paths::sandbox_uji("svc-tengah");
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = profil_web(&d, "apache", &ap, &php);
    let cfg = config::build(&p, Some(&php), Some(&ap), None, None, &[], &opsi_uji(), Vec::new()).unwrap();
    let (l, r) = rekam();
    for jeda in [50u64, 900] {
        let l2 = l.clone();
        let (p2, ap2, php2, cfg2) = (p.clone(), ap.clone(), php.clone(), cfg.clone());
        let t = std::thread::spawn(move || l2.start_web(&p2, Some(&ap2), Some(&php2), &cfg2));
        // 50 ms: di tengah httpd -t. 900 ms: biasanya sesudah httpd lahir.
        // Stop harus datang SESUDAH start mulai; stop yang mendahuluinya
        // memang tidak membatalkan apa pun.
        assert!(tunggu(|| l.web_state() == ServiceState::Menyalakan, 10_000));
        if jeda > 100 {
            assert!(tunggu(|| l.web_pid() != 0, 10_000), "httpd tidak pernah lahir");
        } else {
            std::thread::sleep(Duration::from_millis(jeda));
        }
        l.stop_web();
        let hasil = t.join().unwrap();
        assert!(!hasil, "start tetap melapor berhasil sesudah stop (jeda {jeda})");
        assert_eq!(l.web_state(), ServiceState::Berhenti);
        assert!(tunggu(|| port::is_free(p.http_port as u16), 5000), "Apache tetap hidup sesudah stop");
    }
    assert!(!ada_log(&r, "berhenti seketika"));
    assert!(!ada_log(&r, "berhenti sendiri"));
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

/// Config rusak ditolak `httpd -t` sebelum httpd dilahirkan.
#[test]
fn nyata_config_ditolak() {
    let (Some(ap), Some(php)) = (paket(APACHE), paket(PHP81)) else { return };
    let (_g, d) = paths::sandbox_uji("svc-tolak");
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = profil_web(&d, "apache", &ap, &php);
    let cfg = config::build(&p, Some(&php), Some(&ap), None, None, &[], &opsi_uji(), Vec::new()).unwrap();
    let conf = cfg.httpd_conf.clone().unwrap();
    let mut isi = fs::read_to_string(&conf).unwrap();
    isi.push_str("\r\nDirektifNgawur On\r\n");
    fs::write(&conf, isi).unwrap();
    let (l, _r) = rekam();
    assert!(!l.start_web(&p, Some(&ap), Some(&php), &cfg));
    let g = l.status().galat_web.unwrap();
    assert_eq!(g.kunci, "Konfigurasi Apache ditolak:\r\n{0}{1}");
    assert!(g.args[0].contains("DirektifNgawur"), "keluaran httpd -t: {}", g.args[0]);
    assert_eq!(l.web_pid(), 0);
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

/// Stop lalu Start cepat selagi start lama masih di `httpd -t`: start baru
/// TIDAK memakai ulang hasil start yang dibatalkan, jadi Apache akhirnya
/// jalan. Dulu start kedua menerima `false` milik yang pertama.
#[test]
fn nyata_stop_lalu_start_cepat() {
    let (Some(ap), Some(php)) = (paket(APACHE), paket(PHP81)) else { return };
    let (_g, d) = paths::sandbox_uji("svc-stopstart");
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = profil_web(&d, "apache", &ap, &php);
    let cfg = config::build(&p, Some(&php), Some(&ap), None, None, &[], &opsi_uji(), Vec::new()).unwrap();
    let (l, r) = rekam();
    let l2 = l.clone();
    let (p2, ap2, php2, cfg2) = (p.clone(), ap.clone(), php.clone(), cfg.clone());
    let t = std::thread::spawn(move || l2.start_web(&p2, Some(&ap2), Some(&php2), &cfg2));
    assert!(tunggu(|| l.web_state() == ServiceState::Menyalakan, 10_000));
    std::thread::sleep(Duration::from_millis(30));
    l.stop_web();
    // Start baru selagi start lama mungkin belum selesai berbenah.
    let baru = l.start_web(&p, Some(&ap), Some(&php), &cfg);
    assert!(!t.join().unwrap(), "start yang dibatalkan melapor berhasil");
    assert!(baru, "start sesudah stop tidak menyalakan apa pun: {:#?}", log(&r));
    assert_eq!(l.web_state(), ServiceState::Jalan);
    assert!(ambil(p.http_port as u16, "/uji.php").unwrap_or_default().contains("phoron-uji"));
    assert_eq!(hitung_log(&r, "Apache 2.4.54 jalan di port"), 1);
    l.stop_web();
    assert!(tunggu(|| port::is_free(p.http_port as u16), 5000));
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

/// Badan start yang panik (daemon memakai panic=unwind) tidak meninggalkan
/// Menyalakan selamanya, dan start berikutnya tidak menunggu selamanya.
#[test]
fn panik_di_start_berakhir_gagal() {
    let (l, r) = rekam();
    for jenis in [ServiceKind::Web, ServiceKind::Db] {
        let l2 = l.clone();
        let hasil = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            l2.antre(jenis, None, |_| {
                l2.ubah(jenis, ServiceState::Menyalakan, None);
                panic!("panik uji");
            })
        }));
        assert!(hasil.is_err());
        let s = l.status();
        let (state, galat) = match jenis {
            ServiceKind::Web => (s.web, s.galat_web),
            ServiceKind::Db => (s.db, s.galat_db),
        };
        assert_eq!(state, ServiceState::Gagal, "{jenis:?} tertinggal di {state:?}");
        assert!(galat.unwrap().kunci.ends_with("tidak bisa dinyalakan karena galat di dalam Phoron."));
        // Start berikutnya berjalan (tidak menunggu Mulai yang tak pernah selesai).
        let (tx, rx) = mpsc::channel();
        let l3 = l.clone();
        std::thread::spawn(move || {
            let _ = tx.send(l3.antre(jenis, None, |_| Ok(true)));
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(true), "start sesudah panik macet");
    }
    assert!(ada_log(&r, "MySQL tidak bisa dinyalakan karena galat di dalam Phoron."));
}

/// Start yang dibatalkan stop tidak dipakai ulang, start pada giliran yang
/// sama dipakai ulang.
#[test]
fn start_basi_tidak_dipakai_ulang() {
    let (l, _r) = rekam();
    let (mulai_tx, mulai_rx) = mpsc::channel();
    let (lepas_tx, lepas_rx) = mpsc::channel::<()>();
    let l1 = l.clone();
    let t1 = std::thread::spawn(move || {
        l1.antre(ServiceKind::Web, None, |_| {
            mulai_tx.send(()).unwrap();
            lepas_rx.recv().unwrap();
            Ok(false)
        })
    });
    mulai_rx.recv().unwrap();
    // Giliran sama: menunggu dan menerima hasil start pertama.
    let l2 = l.clone();
    let t2 = std::thread::spawn(move || l2.antre(ServiceKind::Web, None, |_| Ok(true)));
    std::thread::sleep(Duration::from_millis(100));
    // Sesudah stop: start baru menunggu yang lama berbenah, lalu jalan sendiri.
    l.naikkan_giliran(ServiceKind::Web);
    let l3 = l.clone();
    let t3 = std::thread::spawn(move || l3.antre(ServiceKind::Web, None, |_| Ok(true)));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!t3.is_finished(), "start baru tidak menunggu start lama selesai berbenah");
    lepas_tx.send(()).unwrap();
    assert!(!t1.join().unwrap());
    assert!(!t2.join().unwrap(), "start pada giliran yang sama tidak memakai ulang hasilnya");
    assert!(t3.join().unwrap(), "start sesudah stop memakai ulang hasil start yang dibatalkan");
}

/// Penanda init yang tertinggal (daemon mati di tengah init): folder data
/// setengah jadi TIDAK dianggap siap, sisanya disisihkan dulu.
#[test]
fn init_terputus_tidak_dianggap_siap() {
    let (_g, d) = paths::sandbox_uji("svc-initputus");
    let akar = d.join("bin").join("mariadb-palsu");
    install_db_palsu(&akar);
    let m = BinPackage::baru(BinKind::MySql, "mariadb-palsu", &jalur(&akar), "10.4.0");
    let p = Profile { mysql_id: m.id.clone(), mysql_port: port_bebas() as i32, ..Profile::default() };
    config::write_my_ini(&p, &m, false).unwrap();
    let data_dir = config::mysql_data_dir(&m);
    // Sisa init yang terputus: folder mysql\ sudah ada, penanda masih ada.
    fs::create_dir_all(Path::new(&data_dir).join("mysql")).unwrap();
    fs::write(db::penanda_init(&data_dir), "1").unwrap();
    let (l, r) = rekam();
    assert!(!l.start_db(&p, Some(&m)));
    assert!(ada_log(&r, "Penyiapan folder data sebelumnya terputus sebelum selesai."), "{:#?}", log(&r));
    assert!(ada_log(&r, "Folder data mariadb-palsu belum ada"), "folder setengah jadi dikira siap");
    // Dua sisa (yang terputus dan yang baru gagal) disisihkan, tidak berebut nama.
    let sisih = fs::read_dir(paths::data())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("mariadb-palsu.gagal-"))
        .count();
    assert_eq!(sisih, 2, "{:#?}", log(&r));
    assert!(!db::penanda_init(&data_dir).exists());
    let _ = fs::remove_dir_all(&d);
}

/// Nginx + php-cgi FastCGI + satu kolam PHP 7.4 per situs. php-cgi yang
/// dibunuh dari luar dinyalakan ulang. Nginx dijalankan LANGSUNG dari folder
/// Laragon (tidak disalin): awalannya (`-p`) folder Phoron, jadi logs dan
/// temp-nya tidak menulisi folder paket.
#[test]
fn nyata_nginx_fastcgi_bangkit() {
    let (Some(ng), Some(php)) = (paket(NGINX), paket(PHP81)) else { return };
    let php74 = php74_laragon().and_then(|d| paket(&d));
    if !port::is_free(config::FASTCGI_PORT as u16) || !port::is_free(config::FASTCGI_PORT as u16 + 1) {
        eprintln!("dilewati: port FastCGI 9123/9124 dipakai");
        return;
    }
    let (_g, d) = paths::sandbox_uji("svc-nginx");
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = profil_web(&d, "nginx", &ng, &php);
    let www = d.join("www");
    let mut kolam = Vec::new();
    let mut situs = Vec::new();
    if let Some(k) = &php74 {
        let lama = www.join("lama");
        fs::create_dir_all(&lama).unwrap();
        fs::write(lama.join("index.php"), "<?php echo 'kolam ' . PHP_VERSION;").unwrap();
        let s = Site {
            folder: "lama".into(),
            path: jalur(&lama),
            host_name: "lama.test".into(),
            root: jalur(&www),
            doc_root: jalur(&lama),
            ..Site::default()
        };
        situs.push(s.clone());
        kolam.push(config::Kolam::baru(k.clone(), Vec::new(), Vec::new(), vec![s]));
    }
    let cfg = config::build(&p, Some(&php), None, None, Some(&ng), &situs, &opsi_uji(), kolam).unwrap();
    let port = p.http_port as u16;
    let (l, r) = rekam();
    assert!(l.start_web(&p, Some(&ng), Some(&php), &cfg), "log: {:#?}", log(&r));
    assert!(ada_log(&r, "php-cgi (FastCGI) jalan di 127.0.0.1:9123."));
    let halaman = ambil(port, "/uji.php").unwrap_or_default();
    assert!(halaman.contains("phoron-uji 8.1.10 cgi-fcgi"), "halaman: {halaman}");
    if let Some(v74) = php74.as_ref().map(|x| x.version.clone()) {
        assert_eq!(cfg.kolam.len(), 1);
        assert!(ada_log(&r, &format!("PHP {v74} jalan di 127.0.0.1:9124 untuk lama.")), "log: {:#?}", log(&r));
        let h = ambil(port, "/lama/index.php").unwrap_or_default();
        assert!(h.contains(&format!("kolam {v74}")), "halaman kolam: {h}");
    }

    // php-cgi profil dibunuh dari luar: dinyalakan ulang, halaman pulih.
    let fcgi_lama = l.data().fcgi.as_ref().map(|p| p.pid).unwrap();
    shell::kill_tree(fcgi_lama);
    assert!(
        tunggu(|| l.data().fcgi.as_ref().is_some_and(|p| p.pid != fcgi_lama && !p.keluar()), 10_000),
        "log: {:#?}",
        log(&r)
    );
    assert!(ada_log(&r, "php-cgi berhenti sendiri (kode 1) - dinyalakan ulang."));
    assert!(tunggu(|| ambil(port, "/uji.php").unwrap_or_default().contains("phoron-uji"), 5000));
    assert_eq!(l.web_state(), ServiceState::Jalan, "php-cgi yang mati tidak boleh menggagalkan web server");

    let pids: Vec<u32> = std::iter::once(l.web_pid()).chain(l.php_cgi_pid()).collect();
    l.stop_web();
    assert!(tunggu(|| pids.iter().all(|p| !process_job::masih_hidup(*p)), 5000));
    assert!(l.php_cgi_pid().is_empty());
    assert!(tunggu(|| port::is_free(port) && port::is_free(9123) && port::is_free(9124), 5000));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!ada_log(&r, "nginx berhenti sendiri"));
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

/// Jalankan satu kueri lewat mysql.exe paket itu.
fn kueri(m: &BinPackage, port: u16, sql: &str) -> String {
    #[cfg(windows)]
    let exe = jalur(&Path::new(&m.path).join(r"bin\mysql.exe"));
    #[cfg(unix)]
    let exe = exe_paket(&m.path, &["bin/mysql", "bin/mariadb"]);
    let r = shell::run(
        &exe,
        &format!("--protocol=tcp -h 127.0.0.1 --port={port} -u root -N -B -e \"{sql}\""),
        Some(Path::new(&m.path)),
        20_000,
        None,
        None,
    )
    .unwrap();
    r.all()
}

#[test]
fn nyata_mysql_init_dan_rapi() {
    uji_mysql_init_dan_rapi(MYSQL8);
}

#[test]
fn nyata_mysql57_init_dan_rapi() {
    uji_mysql_init_dan_rapi(MYSQL57);
}

/// MySQL Laragon dari folder data kosong di sandbox: init, SELECT VERSION(),
/// lalu stop RAPI ("Shutdown complete" di mysql-error.log).
fn uji_mysql_init_dan_rapi(dir: &str) {
    let Some(m) = paket(dir) else {
        eprintln!("dilewati: {dir} tidak ada");
        return;
    };
    let (_g, d) = paths::sandbox_uji(&format!("svc-mysql-{}", m.version));
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = Profile { name: "Uji MySQL".into(), mysql_id: m.id.clone(), mysql_port: port_bebas() as i32, ..Profile::default() };
    let cfg = config::build(&p, None, None, Some(&m), None, &[], &opsi_uji(), Vec::new()).unwrap();
    assert!(cfg.my_ini.is_some());
    let port = p.mysql_port as u16;
    let data_dir = config::mysql_data_dir(&m);
    assert!(data_dir.starts_with(&jalur(&d)), "folder data di luar sandbox: {data_dir}");

    let (l, r) = rekam();
    assert!(l.start_db(&p, Some(&m)), "log: {:#?}", log(&r));
    assert!(ada_log(&r, "Basis data siap. Pengguna: root, tanpa kata sandi."));
    assert!(tabel_sistem_ada(&data_dir));
    assert_eq!(config::pemilik_data(&data_dir).as_deref(), Some(m.path.as_str()));
    let v = kueri(&m, port, "SELECT VERSION()");
    assert!(v.contains(&m.version), "SELECT VERSION(): {v}");

    // Start kedua saat sudah jalan: langsung benar, tidak ada mysqld kedua.
    let pid = l.db_pid();
    assert!(l.start_db(&p, Some(&m)));
    assert_eq!(l.db_pid(), pid);

    l.stop_db(Some(&p), Some(&m));
    assert_eq!(l.db_state(), ServiceState::Berhenti);
    assert!(ada_log(&r, "Meminta MySQL berhenti dengan rapi..."));
    assert!(!ada_log(&r, "dimatikan paksa"), "log: {:#?}", log(&r));
    std::thread::sleep(Duration::from_millis(500));
    assert!(!ada_log(&r, "MySQL berhenti sendiri"), "penghentian rapi dilaporkan berhenti sendiri");
    let isi_log = String::from_utf8_lossy(&fs::read(mysql_error_log()).unwrap()).into_owned();
    assert!(isi_log.contains("Shutdown complete"), "mysqld tidak berhenti rapi");
    assert!(!process_job::masih_hidup(pid));

    // Nyala lagi dari folder data yang sudah ada, lalu stop_all: tetap rapi.
    assert!(l.start_db(&p, Some(&m)));
    assert!(!ada_log(&r, "Gagal menyiapkan"));
    l.stop_all();
    assert!(ada_log(&r, "MySQL dimatikan dengan rapi."));
    assert_eq!(status_terakhir(&r).unwrap().db, ServiceState::Berhenti);
    assert!(tunggu(|| port::is_free(port), 5000));
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn nyata_mysql_klien_bawaan() {
    uji_klien_bawaan(MYSQL8);
}

#[test]
fn nyata_mysql57_klien_bawaan() {
    uji_klien_bawaan(MYSQL57);
}

/// Klien protokol bawaan (`mysql_klien`) terhadap mysqld sungguhan: masuk
/// tanpa sandi (ALTER USER), sandi salah ditolak dan server tetap hidup, sandi
/// benar -> SHUTDOWN rapi. Di MySQL 8 root ber-plugin caching_sha2_password
/// dan ALTER USER mengosongkan cache-nya, jadi kedua percobaan bersandi
/// menempuh full auth (kunci publik RSA + OAEP).
fn uji_klien_bawaan(dir: &str) {
    let Some(m) = paket(dir) else {
        eprintln!("dilewati: {dir} tidak ada");
        return;
    };
    let (_g, d) = paths::sandbox_uji(&format!("svc-mysql-klien-{}", m.version));
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = Profile { name: "Uji MySQL".into(), mysql_id: m.id.clone(), mysql_port: port_bebas() as i32, ..Profile::default() };
    config::build(&p, None, None, Some(&m), None, &[], &opsi_uji(), Vec::new()).unwrap();
    let port = p.mysql_port as u16;
    let (l, r) = rekam();
    assert!(l.start_db(&p, Some(&m)), "log: {:#?}", log(&r));
    let pid = l.db_pid();

    let sandi = "Sandi-uji_1";
    crate::mysql_klien::jalankan(port, "root", "", &format!("ALTER USER 'root'@'localhost' IDENTIFIED BY '{sandi}'"))
        .expect("masuk tanpa sandi + ALTER USER");
    let salah = crate::mysql_klien::shutdown(port, "root", "keliru");
    assert!(salah.as_ref().is_err_and(|e| e.contains("1045")), "sandi salah: {salah:?}");
    assert!(process_job::masih_hidup(pid), "mysqld mati walau sandinya salah");

    crate::mysql_klien::shutdown(port, "root", sandi).expect("SHUTDOWN dengan sandi benar");
    assert!(tunggu(|| !process_job::masih_hidup(pid), 20_000), "mysqld tidak berhenti sesudah SHUTDOWN");
    let isi_log = String::from_utf8_lossy(&fs::read(mysql_error_log()).unwrap()).into_owned();
    assert!(isi_log.contains("Shutdown complete"), "mysqld tidak berhenti rapi");

    l.stop_db(Some(&p), Some(&m));
    assert!(tunggu(|| port::is_free(port), 5000));
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

/// Stop lalu Start cepat selagi `mysqld --initialize` masih berjalan: init
/// dibatalkan (prosesnya mati, terikat Job), folder setengah jadinya
/// disisihkan, dan start baru menyiapkan folder dari awal lalu Jalan. Dulu
/// init tidak bisa dibatalkan dan start baru menerima `false` milik start
/// yang dibatalkan.
#[test]
fn nyata_mysql_stop_lalu_start_saat_init() {
    uji_mysql_stop_lalu_start_saat_init(MYSQL8);
}

#[test]
fn nyata_mysql57_stop_lalu_start_saat_init() {
    uji_mysql_stop_lalu_start_saat_init(MYSQL57);
}

fn uji_mysql_stop_lalu_start_saat_init(dir: &str) {
    let Some(m) = paket(dir) else {
        eprintln!("dilewati: {dir} tidak ada");
        return;
    };
    let (_g, d) = paths::sandbox_uji(&format!("svc-mysql-batal-{}", m.version));
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = Profile { name: "Uji MySQL".into(), mysql_id: m.id.clone(), mysql_port: port_bebas() as i32, ..Profile::default() };
    config::build(&p, None, None, Some(&m), None, &[], &opsi_uji(), Vec::new()).unwrap();
    let data_dir = config::mysql_data_dir(&m);
    let (l, r) = rekam();
    let l2 = l.clone();
    let (p2, m2) = (p.clone(), m.clone());
    let t = std::thread::spawn(move || l2.start_db(&p2, Some(&m2)));
    assert!(tunggu(|| ada_log(&r, "belum ada - menyiapkan basis data awal"), 10_000));
    // Init benar-benar sudah menulis sesuatu ke folder data.
    assert!(tunggu(|| fs::read_dir(&data_dir).is_ok_and(|mut x| x.next().is_some()), 20_000));
    let init = proses_di(&[m.path.as_str()]);
    assert!(!init.is_empty(), "mysqld --initialize tidak terlihat");
    l.stop_db(Some(&p), Some(&m));
    let baru = l.start_db(&p, Some(&m));
    assert!(!t.join().unwrap(), "start yang dibatalkan melapor berhasil");
    assert!(baru, "start sesudah stop tidak menyalakan MySQL: {:#?}", log(&r));
    assert_eq!(l.db_state(), ServiceState::Jalan);
    assert!(ada_log(&r, "Penyiapan folder data dibatalkan."), "{:#?}", log(&r));
    assert!(ada_log(&r, "Sisa percobaan yang gagal dipindah ke"));
    let masih: Vec<&Info> = init.iter().filter(|x| process_job::masih_hidup(x.0)).collect();
    assert!(
        masih.is_empty(),
        "init yang dibatalkan masih hidup: {masih:?}\nproses di paket sekarang: {:?}\nlog: {:#?}",
        proses_di(&[m.path.as_str()]),
        log(&r)
    );
    assert!(!db::penanda_init(&data_dir).exists());
    assert!(kueri(&m, p.mysql_port as u16, "SELECT VERSION()").contains(&m.version));
    l.stop_db(Some(&p), Some(&m));
    assert!(!ada_log(&r, "dimatikan paksa"), "log: {:#?}", log(&r));
    assert!(tunggu(|| port::is_free(p.mysql_port as u16), 5000));
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

/// MariaDB XAMPP: init lewat mysql_install_db, kueri, stop rapi.
#[test]
fn nyata_mariadb_xampp() {
    let Some(m) = paket(XAMPP_MYSQL) else { return };
    let (_g, d) = paths::sandbox_uji("svc-mariadb");
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = Profile { name: "Uji MariaDB".into(), mysql_id: m.id.clone(), mysql_port: port_bebas() as i32, ..Profile::default() };
    config::build(&p, None, None, Some(&m), None, &[], &opsi_uji(), Vec::new()).unwrap();
    let data_dir = config::mysql_data_dir(&m);
    assert!(data_dir.starts_with(&jalur(&d)));
    let (l, r) = rekam();
    assert!(l.start_db(&p, Some(&m)), "log: {:#?}", log(&r));
    let v = kueri(&m, p.mysql_port as u16, "SELECT VERSION()");
    assert!(v.to_lowercase().contains("mariadb"), "SELECT VERSION(): {v}");
    l.stop_db(None, None);
    assert!(!ada_log(&r, "dimatikan paksa"), "log: {:#?}", log(&r));
    assert!(tunggu(|| port::is_free(p.mysql_port as u16), 5000));
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

// ------------------------------------------------------------ penjaga dari uji C#
//
// Uji di bawah ini menggantikan uji C# yang ikut pensiun bersama Core C#
// dalam-proses (UjiBalapLayanan, UjiGagalDiam, UjiKolamBangkit,
// UjiMysqlLambatSiap). Yang C#-nya hanya memeriksa pola teks sumber
// ServiceManager.cs di sini diuji perilakunya.

/// Rujukan proses yang tidak pernah dilahirkan: yang diuji rujukannya, bukan
/// prosesnya. Sudah "keluar", jadi `bunuh` dan `matikan_mysql_rapi` tidak
/// menyentuh PID apa pun.
fn proses_palsu(tag: &str) -> Arc<Proses> {
    Arc::new(Proses {
        pid: 0,
        tag: tag.to_string(),
        resep: None,
        dalam_start: AtomicBool::new(false),
        keluar: AtomicBool::new(true),
        kode: AtomicI32::new(0),
        sinyal: AtomicI32::new(0),
        tunggu: Mutex::new(()),
        cv: Condvar::new(),
    })
}

#[test]
fn lepas_rujukan_hanya_miliknya_dan_hanya_sekali() {
    let (l, _r) = rekam();
    let p = proses_palsu("httpd");
    let lain = proses_palsu("httpd");

    l.data().web = Some(p.clone());
    assert!(!l.lepas_web_jika(&lain), "melepas proses yang bukan miliknya");
    assert!(l.lepas_web_jika(&p));
    assert!(!l.lepas_web_jika(&p), "rujukan yang sudah dilepas dilepas lagi");
    l.data().web = Some(p.clone());
    assert!(l.ambil_lepas_web().is_some_and(|x| Arc::ptr_eq(&x, &p)));
    assert!(l.ambil_lepas_web().is_none(), "ambil-lepas tidak mengosongkan");

    l.data().db = Some(p.clone());
    assert!(!l.lepas_db_jika(&lain));
    assert!(l.lepas_db_jika(&p));
    assert!(!l.lepas_db_jika(&p));
    l.data().db = Some(p.clone());
    assert!(l.ambil_lepas_db().is_some_and(|x| Arc::ptr_eq(&x, &p)));
    assert!(l.ambil_lepas_db().is_none());

    l.data().fcgi = Some(p.clone());
    assert!(!l.lepas_fcgi_jika(&lain));
    assert!(l.lepas_fcgi_jika(&p));
    assert!(!l.lepas_fcgi_jika(&p));

    l.data().kolam = vec![p.clone(), lain.clone()];
    assert!(l.lepas_kolam_jika(&p));
    assert!(!l.lepas_kolam_jika(&p));
    assert_eq!(l.data().kolam.len(), 1);
}

/// Stop di utas daemon dan pengawas kematian proses berebut rujukan yang
/// sama. Dulu keduanya bisa sama-sama menang, dan penghentian yang DISENGAJA
/// ikut dilaporkan "berhenti sendiri".
#[test]
fn hanya_satu_pihak_yang_melepas_rujukan_yang_sama() {
    let (l, _r) = rekam();
    let p = proses_palsu("httpd");
    let (mut ganda, mut kosong) = (0, 0);
    for _ in 0..1000 {
        l.data().web = Some(p.clone());
        let pintu = Arc::new(std::sync::Barrier::new(2));
        let utas: Vec<_> = (0..2)
            .map(|_| {
                let (l, p, pintu) = (l.clone(), p.clone(), pintu.clone());
                std::thread::spawn(move || {
                    pintu.wait(); // berangkat berbarengan
                    l.lepas_web_jika(&p)
                })
            })
            .collect();
        let menang = utas.into_iter().map(|t| t.join().unwrap()).filter(|m| *m).count();
        if menang > 1 {
            ganda += 1;
        }
        if menang == 0 {
            kosong += 1;
        }
    }
    assert_eq!(ganda, 0, "putaran yang menang ganda");
    assert_eq!(kosong, 0, "putaran tanpa pemenang");
}

/// Pengawas yang datang SESUDAH stop melepas rujukannya diam; pengawas yang
/// menemukan rujukannya masih dipegang melapor Gagal.
#[test]
fn pengawas_diam_untuk_penghentian_yang_disengaja() {
    let (l, r) = rekam();
    let p = proses_palsu("httpd");
    l.ubah(ServiceKind::Web, ServiceState::Jalan, None);
    l.data().web = Some(p.clone());
    assert!(l.ambil_lepas_web().is_some()); // stop melepas lebih dulu
    l.proses_mati(&p); // pengawas datang belakangan
    assert_eq!(l.web_state(), ServiceState::Jalan);
    assert!(!ada_log(&r, "berhenti sendiri"));

    l.data().web = Some(p.clone());
    l.proses_mati(&p);
    assert_eq!(l.web_state(), ServiceState::Gagal);
    assert_eq!(hitung_log(&r, "httpd berhenti sendiri (kode 0)"), 1);
    assert!(l.data().web.is_none());
}

#[test]
fn stop_all_mengosongkan_semua_rujukan_dan_mengabarkan_berhenti() {
    let (l, r) = rekam();
    l.data().web = Some(proses_palsu("httpd"));
    l.data().fcgi = Some(proses_palsu("php-cgi"));
    l.data().kolam.push(proses_palsu("php-cgi 7.4"));
    l.data().db = Some(proses_palsu("mysql"));
    l.ubah(ServiceKind::Web, ServiceState::Jalan, None);
    l.ubah(ServiceKind::Db, ServiceState::Jalan, None);
    let (gw, gd) = (l.giliran_kini(ServiceKind::Web), l.giliran_kini(ServiceKind::Db));
    l.stop_all();
    {
        let d = l.data();
        assert!(d.web.is_none() && d.fcgi.is_none() && d.db.is_none() && d.kolam.is_empty());
    }
    assert_eq!((l.web_state(), l.db_state()), (ServiceState::Berhenti, ServiceState::Berhenti));
    let s = status_terakhir(&r).unwrap();
    assert_eq!((s.web, s.db), (ServiceState::Berhenti, ServiceState::Berhenti), "lampu tetap hijau");
    assert!(
        l.giliran_kini(ServiceKind::Web) > gw && l.giliran_kini(ServiceKind::Db) > gd,
        "start yang masih berjalan tidak dibatalkan"
    );
    // mysqld yang sudah berhenti dianggap berhenti rapi, tidak dipaksa.
    assert!(ada_log(&r, "MySQL dimatikan dengan rapi."));
    assert!(!ada_log(&r, "dimatikan paksa"));
}

#[test]
fn init_dibatalkan_gagal_dan_tabel_sistem_mysql5() {
    let d = std::env::temp_dir().join(format!("phoron-rs-svc-init5-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(d.join("mysql")).unwrap();
    let dd = jalur(&d);
    let batal = RunResult { exit_code: 0, dibatalkan: true, ..RunResult::default() };
    assert!(!init_berhasil(&batal, &dd), "init yang dibatalkan dianggap berhasil");
    assert!(!tabel_sistem_ada(&dd));
    fs::write(d.join("mysql").join("user.frm"), b"").unwrap();
    assert!(tabel_sistem_ada(&dd), "tabel sistem MySQL 5.x tidak dikenali");
    assert!(!init_berhasil(&batal, &dd), "dibatalkan tetap gagal walau tabel sistem ada");
    assert!(init_berhasil(&RunResult { exit_code: 1, ..RunResult::default() }, &dd));
    let _ = fs::remove_dir_all(&d);
}

/// Penjaga 1.36.0: php-cgi kolam per situs yang mati sendiri dinyalakan ulang
/// dengan resep yang sama, paling banyak tiga kali per menit; yang keempat
/// tidak diputar lagi dan pengguna diberi tahu. Pengganti php-cgi: ping.exe
/// (macOS: /bin/sleep) yang berumur panjang - yang diuji jalur
/// kebangkitannya, bukan PHP.
#[test]
fn kolam_mati_sendiri_dibangkitkan_lalu_dihentikan() {
    #[cfg(windows)]
    let (exe, args, kerja_di) = {
        let sistem = std::env::var("SystemRoot").unwrap();
        (jalur(&Path::new(&sistem).join(r"System32\PING.EXE")), "-n 120 127.0.0.1", sistem)
    };
    #[cfg(unix)]
    let (exe, args, kerja_di) = ("/bin/sleep".to_string(), "120", "/".to_string());
    let (l, r) = rekam();
    l.ubah(ServiceKind::Web, ServiceState::Jalan, None);
    let resep = Resep {
        exe,
        args: args.into(),
        kerja_di,
        env: HashMap::new(),
        tag: "php-cgi 9.9.9".into(),
        nama: "PHP 9.9.9 (situs-uji)".into(),
        port: port_bebas(),
        kolam: true,
    };
    let p = l
        .spawn(&resep.exe, &resep.args, &resep.kerja_di, Some(&resep.env), &resep.tag, None, Some(resep.clone()), false)
        .unwrap();
    l.data().kolam.push(p.clone());
    let hidup = |l: &Layanan, bukan: u32| -> Option<u32> {
        l.data().kolam.iter().find(|x| x.pid != bukan && !x.keluar()).map(|x| x.pid)
    };

    let mut kini = p.pid;
    for ke in 1..=3 {
        let lama = kini;
        shell::kill_tree(lama);
        assert!(tunggu(|| hidup(&l, lama).is_some(), 10_000), "kebangkitan ke-{ke} tidak terjadi: {:#?}", log(&r));
        kini = hidup(&l, lama).unwrap();
    }
    assert_eq!(hitung_log(&r, "PHP 9.9.9 (situs-uji) berhenti sendiri (kode"), 3);
    assert_eq!(hitung_log(&r, ") - dinyalakan ulang."), 3);

    // Keempat dalam semenit: tidak dinyalakan ulang lagi, dan disebut.
    shell::kill_tree(kini);
    assert!(tunggu(|| ada_log(&r, "berhenti sendiri berulang kali"), 10_000), "{:#?}", log(&r));
    std::thread::sleep(Duration::from_millis(1500));
    assert!(l.data().kolam.is_empty(), "crash yang berulang tetap diputar");
    assert!(!process_job::masih_hidup(kini));
    assert_eq!(hitung_log(&r, ") - dinyalakan ulang."), 3);
    assert!(ada_log(&r, "PHP 9.9.9 (situs-uji) berhenti sendiri berulang kali"));
    assert!(ada_log(&r, "Situs itu akan membalas 503"));
    assert_eq!(l.web_state(), ServiceState::Jalan, "kolam yang mati tidak boleh menggagalkan web server");
    l.stop_fastcgi();
}

/// Penjaga 1.36.0: mysqld yang belum siap sesudah 20 detik TIDAK dibunuh -
/// pengguna diberi tahu bahwa ia mungkin sedang memulihkan basis data - dan
/// yang tidak pernah siap sampai `batas_siap_db` dihentikan dengan rapi bila
/// ada jalannya (event MySQLShutdown); bila tidak ada - MySQL 8 tanpa TCP -
/// pemaksaannya dilaporkan. "Tidak pernah siap" dibuat dengan MySQL 8 sungguhan tanpa
/// TCP (skip-networking; shared-memory supaya mysqld Windows tetap mau
/// jalan): port-nya tidak pernah didengar.
#[test]
fn nyata_mysql_lambat_siap_tidak_dibunuh() {
    uji_mysql_lambat_siap_tidak_dibunuh(MYSQL8);
}

#[test]
fn nyata_mysql57_lambat_siap_tidak_dibunuh() {
    uji_mysql_lambat_siap_tidak_dibunuh(MYSQL57);
}

fn uji_mysql_lambat_siap_tidak_dibunuh(dir: &str) {
    let Some(m) = paket(dir) else {
        eprintln!("dilewati: {dir} tidak ada");
        return;
    };
    let (_g, d) = paths::sandbox_uji(&format!("svc-mysql-lambat-{}", m.version));
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = Profile { name: "Uji MySQL".into(), mysql_id: m.id.clone(), mysql_port: port_bebas() as i32, ..Profile::default() };
    config::build(&p, None, None, Some(&m), None, &[], &opsi_uji(), Vec::new()).unwrap();
    let (l, r) = rekam();
    // Folder data disiapkan lewat start biasa lebih dulu.
    assert!(l.start_db(&p, Some(&m)), "log: {:#?}", log(&r));
    let pid0 = l.db_pid();
    let anak0: Vec<(u32, bool)> =
        process_job::anak_dari(pid0).into_iter().map(|a| (a, super::db::ada_event_berhenti(a))).collect();
    let diag0 = format!("normal: pid {pid0} event={} anak: {anak0:?}", super::db::ada_event_berhenti(pid0));
    eprintln!("DIAG mysql {diag0}");
    l.stop_db(Some(&p), Some(&m));
    assert!(tunggu(|| port::is_free(p.mysql_port as u16), 5000));

    let ini = paths::etc_mysql().join("my.ini");
    let isi = fs::read_to_string(&ini).unwrap();
    assert!(isi.contains("[mysqld]\r\n"), "my.ini: {isi}");
    fs::write(&ini, isi.replacen("[mysqld]\r\n", "[mysqld]\r\nskip-networking\r\nshared-memory\r\n", 1)).unwrap();
    let panjang_log = fs::metadata(mysql_error_log()).map(|x| x.len() as usize).unwrap_or(0);

    l.set_batas_siap_db(Duration::from_secs(26));
    let (l2, p2, m2) = (l.clone(), p.clone(), m.clone());
    let mulai = Instant::now();
    let t = std::thread::spawn(move || l2.start_db(&p2, Some(&m2)));
    assert!(tunggu(|| ada_log(&r, "biasanya sedang memulihkan basis data"), 40_000), "log: {:#?}", log(&r));
    assert!(mulai.elapsed() >= Duration::from_secs(20));
    let pid = l.db_pid();
    assert!(pid > 0 && process_job::masih_hidup(pid), "mysqld dibunuh sebelum batasnya: {:#?}", log(&r));
    // Diagnosis: siapa yang dipegang Phoron, anak-anaknya, dan event berhenti
    // milik siapa yang ada.
    let anak: Vec<(u32, String, bool)> = process_job::anak_dari(pid)
        .into_iter()
        .map(|a| (a, port::jalur_proses(a), super::db::ada_event_berhenti(a)))
        .collect();
    let diag = format!(
        "pid dipegang {pid} ({}) event={}; anak: {anak:?}",
        port::jalur_proses(pid),
        super::db::ada_event_berhenti(pid)
    );
    eprintln!("DIAG mysql: {diag}");
    let ada_event = super::db::ada_event_berhenti(pid) || anak.iter().any(|x| x.2);
    assert_eq!(l.db_state(), ServiceState::Menyalakan);

    assert!(!t.join().unwrap(), "start yang tidak pernah siap melapor berhasil");
    assert!(mulai.elapsed() < Duration::from_secs(60), "start tidak berhenti pada batasnya");
    assert_eq!(l.db_state(), ServiceState::Gagal);
    assert!(ada_log(&r, "MySQL gagal siap dalam 26 detik."));
    let semua = fs::read(mysql_error_log()).unwrap();
    let ekor = String::from_utf8_lossy(semua.get(panjang_log..).unwrap_or(&[])).into_owned();
    // mysqld yang punya event MySQLShutdown (MariaDB, MySQL lama) WAJIB
    // berhenti rapi. MySQL 8 tidak membuat event itu (terukur di CI, lihat
    // DIAG), dan mysqld ini tidak mendengar TCP - jadi memang tidak ada jalan
    // rapi. Yang dituntut untuknya: tidak dibunuh SEBELUM batasnya (di atas),
    // dan pemaksaan di batas itu DILAPORKAN, bukan disamarkan sebagai rapi.
    assert!(!process_job::masih_hidup(pid));
    let rincian = format!("DIAG: {diag0} | {diag}\nlog: {:#?}\nmysql-error.log (bagian baru):\n{ekor}", log(&r));
    if ada_event {
        assert!(!ada_log(&r, "dimatikan paksa"), "{rincian}");
        assert!(ekor.contains("Shutdown complete"), "mysqld tidak berhenti rapi: {rincian}");
    } else {
        assert!(ada_log(&r, "MySQL tidak mau berhenti dengan rapi - dimatikan paksa."), "pemaksaan tidak dilaporkan: {rincian}");
    }
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

// ------------------------------------------------------------ uji macOS
//
// Pengganti layanan: skrip /bin/sh dengan `sleep`. Yang diuji grup proses
// dan jalur mulai/berhenti, bukan httpd atau PHP-nya.

/// Skrip sh yang bisa dijalankan, di folder `d`.
#[cfg(unix)]
fn skrip(d: &Path, nama: &str, isi: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let f = d.join(nama);
    fs::write(&f, format!("#!/bin/sh\n{isi}\n")).unwrap();
    fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
    f
}

/// Grup proses `pg` masih beranggota.
#[cfg(unix)]
fn grup_hidup(pg: u32) -> bool {
    // SAFETY: sinyal 0 hanya memeriksa keberadaan.
    unsafe { libc::killpg(pg as libc::pid_t, 0) == 0 }
}

/// Layanan dilahirkan sebagai pemimpin grupnya sendiri; mematikannya =
/// SIGTERM ke SELURUH grup (anak ikut), tanpa perlu SIGKILL.
#[cfg(unix)]
#[test]
fn unix_layanan_grup_dimatikan_dengan_term() {
    let (_g, d) = paths::folder_uji("svc-unix-term");
    let f = skrip(&d, "php-cgi", "sleep 120 &\nsleep 120 &\nwait");
    let (l, _r) = rekam();
    let p = l.spawn("/bin/sh", &jalur(&f), &jalur(&d), None, "php-cgi", None, None, false).unwrap();
    // SAFETY: getpgid hanya membaca tabel proses.
    assert_eq!(unsafe { libc::getpgid(p.pid as libc::pid_t) }, p.pid as libc::pid_t, "bukan pemimpin grup");
    assert!(tunggu(|| process_job::anak_dari(p.pid).len() == 2, 5000), "anak skrip tidak lahir");
    let anak = process_job::anak_dari(p.pid);
    let mulai = Instant::now();
    p.bunuh();
    assert!(p.keluar());
    assert!(mulai.elapsed() < TENGGANG_TERM, "SIGTERM tidak cukup, menunggu tenggang habis");
    assert_eq!(p.kode_teks(), "SIGTERM");
    assert!(tunggu(|| anak.iter().all(|a| !process_job::masih_hidup(*a)), 3000), "anak tertinggal: {anak:?}");
    assert!(tunggu(|| !grup_hidup(p.pid), 3000));
}

/// Yang mengabaikan SIGTERM dipaksa SIGKILL sesudah tenggangnya, beserta
/// grupnya.
#[cfg(unix)]
#[test]
fn unix_layanan_bandel_dipaksa_sigkill() {
    let (_g, d) = paths::folder_uji("svc-unix-bandel");
    // TERM yang diabaikan diwarisi anak lewat exec: sleep-nya ikut bandel.
    let f = skrip(&d, "httpd", "trap '' TERM\nsleep 120 &\nwait");
    let (l, _r) = rekam();
    let p = l.spawn("/bin/sh", &jalur(&f), &jalur(&d), None, "apache", None, None, false).unwrap();
    assert!(tunggu(|| process_job::anak_dari(p.pid).len() == 1, 5000));
    let anak = process_job::anak_dari(p.pid);
    let mulai = Instant::now();
    p.bunuh();
    assert!(mulai.elapsed() >= TENGGANG_TERM - Duration::from_millis(100), "dipaksa sebelum tenggangnya");
    assert!(tunggu(|| p.keluar(), 3000));
    assert_eq!(p.kode_teks(), "SIGKILL");
    assert!(tunggu(|| anak.iter().all(|a| !process_job::masih_hidup(*a)), 3000), "anak tertinggal: {anak:?}");
    assert!(tunggu(|| !grup_hidup(p.pid), 3000));
}

/// Induk yang dibunuh dari luar meninggalkan anak (pekerja php-cgi) yang
/// tetap memegang port: pengawas menyapu grupnya begitu induknya keluar.
#[cfg(unix)]
#[test]
fn unix_anak_yatim_disapu_pengawas() {
    let (_g, d) = paths::folder_uji("svc-unix-yatim");
    let f = skrip(&d, "php-cgi", "sleep 120 &\nwait");
    let (l, _r) = rekam();
    let p = l.spawn("/bin/sh", &jalur(&f), &jalur(&d), None, "php-cgi", None, None, false).unwrap();
    assert!(tunggu(|| process_job::anak_dari(p.pid).len() == 1, 5000));
    let anak = process_job::anak_dari(p.pid);
    // SAFETY: PID anak kita yang belum di-wait pengawas.
    unsafe { libc::kill(p.pid as libc::pid_t, libc::SIGKILL) };
    assert!(tunggu(|| p.keluar(), 5000));
    assert_eq!(p.kode_teks(), "SIGKILL");
    // Sapuan selesai SEBELUM `keluar` disetel.
    assert!(anak.iter().all(|a| !process_job::masih_hidup(*a)), "anak yatim tidak disapu: {anak:?}");
}

/// SIGTERM rapi hanya untuk exe bernama mysqld/mariadbd: proses lain
/// (termasuk proses uji ini) tidak pernah diberi sinyal.
#[cfg(unix)]
#[test]
fn unix_minta_mysql_berhenti_hanya_mysqld() {
    use std::os::unix::process::ExitStatusExt;
    let (_g, d) = paths::folder_uji("svc-unix-mysqld");
    let palsu = d.join("mysqld");
    fs::copy("/bin/sleep", &palsu).unwrap();
    let mut mysqld = std::process::Command::new(&palsu).arg("60").spawn().unwrap();
    let mut lain = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
    assert!(tunggu(|| port::jalur_proses(mysqld.id()).ends_with("/mysqld"), 5000));

    assert!(!minta_mysql_berhenti(lain.id()), "sleep bukan mysqld");
    assert!(lain.try_wait().unwrap().is_none(), "proses yang bukan mysqld diberi sinyal");
    assert!(!minta_mysql_berhenti(std::process::id()));
    assert!(!minta_mysql_berhenti(1));

    assert!(minta_mysql_berhenti(mysqld.id()));
    let s = mysqld.wait().unwrap();
    assert_eq!(s.signal(), Some(libc::SIGTERM));
    let _ = lain.kill();
    let _ = lain.wait();
}

/// Apache tiruan lewat start_web/stop_web: `httpd -t` lolos, httpd
/// dijalankan dengan `-D FOREGROUND` (tanpa itu skripnya keluar 3 =
/// "berhenti seketika"), menyala sebagai pemimpin grup, lalu Stop
/// mematikan seluruh grup tanpa laporan "berhenti sendiri".
#[cfg(unix)]
#[test]
fn unix_apache_tiruan_mulai_dan_berhenti() {
    let (_g, d) = paths::sandbox_uji("svc-unix-apache");
    let akar = d.join("bin").join("httpd-palsu");
    fs::create_dir_all(akar.join("bin")).unwrap();
    skrip(
        &akar.join("bin"),
        "httpd",
        "for a in \"$@\"; do [ \"$a\" = \"-t\" ] && { echo \"Syntax OK\"; exit 0; }; done\n\
         case \"$*\" in *\"-D FOREGROUND\"*) ;; *) echo \"tanpa FOREGROUND: $*\" >&2; exit 3;; esac\n\
         sleep 120 &\nwait",
    );
    let ap = BinPackage::baru(BinKind::Apache, "httpd-palsu", &jalur(&akar), "2.4.99");
    let p = Profile { apache_id: ap.id.clone(), http_port: port_bebas() as i32, ..Profile::default() };
    let (l, r) = rekam();
    assert!(l.start_web(&p, Some(&ap), None, &config::Hasil::default()), "log: {:#?}", log(&r));
    assert_eq!(l.web_state(), ServiceState::Jalan);
    assert!(ada_log(&r, "Apache 2.4.99 jalan di port"));
    let pid = l.web_pid();
    // SAFETY: getpgid hanya membaca tabel proses.
    assert_eq!(unsafe { libc::getpgid(pid as libc::pid_t) }, pid as libc::pid_t);
    assert!(paths::tmp().join("proses").join(format!("{pid}.pid")).is_file(), "pidfile tidak dicatat");
    assert!(tunggu(|| !process_job::anak_dari(pid).is_empty(), 5000));
    let anak = process_job::anak_dari(pid);

    l.stop_web();
    assert_eq!(l.web_state(), ServiceState::Berhenti);
    assert!(tunggu(|| !process_job::masih_hidup(pid) && anak.iter().all(|a| !process_job::masih_hidup(*a)), 5000));
    assert!(tunggu(|| !grup_hidup(pid), 3000));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!ada_log(&r, "berhenti sendiri"), "log: {:#?}", log(&r));
    assert!(!paths::tmp().join("proses").join(format!("{pid}.pid")).exists(), "pidfile tidak dihapus");
}

/// Mulai ulang = stop lalu start seketika. TerminateProcess kembali sebelum
/// portnya dilepas; stop_web dulu tidak menunggunya, dan start sesudahnya
/// ditolak "Port 80 sedang dipakai proses tak dikenal" oleh Apache yang baru
/// saja dimatikan Phoron sendiri (23-12-2026, 1.43.27). Di sini proses uji
/// berperan sebagai web server yang sudah mati tapi portnya belum lepas.
#[cfg(windows)]
#[test]
fn stop_web_menunggu_port_dilepas() {
    let (l, r) = rekam();
    let l0 = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l0.local_addr().unwrap().port();
    // Sudah ditandai keluar: `bunuh` tidak menyentuh proses uji ini.
    l.data().web = Some(Arc::new(proses_mati_palsu(std::process::id())));
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        drop(l0);
    });
    l.stop_web();
    assert!(port::is_free(port), "stop_web selesai selagi portnya masih dipegang");
    assert_eq!(l.web_state(), ServiceState::Berhenti);
    assert_eq!(hitung_log(&r, "Web server dimatikan."), 1);
    t.join().unwrap();
}

/// Port yang dipegang aplikasi LAIN tidak memperlambat stop: yang ditunggu
/// hanya port milik proses yang baru dimatikan.
#[cfg(windows)]
#[test]
fn stop_web_tidak_menunggu_port_milik_lain() {
    let (l, _r) = rekam();
    let _l0 = TcpListener::bind("127.0.0.1:0").unwrap();
    // PID yang tidak mungkin ada (PID Windows kelipatan empat).
    l.data().web = Some(Arc::new(proses_mati_palsu(u32::MAX - 2)));
    let mulai = Instant::now();
    l.stop_web();
    assert!(mulai.elapsed() < Duration::from_secs(1), "stop tertahan {:?}", mulai.elapsed());
    assert_eq!(l.web_state(), ServiceState::Berhenti);
}

#[cfg(windows)]
fn proses_mati_palsu(pid: u32) -> Proses {
    Proses {
        pid,
        tag: "apache".into(),
        resep: None,
        dalam_start: AtomicBool::new(false),
        keluar: AtomicBool::new(true),
        kode: AtomicI32::new(1),
        sinyal: AtomicI32::new(0),
        tunggu: Mutex::new(()),
        cv: Condvar::new(),
    }
}

/// Apache sungguhan dimulai ulang beruntun tanpa jeda, seperti tombol Mulai
/// ulang. Dulu kira-kira satu dari dua belas ditolak karena portnya.
#[test]
fn nyata_mulai_ulang_apache_beruntun() {
    let (Some(ap), Some(php)) = (paket(APACHE), paket(PHP81)) else {
        eprintln!("dilewati: paket Laragon tidak ada");
        return;
    };
    let (_g, d) = paths::sandbox_uji("svc-ulang");
    let jaga = Penjaga::baru(&[r"C:\laragon\bin", r"C:\xampp"]);
    let p = profil_web(&d, "apache", &ap, &php);
    let cfg = config::build(&p, Some(&php), Some(&ap), None, None, &[], &opsi_uji(), Vec::new()).unwrap();
    let port = p.http_port as u16;
    let (l, r) = rekam();
    for ke in 1..=8 {
        assert!(l.start_web(&p, Some(&ap), Some(&php), &cfg), "start ke-{ke} gagal: {:#?}", log(&r));
        l.stop_web();
        assert!(port::is_free(port), "port masih dipegang sesudah stop ke-{ke}");
    }
    assert!(!ada_log(&r, "sedang dipakai"));
    jaga.pastikan_bersih();
    let _ = fs::remove_dir_all(&d);
}

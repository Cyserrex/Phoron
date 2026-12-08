//! MySQL/MariaDB: menyiapkan folder data, menyalakan mysqld, dan mematikannya
//! dengan rapi. Daftar periksanya di kepala `services.rs`.

use super::{log_rel, port16, sambung, Lanjut, Layanan, Proses};
use crate::config;
use crate::model::{BinPackage, Profile, ServiceKind, ServiceState};
use crate::protokol::Pesan;
use crate::shell::RunResult;
use crate::{log_file, paths, port, shell, waktu};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows_sys::Win32::Foundation::CloseHandle;
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};

/// Sesudah sekian lama belum siap, orang diberi tahu bahwa yang ditunggu
/// kemungkinan pemulihan InnoDB.
const PESAN_SABAR: Duration = Duration::from_secs(20);

/// Waktu yang diberikan mysqld untuk berhenti sendiri sebelum dipaksa. InnoDB
/// yang menulis buffer pool-nya bisa perlu beberapa detik; dua belas detik
/// jauh di atas yang pernah terukur.
const BATAS_RAPI: Duration = Duration::from_secs(12);

/// Salinan keluaran mysqld (`--console` membuat mysqld mengabaikan log-error).
pub fn mysql_error_log() -> PathBuf {
    paths::logs().join("mysql-error.log")
}

fn jalur(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Jalur folder tanpa pemisah di ujungnya. Windows: hanya '\\' (perilaku
/// lama); macOS juga '/'.
#[cfg(windows)]
fn tanpa_ujung(d: &str) -> &str {
    d.trim_end_matches('\\')
}

#[cfg(unix)]
fn tanpa_ujung(d: &str) -> &str {
    d.trim_end_matches(['\\', '/'])
}

/// mysqld di paket: `bin\mysqld.exe`; Homebrew `bin/mysqld`, MariaDB baru
/// hanya `bin/mariadbd`.
#[cfg(windows)]
fn exe_mysqld(m: &BinPackage) -> String {
    jalur(&Path::new(&m.path).join("bin").join("mysqld.exe"))
}

#[cfg(unix)]
fn exe_mysqld(m: &BinPackage) -> String {
    super::exe_paket(&m.path, &["bin/mysqld", "bin/mariadbd", "sbin/mysqld"])
}

/// Saran "jangan bunuh paksa" dengan nama alat sistemnya.
#[cfg(windows)]
const PESAN_LAMBAT: &str = "MySQL belum siap setelah 20 detik - biasanya sedang memulihkan basis data sesudah komputer \
     mati mendadak. Ditunggu sampai {0} menit; tekan Stop untuk membatalkan. Jangan matikan paksa \
     lewat Task Manager.";
#[cfg(unix)]
const PESAN_LAMBAT: &str = "MySQL belum siap setelah 20 detik - biasanya sedang memulihkan basis data sesudah komputer \
     mati mendadak. Ditunggu sampai {0} menit; tekan Stop untuk membatalkan. Jangan matikan paksa \
     lewat Monitor Aktivitas.";

/// Penanda "init sedang berjalan" di samping folder data (BUKAN di dalamnya:
/// mysqld --initialize menolak folder yang sudah berisi). Ditulis sebelum
/// init, dihapus sesudah init tuntas atau sisanya dibereskan. Masih ada =
/// init terputus (dibatalkan, atau daemon mati di tengahnya) dan folder itu
/// setengah jadi. Isinya "1" bila folder data kosong sebelum init.
pub fn penanda_init(data_dir: &str) -> PathBuf {
    PathBuf::from(format!("{}.phoron-init", tanpa_ujung(data_dir)))
}

/// Folder data siap dipakai: tabel sistem sudah dibuat dan tidak ada init
/// yang terputus di atasnya. Folder mysql\ saja dari init yang terputus
/// dulu dikira siap, lalu mysqld jalan di folder setengah jadi.
fn sudah_init(data_dir: &str) -> bool {
    Path::new(data_dir).join("mysql").is_dir() && !penanda_init(data_dir).exists()
}

/// Tabel sistem yang hanya ada setelah inisialisasi berjalan cukup jauh:
/// mysql.ibd (MySQL 8), mysql\user.frm / user.MYD (MySQL 5.x, MariaDB lama),
/// mysql\global_priv.* (MariaDB 10.4+). Folder mysql\ saja tidak cukup - init
/// yang terputus juga meninggalkannya.
pub fn tabel_sistem_ada(data_dir: &str) -> bool {
    let d = Path::new(data_dir);
    let m = d.join("mysql");
    d.join("mysql.ibd").is_file()
        || ["user.frm", "user.MYD", "global_priv.frm", "global_priv.MAD"].iter().any(|f| m.join(f).is_file())
}

/// Apakah inisialisasi boleh dianggap berhasil: terputus selalu gagal; kode
/// bukan 0 hanya dimaafkan bila tabel sistemnya benar-benar ada
/// (mysql_install_db MariaDB kadang keluar bukan 0 sesudah selesai).
pub fn init_berhasil(res: &RunResult, data_dir: &str) -> bool {
    if res.timed_out || res.dibatalkan {
        return false;
    }
    res.exit_code == 0 || tabel_sistem_ada(data_dir)
}

/// Setel event "MySQLShutdown<PID>" milik mysqld - jalan yang sama dengan
/// penghentian layanan Windows-nya, tanpa kata sandi apa pun. `false` bila
/// event itu tidak ada (build yang tidak membuatnya, atau mysqld milik
/// pengguna lain).
///
/// MySQL 8.0 (terukur di CI dengan 8.0.30 sungguhan, 30-11-2026) TIDAK
/// membuat event ini sama sekali - tidak di mysqld induk (proses monitor)
/// maupun anaknya. Ctrl+C ke konsolnya juga BUKAN jalan keluar (dicoba di
/// CI): mysqld 8 keluar seketika tanpa shutdown - tanpa "Shutdown complete"
/// di log - sama saja dibunuh, hanya tanpa peringatan. Untuk MySQL 8 satu-
/// satunya jalan rapi adalah perintah SHUTDOWN lewat TCP (`mysql_klien`,
/// cadangannya mysqladmin), jadi akunnya harus benar.
///
/// macOS: SIGTERM - di unix itulah shutdown normal mysqld (InnoDB dibilas,
/// "Shutdown complete"), untuk semua versi dan juga sebelum port didengar.
/// Hanya dikirim bila exe PID itu benar-benar `mysqld`/`mariadbd` milik
/// pengguna ini: PID dari daftar port atau dari pemanggil lain tidak boleh
/// menembak proses lain (uji memanggilnya dengan PID proses uji sendiri).
#[cfg(windows)]
pub fn minta_mysql_berhenti(pid: u32) -> bool {
    setel_event_berhenti(pid)
}

#[cfg(unix)]
pub fn minta_mysql_berhenti(pid: u32) -> bool {
    if pid <= 1 || pid > i32::MAX as u32 || pid == std::process::id() {
        return false;
    }
    // Jalur exe lewat proc_pidpath; kosong untuk proses milik pengguna lain
    // (atau yang sudah tiada) - tanpa bukti, tidak ada sinyal.
    let exe = crate::port::jalur_proses(pid);
    let nama = Path::new(&exe).file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !matches!(nama, "mysqld" | "mariadbd") {
        return false;
    }
    // SAFETY: kill hanya mengirim sinyal.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) == 0 }
}

/// Diagnosis uji: event "MySQLShutdown<PID>" ada atau tidak (tanpa
/// menyetelnya).
#[cfg(all(test, windows))]
pub(crate) fn ada_event_berhenti(pid: u32) -> bool {
    let nama: Vec<u16> = format!("MySQLShutdown{pid}").encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: nama berakhiran nol; handle ditutup.
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, nama.as_ptr());
        if h.is_null() {
            return false;
        }
        CloseHandle(h);
        true
    }
}

#[cfg(all(test, unix))]
pub(crate) fn ada_event_berhenti(_pid: u32) -> bool {
    false
}

#[cfg(windows)]
fn setel_event_berhenti(pid: u32) -> bool {
    let nama: Vec<u16> = format!("MySQLShutdown{pid}").encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: nama berakhiran nol dan hidup sepanjang panggilan; handle ditutup.
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, nama.as_ptr());
        if h.is_null() {
            return false;
        }
        let ok = SetEvent(h) != 0;
        CloseHandle(h);
        ok
    }
}

impl Layanan {
    /// Nyalakan MySQL profil. Start yang masih berjalan dipakai ulang.
    pub fn start_db(&self, profile: &Profile, mysql: Option<&BinPackage>) -> bool {
        self.start_db_sejak(profile, mysql, None)
    }

    /// `start_db` yang batal bila MySQL di-Stop sejak giliran `awal` (dari
    /// `giliran_kini`) dipotret.
    pub fn start_db_sejak(&self, profile: &Profile, mysql: Option<&BinPackage>, awal: Option<u64>) -> bool {
        self.antre(ServiceKind::Db, awal, |g| self.mulai_db(profile, mysql, g))
    }

    fn mulai_db(&self, profile: &Profile, mysql: Option<&BinPackage>, g: u64) -> Lanjut<bool> {
        if self.db_state() == ServiceState::Jalan {
            return Ok(true);
        }
        let Some(mysql) = mysql else {
            self.say(Pesan::baru("Profil belum menunjuk versi MySQL."));
            return Ok(false);
        };
        self.ubah(ServiceKind::Db, ServiceState::Menyalakan, None);
        let port = port16(profile.mysql_port);
        let u = port::check(port);
        if u.in_use {
            return Ok(self.gagal(ServiceKind::Db, sambung(u.describe(), " Matikan dulu, atau ubah port MySQL profil ini.")));
        }

        let my_ini = jalur(&paths::etc_mysql().join("my.ini"));
        let data_dir = config::mysql_data_dir(mysql);
        if !sudah_init(&data_dir) {
            self.say(Pesan::dengan("Folder data {0} belum ada - menyiapkan basis data awal...", &[&mysql.id]));
            // Folder data baru selagi folder lama bernama sama berisi basis
            // data: yang dikenal pengguna TIDAK akan kelihatan. Disebut
            // terang-terangan, supaya "semua basis data saya hilang" punya
            // jawaban yang bisa ditemukan.
            let lama = jalur(&paths::data().join(&mysql.id));
            if !crate::teks::sama_abaikan_besar(tanpa_ujung(&lama), tanpa_ujung(&data_dir))
                && sudah_init(&lama)
            {
                let pemilik = config::pemilik_data(&lama).unwrap_or_else(|| "?".into());
                self.say(Pesan::dengan(
                    "Catatan: basis data lama ada di {0} dan tercatat milik MySQL lain ({1}). Paket ini memakai {2} \
                     - tidak ada yang dipindah atau dihapus.",
                    &[&lama, &pemilik, &data_dir],
                ));
            }
            let galat = self.siapkan_data(mysql, &my_ini, &data_dir, g)?;
            if self.batal(ServiceKind::Db, g) {
                return Ok(false);
            }
            if let Some(p) = galat {
                // Pesannya sudah dicatat siapkan_data, bersama nasib sisanya.
                self.ubah(ServiceKind::Db, ServiceState::Gagal, Some(p));
                return Ok(false);
            }
            self.say(Pesan::baru("Basis data siap. Pengguna: root, tanpa kata sandi."));
        }

        let mysqld = exe_mysqld(mysql);
        // --console: galatnya sampai ke Aktivitas seketika; salinan lengkapnya
        // ditulis Phoron sendiri ke mysql-error.log.
        #[cfg(windows)]
        let args = format!("--defaults-file=\"{my_ini}\" --console");
        // macOS: --console khusus Windows. --defaults-file WAJIB argumen
        // pertama. log-error di my.ini dipatuhi di unix, jadi mysqld menulis
        // mysql-error.log sendiri; yang tetap ke stderr (galat sebelum log
        // dibuka) disalin Phoron ke berkas yang sama.
        #[cfg(unix)]
        let args = format!("--defaults-file=\"{my_ini}\"");
        // dalam_start: selama start masih menunggu port, start sendiri yang
        // melaporkan kematiannya (sekali), bukan pengawas.
        let p = match self.spawn(&mysqld, &args, &mysql.path, None, "mysql", Some(mysql_error_log()), None, true) {
            Ok(p) => p,
            Err(pesan) => return Ok(self.gagal(ServiceKind::Db, pesan)),
        };
        {
            let mut d = self.data();
            d.db = Some(p.clone());
            d.db_paket = Some(mysql.clone());
            d.db_port = port;
        }

        // Port dijadikan tanda siap karena log-nya berbeda-beda antarversi.
        // Ditunggu selama mysqld masih hidup, sampai batas_siap_db.
        let batas = self.batas_siap_db();
        let sejak = Instant::now();
        let mut sudah_bilang = false;
        while sejak.elapsed() < batas {
            // Stop datang selagi InnoDB masih memulihkan diri. Kalau Stop itu
            // datang sebelum mysqld sempat dipasang, start ini sendiri yang
            // membereskannya, dengan rapi.
            if self.batal(ServiceKind::Db, g) {
                if self.lepas_db_jika(&p) {
                    self.matikan_mysql_rapi(&p, Some(mysql), port);
                }
                return Ok(false);
            }
            if !sudah_bilang && sejak.elapsed() >= PESAN_SABAR {
                sudah_bilang = true;
                self.say(Pesan::dengan(
                    PESAN_LAMBAT,
                    // Dibulatkan ke atas: batas di bawah semenit (uji) dulu
                    // tertulis "sampai 0 menit".
                    &[&batas.as_secs().div_ceil(60).to_string()],
                ));
            }
            // Mati sendiri di tengah start: dilaporkan SEKALI (pengawas atau di
            // sini), tanpa "gagal siap" atau "MySQL dimatikan" di bawahnya.
            if p.keluar() {
                if self.lepas_db_jika(&p) {
                    let kunci_pesan =
                        format!("MySQL berhenti sendiri (kode {{0}}). Lihat {}.", log_rel("mysql-error.log"));
                    self.gagal(ServiceKind::Db, Pesan::dengan(&kunci_pesan, &[&p.kode_teks()]));
                }
                return Ok(false);
            }
            if !port::is_free(port) {
                // Folder data ini kini TERCATAT milik paket ini.
                config::catat_pemilik_data(&data_dir, Some(mysql));
                self.say(Pesan::dengan(
                    "MySQL {0} jalan di port {1} (PID {2}).",
                    &[&mysql.version, &port.to_string(), &p.pid.to_string()],
                ));
                return Ok(self.selesaikan(ServiceKind::Db, g, &p, Some(mysql), port));
            }
            p.tunggu_keluar(Duration::from_millis(500));
        }
        let lama = if batas.as_secs() / 60 > 0 {
            format!("{} menit", batas.as_secs() / 60)
        } else {
            format!("{} detik", batas.as_secs())
        };
        let kunci_pesan = format!("MySQL gagal siap dalam {{0}}. Lihat {}.", log_rel("mysql-error.log"));
        let galat = Pesan::dengan(&kunci_pesan, &[&lama]);
        self.say(galat.clone());
        // Dihentikan dengan RAPI: bisa jadi ia masih menulis hasil pemulihannya.
        if self.lepas_db_jika(&p) && !self.matikan_mysql_rapi(&p, Some(mysql), port) {
            self.say(Pesan::baru("MySQL tidak mau berhenti dengan rapi - dimatikan paksa."));
        }
        self.say(Pesan::baru("MySQL dimatikan."));
        self.ubah(ServiceKind::Db, ServiceState::Gagal, Some(galat));
        Ok(false)
    }

    /// Matikan MySQL dengan rapi - InnoDB tidak suka dibunuh, dan tabel MyISAM
    /// bisa rusak karenanya. Rujukannya dilepas LEBIH DULU, sebelum mysqld
    /// diminta berhenti. Port dan paket yang tercatat saat mysqld DINYALAKAN
    /// didahulukan: profil bisa sudah disunting (port lain) selagi mysqld
    /// jalan, dan mysqladmin yang dikirim ke port itu bisa mematikan MySQL
    /// lain. `profile`/`mysql` hanya cadangan.
    pub fn stop_db(&self, profile: Option<&Profile>, mysql: Option<&BinPackage>) {
        self.naikkan_giliran(ServiceKind::Db);
        let Some(p) = self.ambil_lepas_db() else {
            self.ubah(ServiceKind::Db, ServiceState::Berhenti, None);
            return;
        };
        self.ubah(ServiceKind::Db, ServiceState::Mematikan, None);
        self.say(Pesan::baru("Meminta MySQL berhenti dengan rapi..."));
        let (paket, port) = {
            let d = self.data();
            let port = if d.db_port > 0 { d.db_port } else { profile.map(|x| port16(x.mysql_port)).unwrap_or(0) };
            (d.db_paket.clone().or_else(|| mysql.cloned()), port)
        };
        if !self.matikan_mysql_rapi(&p, paket.as_ref(), port) {
            self.say(Pesan::baru("MySQL tidak mau berhenti dengan rapi - dimatikan paksa."));
        }
        self.say(Pesan::baru("MySQL dimatikan."));
        self.ubah(ServiceKind::Db, ServiceState::Berhenti, None);
    }

    /// Minta mysqld berhenti dengan tertib, tunggu, lalu paksa. Benar bila ia
    /// berhenti sendiri. Urutannya:
    /// 1. event MySQLShutdown<PID> (MariaDB, MySQL lama) - tanpa TCP, tanpa
    ///    sandi, juga saat mysqld belum mendengar port. MySQL 8 tidak membuat
    ///    event ini, jadi mysqld 8 yang belum mendengar port (memulihkan
    ///    InnoDB) tidak punya jalan rapi sama sekali;
    /// 2. `SHUTDOWN` lewat klien protokol bawaan (`mysql_klien`) dengan akun
    ///    halaman Basis Data (root tanpa sandi bila tidak diisi). Tidak
    ///    melahirkan proses, jadi tetap jalan saat Windows log off/restart -
    ///    di saat itu mysqladmin gagal start (0xc0000142) dan MySQL 8 dulu
    ///    selalu dibunuh paksa;
    /// 3. mysqladmin lewat TCP dengan akun yang sama (plugin autentikasi yang
    ///    tidak dikenal klien bawaan) - sandinya lewat MYSQL_PWD, bukan
    ///    argumen yang terlihat di daftar proses;
    /// 4. paksa.
    pub(super) fn matikan_mysql_rapi(&self, p: &Arc<Proses>, mysql: Option<&BinPackage>, port: u16) -> bool {
        if p.keluar() {
            return true;
        }
        if minta_mysql_berhenti(p.pid) && p.tunggu_keluar(BATAS_RAPI) {
            return true;
        }
        if port > 0 {
            let s = crate::settings::Settings::load();
            let pengguna = if s.db_pengguna.trim().is_empty() { "root".to_string() } else { s.db_pengguna.clone() };
            match crate::mysql_klien::shutdown(port, &pengguna, &s.db_sandi) {
                // Permintaan diterima: mysqladmin tidak akan mempercepatnya.
                Ok(()) => {
                    if p.tunggu_keluar(BATAS_RAPI) {
                        return true;
                    }
                }
                Err(e) => {
                    let baris = format!("{}  SHUTDOWN lewat protokol gagal: {e}", waktu::lokal_detik());
                    log_file::tambah(&mysql_error_log(), &baris);
                    if let Some(m) = mysql {
                        mysqladmin_shutdown(m, port, &pengguna, &s.db_sandi);
                        if p.tunggu_keluar(BATAS_RAPI) {
                            return true;
                        }
                    }
                }
            }
        }
        if p.keluar() {
            return true;
        }
        shell::kill_tree(p.pid);
        false
    }
}

/// mysqladmin di paket; MariaDB baru menamainya mariadb-admin.
#[cfg(windows)]
fn exe_mysqladmin(m: &BinPackage) -> PathBuf {
    Path::new(&m.path).join("bin").join("mysqladmin.exe")
}

#[cfg(unix)]
fn exe_mysqladmin(m: &BinPackage) -> PathBuf {
    PathBuf::from(super::exe_paket(&m.path, &["bin/mysqladmin", "bin/mariadb-admin"]))
}

/// Cadangan sebelum paksa: mysqladmin shutdown (tidak menunggu mysqld keluar).
pub(super) fn mysqladmin_shutdown(m: &BinPackage, port: u16, pengguna: &str, sandi: &str) {
    let admin = exe_mysqladmin(m);
    if !admin.is_file() {
        return;
    }
    let mut env = std::collections::HashMap::new();
    if !sandi.is_empty() {
        env.insert("MYSQL_PWD".to_string(), sandi.to_string());
    }
    let _ = shell::run(
        &jalur(&admin),
        &format!("--protocol=tcp --port={port} -u \"{pengguna}\" shutdown"),
        Some(Path::new(&m.path)),
        15_000,
        Some(&env),
        None,
    );
}

impl Layanan {
    /// Siapkan folder data kosong. `Some(pesan)` = gagal (sudah dicatat).
    /// `None` juga untuk init yang dibatalkan stop (pemanggil memeriksa
    /// giliran sesudahnya); sisanya sudah dibereskan.
    fn siapkan_data(&self, mysql: &BinPackage, my_ini: &str, data_dir: &str, g: u64) -> Lanjut<Option<Pesan>> {
        let penanda = penanda_init(data_dir);
        if penanda.exists() {
            // Init sebelumnya terputus - daemon mati, atau dibatalkan tapi
            // sisanya tidak sempat dipindah. Folder itu setengah jadi: tidak
            // boleh dipakai mysqld, dan init baru menolaknya ("data directory
            // is not empty").
            let kosong_dulu = std::fs::read_to_string(&penanda).is_ok_and(|s| s.trim() == "1");
            if kosong_dulu && Path::new(data_dir).is_dir() {
                self.say(Pesan::baru("Penyiapan folder data sebelumnya terputus sebelum selesai."));
                if !self.sisihkan(data_dir) {
                    // Penanda dibiarkan: folder itu tetap tidak dianggap siap.
                    let p = Pesan::dengan(
                        "Folder data {0} setengah jadi dan tidak bisa dipindah. Kosongkan folder itu, lalu coba lagi.",
                        &[data_dir],
                    );
                    self.say(p.clone());
                    return Ok(Some(p));
                }
            }
            let _ = std::fs::remove_file(&penanda);
        }
        // Hanya folder yang KOSONG sebelum init yang boleh disingkirkan bila
        // init gagal. Folder yang sudah berisi apa pun bukan buatan kita.
        // Folder yang tidak bisa dibaca dianggap berisi: lebih baik tidak
        // memindah apa pun daripada memindah milik orang.
        let kosong_sebelumnya = !Path::new(data_dir).exists()
            || std::fs::read_dir(data_dir).map(|mut r| r.next().is_none()).unwrap_or(false);
        std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
        std::fs::write(&penanda, if kosong_sebelumnya { "1" } else { "0" }).map_err(|e| e.to_string())?;
        let bin = Path::new(&mysql.path).join("bin");
        // Terikat ke Job daemon dan dibatalkan oleh stop: dulu init lewat
        // shell biasa tidak bisa dihentikan sampai lima menit dan tetap hidup
        // sebagai proses yatim sesudah daemon keluar.
        let (exe, args) = perintah_init(mysql, my_ini, data_dir);
        let hasil = self.jalankan(&exe, &args, &bin, 300_000, None, ServiceKind::Db, g);
        // Exe yang tidak bisa dijalankan dianggap init gagal (dengan sebabnya),
        // supaya sisanya tetap dibereskan.
        let res = hasil.unwrap_or_else(|e| RunResult { exit_code: -1, stderr: e.to_string(), ..RunResult::default() });
        let semua = res.all();
        // Keluaran init juga ikut --console, jadi disalin dengan cara yang sama.
        if !semua.is_empty() {
            log_file::tambah(&mysql_error_log(), &semua);
        }
        if init_berhasil(&res, data_dir) {
            let _ = std::fs::remove_file(&penanda);
            return Ok(None);
        }
        let galat = if res.dibatalkan {
            self.say(Pesan::baru("Penyiapan folder data dibatalkan."));
            None
        } else {
            // macOS: init mematuhi log-error di my.ini, jadi sebabnya ada di
            // mysql-error.log, bukan di keluaran.
            #[cfg(unix)]
            let semua = if semua.trim().is_empty() { ekor_berkas(&mysql_error_log(), 15) } else { semua };
            let galat = Pesan::dengan(
                "Gagal menyiapkan folder data{0}:\n{1}",
                &[if res.timed_out { " (melewati batas waktu)" } else { "" }, &semua],
            );
            self.say(galat.clone());
            Some(galat)
        };
        // Sisa init yang gagal atau dibatalkan membuat percobaan berikutnya
        // tertolak ("data directory is not empty") atau dikira sudah siap.
        // Folder yang gagal dipindah tetap berpenanda: start berikutnya tidak
        // menganggapnya siap dan mencoba memindahnya lagi.
        if !kosong_sebelumnya || !Path::new(data_dir).is_dir() || self.sisihkan(data_dir) {
            let _ = std::fs::remove_file(&penanda);
        }
        Ok(galat)
    }

    /// Pindahkan sisa init ke `<folder>.gagal-<waktu>`. Dipindah, tidak
    /// dihapus - siapa tahu ada yang ingin melihatnya. Benar bila berhasil.
    /// Dicoba beberapa kali: proses init yang baru dibunuh bisa masih
    /// memegang berkasnya sesaat.
    fn sisihkan(&self, data_dir: &str) -> bool {
        // Dua sisa dalam detik yang sama (init terputus lalu init baru yang
        // gagal) tidak boleh berebut nama.
        let dasar = format!("{}.gagal-{}", tanpa_ujung(data_dir), waktu::cap_lokal_berkas());
        let sisih = (1..100)
            .map(|i| if i == 1 { dasar.clone() } else { format!("{dasar}-{i}") })
            .find(|s| !Path::new(s).exists())
            .unwrap_or(dasar);
        let mut hasil = std::fs::rename(data_dir, &sisih);
        for _ in 0..15 {
            if hasil.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
            hasil = std::fs::rename(data_dir, &sisih);
        }
        match hasil {
            Ok(()) => {
                self.say(Pesan::dengan(
                    "Sisa percobaan yang gagal dipindah ke {0} - start berikutnya akan menyiapkan folder data dari awal.",
                    &[&sisih],
                ));
                true
            }
            Err(e) => {
                self.say(Pesan::dengan(
                    "Sisa percobaan yang gagal tidak bisa dipindah ({0}). Kosongkan {1} sebelum mencoba lagi.",
                    &[&e.to_string(), data_dir],
                ));
                false
            }
        }
    }
}

/// Perintah inisialisasi folder data: (exe, argumen).
#[cfg(windows)]
fn perintah_init(mysql: &BinPackage, my_ini: &str, data_dir: &str) -> (String, String) {
    let bin = Path::new(&mysql.path).join("bin");
    let install = bin.join("mysql_install_db.exe");
    if install.is_file() {
        // MariaDB: mysqld --initialize tidak ada di sana.
        (jalur(&install), format!("--datadir=\"{data_dir}\" --service= --password="))
    } else {
        (jalur(&bin.join("mysqld.exe")), format!("--defaults-file=\"{my_ini}\" --initialize-insecure --console"))
    }
}

/// macOS. MariaDB (dikenali dari `mariadb-install-db` atau `mariadbd`):
/// skrip install-db dengan basedir paket - `--service`/`--password` khusus
/// Windows - dan root diautentikasi dengan sandi (`normal`), bukan
/// unix_socket: Phoron masuk lewat TCP sebagai root tanpa sandi. MySQL
/// 5.7/8/9: `mysqld --initialize-insecure` (mysql_install_db 5.7 sudah usang
/// dan tidak dipakai). `--defaults-file` selalu argumen PERTAMA.
#[cfg(unix)]
fn perintah_init(mysql: &BinPackage, my_ini: &str, data_dir: &str) -> (String, String) {
    let akar = Path::new(&mysql.path);
    let bin = akar.join("bin");
    let skrip = [bin.join("mariadb-install-db"), akar.join("scripts").join("mariadb-install-db")]
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| {
            let mariadb = bin.join("mariadbd").is_file();
            let lama = [bin.join("mysql_install_db"), akar.join("scripts").join("mysql_install_db")];
            lama.into_iter().find(|p| mariadb && p.is_file())
        });
    match skrip {
        Some(s) => (
            jalur(&s),
            format!(
                "--defaults-file=\"{my_ini}\" --datadir=\"{data_dir}\" --basedir=\"{}\" \
                 --auth-root-authentication-method=normal",
                mysql.path
            ),
        ),
        None => (exe_mysqld(mysql), format!("--defaults-file=\"{my_ini}\" --initialize-insecure")),
    }
}

/// Beberapa baris terakhir sebuah berkas log yang tidak kosong.
#[cfg(unix)]
fn ekor_berkas(f: &Path, baris: usize) -> String {
    let Ok(isi) = std::fs::read(f) else { return String::new() };
    let teks = String::from_utf8_lossy(&isi);
    let semua: Vec<&str> = teks.lines().filter(|b| !b.trim().is_empty()).collect();
    semua[semua.len().saturating_sub(baris)..].join("\n")
}

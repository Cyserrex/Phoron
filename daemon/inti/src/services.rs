//! Fitur dari ServiceManager.cs - menyalakan dan mematikan layanan.
//!
//! Apache/Nginx, php-cgi (FastCGI profil dan kolam PHP per situs), dan MySQL
//! dijalankan sebagai proses anak daemon - BUKAN Windows Service. Alasannya
//! sama dengan Laragon: service butuh hak admin untuk dipasang, tetap ada
//! sesudah aplikasi ditutup, dan tidak bisa punya dua versi yang gampang
//! ditukar.
//!
//! Perubahan keadaan dan baris log dikirim sebagai `Peristiwa` lewat penerima
//! (callback atau channel); daemon meneruskannya sebagai `Kabar::Status` dan
//! `Kabar::Log`. Semua fungsi start/stop MEMBLOKIR: daemon memanggilnya dari
//! utas kerja, bukan dari utas pipe.
//!
//! Daftar periksa (pelajaran dari versi C#):
//!
//! Kunci dan peristiwa
//! - Kunci data TIDAK pernah dipegang saat I/O, saat menunggu, atau saat
//!   memanggil penerima: dulu kunci yang dipegang sambil mengangkat peristiwa,
//!   sementara utas lain menunggu kunci yang sama di StopAll, adalah
//!   kebuntuan sempurna. Kabar status diurutkan oleh kunci `siar` tersendiri
//!   yang tidak dipakai di tempat lain.
//! - Uji-lalu-lepas rujukan proses dalam SATU langkah (`lepas_*_jika`): dulu
//!   pengawas kematian proses dan Stop sama-sama melihat rujukan yang sama,
//!   dan penghentian yang DISENGAJA ikut dilaporkan "berhenti sendiri" lalu
//!   lampunya jadi merah sesudah Stop menyetelnya Berhenti. Uji:
//!   `nyata_apache_php`, `nyata_mysql_init_dan_rapi`.
//!
//! Start dan stop yang berpapasan (nomor giliran)
//! - Start yang masih berjalan DIPAKAI ULANG oleh start berikutnya: "Nyalakan
//!   semua" dua kali selagi InnoDB memulihkan diri dulu melahirkan dua mysqld,
//!   dan yang memegang 3306 tidak bisa dihentikan lagi. Uji:
//!   `nyata_apache_php` (dua start serentak, satu httpd).
//! - ...tetapi HANYA bila belum dibatalkan stop (giliran sama). Start sesudah
//!   stop menunggu start lama selesai berbenah lalu mulai sendiri. Uji:
//!   `start_basi_tidak_dipakai_ulang`, `nyata_stop_lalu_start_cepat`,
//!   `nyata_mysql_stop_lalu_start_saat_init`.
//! - Langkah start yang lama (`httpd -t`, `nginx -t`, init MySQL) terikat Job
//!   daemon dan dibatalkan stop (`jalankan`): dulu init tidak bisa dihentikan
//!   sampai lima menit dan tertinggal yatim sesudah daemon keluar.
//! - Setiap stop menaikkan nomor giliran PALING AWAL; start memeriksanya
//!   sesudah setiap langkah yang menunggu dan membereskan proses yang sempat
//!   ia lahirkan. Dulu "Matikan semua" di tengah start web membiarkan Apache
//!   hidup di port 80. Uji: `nyata_stop_di_tengah_start`.
//! - Stop di tengah jeda pemeriksaan tidak boleh melaporkan "Apache berhenti
//!   seketika" (lengkap dengan saran VC++) untuk httpd yang baru saja dibunuh
//!   Stop. Uji: `nyata_stop_di_tengah_start`.
//! - Lampu hijau diperiksa SEKALI LAGI sesudah disetel (`selesaikan`): stop
//!   dari utas lain bisa menyelinap tepat sebelumnya.
//! - Galat di tengah start (exe dikarantina antivirus, folder data tak bisa
//!   dibuat) berakhir di Gagal, tidak pernah tersangkut di Menyalakan - juga
//!   bila badan start PANIK (penjaga `JagaMulai`). Uji:
//!   `exe_hilang_berakhir_gagal`, `panik_di_start_berakhir_gagal`.
//! - Proses yang mati di sela pemeriksaan terakhir dan lampu hijau dilaporkan
//!   (sekali), bukan ditimpa Jalan: pengawas diam selama `dalam_start`, dan
//!   `selesaikan` memeriksa sekali lagi sesudah menyalakan lampu.
//!
//! Web server
//! - Port HTTP (dan HTTPS bila config membukanya) diperiksa dulu dan
//!   pemegangnya disebut: Apache yang gagal mengikat SATU port menolak start
//!   seluruhnya. Uji: `port_terpakai_disebut_pemegangnya`.
//! - Stop web baru selesai sesudah port httpd/nginx dan php-cgi-nya LEPAS
//!   (`tunggu_port_lepas`): TerminateProcess kembali lebih dulu, dan mulai
//!   ulang dulu kadang ditolak "Port 80 sedang dipakai proses tak dikenal"
//!   oleh Apache yang baru saja dimatikan Phoron sendiri. `stop_all` tidak
//!   menunggu: tidak ada start sesudahnya, dan Windows log off tidak boleh
//!   tertahan. Uji: `stop_web_menunggu_port_dilepas`,
//!   `nyata_mulai_ulang_apache_beruntun`.
//! - Config diuji (`httpd -t`, `nginx -t`) sebelum start: httpd yang salah
//!   config mati seketika tanpa satu baris keterangan. Gagal + petunjuk runtime
//!   VC++ (`bin::runtime_kurang_semua`). Uji: `nyata_config_ditolak`.
//! - httpd/nginx yang mati dalam jeda pertama dilaporkan dengan ekor
//!   apache-error.log dan petunjuk VC++. Dulu nginx tidak dijaga sama sekali.
//! - Kolam PHP per situs dan php-cgi profil dinyalakan SEBELUM web server.
//!   Kolam yang gagal tidak menggagalkan web server; yang kena disebut.
//! - php-cgi: PHP_FCGI_MAX_REQUESTS=0 (bawaan 500 membuat 503 di tengah
//!   kerja), PHP_FCGI_CHILDREN=4 untuk profil dan 2 untuk kolam (satu
//!   responder melayani permintaan satu per satu). Uji: `env_php_cgi`.
//! - php-cgi yang mati sendiri dinyalakan ulang di port yang sama, paling
//!   banyak 3 kali per menit per port. Uji: `batas_bangkit_per_menit`,
//!   `nyata_nginx_fastcgi_bangkit`.
//! - Proses web yang mati sendiri sesudah "jalan" -> Gagal, php-cgi ikut
//!   dimatikan. Uji: `nyata_apache_php`.
//! - PATH anak diberi folder PHP di depan dan PHPRC ke folder php.ini yang
//!   BENAR-BENAR ditulis (`config::folder_php_ini`); kolam ber-oci8 mendapat
//!   folder Instant Client yang sepadan di depan PATH (`oracle::folder_untuk`).
//!   Uji: `env_php_cgi`.
//!
//! MySQL
//! - Folder data kosong disiapkan dulu (mysqld --initialize-insecure, atau
//!   mysql_install_db untuk MariaDB). Init dianggap berhasil hanya bila tidak
//!   terputus dan (kode 0 atau tabel sistem benar-benar ada): dulu init yang
//!   terputus meninggalkan folder mysql\ dan setiap start sesudahnya gagal.
//!   Sisa init gagal ATAU dibatalkan di folder yang tadinya kosong DIPINDAH
//!   ke `<folder>.gagal-<waktu>`, tidak dihapus. Penanda `<folder>.phoron-init`
//!   ditulis selama init: yang masih ada (daemon mati di tengah init) membuat
//!   folder itu tidak dianggap siap. Uji: `init_berhasil_hanya_bila_tuntas`,
//!   `init_gagal_dipindah`, `init_terputus_tidak_dianggap_siap`,
//!   `nyata_mysql_init_dan_rapi`, `nyata_mariadb_xampp`.
//! - Basis data lama di folder bernama sama milik MySQL lain disebut terang.
//! - mysqld dijalankan dengan --console; salinan keluarannya ditulis Phoron ke
//!   logs\mysql-error.log (--console membuat mysqld mengabaikan log-error).
//! - Siap = port didengar, ditunggu sampai `batas_siap_db` (baku 300 detik,
//!   pesan sabar sesudah 20 detik): dulu mysqld dibunuh di tengah pemulihan
//!   InnoDB dan tidak pernah nyala.
//! - Stop = RAPI: event `MySQLShutdown<PID>` dulu (tanpa sandi), lalu
//!   `SHUTDOWN` lewat klien protokol bawaan (`mysql_klien`, tanpa melahirkan
//!   proses - mysqladmin gagal start saat Windows log off/restart), mysqladmin
//!   sebagai cadangan terakhir, 12 detik, baru paksa. Rujukan dilepas SEBELUM meminta
//!   berhenti - dulu tiap penghentian rapi dilaporkan "MySQL berhenti sendiri
//!   (kode 0)". Uji: `nyata_mysql_init_dan_rapi` ("Shutdown complete").
//! - `stop_all` membunuh paksa hanya web server dan php-cgi; MySQL tetap
//!   dimatikan dengan rapi. Kabar status tetap dikirim.
//! - Folder data dicatat milik paket ini begitu mysqld jalan di atasnya.
//!
//! Proses
//! - Semua anak diikat ke Job Object daemon (`process_job::spawn_terikat`),
//!   terikat SEBELUM jalan: daemon mati -> httpd/mysqld ikut mati.
//! - Mematikan = mematikan POHON proses (httpd dan php-cgi punya anak).
//! - Keluaran layanan diteruskan seluruhnya hanya bila "log rinci" menyala;
//!   bila tidak, hanya baris penting (error, fatal, warning, cannot, failed,
//!   denied) - kegagalan start tidak boleh ikut hilang. Uji: `baris_penting`.
//! - Sisa proses jenis milik Phoron (httpd, mysqld, nginx, php-cgi) di port
//!   profil bisa dihentikan; mysqld diminta berhenti rapi dulu. Uji:
//!   `sisa_tidak_dicari_saat_layanan_jalan`.
//!
//! Beda yang disengaja dengan C# (bug di versi C#, diperbaiki di sini):
//! - httpd/nginx yang mati dalam jeda pertama dulu dilaporkan DUA kali
//!   ("berhenti sendiri" dari pengawas lalu "berhenti seketika" dari start).
//!   Kini pengawas diam selama start masih memeriksa prosesnya (`dalam_start`).
//! - php-cgi/kolam yang mati dalam jeda 600 ms dulu bisa hilang tanpa pesan
//!   (pengawas melepasnya diam-diam karena status belum Jalan), dan stop di
//!   tengah jeda itu dilaporkan "php-cgi berhenti seketika". Kini start yang
//!   melapor, dan hanya bila tidak dibatalkan.
//! - httpd yang gagal dilahirkan dulu meninggalkan php-cgi dan kolamnya hidup.
//! - Nginx yang mati sendiri dulu menyuruh membuka apache-error.log.
//! - mysqld yang lahir lalu mati sebelum rujukannya dipasang dulu membuat
//!   status tersangkut di Menyalakan; kini start sendiri yang melapor.
//! - mysqld yang diminta stop tepat saat dinyatakan jalan dulu dibunuh paksa;
//!   kini dimatikan rapi.
//! - Start yang sudah dibatalkan stop dulu dipakai ulang (lihat di atas).
//! - Stop MySQL mendahulukan port dan paket yang tercatat saat mysqld
//!   dinyalakan, bukan profil terkini (yang portnya bisa sudah disunting).
//! - `sisa_proses` kosong juga selama layanan kita Menyalakan/Mematikan: dulu
//!   httpd dalam jeda pemeriksaan bisa dibunuh sebagai "sisa".
//! - Nginx dijalankan dengan awalan (`-p`) folder Phoron (`tmp\nginx`), bukan
//!   folder paket: logs\error.log dan temp\*_temp-nya dulu menulisi bin.
//! - Init MySQL bisa dibatalkan (C# tidak memberi token pembatalan).
//!
//! macOS (MAC.md, "Pohon proses"):
//! - Tiap anak dilahirkan sebagai pemimpin grup proses barunya sendiri
//!   (`process_job`), dan dicatat di `tmp/proses/<pid>.pid` supaya daemon
//!   berikutnya bisa membersihkan sisa daemon yang mati paksa.
//! - Mematikan = SIGTERM ke grup, tunggu [`TENGGANG_TERM`], baru SIGKILL.
//!   Begitu pemimpin grup keluar, pengawas menyapu anggota grup yang tersisa
//!   dengan SIGKILL: anak php-cgi/httpd yatim tetap memegang port.
//! - httpd dijalankan dengan `-D FOREGROUND`, nginx dengan `-g "daemon off;"`:
//!   keduanya bercabang ke latar di unix, dan induk yang keluar kode 0 akan
//!   dilaporkan "berhenti seketika".
//! - mysqld: `--defaults-file` sebagai argumen PERTAMA, tanpa `--console`
//!   (khusus Windows); stop rapi = SIGTERM ke PID yang sudah dipastikan
//!   bernama mysqld/mariadbd.
//! - PATH anak diperkaya bin+sbin Homebrew (daemon dari launchd/GUI hanya
//!   punya /usr/bin:/bin:/usr/sbin:/sbin), dan `PHP_INI_SCAN_DIR` dikosongkan
//!   supaya conf.d Homebrew tidak ikut dimuat di samping php.ini Phoron.
//! - Proses yang mati karena sinyal tidak punya kode keluar: yang dilaporkan
//!   nama sinyalnya ("kode SIGKILL"), bukan -1.

use crate::config;
use crate::model::{BinPackage, Profile, ServiceKind, ServiceState};
use crate::protokol::{Pesan, StatusLayanan};
use crate::{log_file, port, process_job, shell};
use std::collections::HashMap;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

mod db;
mod web;

#[cfg(test)]
pub(crate) mod uji;

pub use db::{init_berhasil, minta_mysql_berhenti, mysql_error_log, penanda_init, tabel_sistem_ada};

/// Bendera CreateProcess; diabaikan `process_job` di macOS.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Nama proses yang memang dijalankan Phoron - untuk mengenali sisa.
#[cfg(windows)]
pub const PROSES_KITA: &[&str] = &["httpd", "mysqld", "nginx", "php-cgi"];

/// Nama proses yang memang dijalankan Phoron - untuk mengenali sisa.
/// MariaDB Homebrew menjalankan `mariadbd`.
#[cfg(unix)]
pub const PROSES_KITA: &[&str] = &["httpd", "mysqld", "mariadbd", "nginx", "php-cgi"];

/// Nama proses server MySQL/MariaDB (dari daftar port, tanpa .exe).
fn nama_mysqld(nama: &str) -> bool {
    #[cfg(windows)]
    return nama.eq_ignore_ascii_case("mysqld");
    #[cfg(unix)]
    return nama.eq_ignore_ascii_case("mysqld") || nama.eq_ignore_ascii_case("mariadbd");
}

/// "logs\<nama>" (Windows) atau "logs/<nama>" untuk teks pesan.
fn log_rel(nama: &str) -> String {
    format!("logs{}{nama}", std::path::MAIN_SEPARATOR)
}

/// Kabar dari pengelola layanan.
#[derive(Debug, Clone, PartialEq)]
pub enum Peristiwa {
    /// Keadaan kedua layanan sesudah berubah (diteruskan sebagai Kabar::Status).
    Status(StatusLayanan),
    /// Satu baris log Aktivitas (diteruskan sebagai Kabar::Log).
    Log(Pesan),
}

type Penerima = Arc<dyn Fn(Peristiwa) + Send + Sync>;

/// Hasil langkah start: `Err` = galat tak terduga (I/O), dilaporkan sebagai
/// "... tidak bisa dinyalakan: <sebab>".
type Lanjut<T> = Result<T, String>;

/// Cara menyalakan ulang sebuah php-cgi (kolam atau milik profil).
#[derive(Debug, Clone)]
struct Resep {
    exe: String,
    args: String,
    kerja_di: String,
    env: HashMap<String, String>,
    tag: String,
    /// Untuk pesan: "php-cgi" atau "PHP 8.3.12 (api, bbs)".
    nama: String,
    port: u16,
    kolam: bool,
}

/// Satu proses anak. Pemilik `Child` adalah utas pengawasnya; yang lain hanya
/// melihat PID dan tanda keluarnya.
struct Proses {
    pid: u32,
    tag: String,
    resep: Option<Resep>,
    /// Benar selama start web masih memeriksa proses ini: kematiannya
    /// dilaporkan start (dengan ekor log), bukan oleh pengawas.
    dalam_start: AtomicBool,
    keluar: AtomicBool,
    kode: AtomicI32,
    /// Sinyal yang mematikannya (unix); 0 = keluar sendiri dengan `kode`.
    sinyal: AtomicI32,
    tunggu: Mutex<()>,
    cv: Condvar,
}

impl Proses {
    fn keluar(&self) -> bool {
        self.keluar.load(Ordering::SeqCst)
    }

    fn kode(&self) -> i32 {
        self.kode.load(Ordering::SeqCst)
    }

    fn sinyal(&self) -> i32 {
        self.sinyal.load(Ordering::SeqCst)
    }

    /// Kode keluar untuk pesan: angka, atau nama sinyal (unix) bila proses
    /// dimatikan sinyal.
    fn kode_teks(&self) -> String {
        teks_kode(self.kode(), self.sinyal())
    }

    /// Tunggu proses berakhir paling lama `batas`; benar bila sudah berakhir.
    fn tunggu_keluar(&self, batas: Duration) -> bool {
        let mulai = Instant::now();
        let mut g = kunci(&self.tunggu);
        while !self.keluar() {
            let Some(sisa) = batas.checked_sub(mulai.elapsed()) else { return false };
            if sisa.is_zero() {
                return false;
            }
            g = self.cv.wait_timeout(g, sisa).map(|(g, _)| g).unwrap_or_else(|e| e.into_inner().0);
        }
        true
    }

    /// Matikan pohon prosesnya bila masih hidup.
    ///
    /// kill_tree memotret pohonnya dulu, baru membunuh. httpd yang baru
    /// lahir bisa melahirkan anak tepat di antara keduanya (terlihat pada stop
    /// di tengah start): anak itu yatim dan tetap memegang port. Karena itu
    /// keturunan yang masih hidup dicari lagi sesudahnya - induk yang sudah
    /// mati tetap tercatat sebagai induk mereka.
    ///
    /// Pencarian ulang itu WAJIB dijaga waktu lahir akar (dipotret sebelum
    /// akar dimatikan): proses yang lebih tua dari akar tapi PID induknya
    /// kebetulan sama bukan anaknya. Dulu pencarian ini tanpa jaga dan bisa
    /// membunuh phorond sendiri atau explorer.exe. Waktu lahir yang tak
    /// terbaca = tidak mencari ulang sama sekali, bukan mencari tanpa jaga.
    #[cfg(windows)]
    fn bunuh(&self) {
        if self.keluar() {
            return;
        }
        let lahir_akar = process_job::lahir(self.pid);
        shell::kill_tree(self.pid);
        let Some(lahir_akar) = lahir_akar else { return };
        for _ in 0..3 {
            let sisa: Vec<u32> = process_job::keturunan_sejak(self.pid, lahir_akar)
                .into_iter()
                .filter(|p| process_job::masih_hidup(*p))
                .collect();
            if sisa.is_empty() {
                break;
            }
            for p in sisa {
                shell::kill_tree(p);
            }
        }
    }

    /// Matikan grup prosesnya: SIGTERM, tunggu [`TENGGANG_TERM`], baru paksa
    /// (`kill_tree` = SIGKILL ke akar, keturunan, dan grupnya). Tidak ada
    /// balapan potret seperti di Windows: cucu yang lahir kapan pun ada di
    /// grup yang sama.
    #[cfg(unix)]
    fn bunuh(&self) {
        if self.keluar() {
            return;
        }
        term_grup(self.pid);
        self.paksa_bila_hidup(TENGGANG_TERM);
    }

    /// Sesudah SIGTERM: tunggu paling lama `batas`, lalu SIGKILL bila masih
    /// hidup.
    #[cfg(unix)]
    fn paksa_bila_hidup(&self, batas: Duration) {
        if !self.tunggu_keluar(batas) {
            shell::kill_tree(self.pid);
        }
    }

    fn tandai_keluar(&self, kode: i32, sinyal: i32) {
        self.kode.store(kode, Ordering::SeqCst);
        self.sinyal.store(sinyal, Ordering::SeqCst);
        let _g = kunci(&self.tunggu);
        self.keluar.store(true, Ordering::SeqCst);
        self.cv.notify_all();
    }
}

/// Start yang sedang berjalan; start berikutnya pada giliran yang SAMA
/// menunggu hasilnya.
struct Mulai {
    /// Nomor giliran saat start ini dimulai. Berbeda dengan giliran kini =
    /// start ini sudah dibatalkan stop dan tidak boleh dipakai ulang.
    giliran: u64,
    hasil: Mutex<Option<bool>>,
    cv: Condvar,
}

impl Mulai {
    fn baru(giliran: u64) -> Mulai {
        Mulai { giliran, hasil: Mutex::new(None), cv: Condvar::new() }
    }

    fn selesai(&self) -> bool {
        kunci(&self.hasil).is_some()
    }

    fn tunggu(&self) -> bool {
        let mut g = kunci(&self.hasil);
        loop {
            if let Some(h) = *g {
                return h;
            }
            g = self.cv.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Tunggu paling lama `batas`; benar bila start ini sudah selesai.
    fn tunggu_batas(&self, batas: Duration) -> bool {
        let mulai = Instant::now();
        let mut g = kunci(&self.hasil);
        while g.is_none() {
            let Some(sisa) = batas.checked_sub(mulai.elapsed()).filter(|s| !s.is_zero()) else { return false };
            g = self.cv.wait_timeout(g, sisa).map(|(g, _)| g).unwrap_or_else(|e| e.into_inner().0);
        }
        true
    }

    fn isi(&self, h: bool) {
        *kunci(&self.hasil) = Some(h);
        self.cv.notify_all();
    }
}

/// Penjaga badan start. Bila badan start panik (daemon memakai panic=unwind
/// dan menangkapnya per perintah), `Drop` tetap mengisi hasil `Mulai` - tanpa
/// itu setiap start berikutnya menunggu selamanya - dan mengembalikan status
/// ke Gagal, bukan tertinggal di Menyalakan. Proses yang sempat dilahirkan
/// start itu dibereskan.
struct JagaMulai<'a> {
    layanan: &'a Layanan,
    jenis: ServiceKind,
    mulai: &'a Mulai,
    g: u64,
    tuntas: bool,
}

impl Drop for JagaMulai<'_> {
    fn drop(&mut self) {
        if self.tuntas {
            return;
        }
        let l = self.layanan;
        // Hanya proses yang masih dipegang START (dalam_start): yang sudah
        // dinyatakan jalan bukan urusan penjaga ini.
        let (sisa, paket, port) = {
            let mut d = l.data();
            let (paket, port) = (d.db_paket.clone(), d.db_port);
            let slot = match self.jenis {
                ServiceKind::Web => &mut d.web,
                ServiceKind::Db => &mut d.db,
            };
            let sisa =
                if slot.as_ref().is_some_and(|p| p.dalam_start.load(Ordering::SeqCst)) { slot.take() } else { None };
            (sisa, paket, port)
        };
        if let Some(p) = sisa {
            match self.jenis {
                ServiceKind::Web => p.bunuh(),
                // MySQL tetap dimatikan dengan rapi, panik atau tidak.
                ServiceKind::Db => {
                    let _ = l.matikan_mysql_rapi(&p, paket.as_ref(), port);
                }
            }
        }
        if self.jenis == ServiceKind::Web {
            l.stop_fastcgi();
        }
        self.mulai.isi(false);
        if !l.batal(self.jenis, self.g) {
            let kunci_pesan = match self.jenis {
                ServiceKind::Web => "Web server tidak bisa dinyalakan karena galat di dalam Phoron.",
                ServiceKind::Db => "MySQL tidak bisa dinyalakan karena galat di dalam Phoron.",
            };
            l.gagal(self.jenis, Pesan::baru(kunci_pesan));
        }
        // Dibatalkan: stop yang membatalkannya sudah menyetel keadaannya.
    }
}

struct Data {
    web: Option<Arc<Proses>>,
    db: Option<Arc<Proses>>,
    fcgi: Option<Arc<Proses>>,
    kolam: Vec<Arc<Proses>>,
    /// Kapan saja php-cgi di tiap port dinyalakan ulang dalam semenit terakhir.
    bangkit: HashMap<u16, Vec<Instant>>,
    mulai_web: Option<Arc<Mulai>>,
    mulai_db: Option<Arc<Mulai>>,
    /// Paket dan port mysqld yang sedang dijalankan: `stop_all` tidak menerima
    /// profil, padahal cadangan penghentian rapinya (mysqladmin) butuh keduanya.
    db_paket: Option<BinPackage>,
    db_port: u16,
}

struct Keadaan {
    web: ServiceState,
    db: ServiceState,
    galat_web: Option<Pesan>,
    galat_db: Option<Pesan>,
}

struct Inti {
    data: Mutex<Data>,
    keadaan: Mutex<Keadaan>,
    /// Hanya mengurutkan kabar status; tidak dipakai untuk hal lain.
    siar: Mutex<()>,
    penerima: Penerima,
    giliran_web: AtomicU64,
    giliran_db: AtomicU64,
    log_rinci: AtomicBool,
    batas_siap_db_ms: AtomicU64,
    /// Job khusus (uji); `None` = job daemon.
    job: Option<Arc<process_job::Job>>,
}

/// Pengelola layanan. Murah di-clone; semua salinan berbagi keadaan yang sama.
#[derive(Clone)]
pub struct Layanan {
    inti: Arc<Inti>,
}

fn kunci<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn sama(a: &Option<Arc<Proses>>, p: &Arc<Proses>) -> bool {
    a.as_ref().is_some_and(|x| Arc::ptr_eq(x, p))
}

/// Port profil (i32) sebagai u16; nilai di luar rentang jadi 0.
fn port16(p: i32) -> u16 {
    u16::try_from(p).unwrap_or(0)
}

/// `Pesan` lain disambung dengan ekor teks: kuncinya tetap templat utuh yang
/// bisa diterjemahkan, argumennya ikut.
fn sambung(p: Pesan, ekor: &str) -> Pesan {
    Pesan { kunci: format!("{}{}", p.kunci, ekor), args: p.args }
}

/// Baris keluaran yang tetap diteruskan walau log rinci mati: tanpa penyaring
/// ini, mematikan log berarti kegagalan start juga ikut hilang.
pub fn penting(baris: &str) -> bool {
    let l = baris.to_lowercase();
    ["error", "fatal", "warning", "cannot", "failed", "denied"].iter().any(|k| l.contains(k))
}

/// Lingkungan anak: folder PHP di depan PATH supaya exec() dari skrip memakai
/// versi ini, dan PHPRC ke folder php.ini yang benar-benar ditulis.
#[cfg(windows)]
pub fn env_for(php: Option<&BinPackage>, folder_php_ini: Option<&str>) -> HashMap<String, String> {
    let mut env = HashMap::new();
    if let Some(php) = php {
        let path = std::env::var("PATH").unwrap_or_default();
        env.insert("PATH".to_string(), format!("{};{}", php.path, path));
        let rc = folder_php_ini.map(str::to_string).unwrap_or_else(|| config::folder_php_ini(php, false));
        env.insert("PHPRC".to_string(), rc);
    }
    env
}

/// Lingkungan anak (macOS): bin/sbin paket PHP di depan PATH yang diperkaya
/// Homebrew, PHPRC ke folder php.ini yang benar-benar ditulis, dan
/// `PHP_INI_SCAN_DIR` kosong - PHP Homebrew memindai
/// `<prefix>/etc/php/<versi>/conf.d` (ext-*.ini) di samping php.ini, dan
/// ekstensi yang dimuat dua kali membuat "Module already loaded". Nilai
/// kosong = tidak ada folder yang dipindai (dokumentasi php.ini).
#[cfg(unix)]
pub fn env_for(php: Option<&BinPackage>, folder_php_ini: Option<&str>) -> HashMap<String, String> {
    let mut env = HashMap::new();
    if let Some(php) = php {
        let akar = Path::new(&php.path);
        let mut depan: Vec<PathBuf> =
            [akar.join("bin"), akar.join("sbin")].into_iter().filter(|d| d.is_dir()).collect();
        if depan.is_empty() {
            depan.push(akar.to_path_buf());
        }
        env.insert("PATH".to_string(), path_diperkaya(&depan));
        let rc = folder_php_ini.map(str::to_string).unwrap_or_else(|| config::folder_php_ini(php, false));
        env.insert("PHPRC".to_string(), rc);
        env.insert("PHP_INI_SCAN_DIR".to_string(), String::new());
    }
    env
}

/// Prefix Homebrew yang ada di mesin ini: `$HOMEBREW_PREFIX`, lalu
/// /opt/homebrew (Apple Silicon) dan /usr/local (Intel). Urutan itu juga
/// urutan di PATH.
#[cfg(unix)]
pub(crate) fn prefix_homebrew() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    let env = std::env::var_os("HOMEBREW_PREFIX").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty());
    for p in env.into_iter().chain([PathBuf::from("/opt/homebrew"), PathBuf::from("/usr/local")]) {
        if p.join("bin").is_dir() && !v.contains(&p) {
            v.push(p);
        }
    }
    v
}

/// PATH untuk anak: `depan` (urut), lalu bin+sbin Homebrew, lalu PATH
/// daemon, tanpa duplikat. Daemon yang dilahirkan launchd atau aplikasi GUI
/// hanya mewarisi /usr/bin:/bin:/usr/sbin:/sbin - tanpa ini php, node, npm,
/// dan composer Homebrew tidak ditemukan skrip maupun `exec()` PHP.
#[cfg(unix)]
pub(crate) fn path_diperkaya(depan: &[PathBuf]) -> String {
    let mut semua: Vec<String> = depan.iter().map(|d| d.to_string_lossy().into_owned()).collect();
    for p in prefix_homebrew() {
        semua.push(p.join("bin").to_string_lossy().into_owned());
        semua.push(p.join("sbin").to_string_lossy().into_owned());
    }
    let lama = std::env::var("PATH").unwrap_or_default();
    semua.extend(lama.split(':').map(str::to_string));
    if lama.is_empty() {
        // Lingkungan kosong sama sekali: bawaan launchd.
        semua.extend(["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(str::to_string));
    }
    let mut hasil: Vec<String> = Vec::new();
    for d in semua {
        if !d.is_empty() && !hasil.contains(&d) {
            hasil.push(d);
        }
    }
    hasil.join(":")
}

/// Exe pertama yang bisa dijalankan bernama `nama` di PATH `path` (dipisah
/// ':'), seperti execvp tetapi tanpa menjalankan apa pun.
#[cfg(unix)]
pub(crate) fn cari_di_path(nama: &str, path: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    path.split(':')
        .filter(|d| !d.is_empty())
        .map(|d| Path::new(d).join(nama))
        .find(|f| f.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// Jalur exe di dalam folder paket (macOS): calon pertama yang ada, relatif
/// terhadap akar paket. Tidak ada satu pun -> calon pertama, supaya galat
/// spawn menyebut jalur yang diharapkan.
#[cfg(unix)]
pub(crate) fn exe_paket(akar: &str, calon: &[&str]) -> String {
    let a = Path::new(akar);
    let ada = calon.iter().map(|c| a.join(c)).find(|p| p.is_file());
    ada.unwrap_or_else(|| a.join(calon.first().copied().unwrap_or_default())).to_string_lossy().into_owned()
}

/// Kode keluar dan sinyal pembunuh dari hasil `wait`. Di Windows sinyal
/// selalu 0; di unix proses yang dimatikan sinyal tidak punya kode
/// (`ExitStatus::code()` = None) - kodenya -1 dan sinyalnya dicatat.
pub(crate) fn urai_status(s: Option<std::process::ExitStatus>) -> (i32, i32) {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sinyal) = s.and_then(|s| s.signal()) {
            return (-1, sinyal);
        }
    }
    (s.and_then(|s| s.code()).unwrap_or(-1), 0)
}

/// Kode keluar untuk pesan ("1", atau "SIGKILL" untuk proses yang dimatikan
/// sinyal).
pub(crate) fn teks_kode(kode: i32, sinyal: i32) -> String {
    #[cfg(unix)]
    if sinyal != 0 {
        return nama_sinyal(sinyal);
    }
    let _ = sinyal;
    kode.to_string()
}

#[cfg(unix)]
fn nama_sinyal(n: i32) -> String {
    let nama = match n {
        libc::SIGHUP => "SIGHUP",
        libc::SIGINT => "SIGINT",
        libc::SIGQUIT => "SIGQUIT",
        libc::SIGILL => "SIGILL",
        libc::SIGABRT => "SIGABRT",
        libc::SIGBUS => "SIGBUS",
        libc::SIGFPE => "SIGFPE",
        libc::SIGKILL => "SIGKILL",
        libc::SIGSEGV => "SIGSEGV",
        libc::SIGPIPE => "SIGPIPE",
        libc::SIGALRM => "SIGALRM",
        libc::SIGTERM => "SIGTERM",
        libc::SIGUSR1 => "SIGUSR1",
        libc::SIGUSR2 => "SIGUSR2",
        _ => return format!("sinyal {n}"),
    };
    nama.to_string()
}

/// Berapa lama grup proses layanan diberi kesempatan keluar rapi sesudah
/// SIGTERM sebelum SIGKILL. httpd (TERM = berhenti sekarang, anaknya ikut
/// dihentikan), nginx (TERM = fast shutdown), dan php-cgi (induk mematikan
/// pekerjanya) biasanya selesai jauh di bawah ini.
#[cfg(unix)]
pub(crate) const TENGGANG_TERM: Duration = Duration::from_secs(3);

/// PID yang boleh diberi sinyal: bukan 0/1, muat di pid_t, bukan grup daemon
/// sendiri.
#[cfg(unix)]
fn pid_aman(pid: u32) -> bool {
    // SAFETY: getpgrp tidak pernah gagal.
    pid > 1 && pid <= i32::MAX as u32 && pid as i32 != unsafe { libc::getpgrp() }
}

/// SIGTERM ke grup proses `pid` bila ia pemimpin grupnya sendiri (anak Phoron
/// selalu - lihat `process_job`), selain itu ke prosesnya saja. Hanya untuk
/// proses yang masih kita pegang (belum di-wait), jadi PID-nya belum bisa
/// didaur ulang.
///
/// Catatan php-cgi: dengan PHP_FCGI_CHILDREN ia memanggil setsid() supaya
/// pekerjanya satu grup; sebagai pemimpin grup panggilan itu gagal (EPERM)
/// dan diabaikan php-cgi, jadi grupnya tetap grup yang kita buat.
#[cfg(unix)]
pub(crate) fn term_grup(pid: u32) {
    if !pid_aman(pid) {
        return;
    }
    let p = pid as libc::pid_t;
    // SAFETY: getpgid membaca tabel proses; kill/killpg hanya mengirim sinyal.
    unsafe {
        if libc::getpgid(p) == p {
            libc::killpg(p, libc::SIGTERM);
        } else {
            libc::kill(p, libc::SIGTERM);
        }
    }
}

/// Dipanggil pengawas TEPAT sesudah pemimpin grup `pid` di-wait: anggota grup
/// yang tersisa (anak php-cgi/httpd yang yatim karena induknya dibunuh dari
/// luar) disapu dengan SIGKILL - mereka tetap memegang port, dan php-cgi
/// pengganti tidak bisa mengikatnya. Grup yang sudah kosong -> ESRCH. PID
/// grup tidak didaur ulang selama grup itu masih beranggota.
///
/// Ditunggu sebentar (paling lama 1 detik) sampai grupnya benar-benar habis:
/// pemanggil sesudahnya menganggap port-nya sudah lepas.
#[cfg(unix)]
pub(crate) fn sapu_grup(pid: u32) {
    if !pid_aman(pid) {
        return;
    }
    let pg = pid as libc::pid_t;
    // SAFETY: killpg hanya mengirim sinyal; sinyal 0 hanya memeriksa.
    if unsafe { libc::killpg(pg, libc::SIGKILL) } != 0 {
        return; // ESRCH: grup sudah kosong
    }
    let mulai = Instant::now();
    while mulai.elapsed() < Duration::from_secs(1) && unsafe { libc::killpg(pg, 0) } == 0 {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Matikan sekumpulan proses. Di unix semuanya diberi SIGTERM DULU lalu
/// ditunggu bersama (satu tenggang, bukan satu per kolam); Windows membunuh
/// pohonnya satu per satu seperti biasa.
fn bunuh_semua<'a>(daftar: impl IntoIterator<Item = &'a Arc<Proses>>) {
    #[cfg(windows)]
    for p in daftar {
        p.bunuh();
    }
    #[cfg(unix)]
    {
        let hidup: Vec<&Arc<Proses>> = daftar.into_iter().filter(|p| !p.keluar()).collect();
        for p in &hidup {
            term_grup(p.pid);
        }
        let mulai = Instant::now();
        for p in &hidup {
            p.paksa_bila_hidup(TENGGANG_TERM.saturating_sub(mulai.elapsed()));
        }
    }
}

/// Paling lama stop menunggu port proses yang baru dimatikan dilepas.
/// Biasanya di bawah satu milidetik; batas ini hanya untuk proses yang
/// tertahan di kernel (antivirus, I/O yang belum selesai).
#[cfg(windows)]
const TENGGANG_PORT: Duration = Duration::from_secs(3);

/// Tunggu sampai port milik proses-proses yang baru dimatikan benar-benar
/// lepas. TerminateProcess hanya MEMINTA proses berakhir dan langsung
/// kembali. Yang dicari PID-nya, bukan nomor portnya: port yang dipegang
/// aplikasi lain tidak ikut ditunggu.
#[cfg(windows)]
fn tunggu_port_lepas(pid: &[u32]) {
    let mulai = Instant::now();
    while !pid.is_empty() && port::mendengar(pid) && mulai.elapsed() < TENGGANG_PORT {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Di unix `bunuh` sudah menunggu prosesnya keluar dan `sapu_grup` menunggu
/// anaknya habis.
#[cfg(unix)]
fn tunggu_port_lepas(_pid: &[u32]) {}

/// Boleh menyalakan ulang php-cgi lagi? Mencatat saat ini bila boleh.
fn boleh_bangkit(kapan: &mut Vec<Instant>, kini: Instant) -> bool {
    kapan.retain(|t| kini.saturating_duration_since(*t) <= Duration::from_secs(60));
    let boleh = kapan.len() < BANGKIT_MAKS_PER_MENIT;
    if boleh {
        kapan.push(kini);
    }
    boleh
}

const BANGKIT_MAKS_PER_MENIT: usize = 3;

/// Kode keluar proses konsol yang dimatikan Windows saat log off/restart
/// (DBG_TERMINATE_PROCESS). Terukur di phoron.log 16-11 s/d 01-12-2026: setiap
/// kali laptop dimatikan, kolam PHP "berhenti sendiri (kode 1073807364)" lalu
/// dinyalakan ulang - padahal sesinya sedang berakhir.
#[cfg(windows)]
const KODE_AKHIR_SESI: i32 = 0x4001_0004;

/// Proses itu dimatikan Windows karena sesi berakhir, bukan mati sendiri.
#[cfg(windows)]
fn dimatikan_akhir_sesi(kode: i32) -> bool {
    kode == KODE_AKHIR_SESI
}

#[cfg(windows)]
fn akhir_sesi(p: &Proses) -> bool {
    dimatikan_akhir_sesi(p.kode())
}

/// macOS: saat log out/matikan launchd mengirim SIGTERM (lalu SIGKILL) ke
/// proses sesi itu; SIGHUP datang dari terminal yang ditutup. Yang mati
/// karena keduanya tidak dibangkitkan - padanan kode akhir sesi Windows.
/// SIGKILL dan crash (SIGSEGV dst.) tetap dinyalakan ulang. Konsekuensinya:
/// `kill <pid>` (bawaan TERM) dari pengguna juga tidak dibangkitkan.
#[cfg(unix)]
fn akhir_sesi(p: &Proses) -> bool {
    matches!(p.sinyal(), libc::SIGTERM | libc::SIGHUP)
}

impl Layanan {
    pub fn baru(penerima: impl Fn(Peristiwa) + Send + Sync + 'static) -> Layanan {
        Layanan::dengan_job(penerima, None)
    }

    /// Layanan yang peristiwanya dikirim ke channel.
    pub fn dengan_saluran() -> (Layanan, mpsc::Receiver<Peristiwa>) {
        let (tx, rx) = mpsc::channel();
        (Layanan::baru(move |p| drop(tx.send(p))), rx)
    }

    fn dengan_job(penerima: impl Fn(Peristiwa) + Send + Sync + 'static, job: Option<Arc<process_job::Job>>) -> Layanan {
        Layanan {
            inti: Arc::new(Inti {
                data: Mutex::new(Data {
                    web: None,
                    db: None,
                    fcgi: None,
                    kolam: Vec::new(),
                    bangkit: HashMap::new(),
                    mulai_web: None,
                    mulai_db: None,
                    db_paket: None,
                    db_port: 0,
                }),
                keadaan: Mutex::new(Keadaan {
                    web: ServiceState::Berhenti,
                    db: ServiceState::Berhenti,
                    galat_web: None,
                    galat_db: None,
                }),
                siar: Mutex::new(()),
                penerima: Arc::new(penerima),
                giliran_web: AtomicU64::new(0),
                giliran_db: AtomicU64::new(0),
                log_rinci: AtomicBool::new(false),
                batas_siap_db_ms: AtomicU64::new(300_000),
                job,
            }),
        }
    }

    /// "Catat log rinci": teruskan SELURUH keluaran layanan, bukan hanya baris
    /// pentingnya. Mati secara baku: mysqld mencetak ratusan baris tiap menyala.
    pub fn set_log_rinci(&self, rinci: bool) {
        self.inti.log_rinci.store(rinci, Ordering::SeqCst);
    }

    pub fn log_rinci(&self) -> bool {
        self.inti.log_rinci.load(Ordering::SeqCst)
    }

    /// Berapa lama start MySQL menunggu port-nya didengar. Longgar dengan
    /// sengaja: yang ditunggu bisa jadi pemulihan InnoDB.
    pub fn set_batas_siap_db(&self, batas: Duration) {
        self.inti.batas_siap_db_ms.store(batas.as_millis().min(u64::MAX as u128) as u64, Ordering::SeqCst);
    }

    fn batas_siap_db(&self) -> Duration {
        Duration::from_millis(self.inti.batas_siap_db_ms.load(Ordering::SeqCst))
    }

    fn data(&self) -> MutexGuard<'_, Data> {
        kunci(&self.inti.data)
    }

    // ------------------------------------------------------------ keadaan

    pub fn status(&self) -> StatusLayanan {
        let k = kunci(&self.inti.keadaan);
        StatusLayanan { web: k.web, db: k.db, galat_web: k.galat_web.clone(), galat_db: k.galat_db.clone() }
    }

    pub fn web_state(&self) -> ServiceState {
        kunci(&self.inti.keadaan).web
    }

    pub fn db_state(&self) -> ServiceState {
        kunci(&self.inti.keadaan).db
    }

    /// PID web server yang sedang hidup; 0 bila tidak ada.
    pub fn web_pid(&self) -> u32 {
        self.data().web.as_ref().filter(|p| !p.keluar()).map(|p| p.pid).unwrap_or(0)
    }

    pub fn db_pid(&self) -> u32 {
        self.data().db.as_ref().filter(|p| !p.keluar()).map(|p| p.pid).unwrap_or(0)
    }

    /// PID php-cgi profil dan kolam yang sedang dipegang (untuk keterangan).
    pub fn php_cgi_pid(&self) -> Vec<u32> {
        let d = self.data();
        d.fcgi.iter().chain(d.kolam.iter()).filter(|p| !p.keluar()).map(|p| p.pid).collect()
    }

    /// Ubah keadaan; galat hanya disimpan untuk Gagal. Kabar dikirim di luar
    /// kunci data.
    fn ubah(&self, jenis: ServiceKind, state: ServiceState, galat: Option<Pesan>) {
        let _urut = kunci(&self.inti.siar);
        let snap = {
            let mut k = kunci(&self.inti.keadaan);
            let g = if state == ServiceState::Gagal { galat } else { None };
            match jenis {
                ServiceKind::Web => {
                    k.web = state;
                    k.galat_web = g;
                }
                ServiceKind::Db => {
                    k.db = state;
                    k.galat_db = g;
                }
            }
            StatusLayanan { web: k.web, db: k.db, galat_web: k.galat_web.clone(), galat_db: k.galat_db.clone() }
        };
        (self.inti.penerima)(Peristiwa::Status(snap));
    }

    fn say(&self, p: Pesan) {
        (self.inti.penerima)(Peristiwa::Log(p));
    }

    /// Catat pesannya lalu nyatakan Gagal dengan pesan itu. Selalu `false`.
    fn gagal(&self, jenis: ServiceKind, p: Pesan) -> bool {
        self.say(p.clone());
        self.ubah(jenis, ServiceState::Gagal, Some(p));
        false
    }

    // ------------------------------------------------------------ giliran

    fn giliran_ref(&self, jenis: ServiceKind) -> &AtomicU64 {
        match jenis {
            ServiceKind::Web => &self.inti.giliran_web,
            ServiceKind::Db => &self.inti.giliran_db,
        }
    }

    fn giliran(&self, jenis: ServiceKind) -> u64 {
        self.giliran_ref(jenis).load(Ordering::SeqCst)
    }

    fn batal(&self, jenis: ServiceKind, g: u64) -> bool {
        self.giliran(jenis) != g
    }

    fn naikkan_giliran(&self, jenis: ServiceKind) {
        self.giliran_ref(jenis).fetch_add(1, Ordering::SeqCst);
    }

    /// Giliran sekarang, untuk dipotret di awal aksi yang menyalakan lebih
    /// dari satu hal (Nyalakan semua, ganti profil) atau yang lebih dulu
    /// menulis config. Diberikan lagi ke `start_web_sejak`/`start_db_sejak`:
    /// Stop yang datang di antaranya membatalkan start itu.
    pub fn giliran_kini(&self, jenis: ServiceKind) -> u64 {
        self.giliran(jenis)
    }

    /// Jalankan badan start, atau ikut menunggu start yang masih berjalan pada
    /// giliran yang sama. MENJAMIN keadaannya tidak tertinggal di Menyalakan
    /// bila badan start berakhir dengan galat tak terduga ATAU panik.
    ///
    /// Start yang sudah dibatalkan stop (gilirannya basi) TIDAK dipakai ulang:
    /// "Stop lalu Start" cepat, atau ganti profil selagi MySQL masih init, dulu
    /// menerima hasil `false` milik start yang dibatalkan dan tidak menyalakan
    /// apa pun. Start baru menunggu start lama selesai berbenah, lalu mulai
    /// sendiri.
    ///
    /// `awal`: giliran yang dipotret pemanggil di awal aksinya. Bila sudah
    /// berubah, ada Stop sesudah aksi itu dimulai dan start ini batal tanpa
    /// menyentuh apa pun. Dulu giliran baru dibaca di sini, SESUDAH Terapkan
    /// dan sesudah MySQL selesai: "Matikan semua" selagi MySQL masih menyala
    /// membatalkan MySQL, lalu Apache tetap dinyalakan sesudahnya.
    fn antre(&self, jenis: ServiceKind, awal: Option<u64>, kerja: impl FnOnce(u64) -> Lanjut<bool>) -> bool {
        let (mulai, g) = loop {
            let mut d = self.data();
            let g = self.giliran(jenis);
            if awal.is_some_and(|a| a != g) {
                return false;
            }
            let slot = match jenis {
                ServiceKind::Web => &mut d.mulai_web,
                ServiceKind::Db => &mut d.mulai_db,
            };
            match slot.as_ref().filter(|m| !m.selesai()).cloned() {
                Some(m) if m.giliran == g => {
                    drop(d);
                    return m.tunggu();
                }
                Some(m) => {
                    drop(d);
                    m.tunggu();
                }
                None => {
                    let m = Arc::new(Mulai::baru(g));
                    *slot = Some(m.clone());
                    break (m, g);
                }
            }
        };
        let mut jaga = JagaMulai { layanan: self, jenis, mulai: &mulai, g, tuntas: false };
        // Di luar kunci: badan start langsung mengirim kabar.
        let hasil = match kerja(g) {
            Ok(h) => h,
            Err(sebab) => {
                let kunci_pesan = match jenis {
                    ServiceKind::Web => "Web server tidak bisa dinyalakan: {0}",
                    ServiceKind::Db => "MySQL tidak bisa dinyalakan: {0}",
                };
                let p = Pesan::dengan(kunci_pesan, &[&sebab]);
                if self.batal(jenis, g) {
                    self.say(p);
                } else {
                    self.gagal(jenis, p);
                }
                false
            }
        };
        jaga.tuntas = true;
        mulai.isi(hasil);
        hasil
    }

    /// Batalkan start yang sedang berjalan (web dan MySQL) tanpa mematikan
    /// yang sudah jalan. Dipakai saat daemon berhenti.
    pub fn batalkan_start(&self) {
        self.naikkan_giliran(ServiceKind::Web);
        self.naikkan_giliran(ServiceKind::Db);
    }

    /// Tunggu start yang masih berjalan selesai atau selesai berbenah, paling
    /// lama `batas` untuk keduanya. Benar bila tidak ada lagi yang berjalan.
    pub fn tunggu_start(&self, batas: Duration) -> bool {
        let mulai = Instant::now();
        let (w, d) = {
            let d = self.data();
            (d.mulai_web.clone(), d.mulai_db.clone())
        };
        w.iter().chain(d.iter()).all(|m| m.tunggu_batas(batas.saturating_sub(mulai.elapsed())))
    }

    /// Langkah terakhir start: nyatakan Jalan, lalu periksa SEKALI LAGI - stop
    /// dari utas lain bisa menyelinap tepat sebelumnya, dan prosesnya bisa
    /// mati tepat di sela pemeriksaan terakhir dan lampu hijau.
    fn selesaikan(&self, jenis: ServiceKind, g: u64, p: &Arc<Proses>, mysql: Option<&BinPackage>, port: u16) -> bool {
        self.ubah(jenis, ServiceState::Jalan, None);
        if self.batal(jenis, g) {
            match jenis {
                ServiceKind::Web => self.buang_web_yatim(p),
                ServiceKind::Db => {
                    if self.lepas_db_jika(p) {
                        self.matikan_mysql_rapi(p, mysql, port);
                    }
                }
            }
            self.ubah(jenis, ServiceState::Berhenti, None);
            return false;
        }
        // Mulai sekarang pengawas yang melaporkan kematiannya. Selama start
        // berjalan ia diam, jadi proses yang mati tepat sebelum ini (sesudah
        // pemeriksaan terakhir) dilaporkan di sini - sekali, oleh siapa pun
        // yang berhasil melepas rujukannya.
        p.dalam_start.store(false, Ordering::SeqCst);
        if p.keluar() {
            let dilepas = match jenis {
                ServiceKind::Web => self.lepas_web_jika(p),
                ServiceKind::Db => self.lepas_db_jika(p),
            };
            if dilepas {
                self.lapor_mati(jenis, p);
            }
            return false;
        }
        true
    }

    /// Laporkan web server atau mysqld yang mati sendiri (rujukannya sudah
    /// dilepas pemanggil).
    fn lapor_mati(&self, jenis: ServiceKind, p: &Arc<Proses>) {
        let kode = p.kode_teks();
        match jenis {
            ServiceKind::Web => {
                self.stop_fastcgi();
                let log = log_rel(if p.tag == "nginx" { "nginx-error.log" } else { "apache-error.log" });
                let kunci_pesan = format!("{{0}} berhenti sendiri (kode {{1}}). Lihat {log}.");
                self.gagal(ServiceKind::Web, Pesan::dengan(&kunci_pesan, &[&p.tag, &kode]));
            }
            ServiceKind::Db => {
                let kunci_pesan = format!("MySQL berhenti sendiri (kode {{0}}). Lihat {}.", log_rel("mysql-error.log"));
                self.gagal(ServiceKind::Db, Pesan::dengan(&kunci_pesan, &[&kode]));
            }
        }
    }

    // ------------------------------------------------------------ rujukan

    fn ambil_lepas_web(&self) -> Option<Arc<Proses>> {
        self.data().web.take()
    }

    fn ambil_lepas_db(&self) -> Option<Arc<Proses>> {
        self.data().db.take()
    }

    fn lepas_web_jika(&self, p: &Arc<Proses>) -> bool {
        let mut d = self.data();
        if sama(&d.web, p) {
            d.web = None;
            true
        } else {
            false
        }
    }

    fn lepas_db_jika(&self, p: &Arc<Proses>) -> bool {
        let mut d = self.data();
        if sama(&d.db, p) {
            d.db = None;
            true
        } else {
            false
        }
    }

    fn lepas_fcgi_jika(&self, p: &Arc<Proses>) -> bool {
        let mut d = self.data();
        if sama(&d.fcgi, p) {
            d.fcgi = None;
            true
        } else {
            false
        }
    }

    fn lepas_kolam_jika(&self, p: &Arc<Proses>) -> bool {
        let mut d = self.data();
        let n = d.kolam.len();
        d.kolam.retain(|x| !Arc::ptr_eq(x, p));
        d.kolam.len() != n
    }

    // ------------------------------------------------------------ proses

    /// Lahirkan proses yang terikat ke job (daemon, atau job khusus uji)
    /// sebelum sempat jalan.
    fn lahir(&self, cmd: &mut Command) -> std::io::Result<Child> {
        match &self.inti.job {
            Some(j) => j.spawn(cmd, CREATE_NO_WINDOW),
            None => process_job::spawn_terikat(cmd, CREATE_NO_WINDOW),
        }
    }

    /// macOS: lepaskan grup `pid` dari job yang sama dengan [`Self::lahir`]
    /// sesudah pemimpinnya di-wait, supaya pgid yang kelak didaur ulang
    /// tidak ikut ditembak saat job ditutup.
    #[cfg(unix)]
    fn lepas_job(&self, pid: u32) {
        match &self.inti.job {
            Some(j) => j.lepas(pid),
            None => process_job::lepas(pid),
        }
    }

    /// Perintah singkat yang menjadi bagian start (uji config, init MySQL):
    /// terikat ke job - daemon yang mati ikut mematikannya - dan pohonnya
    /// dibunuh begitu stop membatalkan start giliran `g`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn jalankan(
        &self,
        exe: &str,
        args: &str,
        kerja_di: &Path,
        batas_ms: i64,
        env: Option<&HashMap<String, String>>,
        jenis: ServiceKind,
        g: u64,
    ) -> std::io::Result<shell::RunResult> {
        #[cfg(windows)]
        return shell::run_batal(exe, args, Some(kerja_di), batas_ms, env, None, &|c| self.lahir(c), &|| {
            self.batal(jenis, g)
        });
        // macOS: dicatat di pidfile selama berjalan, supaya init yang
        // tertinggal daemon yang mati paksa ikut dibersihkan.
        #[cfg(unix)]
        {
            let pid = std::cell::Cell::new(0u32);
            let lahir = |c: &mut Command| -> std::io::Result<Child> {
                let a = self.lahir(c)?;
                let _ = process_job::catat_pidfile(a.id());
                pid.set(a.id());
                Ok(a)
            };
            let batal = || self.batal(jenis, g);
            let hasil = shell::run_batal(exe, args, Some(kerja_di), batas_ms, env, None, &lahir, &batal);
            if pid.get() > 0 {
                process_job::hapus_pidfile(pid.get());
                self.lepas_job(pid.get());
            }
            hasil
        }
    }

    /// Jalankan satu layanan, terikat ke job sebelum sempat jalan. Keluarannya
    /// dibaca per baris; `salin_ke` = berkas log yang menerima seluruhnya.
    #[allow(clippy::too_many_arguments)]
    fn spawn(
        &self,
        exe: &str,
        args: &str,
        kerja_di: &str,
        env: Option<&HashMap<String, String>>,
        tag: &str,
        salin_ke: Option<PathBuf>,
        resep: Option<Resep>,
        dalam_start: bool,
    ) -> Result<Arc<Proses>, Pesan> {
        let mut cmd = Command::new(exe);
        #[cfg(windows)]
        if !args.is_empty() {
            cmd.raw_arg(args);
        }
        #[cfg(unix)]
        cmd.args(shell::pecah_argumen(args));
        if Path::new(kerja_di).is_dir() {
            cmd.current_dir(kerja_di);
        }
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(env) = env {
            for (k, v) in env {
                cmd.env(k, v);
            }
        }
        let mut anak = match self.lahir(&mut cmd) {
            Ok(a) => a,
            Err(e) => {
                let nama = Path::new(exe).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                return Err(Pesan::dengan("Tidak bisa menjalankan {0}: {1}", &[&nama, &e.to_string()]));
            }
        };
        // macOS: tanpa Job Object, sisa daemon yang mati paksa dikenali lewat
        // pidfile ini (process_job::bersihkan_sisa saat daemon mulai).
        #[cfg(unix)]
        let _ = process_job::catat_pidfile(anak.id());
        let p = Arc::new(Proses {
            pid: anak.id(),
            tag: tag.to_string(),
            resep,
            dalam_start: AtomicBool::new(dalam_start),
            keluar: AtomicBool::new(false),
            kode: AtomicI32::new(0),
            sinyal: AtomicI32::new(0),
            tunggu: Mutex::new(()),
            cv: Condvar::new(),
        });

        let (tx, rx) = mpsc::channel::<()>();
        if let Some(s) = anak.stdout.take() {
            self.baca(s, tag, salin_ke.clone(), tx.clone());
        }
        if let Some(s) = anak.stderr.take() {
            self.baca(s, tag, salin_ke, tx.clone());
        }
        drop(tx);

        // Proses bisa mati sendiri setelah dilaporkan "jalan": httpd yang
        // kehabisan port, mysqld yang gagal memulihkan InnoDB, php-cgi yang
        // ditutup paksa. Tanpa pengawas ini lampu tetap hijau.
        let diri = self.clone();
        let pw = p.clone();
        std::thread::spawn(move || {
            let (kode, sinyal) = urai_status(anak.wait().ok());
            // Sebelum ditandai keluar: siapa pun yang melihat `keluar` boleh
            // menganggap grupnya sudah bersih.
            #[cfg(unix)]
            {
                sapu_grup(pw.pid);
                process_job::hapus_pidfile(pw.pid);
                diri.lepas_job(pw.pid);
            }
            pw.tandai_keluar(kode, sinyal);
            // Kuras keluaran dulu supaya sebab kematiannya tercatat sebelum
            // laporannya, tapi jangan menunggu pipa yang dipegang cucu.
            let _ = rx.recv_timeout(Duration::from_secs(2));
            diri.proses_mati(&pw);
        });
        Ok(p)
    }

    fn baca(&self, r: impl std::io::Read + Send + 'static, tag: &str, salin_ke: Option<PathBuf>, selesai: mpsc::Sender<()>) {
        let diri = self.clone();
        let tag = tag.to_string();
        std::thread::spawn(move || {
            crate::node_runner::per_baris(r, |baris| {
                if baris.trim().is_empty() {
                    return;
                }
                if let Some(f) = &salin_ke {
                    log_file::tambah(f, &baris);
                }
                if diri.inti.log_rinci.load(Ordering::SeqCst) || penting(&baris) {
                    diri.say(Pesan::dengan("[{0}] {1}", &[&tag, &baris]));
                }
            });
            drop(selesai);
        });
    }

    /// Dipanggil pengawas saat sebuah proses berakhir. Hanya berarti bila
    /// proses itu MASIH dipegang: penghentian yang disengaja melepas
    /// rujukannya lebih dulu.
    fn proses_mati(&self, p: &Arc<Proses>) {
        enum Siapa {
            Web,
            Db,
            Php,
        }
        let siapa = {
            let mut d = self.data();
            if (sama(&d.web, p) || sama(&d.db, p)) && p.dalam_start.load(Ordering::SeqCst) {
                // Start yang melapor (web dengan ekor log dan petunjuknya).
                return;
            }
            if sama(&d.web, p) {
                d.web = None;
                Siapa::Web
            } else if sama(&d.db, p) {
                d.db = None;
                Siapa::Db
            } else if let Some(i) = d.kolam.iter().position(|x| Arc::ptr_eq(x, p)) {
                d.kolam.remove(i);
                Siapa::Php
            } else if sama(&d.fcgi, p) {
                d.fcgi = None;
                Siapa::Php
            } else {
                return;
            }
        };
        match siapa {
            Siapa::Web => self.lapor_mati(ServiceKind::Web, p),
            Siapa::Db => self.lapor_mati(ServiceKind::Db, p),
            Siapa::Php => {
                // Web server sedang menyala atau mati: yang melapor start/stop.
                // php-cgi yang dimatikan Windows karena sesi berakhir bukan
                // crash; melahirkan penggantinya di sesi yang sedang dibongkar
                // gagal dengan popup "php-cgi.exe 0xc0000142".
                if self.web_state() == ServiceState::Jalan && !akhir_sesi(p) {
                    if let Some(r) = &p.resep {
                        self.bangkitkan(r.clone(), p.kode_teks());
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ semua

    /// Bunuh semua yang masih dipegang - dipanggil saat daemon berhenti. Web
    /// server dan php-cgi dibunuh paksa; MySQL TIDAK (dulu taskkill /F setiap
    /// Phoron ditutup: pemulihan InnoDB tiap start, MyISAM bisa rusak).
    pub fn stop_all(&self) {
        // Start yang masih berjalan ikut dibatalkan.
        self.naikkan_giliran(ServiceKind::Web);
        self.naikkan_giliran(ServiceKind::Db);
        let (w, f, d, kolam, paket, port) = {
            let mut g = self.data();
            g.bangkit.clear();
            (g.web.take(), g.fcgi.take(), g.db.take(), std::mem::take(&mut g.kolam), g.db_paket.clone(), g.db_port)
        };
        bunuh_semua(w.iter().chain(f.iter()).chain(kolam.iter()));
        if w.is_some() {
            web::hapus_berkas_pid();
        }
        if let Some(d) = d {
            if self.matikan_mysql_rapi(&d, paket.as_ref(), port) {
                self.say(Pesan::baru("MySQL dimatikan dengan rapi."));
            } else {
                self.say(Pesan::baru("MySQL tidak mau berhenti dengan rapi - dimatikan paksa."));
            }
        }
        // Lewat kabar, bukan medan langsung: lampu tidak boleh tetap hijau.
        self.ubah(ServiceKind::Web, ServiceState::Berhenti, None);
        self.ubah(ServiceKind::Db, ServiceState::Berhenti, None);
    }

    // ------------------------------------------------------------ sisa

    /// Port profil yang dipegang proses jenis milik Phoron padahal Phoron ini
    /// tidak merasa menjalankannya - biasanya sisa salinan sebelumnya yang
    /// ditutup paksa. Kosong selama salah satu layanan kita sedang jalan,
    /// menyala, atau dimatikan: httpd yang masih dalam jeda pemeriksaan atau
    /// mysqld yang baru mengikat port adalah milik kita, bukan sisa.
    pub fn sisa_proses(&self, profile: &Profile, https: bool) -> Vec<port::Usage> {
        let sibuk = |s: ServiceState| s.hidup() || s == ServiceState::Mematikan;
        if sibuk(self.web_state()) || sibuk(self.db_state()) {
            return Vec::new();
        }
        port::conflicts(profile, https, true, true)
            .into_iter()
            .filter(|u| PROSES_KITA.contains(&u.process_name.to_lowercase().as_str()))
            .collect()
    }

    /// Hentikan sisa proses itu; mysqld diminta berhenti rapi dulu. Hasil:
    /// pesan untuk yang tetap tidak bisa dihentikan.
    pub fn hentikan_sisa(&self, profile: &Profile, mysql: Option<&BinPackage>, https: bool) -> Vec<Pesan> {
        let mut gagal = Vec::new();
        for u in self.sisa_proses(profile, https) {
            let pid = u.pid.to_string();
            let port_s = u.port.to_string();
            if nama_mysqld(&u.process_name) {
                self.say(Pesan::dengan("Meminta mysqld (PID {0}) berhenti dengan rapi...", &[&pid]));
                // Urutan sama dengan stop biasa (`matikan_mysql_rapi`): event,
                // SHUTDOWN lewat protokol, mysqladmin - dengan akun halaman
                // Basis Data. Dulu cadangannya mysqladmin `-u root` TANPA
                // sandi, yang selalu ditolak begitu root bersandi.
                let diminta = minta_mysql_berhenti(u.pid) || {
                    let s = crate::settings::Settings::load();
                    let pengguna =
                        if s.db_pengguna.trim().is_empty() { "root".to_string() } else { s.db_pengguna.clone() };
                    match crate::mysql_klien::shutdown(u.port, &pengguna, &s.db_sandi) {
                        Ok(()) => true,
                        Err(e) => {
                            let baris = format!("{}  SHUTDOWN lewat protokol gagal: {e}", crate::waktu::lokal_detik());
                            log_file::tambah(&mysql_error_log(), &baris);
                            if let Some(m) = mysql {
                                db::mysqladmin_shutdown(m, u.port, &pengguna, &s.db_sandi);
                            }
                            mysql.is_some()
                        }
                    }
                };
                if diminta {
                    for _ in 0..30 {
                        if port::is_free(u.port) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(400));
                    }
                }
            }
            if !port::is_free(u.port) {
                self.say(Pesan::dengan(
                    "Menghentikan {0} (PID {1}) yang memegang port {2}.",
                    &[&u.process_name, &pid, &port_s],
                ));
                shell::kill_tree(u.pid);
                std::thread::sleep(Duration::from_millis(700));
            }
            // Port yang MASIH terpakai sesudah dibunuh hampir selalu berarti
            // proses itu dijalankan Phoron ber-hak Administrator (macOS:
            // milik root atau pengguna lain, mis. `sudo brew services`).
            if !port::is_free(u.port) {
                #[cfg(windows)]
                let kunci_pesan = if crate::tulis::is_admin() {
                    "{0} (PID {1}) di port {2} tidak bisa dihentikan."
                } else {
                    "{0} (PID {1}) di port {2} tidak bisa dihentikan - proses itu kemungkinan dijalankan \
                     Phoron ber-hak Administrator. Jalankan ulang Phoron sebagai Administrator, lalu coba lagi."
                };
                #[cfg(unix)]
                let kunci_pesan = if crate::tulis::is_admin() {
                    "{0} (PID {1}) di port {2} tidak bisa dihentikan."
                } else {
                    "{0} (PID {1}) di port {2} tidak bisa dihentikan - proses itu kemungkinan milik root atau \
                     pengguna lain (mis. dijalankan lewat sudo). Hentikan dari Terminal: sudo kill {1}"
                };
                gagal.push(Pesan::dengan(kunci_pesan, &[&u.process_name, &pid, &port_s]));
            }
        }
        gagal
    }
}

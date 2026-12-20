//! Fitur: memindai folder bin dan mengenali paket PHP/Apache/Nginx/MySQL/Node.
//!
//! Daftar periksa (dari kasus nyata di versi C#):
//! - Tata letak Laragon (`bin\php\php-8.3.12-...`), langsung di akar, XAMPP
//!   (`xampp\php` tanpa nomor versi), dan WAMP (`bin\php\php8.1.0`) semuanya
//!   tertangani: folder ditelusuri sampai kedalaman terbatas, dan yang
//!   menentukan adalah ADA TIDAKNYA exe, bukan pola nama.
//! - Folder besar yang mustahil berisi paket (htdocs, node_modules, vendor, ...)
//!   tidak dirayapi, supaya akar bin yang salah tidak membuat pemindaian lambat.
//! - Isi sebuah paket tidak ditelusuri ("bin" di dalam Apache bukan folder bin).
//! - Versi, toolset, dan arsitektur dibaca dari NAMA folder - gratis. Hanya bila
//!   namanya bisu (XAMPP), arsitektur dibaca dari header PE dan versi dari
//!   keluaran exe-nya, dengan singgahan per exe+waktu ubah.
//! - PHP Thread Safe ditentukan dari berkas `php*apache2_4.dll`, bukan dari nama:
//!   banyak arsip dinamai seragam padahal isinya NTS.
//! - Nama folder kembar (php-8.3.12 di bin Phoron DAN Laragon, "mysql" di dua
//!   XAMPP) mendapat kunci unik; yang pertama tetap memakai nama polosnya supaya
//!   folder php.ini dan folder datanya tidak berpindah.
//! - Folder yang sama dari dua akar yang beririsan hanya dihitung sekali.
//!
//! macOS (MAC.md):
//! - Akar yang merupakan prefix Homebrew (`/opt/homebrew`, `/usr/local`, atau
//!   folder Cellar/opt-nya) dipindai per formula: php, php@X.Y, httpd, nginx,
//!   mysql, mysql@X.Y, mariadb, mariadb@X.Y, node, node@N. Taut
//!   `opt/<formula>` diikuti ke `Cellar/<formula>/<versi>` (jalur canonical,
//!   jadi Cellar dan opt tidak menghitung paket dua kali). Id = `<formula>-<versi>`.
//! - Akar lain (folder bin Phoron, MAMP) dirayapi seperti di Windows, dengan
//!   exe tanpa akhiran di `bin/` atau `sbin/` (lihat `exe_unix`).
//! - Arsitektur dari header Mach-O/universal (arm64, x86_64), bukan PE; tidak
//!   ada toolset VC dan tidak ada pemeriksaan runtime VC++.
//! - PHP selalu lewat FastCGI: `apache_module_dll` kosong, TS/NTS tidak dipakai.

use crate::model::{BinKind, BinPackage};
use crate::pola;
use crate::protokol::Pesan;
use crate::shell;
use crate::teks::sama_abaikan_besar;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
#[cfg(windows)]
use std::io::{Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;
use std::time::SystemTime;

/// Sedalam apa penelusuran turun dari folder bin: cukup untuk WAMP.
const KEDALAMAN_MAKS: usize = 3;

const LEWATI: &[&str] = &[
    "ext", "conf", "logs", "log", "data", "tmp", "temp", "cache", "backup", "www", "htdocs",
    "public_html", "cgi-bin", "node_modules", ".git", ".svn", "include", "includes", "lib", "libs",
    "share", "man", "doc", "docs", "icons", "error", "modules", "sbin", "sessions", "uploads", "vendor",
];

/// Gabung jalur dengan gaya Windows, tanpa menormalkan apa pun: jalur yang
/// ditampilkan dan disimpan ke profil harus sama dengan yang ditulis orang.
#[cfg(windows)]
pub fn gabung(a: &str, b: &str) -> String {
    if a.is_empty() {
        return b.to_string();
    }
    if a.ends_with(['\\', '/', ':']) {
        format!("{a}{b}")
    } else {
        format!("{a}\\{b}")
    }
}

/// Gabung jalur dengan '/'. Garis miring terbalik di `b` dianggap pemisah
/// folder (`r"conf\httpd.conf"` warisan kode Windows), bukan bagian nama:
/// nama berkas ber-'\' praktis tidak pernah ada, sedangkan tanpa ini jalur
/// itu menjadi SATU nama berkas dan setiap `is_file()` gagal diam-diam.
#[cfg(unix)]
pub fn gabung(a: &str, b: &str) -> String {
    let b = b.replace('\\', "/");
    if a.is_empty() {
        return b;
    }
    if a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

#[cfg(windows)]
fn nama_folder(p: &str) -> &str {
    let t = p.trim_end_matches('\\');
    t.rsplit(['\\', '/']).next().unwrap_or(t)
}

#[cfg(unix)]
fn nama_folder(p: &str) -> &str {
    let t = p.trim_end_matches('/');
    t.rsplit('/').next().unwrap_or(t)
}

/// Subfolder langsung, dalam urutan yang diberikan Windows; galat = kosong.
///
/// `e.path().is_dir()`, bukan `e.file_type().is_dir()`: di Windows yang kedua
/// bernilai false untuk junction (`mklink /J`) dan symlink folder, padahal
/// `Directory.GetDirectories` di C# mengembalikannya. Paket PHP yang ditaruh
/// lewat junction dulu hilang dari daftar dan profil jatuh ke versi lain.
fn subfolder(dir: &str) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    rd.filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| gabung(dir, &e.file_name().to_string_lossy()))
        .collect()
}

/// Pindai semua akar; hasilnya terurut jenis, versi menurun, lalu nama.
pub fn scan_all(roots: &[String]) -> Vec<BinPackage> {
    let mut found: Vec<BinPackage> = Vec::new();
    for root in roots {
        if root.trim().is_empty() || !Path::new(root).is_dir() {
            continue;
        }
        let mut hasil = Vec::new();
        // macOS: akar Homebrew dipindai menurut formulanya, BUKAN dirayapi -
        // perayapan biasa akan menemukan bin/php yang sama lewat Cellar dan
        // lewat opt, dan menamai paketnya dengan nomor versi saja.
        #[cfg(unix)]
        match prefiks_brew_akar(root) {
            Some(prefiks) => pindai_brew(&prefiks, root, &mut hasil),
            None => telusuri(root, root, 0, &mut hasil),
        }
        #[cfg(windows)]
        telusuri(root, root, 0, &mut hasil);
        for pkg in hasil {
            if !found.iter().any(|f| sama_abaikan_besar(&f.path, &pkg.path)) {
                found.push(pkg);
            }
        }
    }
    found.sort_by(|a, b| {
        (a.kind as u8)
            .cmp(&(b.kind as u8))
            .then_with(|| b.parsed().cmp(&a.parsed()))
            .then_with(|| a.id.to_uppercase().cmp(&b.id.to_uppercase()))
    });
    tandai_kembar(&mut found);
    found
}

fn telusuri(dir: &str, root: &str, dalam: usize, keluar: &mut Vec<BinPackage>) {
    for sub in subfolder(dir) {
        let nama = nama_folder(&sub).to_lowercase();
        if LEWATI.contains(&nama.as_str()) {
            continue;
        }
        if let Some(pkg) = identify(&sub, root) {
            keluar.push(pkg);
            continue;
        }
        if dalam < KEDALAMAN_MAKS {
            telusuri(&sub, root, dalam + 1, keluar);
        }
    }
}

/// Kunci unik bagi paket berinama kembar. Urutan daftar menentukan siapa
/// "pertama": dialah yang mempertahankan nama polos.
pub fn tandai_kembar(daftar: &mut [BinPackage]) {
    let mut kelompok: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, p) in daftar.iter().enumerate() {
        let k = format!("{:?}|{}", p.kind, p.id.to_lowercase());
        match kelompok.iter_mut().find(|(x, _)| *x == k) {
            Some((_, v)) => v.push(i),
            None => kelompok.push((k, vec![i])),
        }
    }
    for (_, anggota) in kelompok.into_iter().filter(|(_, v)| v.len() > 1) {
        let mut dipakai: Vec<String> = Vec::new();
        for (n, &i) in anggota.iter().enumerate() {
            let p = &mut daftar[i];
            p.kembar = true;
            let mut kunci =
                if n == 0 { p.id.clone() } else { format!("{}@{}", p.id, tanda_asal(&p.source_root)) };
            // Dua kembaran dari folder bin yang SAMA (bertingkat): diberi nomor.
            if dipakai.iter().any(|d| sama_abaikan_besar(d, &kunci)) {
                kunci = format!("{}-{}", kunci, n + 1);
            }
            dipakai.push(kunci.clone());
            p.kunci = kunci;
        }
    }
}

/// "C:\Phoron\bin" -> "C-Phoron-bin". Aman dipakai sebagai nama folder.
pub fn tanda_asal(root: &str) -> String {
    let s: String = root
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '.' || c == '_' { c } else { '-' })
        .collect();
    let mut s = s;
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let s = s.trim_matches('-');
    if s.is_empty() { "bin".into() } else { s.into() }
}

/// Kenali satu folder sebagai paket, atau None. Nama folder yang menjanjikan
/// (php-..., httpd-...) tanpa exe = instalasi rusak/setengah diekstrak; tidak
/// ditawarkan.
pub fn identify(dir: &str, source_root: &str) -> Option<BinPackage> {
    if !Path::new(dir).is_dir() {
        return None;
    }
    let name = nama_folder(dir).to_string();
    #[cfg(windows)]
    let calon = [
        (BinKind::Php, gabung(dir, "php.exe")),
        (BinKind::Apache, gabung(&gabung(dir, "bin"), "httpd.exe")),
        (BinKind::Nginx, gabung(dir, "nginx.exe")),
        (BinKind::MySql, gabung(&gabung(dir, "bin"), "mysqld.exe")),
        (BinKind::Node, gabung(dir, "node.exe")),
    ];
    #[cfg(unix)]
    let calon = [BinKind::Php, BinKind::Apache, BinKind::Nginx, BinKind::MySql, BinKind::Node]
        .into_iter()
        .filter_map(|k| exe_unix(k, dir).map(|e| (k, e)));
    let (kind, exe) = calon.into_iter().find(|(_, e)| Path::new(e).is_file())?;
    let mut p = umum(kind, dir, &name, source_root, &exe);
    if kind == BinKind::Php {
        let dll = modul_apache(dir);
        p.thread_safe = dll.is_some() || !name.to_lowercase().contains("nts");
        p.apache_module_dll = dll.unwrap_or_default();
        // macOS: PHP selalu lewat FastCGI (MAC.md), jadi label TS/NTS tidak
        // bermakna dan disembunyikan `BinPackage::label`.
        #[cfg(unix)]
        {
            p.thread_safe = false;
        }
    }
    Some(p)
}

/// Exe utama sebuah jenis paket di folder `dir` (macOS/unix): yang pertama
/// ada dari calon di bawah. Tata letak yang ditangani: Homebrew
/// (`Cellar/<formula>/<versi>/bin/...`), MAMP (`bin/php/php8.2.0/bin/php`),
/// dan arsip yang diekstrak ke folder bin Phoron.
/// - PHP: `bin/php` (php-cgi ada di sebelahnya), atau `php` di akar folder.
/// - httpd/nginx/mysqld: `bin/` atau `sbin/`; MariaDB juga `mariadbd`.
/// - Node: `bin/node`, atau `node` di akar folder.
#[cfg(unix)]
pub(crate) fn exe_unix(kind: BinKind, dir: &str) -> Option<String> {
    let calon: &[&str] = match kind {
        BinKind::Php => &["bin/php", "php"],
        BinKind::Apache => &["bin/httpd", "sbin/httpd"],
        BinKind::Nginx => &["bin/nginx", "sbin/nginx", "nginx"],
        BinKind::MySql => &["bin/mysqld", "sbin/mysqld", "bin/mariadbd", "sbin/mariadbd"],
        BinKind::Node => &["bin/node", "node"],
    };
    calon.iter().map(|c| gabung(dir, c)).find(|e| Path::new(e).is_file())
}

/// macOS: tidak ada modul Apache yang dipakai. PHP dilayani lewat kolam
/// php-cgi FastCGI (MAC.md): libphp.so Homebrew menuntut httpd ber-MPM
/// prefork dan arsitektur yang sama persis, dan conf.d Homebrew ikut
/// terbaca lewat mod_php. Kosong = `config::pakai_fastcgi` bernilai benar.
#[cfg(unix)]
fn modul_apache(_dir: &str) -> Option<String> {
    None
}

/// Berkas `php*apache2_4.dll` pertama di folder PHP.
#[cfg(windows)]
fn modul_apache(dir: &str) -> Option<String> {
    let rd = fs::read_dir(dir).ok()?;
    rd.filter_map(|e| e.ok()).find_map(|e| {
        let n = e.file_name().to_string_lossy().to_lowercase();
        (n.starts_with("php") && n.ends_with("apache2_4.dll") && e.path().is_file())
            .then(|| gabung(dir, &e.file_name().to_string_lossy()))
    })
}

fn umum(kind: BinKind, dir: &str, name: &str, root: &str, exe: &str) -> BinPackage {
    let mut p = BinPackage::baru(kind, name, dir, "");
    p.main_exe = exe.into();
    p.source_root = root.into();
    // Node kerap dinamai hanya dengan nomor mayor ("node-v18").
    p.version = pola::versi(name).or_else(|| pola::mayor_saja(name)).unwrap_or("").into();
    // macOS: tidak ada toolset VC/VS, dan arsitektur selalu dari header
    // Mach-O (nama folder Homebrew/MAMP tidak menyebutnya).
    #[cfg(windows)]
    {
        p.compiler = pola::kompilator(name).map(str::to_uppercase).unwrap_or_default();
        let lower = name.to_lowercase();
        p.arch = if lower.contains("x64") || lower.contains("win64") {
            "x64".into()
        } else if lower.contains("x86") || lower.contains("win32") {
            "x86".into()
        } else {
            String::new()
        };
    }
    // Nama bisu (gaya XAMPP): barulah binernya sendiri ditanya.
    if p.arch.is_empty() {
        p.arch = arsitektur(exe);
    }
    if p.version.is_empty() {
        p.version = versi_exe(kind, exe);
    }
    p
}

// ---------------------------------------------------------------- Homebrew

/// Formula Homebrew yang dikenali, dengan jenis paketnya. Versi berformula
/// (`php@8.2`, `mysql@8.0`, `mariadb@10.11`, `node@20`) ikut; formula lain yang
/// kebetulan berawalan sama (`php-cs-fixer`, `nginx-full`) tidak.
#[cfg(unix)]
const FORMULA_BREW: &[(&str, BinKind)] = &[
    ("php", BinKind::Php),
    ("httpd", BinKind::Apache),
    ("nginx", BinKind::Nginx),
    ("mysql", BinKind::MySql),
    ("mariadb", BinKind::MySql),
    ("node", BinKind::Node),
];

/// Jenis paket untuk nama formula, atau None bila bukan formula yang dikenal.
#[cfg(unix)]
fn jenis_formula(nama: &str) -> Option<BinKind> {
    FORMULA_BREW.iter().find_map(|(dasar, k)| {
        if nama == *dasar {
            return Some(*k);
        }
        let sisa = nama.strip_prefix(dasar)?.strip_prefix('@')?;
        (!sisa.is_empty() && sisa.chars().all(|c| c.is_ascii_digit() || c == '.')).then_some(*k)
    })
}

/// Prefix Homebrew bila `root` menunjuk ke sana: prefix itu sendiri
/// (`/opt/homebrew`, `/usr/local`), atau folder `Cellar`/`opt` di dalamnya.
/// Folder tanpa `Cellar` bukan prefix (di Mac Apple Silicon `/usr/local` ada
/// tapi biasanya bukan milik Homebrew).
#[cfg(unix)]
fn prefiks_brew_akar(root: &str) -> Option<std::path::PathBuf> {
    let p = Path::new(root.trim_end_matches('/'));
    if p.join("Cellar").is_dir() {
        return Some(p.to_path_buf());
    }
    let nama = p.file_name()?.to_string_lossy().to_string();
    let induk = p.parent()?;
    ((nama == "Cellar" || nama == "opt") && induk.join("Cellar").is_dir()).then(|| induk.to_path_buf())
}

/// Prefix Homebrew pemilik sebuah folder paket `<prefix>/Cellar/<formula>/<versi>`
/// (jalur hasil pemindaian selalu bentuk Cellar yang sudah di-canonicalize).
/// Config vendor (httpd.conf, mime.types, php.ini) ada di `<prefix>/etc`,
/// BUKAN di folder paket.
#[cfg(unix)]
pub fn prefiks_homebrew(folder_paket: &str) -> Option<std::path::PathBuf> {
    let p = Path::new(folder_paket.trim_end_matches('/'));
    let formula = p.parent()?;
    let cellar = formula.parent()?;
    (cellar.file_name()? == "Cellar").then(|| cellar.parent().map(Path::to_path_buf)).flatten()
}

/// Pindai satu prefix Homebrew. Yang dipakai Homebrew ditaut dari
/// `opt/<formula>` ke `Cellar/<formula>/<versi>`; versi lama yang belum
/// dibersihkan `brew cleanup` hanya ada di Cellar - keduanya ditawarkan, dan
/// jalur yang sama (opt alias seperti `php@8.4` -> `Cellar/php/8.4.x`) hanya
/// dihitung sekali karena semuanya di-canonicalize.
///
/// Id paket = `<formula>-<versi>` (mis. `php@8.2-8.2.27`): folder Cellar
/// hanya bernama versi. Versinya diambil dari NAMA FOLDER versi, bukan dari
/// id - `pola::versi("php@8.2-8.2.27")` akan menangkap "8.2" milik nama
/// formulanya. Revisi Homebrew (`_1` pada `8.3.12_1`) tidak ikut versi.
#[cfg(unix)]
fn pindai_brew(prefiks: &Path, root: &str, keluar: &mut Vec<BinPackage>) {
    let mut calon: Vec<std::path::PathBuf> = Vec::new();
    let mut tambah = |p: std::path::PathBuf| {
        if let Ok(c) = fs::canonicalize(&p) {
            if c.is_dir() && !calon.contains(&c) {
                calon.push(c);
            }
        }
    };
    if let Ok(rd) = fs::read_dir(prefiks.join("opt")) {
        for e in rd.flatten() {
            if jenis_formula(&e.file_name().to_string_lossy()).is_some() {
                tambah(e.path());
            }
        }
    }
    if let Ok(rd) = fs::read_dir(prefiks.join("Cellar")) {
        let mut formula: Vec<_> = rd.flatten().collect();
        formula.sort_by_key(|e| e.file_name());
        for f in formula {
            if jenis_formula(&f.file_name().to_string_lossy()).is_none() {
                continue;
            }
            let Ok(versi) = fs::read_dir(f.path()) else { continue };
            let mut versi: Vec<_> = versi.flatten().collect();
            versi.sort_by_key(|e| e.file_name());
            for v in versi {
                tambah(v.path());
            }
        }
    }
    for dir in calon {
        // Nama formula dari jalur Cellar yang sudah di-canonicalize, bukan dari
        // nama taut opt (alias `php@8.4` menunjuk formula `php`).
        let Some(formula) = dir.parent().and_then(|f| f.file_name()).map(|f| f.to_string_lossy().into_owned())
        else {
            continue;
        };
        let Some(kind) = jenis_formula(&formula) else { continue };
        let dir_s = dir.to_string_lossy().into_owned();
        let Some(exe) = exe_unix(kind, &dir_s) else { continue };
        let nama_versi = nama_folder(&dir_s).to_string();
        let versi = pola::versi(&nama_versi).unwrap_or_else(|| nama_versi.split('_').next().unwrap_or(&nama_versi));
        let mut p = BinPackage::baru(kind, &format!("{formula}-{versi}"), &dir_s, versi);
        p.main_exe = exe;
        p.source_root = root.into();
        p.arch = arsitektur(&p.main_exe);
        keluar.push(p);
    }
}

// ------------------------------------------------------------ penyelidikan

type Singgahan = Mutex<Option<HashMap<String, String>>>;
static SINGGAH_ARCH: Singgahan = Mutex::new(None);
static SINGGAH_VERSI: Singgahan = Mutex::new(None);

fn kunci_exe(exe: &str) -> String {
    let t = fs::metadata(exe)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}|{}", exe.to_lowercase(), t)
}

fn singgah(tempat: &Singgahan, kunci: String, hitung: impl FnOnce() -> String) -> String {
    if let Some(v) = tempat.lock().unwrap().get_or_insert_with(HashMap::new).get(&kunci) {
        return v.clone();
    }
    let v = hitung();
    tempat.lock().unwrap().get_or_insert_with(HashMap::new).insert(kunci, v.clone());
    v
}

/// Arsitektur dari header PE: tidak menjalankan apa pun, aman walau exe rusak.
pub fn arsitektur(exe: &str) -> String {
    if !Path::new(exe).is_file() {
        return String::new();
    }
    #[cfg(windows)]
    let baca = baca_pe;
    #[cfg(unix)]
    let baca = baca_macho;
    singgah(&SINGGAH_ARCH, kunci_exe(exe), || baca(exe).unwrap_or_default())
}

/// Nama arsitektur mesin ini dalam ejaan `arsitektur` macOS. Proses yang
/// berjalan lewat Rosetta melaporkan x86_64 - memang itulah irisan biner
/// universal yang akan dipilih untuknya.
#[cfg(unix)]
pub fn arsitektur_mesin() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86" => "x86",
        a => a,
    }
}

/// Arsitektur dari header Mach-O (`<mach-o/loader.h>`, `<mach-o/fat.h>`):
/// - tipis: magic MH_MAGIC_64 0xFEEDFACF (atau MH_MAGIC 0xFEEDFACE) dalam
///   urutan bita mesin, lalu `cputype`;
/// - universal: FAT_MAGIC 0xCAFEBABE / FAT_MAGIC_64 0xCAFEBABF big-endian,
///   `nfat_arch`, lalu larik fat_arch (20 bita) / fat_arch_64 (32 bita) yang
///   diawali `cputype`. Dari biner universal dipilih irisan milik mesin ini
///   bila ada - itulah yang dijalankan macOS - selain itu irisan pertama.
///
/// CPU_TYPE_ARM64 = 0x0100000C, CPU_TYPE_X86_64 = 0x01000007 (CPU_ARCH_ABI64
/// | CPU_TYPE_X86), CPU_TYPE_X86 = 7, CPU_TYPE_ARM = 12. Berkas kelas Java
/// juga berawalan 0xCAFEBABE; nfat_arch-nya (versi kelas) jauh di atas 32,
/// jadi ditolak di sini.
#[cfg(unix)]
fn baca_macho(exe: &str) -> Option<String> {
    let mut f = fs::File::open(exe).ok()?;
    let mut b8 = [0u8; 8];
    f.read_exact(&mut b8).ok()?;
    let nama = |cpu: u32| -> &'static str {
        match cpu {
            0x0100_000C => "arm64",
            0x0100_0007 => "x86_64",
            7 => "x86",
            12 => "arm",
            _ => "",
        }
    };
    let kata = |i: usize, le: bool| {
        let b = [b8[i], b8[i + 1], b8[i + 2], b8[i + 3]];
        if le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
    };
    for le in [true, false] {
        if matches!(kata(0, le), 0xFEED_FACF | 0xFEED_FACE) {
            return Some(nama(kata(4, le)).into());
        }
    }
    let ukuran = match kata(0, false) {
        0xCAFE_BABE => 20usize,
        0xCAFE_BABF => 32usize,
        _ => return None,
    };
    let n = kata(4, false) as usize;
    if n == 0 || n > 32 {
        return None;
    }
    let mut daftar = vec![0u8; n * ukuran];
    f.read_exact(&mut daftar).ok()?;
    let irisan: Vec<&'static str> = daftar
        .chunks_exact(ukuran)
        .map(|c| nama(u32::from_be_bytes([c[0], c[1], c[2], c[3]])))
        .filter(|a| !a.is_empty())
        .collect();
    let mesin = arsitektur_mesin();
    irisan.iter().find(|a| **a == mesin).or(irisan.first()).map(|a| a.to_string())
}

#[cfg(windows)]
fn baca_pe(exe: &str) -> Option<String> {
    let mut f = fs::File::open(exe).ok()?;
    let panjang = f.metadata().ok()?.len() as i64;
    let mut b4 = [0u8; 4];
    f.seek(SeekFrom::Start(0x3C)).ok()?;
    f.read_exact(&mut b4).ok()?;
    let awal = i32::from_le_bytes(b4) as i64;
    if awal <= 0 || awal >= panjang - 6 {
        return None;
    }
    f.seek(SeekFrom::Start(awal as u64)).ok()?;
    f.read_exact(&mut b4).ok()?;
    if u32::from_le_bytes(b4) != 0x0000_4550 {
        return None;
    }
    let mut b2 = [0u8; 2];
    f.read_exact(&mut b2).ok()?;
    Some(
        match u16::from_le_bytes(b2) {
            0x8664 => "x64",
            0x014c => "x86",
            0xAA64 => "arm64",
            _ => "",
        }
        .into(),
    )
}

/// Versi menurut program itu sendiri; "" bila tidak pasti - menebak lebih
/// buruk daripada mengaku tidak tahu.
pub fn versi_exe(kind: BinKind, exe: &str) -> String {
    if !Path::new(exe).is_file() {
        return String::new();
    }
    let k = format!("{:?}|{}", kind, kunci_exe(exe));
    singgah(&SINGGAH_VERSI, k, || {
        // -n pada PHP: jangan muat php.ini (lambat, dan menyeret peringatan ekstensi).
        let (arg, awalan, spasi) = match kind {
            BinKind::Php => ("-n -v", "PHP", true),
            BinKind::Apache => ("-v", "Apache/", false),
            BinKind::MySql => ("--version", "Ver", true),
            BinKind::Nginx => ("-v", "nginx/", false),
            BinKind::Node => ("-v", "", false),
        };
        let dir = Path::new(exe).parent().map(Path::to_path_buf);
        // Batas waktu pendek: satu exe rusak tidak boleh menahan daftar versi.
        let Ok(r) = shell::run(exe, arg, dir.as_deref(), 8000, None, None) else { return String::new() };
        let semua = r.all();
        let v = if awalan.is_empty() { pola::versi(&semua) } else { pola::versi_setelah(&semua, awalan, spasi) };
        v.unwrap_or("").to_string()
    })
}

/// Nama modul Apache untuk sebuah PHP. PHP 8 memakai "php_module" tanpa
/// angka; salah menulisnya membuat Apache menolak start tanpa menyebut sebab.
pub fn apache_module_name(php: Option<&BinPackage>) -> &'static str {
    match php.map(|p| p.parsed().0) {
        Some(5) => "php5_module",
        Some(7) => "php7_module",
        _ => "php_module",
    }
}

// --------------------------------------------------------- runtime VC++

/// DLL penanda dan nama paket Redistributable per toolset. VC14 sampai VS18
/// berbagi runtime "140" yang sama; build VS18 butuh terbitan barunya.
#[cfg(windows)]
fn runtime_untuk(toolset: &str) -> Option<(&'static str, &'static str)> {
    match toolset.to_uppercase().as_str() {
        "VC9" => Some(("msvcr90.dll", "Visual C++ 2008")),
        "VC11" => Some(("msvcr110.dll", "Visual C++ 2012")),
        "VC12" => Some(("msvcr120.dll", "Visual C++ 2013")),
        "VC14" | "VC15" | "VS16" | "VS17" => Some(("vcruntime140.dll", "Visual C++ 2015-2022")),
        "VS18" => Some(("vcruntime140.dll", "Visual C++ 2017-2026")),
        _ => None,
    }
}

/// Runtime Visual C++ yang dibutuhkan paket tidak ada di komputer ini.
///
/// Gejalanya menyesatkan: Apache menolak memuat php5apache2_4.dll dengan
/// "The specified module could not be found" - menunjuk DLL PHP, padahal yang
/// hilang msvcr110.dll milik Microsoft. Satu profil gagal sementara profil
/// lain jalan, karena tiap toolset butuh redistributable berbeda.
#[cfg(windows)]
pub fn runtime_kurang(pkg: &BinPackage) -> Option<(String, Pesan)> {
    let (dll, paket) = runtime_untuk(&pkg.compiler)?;
    let arch = if pkg.arch.is_empty() { arsitektur(&pkg.main_exe) } else { pkg.arch.clone() };
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    // DLL 64-bit di System32, yang 32-bit di SysWOW64 - memang terbalik.
    let sistem = if sama_abaikan_besar(&arch, "x86") { "SysWOW64" } else { "System32" };
    let ada = Path::new(&windows).join(sistem).join(dll).is_file()
        // Sebagian build membawa runtime-nya sendiri; itu sah.
        || Path::new(&pkg.path).join(dll).is_file()
        || Path::new(&pkg.path).join("bin").join(dll).is_file();
    if ada {
        return None;
    }
    let jenis = format!("{:?}", pkg.kind);
    let pesan = if arch.is_empty() {
        Pesan::dengan(
            "{0} {1} dibangun dengan {2}, jadi butuh {3} Redistributable yang sesuai. \
             Di komputer ini {4} tidak ada, dan tanpa itu modul PHP tidak bisa dimuat - \
             Apache akan gagal start dengan pesan yang justru menunjuk berkas PHP. \
             Pasang {3} Redistributable dari situs Microsoft.",
            &[&jenis, &pkg.version, &pkg.compiler, paket, dll],
        )
    } else {
        Pesan::dengan(
            "{0} {1} dibangun dengan {2}, jadi butuh {3} Redistributable {4}. \
             Di komputer ini {5} tidak ada, dan tanpa itu modul PHP tidak bisa dimuat - \
             Apache akan gagal start dengan pesan yang justru menunjuk berkas PHP. \
             Pasang {3} Redistributable dari situs Microsoft.",
            &[&jenis, &pkg.version, &pkg.compiler, paket, &arch, dll],
        )
    };
    Some((dll.to_string(), pesan))
}

/// macOS: tidak ada runtime Visual C++. Pustaka Homebrew yang hilang
/// (`Library not loaded`) baru ketahuan saat exe dijalankan, dan pesannya
/// sudah menyebut berkasnya sendiri.
#[cfg(unix)]
pub fn runtime_kurang(_pkg: &BinPackage) -> Option<(String, Pesan)> {
    None
}

/// Keluhan runtime untuk beberapa paket; satu DLL cukup diadukan sekali.
pub fn runtime_kurang_semua(paket: &[&BinPackage]) -> Vec<Pesan> {
    let mut sudah: Vec<String> = Vec::new();
    let mut hasil = Vec::new();
    for p in paket {
        if let Some((dll, pesan)) = runtime_kurang(p) {
            if !sudah.iter().any(|d| sama_abaikan_besar(d, &dll)) {
                sudah.push(dll);
                hasil.push(pesan);
            }
        }
    }
    hasil
}

#[cfg(test)]
mod uji {
    use super::*;

    #[cfg(windows)]
    fn buat(akar: &Path, rel: &str) {
        let p = akar.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        // Bukan PE sah: arsitektur kosong, dan versi dari nama.
        fs::write(p, b"MZ").unwrap();
    }

    fn sandbox(nama: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("phoron-rs-bin-{}-{}", nama, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(windows)]
    #[test]
    fn tata_letak_laragon_wamp_dan_folder_lewati() {
        let d = sandbox("letak");
        buat(&d, r"a\php\php-8.3.12-Win32-vs16-x64\php.exe");
        buat(&d, r"a\php\php-8.3.12-Win32-vs16-x64\php8apache2_4.dll");
        buat(&d, r"a\php\php-7.4.33-nts-Win32-vc15-x64\php.exe");
        buat(&d, r"a\apache\httpd-2.4.62-win64-VS17\bin\httpd.exe");
        buat(&d, r"a\mysql\mysql-8.0.30-winx64\bin\mysqld.exe");
        buat(&d, r"a\nodejs\node-v18\node.exe");
        buat(&d, r"b\bin\php\php8.1.0\php.exe");
        buat(&d, r"a\www\php-9.9.9\php.exe"); // di folder lewati
        buat(&d, r"a\php\php-5.6.40-rusak\README"); // tanpa exe
        let akar = |s: &str| d.join(s).to_string_lossy().into_owned();
        let semua = scan_all(&[akar("a"), akar("b"), akar("a")]);
        let id: Vec<&str> = semua.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            id,
            vec![
                "php-8.3.12-Win32-vs16-x64",
                "php8.1.0",
                "php-7.4.33-nts-Win32-vc15-x64",
                "httpd-2.4.62-win64-VS17",
                "mysql-8.0.30-winx64",
                "node-v18"
            ]
        );
        assert!(semua[0].thread_safe && semua[0].apache_module_dll.ends_with("php8apache2_4.dll"));
        assert!(!semua[2].thread_safe);
        assert_eq!(semua[0].compiler, "VS16");
        assert_eq!(semua[0].arch, "x64");
        assert_eq!(semua[5].version, "18");
        let _ = fs::remove_dir_all(&d);
    }

    /// Padanan UjiTataLetakBin C#: yang menentukan paket adalah ada tidaknya
    /// exe, bukan nama folder - termasuk folder versi langsung di akar, XAMPP
    /// tanpa nomor versi (ketiga jenisnya), dan WAMP di bawah "bin".
    #[cfg(windows)]
    #[test]
    fn tata_letak_xampp_wamp_dan_akar_langsung() {
        let d = sandbox("letak2");
        buat(&d, r"lepas\php-7.4.22-Win32-VC15-x64\php.exe");
        buat(&d, r"xampp\php\php.exe");
        buat(&d, r"xampp\apache\bin\httpd.exe");
        buat(&d, r"xampp\mysql\bin\mysqld.exe");
        buat(&d, r"wamp64\bin\php\php8.1.0\php.exe");
        buat(&d, r"wamp64\bin\apache\apache2.4.51\bin\httpd.exe");
        // Jebakan: folder proyek pengguna tidak boleh ikut dirayapi.
        buat(&d, r"wamp64\www\proyek-saya\php.exe");
        let pindai = |s: &str| scan_all(&[d.join(s).to_string_lossy().into_owned()]);

        let lepas = pindai("lepas");
        assert!(lepas.iter().any(|x| x.kind == BinKind::Php && x.version == "7.4.22"), "{lepas:#?}");
        assert_eq!(lepas[0].compiler, "VC15");

        let xampp = pindai("xampp");
        for k in [BinKind::Php, BinKind::Apache, BinKind::MySql] {
            assert!(xampp.iter().any(|x| x.kind == k), "gaya XAMPP: {k:?} tidak terbaca: {xampp:#?}");
        }
        // Folder tak berversi dan exe palsu: versi kosong, bukan tebakan.
        assert!(xampp.iter().all(|x| x.version.is_empty()));
        let ap = xampp.iter().find(|x| x.kind == BinKind::Apache).unwrap();
        assert!(ap.main_exe.ends_with(r"apache\bin\httpd.exe") && Path::new(&ap.main_exe).is_file());

        let wamp = pindai("wamp64");
        assert!(wamp.iter().any(|x| x.kind == BinKind::Php && x.version == "8.1.0"), "{wamp:#?}");
        assert!(wamp.iter().any(|x| x.kind == BinKind::Apache && x.version == "2.4.51"), "{wamp:#?}");
        assert!(
            !wamp.iter().any(|x| x.path.to_lowercase().contains("proyek-saya")),
            "folder www pengguna ikut dirayapi: {wamp:#?}"
        );

        // Berkas bukan PE tidak membuat penyelidik meledak.
        assert_eq!(arsitektur(&d.join(r"xampp\php\php.exe").to_string_lossy()), "");
        assert_eq!(arsitektur(&d.join("tidak-ada.exe").to_string_lossy()), "");
        // Folder acak (tanpa exe) bukan paket.
        fs::create_dir_all(d.join("acak")).unwrap();
        assert!(identify(&d.join("acak").to_string_lossy(), &d.to_string_lossy()).is_none());
        assert!(identify(&d.join("tidak-ada").to_string_lossy(), &d.to_string_lossy()).is_none());
        let _ = fs::remove_dir_all(&d);
    }

    /// Toolset dan arsitektur Apache terurai dari nama folder yang menyebutnya.
    #[cfg(windows)]
    #[cfg(windows)]
    #[test]
    fn toolset_terbaru_dikenal_pemeriksa_runtime() {
        // Apache Lounge dan PHP 8.6 memakai VS18. Toolset yang tidak dikenal
        // berarti runtime yang hilang tidak pernah disebut.
        assert_eq!(runtime_untuk("vs18"), Some(("vcruntime140.dll", "Visual C++ 2017-2026")));
        assert_eq!(runtime_untuk("VS17"), Some(("vcruntime140.dll", "Visual C++ 2015-2022")));
    }

    #[test]
    fn toolset_apache_dari_nama_folder() {
        let d = sandbox("toolset");
        buat(&d, r"apache\httpd-2.4.57-win64-VS16\bin\httpd.exe");
        buat(&d, r"apache\httpd-2.4.38-win64-VC11\bin\httpd.exe");
        let semua = scan_all(&[d.to_string_lossy().into_owned()]);
        let id: Vec<(&str, &str, &str)> =
            semua.iter().map(|p| (p.version.as_str(), p.compiler.as_str(), p.arch.as_str())).collect();
        assert_eq!(id, vec![("2.4.57", "VS16", "x64"), ("2.4.38", "VC11", "x64")]);
        let _ = fs::remove_dir_all(&d);
    }

    /// Padanan UjiPaketKembar C# (bagian kunci unik), pada paket buatan.
    #[test]
    fn tandai_kembar_kunci_tanda_asal_dan_nilai_simpan() {
        let pk = |kind: BinKind, id: &str, path: &str, root: &str| {
            let mut p = BinPackage::baru(kind, id, path, "1.0");
            p.source_root = root.into();
            p
        };
        let mut v = vec![
            pk(BinKind::Php, "php", r"D:\xampp\php", r"D:\xampp"),
            pk(BinKind::Php, "php", r"C:\xampp\php", r"C:\xampp"),
            pk(BinKind::Php, "php-8.3.12-Win32-vs16-x64", r"C:\Phoron\bin\php\php-8.3.12-Win32-vs16-x64", r"C:\Phoron\bin"),
            pk(BinKind::MySql, "php", r"C:\lain\php", r"C:\lain"),
        ];
        tandai_kembar(&mut v);
        let (d, c, u, m) = (&v[0], &v[1], &v[2], &v[3]);
        // Nama unik: kunci = nama folder, dan yang disimpan tetap nama folder.
        assert!(!u.kembar && u.kunci() == u.id && u.nilai_simpan() == u.id);
        // Kembar pertama mempertahankan nama polos; kembarannya diberi tanda asal.
        assert_eq!(d.kunci(), "php");
        assert_eq!(c.kunci(), "php@C-xampp");
        assert_ne!(d.kunci(), c.kunci());
        // Paket kembar disimpan sebagai jalur lengkap.
        assert_eq!(d.nilai_simpan(), d.path);
        assert_eq!(c.nilai_simpan(), c.path);
        // Nama sama beda jenis bukan kembar.
        assert!(!m.kembar && m.kunci() == "php");
        assert_eq!(tanda_asal(r"C:\Phoron\bin"), "C-Phoron-bin");

        // Tiga kembaran dari folder bin yang SAMA tetap berkunci unik.
        let mut t = vec![
            pk(BinKind::Php, "php", r"E:\x\a\php", r"E:\x"),
            pk(BinKind::Php, "php", r"E:\x\b\php", r"E:\x"),
            pk(BinKind::Php, "php", r"E:\x\c\php", r"E:\x"),
        ];
        tandai_kembar(&mut t);
        let k: Vec<String> = t.iter().map(|p| p.kunci().to_lowercase()).collect();
        assert!(k[0] != k[1] && k[1] != k[2] && k[0] != k[2], "{k:?}");
    }

    #[cfg(windows)]
    #[test]
    fn nama_kembar_diberi_kunci_unik() {
        let d = sandbox("kembar");
        buat(&d, r"c\xampp\php\php.exe");
        buat(&d, r"d\xampp\php\php.exe");
        let akar = |s: &str| d.join(s).join("xampp").to_string_lossy().into_owned();
        let semua = scan_all(&[akar("c"), akar("d")]);
        assert_eq!(semua.len(), 2);
        assert!(semua.iter().all(|p| p.kembar));
        assert_eq!(semua[0].kunci(), "php");
        assert!(semua[1].kunci().starts_with("php@") && semua[1].kunci().ends_with("d-xampp"));
        assert_eq!(semua[1].nilai_simpan(), semua[1].path);
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn arsitektur_dari_header_pe() {
        // Exe Rust uji ini sendiri adalah PE x64.
        let diri = std::env::current_exe().unwrap();
        assert_eq!(arsitektur(&diri.to_string_lossy()), "x64");
        let cmd = std::env::var("SystemRoot").unwrap() + r"\SysWOW64\cmd.exe";
        if Path::new(&cmd).is_file() {
            assert_eq!(arsitektur(&cmd), "x86");
        }
    }

    #[test]
    fn modul_apache_per_versi() {
        let p = |v: &str| BinPackage::baru(BinKind::Php, "p", "p", v);
        assert_eq!(apache_module_name(Some(&p("5.6.40"))), "php5_module");
        assert_eq!(apache_module_name(Some(&p("7.4.1"))), "php7_module");
        assert_eq!(apache_module_name(Some(&p("8.3.0"))), "php_module");
        assert_eq!(apache_module_name(None), "php_module");
    }

    #[cfg(windows)]
    #[test]
    fn gabung_jalur_gaya_windows() {
        assert_eq!(gabung(r"C:\laragon\bin", "php"), r"C:\laragon\bin\php");
        assert_eq!(gabung(r"C:\laragon\bin\", "php"), r"C:\laragon\bin\php");
        assert_eq!(gabung("C:", "php"), "C:php");
    }

    // ------------------------------------------------------------ macOS

    /// Berkas exe palsu (bukan Mach-O sah: arsitektur kosong).
    #[cfg(unix)]
    fn buat_unix(akar: &Path, rel: &str) {
        let p = akar.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"#!/bin/sh\n").unwrap();
    }

    #[cfg(unix)]
    fn kanonik(p: &Path) -> String {
        fs::canonicalize(p).unwrap().to_string_lossy().into_owned()
    }

    #[cfg(unix)]
    #[test]
    fn gabung_jalur_gaya_unix() {
        assert_eq!(gabung("/opt/homebrew", "Cellar"), "/opt/homebrew/Cellar");
        assert_eq!(gabung("/opt/homebrew/", "Cellar"), "/opt/homebrew/Cellar");
        assert_eq!(gabung("/x/httpd", r"conf\original\httpd.conf"), "/x/httpd/conf/original/httpd.conf");
        assert_eq!(gabung("", "a"), "a");
        assert_eq!(nama_folder("/opt/homebrew/Cellar/php/8.3.12/"), "8.3.12");
    }

    #[cfg(unix)]
    #[test]
    fn formula_brew_dikenali_tanpa_kerabatnya() {
        assert_eq!(jenis_formula("php"), Some(BinKind::Php));
        assert_eq!(jenis_formula("php@8.2"), Some(BinKind::Php));
        assert_eq!(jenis_formula("mysql@8.0"), Some(BinKind::MySql));
        assert_eq!(jenis_formula("mariadb@10.11"), Some(BinKind::MySql));
        assert_eq!(jenis_formula("node@20"), Some(BinKind::Node));
        assert_eq!(jenis_formula("httpd"), Some(BinKind::Apache));
        assert_eq!(jenis_formula("php-cs-fixer"), None);
        assert_eq!(jenis_formula("nginx-full"), None);
        assert_eq!(jenis_formula("php@"), None);
        assert_eq!(jenis_formula("node@lts"), None);
    }

    /// Prefix Homebrew palsu: Cellar/<formula>/<versi> + taut opt/<formula>.
    /// Prefix, folder Cellar-nya, dan folder opt-nya sebagai akar memberi
    /// daftar yang SAMA tanpa kembar; versi lama yang hanya ada di Cellar ikut,
    /// versi tanpa exe dan formula kerabat tidak.
    #[cfg(unix)]
    #[test]
    fn pemindai_homebrew_cellar_dan_opt() {
        use std::os::unix::fs::symlink;
        let d = sandbox("brew");
        let b = d.join("brew");
        buat_unix(&b, "Cellar/php/8.3.12_1/bin/php");
        buat_unix(&b, "Cellar/php/8.3.12_1/bin/php-cgi");
        buat_unix(&b, "Cellar/php@8.2/8.2.27/bin/php");
        buat_unix(&b, "Cellar/httpd/2.4.62/bin/httpd");
        fs::create_dir_all(b.join("Cellar/httpd/2.4.61")).unwrap(); // sisa tanpa exe
        buat_unix(&b, "Cellar/nginx/1.27.2/bin/nginx");
        buat_unix(&b, "Cellar/mysql@8.0/8.0.40_2/bin/mysqld");
        buat_unix(&b, "Cellar/mariadb/11.4.2/bin/mariadbd");
        buat_unix(&b, "Cellar/node/23.1.0/bin/node");
        buat_unix(&b, "Cellar/node@20/20.18.0/bin/node");
        buat_unix(&b, "Cellar/php-cs-fixer/3.64.0/bin/php");
        buat_unix(&b, "Cellar/redis/7.2.5/bin/redis-server");
        fs::create_dir_all(b.join("opt")).unwrap();
        symlink("../Cellar/php/8.3.12_1", b.join("opt/php")).unwrap();
        // Alias: php@8.3 menunjuk formula php - tetap satu paket bernama php-...
        symlink("../Cellar/php/8.3.12_1", b.join("opt/php@8.3")).unwrap();
        symlink("../Cellar/httpd/2.4.62", b.join("opt/httpd")).unwrap();
        // Taut basi (versi sudah dihapus) tidak membuat pemindai tersandung.
        symlink("../Cellar/nginx/1.25.0", b.join("opt/nginx")).unwrap();

        let akar = |s: &str| b.join(s).to_string_lossy().into_owned();
        for akar_uji in [vec![akar("")], vec![akar("Cellar")], vec![akar("opt")], vec![akar(""), akar("opt")]] {
            let semua = scan_all(&akar_uji);
            let id: Vec<&str> = semua.iter().map(|p| p.id.as_str()).collect();
            assert_eq!(
                id,
                vec![
                    "php-8.3.12",
                    "php@8.2-8.2.27",
                    "httpd-2.4.62",
                    "nginx-1.27.2",
                    "mariadb-11.4.2",
                    "mysql@8.0-8.0.40",
                    "node-23.1.0",
                    "node@20-20.18.0",
                ],
                "akar {akar_uji:?}"
            );
            // Versi LENGKAP dari folder versi, bukan "8.2" dari nama formula.
            assert_eq!(semua[1].version, "8.2.27");
            assert_eq!(semua[0].path, kanonik(&b.join("Cellar/php/8.3.12_1")));
            assert_eq!(semua[0].main_exe, format!("{}/bin/php", semua[0].path));
            assert!(semua[4].main_exe.ends_with("/bin/mariadbd"));
            assert!(semua.iter().all(|p| p.compiler.is_empty() && !p.kembar));
            // PHP macOS selalu FastCGI: tanpa modul Apache, label tanpa TS/NTS.
            assert!(semua[0].apache_module_dll.is_empty() && !semua[0].thread_safe);
            assert_eq!(semua[0].label(), "8.3.12");
            assert_eq!(prefiks_homebrew(&semua[0].path), Some(fs::canonicalize(&b).unwrap()));
        }
        assert_eq!(prefiks_homebrew("/x/bin/php-8.3"), None);
        let _ = fs::remove_dir_all(&d);
    }

    /// Tata letak non-Homebrew (folder bin Phoron, MAMP): ditentukan oleh exe
    /// di bin/ atau sbin/, folder lewati tetap dilewati.
    #[cfg(unix)]
    #[test]
    fn tata_letak_unix_bin_dan_sbin() {
        let d = sandbox("letak-unix");
        buat_unix(&d, "php/php8.2.0/bin/php");
        buat_unix(&d, "httpd-2.4.62/bin/httpd");
        buat_unix(&d, "nginx-1.27.2/sbin/nginx");
        buat_unix(&d, "mysql-8.4.3/bin/mysqld");
        buat_unix(&d, "node-v20.18.0/bin/node");
        buat_unix(&d, "www/php-9.9.9/bin/php"); // di folder lewati
        let semua = scan_all(&[d.to_string_lossy().into_owned()]);
        let id: Vec<(&str, &str)> = semua.iter().map(|p| (p.id.as_str(), p.version.as_str())).collect();
        assert_eq!(
            id,
            vec![
                ("php8.2.0", "8.2.0"),
                ("httpd-2.4.62", "2.4.62"),
                ("nginx-1.27.2", "1.27.2"),
                ("mysql-8.4.3", "8.4.3"),
                ("node-v20.18.0", "20.18.0"),
            ]
        );
        assert!(semua[2].main_exe.ends_with("nginx-1.27.2/sbin/nginx"));
        let _ = fs::remove_dir_all(&d);
    }

    /// Header Mach-O tipis dan universal; berkas bukan Mach-O = kosong.
    #[cfg(unix)]
    #[test]
    fn arsitektur_dari_header_macho() {
        let d = sandbox("macho");
        let tulis = |nama: &str, b: &[u8]| {
            let p = d.join(nama);
            fs::write(&p, b).unwrap();
            p.to_string_lossy().into_owned()
        };
        let tipis = |cpu: u32| {
            let mut b = 0xFEED_FACFu32.to_le_bytes().to_vec();
            b.extend_from_slice(&cpu.to_le_bytes());
            b.extend_from_slice(&[0u8; 24]);
            b
        };
        assert_eq!(arsitektur(&tulis("arm64", &tipis(0x0100_000C))), "arm64");
        assert_eq!(arsitektur(&tulis("x86_64", &tipis(0x0100_0007))), "x86_64");
        let mut fat = 0xCAFE_BABEu32.to_be_bytes().to_vec();
        fat.extend_from_slice(&2u32.to_be_bytes());
        for cpu in [0x0100_0007u32, 0x0100_000C] {
            fat.extend_from_slice(&cpu.to_be_bytes());
            fat.extend_from_slice(&[0u8; 16]);
        }
        assert_eq!(arsitektur(&tulis("universal", &fat)), arsitektur_mesin(), "irisan mesin ini dipilih");
        // Berkas kelas Java: CAFEBABE dengan "nfat_arch" = versi kelas.
        let mut java = 0xCAFE_BABEu32.to_be_bytes().to_vec();
        java.extend_from_slice(&[0, 0, 0, 52]);
        assert_eq!(arsitektur(&tulis("Kelas.class", &java)), "");
        assert_eq!(arsitektur(&tulis("skrip", b"#!/bin/sh\n")), "");
        assert_eq!(arsitektur(&d.join("tidak-ada").to_string_lossy()), "");
        // Exe uji ini sendiri adalah Mach-O untuk mesin ini.
        let diri = std::env::current_exe().unwrap();
        assert_eq!(arsitektur(&diri.to_string_lossy()), arsitektur_mesin());
        let _ = fs::remove_dir_all(&d);
    }
}

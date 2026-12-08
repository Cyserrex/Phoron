//! Bagian bersama yang dipakai beberapa fitur sekaligus (config, SSL, beranda,
//! hosts). Ditaruh di sini supaya modul-modul itu tidak saling bergantung
//! melingkar seperti di versi C# (ConfigWriter <-> SslTool <-> Beranda).

use crate::atomic_file;
use crate::paths;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Alamat beranda Phoron di bawah localhost.
pub const BERANDA_ALIAS: &str = "/phoron";

/// Folder berkas beranda Phoron (PHP biasa), `<akar>\etc\dashboard`.
pub fn beranda_folder() -> PathBuf {
    paths::etc().join("dashboard")
}

static VERSI_WEB: AtomicU64 = AtomicU64::new(0);
static VERSI_DB: AtomicU64 = AtomicU64::new(0);

/// Naik setiap kali config web (httpd/nginx/php/vhost/ssl) benar-benar berubah
/// di cakram. Layanan yang menyala dengan versi lebih lama perlu dinyalakan
/// ulang - inilah dasar tanda "perlu restart" di layar.
pub fn versi_konfig_web() -> u64 {
    VERSI_WEB.load(Ordering::Acquire)
}

/// Sama seperti di atas, untuk my.ini.
pub fn versi_konfig_db() -> u64 {
    VERSI_DB.load(Ordering::Acquire)
}

/// Tandai config web berubah tanpa lewat `write_if_changed` (mis. sertifikat
/// SSL baru: berkasnya ditulis openssl, bukan oleh Phoron).
pub fn tandai_web_berubah() {
    VERSI_WEB.fetch_add(1, Ordering::AcqRel);
}

fn catat_berubah(path: &Path) {
    // Beranda Phoron berupa PHP biasa: berlaku pada permintaan berikutnya
    // tanpa menyalakan ulang apa pun.
    let beranda = beranda_folder();
    let a = path.to_string_lossy().to_lowercase();
    let b = beranda.to_string_lossy().to_lowercase();
    // MAIN_SEPARATOR = '\' di Windows (perilaku lama), '/' di macOS.
    let pemisah = std::path::MAIN_SEPARATOR;
    if a.starts_with(&(b.trim_end_matches(pemisah).to_string() + &pemisah.to_string())) {
        return;
    }
    let nama = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    // macOS: config MySQL boleh bernama my.cnf (`--defaults-file`, MAC.md).
    let db = nama == "my.ini" || (cfg!(unix) && nama == "my.cnf");
    if db {
        VERSI_DB.fetch_add(1, Ordering::AcqRel);
    } else {
        VERSI_WEB.fetch_add(1, Ordering::AcqRel);
    }
}

/// Tulis hanya bila isinya berubah; kembalikan true bila ditulis.
///
/// Akhir baris dinormalkan ke CRLF seperti versi C# (macOS: LF, lihat
/// MAC.md). Pembacaan pembanding boleh
/// gagal (berkas sedang dipegang httpd): anggap berubah dan tulis - lebih baik
/// menulis sekali tanpa perlu daripada menggagalkan seluruh penerapan config.
pub fn write_if_changed(path: &Path, content: &str) -> std::io::Result<bool> {
    let isi = akhir_baris(content);
    if let Ok(lama) = std::fs::read(path) {
        if lama == isi.as_bytes() {
            return Ok(false);
        }
    }
    atomic_file::write_all_text(path, &isi)?;
    catat_berubah(path);
    Ok(true)
}

/// Normalkan akhir baris berkas tulis: CRLF di Windows.
#[cfg(windows)]
pub fn akhir_baris(content: &str) -> String {
    content.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// Normalkan akhir baris berkas tulis: LF di macOS (berkas konfigurasi unix).
#[cfg(unix)]
pub fn akhir_baris(content: &str) -> String {
    content.replace("\r\n", "\n")
}

/// Proses ini berjalan dengan hak Administrator (token ter-elevasi).
#[cfg(windows)]
pub fn is_admin() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// macOS: proses ini berjalan sebagai root.
#[cfg(unix)]
pub fn is_admin() -> bool {
    // SAFETY: geteuid tidak pernah gagal dan tanpa argumen.
    unsafe { libc::geteuid() == 0 }
}

/// Kutip satu kata untuk shell POSIX (`/bin/sh`, juga [`crate::shell::pecah_argumen`]):
/// dibungkus kutip tunggal, kutip tunggal di dalamnya jadi `'\''`. Apa pun
/// isinya (spasi, `$`, `"`, `\`, baris baru) sampai utuh sebagai SATU argumen.
pub fn kutip_sh(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn hanya_menulis_bila_berubah_dan_menaikkan_versi() {
        let (_g, d) = paths::sandbox_uji("tulis");
        let f = d.join("etc").join("httpd.conf");
        let v0 = versi_konfig_web();
        assert!(write_if_changed(&f, "a\nb\n").unwrap());
        #[cfg(windows)]
        assert_eq!(std::fs::read(&f).unwrap(), b"a\r\nb\r\n");
        #[cfg(unix)]
        assert_eq!(std::fs::read(&f).unwrap(), b"a\nb\n");
        assert!(!write_if_changed(&f, "a\r\nb\r\n").unwrap());
        assert!(versi_konfig_web() > v0);
        let db0 = versi_konfig_db();
        assert!(write_if_changed(&d.join("my.ini"), "x").unwrap());
        assert!(versi_konfig_db() > db0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn kutip_sh_utuh_lewat_pemecah_kata() {
        assert_eq!(kutip_sh("a b"), "'a b'");
        assert_eq!(kutip_sh("it's"), r"'it'\''s'");
        for s in ["/Users/Nama Saya/Phoron", "a'b\"c$d`e\\f", "", "baris\nbaru", "''"] {
            assert_eq!(crate::shell::pecah_argumen(&format!("x {} y", kutip_sh(s))), ["x", s, "y"], "{s:?}");
        }
    }

    /// Berkas beranda tidak menaikkan versi (tidak perlu restart); my.cnf
    /// macOS dihitung config basis data.
    #[cfg(unix)]
    #[test]
    fn unix_beranda_dikecualikan_dan_my_cnf_basis_data() {
        let (_g, d) = paths::sandbox_uji("tulis-unix");
        let (w0, db0) = (versi_konfig_web(), versi_konfig_db());
        assert!(write_if_changed(&beranda_folder().join("index.php"), "<?php").unwrap());
        assert_eq!(versi_konfig_web(), w0, "berkas beranda dianggap config web");
        assert!(write_if_changed(&paths::etc_mysql().join("my.cnf"), "[mysqld]").unwrap());
        assert!(versi_konfig_db() > db0);
        assert_eq!(versi_konfig_web(), w0);
        let _ = std::fs::remove_dir_all(&d);
    }
}

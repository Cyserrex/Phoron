//! Padanan `Deteksi.cs`: pengelola lain (Laragon, XAMPP, WAMP, MAMP) yang
//! benar-benar terpasang di komputer ini, supaya Phoron langsung punya
//! daftar versi tanpa disuruh.
//!
//! macOS: prefix Homebrew (`/opt/homebrew` di Apple Silicon, `/usr/local`
//! di Intel - hanya bila berisi `Cellar`), MAMP (`/Applications/MAMP/bin`),
//! dan Laravel Herd (`~/Library/Application Support/Herd/bin`).

use crate::teks::sama_abaikan_besar;
use std::path::Path;

#[cfg(windows)]
const POLA_JALUR: &[&str] = &[
    r"{}:\laragon\bin",
    r"{}:\xampp",
    r"{}:\wamp64\bin",
    r"{}:\wamp\bin",
    r"{}:\MAMP\bin",
];

#[cfg(windows)]
const DRIVE: &[&str] = &["C", "D", "E", "F"];

#[cfg(windows)]
pub fn folder_bin_terpasang() -> Vec<String> {
    let mut hasil: Vec<String> = Vec::new();
    for d in DRIVE {
        for pola in POLA_JALUR {
            let p = pola.replace("{}", d);
            if Path::new(&p).is_dir() && !hasil.iter().any(|x| sama_abaikan_besar(x, &p)) {
                hasil.push(p);
            }
        }
    }
    hasil
}

/// Calon folder bin di macOS, berurutan: Homebrew Apple Silicon, Homebrew
/// Intel, MAMP, Herd. `home` = folder rumah pengguna (Herd ada di sana).
#[cfg(unix)]
fn calon_unix(home: Option<&Path>) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for prefix in ["/opt/homebrew", "/usr/local"] {
        // /usr/local ada di setiap Mac; ia prefix Homebrew hanya bila berisi Cellar.
        if Path::new(prefix).join("Cellar").is_dir() {
            v.push(prefix.into());
        }
    }
    let mut lain = vec![std::path::PathBuf::from("/Applications/MAMP/bin")];
    if let Some(h) = home {
        // Herd menaruh biner PHP-nya sebagai berkas lepas (php84, php83, ...)
        // di folder ini, bukan folder per versi: pemindai belum mengenalinya
        // sebagai paket. Foldernya tetap didaftarkan supaya terlihat di
        // Pengaturan dan pengguna tahu kenapa daftarnya kosong.
        lain.push(h.join("Library").join("Application Support").join("Herd").join("bin"));
    }
    for p in lain {
        if p.is_dir() {
            v.push(p.to_string_lossy().into_owned());
        }
    }
    v
}

#[cfg(unix)]
pub fn folder_bin_terpasang() -> Vec<String> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(std::path::PathBuf::from);
    let mut hasil: Vec<String> = Vec::new();
    for p in calon_unix(home.as_deref()) {
        if !hasil.iter().any(|x| sama_abaikan_besar(x, &p)) {
            hasil.push(p);
        }
    }
    hasil
}

/// Pemisah folder di ujung jalur yang diabaikan saat membandingkan.
#[cfg(windows)]
const UJUNG: &[char] = &['\\'];
#[cfg(unix)]
const UJUNG: &[char] = &['/'];

/// Folder terpasang yang belum ada di daftar `terdaftar`.
pub fn belum_terdaftar(terdaftar: &[String]) -> Vec<String> {
    folder_bin_terpasang()
        .into_iter()
        .filter(|p| {
            let p = p.trim_end_matches(UJUNG);
            !terdaftar.iter().any(|t| sama_abaikan_besar(t.trim_end_matches(UJUNG), p))
        })
        .collect()
}

#[cfg(all(test, unix))]
mod uji {
    use super::*;

    /// Herd dicari di folder rumah yang diberikan; folder yang tidak ada
    /// tidak didaftarkan, dan prefix Homebrew hanya yang berisi Cellar.
    #[test]
    fn herd_di_folder_rumah_dan_prefix_bercellar() {
        let (_g, d) = crate::paths::folder_uji("deteksi-herd");
        assert!(!calon_unix(Some(&d)).iter().any(|p| p.contains("Herd")));
        let herd = d.join("Library").join("Application Support").join("Herd").join("bin");
        std::fs::create_dir_all(&herd).unwrap();
        let v = calon_unix(Some(&d));
        assert_eq!(v.last().map(String::as_str), Some(herd.to_string_lossy().as_ref()));
        for p in ["/opt/homebrew", "/usr/local"] {
            assert_eq!(v.iter().any(|x| x == p), Path::new(p).join("Cellar").is_dir(), "{p}");
        }
    }
}

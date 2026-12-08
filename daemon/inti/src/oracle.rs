//! Fitur: memeriksa Oracle Instant Client yang akan ditemukan PHP (oci8, pdo_oci).
//!
//! Ekstensi oci8 dan pdo_oci memanggil oci.dll milik Instant Client, yang TIDAK
//! ikut dalam paket PHP. DLL ekstensinya bisa ada dan sepadan, tapi pemuatannya
//! tetap gagal - dengan pesan Windows yang sama sekali tidak menyebut Oracle.
//!
//! Daftar periksa:
//! - Client 32-bit dengan PHP 64-bit berbunyi "%1 is not a valid Win32
//!   application"; tanpa client sama sekali "The specified module could not be
//!   found". Keduanya menunjuk php_oci8_*.dll yang sebenarnya baik-baik saja,
//!   jadi Phoron menjelaskan apa yang SEBENARNYA kurang.
//! - Urutan pencarian mengikuti Windows untuk DLL yang diimpor: folder PHP
//!   lebih dulu, baru PATH.
//! - SELURUH PATH ditelusuri: client 32-bit di posisi paling depan diikuti
//!   client 64-bit tetap memuat oci8 dengan mulus (Windows melewati yang tidak
//!   sepadan). Berhenti di yang pertama akan menuduh keadaan yang sehat lalu
//!   membuang oci8 dari php.ini tanpa alasan.
//! - Kolam PHP per situs: PATH bisa berisi client 12.1 lebih dulu daripada 19.x.
//!   php_oci8_19.dll butuh client 19 ke atas, jadi `folder_untuk` mencari folder
//!   client yang cukup baru dan sepadan untuk ditaruh paling depan di PATH.
//!   Client yang lebih baru boleh, yang lebih tua tidak.
//! - Arsitektur yang tidak diketahui dianggap sepadan.

use crate::bin::{arsitektur, gabung};
use crate::model::BinPackage;
use crate::profile_store::arsitektur_sepadan;
use crate::protokol::Pesan;
use std::path::Path;

/// Nama ekstensi yang bergantung pada Instant Client.
pub const EKSTENSI: &[&str] = &["oci8", "oci8_11g", "oci8_12c", "oci8_19", "pdo_oci"];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hasil {
    /// oci.dll pertama yang akan ditemukan PHP.
    pub jalur_dll: Option<String>,
    pub arsitektur: String,
    pub arsitektur_php: String,
    /// Benar bila oci8 punya peluang termuat.
    pub layak: bool,
    /// Penjelasan siap tampil; `None` bila tidak ada masalah.
    pub pesan: Option<Pesan>,
}

impl Hasil {
    pub fn ada(&self) -> bool {
        self.jalur_dll.is_some()
    }
}

pub fn adalah_ekstensi_oracle(nama: &str) -> bool {
    EKSTENSI.iter().any(|x| crate::teks::sama_abaikan_besar(x, nama))
}

fn arsitektur_php(php: &BinPackage) -> String {
    if php.arch.is_empty() { arsitektur(&php.main_exe) } else { php.arch.clone() }
}

/// Berkas client yang dicari di tiap folder, dan pemisah daftar foldernya.
#[cfg(windows)]
const BERKAS_CLIENT: &str = "oci.dll";
#[cfg(windows)]
const PEMISAH: char = ';';

/// macOS: Instant Client membawa `libclntsh.dylib` (taut ke
/// `libclntsh.dylib.<mayor>.<minor>`); dyld menemukannya lewat
/// DYLD_LIBRARY_PATH (MAC.md), jadi folder client diharapkan ada di sana
/// atau di PATH (petunjuk pemasangan Oracle untuk macOS menyuruh menambahkan
/// foldernya ke PATH untuk sqlplus).
#[cfg(unix)]
const BERKAS_CLIENT: &str = "libclntsh.dylib";
#[cfg(unix)]
const PEMISAH: char = ':';

#[cfg(windows)]
fn path_env(path: Option<&str>) -> String {
    match path {
        Some(p) => p.to_string(),
        None => std::env::var("PATH").unwrap_or_default(),
    }
}

/// macOS: DYLD_LIBRARY_PATH lebih dulu (itulah yang dibaca dyld), lalu PATH.
#[cfg(unix)]
fn path_env(path: Option<&str>) -> String {
    match path {
        Some(p) => p.to_string(),
        None => {
            let dyld = std::env::var("DYLD_LIBRARY_PATH").unwrap_or_default();
            let path = std::env::var("PATH").unwrap_or_default();
            format!("{dyld}:{path}")
        }
    }
}

/// Periksa client yang akan dipakai PHP ini. `path` = isi PATH pengganti
/// (uji); `None` = PATH proses.
pub fn periksa(php: Option<&BinPackage>, path: Option<&str>) -> Hasil {
    let mut h = Hasil::default();
    let Some(php) = php else {
        h.layak = true;
        return h;
    };
    h.arsitektur_php = arsitektur_php(php);

    let daftar = path_env(path);
    let folder = std::iter::once(php.path.as_str()).chain(daftar.split(PEMISAH));

    let mut pertama: Option<(String, String)> = None;
    for d in folder {
        if d.trim().is_empty() {
            continue;
        }
        let calon = gabung(d.trim(), BERKAS_CLIENT);
        if !Path::new(&calon).is_file() {
            continue;
        }
        let arch = arsitektur(&calon);
        if pertama.is_none() {
            pertama = Some((calon.clone(), arch.clone()));
        }
        if arsitektur_sepadan(&arch, &h.arsitektur_php) {
            // Ketemu yang sepadan; itulah yang akan dipakai Windows.
            h.jalur_dll = Some(calon);
            h.arsitektur = arch;
            h.layak = true;
            return h;
        }
    }

    if let Some((j, a)) = pertama {
        h.jalur_dll = Some(j);
        h.arsitektur = a;
    }
    h.layak = false;
    #[cfg(unix)]
    let pesan = match &h.jalur_dll {
        Some(j) => Pesan::dengan(
            "Oracle Instant Client yang ada di komputer ini ({0}) berarsitektur {1}, \
             sedangkan PHP {2} berarsitektur {3}. Keduanya HARUS sama, dan tidak ada client \
             {3} lain di DYLD_LIBRARY_PATH atau PATH. Pasang Instant Client {3} untuk macOS \
             lalu tambahkan foldernya ke DYLD_LIBRARY_PATH, atau pakai PHP {1}.",
            &[j, &h.arsitektur, &php.version, &h.arsitektur_php],
        ),
        None => Pesan::baru(
            "Oracle Instant Client (libclntsh.dylib) tidak ditemukan di DYLD_LIBRARY_PATH \
             maupun PATH, jadi oci8 dan pdo_oci tidak akan bisa dimuat. Pasang Instant \
             Client untuk macOS yang sesuai arsitektur PHP, lalu tambahkan foldernya ke \
             DYLD_LIBRARY_PATH.",
        ),
    };
    #[cfg(windows)]
    let pesan = match &h.jalur_dll {
        Some(j) => Pesan::dengan(
            "Oracle Instant Client yang ada di komputer ini ({0}) berarsitektur {1}, \
             sedangkan PHP {2} berarsitektur {3}. Keduanya HARUS sama, dan tidak ada client \
             {3} lain di PATH. Pasang Instant Client {3} lalu tambahkan foldernya ke PATH \
             Windows, atau pakai PHP {1}.",
            &[j, &h.arsitektur, &php.version, &h.arsitektur_php],
        ),
        None if !h.arsitektur_php.is_empty() => Pesan::dengan(
            "Oracle Instant Client tidak ditemukan di PATH, jadi oci8 dan pdo_oci tidak akan \
             bisa dimuat. Pasang Instant Client {0}, lalu tambahkan foldernya ke PATH Windows.",
            &[&h.arsitektur_php],
        ),
        None => Pesan::baru(
            "Oracle Instant Client tidak ditemukan di PATH, jadi oci8 dan pdo_oci tidak akan \
             bisa dimuat. Pasang Instant Client yang sesuai arsitektur PHP, lalu tambahkan \
             foldernya ke PATH Windows.",
        ),
    };
    h.pesan = Some(pesan);
    h
}

/// Versi client minimal yang dibutuhkan daftar ekstensi; 0 = tidak ada.
fn versi_perlu<S: AsRef<str>>(ekstensi: &[S]) -> u32 {
    ekstensi
        .iter()
        .map(|e| match e.as_ref().to_lowercase().as_str() {
            "oci8_19" => 19,
            "oci8_12c" => 12,
            "oci8_11g" => 11,
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

/// Folder Instant Client yang harus ditaruh PALING DEPAN di PATH untuk PHP
/// ini dan daftar ekstensinya, atau `None` bila tidak ada yang perlu diatur.
pub fn folder_untuk<S: AsRef<str>>(php: Option<&BinPackage>, ekstensi: &[S], path: Option<&str>) -> Option<String> {
    let php = php?;
    let perlu = versi_perlu(ekstensi);
    if perlu == 0 {
        return None;
    }
    let arch_php = arsitektur_php(php);
    let daftar = path_env(path);
    for d in daftar.split(PEMISAH) {
        if d.trim().is_empty() {
            continue;
        }
        let calon = gabung(d.trim(), BERKAS_CLIENT);
        if !Path::new(&calon).is_file() || !arsitektur_sepadan(&arsitektur(&calon), &arch_php) {
            continue;
        }
        let Some(mayor) = versi_mayor_berkas(&calon) else { continue };
        if mayor >= perlu {
            return Some(d.trim().to_string());
        }
    }
    None
}

/// macOS: dylib tidak membawa VERSIONINFO. Versi mayor Instant Client
/// tertulis di nama berkas aslinya: `libclntsh.dylib` adalah taut ke
/// `libclntsh.dylib.19.1` (atau `.12.1`, `.23.1`). Tautnya diikuti; nama
/// tanpa nomor bernilai 0, setara berkas Windows tanpa VERSIONINFO.
#[cfg(unix)]
pub fn versi_mayor_berkas(jalur: &str) -> Option<u32> {
    if !Path::new(jalur).is_file() {
        return None;
    }
    let asli = std::fs::canonicalize(jalur).ok()?;
    let nama = asli.file_name()?.to_string_lossy().into_owned();
    Some(mayor_dari_nama(&nama))
}

/// "libclntsh.dylib.19.1" -> 19; tanpa nomor sesudah ".dylib." -> 0.
#[cfg(unix)]
fn mayor_dari_nama(nama: &str) -> u32 {
    let Some((_, sisa)) = nama.split_once(".dylib.") else { return 0 };
    let angka: String = sisa.chars().take_while(char::is_ascii_digit).collect();
    angka.parse().unwrap_or(0)
}

/// `FileVersionInfo.FileMajorPart`: bagian mayor versi berkas dari sumber daya
/// VERSIONINFO. Berkas tanpa sumber daya versi bernilai 0, seperti .NET.
#[cfg(windows)]
pub fn versi_mayor_berkas(jalur: &str) -> Option<u32> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };
    if !Path::new(jalur).is_file() {
        return None;
    }
    let w: Vec<u16> = jalur.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut h = 0u32;
        let n = GetFileVersionInfoSizeW(w.as_ptr(), &mut h);
        if n == 0 {
            return Some(0);
        }
        let mut buf = vec![0u8; n as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, n, buf.as_mut_ptr().cast()) == 0 {
            return Some(0);
        }
        let akar: Vec<u16> = "\\".encode_utf16().chain(std::iter::once(0)).collect();
        let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if VerQueryValueW(buf.as_ptr().cast(), akar.as_ptr(), &mut p, &mut len) == 0
            || p.is_null()
            || (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return Some(0);
        }
        let info = &*(p as *const VS_FIXEDFILEINFO);
        Some(info.dwFileVersionMS >> 16)
    }
}

#[cfg(test)]
mod uji {
    use super::*;
    use crate::model::BinKind;
    use std::fs;

    /// Berkas PE terkecil yang cukup untuk dibaca `arsitektur`.
    #[cfg(windows)]
    fn pe(jalur: &Path, mesin: u16) {
        let mut b = vec![0u8; 0x100];
        b[0] = b'M';
        b[1] = b'Z';
        b[0x3C] = 0x80;
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x84..0x86].copy_from_slice(&mesin.to_le_bytes());
        fs::create_dir_all(jalur.parent().unwrap()).unwrap();
        fs::write(jalur, b).unwrap();
    }

    fn php(dir: &Path) -> BinPackage {
        let mut p = BinPackage::baru(BinKind::Php, "php-8.3", &dir.to_string_lossy(), "8.3.12");
        p.arch = "x64".into();
        p
    }

    #[test]
    fn nama_ekstensi_oracle() {
        assert!(adalah_ekstensi_oracle("OCI8_12c"));
        assert!(adalah_ekstensi_oracle("pdo_oci"));
        assert!(!adalah_ekstensi_oracle("pdo_mysql"));
    }

    #[cfg(windows)]
    #[test]
    fn seluruh_path_ditelusuri_bukan_berhenti_di_yang_pertama() {
        let d = std::env::temp_dir().join(format!("phoron-rs-oracle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        pe(&d.join(r"ic32\oci.dll"), 0x014c);
        pe(&d.join(r"ic64\oci.dll"), 0x8664);
        let p = php(&d.join("php"));
        let path = format!("{};;{}", d.join("ic32").display(), d.join("ic64").display());
        let h = periksa(Some(&p), Some(&path));
        assert!(h.layak, "client 64-bit di belakang tetap dipakai Windows");
        assert_eq!(h.arsitektur, "x64");

        // Hanya client 32-bit: tidak layak, pesannya menyebut keduanya.
        let h = periksa(Some(&p), Some(&d.join("ic32").to_string_lossy()));
        assert!(!h.layak);
        let pesan = h.pesan.unwrap();
        assert_eq!(pesan.args[1], "x86");
        assert_eq!(pesan.args[3], "x64");

        // Tanpa client.
        let h = periksa(Some(&p), Some(""));
        assert!(!h.layak && !h.ada());
        assert_eq!(h.pesan.unwrap().args, vec!["x64".to_string()]);

        // Tanpa PHP: tidak ada yang perlu diperiksa.
        assert!(periksa(None, Some("")).layak);
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn client_dicari_menurut_versi_ekstensi() {
        let p = php(Path::new(r"Z:\tidak-ada"));
        assert_eq!(folder_untuk(Some(&p), &["mbstring", "pdo_oci"], Some("")), None);
        assert_eq!(versi_perlu(&["oci8_11g", "OCI8_19"]), 19);
        // PE buatan tanpa VERSIONINFO bermayor 0: lebih tua dari yang diminta.
        let d = std::env::temp_dir().join(format!("phoron-rs-oracle-v-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        pe(&d.join(r"ic\oci.dll"), 0x8664);
        assert_eq!(folder_untuk(Some(&p), &["oci8_12c"], Some(&d.join("ic").to_string_lossy())), None);
        let _ = fs::remove_dir_all(&d);
        // DLL sistem punya versi: kernel32 pasti >= 6.
        let k32 = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()) + r"\System32\kernel32.dll";
        assert!(versi_mayor_berkas(&k32).unwrap() >= 6);
    }

    /// Mach-O tipis terkecil yang cukup untuk dibaca `arsitektur`.
    #[cfg(unix)]
    fn macho(jalur: &Path, cpu: u32) {
        let mut b = 0xFEED_FACFu32.to_le_bytes().to_vec();
        b.extend_from_slice(&cpu.to_le_bytes());
        b.extend_from_slice(&[0u8; 24]);
        fs::create_dir_all(jalur.parent().unwrap()).unwrap();
        fs::write(jalur, b).unwrap();
    }

    /// Instant Client macOS: libclntsh.dylib (taut ke berkas bernomor versi)
    /// dicari di seluruh daftar folder, arsitekturnya dari Mach-O, dan versi
    /// mayornya dari nama berkas asli.
    #[cfg(unix)]
    #[test]
    fn instant_client_macos_dari_libclntsh() {
        use std::os::unix::fs::symlink;
        let (_g, d) = crate::paths::folder_uji("oracle-mac");
        let mut p = php(&d.join("php"));
        p.arch = "arm64".into();
        macho(&d.join("ic-intel/libclntsh.dylib.19.1"), 0x0100_0007);
        symlink("libclntsh.dylib.19.1", d.join("ic-intel/libclntsh.dylib")).unwrap();
        macho(&d.join("ic-arm/libclntsh.dylib.23.1"), 0x0100_000C);
        symlink("libclntsh.dylib.23.1", d.join("ic-arm/libclntsh.dylib")).unwrap();
        let intel = d.join("ic-intel").to_string_lossy().into_owned();
        let arm = d.join("ic-arm").to_string_lossy().into_owned();

        let h = periksa(Some(&p), Some(&format!("{intel}::{arm}")));
        assert!(h.layak, "client arm64 di belakang tetap ditemukan");
        assert_eq!(h.arsitektur, "arm64");
        let h = periksa(Some(&p), Some(&intel));
        assert!(!h.layak && h.ada());
        assert_eq!(h.pesan.unwrap().args[1], "x86_64");
        let h = periksa(Some(&p), Some(""));
        assert!(!h.layak && !h.ada() && h.pesan.is_some());

        assert_eq!(versi_mayor_berkas(&format!("{arm}/libclntsh.dylib")), Some(23));
        assert_eq!(versi_mayor_berkas(&format!("{intel}/libclntsh.dylib")), Some(19));
        assert_eq!(versi_mayor_berkas(&format!("{arm}/tidak-ada.dylib")), None);
        assert_eq!(mayor_dari_nama("libclntsh.dylib"), 0);
        assert_eq!(folder_untuk(Some(&p), &["oci8_19"], Some(&format!("{intel}:{arm}"))), Some(arm.clone()));
        assert_eq!(folder_untuk(Some(&p), &["oci8_19"], Some(&intel)), None, "arsitektur beda");
        assert_eq!(folder_untuk(Some(&p), &["mbstring"], Some(&arm)), None);
    }
}

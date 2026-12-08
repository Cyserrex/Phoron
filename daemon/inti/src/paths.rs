//! Padanan `Paths.cs`: semua lokasi folder Phoron dihitung dari satu akar.
//!
//! Akar itu BUKAN folder exe: saat pengembangan exe ada jauh di bawah folder
//! build, sedangkan www/etc/data tetap di akar instalasi. Menaiki folder induk
//! sampai ketemu penanda membuat exe hasil build dan exe hasil rilis melihat
//! data yang sama.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

static AKAR: RwLock<Option<PathBuf>> = RwLock::new(None);
static HOSTS: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Folder yang sudah dipastikan ada, diikat pada akarnya.
///
/// Disinggahkan karena dibaca sangat sering (tiap baris log menyentuh folder
/// logs); tanpa singgahan, sekadar MEMBACA sebuah jalur berarti satu
/// panggilan create_dir yang menemui cakram. Diikat pada akar sebab akar bisa
/// diganti - uji menggantinya di tiap sandbox.
static SINGGAHAN: Mutex<Option<(PathBuf, HashMap<String, PathBuf>)>> = Mutex::new(None);

/// Akar instalasi Phoron.
pub fn root() -> PathBuf {
    if let Some(a) = AKAR.read().unwrap().as_ref() {
        return a.clone();
    }
    let a = cari_akar();
    *AKAR.write().unwrap() = Some(a.clone());
    a
}

/// Ganti akar (uji, atau daemon yang diberi `PHORON_HOME` lewat argumen).
pub fn set_root(p: impl Into<PathBuf>) {
    *AKAR.write().unwrap() = Some(p.into());
}

fn cari_akar() -> PathBuf {
    if let Ok(env) = std::env::var("PHORON_HOME") {
        // macOS: PHORON_HOME adalah cara utama menunjuk akar (lihat MAC.md),
        // jadi foldernya dibuat bila belum ada. Windows tetap mensyaratkan
        // folder yang sudah ada.
        #[cfg(unix)]
        if !env.is_empty() {
            let _ = std::fs::create_dir_all(&env);
        }
        if !env.is_empty() && Path::new(&env).is_dir() {
            return PathBuf::from(env);
        }
    }
    let dasar = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let mut dir = Some(dasar.as_path());
    while let Some(d) = dir {
        // Penanda: berkas phoron.ini, atau pasangan folder www+etc.
        if d.join("phoron.ini").is_file() || (d.join("www").is_dir() && d.join("etc").is_dir()) {
            return d.to_path_buf();
        }
        dir = d.parent();
    }
    #[cfg(unix)]
    if let Some(bawaan) = akar_bawaan_unix() {
        return bawaan;
    }
    dasar
}

/// Akar bawaan macOS: `~/Phoron` (tanpa spasi dan pendek - jalur socket
/// MySQL dibatasi 104 byte). Exe di `Phoron.app/Contents/MacOS` tidak
/// mungkin menemukan penanda di atasnya, jadi tanpa ini akarnya folder
/// bundel aplikasi. `None` bila HOME tidak diketahui atau folder gagal dibuat.
#[cfg(unix)]
fn akar_bawaan_unix() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    let a = Path::new(&home).join("Phoron");
    let _ = std::fs::create_dir_all(&a);
    a.is_dir().then_some(a)
}

/// Gabungkan jalur relatif bergaya Windows (`etc\apache2`) ke `dasar`, per
/// bagian. Di Windows hasilnya sama persis dengan `dasar.join(nama)`; di
/// macOS garis miring terbalik menjadi pemisah folder, bukan bagian nama.
pub fn gabung(dasar: &Path, nama: &str) -> PathBuf {
    let mut p = dasar.to_path_buf();
    for bagian in nama.split(['\\', '/']).filter(|b| !b.is_empty()) {
        p.push(bagian);
    }
    p
}

/// Folder di bawah akar; dibuat kalau belum ada.
fn sub(nama: &str) -> PathBuf {
    let akar = root();
    let mut g = SINGGAHAN.lock().unwrap();
    let ganti = match g.as_ref() {
        Some((a, _)) => !crate::teks::sama_abaikan_besar(&a.to_string_lossy(), &akar.to_string_lossy()),
        None => true,
    };
    if ganti {
        *g = Some((akar.clone(), HashMap::new()));
    }
    let peta = &mut g.as_mut().unwrap().1;
    let kunci = nama.to_lowercase();
    if let Some(p) = peta.get(&kunci) {
        return p.clone();
    }
    let p = gabung(&akar, nama);
    let _ = std::fs::create_dir_all(&p);
    // Hanya disinggahkan kalau foldernya memang jadi ada: kegagalan (cakram
    // penuh, hak akses) harus dicoba lagi di panggilan berikutnya.
    if p.is_dir() {
        peta.insert(kunci, p.clone());
    }
    p
}

pub fn bin() -> PathBuf { sub("bin") }
pub fn www() -> PathBuf { sub("www") }
pub fn etc() -> PathBuf { sub("etc") }
pub fn data() -> PathBuf { sub("data") }
pub fn tmp() -> PathBuf { sub("tmp") }
pub fn logs() -> PathBuf { sub("logs") }
pub fn profiles() -> PathBuf { sub("profiles") }
pub fn etc_apache() -> PathBuf { sub(r"etc\apache2") }
pub fn sites_enabled() -> PathBuf { sub(r"etc\apache2\sites-enabled") }
pub fn etc_nginx() -> PathBuf { sub(r"etc\nginx") }
pub fn etc_ssl() -> PathBuf { sub(r"etc\ssl") }
pub fn etc_mysql() -> PathBuf { sub(r"etc\mysql") }
pub fn settings_file() -> PathBuf { root().join("phoron.ini") }

/// Apache dan MySQL hanya menerima garis miring maju di berkas konfigurasinya.
pub fn fwd(p: &str) -> String {
    p.replace('\\', "/")
}

/// Berkas hosts sistem. Bisa disetel supaya uji tidak pernah menyentuh
/// berkas sistem mesin yang sedang dipakai.
pub fn hosts_file() -> PathBuf {
    if let Some(h) = HOSTS.read().unwrap().as_ref() {
        return h.clone();
    }
    hosts_sistem()
}

#[cfg(windows)]
fn hosts_sistem() -> PathBuf {
    let sistem = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    Path::new(&sistem).join(r"System32\drivers\etc\hosts")
}

/// macOS: `/etc` adalah symlink ke `/private/etc`. Jalur aslinya yang dipakai
/// supaya penulisan atomik (berkas sementara + rename) terjadi di folder
/// yang sama dengan berkasnya.
#[cfg(unix)]
fn hosts_sistem() -> PathBuf {
    PathBuf::from("/private/etc/hosts")
}

pub fn set_hosts_file(p: Option<PathBuf>) {
    *HOSTS.write().unwrap() = p;
}

/// Mutex untuk uji yang mengganti akar global. Uji Rust berjalan paralel,
/// sedangkan akar adalah keadaan seluruh proses - sama seperti di C#.
#[cfg(test)]
pub(crate) static KUNCI_UJI: Mutex<()> = Mutex::new(());

/// Folder uji di %TEMP% yang dihapus begitu uji selesai (juga bila uji gagal:
/// Drop tetap jalan saat panik dibentangkan). Dulu foldernya tertinggal satu
/// per PID per uji, puluhan tiap `cargo test`. Bila ia memegang kunci akar,
/// folder dihapus DULU, baru kuncinya lepas.
#[cfg(test)]
pub(crate) struct FolderUji {
    d: PathBuf,
    _kunci: Option<std::sync::MutexGuard<'static, ()>>,
}

#[cfg(test)]
impl Drop for FolderUji {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}

/// %TEMP% dengan nama PANJANG. Di runner CI TEMP berisi nama pendek 8.3
/// (C:\Users\RUNNER~1\...), dan nginx Windows menolak membuka berkas lewat
/// nama pendek ("CreateFile() ... failed (2)") - uji nginx sungguhan gagal
/// karena jalur sandbox-nya, bukan karena konfigurasinya.
#[cfg(test)]
fn temp_panjang() -> PathBuf {
    let t = std::env::temp_dir();
    let Ok(p) = std::fs::canonicalize(&t) else { return t };
    let s = p.to_string_lossy().into_owned();
    match s.strip_prefix(r"\\?\") {
        Some(r) if !r.starts_with(r"UNC\") => PathBuf::from(r),
        _ => t,
    }
}

/// Folder uji kosong `phoron-rs-<nama>-<pid>` tanpa mengganti akar Phoron.
#[cfg(test)]
pub(crate) fn folder_uji(nama: &str) -> (FolderUji, PathBuf) {
    let d = temp_panjang().join(format!("phoron-rs-{}-{}", nama, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    (FolderUji { d: d.clone(), _kunci: None }, d)
}

#[cfg(test)]
pub(crate) fn sandbox_uji(nama: &str) -> (FolderUji, PathBuf) {
    let g = KUNCI_UJI.lock().unwrap_or_else(|e| e.into_inner());
    let (mut f, d) = folder_uji(nama);
    f._kunci = Some(g);
    set_root(&d);
    (f, d)
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn folder_dibuat_dan_singgahan_ikut_akar() {
        let (_g, d) = sandbox_uji("paths");
        let l = logs();
        assert!(l.is_dir());
        assert_eq!(l, d.join("logs"));
        let d2 = d.join("lain");
        std::fs::create_dir_all(&d2).unwrap();
        set_root(&d2);
        assert_eq!(logs(), d2.join("logs"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn gabung_per_bagian() {
        let d = Path::new("akar");
        assert_eq!(gabung(d, r"etc\apache2\sites-enabled"), d.join("etc").join("apache2").join("sites-enabled"));
        assert_eq!(gabung(d, "logs"), d.join("logs"));
    }

    #[test]
    fn garis_maju() {
        assert_eq!(fwd(r"C:\Phoron\www"), "C:/Phoron/www");
    }
}

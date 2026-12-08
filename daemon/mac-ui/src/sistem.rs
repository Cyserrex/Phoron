//! Pembantu macOS kecil: membuka URL/Finder/Terminal, memilih folder,
//! prefix Homebrew, tampilan gelap, dan instans tunggal UI.
//!
//! Semuanya lewat program bawaan macOS (`/usr/bin/open`, `osascript`,
//! `defaults`) supaya UI tidak butuh crate AppKit tambahan.

use std::fs::File;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Jalankan program tanpa menunggu; anaknya ditunggu di utas sendiri supaya
/// tidak jadi zombie.
fn lepas(cmd: &mut Command) -> Result<(), String> {
    let mut anak = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = anak.wait();
    });
    Ok(())
}

/// Buka URL di browser bawaan (open(1)).
pub fn buka_url(url: &str) -> Result<(), String> {
    lepas(Command::new("/usr/bin/open").arg(url))
}

/// Tampilkan berkas/folder di Finder, terpilih (`open -R`).
pub fn tampilkan_di_finder(jalur: &str) -> Result<(), String> {
    lepas(Command::new("/usr/bin/open").arg("-R").arg(jalur))
}

/// Buka folder di Terminal.app (`open -a Terminal <folder>`; lihat MAC.md).
pub fn buka_terminal(folder: &str) -> Result<(), String> {
    lepas(Command::new("/usr/bin/open").args(["-a", "Terminal"]).arg(folder))
}

/// Dialog "pilih folder" bawaan macOS lewat AppleScript (`choose folder`).
/// `None` = dibatalkan. Memblok sampai dialog ditutup: panggil dari utas
/// latar, bukan utas UI.
///
/// Catatan: dialog ini milik proses osascript, jadi muncul sebagai jendela
/// aplikasi lain (pertama kali macOS bisa menanyakan izin otomasi).
pub fn pilih_folder(judul: &str) -> Result<Option<String>, String> {
    let judul = judul.replace('\\', "\\\\").replace('"', "\\\"");
    let skrip = format!(
        "try\nPOSIX path of (choose folder with prompt \"{judul}\")\non error number -128\nreturn \"\"\nend try"
    );
    let out = Command::new("/usr/bin/osascript")
        .args(["-e", &skrip])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("osascript: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if p.is_empty() {
        return Ok(None);
    }
    // POSIX path folder selalu berakhiran "/"; apps.ini memakai jalur tanpa itu.
    let p = p.trim_end_matches('/');
    Ok(Some(if p.is_empty() { "/".to_string() } else { p.to_string() }))
}

/// Prefix Homebrew yang terpasang: `/opt/homebrew` (Apple Silicon) atau
/// `/usr/local` (Intel), ditandai keberadaan `bin/brew`. Sama dengan hasil
/// `brew --prefix` tanpa perlu menjalankan brew (lambat, ~0,5 detik).
pub fn prefix_homebrew() -> Option<String> {
    ["/opt/homebrew", "/usr/local"].into_iter().find(|p| Path::new(p).join("bin/brew").is_file()).map(String::from)
}

/// Tampilan gelap sistem aktif? `defaults read -g AppleInterfaceStyle`
/// mencetak "Dark" bila gelap dan gagal (kunci tidak ada) bila terang.
pub fn tampilan_gelap() -> bool {
    Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim().eq_ignore_ascii_case("dark"))
        .unwrap_or(false)
}

/// Arsitektur untuk teks kaki sidebar.
pub fn nama_arsitektur() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "Apple Silicon"
    } else {
        "Intel"
    }
}

/// Kunci instans tunggal UI: `flock` pada `<akar>/tmp/phoron-ui.lock`.
/// Dipegang sampai proses berakhir (kernel melepasnya sendiri, juga saat
/// crash). `None` = sudah ada UI lain.
pub fn kunci_instans(jalur: &Path) -> Option<File> {
    if let Some(d) = jalur.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let f = File::options().create(true).truncate(false).write(true).open(jalur).ok()?;
    // SAFETY: fd milik `f` yang masih hidup.
    let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if r == 0 {
        Some(f)
    } else {
        None
    }
}

/// Berkas tanda "tampilkan jendela" yang ditulis instans kedua untuk
/// instans pertama (dipantau dengan timer, lihat aplikasi.rs).
pub fn berkas_tampil(akar_tmp: &Path) -> PathBuf {
    akar_tmp.join("phoron-ui.tampil")
}

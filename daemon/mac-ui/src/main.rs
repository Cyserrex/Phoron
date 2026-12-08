//! Phoron untuk macOS: aplikasi menu bar + jendela (Slint gaya cupertino).
//!
//! - `Phoron`         mulai dan membuka jendela utama;
//! - `Phoron --baki`  mulai hanya di menu bar, tanpa jendela (LaunchAgent
//!   "Buka Phoron saat login" memakai ini).
//!
//! Layanan dijalankan daemon `phorond` (biner saudara di Phoron.app); UI ini
//! hanya klien socket-nya. Rancangan: daemon/MAC.md.

#[cfg(target_os = "macos")]
mod aplikasi;
#[cfg(target_os = "macos")]
mod baki;
#[cfg(target_os = "macos")]
mod klien;
#[cfg(target_os = "macos")]
mod login;
#[cfg(target_os = "macos")]
mod sistem;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    aplikasi::jalankan()
}

/// Crate ini khusus macOS (menu bar AppKit, LaunchAgent, Homebrew). Untuk
/// Windows ada Phoron.exe (WPF); prototipe lintas OS ada di
/// daemon/prototipe-ui.
#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    eprintln!("UI Phoron ini khusus macOS. Bangun dengan --target aarch64-apple-darwin atau x86_64-apple-darwin.");
    std::process::ExitCode::FAILURE
}

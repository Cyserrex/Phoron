//! "Buka Phoron saat login": LaunchAgent pengguna (padanan HKCU Run Windows).
//!
//! Berkas `~/Library/LaunchAgents/id.cyserrex.phoron.plist` menjalankan
//! `<exe ini> --baki` (Phoron mulai di menu bar tanpa jendela) dengan
//! `RunAtLoad`. launchd memuat semua plist di folder itu sendiri saat login,
//! jadi berkas inilah sumber kebenarannya; `launchctl bootstrap/bootout
//! gui/<uid>` hanya menyelaraskan sesi yang sedang berjalan.
//!
//! Rujukan: launchd.plist(5) (Label, ProgramArguments, RunAtLoad,
//! ProcessType, LimitLoadToSessionType) dan launchctl(1) (bootstrap, bootout,
//! print dengan domain `gui/<uid>`).

use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const LABEL: &str = "id.cyserrex.phoron";

fn berkas_plist() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    Some(PathBuf::from(home).join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
}

fn domain() -> String {
    // SAFETY: getuid(2) tidak pernah gagal.
    format!("gui/{}", unsafe { libc::getuid() })
}

/// Kutip teks untuk isi elemen XML plist.
fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn isi_plist(exe: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<!-- Ditulis Phoron (Pengaturan > Buka Phoron saat login). Hapus lewat Phoron. -->\n\
<plist version=\"1.0\">\n\
<dict>\n\
\t<key>Label</key>\n\
\t<string>{LABEL}</string>\n\
\t<key>ProgramArguments</key>\n\
\t<array>\n\
\t\t<string>{}</string>\n\
\t\t<string>--baki</string>\n\
\t</array>\n\
\t<key>RunAtLoad</key>\n\
\t<true/>\n\
\t<key>ProcessType</key>\n\
\t<string>Interactive</string>\n\
\t<key>LimitLoadToSessionType</key>\n\
\t<string>Aqua</string>\n\
</dict>\n\
</plist>\n",
        xml(exe)
    )
}

fn exe_sekarang() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Jalur asli, bukan symlink (mis. /Applications lewat alias).
    let exe = exe.canonicalize().unwrap_or(exe);
    Ok(exe.to_string_lossy().into_owned())
}

/// Jalur yang hilang sesudah dmg dilepas atau sesudah reboot: Phoron yang
/// dijalankan langsung dari dmg ter-mount (`/Volumes/...`) atau dari salinan
/// App Translocation Gatekeeper (app berkarantina yang dibuka dari Downloads,
/// `/private/var/folders/../AppTranslocation/...`). Plist yang menunjuk ke
/// sana membuat launchd gagal diam-diam saat login.
fn jalur_sementara(exe: &str) -> bool {
    exe.starts_with("/Volumes/") || exe.contains("/AppTranslocation/")
}

/// Plist ada = autostart aktif.
pub fn aktif() -> bool {
    berkas_plist().is_some_and(|p| p.is_file())
}

/// Plist yang sudah ada tapi menunjuk exe lain (Phoron.app dipindah) ditulis
/// ulang supaya login berikutnya tetap menemukan Phoron.
pub fn selaraskan() {
    if !aktif() {
        return;
    }
    let (Some(p), Ok(exe)) = (berkas_plist(), exe_sekarang()) else { return };
    // Salinan sementara (dmg, translocation) tidak boleh menimpa plist yang
    // menunjuk Phoron di /Applications.
    if jalur_sementara(&exe) {
        return;
    }
    let isi = isi_plist(&exe);
    if std::fs::read_to_string(&p).map(|s| s != isi).unwrap_or(true) {
        let _ = tulis(&p, &isi);
    }
}

fn tulis(p: &std::path::Path, isi: &str) -> Result<(), String> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    // Tulis ke berkas sementara lalu rename: launchd tidak pernah melihat
    // plist setengah jadi.
    let sementara = p.with_extension("plist.baru");
    std::fs::write(&sementara, isi).map_err(|e| format!("{}: {e}", sementara.display()))?;
    std::fs::rename(&sementara, p).map_err(|e| format!("{}: {e}", p.display()))
}

fn launchctl(args: &[&str]) -> bool {
    Command::new("/bin/launchctl")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn termuat() -> bool {
    launchctl(&["print", &format!("{}/{LABEL}", domain())])
}

/// Proses ini sendiri dijalankan launchd sebagai job autostart? launchd
/// mengisi XPC_SERVICE_NAME dengan label job untuk proses yang ia jalankan.
fn saya_job_ini() -> bool {
    std::env::var("XPC_SERVICE_NAME").is_ok_and(|v| v == LABEL)
}

/// Nyalakan/matikan autostart.
///
/// - Nyala: tulis plist, lalu `launchctl bootstrap gui/<uid> <plist>` bila
///   job belum termuat. `RunAtLoad` langsung menjalankan `Phoron --baki`
///   sekali; salinan itu melihat kunci instans tunggal dan keluar diam-diam.
/// - Mati: hapus plist, lalu `launchctl bootout gui/<uid>/<label>` - KECUALI
///   bila UI ini sendiri dijalankan oleh job itu: bootout mengirim SIGTERM ke
///   proses job, jadi UI akan membunuh dirinya. Menghapus plist sudah cukup
///   untuk login berikutnya; job yang tersisa di sesi ini tidak jalan lagi.
pub fn atur(nyala: bool) -> Result<(), String> {
    let p = berkas_plist().ok_or("HOME tidak diketahui")?;
    if nyala {
        let exe = exe_sekarang()?;
        if jalur_sementara(&exe) {
            return Err("Phoron sedang dijalankan dari dmg atau lokasi sementara macOS. Pindahkan Phoron ke folder                         Applications lalu buka dari sana sebelum menyalakan Buka saat login."
                .into());
        }
        tulis(&p, &isi_plist(&exe))?;
        if !termuat() && !launchctl(&["bootstrap", &domain(), &p.to_string_lossy()]) {
            // Plist sudah tertulis, jadi login berikutnya tetap berlaku.
            return Err("launchctl bootstrap gagal; Phoron tetap dibuka saat login berikutnya.".into());
        }
    } else {
        match std::fs::remove_file(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", p.display())),
        }
        if termuat() && !saya_job_ini() {
            let _ = launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn jalur_dmg_dan_translocation_dianggap_sementara() {
        assert!(jalur_sementara("/Volumes/Phoron 1.43.16/Phoron.app/Contents/MacOS/Phoron"));
        assert!(jalur_sementara(
            "/private/var/folders/ab/cd/T/AppTranslocation/1234-ABCD/d/Phoron.app/Contents/MacOS/Phoron"
        ));
        assert!(!jalur_sementara("/Applications/Phoron.app/Contents/MacOS/Phoron"));
        assert!(!jalur_sementara("/Users/adny/Applications/Phoron.app/Contents/MacOS/Phoron"));
    }
}

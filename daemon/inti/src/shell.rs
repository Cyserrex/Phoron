//! Padanan bagian `Shell.cs` yang dipakai Core: menjalankan perintah singkat
//! dan mematikan pohon proses.
//!
//! Argumen dikirim sebagai SATU string apa adanya (`raw_arg`), sama seperti
//! `ProcessStartInfo(exe, args)`: pemanggil yang sudah menyusun kutipan untuk
//! httpd/mysqld tidak boleh dikutip ulang oleh Rust.
//!
//! macOS tidak punya baris perintah tunggal: string argumen dipecah dengan
//! pemecah kata-shell kecil ([`pecah_argumen`]) lalu dikirim lewat `args`.

use std::collections::HashMap;
use std::io::{Read, Write};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Default, Clone)]
pub struct RunResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    /// Dihentikan karena pemanggil membatalkannya (`run_batal`).
    pub dibatalkan: bool,
}

impl RunResult {
    /// `(StdOut + "\n" + StdErr).Trim()`.
    pub fn all(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr).trim().to_string()
    }

    pub fn ok(&self) -> bool {
        self.exit_code == 0 && !self.timed_out && !self.dibatalkan
    }
}

/// Seperti `OutputDataReceived` + `AppendLine`: tiap baris diakhiri CRLF,
/// pemisah \r\n, \n, atau \r sendirian.
fn per_baris(b: &[u8]) -> String {
    let teks = String::from_utf8_lossy(b);
    let mut s = String::with_capacity(teks.len() + 16);
    let mut baris = String::new();
    let mut cs = teks.chars().peekable();
    let mut ada = false;
    while let Some(c) = cs.next() {
        ada = true;
        match c {
            '\r' => {
                if cs.peek() == Some(&'\n') {
                    cs.next();
                }
                s.push_str(&baris);
                s.push_str("\r\n");
                baris.clear();
                ada = false;
            }
            '\n' => {
                s.push_str(&baris);
                s.push_str("\r\n");
                baris.clear();
                ada = false;
            }
            _ => baris.push(c),
        }
    }
    if ada {
        s.push_str(&baris);
        s.push_str("\r\n");
    }
    s
}

/// Jalankan dan tunggu sampai selesai. `timeout_ms <= 0` berarti tanpa batas.
pub fn run(
    exe: &str,
    args: &str,
    work_dir: Option<&Path>,
    timeout_ms: i64,
    env: Option<&HashMap<String, String>>,
    stdin: Option<&str>,
) -> std::io::Result<RunResult> {
    #[cfg(windows)]
    let lahir = |c: &mut Command| c.creation_flags(CREATE_NO_WINDOW).spawn();
    #[cfg(unix)]
    let lahir = |c: &mut Command| c.spawn();
    run_batal(exe, args, work_dir, timeout_ms, env, stdin, &lahir, &|| false)
}

/// Pecah satu string argumen menjadi kata-kata, seperti shell POSIX untuk
/// kasus yang dipakai Phoron: spasi/tab/baris baru memisahkan kata; kutip
/// ganda dan kutip tunggal mengelompokkan; di dalam kutip ganda dan di luar
/// kutip, garis miring terbalik hanya meng-escape `"`, `'` (di luar kutip),
/// `\`, `$`, `` ` `` dan spasi - selain itu tetap apa adanya. Tidak ada
/// ekspansi variabel, glob, maupun pengalihan. Kutip yang tidak ditutup
/// dianggap tertutup di akhir string.
///
/// Kenapa garis miring terbalik tidak selalu meng-escape: argumen yang
/// disusun untuk Windows (`-f "C:\x\httpd.conf"`) tetap utuh bila kebetulan
/// sampai ke sini.
pub fn pecah_argumen(s: &str) -> Vec<String> {
    let mut hasil = Vec::new();
    let mut kata = String::new();
    let mut ada = false;
    let mut cs = s.chars().peekable();
    while let Some(c) = cs.next() {
        match c {
            ' ' | '\t' | '\n' | '\r' => {
                if ada {
                    hasil.push(std::mem::take(&mut kata));
                    ada = false;
                }
            }
            '\'' => {
                ada = true;
                for d in cs.by_ref() {
                    if d == '\'' {
                        break;
                    }
                    kata.push(d);
                }
            }
            '"' => {
                ada = true;
                while let Some(d) = cs.next() {
                    match d {
                        '"' => break,
                        '\\' if matches!(cs.peek(), Some('"' | '\\' | '$' | '`')) => kata.push(cs.next().unwrap()),
                        _ => kata.push(d),
                    }
                }
            }
            '\\' if matches!(cs.peek(), Some('"' | '\'' | '\\' | '$' | '`' | ' ')) => {
                ada = true;
                kata.push(cs.next().unwrap());
            }
            _ => {
                ada = true;
                kata.push(c);
            }
        }
    }
    if ada {
        hasil.push(kata);
    }
    hasil
}

/// Seperti [`run`], tetapi proses dilahirkan oleh `lahir` (mis. terikat ke
/// Job Object daemon, supaya ikut mati bersama daemon) dan pohonnya dibunuh
/// begitu `batal` benar - diperiksa tiap 20 ms. Hasilnya lalu bertanda
/// `dibatalkan`. Dipakai untuk langkah start yang lama (`mysqld --initialize`,
/// `httpd -t`): Stop harus bisa memotongnya, bukan menunggu sampai lima menit.
#[allow(clippy::too_many_arguments)]
pub fn run_batal(
    exe: &str,
    args: &str,
    work_dir: Option<&Path>,
    timeout_ms: i64,
    env: Option<&HashMap<String, String>>,
    stdin: Option<&str>,
    lahir: &dyn Fn(&mut Command) -> std::io::Result<Child>,
    batal: &dyn Fn() -> bool,
) -> std::io::Result<RunResult> {
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    if !args.is_empty() {
        cmd.raw_arg(args);
    }
    #[cfg(unix)]
    cmd.args(pecah_argumen(args));
    let dir = work_dir
        .map(Path::to_path_buf)
        .or_else(|| Path::new(exe).parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf))
        .unwrap_or_else(crate::paths::root);
    // Folder kerja yang tidak ada membuat CreateProcess gagal dengan galat yang
    // menyebut exe-nya, bukan foldernya. Lebih baik mewarisi folder kerja kita.
    if dir.is_dir() {
        cmd.current_dir(dir);
    }
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    if let Some(env) = env {
        for (k, v) in env {
            cmd.env(k, v);
        }
    }
    let mut anak = lahir(&mut cmd)?;

    // Dibaca di utas sendiri: proses yang menulis banyak ke stderr sementara
    // stdout belum dibaca akan menunggu selamanya kalau keduanya dibaca bergiliran.
    let t_out = baca_semua(anak.stdout.take());
    let t_err = baca_semua(anak.stderr.take());

    if let Some(teks) = stdin {
        // Byte UTF-8 mentah, lalu ditutup: mysql.exe membaca sampai akhir
        // masukan, jadi tanpa penutupan ia menunggu selamanya.
        if let Some(mut i) = anak.stdin.take() {
            let _ = i.write_all(teks.as_bytes());
        }
    }

    let mulai = Instant::now();
    let mut hasil = RunResult::default();
    loop {
        if let Some(status) = anak.try_wait()? {
            hasil.exit_code = status.code().unwrap_or(-1);
            break;
        }
        let habis = timeout_ms > 0 && mulai.elapsed() >= Duration::from_millis(timeout_ms as u64);
        let dibatalkan = !habis && batal();
        if habis || dibatalkan {
            hasil.timed_out = habis;
            hasil.dibatalkan = dibatalkan;
            kill_tree(anak.id());
            let _ = anak.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    hasil.stdout = per_baris(&t_out.join().unwrap_or_default());
    hasil.stderr = per_baris(&t_err.join().unwrap_or_default());
    Ok(hasil)
}

fn baca_semua(r: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(mut r) = r {
            let _ = r.read_to_end(&mut b);
        }
        b
    })
}

/// Matikan proses beserta anak-anaknya. httpd dan mysqld memunculkan proses
/// anak; membunuh induknya saja meninggalkan anak yang tetap memegang port.
///
/// Lewat API langsung, bukan `taskkill.exe`: saat log off/restart proses
/// konsol baru gagal start (0xc0000142) dan memunculkan popup galat
/// (lihat `process_job::bunuh_pohon`).
pub fn kill_tree(pid: u32) {
    crate::process_job::bunuh_pohon(pid);
}

#[cfg(test)]
mod uji {
    use super::*;

    /// Folder kerja yang tidak ikut dihapus uji lain yang berjalan paralel.
    fn tmp() -> std::path::PathBuf {
        std::env::temp_dir()
    }

    #[test]
    fn pecah_argumen_kutip_dan_spasi() {
        assert_eq!(pecah_argumen(""), Vec::<String>::new());
        assert_eq!(pecah_argumen("  -t  -f x.conf "), vec!["-t", "-f", "x.conf"]);
        assert_eq!(pecah_argumen(r#"-f "/a b/httpd.conf" -D FOREGROUND"#), vec!["-f", "/a b/httpd.conf", "-D", "FOREGROUND"]);
        assert_eq!(pecah_argumen("-e 'select 1; -- \"x\"'"), vec!["-e", "select 1; -- \"x\""]);
        assert_eq!(pecah_argumen(r#"--a="b c"d"#), vec!["--a=b cd"]);
        assert_eq!(pecah_argumen(r#""" ''"#), vec!["", ""]);
        assert_eq!(pecah_argumen(r#"a\ b "c\"d" \x"#), vec!["a b", "c\"d", r"\x"]);
        assert_eq!(pecah_argumen(r#"-f "C:\x\httpd.conf""#), vec!["-f", r"C:\x\httpd.conf"]);
        assert_eq!(pecah_argumen("\"tak ditutup"), vec!["tak ditutup"]);
    }

    #[cfg(windows)]
    #[test]
    fn keluaran_dan_kode_keluar() {
        let r = run("cmd.exe", "/c echo halo& echo galat 1>&2& exit /b 3", Some(&tmp()), 10_000, None, None).unwrap();
        assert_eq!(r.exit_code, 3);
        assert_eq!(r.stdout, "halo\r\n");
        assert_eq!(r.stderr.trim(), "galat");
        assert_eq!(r.all(), "halo\r\n\ngalat");
    }

    #[cfg(windows)]
    #[test]
    fn batas_waktu_mematikan_proses() {
        let r = run("cmd.exe", "/c ping -n 30 127.0.0.1 >nul", Some(&tmp()), 300, None, None).unwrap();
        assert!(r.timed_out);
        assert!(!r.ok());
    }

    #[cfg(windows)]
    #[test]
    fn dibatalkan_mematikan_pohon() {
        let mulai = Instant::now();
        let lahir = |c: &mut Command| c.creation_flags(CREATE_NO_WINDOW).spawn();
        let batal = || mulai.elapsed() > Duration::from_millis(300);
        let r = run_batal("cmd.exe", "/c ping -n 30 127.0.0.1 >nul", Some(&tmp()), 60_000, None, None, &lahir, &batal)
            .unwrap();
        assert!(r.dibatalkan && !r.timed_out && !r.ok());
        assert!(mulai.elapsed() < Duration::from_secs(10), "pembatalan tidak memotong proses");
    }

    #[cfg(windows)]
    #[test]
    fn masukan_baku_utf8() {
        let r = run("findstr.exe", "x", Some(&tmp()), 10_000, None, Some("ax\r\nb\r\n")).unwrap();
        assert_eq!(r.stdout, "ax\r\n");
    }

    #[cfg(unix)]
    #[test]
    fn unix_keluaran_dan_kode_keluar() {
        let r = run("/bin/sh", "-c 'echo halo; echo galat 1>&2; exit 3'", Some(&tmp()), 10_000, None, None).unwrap();
        assert_eq!(r.exit_code, 3);
        assert_eq!(r.stdout, "halo\r\n");
        assert_eq!(r.stderr.trim(), "galat");
    }

    #[cfg(unix)]
    #[test]
    fn unix_batas_waktu_mematikan_proses() {
        let r = run("/bin/sh", "-c 'sleep 30'", Some(&tmp()), 300, None, None).unwrap();
        assert!(r.timed_out);
        assert!(!r.ok());
    }

    #[cfg(unix)]
    #[test]
    fn unix_dibatalkan_mematikan_pohon() {
        let mulai = Instant::now();
        let lahir = |c: &mut Command| crate::process_job::spawn_terikat(c, 0);
        let batal = || mulai.elapsed() > Duration::from_millis(300);
        let r = run_batal("/bin/sh", "-c 'sleep 30 & wait'", Some(&tmp()), 60_000, None, None, &lahir, &batal).unwrap();
        assert!(r.dibatalkan && !r.timed_out && !r.ok());
        assert!(mulai.elapsed() < Duration::from_secs(10), "pembatalan tidak memotong proses");
    }

    #[cfg(unix)]
    #[test]
    fn unix_masukan_baku_utf8() {
        let r = run("/usr/bin/grep", "x", Some(&tmp()), 10_000, None, Some("ax\nb\n")).unwrap();
        assert_eq!(r.stdout, "ax\r\n");
    }
}

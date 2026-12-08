//! Jalur macOS `process_job`: grup proses + libproc. Rancangannya ada di
//! `process_job.rs` dan `daemon/MAC.md` (baris "Pohon proses").
//!
//! Daftar periksa:
//! - Tiap proses dilahirkan dengan `process_group(0)`: ia jadi pemimpin grup
//!   barunya sendiri SEBELUM exec, jadi cucu mana pun lahir di grup itu.
//!   Padanan `CREATE_SUSPENDED` + ikat di Windows. Uji:
//!   `spawn_terikat_sebelum_jalan`.
//! - `Job` hanya mencatat pgid. Menutupnya (Drop / `tutup`) mengirim SIGTERM
//!   ke tiap grup, menunggu sebentar, lalu SIGKILL ke grup yang tersisa. Uji:
//!   `menutup_job_mematikan_anak_dan_cucu`.
//! - Berbeda dengan Job Object (yang hanya memuat proses hidup), daftar pgid
//!   bisa basi: PID berputar, dan pgid lama bisa dipakai aplikasi lain yang
//!   juga pemimpin grupnya sendiri (hampir semua aplikasi GUI dan shell
//!   Terminal). Jaringnya tiga: pgid dicatat bersama waktu lahir pemimpinnya
//!   dan hanya diberi sinyal bila waktu itu masih sama ([`milik_kita`]),
//!   pengawas melepas grup yang pemimpinnya sudah di-wait ([`Job::lepas`]),
//!   dan grup yang sudah kosong dibuang tiap kali mengikat. Uji:
//!   `grup_basi_tidak_ditembak`, `lepas_membuang_grup`.
//! - macOS tidak mematikan anak saat induknya mati (tidak ada padanan
//!   KILL_ON_JOB_CLOSE maupun PR_SET_PDEATHSIG), dan `static` tidak pernah
//!   di-drop. Jaringnya: daemon memanggil `tutup_job_daemon` saat keluar
//!   rapi, layanan dicatat dengan `catat_pidfile`, dan `bersihkan_sisa` saat
//!   daemon mulai mematikan sisa daemon sebelumnya yang mati paksa.
//! - Grup milik daemon sendiri tidak pernah dibunuh lewat `killpg` (proses
//!   yang gagal dijadikan pemimpin grup tetap di grup kita).
//! - Pohon proses dibaca lewat libproc (`proc_listallpids` +
//!   `proc_pidinfo`), tanpa menjalankan `ps`.

use super::keturunan_terjaga;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Berapa lama grup diberi kesempatan keluar rapi sesudah SIGTERM sebelum
/// SIGKILL.
const TENGGANG_TERM: Duration = Duration::from_millis(1500);

/// Satu "job": kumpulan grup proses (pgid) yang dimatikan bersama saat nilai
/// ini di-drop.
pub struct Job {
    /// (pgid, waktu lahir pemimpinnya saat diikat; `None` = tak terbaca).
    grup: Mutex<Vec<(i32, Option<u64>)>>,
}

impl Job {
    /// Job baru. Selalu berhasil di macOS; `Option` demi API yang sama.
    pub fn baru() -> Option<Job> {
        Some(Job { grup: Mutex::new(Vec::new()) })
    }

    /// Catat grup proses `anak`. Benar bila anak itu pemimpin grupnya
    /// sendiri (dilahirkan dengan `process_group(0)`); proses yang berbagi
    /// grup dengan daemon tidak dicatat - membunuh grupnya berarti membunuh
    /// daemon.
    pub fn ikat(&self, anak: &Child) -> bool {
        let pid = anak.id() as i32;
        // SAFETY: getpgid hanya membaca tabel proses.
        let pg = unsafe { libc::getpgid(pid) };
        if pg <= 0 || pg != pid || pg == grup_sendiri() {
            return false;
        }
        let lahir = waktu_lahir(pid as u32);
        let mut g = self.grup.lock().unwrap_or_else(|e| e.into_inner());
        // Buang grup yang sudah kosong (ESRCH) atau kini milik pengguna lain
        // (EPERM): daftar tidak tumbuh tanpa batas walau pemanggil lupa
        // `lepas`, dan pgid itu tidak lagi menunjuk proses kita.
        // SAFETY: sinyal 0 hanya memeriksa keberadaan dan hak.
        g.retain(|(x, _)| *x != pg && unsafe { libc::killpg(*x, 0) } == 0);
        g.push((pg, lahir));
        true
    }

    /// Lepaskan grup yang dipimpin `pid` dari job ini. Dipanggil pengawas
    /// sesudah pemimpinnya di-wait dan grupnya disapu: pgid itu kini boleh
    /// didaur ulang macOS untuk proses lain, jadi tidak boleh ikut ditembak
    /// saat job ditutup. Grup yang masih beranggota (anak yatim yang lolos
    /// sapuan) tetap dicatat - pgid-nya belum bisa didaur ulang - dan baru
    /// dibuang saat kosong (lihat `ikat`).
    pub fn lepas(&self, pid: u32) {
        let pg = pid as i32;
        // SAFETY: sinyal 0 hanya memeriksa keberadaan.
        if unsafe { libc::killpg(pg, 0) } == 0 {
            return;
        }
        self.grup.lock().unwrap_or_else(|e| e.into_inner()).retain(|(x, _)| *x != pg);
    }

    /// Apakah grup proses `anak` tercatat di job ini.
    pub fn berisi(&self, anak: &Child) -> bool {
        // SAFETY: seperti `ikat`.
        let pg = unsafe { libc::getpgid(anak.id() as i32) };
        pg > 0 && self.grup.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(x, _)| *x == pg)
    }

    /// Jalankan `cmd` di dalam job ini sebagai pemimpin grup proses baru.
    /// `flags` (bendera CreateProcess Windows) diabaikan.
    pub fn spawn(&self, cmd: &mut Command, flags: u32) -> std::io::Result<Child> {
        spawn_ke(Some(self), cmd, flags)
    }

    /// Matikan semua grup tercatat: SIGTERM, tunggu paling lama
    /// [`TENGGANG_TERM`], lalu SIGKILL untuk yang tersisa. Job tetap bisa
    /// dipakai sesudahnya (daftarnya dikosongkan).
    pub fn tutup(&self) {
        let grup = std::mem::take(&mut *self.grup.lock().unwrap_or_else(|e| e.into_inner()));
        matikan_grup(&grup);
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.tutup();
    }
}

/// Grup proses daemon ini.
fn grup_sendiri() -> i32 {
    // SAFETY: getpgrp tidak pernah gagal.
    unsafe { libc::getpgrp() }
}

/// Apakah grup `pg` masih grup yang dicatat dengan waktu lahir pemimpin
/// `lahir`, bukan pgid daur ulang:
/// - pemimpinnya terbaca: waktu lahirnya harus sama persis;
/// - pemimpinnya sudah tiada (atau zombie yang tak terbaca): grup itu masih
///   kita bila masih beranggota yang boleh kita beri sinyal. XNU tidak
///   memberikan PID yang sama dengan pgid grup yang masih ada (forkproc
///   melewati PID yang dipakai proses, grup, atau sesi), jadi anggotanya
///   pasti sisa milik kita; grup pengguna lain -> EPERM, ditolak;
/// - tercatat `None` tapi pemimpinnya kini terbaca: tanpa bukti, dilewati.
///
/// Di luar macOS waktu lahir selalu `None`, sehingga hanya aturan kedua yang
/// berlaku (Linux tidak ditargetkan).
fn milik_kita(pg: i32, lahir: Option<u64>) -> bool {
    match (waktu_lahir(pg as u32), lahir) {
        (Some(kini), Some(tercatat)) => kini == tercatat,
        (Some(_), None) => false,
        // SAFETY: sinyal 0 hanya memeriksa keberadaan dan hak.
        (None, _) => unsafe { libc::killpg(pg, 0) == 0 },
    }
}

/// SIGTERM ke tiap grup yang terbukti masih milik kita ([`milik_kita`]),
/// tunggu, lalu SIGKILL - identitasnya diperiksa ulang sebelum SIGKILL. Grup
/// daemon sendiri dilewati.
fn matikan_grup(grup: &[(i32, Option<u64>)]) {
    let sendiri = grup_sendiri();
    let grup: Vec<(i32, Option<u64>)> =
        grup.iter().copied().filter(|(g, lahir)| *g > 1 && *g != sendiri && milik_kita(*g, *lahir)).collect();
    if grup.is_empty() {
        return;
    }
    for (g, _) in &grup {
        // SAFETY: killpg hanya mengirim sinyal; grup yang sudah habis -> ESRCH.
        unsafe { libc::killpg(*g, libc::SIGTERM) };
    }
    let mulai = Instant::now();
    while mulai.elapsed() < TENGGANG_TERM {
        if !grup.iter().any(|(g, _)| grup_hidup(*g)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    for (g, lahir) in &grup {
        if milik_kita(*g, *lahir) {
            // SAFETY: seperti di atas.
            unsafe { libc::killpg(*g, libc::SIGKILL) };
        }
    }
}

/// Masih ada anggota grup `pg` yang bukan zombie.
fn grup_hidup(pg: i32) -> bool {
    let potret = potret();
    if potret.is_empty() {
        // libproc tidak terbaca: jatuh ke killpg(0), yang juga menghitung
        // zombie - lebih baik menunggu sampai batas lalu SIGKILL.
        // SAFETY: sinyal 0 hanya memeriksa keberadaan.
        return unsafe { libc::killpg(pg, 0) } == 0;
    }
    potret.iter().any(|p| p.pgid == pg as u32 && !p.zombie)
}

/// Job selebar proses, dibuat saat pertama dibutuhkan. Tidak pernah di-drop
/// (static): daemon wajib memanggil [`tutup_job_daemon`] saat keluar rapi.
pub fn job() -> Option<&'static Job> {
    static JOB: OnceLock<Option<Job>> = OnceLock::new();
    JOB.get_or_init(Job::baru).as_ref()
}

/// Matikan semua grup proses di job daemon. Padanan Windows menutup handle
/// job saat proses berakhir; di macOS harus dipanggil daemon sendiri di
/// jalur keluar rapi.
pub fn tutup_job_daemon() {
    if let Some(j) = job() {
        j.tutup();
    }
}

/// Catat proses yang sudah berjalan ke job daemon. Kegagalan didiamkan.
pub fn ikat(anak: &Child) -> bool {
    job().is_some_and(|j| j.ikat(anak))
}

/// Lepaskan grup yang dipimpin `pid` dari job daemon ([`Job::lepas`]).
pub fn lepas(pid: u32) {
    if let Some(j) = job() {
        j.lepas(pid);
    }
}

/// Jalankan `cmd` di dalam job daemon sebagai pemimpin grup proses baru.
/// Bila job tidak tersedia, proses tetap dijalankan.
pub fn spawn_terikat(cmd: &mut Command, flags: u32) -> std::io::Result<Child> {
    spawn_ke(job(), cmd, flags)
}

fn spawn_ke(job: Option<&Job>, cmd: &mut Command, _flags: u32) -> std::io::Result<Child> {
    // Grup baru dibentuk di anak SEBELUM exec (setpgid di antara fork dan
    // exec), jadi tidak ada celah di mana cucu bisa lahir di luar grup.
    cmd.process_group(0);
    let anak = cmd.spawn()?;
    if let Some(j) = job {
        let _ = j.ikat(&anak);
    }
    Ok(anak)
}

/// Satu baris tabel proses.
#[derive(Debug, Clone, Copy)]
struct InfoProses {
    pid: u32,
    ppid: u32,
    pgid: u32,
    zombie: bool,
}

/// Seluruh proses saat ini (yang terbaca). Kosong bila libproc gagal.
#[cfg(target_os = "macos")]
fn potret() -> Vec<InfoProses> {
    // SAFETY: panggilan pertama dengan buffer null hanya menanyakan jumlah;
    // panggilan kedua menulis paling banyak `ukuran` byte ke `pids`.
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if n <= 0 {
        return Vec::new();
    }
    // Kelonggaran: proses bisa lahir di antara dua panggilan.
    let mut pids: Vec<libc::pid_t> = vec![0; n as usize + 64];
    let ukuran = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), ukuran) };
    if n <= 0 {
        return Vec::new();
    }
    pids.truncate((n as usize).min(pids.len()));
    pids.into_iter().filter(|p| *p > 0).filter_map(|p| info_pendek(p as u32)).collect()
}

#[cfg(not(target_os = "macos"))]
fn potret() -> Vec<InfoProses> {
    // Linux tidak ditargetkan (MAC.md); tanpa libproc pohon tidak terbaca.
    Vec::new()
}

/// `PROC_PIDT_SHORTBSDINFO`: boleh dibaca untuk proses milik pengguna lain
/// juga (berbeda dengan `PROC_PIDTBSDINFO` yang mensyaratkan uid sama).
#[cfg(target_os = "macos")]
fn info_pendek(pid: u32) -> Option<InfoProses> {
    let mut i: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let ukuran = std::mem::size_of::<libc::proc_bsdshortinfo>() as libc::c_int;
    // SAFETY: buffer milik kita dengan ukuran tepat.
    let r = unsafe {
        libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDT_SHORTBSDINFO, 0, (&mut i as *mut libc::proc_bsdshortinfo).cast(), ukuran)
    };
    (r == ukuran).then_some(InfoProses {
        pid: i.pbsi_pid,
        ppid: i.pbsi_ppid,
        pgid: i.pbsi_pgid,
        zombie: i.pbsi_status == libc::SZOMB,
    })
}

/// PID anak langsung dari sebuah proses.
pub fn anak_dari(pid: u32) -> Vec<u32> {
    potret().into_iter().filter(|p| p.ppid == pid && p.pid != pid).map(|p| p.pid).collect()
}

/// Seluruh keturunan sebuah proses, dari anak sampai cicit.
pub fn keturunan(pid: u32) -> Vec<u32> {
    let pasangan: Vec<(u32, u32)> = potret().into_iter().map(|p| (p.pid, p.ppid)).collect();
    let mut hasil = Vec::new();
    let mut antre = vec![pid];
    while let Some(p) = antre.pop() {
        for &(a, induk) in &pasangan {
            if induk == p && a != p && !hasil.contains(&a) {
                hasil.push(a);
                antre.push(a);
            }
        }
    }
    hasil
}

/// Waktu lahir proses dalam mikrodetik sejak 1970 (`pbi_start_tvsec` +
/// `pbi_start_tvusec`), `None` bila tak terbaca (proses milik pengguna lain
/// atau sudah tiada).
#[cfg(target_os = "macos")]
fn waktu_lahir(pid: u32) -> Option<u64> {
    let mut i: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let ukuran = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: buffer milik kita dengan ukuran tepat.
    let r = unsafe {
        libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, (&mut i as *mut libc::proc_bsdinfo).cast(), ukuran)
    };
    (r == ukuran).then(|| i.pbi_start_tvsec.saturating_mul(1_000_000).saturating_add(i.pbi_start_tvusec))
}

#[cfg(not(target_os = "macos"))]
fn waktu_lahir(_pid: u32) -> Option<u64> {
    None
}

/// Matikan paksa satu proses (SIGKILL, padanan TerminateProcess).
fn hentikan(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: kill hanya mengirim sinyal.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) == 0 }
}

/// Padanan `taskkill /PID <pid> /T /F`: SIGKILL ke akar lebih dulu, lalu ke
/// keturunannya (dijaga dari PID daur ulang), lalu ke seluruh grupnya bila
/// akar itu pemimpin grup - menangkap cucu yang sudah yatim (induknya mati,
/// diadopsi launchd) dan tidak lagi terlihat di pohon.
pub fn bunuh_pohon(pid: u32) {
    if pid == 0 || pid > i32::MAX as u32 {
        return;
    }
    // SAFETY: getpgid hanya membaca tabel proses.
    let pg = unsafe { libc::getpgid(pid as libc::pid_t) };
    let pasangan: Vec<(u32, u32)> = potret().into_iter().map(|p| (p.pid, p.ppid)).collect();
    let keturunan = keturunan_terjaga(pid, &pasangan, &waktu_lahir);
    hentikan(pid);
    for p in keturunan {
        hentikan(p);
    }
    if pg == pid as libc::pid_t && pg != grup_sendiri() {
        // SAFETY: seperti `hentikan`.
        unsafe { libc::killpg(pg, libc::SIGKILL) };
    }
}

/// Apakah proses ber-PID itu masih hidup. Zombie (sudah keluar, belum
/// di-wait induknya) dianggap mati, sama seperti GetExitCodeProcess di
/// Windows yang tidak lagi melaporkan STILL_ACTIVE.
pub fn masih_hidup(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: sinyal 0 hanya memeriksa keberadaan dan hak.
    let ada = unsafe { libc::kill(pid as libc::pid_t, 0) } == 0
        || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    if !ada {
        return false;
    }
    !apakah_zombie(pid)
}

/// Zombie anak sendiri dikenali lewat `waitid(WEXITED|WNOHANG|WNOWAIT)`:
/// melapor anak yang sudah keluar TANPA memungut statusnya (Child::wait
/// pemiliknya tetap bekerja). Di CI macOS terukur `proc_pidinfo` tidak
/// melaporkan zombie, sehingga anak yang sudah di-SIGKILL tetapi belum di-wait
/// tetap dianggap hidup. Zombie milik proses lain segera dipungut induknya
/// (atau launchd), jadi untuk mereka cukup cadangan `proc_pidinfo`.
#[cfg(target_os = "macos")]
fn apakah_zombie(pid: u32) -> bool {
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: info milik kita; WNOWAIT membuat anak tetap bisa di-wait.
    let r = unsafe {
        libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT)
    };
    if r == 0 {
        // WNOHANG: si_pid 0 berarti anak itu belum keluar.
        return info.si_pid == pid as libc::pid_t;
    }
    // ECHILD: bukan anak kita.
    info_pendek(pid).is_some_and(|i| i.zombie)
}

#[cfg(not(target_os = "macos"))]
fn apakah_zombie(_pid: u32) -> bool {
    false
}

/// Folder pidfile layanan: `<akar>/tmp/proses`.
fn folder_pidfile() -> PathBuf {
    #[cfg(test)]
    if let Some(d) = FOLDER_PIDFILE_UJI.with(|f| f.borrow().clone()) {
        return d;
    }
    crate::paths::tmp().join("proses")
}

// Uji berjalan paralel dan akar Phoron global: tanpa folder per utas, uji
// lain (proyek Node) mencatat pidfile ke folder yang sedang disapu
// `bersihkan_sisa` milik uji pidfile, lalu prosesnya ikut dibunuh - terukur
// di CI macOS (uji Node menerima SIGTERM).
#[cfg(test)]
thread_local! {
    static FOLDER_PIDFILE_UJI: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Catat proses layanan ke `<akar>/tmp/proses/<pid>.pid` berisi
/// `pid pgid lahir` (lahir = mikrodetik dari libproc). Dipakai
/// [`bersihkan_sisa`] untuk mengenali sisa daemon yang mati paksa tanpa
/// tertipu PID daur ulang. Jalur berkasnya dikembalikan.
pub fn catat_pidfile(pid: u32) -> std::io::Result<PathBuf> {
    let dir = folder_pidfile();
    std::fs::create_dir_all(&dir)?;
    // SAFETY: getpgid hanya membaca tabel proses.
    let pg = unsafe { libc::getpgid(pid as libc::pid_t) };
    let lahir = waktu_lahir(pid).unwrap_or(0);
    let f = dir.join(format!("{pid}.pid"));
    crate::atomic_file::write_all_text(&f, &format!("{pid} {pg} {lahir}\n"))?;
    Ok(f)
}

/// Hapus pidfile proses yang sudah dihentikan dengan rapi.
pub fn hapus_pidfile(pid: u32) {
    let _ = std::fs::remove_file(folder_pidfile().join(format!("{pid}.pid")));
}

/// Urai isi pidfile: (pid, pgid, lahir).
fn urai_pidfile(isi: &str) -> Option<(u32, i32, u64)> {
    let mut b = isi.split_whitespace();
    let pid = b.next()?.parse().ok()?;
    let pg = b.next()?.parse().ok()?;
    let lahir = b.next()?.parse().ok()?;
    Some((pid, pg, lahir))
}

/// Dipanggil saat daemon mulai: matikan proses yang tercatat di pidfile dan
/// masih hidup dengan waktu lahir yang SAMA (bukan PID daur ulang), lalu
/// hapus semua pidfile. Grup diberi SIGTERM lalu SIGKILL. Mengembalikan PID
/// yang dimatikan.
pub fn bersihkan_sisa() -> Vec<u32> {
    let Ok(daftar) = std::fs::read_dir(folder_pidfile()) else { return Vec::new() };
    let sendiri = std::process::id();
    let mut grup = Vec::new();
    let mut tunggal = Vec::new();
    let mut dimatikan = Vec::new();
    for e in daftar.flatten() {
        let jalur = e.path();
        if jalur.extension().and_then(|x| x.to_str()) != Some("pid") {
            continue;
        }
        let isi = std::fs::read_to_string(&jalur).unwrap_or_default();
        let _ = std::fs::remove_file(&jalur);
        let Some((pid, pg, lahir)) = urai_pidfile(&isi) else { continue };
        // Waktu lahir 0 = tak terbaca saat dicatat: tanpa bukti identitas,
        // proses itu tidak disentuh.
        if pid == sendiri || lahir == 0 || !masih_hidup(pid) || waktu_lahir(pid) != Some(lahir) {
            continue;
        }
        dimatikan.push(pid);
        if pg == pid as i32 {
            grup.push((pg, Some(lahir)));
        } else {
            tunggal.push(pid);
        }
    }
    matikan_grup(&grup);
    for p in tunggal {
        bunuh_pohon(p);
    }
    dimatikan
}

#[cfg(test)]
mod uji {
    use super::*;
    use std::process::Stdio;

    fn tunggu(syarat: impl Fn() -> bool, ms: u64) -> bool {
        let mulai = Instant::now();
        while mulai.elapsed() < Duration::from_millis(ms) {
            if syarat() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        syarat()
    }

    /// sh yang memunculkan cucu sleep yang hidup lama.
    fn sh_dengan_cucu() -> Command {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "sleep 60 & wait"]).stdout(Stdio::null()).stderr(Stdio::null()).stdin(Stdio::null());
        c
    }

    #[test]
    fn spawn_terikat_sebelum_jalan() {
        let job = Job::baru().expect("job");
        let mut anak = job.spawn(&mut sh_dengan_cucu(), 0).unwrap();
        assert!(job.berisi(&anak));
        assert!(tunggu(|| !keturunan(anak.id()).is_empty(), 5000));
        // Cucu lahir di grup anak.
        let cucu = keturunan(anak.id());
        let pg = unsafe { libc::getpgid(cucu[0] as i32) };
        assert_eq!(pg, anak.id() as i32);
        drop(job);
        let _ = anak.wait();
    }

    #[test]
    fn menutup_job_mematikan_anak_dan_cucu() {
        let job = Job::baru().expect("job");
        let mut anak = job.spawn(&mut sh_dengan_cucu(), 0).unwrap();
        assert!(tunggu(|| !keturunan(anak.id()).is_empty(), 5000));
        let cucu = keturunan(anak.id());
        assert!(cucu.iter().all(|p| masih_hidup(*p)));
        drop(job);
        assert!(tunggu(|| !masih_hidup(anak.id()), 5000), "anak masih hidup sesudah job ditutup");
        assert!(tunggu(|| cucu.iter().all(|p| !masih_hidup(*p)), 5000), "cucu masih hidup sesudah job ditutup");
        let _ = anak.wait();
    }

    #[test]
    fn dua_job_tidak_saling_mematikan() {
        let a = Job::baru().expect("job a");
        let b = Job::baru().expect("job b");
        let mut pa = a.spawn(&mut sh_dengan_cucu(), 0).unwrap();
        let mut pb = b.spawn(&mut sh_dengan_cucu(), 0).unwrap();
        assert!(!a.berisi(&pb) && !b.berisi(&pa));
        drop(a);
        assert!(tunggu(|| !masih_hidup(pa.id()), 5000));
        assert!(masih_hidup(pb.id()), "job lain ikut mematikan proses yang bukan miliknya");
        drop(b);
        assert!(tunggu(|| !masih_hidup(pb.id()), 5000));
        let _ = pa.wait();
        let _ = pb.wait();
    }

    #[test]
    fn spawn_tetap_jalan_tanpa_job() {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "exit 7"]).stdin(Stdio::null());
        let mut anak = spawn_ke(None, &mut c, 0).unwrap();
        assert_eq!(anak.wait().unwrap().code(), Some(7));
    }

    #[test]
    fn bunuh_pohon_mematikan_anak_dan_cucu() {
        let mut anak = spawn_ke(None, &mut sh_dengan_cucu(), 0).unwrap();
        assert!(tunggu(|| !keturunan(anak.id()).is_empty(), 5000));
        let cucu = keturunan(anak.id());
        bunuh_pohon(anak.id());
        assert!(tunggu(|| !masih_hidup(anak.id()), 5000), "akar masih hidup");
        assert!(tunggu(|| cucu.iter().all(|p| !masih_hidup(*p)), 5000), "cucu masih hidup");
        let _ = anak.wait();
    }

    #[test]
    fn bunuh_pohon_pid_mati_tidak_panik() {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "exit 0"]).stdin(Stdio::null());
        let mut anak = spawn_ke(None, &mut c, 0).unwrap();
        let pid = anak.id();
        let _ = anak.wait();
        bunuh_pohon(pid);
    }

    #[test]
    fn job_daemon_satu_dan_mengikat() {
        let j1 = job().expect("job daemon") as *const Job;
        let j2 = job().unwrap() as *const Job;
        assert_eq!(j1, j2);
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "exit 0"]).stdin(Stdio::null());
        let mut anak = spawn_terikat(&mut c, 0).unwrap();
        let _ = anak.wait();
        assert!(!masih_hidup(anak.id()));
    }

    #[test]
    fn proses_diri_hidup_dan_punya_waktu_lahir() {
        let diri = std::process::id();
        assert!(masih_hidup(diri));
        assert!(waktu_lahir(diri).is_some_and(|t| t > 0));
        assert!(!masih_hidup(0));
    }

    #[test]
    fn pidfile_membersihkan_sisa_dan_mengabaikan_yang_basi() {
        let (_g, d) = crate::paths::sandbox_uji("pidfile");
        // Folder pidfile khusus utas ini (lihat FOLDER_PIDFILE_UJI).
        // BUKAN <akar>/tmp/proses: akar global saat ini sandbox ini, jadi uji
        // lain yang mencatat pidfile juga menulis ke sana.
        FOLDER_PIDFILE_UJI.with(|f| *f.borrow_mut() = Some(d.join("pidfile-uji")));
        let mut anak = spawn_ke(None, &mut sh_dengan_cucu(), 0).unwrap();
        assert!(tunggu(|| !keturunan(anak.id()).is_empty(), 5000));
        let cucu = keturunan(anak.id());
        let f = catat_pidfile(anak.id()).unwrap();
        assert!(f.starts_with(&d));
        // Pidfile basi (waktu lahir tidak cocok) tidak boleh membunuh apa pun.
        let diri = std::process::id();
        std::fs::write(folder_pidfile().join("basi.pid"), format!("{diri} {diri} 1\n")).unwrap();
        let mati = bersihkan_sisa();
        assert_eq!(mati, vec![anak.id()]);
        assert!(tunggu(|| !masih_hidup(anak.id()), 5000));
        assert!(tunggu(|| cucu.iter().all(|p| !masih_hidup(*p)), 5000));
        assert_eq!(std::fs::read_dir(folder_pidfile()).unwrap().count(), 0);
        let _ = anak.wait();
    }

    #[test]
    fn lepas_membuang_grup() {
        let job = Job::baru().expect("job");
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "exit 0"]).stdin(Stdio::null());
        let mut anak = job.spawn(&mut c, 0).unwrap();
        assert!(job.berisi(&anak));
        let _ = anak.wait();
        job.lepas(anak.id());
        assert!(job.grup.lock().unwrap().is_empty());
    }

    #[test]
    fn grup_basi_tidak_ditembak() {
        // Pemimpin grup yang hidup tetapi waktu lahirnya tidak cocok dengan
        // catatan = pgid daur ulang milik aplikasi lain: tidak disentuh.
        let mut anak = spawn_ke(None, &mut sh_dengan_cucu(), 0).unwrap();
        let pg = anak.id() as i32;
        let lahir = waktu_lahir(anak.id()).expect("waktu lahir");
        let job = Job::baru().expect("job");
        job.grup.lock().unwrap().push((pg, Some(lahir + 1)));
        job.tutup();
        assert!(masih_hidup(anak.id()), "grup dengan waktu lahir berbeda ikut dimatikan");
        // Catatan yang cocok tetap mematikannya.
        job.grup.lock().unwrap().push((pg, Some(lahir)));
        job.tutup();
        assert!(tunggu(|| !masih_hidup(anak.id()), 5000));
        let _ = anak.wait();
        // Grup yang sudah kosong dibuang saat mengikat berikutnya.
        job.grup.lock().unwrap().push((pg, Some(lahir)));
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "exit 0"]).stdin(Stdio::null());
        let mut lain = job.spawn(&mut c, 0).unwrap();
        assert!(!job.grup.lock().unwrap().iter().any(|(g, _)| *g == pg));
        let _ = lain.wait();
    }

    #[test]
    fn urai_pidfile_menolak_isi_rusak() {
        assert_eq!(urai_pidfile("12 12 345\n"), Some((12, 12, 345)));
        assert_eq!(urai_pidfile("ngawur"), None);
        assert_eq!(urai_pidfile(""), None);
    }
}

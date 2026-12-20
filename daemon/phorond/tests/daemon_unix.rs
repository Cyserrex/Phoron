//! Uji integrasi macOS: menjalankan phorond sungguhan dengan nama uji lalu
//! berbicara dengannya lewat Unix domain socket. Padanan `tests/daemon.rs`
//! Windows: SIGTERM menggantikan event `Phoron.KeluarSekarang`, berkas kunci
//! dan izin socket menggantikan pemeriksaan mutex dan SDDL.
//!
//! Akar uji sengaja di `/tmp/phd-...`, bukan `std::env::temp_dir()`: $TMPDIR
//! macOS (`/var/folders/.../T/`) membuat jalur socket melewati batas sun_path
//! 104 byte.
#![cfg(unix)]

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

const PROTOKOL: u32 = 2;
const BATAS_PAMIT: Duration = Duration::from_secs(15);
/// Kunci teks galat dari daemon (salinan konstanta di phorond).
const PESAN_DITUTUP: &str = "Phoron sedang ditutup.";

fn akhiran(uji: &str) -> String {
    format!("-u{}-{}", std::process::id(), uji)
}

fn akar_baru() -> PathBuf {
    static NOMOR: AtomicU32 = AtomicU32::new(0);
    let n = NOMOR.fetch_add(1, Ordering::SeqCst);
    let akar = PathBuf::from(format!("/tmp/phd-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&akar);
    std::fs::create_dir_all(&akar).unwrap();
    akar
}

fn soket_bawaan(akar: &Path, akhiran: &str) -> PathBuf {
    akar.join("tmp").join(format!("phorond{akhiran}.sock"))
}

struct Daemon {
    anak: Child,
    akar: PathBuf,
    soket: PathBuf,
    /// Akar milik daemon lain (instans kedua): jangan dihapus saat Drop.
    pinjam: bool,
}

impl Daemon {
    fn mulai(akhiran: &str) -> Daemon {
        Daemon::mulai_di(akar_baru(), akhiran, &[], &[], false)
    }

    /// Daemon dengan PelaksanaUji (lihat pelaksana.rs) dan env tambahan.
    fn mulai_uji(akhiran: &str, env: &[(&str, &str)], arg: &[&str]) -> Daemon {
        let mut semua = vec![("PHORON_UJI_PELAKSANA", "1")];
        semua.extend_from_slice(env);
        Daemon::mulai_di(akar_baru(), akhiran, &semua, arg, false)
    }

    fn mulai_di(akar: PathBuf, akhiran: &str, env: &[(&str, &str)], arg: &[&str], pinjam: bool) -> Daemon {
        let mut c = Command::new(env!("CARGO_BIN_EXE_phorond"));
        c.args(["--baki", "--akar"])
            .arg(&akar)
            .args(["--pipe-uji", akhiran])
            .env_remove("PHORON_PIPE")
            .env_remove("PHORON_NAMA_UJI")
            .env_remove("PHORON_HOME");
        c.args(arg);
        let mut soket = soket_bawaan(&akar, akhiran);
        if let Some(i) = arg.iter().position(|a| *a == "--pipe") {
            soket = PathBuf::from(arg[i + 1]);
        }
        for (k, v) in env {
            c.env(k, v);
        }
        let anak = c.spawn().expect("phorond tidak bisa dijalankan");
        Daemon { anak, akar, soket, pinjam }
    }

    fn pid(&self) -> i32 {
        self.anak.id() as i32
    }

    fn sinyal(&self, s: i32) {
        // SAFETY: mengirim sinyal ke anak sendiri.
        unsafe { libc::kill(self.pid(), s) };
    }

    fn ada(&self, berkas: &str) -> bool {
        self.akar.join(berkas).is_file()
    }

    fn tunggu_berkas(&self, berkas: &str, batas: Duration) -> Option<String> {
        let sampai = Instant::now() + batas;
        while Instant::now() < sampai {
            if let Ok(s) = std::fs::read_to_string(self.akar.join(berkas)) {
                return Some(s);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }

    fn tunggu_keluar(&mut self, batas: Duration) -> Option<i32> {
        let sampai = Instant::now() + batas;
        while Instant::now() < sampai {
            if let Some(s) = self.anak.try_wait().unwrap() {
                return Some(s.code().unwrap_or(-1));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        // Keluar rapi dulu lewat SIGTERM; baru dibunuh bila tidak berhenti.
        if self.anak.try_wait().ok().flatten().is_none() {
            self.sinyal(libc::SIGTERM);
            let _ = self.tunggu_keluar(Duration::from_secs(5));
        }
        let _ = self.anak.kill();
        let _ = self.anak.wait();
        if !self.pinjam {
            let _ = std::fs::remove_dir_all(&self.akar);
        }
    }
}

struct Klien {
    s: UnixStream,
    tampung: Vec<u8>,
    putus: bool,
    id: u64,
}

impl Klien {
    fn sambung(d: &Daemon) -> Klien {
        Klien::sambung_ke(&d.soket)
    }

    fn sambung_ke(jalur: &Path) -> Klien {
        let sampai = Instant::now() + Duration::from_secs(10);
        loop {
            match UnixStream::connect(jalur) {
                Ok(s) => return Klien { s, tampung: Vec::new(), putus: false, id: 0 },
                Err(e) => {
                    if Instant::now() > sampai {
                        panic!("socket {} tidak bisa disambung: {e}", jalur.display());
                    }
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
        }
    }

    fn kirim_mentah(&mut self, s: &str) {
        self.s.write_all(s.as_bytes()).unwrap();
    }

    fn kirim(&mut self, perintah: &str, data: Option<Value>) -> u64 {
        self.id += 1;
        let mut v = json!({"id": self.id, "perintah": perintah});
        if let Some(d) = data {
            v["data"] = d;
        }
        self.kirim_mentah(&format!("{v}\n"));
        self.id
    }

    /// Baca sekali, menunggu paling lama `batas`.
    fn isap(&mut self, batas: Duration) {
        if self.putus {
            return;
        }
        let batas = batas.max(Duration::from_millis(1));
        // macOS menjawab EINVAL untuk setsockopt pada soket yang sisi
        // lawannya sudah menutup. Sisa data (mis. "pamit") masih harus
        // dibaca: read() pada soket begitu tidak menunggu - ia memberi sisa
        // data, lalu 0 (putus).
        let _ = self.s.set_read_timeout(Some(batas));
        let mut buf = [0u8; 64 * 1024];
        match self.s.read(&mut buf) {
            Ok(0) => self.putus = true,
            Ok(n) => self.tampung.extend_from_slice(&buf[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => self.putus = true,
        }
    }

    fn baris(&mut self, batas: Duration) -> Option<String> {
        let sampai = Instant::now() + batas;
        loop {
            if let Some(pos) = self.tampung.iter().position(|b| *b == b'\n') {
                let b: Vec<u8> = self.tampung.drain(..=pos).collect();
                return Some(String::from_utf8(b).unwrap().trim_end().to_string());
            }
            if self.putus {
                return None;
            }
            let sisa = sampai.saturating_duration_since(Instant::now());
            if sisa.is_zero() {
                // Satu kali baca singkat untuk batas 0 (hanya yang sudah ada).
                self.isap(Duration::from_millis(1));
                if !self.tampung.contains(&b'\n') {
                    return None;
                }
                continue;
            }
            self.isap(sisa);
        }
    }

    fn pesan(&mut self, batas: Duration) -> Option<Value> {
        self.baris(batas).map(|b| serde_json::from_str(&b).unwrap())
    }

    fn jawaban(&mut self, id: u64, kabar: &mut Vec<Value>) -> Value {
        loop {
            let v = self.pesan(Duration::from_secs(10)).unwrap_or_else(|| panic!("jawaban {id} tidak datang"));
            if v.get("id").and_then(Value::as_u64) == Some(id) {
                return v;
            }
            kabar.push(v);
        }
    }

    fn halo(&mut self) {
        let j = self.coba_halo();
        assert_eq!(j["status"], "ok", "{j}");
        assert_eq!(j["hasil"]["protokol"], PROTOKOL);
    }

    fn coba_halo(&mut self) -> Value {
        let id = self.kirim("halo", Some(json!({"versi_ui": "uji", "protokol": PROTOKOL})));
        self.jawaban(id, &mut Vec::new())
    }

    /// Tunggu sampai daemon menutup sambungan.
    fn tunggu_putus(&mut self, batas: Duration) -> bool {
        let sampai = Instant::now() + batas;
        while Instant::now() < sampai {
            self.isap(Duration::from_millis(50));
            self.tampung.clear();
            if self.putus {
                return true;
            }
        }
        false
    }
}

fn catat(teks: &str) -> Value {
    json!({"pesan": {"kunci": teks}})
}

fn galat_gagal(j: &Value) -> String {
    assert_eq!(j["status"], "galat", "{j}");
    assert_eq!(j["galat"]["jenis"], "gagal", "{j}");
    j["galat"]["pesan"]["kunci"].as_str().unwrap_or("").to_string()
}

fn uid() -> u32 {
    // SAFETY: tanpa argumen.
    unsafe { libc::geteuid() }
}

#[test]
fn halo_keadaan_dan_kabar_ke_semua_klien() {
    let ak = akhiran("kabar");
    let d = Daemon::mulai(&ak);
    let mut a = Klien::sambung(&d);
    let mut b = Klien::sambung(&d);
    let h = a.coba_halo();
    assert_eq!(h["status"], "ok", "{h}");
    assert_eq!(h["hasil"]["akar"], d.akar.to_string_lossy().as_ref(), "{h}");
    b.halo();

    let id = a.kirim("keadaan", None);
    let j = a.jawaban(id, &mut Vec::new());
    assert_eq!(j["status"], "ok");
    assert_eq!(j["hasil"]["status"]["web"], "Berhenti");
    assert_eq!(j["hasil"]["admin"], false);

    let id = a.kirim("nyalakan_web", None);
    let j = a.jawaban(id, &mut Vec::new());
    assert_eq!(j["galat"]["jenis"], "belum_ada");
    assert_eq!(j["galat"]["perintah"], "nyalakan_web");

    // Klien yang pergi tanpa kata tidak boleh mengganggu siaran (dan tidak
    // boleh membuat daemon mati karena SIGPIPE).
    let mut c = Klien::sambung(&d);
    c.halo();
    drop(c);

    let id = a.kirim("catat", Some(catat("uji siaran")));
    let mut kabar_a = Vec::new();
    let j = a.jawaban(id, &mut kabar_a);
    assert_eq!(j["status"], "ok");
    let ka = if kabar_a.is_empty() { a.pesan(Duration::from_secs(5)).unwrap() } else { kabar_a.remove(0) };
    let kb = b.pesan(Duration::from_secs(5)).expect("klien B tidak menerima kabar");
    assert_eq!(ka["kabar"], "log");
    assert_eq!(ka["data"]["pesan"]["kunci"], "uji siaran");
    assert_eq!(ka, kb, "dua klien harus menerima kabar yang sama persis");
}

#[test]
fn halo_wajib_dan_protokol_beda_ditolak() {
    let ak = akhiran("halo");
    let d = Daemon::mulai(&ak);

    let mut a = Klien::sambung(&d);
    let id = a.kirim("halo", Some(json!({"versi_ui": "lama", "protokol": 1})));
    let j = a.jawaban(id, &mut Vec::new());
    assert_eq!(j["galat"]["jenis"], "protokol_beda");
    assert_eq!(j["galat"]["daemon"], PROTOKOL);
    assert_eq!(j["galat"]["ui"], 1);
    assert!(a.tunggu_putus(Duration::from_secs(5)));

    let mut b = Klien::sambung(&d);
    let id = b.kirim("keadaan", None);
    let j = b.jawaban(id, &mut Vec::new());
    assert_eq!(j["status"], "galat");
    assert_eq!(j["galat"]["jenis"], "gagal");
    assert!(b.tunggu_putus(Duration::from_secs(5)));

    let mut c = Klien::sambung(&d);
    c.halo();
    c.kirim_mentah("{\"id\":41,\"perintah\":\"tidak_dikenal\"}\n");
    let j = c.jawaban(41, &mut Vec::new());
    assert_eq!(j["galat"]["jenis"], "tidak_terbaca");
    c.kirim_mentah("ngawur\n");
    let j = c.pesan(Duration::from_secs(5)).unwrap();
    assert_eq!(j["id"], 0);
    assert_eq!(j["galat"]["jenis"], "tidak_terbaca");
    let id = c.kirim("keadaan", None);
    assert_eq!(c.jawaban(id, &mut Vec::new())["status"], "ok");

    // macOS tidak punya restart sebagai administrator: gagal, bukan belum_ada.
    let id = c.kirim("mulai_ulang_admin", None);
    let kunci = galat_gagal(&c.jawaban(id, &mut Vec::new()));
    assert!(kunci.contains("macOS"), "{kunci}");
    let id = c.kirim("keadaan", None);
    assert_eq!(c.jawaban(id, &mut Vec::new())["status"], "ok", "daemon tetap melayani");
}

#[test]
fn klien_lambat_tidak_menahan_klien_lain() {
    let ak = akhiran("lambat");
    let d = Daemon::mulai(&ak);
    let mut a = Klien::sambung(&d);
    let mut b = Klien::sambung(&d);
    let mut lambat = Klien::sambung(&d);
    a.halo();
    b.halo();
    lambat.halo();

    let isi = "x".repeat(16 * 1024);
    let jumlah = 400;
    let mut diterima_b = 0;
    let mulai = Instant::now();
    for i in 0..jumlah {
        let id = a.kirim("catat", Some(catat(&format!("{i} {isi}"))));
        let mut lewat = Vec::new();
        a.jawaban(id, &mut lewat);
        while let Some(v) = b.pesan(Duration::from_millis(0)) {
            assert_eq!(v["kabar"], "log");
            diterima_b += 1;
        }
    }
    while diterima_b < jumlah {
        let v = b.pesan(Duration::from_secs(5)).expect("kabar untuk B terhenti");
        assert_eq!(v["kabar"], "log");
        diterima_b += 1;
    }
    assert!(mulai.elapsed() < Duration::from_secs(30), "siaran tertahan klien lambat: {:?}", mulai.elapsed());
    assert!(lambat.tunggu_putus(Duration::from_secs(10)), "klien lambat seharusnya diputus");

    let id = a.kirim("keadaan", None);
    assert_eq!(a.jawaban(id, &mut Vec::new())["status"], "ok");
}

#[test]
fn keluar_memamitkan_semua_klien_lalu_proses_berakhir() {
    let ak = akhiran("keluar");
    let mut d = Daemon::mulai_uji(&ak, &[], &[]);
    let mut a = Klien::sambung(&d);
    let mut b = Klien::sambung(&d);
    a.halo();
    b.halo();

    let id = a.kirim("keluar", None);
    let mut kabar = Vec::new();
    let j = a.jawaban(id, &mut kabar);
    assert_eq!(j["status"], "ok");
    assert!(kabar.is_empty(), "jawaban keluar harus datang sebelum pamit");
    let keluar = d.tunggu_keluar(Duration::from_secs(10));
    // Proses sudah berakhir pun, sisa data di socket tetap bisa dibaca klien.
    assert_eq!(a.pesan(BATAS_PAMIT).expect("pamit tidak datang")["kabar"], "pamit");
    assert_eq!(b.pesan(BATAS_PAMIT).expect("pamit tidak datang")["kabar"], "pamit");
    assert_eq!(keluar, Some(0), "phorond tidak berhenti");
    assert!(d.ada("sebelum_keluar.txt"), "sebelum_keluar tidak dipanggil");
    assert!(!d.soket.exists(), "socket harus dihapus saat keluar rapi");
}

#[test]
fn sigterm_dan_sigint_keluar_rapi() {
    for (nama, sinyal) in [("term", libc::SIGTERM), ("int", libc::SIGINT)] {
        let ak = akhiran(nama);
        let mut d = Daemon::mulai_uji(&ak, &[], &[]);
        let mut a = Klien::sambung(&d);
        a.halo();
        let mulai = Instant::now();
        d.sinyal(sinyal);
        assert_eq!(a.pesan(BATAS_PAMIT).expect("pamit tidak datang")["kabar"], "pamit", "{nama}");
        assert_eq!(d.tunggu_keluar(Duration::from_secs(10)), Some(0), "{nama}");
        eprintln!("{nama} -> proses berakhir: {:?}", mulai.elapsed());
        assert!(d.ada("sebelum_keluar.txt"), "{nama}: sebelum_keluar tidak dipanggil");
        assert!(!d.soket.exists(), "{nama}: socket tidak dihapus");
    }
}

#[test]
fn sigterm_sebelum_utas_utama_siap_tetap_rapi() {
    // Sinyal yang datang selagi Engine masih dimuat diingat di self-pipe.
    let ak = akhiran("dini");
    let mut d = Daemon::mulai_uji(&ak, &[], &[]);
    let kunci = d.akar.join("tmp").join(format!("phorond{ak}.lock"));
    let sampai = Instant::now() + Duration::from_secs(10);
    while !kunci.exists() && Instant::now() < sampai {
        std::thread::sleep(Duration::from_millis(5));
    }
    d.sinyal(libc::SIGTERM);
    assert_eq!(d.tunggu_keluar(Duration::from_secs(10)), Some(0));
}

#[test]
fn instans_kedua_ditolak_dan_socket_0600() {
    let ak = akhiran("tunggal");
    let d = Daemon::mulai(&ak);
    let mut a = Klien::sambung(&d);
    a.halo();

    // Izin dan pemilik socket.
    let m = std::fs::symlink_metadata(&d.soket).unwrap();
    assert!(m.file_type().is_socket());
    assert_eq!(m.permissions().mode() & 0o777, 0o600, "socket harus 0600");
    assert_eq!(m.uid(), uid());
    // Berkas kunci berisi PID pemegang.
    let kunci = d.akar.join("tmp").join(format!("phorond{ak}.lock"));
    assert_eq!(std::fs::read_to_string(&kunci).unwrap().trim(), d.pid().to_string());

    // Daemon kedua di akar dan akhiran yang sama: langsung keluar (0) dan
    // tidak menghapus socket milik yang pertama.
    let mut kedua = Daemon::mulai_di(d.akar.clone(), &ak, &[], &[], true);
    assert_eq!(kedua.tunggu_keluar(Duration::from_secs(10)), Some(0));
    assert!(d.soket.exists(), "socket daemon pertama terhapus");
    let id = a.kirim("keadaan", None);
    assert_eq!(a.jawaban(id, &mut Vec::new())["status"], "ok");
    let mut b = Klien::sambung(&d);
    b.halo();
}

#[test]
fn socket_basi_diganti() {
    let ak = akhiran("basi");
    let akar = akar_baru();
    let jalur = soket_bawaan(&akar, &ak);
    std::fs::create_dir_all(jalur.parent().unwrap()).unwrap();
    // Sisa daemon yang mati paksa: berkas socket tanpa pendengar.
    drop(std::os::unix::net::UnixListener::bind(&jalur).unwrap());
    assert!(UnixStream::connect(&jalur).is_err());
    let d = Daemon::mulai_di(akar, &ak, &[], &[], false);
    let mut a = Klien::sambung(&d);
    a.halo();
}

#[test]
fn socket_dari_argumen_pipe() {
    let ak = akhiran("pipe");
    let jalur = format!("/tmp/phd-{}-lain.sock", std::process::id());
    let _ = std::fs::remove_file(&jalur);
    let d = Daemon::mulai_di(akar_baru(), &ak, &[], &["--pipe", &jalur], false);
    let mut a = Klien::sambung(&d);
    a.halo();
    assert!(Path::new(&format!("/tmp/phd-{}-lain.lock", std::process::id())).exists(), "kunci di samping socket");
    drop(a);
    drop(d);
    let _ = std::fs::remove_file(format!("/tmp/phd-{}-lain.lock", std::process::id()));
}

#[test]
fn panik_satu_perintah_jadi_galat_dan_daemon_tetap_hidup() {
    let ak = akhiran("panik");
    let d = Daemon::mulai_uji(&ak, &[], &[]);
    let mut a = Klien::sambung(&d);
    a.halo();

    let id = a.kirim("catat", Some(catat("uji:panik")));
    let j = a.jawaban(id, &mut Vec::new());
    let kunci = galat_gagal(&j);
    assert!(kunci.contains("galat tak terduga"), "{j}");
    assert_eq!(j["galat"]["pesan"]["args"][0], "catat");

    let id = a.kirim("keadaan", None);
    assert_eq!(a.jawaban(id, &mut Vec::new())["status"], "ok");
    let mut b = Klien::sambung(&d);
    b.halo();

    let logs = d.akar.join("logs");
    let crash: Vec<_> = std::fs::read_dir(&logs)
        .map(|r| r.filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().starts_with("crash-phorond-")).collect())
        .unwrap_or_default();
    assert!(!crash.is_empty(), "berkas crash tidak ditulis di {}", logs.display());
    let isi = std::fs::read_to_string(crash[0].path()).unwrap();
    assert!(isi.contains("panik uji di tangani"), "{isi}");
}

#[test]
fn panik_di_utas_utama_tetap_keluar_rapi() {
    let ak = akhiran("panikutama");
    let mut d = Daemon::mulai_uji(&ak, &[], &[]);
    let mut a = Klien::sambung(&d);
    a.halo();
    let id = a.kirim("catat", Some(catat("uji:panik-utama")));
    let mut kabar = Vec::new();
    assert_eq!(a.jawaban(id, &mut kabar)["status"], "ok");
    let pamit = kabar.into_iter().chain(std::iter::from_fn(|| a.pesan(BATAS_PAMIT))).find(|v| v["kabar"] == "pamit");
    let pamit = pamit.expect("pamit tidak datang sesudah panik utas utama");
    assert_eq!(pamit["data"], "panik", "UI tidak diberi tahu alasannya: {pamit}");
    assert_eq!(d.tunggu_keluar(Duration::from_secs(10)), Some(101));
    assert!(d.ada("sebelum_keluar.txt"), "sebelum_keluar tidak dipanggil");
}

#[test]
fn gerbang_keluar_menolak_perintah_dan_sambungan_baru() {
    let ak = akhiran("gerbang");
    let mut d = Daemon::mulai_uji(&ak, &[("PHORON_UJI_TAHAN_KELUAR", "2000")], &[]);
    let mut a = Klien::sambung(&d);
    let mut b = Klien::sambung(&d);
    a.halo();
    b.halo();

    let id = a.kirim("keluar", None);
    assert_eq!(a.jawaban(id, &mut Vec::new())["status"], "ok");

    let id = b.kirim("nyalakan_web", None);
    assert_eq!(galat_gagal(&b.jawaban(id, &mut Vec::new())), PESAN_DITUTUP);

    let mut c = Klien::sambung(&d);
    assert_eq!(galat_gagal(&c.coba_halo()), PESAN_DITUTUP);
    assert!(c.tunggu_putus(Duration::from_secs(5)), "klien baru seharusnya diputus");

    assert_eq!(a.pesan(BATAS_PAMIT).expect("pamit tidak datang")["kabar"], "pamit");
    assert_eq!(b.pesan(BATAS_PAMIT).expect("pamit tidak datang")["kabar"], "pamit");
    assert_eq!(d.tunggu_keluar(Duration::from_secs(10)), Some(0));
    assert!(d.ada("sebelum_keluar.txt"));
}

#[test]
fn klien_tanpa_halo_diputus_sesudah_10_detik() {
    let ak = akhiran("diam");
    let d = Daemon::mulai(&ak);
    let mulai = Instant::now();
    let mut a = Klien::sambung(&d);
    let mut b = Klien::sambung(&d);
    b.halo();
    assert!(a.tunggu_putus(Duration::from_secs(20)), "klien diam tidak diputus");
    let lama = mulai.elapsed();
    assert!(lama >= Duration::from_secs(9), "diputus terlalu cepat: {lama:?}");
    let id = b.kirim("keadaan", None);
    assert_eq!(b.jawaban(id, &mut Vec::new())["status"], "ok");
}

#[test]
fn tunggu_pid_lalu_nyalakan_awal() {
    let ak = akhiran("tunggupid");
    // Proses "daemon lama" tiruan: hidup sekitar 2 detik.
    let mut lama = Command::new("/bin/sleep").arg("2").spawn().unwrap();
    let pid = lama.id().to_string();
    // Dituai di utas lain: zombie dianggap mati oleh daemon, tapi tanpa
    // wait() prosesnya tetap tercatat sampai uji berakhir.
    let penuai = std::thread::spawn(move || {
        let _ = lama.wait();
    });
    let mulai = Instant::now();
    let d = Daemon::mulai_uji(&ak, &[], &["--tunggu-pid", &pid, "--nyalakan", "web|db"]);
    let mut a = Klien::sambung(&d);
    let siap = mulai.elapsed();
    assert!(siap >= Duration::from_millis(1500), "socket siap sebelum proses lama berakhir: {siap:?}");
    a.halo();
    assert_eq!(d.tunggu_berkas("nyalakan_awal.txt", Duration::from_secs(10)).as_deref(), Some("web|db"));
    let _ = penuai.join();
}

#[test]
fn sinkron_hosts_tanpa_root_keluar_dengan_kode_tidak_berhak() {
    if uid() == 0 {
        // Sebagai root, pembantu ini SUNGGUH menulis /etc/hosts.
        eprintln!("dilewati: uji berjalan sebagai root");
        return;
    }
    let akar = akar_baru();
    let mut anak = Command::new(env!("CARGO_BIN_EXE_phorond")).arg("--sinkron-hosts").arg(&akar).spawn().unwrap();
    let sampai = Instant::now() + Duration::from_secs(10);
    let kode = loop {
        if let Some(s) = anak.try_wait().unwrap() {
            break s.code();
        }
        assert!(Instant::now() < sampai, "--sinkron-hosts tidak berakhir");
        std::thread::sleep(Duration::from_millis(20));
    };
    let _ = std::fs::remove_dir_all(&akar);
    assert_eq!(kode, Some(phoron_inti::hosts::KELUAR_TIDAK_BERHAK));
}

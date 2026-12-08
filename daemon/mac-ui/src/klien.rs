//! Klien socket daemon (Unix domain socket, protokol v2 JSON per baris).
//!
//! Sama dengan klien prototipe: DUA jenis sambungan.
//! - `minta`: sambungan pendek per perintah (halo, perintah, tunggu jawaban,
//!   tutup). Kabar yang tiba di sambungan ini dibuang.
//! - `dengar`: satu sambungan panjang yang sesudah halo hanya MEMBACA kabar.
//!
//! Di Unix baca dan tulis bersamaan pada satu socket sebenarnya aman, tetapi
//! pembagian ini membuat jalur jawaban dan jalur kabar tidak saling menunggu
//! (perintah lama seperti `nyalakan_semua` tidak menahan kabar status).
//!
//! Alamat: `phoron_inti::protokol::alamat_daemon(None)` (env `PHORON_PIPE`
//! atau `<akar>/tmp/phorond.sock`). Bila tidak ada yang mendengarkan, UI
//! melahirkan `phorond` saudara (folder exe yang sama; cadangan PATH) dengan
//! `--akar <akar>`, terlepas dari sesi UI (`setsid`), lalu menunggu socketnya.

use phoron_inti::paths;
use phoron_inti::protokol::{
    self, DariDaemon, Galat, HasilHalo, IsiJawaban, Kabar, Perintah, Permintaan, Pesan, VERSI_PROTOKOL,
};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Batas tunggu satu jawaban. Perintah terlama (`nyalakan_semua`, `keluar`
/// yang mematikan MySQL dengan rapi) selesai jauh di bawah ini; tanpa batas,
/// daemon yang macet mengunci tombol UI selamanya.
const BATAS_JAWABAN: Duration = Duration::from_secs(180);

/// Lama menunggu socket daemon yang baru dilahirkan (sama dengan UI WPF).
const TUNGGU_LAHIR: Duration = Duration::from_secs(10);

/// Jangan melahirkan daemon lebih sering dari ini: phorond yang langsung
/// gagal tidak boleh dilahirkan ulang tiap putaran sambung ulang.
const JEDA_LAHIR: Duration = Duration::from_secs(15);

static LAHIR_TERAKHIR: Mutex<Option<Instant>> = Mutex::new(None);

struct Sambungan {
    baca: BufReader<UnixStream>,
    tulis: UnixStream,
    id: u64,
}

impl Sambungan {
    fn sambung() -> std::io::Result<Sambungan> {
        let s = UnixStream::connect(protokol::alamat_daemon(None))?;
        let tulis = s.try_clone()?;
        Ok(Sambungan { baca: BufReader::new(s), tulis, id: 0 })
    }

    /// Sambung; bila belum ada daemon, lahirkan lalu tunggu socketnya.
    fn buka() -> Result<Sambungan, String> {
        match Self::sambung() {
            Ok(s) => return Ok(s),
            Err(e) if !perlu_lahirkan(&e) => {
                return Err(format!("Gagal menyambung ke {}: {e}", protokol::alamat_daemon(None).display()))
            }
            Err(_) => {}
        }
        lahirkan_daemon()?;
        let mulai = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(150));
            match Self::sambung() {
                Ok(s) => return Ok(s),
                Err(e) if mulai.elapsed() >= TUNGGU_LAHIR => {
                    return Err(format!("phorond tidak menjawab dalam {} detik: {e}", TUNGGU_LAHIR.as_secs()))
                }
                Err(_) => {}
            }
        }
    }

    fn kirim(&mut self, perintah: Perintah) -> Result<u64, String> {
        self.id += 1;
        let baris = protokol::baris(&Permintaan { id: self.id, perintah });
        self.tulis.write_all(baris.as_bytes()).map_err(|e| e.to_string())?;
        self.tulis.flush().map_err(|e| e.to_string())?;
        Ok(self.id)
    }

    fn baca_baris(&mut self) -> Result<DariDaemon, String> {
        let mut s = String::new();
        let n = self.baca.read_line(&mut s).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Daemon menutup sambungan".into());
        }
        protokol::urai::<DariDaemon>(&s).map_err(|g| galat_ke_teks(&g))
    }

    /// Kirim lalu tunggu jawaban ber-id sama; kabar di tengah jalan dibuang.
    fn tanya(&mut self, perintah: Perintah) -> Result<Hasil, String> {
        let _ = self.baca.get_ref().set_read_timeout(Some(BATAS_JAWABAN));
        let id = self.kirim(perintah)?;
        loop {
            if let DariDaemon::Jawaban(j) = self.baca_baris()? {
                if j.id != id {
                    continue;
                }
                return match j.isi {
                    IsiJawaban::Ok { hasil, peringatan } => Ok(Hasil { nilai: hasil, peringatan }),
                    IsiJawaban::Galat { galat } => Err(galat_ke_teks(&galat)),
                };
            }
        }
    }

    fn halo(&mut self) -> Result<HasilHalo, String> {
        let h = self.tanya(Perintah::Halo { versi_ui: phoron_inti::VERSI.to_string(), protokol: VERSI_PROTOKOL })?;
        serde_json::from_value(h.nilai).map_err(|e| e.to_string())
    }
}

/// Socket tidak ada (daemon belum pernah jalan) atau basi (berkasnya ada,
/// tetapi tidak ada yang mendengarkan): keduanya berarti daemon harus
/// dilahirkan. Galat lain (izin ditolak, jalur terlalu panjang) tidak
/// diperbaiki dengan melahirkan daemon baru.
fn perlu_lahirkan(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::*;
    matches!(e.kind(), NotFound | ConnectionRefused)
}

/// Biner `phorond`: saudara exe ini (Phoron.app/Contents/MacOS), lalu PATH.
fn jalur_phorond() -> Option<PathBuf> {
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        let p = dir.join("phorond");
        if p.is_file() {
            return Some(p);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join("phorond")).find(|p| p.is_file())
}

/// Lahirkan `phorond --akar <akar>` terlepas dari UI: sesi baru (`setsid`),
/// stdin/stdout/stderr ke /dev/null, sehingga daemon tetap hidup saat UI
/// keluar atau Terminal yang menjalankan UI ditutup (SIGHUP ke grup UI).
fn lahirkan_daemon() -> Result<(), String> {
    {
        let mut t = LAHIR_TERAKHIR.lock().unwrap();
        // Baru saja dilahirkan (mis. oleh utas lain yang juga sedang
        // menyambung): cukup ikut menunggu socketnya.
        if t.is_some_and(|w| w.elapsed() < JEDA_LAHIR) {
            return Ok(());
        }
        *t = Some(Instant::now());
    }
    let exe = jalur_phorond()
        .ok_or_else(|| "phorond tidak ditemukan di folder Phoron.app maupun PATH. Pasang ulang Phoron.".to_string())?;
    let mut cmd = Command::new(&exe);
    cmd.arg("--akar").arg(paths::root()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: di antara fork dan exec hanya memanggil setsid(2), yang
    // async-signal-safe dan tidak mengalokasi.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut anak = cmd.spawn().map_err(|e| format!("Gagal menjalankan {}: {e}", exe.display()))?;
    // Anak langsung UI: tunggu di utas sendiri supaya tidak jadi zombie bila
    // daemon berhenti selagi UI masih hidup.
    std::thread::spawn(move || {
        let _ = anak.wait();
    });
    Ok(())
}

pub struct Hasil {
    pub nilai: serde_json::Value,
    pub peringatan: Vec<Pesan>,
}

/// Jabat tangan saja: untuk tahu versi dan folder akar daemon.
pub fn halo() -> Result<HasilHalo, String> {
    Sambungan::buka()?.halo()
}

/// Satu perintah di sambungan pendek.
pub fn minta(perintah: Perintah) -> Result<Hasil, String> {
    let mut s = Sambungan::buka()?;
    s.halo()?;
    s.tanya(perintah)
}

/// Kirim `keluar` hanya bila daemon memang hidup: menu "Keluar Phoron" tidak
/// boleh melahirkan daemon hanya untuk mematikannya lagi.
pub fn keluar_bila_hidup() -> Result<(), String> {
    let mut s = match Sambungan::sambung() {
        Ok(s) => s,
        Err(_) => return Ok(()),
    };
    s.halo()?;
    s.tanya(Perintah::Keluar).map(|_| ())
}

/// Dengarkan kabar sampai sambungan putus. Kembali dengan alasan putusnya;
/// pemanggil yang memutuskan kapan menyambung ulang.
pub fn dengar(mut terima: impl FnMut(Kabar)) -> String {
    let mut s = match Sambungan::buka() {
        Ok(s) => s,
        Err(e) => return e,
    };
    if let Err(e) = s.halo() {
        return e;
    }
    // Sesudah halo sambungan ini hanya menunggu kabar: tanpa batas waktu.
    let _ = s.baca.get_ref().set_read_timeout(None);
    loop {
        match s.baca_baris() {
            Ok(DariDaemon::Kabar(k)) => terima(k),
            Ok(DariDaemon::Jawaban(_)) => {}
            Err(e) => return e,
        }
    }
}

/// `Lang.T` versi Indonesia: kunci teks itu sendiri, {0}.. diganti argumen.
pub fn teks(p: &Pesan) -> String {
    let mut s = p.kunci.clone();
    for (i, a) in p.args.iter().enumerate() {
        s = s.replace(&format!("{{{i}}}"), a);
    }
    s
}

fn galat_ke_teks(g: &Galat) -> String {
    match g {
        Galat::BelumAda { perintah } => format!("Perintah {perintah} belum ada di daemon ini"),
        Galat::ProtokolBeda { daemon, ui } => {
            format!("Protokol daemon v{daemon}, UI v{ui}: Phoron perlu dipasang ulang")
        }
        Galat::TidakTerbaca { sebab } => format!("Baris tidak terbaca: {sebab}"),
        Galat::Gagal { pesan } | Galat::PerluAdmin { pesan } => teks(pesan),
    }
}

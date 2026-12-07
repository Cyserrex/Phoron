//! Klien pipe daemon untuk prototipe.
//!
//! Pegangan pipe sinkron di Windows menjalankan baca dan tulis satu per satu
//! (lihat PROTOKOL.md, catatan sisi C#). Daripada I/O overlapped, prototipe
//! memakai DUA jenis sambungan:
//! - `minta`: sambungan pendek per perintah (halo, perintah, tunggu jawaban,
//!   tutup). Tulis lalu baca berurutan, tidak pernah bersamaan.
//! - `dengar`: satu sambungan panjang yang sesudah halo hanya MEMBACA kabar.
//! Kabar yang tiba di sambungan pendek dibuang; yang dipakai hanya dari `dengar`.

use phoron_inti::protokol::{
    self, DariDaemon, Galat, HasilHalo, IsiJawaban, Kabar, Perintah, Permintaan, Pesan, NAMA_PIPE,
    VERSI_PROTOKOL,
};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::time::Duration;

const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PIPE_BUSY: i32 = 231;

/// `PHORON_PIPE` mengganti nama pipe, sama seperti UI WPF dan daemon uji.
fn nama_pipe() -> String {
    match std::env::var("PHORON_PIPE") {
        Ok(v) if !v.is_empty() => format!(r"\\.\pipe\{v}"),
        _ => NAMA_PIPE.to_string(),
    }
}

struct Sambungan {
    baca: BufReader<File>,
    tulis: File,
    id: u64,
}

impl Sambungan {
    fn buka() -> Result<Sambungan, String> {
        let nama = nama_pipe();
        for _ in 0..50 {
            match OpenOptions::new().read(true).write(true).open(&nama) {
                Ok(f) => {
                    let tulis = f.try_clone().map_err(|e| e.to_string())?;
                    return Ok(Sambungan { baca: BufReader::new(f), tulis, id: 0 });
                }
                // Semua instans pipe sedang dipakai: daemon membuat yang baru
                // sebentar lagi.
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) => {
                    return Err("phorond.exe tidak berjalan".into());
                }
                Err(e) => return Err(format!("Gagal membuka {nama}: {e}")),
            }
        }
        Err("Pipe daemon terus sibuk".into())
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
        let h = self.tanya(Perintah::Halo {
            versi_ui: phoron_inti::VERSI.to_string(),
            protokol: VERSI_PROTOKOL,
        })?;
        serde_json::from_value(h.nilai).map_err(|e| e.to_string())
    }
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
            format!("Protokol daemon v{daemon}, prototipe v{ui}: Phoron perlu dipasang ulang")
        }
        Galat::TidakTerbaca { sebab } => format!("Baris tidak terbaca: {sebab}"),
        Galat::Gagal { pesan } | Galat::PerluAdmin { pesan } => teks(pesan),
    }
}

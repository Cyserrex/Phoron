//! Bagian pelayanan klien yang sama untuk semua transport: named pipe Windows
//! (`pipa.rs`) dan Unix domain socket macOS (`soket_unix.rs`).
//!
//! Transport hanya memindahkan byte (baca, tulis, putus). Yang di sini:
//! memotong aliran byte menjadi baris JSON, menegakkan `halo` sebagai pesan
//! pertama, menolak baris raksasa, lalu meneruskan perintah ke Pelaksana.
//! Dengan begitu kedua transport pasti berperilaku sama di kabel.

use crate::pelaksana::{tangani_aman, Pelaksana};
use crate::penyiar::{Keluaran, Penyiar};
use crate::pipa::Pipa;
use crate::siklus::{self, Alasan};
use phoron_inti::protokol::{
    baris, urai, Galat, IsiJawaban, Jawaban, Perintah, Permintaan, Pesan, BATAS_BARIS, VERSI_PROTOKOL,
};
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::time::Duration;

/// Satu tulisan yang tidak selesai selama ini berarti klien berhenti
/// membaca; klien itu diputus supaya utas penulisnya tidak tertahan selamanya.
pub(crate) const BATAS_TULIS: Duration = Duration::from_secs(5);
/// Klien yang tersambung tapi belum mengirim `halo` selama ini diputus.
pub(crate) const BATAS_HALO: Duration = Duration::from_secs(10);

/// Lanjut melayani atau putuskan klien.
pub(crate) enum Arah {
    Lanjut,
    Putus,
}

pub(crate) struct KeadaanKlien {
    pub id: u64,
    pub sudah_halo: bool,
}

/// Penampung byte yang belum menjadi baris utuh.
pub(crate) struct Pemotong {
    tampung: Vec<u8>,
    /// Posisi yang sudah diperiksa tidak berisi '\n'; baris panjang yang
    /// datang sepotong-sepotong tidak dipindai ulang dari awal.
    periksa_dari: usize,
}

impl Pemotong {
    pub(crate) fn baru() -> Pemotong {
        Pemotong { tampung: Vec::new(), periksa_dari: 0 }
    }

    /// Masukkan byte yang baru dibaca dan proses setiap baris utuh di
    /// dalamnya, berurutan. `Putus` = utas pembaca harus berhenti.
    pub(crate) fn masukkan(
        &mut self,
        data: &[u8],
        k: &mut KeadaanKlien,
        tx: &SyncSender<Keluaran>,
        pelaksana: &dyn Pelaksana,
        penyiar: &Penyiar,
        pipa: &Arc<Pipa>,
    ) -> Arah {
        self.tampung.extend_from_slice(data);
        while let Some(pos) = self.tampung[self.periksa_dari..].iter().position(|b| *b == b'\n') {
            let akhir = self.periksa_dari + pos;
            let arah = proses_baris(&self.tampung[..akhir], k, tx, pelaksana, penyiar, pipa);
            self.tampung.drain(..=akhir);
            self.periksa_dari = 0;
            if let Arah::Putus = arah {
                return Arah::Putus;
            }
        }
        self.periksa_dari = self.tampung.len();
        if self.tampung.len() > BATAS_BARIS {
            let g = Galat::TidakTerbaca { sebab: format!("baris melebihi {} byte", BATAS_BARIS) };
            kirim(tx, 0, IsiJawaban::Galat { galat: g });
            return Arah::Putus;
        }
        // Penyangga yang pernah membesar untuk satu baris raksasa dikembalikan.
        if self.tampung.is_empty() && self.tampung.capacity() > 1024 * 1024 {
            self.tampung = Vec::new();
        }
        Arah::Lanjut
    }
}

fn kirim(tx: &SyncSender<Keluaran>, id: u64, isi: IsiJawaban) -> bool {
    tx.send(Keluaran::Baris(baris(&Jawaban { id, isi }).into())).is_ok()
}

fn gagal(kunci: &str) -> IsiJawaban {
    IsiJawaban::Galat { galat: Galat::Gagal { pesan: Pesan::baru(kunci) } }
}

fn proses_baris(
    mentah: &[u8],
    k: &mut KeadaanKlien,
    tx: &SyncSender<Keluaran>,
    pelaksana: &dyn Pelaksana,
    penyiar: &Penyiar,
    pipa: &Arc<Pipa>,
) -> Arah {
    let teks = match std::str::from_utf8(mentah) {
        Ok(t) => t.trim_end_matches('\r'),
        Err(_) => {
            let g = Galat::TidakTerbaca { sebab: "bukan UTF-8".into() };
            kirim(tx, 0, IsiJawaban::Galat { galat: g });
            return if k.sudah_halo { Arah::Lanjut } else { Arah::Putus };
        }
    };
    if teks.trim().is_empty() {
        return Arah::Lanjut;
    }
    let p: Permintaan = match urai(teks) {
        Ok(p) => p,
        Err(g) => {
            // Jawab dengan id-nya bila masih bisa dibaca, supaya UI tahu
            // permintaan mana yang ditolak.
            let id = serde_json::from_str::<serde_json::Value>(teks)
                .ok()
                .and_then(|v| v.get("id").and_then(|i| i.as_u64()))
                .unwrap_or(0);
            if !kirim(tx, id, IsiJawaban::Galat { galat: g }) {
                return Arah::Putus;
            }
            return if k.sudah_halo { Arah::Lanjut } else { Arah::Putus };
        }
    };

    match p.perintah {
        Perintah::Halo { protokol, .. } if protokol != VERSI_PROTOKOL => {
            let g = Galat::ProtokolBeda { daemon: VERSI_PROTOKOL, ui: protokol };
            kirim(tx, p.id, IsiJawaban::Galat { galat: g });
            Arah::Putus
        }
        Perintah::Halo { .. } => {
            let isi = tangani_aman(pelaksana, p.perintah);
            let berhasil = matches!(isi, IsiJawaban::Ok { .. });
            if !kirim(tx, p.id, isi) {
                return Arah::Putus;
            }
            if !berhasil {
                return Arah::Putus;
            }
            if !k.sudah_halo {
                k.sudah_halo = true;
                penyiar.daftar(k.id, tx.clone(), pipa.clone());
            }
            Arah::Lanjut
        }
        _ if !k.sudah_halo => {
            kirim(tx, p.id, gagal("Pesan pertama harus halo"));
            Arah::Putus
        }
        Perintah::Keluar => {
            // Gerbang ditutup dulu: perintah yang datang sesudah klien ini
            // menerima "ok" sudah pasti ditolak. Jawaban masuk antrean SEBELUM
            // Pamit (antreannya sama), jadi UI menerima "ok" lalu "pamit".
            siklus::tutup_gerbang(Alasan::Biasa);
            kirim(tx, p.id, IsiJawaban::Ok { hasil: serde_json::Value::Null, peringatan: Vec::new() });
            crate::baki::minta_keluar();
            Arah::Lanjut
        }
        Perintah::MulaiUlangAdmin => {
            if siklus::gerbang_tertutup() {
                kirim(tx, p.id, gagal(siklus::PESAN_DITUTUP));
                return Arah::Lanjut;
            }
            // Windows: dialog UAC menahan utas klien ini saja sampai dijawab.
            // macOS: selalu gagal dengan pesan jelas (lihat unix.rs).
            match crate::admin::mulai_ulang(pelaksana) {
                Ok(()) => {
                    siklus::tutup_gerbang(Alasan::MulaiUlang);
                    kirim(tx, p.id, IsiJawaban::Ok { hasil: serde_json::Value::Null, peringatan: Vec::new() });
                    crate::baki::minta_keluar_karena(Alasan::MulaiUlang);
                }
                Err(pesan) => {
                    kirim(tx, p.id, IsiJawaban::Galat { galat: Galat::Gagal { pesan } });
                }
            }
            Arah::Lanjut
        }
        perintah => {
            let isi = tangani_aman(pelaksana, perintah);
            if kirim(tx, p.id, isi) { Arah::Lanjut } else { Arah::Putus }
        }
    }
}

//! Fitur: seberapa sering tiap proyek Node dijalankan (`<akar>\node_pakai.ini`).
//!
//! Daftar periksa:
//! - Dicatat di daemon, tiap kali `Engine::jalankan_node` berhasil: dari
//!   jendela Phoron maupun dari menu baki. Dulu dicatat UI (C#
//!   `Engine.JalankanNode`), sehingga proyek yang dijalankan dari baki tidak
//!   pernah terhitung. Proyek yang dipulihkan setelah daemon dimulai ulang
//!   (`Engine::pulihkan_node`) TIDAK dihitung - itu bukan pilihan pengguna.
//! - Format sama persis dengan tulisan `NodePemakaian` C# lama, yang kini
//!   hanya membaca: seksi = folder proyek tanpa `\` akhir, `kali=<angka>`,
//!   `terakhir=yyyy-MM-dd HH:mm:ss` waktu lokal, seksi diurutkan
//!   OrdinalIgnoreCase, kepala dua baris yang sama.
//! - Sengaja berkas sendiri, bukan kunci di apps.ini: apps.ini disunting UI
//!   (halaman Node) dan dijaga setara byte demi byte; catatan ini murni
//!   urusan urutan tampil, dan penulisnya satu - daemon.
//! - Urutan tampil (`urutkan`) sama dengan `NodePemakaian.Urutkan`: paling
//!   sering dulu, seri = yang terakhir dipakai, seri lagi = urutan apps.ini.
//!   Beranda, halaman Node, dan menu baki memakai urutan yang sama.
//! - Gagal baca/tulis tidak menggagalkan apa pun: paling buruk urutannya
//!   kembali ke urutan apps.ini.

use crate::ini::Ini;
use crate::node_apps::NodeApp;
use crate::paths;
use crate::teks::sama_abaikan_besar;
use crate::waktu;
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

const KEPALA: &str =
    "Seberapa sering tiap proyek Node dijalankan dari Phoron.\nHanya untuk urutan kartu di Beranda; boleh dihapus.";

// Permintaan UI dan klik menu baki bisa datang bersamaan: baca-ubah-tulis
// tanpa kunci bisa kehilangan satu hitungan.
static KUNCI: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catatan {
    pub kali: i32,
    /// `yyyy-MM-dd HH:mm:ss`, atau kosong bila tidak ada/tidak sah (C#:
    /// `default(DateTime)`). Lebarnya tetap, jadi urutan teks = urutan waktu
    /// dan kosong selalu paling awal.
    pub terakhir: String,
}

fn berkas() -> PathBuf {
    paths::root().join("node_pakai.ini")
}

/// C#: `folder.Trim().TrimEnd('\\')`.
#[cfg(windows)]
fn kunci(folder: &str) -> &str {
    folder.trim().trim_end_matches('\\')
}

/// macOS: '/a/b/' dan '/a/b' proyek yang sama.
#[cfg(unix)]
fn kunci(folder: &str) -> &str {
    folder.trim().trim_end_matches(['\\', '/'])
}

/// Huruf besar per aksara seperti `OrdinalIgnoreCase` (untuk mengurutkan seksi).
fn kunci_urut(s: &str) -> Vec<char> {
    s.chars()
        .map(|c| {
            let mut u = c.to_uppercase();
            match (u.next(), u.next()) {
                (Some(h), None) => h,
                _ => c,
            }
        })
        .collect()
}

/// `DateTime.TryParseExact(s, "yyyy-MM-dd HH:mm:ss")`: teksnya sendiri bila
/// sah, kosong bila tidak (termasuk tanggal yang tidak ada, mis. 30 Februari).
fn waktu_sah(s: &str) -> String {
    let b = s.as_bytes();
    let pola = b.len() == 19
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b' ',
            13 | 16 => *c == b':',
            _ => c.is_ascii_digit(),
        });
    if !pola {
        return String::new();
    }
    // Semua byte ASCII, jadi memotong per byte aman.
    let n = |a: usize, z: usize| s[a..z].parse::<u32>().unwrap_or(0);
    let (y, mo, d) = (n(0, 4), n(5, 7), n(8, 10));
    let tanggal = y >= 1
        && (1..=12).contains(&mo)
        && d >= 1
        && waktu::sipil_dari_hari(waktu::hari_dari_sipil(y as i64, mo, d)) == (y as i64, mo, d);
    if tanggal && n(11, 13) < 24 && n(14, 16) < 60 && n(17, 19) < 60 {
        s.to_string()
    } else {
        String::new()
    }
}

/// Seksi kembar setelah `\` akhir dibuang digabung seperti Dictionary
/// OrdinalIgnoreCase di C#: ejaan pertama dipakai, nilai terakhir menang.
fn dari_ini(ini: &Ini) -> Vec<(String, Catatan)> {
    let mut hasil: Vec<(String, Catatan)> = Vec::new();
    for s in ini.sections() {
        let k = kunci(s);
        if k.is_empty() {
            continue;
        }
        let c = Catatan {
            kali: ini.get_int(s, "kali", 0).max(0),
            terakhir: waktu_sah(ini.get_or(s, "terakhir", "")),
        };
        match hasil.iter().position(|(a, _)| sama_abaikan_besar(a, k)) {
            Some(i) => hasil[i].1 = c,
            None => hasil.push((k.to_string(), c)),
        }
    }
    hasil
}

/// Semua catatan, menurut urutan berkas. Berkas tidak ada/rusak = kosong.
pub fn semua() -> Vec<(String, Catatan)> {
    match Ini::load(&berkas()) {
        Ok(ini) => dari_ini(&ini),
        Err(_) => Vec::new(),
    }
}

fn cari<'a>(semua: &'a [(String, Catatan)], folder: &str) -> Option<&'a Catatan> {
    let k = kunci(folder);
    semua.iter().find(|(a, _)| sama_abaikan_besar(a, k)).map(|(_, c)| c)
}

/// Tambah satu pemakaian proyek ini, pada waktu lokal sekarang. Galatnya
/// ditelan: catatan urutan tidak boleh menggagalkan menjalankan proyek.
pub fn catat(folder: &str) {
    let _ = catat_pada(folder, &waktu::lokal_detik());
}

/// Seperti `catat`, dengan waktu `yyyy-MM-dd HH:mm:ss` yang ditentukan (uji).
pub fn catat_pada(folder: &str, saat: &str) -> io::Result<()> {
    let k = kunci(folder);
    if k.is_empty() {
        return Ok(());
    }
    let _g = KUNCI.lock().unwrap_or_else(|e| e.into_inner());
    let jalur = berkas();
    let baca = Ini::baca(&jalur);
    // Berkas yang ada tapi tidak terbaca (terkunci, izin) TIDAK ditimpa:
    // menulis dari catatan kosong menghapus hitungan semua proyek lain.
    if baca.gagal_baca {
        return Err(io::Error::other(baca.sebab.unwrap_or_default()));
    }
    let mut semua = dari_ini(&baca.isi);
    match semua.iter().position(|(a, _)| sama_abaikan_besar(a, k)) {
        Some(i) => {
            let c = &mut semua[i].1;
            c.kali = c.kali.saturating_add(1);
            c.terakhir = saat.to_string();
        }
        None => semua.push((k.to_string(), Catatan { kali: 1, terakhir: saat.to_string() })),
    }
    semua.sort_by(|a, b| kunci_urut(&a.0).cmp(&kunci_urut(&b.0)));
    let mut ini = Ini::baru();
    for (s, c) in &semua {
        ini.set(s, "kali", &c.kali.to_string());
        ini.set(s, "terakhir", &c.terakhir);
    }
    ini.save(&jalur, Some(KEPALA))
}

/// Urutan tampil proyek Node; lihat kepala modul.
pub fn urutkan(apps: &[NodeApp]) -> Vec<NodeApp> {
    urutkan_dengan(apps, &semua())
}

/// `urutkan` dengan catatan yang sudah dibaca.
pub fn urutkan_dengan(apps: &[NodeApp], semua: &[(String, Catatan)]) -> Vec<NodeApp> {
    let kosong = Catatan::default();
    let mut v: Vec<(&NodeApp, &Catatan)> =
        apps.iter().map(|a| (a, cari(semua, &a.path).unwrap_or(&kosong))).collect();
    // sort_by stabil, seperti OrderBy LINQ: yang seri tetap menurut apps.ini.
    v.sort_by(|(_, x), (_, y)| y.kali.cmp(&x.kali).then_with(|| y.terakhir.cmp(&x.terakhir)));
    v.into_iter().map(|(a, _)| a.clone()).collect()
}

#[cfg(test)]
mod uji {
    use super::*;
    use std::fs;

    fn app(path: &str) -> NodeApp {
        NodeApp { path: path.into(), ..NodeApp::default() }
    }

    fn nama(v: &[NodeApp]) -> String {
        v.iter().map(|a| a.display_name()).collect::<Vec<_>>().join(",")
    }

    #[test]
    fn hitungan_dan_urutan_sama_dengan_csharp() {
        let (_g, d) = paths::sandbox_uji("node-pakai");
        let daftar = vec![app(r"D:\proyek\a"), app(r"D:\proyek\b"), app(r"D:\proyek\c")];
        assert_eq!(nama(&urutkan(&daftar)), "a,b,c", "tanpa catatan: urutan apps.ini");

        catat_pada(r"D:\proyek\c", "2026-11-30 09:00:00").unwrap();
        catat_pada(r"D:\PROYEK\C\", "2026-11-30 09:01:00").unwrap();
        catat_pada(r"D:\proyek\b", "2026-11-30 09:02:00").unwrap();
        assert_eq!(nama(&urutkan(&daftar)), "c,b,a", "paling sering dulu; besar-kecil dan \\ akhir diabaikan");

        // Byte demi byte seperti NodePemakaian.Catat C# 1.42.x: ejaan pertama
        // dipertahankan, seksi diurutkan, CRLF, kepala "; ".
        let isi = fs::read_to_string(d.join("node_pakai.ini")).unwrap();
        assert_eq!(
            isi,
            "; Seberapa sering tiap proyek Node dijalankan dari Phoron.\r\n\
             ; Hanya untuk urutan kartu di Beranda; boleh dihapus.\r\n\
             [D:\\proyek\\b]\r\nkali=1\r\nterakhir=2026-11-30 09:02:00\r\n\r\n\
             [D:\\proyek\\c]\r\nkali=2\r\nterakhir=2026-11-30 09:01:00\r\n\r\n"
        );

        catat_pada(r"D:\proyek\b", "2026-11-30 09:03:00").unwrap();
        assert_eq!(nama(&urutkan(&daftar)), "b,c,a", "sama sering: yang terakhir dipakai dulu");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn berkas_rusak_kembali_ke_urutan_apps_ini() {
        let (_g, d) = paths::sandbox_uji("node-pakai-rusak");
        fs::write(d.join("node_pakai.ini"), "[D:\\proyek\\a]\nkali=bukan-angka\nterakhir=kemarin\n").unwrap();
        let daftar = vec![app(r"D:\proyek\a"), app(r"D:\proyek\b")];
        assert_eq!(nama(&urutkan(&daftar)), "a,b");
        // Nilai yang tidak sah dibuang saat ditulis ulang, seperti C#.
        catat_pada(r"D:\proyek\b", "2026-11-30 10:00:00").unwrap();
        let isi = fs::read_to_string(d.join("node_pakai.ini")).unwrap();
        assert!(isi.contains("[D:\\proyek\\a]\r\nkali=0\r\nterakhir=\r\n"), "{isi}");
        assert_eq!(nama(&urutkan(&daftar)), "b,a");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn format_waktu() {
        assert_eq!(waktu_sah("2026-11-30 09:00:00"), "2026-11-30 09:00:00");
        assert_eq!(waktu_sah("2028-02-29 23:59:59"), "2028-02-29 23:59:59");
        assert_eq!(waktu_sah("2026-02-29 00:00:00"), "");
        assert_eq!(waktu_sah("2026-11-30T09:00:00"), "");
        assert_eq!(waktu_sah("2026-11-30 24:00:00"), "");
        assert_eq!(waktu_sah(""), "");
        assert!(!waktu_sah(&waktu::lokal_detik()).is_empty());
    }
}

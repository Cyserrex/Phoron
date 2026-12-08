//! Pembantu uji setara berbasis berkas emas (`tests/emas`, lihat README.md
//! di sana).
//!
//! Berkas emas adalah keluaran Core C# yang dibekukan; jalur sandbox tempat
//! C# menjalankannya diganti penanda (`{AKAR}` dan kawan-kawan). Uji
//! mewujudkan satu bagian emas di folder kerjanya sendiri dengan penanda
//! diganti jalur folder itu, sehingga isinya persis seperti bila C# baru saja
//! membangkitkannya di sana - dan pembandingan byte demi byte tetap berlaku.
//!
//! Dipakai beberapa berkas uji (`mod bantu;`); tidak semua memakai semua
//! fungsi.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

/// Folder berkas emas di repo.
pub fn emas() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("emas")
}

/// Folder kerja kosong untuk satu uji, di `target\tmp`: jalur panjang biasa,
/// bukan nama pendek 8.3 seperti yang kadang dipakai `%TEMP%`.
pub fn kerja(nama: &str) -> PathBuf {
    // Windows: garis miring cargo diseragamkan jadi '\' (jalur di emas ber-'\').
    // macOS: '\' bukan pemisah, jadi jalurnya dipakai apa adanya.
    let tmp = env!("CARGO_TARGET_TMPDIR");
    let tmp = if cfg!(windows) { tmp.replace('/', "\\") } else { tmp.to_string() };
    let d = PathBuf::from(tmp).join(format!("emas-{nama}"));
    hapus(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// Hapus folder beserta berkas read-only sisa uji sebelumnya.
pub fn hapus(d: &Path) {
    if !d.exists() {
        return;
    }
    buka_readonly(d);
    let _ = fs::remove_dir_all(d);
}

fn buka_readonly(d: &Path) {
    let Ok(rd) = fs::read_dir(d) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            buka_readonly(&p);
        } else if let Ok(m) = fs::metadata(&p) {
            let mut izin = m.permissions();
            if izin.readonly() {
                izin.set_readonly(false);
                let _ = fs::set_permissions(&p, izin);
            }
        }
    }
}

/// Pasangan (penanda, nilai) untuk folder kerja `akar`. Harus sama dengan
/// `Pasangan-Penanda` di `tests/emas/buat_emas.ps1`.
pub fn penanda(akar: &Path) -> Vec<(&'static str, String)> {
    let a = akar.to_string_lossy().into_owned();
    vec![
        ("{AKAR_GANDA}", a.replace('\\', "\\\\")),
        ("{AKAR}", a.clone()),
        ("{AKAR/}", a.replace('\\', "/")),
        ("{AKAR_TANDA}", phoron_inti::bin::tanda_asal(&a)),
        ("{VERSI}", phoron_inti::VERSI.to_string()),
    ]
}

fn ganti(isi: &[u8], dari: &[u8], ke: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(isi.len());
    let mut i = 0;
    while i < isi.len() {
        if isi[i..].starts_with(dari) {
            o.extend_from_slice(ke);
            i += dari.len();
        } else {
            o.push(isi[i]);
            i += 1;
        }
    }
    o
}

/// Ganti semua penanda dengan nilainya.
pub fn wujudkan(isi: &[u8], p: &[(&'static str, String)]) -> Vec<u8> {
    let mut v = isi.to_vec();
    for (k, n) in p {
        if v.windows(k.len()).any(|w| w == k.as_bytes()) {
            v = ganti(&v, k.as_bytes(), n.as_bytes());
        }
    }
    v
}

fn nama_wujud(n: &str, p: &[(&'static str, String)]) -> String {
    String::from_utf8(wujudkan(n.as_bytes(), p)).unwrap()
}

/// Urai berkas `.rle` buatan `buat_emas.ps1`: baris pertama `rle1 <panjang>`,
/// lalu `u <jumlah> <hh>` (byte hh diulang) atau `h <hex>` (byte apa adanya).
pub fn urai_rle(t: &str) -> Vec<u8> {
    let mut baris = t.lines();
    let kepala = baris.next().expect("berkas rle kosong");
    let panjang: usize = kepala.strip_prefix("rle1 ").expect("bukan rle1").trim().parse().unwrap();
    let mut o: Vec<u8> = Vec::with_capacity(panjang);
    for l in baris {
        if let Some(s) = l.strip_prefix("u ") {
            let (n, h) = s.split_once(' ').unwrap();
            let n: usize = n.parse().unwrap();
            let b = u8::from_str_radix(h.trim(), 16).unwrap();
            o.resize(o.len() + n, b);
        } else if let Some(h) = l.strip_prefix("h ") {
            let h = h.trim();
            for k in (0..h.len()).step_by(2) {
                o.push(u8::from_str_radix(&h[k..k + 2], 16).unwrap());
            }
        } else if !l.trim().is_empty() {
            panic!("baris rle tak dikenal: {l}");
        }
    }
    assert_eq!(o.len(), panjang, "panjang hasil urai rle");
    o
}

/// Wujudkan satu bagian emas (`dari`) di `ke`: penanda diganti di nama dan
/// isi berkas, `<nama>.rle` diurai jadi `<nama>`, dan folder kosong yang
/// dicatat di `_folder_kosong.txt` dibuat.
pub fn salin_emas(dari: &Path, ke: &Path, p: &[(&'static str, String)]) {
    assert!(dari.is_dir(), "berkas emas tidak ada: {}", dari.display());
    salin_isi(dari, ke, p, true);
    if let Ok(t) = fs::read_to_string(dari.join("_folder_kosong.txt")) {
        for l in t.lines().filter(|l| !l.trim().is_empty()) {
            // Emas ditulis di Windows: jalurnya berbackslash. Dipecah per
            // bagian supaya di macOS juga jadi folder bertingkat (di Windows
            // hasilnya identik dengan join langsung).
            let mut tuju = ke.to_path_buf();
            for bagian in nama_wujud(l, p).split(['\\', '/']).filter(|b| !b.is_empty()) {
                tuju.push(bagian);
            }
            fs::create_dir_all(tuju).unwrap();
        }
    }
}

fn salin_isi(dari: &Path, ke: &Path, p: &[(&'static str, String)], puncak: bool) {
    fs::create_dir_all(ke).unwrap();
    for e in fs::read_dir(dari).unwrap() {
        let e = e.unwrap();
        let nama = e.file_name().to_string_lossy().into_owned();
        if puncak && nama == "_folder_kosong.txt" {
            continue;
        }
        let nama = nama_wujud(&nama, p);
        if e.path().is_dir() {
            salin_isi(&e.path(), &ke.join(&nama), p, false);
        } else if let Some(asli) = nama.strip_suffix(".rle") {
            let t = fs::read_to_string(e.path()).unwrap();
            fs::write(ke.join(asli), urai_rle(&t)).unwrap();
        } else {
            fs::write(ke.join(&nama), wujudkan(&fs::read(e.path()).unwrap(), p)).unwrap();
        }
    }
}

/// Wujudkan kerangka folder bin (`tests/emas/kerangka`) di `nyata`: susunan
/// folder, nama berkas paket (kosong), isi berkas teks yang dibaca penulis
/// konfigurasi, dan exe utama berupa header PE minimal (cukup untuk membaca
/// arsitektur; tidak bisa dijalankan). Mengembalikan akar bin sesuai urutan
/// `akar.txt`. Pasangannya di `buat_emas.ps1`: `Pasang-Kerangka`.
pub fn pasang_kerangka(nyata: &Path) -> Vec<String> {
    let k = emas().join("kerangka");
    let mut akar = Vec::new();
    for t in fs::read_to_string(k.join("akar.txt")).unwrap().lines() {
        let t = t.trim();
        if t.is_empty() {
            continue;
        }
        let d = nyata.join(t);
        fs::create_dir_all(&d).unwrap();
        akar.push(d.to_string_lossy().into_owned());
    }
    for l in fs::read_to_string(k.join("daftar.txt")).unwrap().lines() {
        if l.len() < 3 {
            continue;
        }
        let (jenis, sisa) = (&l[..1], &l[2..]);
        let (rel, arg) = match jenis {
            "P" | "T" => sisa.rsplit_once(' ').unwrap(),
            _ => (sisa, ""),
        };
        // Per bagian: di Windows sama dengan join, di macOS '\' tetap pemisah.
        let f = rel.split(['\\', '/']).filter(|b| !b.is_empty()).fold(nyata.to_path_buf(), |p, b| p.join(b));
        if jenis == "D" {
            fs::create_dir_all(&f).unwrap();
            continue;
        }
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        match jenis {
            "F" => fs::write(&f, b"").unwrap(),
            "T" => {
                fs::copy(k.join("isi").join(arg), &f).unwrap();
            }
            "P" => {
                let m = u16::from_str_radix(arg, 16).unwrap();
                let mut b = vec![0u8; 0x4A];
                b[0] = b'M';
                b[1] = b'Z';
                b[0x3C] = 0x40;
                b[0x40] = b'P';
                b[0x41] = b'E';
                b[0x44..0x46].copy_from_slice(&m.to_le_bytes());
                fs::write(&f, b).unwrap();
            }
            x => panic!("entri kerangka tak dikenal: {x}"),
        }
    }
    akar
}

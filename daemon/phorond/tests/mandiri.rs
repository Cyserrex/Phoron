//! phorond.exe harus bisa jalan di Windows yang baru dipasang.
//!
//! Sampai 1.43.23 exe rilisnya menuntut VCRUNTIME140.dll, yang tidak dibawa
//! Windows maupun pemasang Phoron: ia datang bersama Visual C++ Redistributable.
//! Komputer pengembang dan runner CI sudah memilikinya, jadi kekurangan itu
//! tidak pernah terlihat di sana. Di komputer bersih phorond tidak mulai sama
//! sekali, dan tanpa phorond jendela Phoron menolak terbuka.
//!
//! Penawarnya `+crt-static` di daemon/.cargo/config.toml. Yang dijaga di sini
//! hasilnya, bukan setelannya: RUSTFLAGS dari lingkungan mengalahkan berkas itu
//! diam-diam.
#![cfg(windows)]

fn u16_di(d: &[u8], o: usize) -> usize {
    u16::from_le_bytes([d[o], d[o + 1]]) as usize
}

fn u32_di(d: &[u8], o: usize) -> usize {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]) as usize
}

/// Nama DLL (huruf kecil) di tabel impor dan impor tunda sebuah exe 64-bit.
fn dll_diimpor(d: &[u8]) -> Vec<String> {
    let pe = u32_di(d, 0x3c);
    assert_eq!(&d[pe..pe + 4], b"PE\0\0");
    let opsional = pe + 24;
    assert_eq!(u16_di(d, opsional), 0x20b, "bukan exe 64-bit (PE32+)");
    let bagian = opsional + u16_di(d, pe + 20);
    let letak = |rva: usize| -> usize {
        (0..u16_di(d, pe + 6))
            .map(|i| bagian + 40 * i)
            .find_map(|b| {
                let ukuran = u32_di(d, b + 8).max(u32_di(d, b + 16));
                let va = u32_di(d, b + 12);
                (va..va + ukuran).contains(&rva).then(|| rva - va + u32_di(d, b + 20))
            })
            .expect("alamat di luar bagian exe")
    };
    let mut nama = Vec::new();
    // (nomor direktori, besar tiap catatan, letak medan nama DLL di dalamnya)
    for (nomor, besar, medan) in [(1, 20, 12), (13, 32, 4)] {
        let rva = u32_di(d, opsional + 112 + 8 * nomor);
        if rva == 0 {
            continue;
        }
        let mut o = letak(rva);
        while u32_di(d, o + medan) != 0 {
            let awal = letak(u32_di(d, o + medan));
            let akhir = awal + d[awal..].iter().position(|b| *b == 0).unwrap();
            nama.push(String::from_utf8_lossy(&d[awal..akhir]).to_lowercase());
            o += besar;
        }
    }
    nama
}

#[test]
fn tidak_menuntut_visual_cpp_redistributable() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_phorond")).unwrap();
    let dll = dll_diimpor(&exe);
    // Pengurai yang rusak mengembalikan daftar kosong, dan uji ini akan lulus
    // tanpa memeriksa apa pun.
    assert!(dll.iter().any(|n| n == "kernel32.dll"), "tabel impor tidak terbaca: {dll:?}");
    let asing: Vec<_> = dll.iter().filter(|n| n.starts_with("vcruntime") || n.starts_with("msvcp")).collect();
    assert!(asing.is_empty(), "phorond.exe butuh DLL yang tidak dibawa Windows: {asing:?}");
}

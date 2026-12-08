//! Padanan `Rahasia.cs`: sandi MySQL disimpan tersandi lewat DPAPI dengan
//! cakupan pengguna, sebab phoron.ini ikut tersalin ke mana-mana.
//!
//! Harus SEPADAN dengan versi C#: sandi yang ditutup C# bisa dibuka di sini
//! dan sebaliknya. Entropinya sama ("Phoron/rahasia/v1"), dan keluarannya
//! base64 standar seperti `Convert.ToBase64String`.
//!
//! macOS tidak punya DPAPI: sandinya disimpan di Keychain, phoron.ini hanya
//! memuat penandanya (lihat bagian macOS di bawah).

#[cfg(windows)]
use windows_sys::Win32::Foundation::LocalFree;
#[cfg(windows)]
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

#[cfg(windows)]
const BUMBU: &[u8] = b"Phoron/rahasia/v1";

#[cfg(windows)]
fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }
}

#[cfg(windows)]
fn ambil(out: &CRYPT_INTEGER_BLOB) -> Vec<u8> {
    let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
    unsafe { LocalFree(out.pbData as _) };
    v
}

/// Tutup teks; "" bila DPAPI gagal - lebih baik tidak menyimpan apa pun
/// daripada menyimpannya terbuka.
#[cfg(windows)]
pub fn tutup(teks: &str) -> String {
    if teks.is_empty() {
        return String::new();
    }
    let mut data = teks.as_bytes().to_vec();
    let masuk = blob(&data);
    let bumbu = blob(BUMBU);
    let mut keluar = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // Deskripsi kosong seperti .NET Framework (ProtectedData memberi "").
    let kosong: [u16; 1] = [0];
    let ok = unsafe {
        CryptProtectData(
            &masuk,
            kosong.as_ptr(),
            &bumbu,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut keluar,
        )
    };
    data.iter_mut().for_each(|b| *b = 0);
    if ok == 0 {
        return String::new();
    }
    base64(&ambil(&keluar))
}

/// Buka sandi tersandi; "" bila kosong, bukan base64, atau milik pengguna lain.
#[cfg(windows)]
pub fn buka(tersandi: &str) -> String {
    if tersandi.is_empty() {
        return String::new();
    }
    let Some(acak) = dari_base64(tersandi) else { return String::new() };
    let masuk = blob(&acak);
    let bumbu = blob(BUMBU);
    let mut keluar = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let ok = unsafe {
        CryptUnprotectData(
            &masuk,
            std::ptr::null_mut(),
            &bumbu,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut keluar,
        )
    };
    if ok == 0 {
        return String::new();
    }
    String::from_utf8_lossy(&ambil(&keluar)).into_owned()
}

// ------------------------------------------------------------------ macOS
//
// Keychain (layanan `Phoron`, akun `db`, MAC.md). phoron.ini hanya memuat
// penanda `keychain:v1:<nonce>`; sandinya sendiri ada di Keychain. Isi butir
// Keychain berupa baris `<nonce> <base64 sandi>`, terbaru di atas, paling
// banyak dua: bila penulisan phoron.ini gagal SESUDAH Keychain diperbarui,
// penanda lama di berkas masih bisa dibuka. Penanda yang nonce-nya tidak
// ada (phoron.ini dari mesin lain, butir terhapus) = "", sama dengan blob
// DPAPI milik pengguna lain, jadi `tutup_untuk_simpan` mempertahankannya.
//
// Catatan: Keychain mengikat butir ke biner pembuatnya. Biner yang berganti
// (pembaruan bertanda tangan ad-hoc) membuat macOS bertanya sekali "phorond
// ingin memakai Keychain"; ditolak = buka() memberi "" dan sandi lama tetap
// tersimpan.

#[cfg(unix)]
const AWALAN_PENANDA: &str = "keychain:v1:";

/// Butir Keychain menyimpan sebanyak ini sandi terakhir.
#[cfg(unix)]
const SIMPAN_BUTIR: usize = 2;

/// 16 digit heksadesimal acak dari /dev/urandom; None bila tak terbaca
/// (lebih baik tidak menyimpan apa pun daripada penanda yang bisa ditebak).
#[cfg(unix)]
fn nonce_acak() -> Option<String> {
    use std::io::Read;
    let mut b = [0u8; 8];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Baris `(nonce, base64)` dari isi butir Keychain.
#[cfg(unix)]
fn urai_butir(isi: &[u8]) -> Vec<(String, String)> {
    String::from_utf8_lossy(isi)
        .lines()
        .filter_map(|l| l.trim().split_once(' ').map(|(n, s)| (n.to_string(), s.trim().to_string())))
        .filter(|(n, _)| !n.is_empty())
        .collect()
}

/// Tutup teks: sandi masuk Keychain, yang dikembalikan penandanya. "" bila
/// Keychain gagal - sandi tidak pernah ditulis terbuka.
#[cfg(unix)]
pub fn tutup(teks: &str) -> String {
    if teks.is_empty() {
        // Sandi dikosongkan dengan sengaja: jangan tinggalkan salinannya.
        gudang::hapus();
        return String::new();
    }
    let Some(nonce) = nonce_acak() else { return String::new() };
    let lama = gudang::ambil().map(|b| urai_butir(&b)).unwrap_or_default();
    let mut isi = format!("{nonce} {}\n", base64(teks.as_bytes()));
    for (n, s) in lama.into_iter().filter(|(n, _)| *n != nonce).take(SIMPAN_BUTIR - 1) {
        isi.push_str(&format!("{n} {s}\n"));
    }
    if !gudang::simpan(isi.as_bytes()) {
        return String::new();
    }
    format!("{AWALAN_PENANDA}{nonce}")
}

/// Buka penanda Keychain; "" bila kosong, bukan penanda, atau tidak ada di
/// Keychain pengguna ini.
#[cfg(unix)]
pub fn buka(tersandi: &str) -> String {
    let Some(nonce) = tersandi.trim().strip_prefix(AWALAN_PENANDA).filter(|n| !n.is_empty()) else {
        return String::new();
    };
    let Some(isi) = gudang::ambil() else { return String::new() };
    urai_butir(&isi)
        .into_iter()
        .find(|(n, _)| n == nonce)
        .and_then(|(_, s)| dari_base64(&s))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

/// Tempat sandi disimpan. Keychain sungguhan di macOS; backend memori untuk
/// uji (per utas, supaya uji yang berjalan bersamaan tidak saling menimpa,
/// dan CI tidak pernah memunculkan dialog Keychain) atau bila
/// `PHORON_RAHASIA=memori` (uji integrasi).
#[cfg(unix)]
mod gudang {
    const LAYANAN: &str = "Phoron";
    const AKUN: &str = "db";

    #[cfg(test)]
    std::thread_local! {
        static MEMORI_UTAS: std::cell::RefCell<Option<Vec<u8>>> = const { std::cell::RefCell::new(None) };
    }

    static MEMORI: std::sync::Mutex<Option<Vec<u8>>> = std::sync::Mutex::new(None);

    #[cfg_attr(test, allow(dead_code))]
    enum Backend {
        #[cfg(test)]
        MemoriUtas,
        Memori,
        #[cfg(target_os = "macos")]
        Keychain,
        /// Unix selain macOS: tidak ada gudang, penyandian selalu gagal.
        #[cfg(not(target_os = "macos"))]
        Tidak,
    }

    #[cfg(test)]
    fn backend() -> Backend {
        Backend::MemoriUtas
    }

    #[cfg(not(test))]
    fn backend() -> Backend {
        if std::env::var("PHORON_RAHASIA").is_ok_and(|v| v == "memori") {
            return Backend::Memori;
        }
        #[cfg(target_os = "macos")]
        let b = Backend::Keychain;
        #[cfg(not(target_os = "macos"))]
        let b = Backend::Tidak;
        b
    }

    pub fn ambil() -> Option<Vec<u8>> {
        match backend() {
            #[cfg(test)]
            Backend::MemoriUtas => MEMORI_UTAS.with(|m| m.borrow().clone()),
            Backend::Memori => MEMORI.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            #[cfg(target_os = "macos")]
            Backend::Keychain => {
                use security_framework::passwords::{generic_password, PasswordOptions};
                generic_password(PasswordOptions::new_generic_password(LAYANAN, AKUN)).ok()
            }
            #[cfg(not(target_os = "macos"))]
            Backend::Tidak => None,
        }
    }

    /// Buat atau perbarui butir; false bila gagal.
    pub fn simpan(isi: &[u8]) -> bool {
        match backend() {
            #[cfg(test)]
            Backend::MemoriUtas => {
                MEMORI_UTAS.with(|m| *m.borrow_mut() = Some(isi.to_vec()));
                true
            }
            Backend::Memori => {
                *MEMORI.lock().unwrap_or_else(|e| e.into_inner()) = Some(isi.to_vec());
                true
            }
            #[cfg(target_os = "macos")]
            Backend::Keychain => security_framework::passwords::set_generic_password(LAYANAN, AKUN, isi).is_ok(),
            #[cfg(not(target_os = "macos"))]
            Backend::Tidak => false,
        }
    }

    /// Buang butir; butir yang memang tidak ada bukan galat.
    pub fn hapus() {
        match backend() {
            #[cfg(test)]
            Backend::MemoriUtas => MEMORI_UTAS.with(|m| *m.borrow_mut() = None),
            Backend::Memori => *MEMORI.lock().unwrap_or_else(|e| e.into_inner()) = None,
            #[cfg(target_os = "macos")]
            Backend::Keychain => {
                let _ = security_framework::passwords::delete_generic_password(LAYANAN, AKUN);
            }
            #[cfg(not(target_os = "macos"))]
            Backend::Tidak => {}
        }
    }
}

/// Nilai yang ditulis ke phoron.ini.
///
/// DPAPI menghasilkan teks BERBEDA tiap kali walau sandinya sama. Kalau
/// sandi tidak berubah sejak dimuat, bentuk tersandi lamanya dipakai lagi -
/// berkasnya tidak berubah tanpa alasan. Dan kalau penyandian gagal padahal
/// ada sandi, nilai lama dipertahankan, bukan dihapus.
pub fn tutup_untuk_simpan(teks: &str, tersandi_saat_muat: &str, terbuka_saat_muat: &str) -> String {
    if !tersandi_saat_muat.is_empty() && teks == terbuka_saat_muat {
        return tersandi_saat_muat.to_string();
    }
    let baru = tutup(teks);
    if baru.is_empty() && !teks.is_empty() {
        return tersandi_saat_muat.to_string();
    }
    baru
}

const ABJAD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(ABJAD[(n >> 18) as usize & 63] as char);
        s.push(ABJAD[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { ABJAD[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { ABJAD[n as usize & 63] as char } else { '=' });
    }
    s
}

pub fn dari_base64(s: &str) -> Option<Vec<u8>> {
    // Convert.FromBase64String mengabaikan spasi; selain itu ketat.
    let bersih: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if !bersih.len().is_multiple_of(4) {
        return None;
    }
    let nilai = |c: u8| ABJAD.iter().position(|&a| a == c).map(|p| p as u32);
    let mut hasil = Vec::with_capacity(bersih.len() / 4 * 3);
    for (i, k) in bersih.chunks(4).enumerate() {
        let akhir = i == bersih.len() / 4 - 1;
        let pad = k.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 || (pad > 0 && !akhir) {
            return None;
        }
        let mut n = 0u32;
        for &c in &k[..4 - pad] {
            n = n << 6 | nilai(c)?;
        }
        n <<= 6 * pad as u32;
        hasil.push((n >> 16) as u8);
        if pad < 2 {
            hasil.push((n >> 8) as u8);
        }
        if pad < 1 {
            hasil.push(n as u8);
        }
    }
    Some(hasil)
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn base64_bolak_balik() {
        for t in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"] {
            assert_eq!(dari_base64(&base64(t)).unwrap(), t);
        }
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert!(dari_base64("bukan base64!").is_none());
    }

    #[test]
    fn dpapi_bolak_balik() {
        let t = tutup("sandi-rahasia");
        assert!(!t.is_empty());
        assert_ne!(t, "sandi-rahasia");
        assert_eq!(buka(&t), "sandi-rahasia");
        assert_eq!(buka("ngawur"), "");
    }

    /// macOS: phoron.ini hanya memuat penanda; sandinya di Keychain (di uji:
    /// backend memori per utas, tanpa dialog Keychain).
    #[cfg(unix)]
    #[test]
    fn keychain_penanda_bukan_sandi() {
        let a = tutup("sandi-pertama");
        assert!(a.starts_with(AWALAN_PENANDA) && !a.contains("sandi-pertama"), "{a}");
        assert!(!a.contains(&base64(b"sandi-pertama")), "sandi tersandi ikut tertulis: {a}");
        // Dua sandi terakhir bisa dibuka (phoron.ini yang gagal ditulis sesudah
        // Keychain diperbarui masih memuat penanda sebelumnya).
        let b = tutup("sandi-kedua");
        assert_eq!(buka(&b), "sandi-kedua");
        assert_eq!(buka(&a), "sandi-pertama");
        let c = tutup("sandi ketiga\nberbaris");
        assert_eq!(buka(&c), "sandi ketiga\nberbaris");
        assert_eq!(buka(&b), "sandi-kedua");
        assert_eq!(buka(&a), "", "hanya dua yang terakhir disimpan");
        // Penanda yang tidak ada di Keychain ini (phoron.ini dari mesin lain).
        assert_eq!(buka("keychain:v1:0000000000000000"), "");
        assert_eq!(buka(AWALAN_PENANDA), "");
        // Dikosongkan dengan sengaja: butirnya ikut dibuang.
        assert_eq!(tutup(""), "");
        assert_eq!(buka(&c), "");
    }

    #[test]
    fn sandi_tak_berubah_tidak_disandi_ulang() {
        let lama = tutup("abc");
        assert_eq!(tutup_untuk_simpan("abc", &lama, "abc"), lama);
        assert_eq!(tutup_untuk_simpan("", &lama, "abc"), "");
    }

    /// Padanan "Sandi tetap selamat" di UjiGagalDiam C#.
    #[test]
    fn sandi_gagal_dibuka_tidak_tertimpa_kosong() {
        // Sandi dari mesin/akun lain: buka() memberi "", jadi terbuka_saat_muat
        // kosong. Menyimpan setelan lain tidak boleh menghapusnya - satu kali
        // DPAPI gagal dulu menghapus sandi selamanya.
        assert_eq!(tutup_untuk_simpan("", "dari-mesin-lain==", ""), "dari-mesin-lain==");
        // Belum pernah ada sandi tetap kosong.
        assert_eq!(tutup_untuk_simpan("", "", ""), "");
        // Base64 sah tapi bukan milik kita: tetap kosong saat dibuka, tetap
        // utuh saat disimpan ulang.
        assert_eq!(buka("aGFsbyBkdW5pYQ=="), "");
        assert_eq!(tutup_untuk_simpan("", "aGFsbyBkdW5pYQ==", ""), "aGFsbyBkdW5pYQ==");
    }

    #[test]
    fn sandi_diganti_disandi_ulang() {
        let lama = tutup("rahasia");
        let baru = tutup_untuk_simpan("sandi-baru", &lama, "rahasia");
        assert!(!baru.is_empty());
        assert_ne!(baru, lama);
        assert!(!baru.contains("sandi-baru"), "sandi tersimpan terbuka");
        assert_eq!(buka(&baru), "sandi-baru");
        // Sandi pertama kali diisi (belum ada bentuk tersandi lama).
        let pertama = tutup_untuk_simpan("pertama", "", "");
        assert_eq!(buka(&pertama), "pertama");
        // Sandi dari mesin lain diganti pengguna: yang baru yang disimpan.
        let ganti = tutup_untuk_simpan("baru-di-sini", "dari-mesin-lain==", "");
        assert_eq!(buka(&ganti), "baru-di-sini");
        // Aksara di luar ASCII selamat bolak-balik.
        assert_eq!(buka(&tutup("sandi-\u{f1}-\u{65e5}\u{672c}-\u{1f512}")), "sandi-\u{f1}-\u{65e5}\u{672c}-\u{1f512}");
    }

    /// Lewat phoron.ini sungguhan (padanan UjiSetelanBasisData + bagian sandi
    /// UjiGagalDiam): yang dikhawatirkan justru apa yang TERTULIS di cakram.
    #[test]
    fn sandi_di_phoron_ini_selamat() {
        use crate::settings::Settings;
        let (_g, d) = crate::paths::sandbox_uji("rahasia-ini");
        let berkas = d.join("phoron.ini");
        let sandi_di_berkas = || -> String {
            let isi = std::fs::read_to_string(&berkas).unwrap();
            isi.lines()
                .find_map(|b| b.trim().strip_prefix("sandi=").map(|x| x.trim().to_string()))
                .unwrap_or_default()
        };

        // Sandi tersandi milik mesin lain: dimuat kosong, disimpan utuh.
        std::fs::write(&berkas, "[umum]\r\n[basisdata]\r\npengguna=root\r\nsandi=aGFsbyBkdW5pYQ==\r\n").unwrap();
        let mut s = Settings::load();
        assert_eq!(s.db_sandi, "");
        s.tema = "gelap".into();
        s.save().unwrap();
        assert_eq!(sandi_di_berkas(), "aGFsbyBkdW5pYQ==", "sandi yang gagal dibuka tertimpa kosong");

        // Diganti: tersandi, tidak terbaca di berkas, kembali utuh.
        s.db_sandi = "sandi-rahasia-999".into();
        s.save().unwrap();
        let t = sandi_di_berkas();
        assert!(!t.is_empty() && t != "aGFsbyBkdW5pYQ==");
        assert!(!std::fs::read_to_string(&berkas).unwrap().contains("sandi-rahasia-999"));
        assert_eq!(Settings::load().db_sandi, "sandi-rahasia-999");

        // Tidak diubah: bentuk tersandinya dipakai lagi (berkas tidak berubah
        // tanpa alasan walau DPAPI memberi teks berbeda tiap kali).
        let mut s2 = Settings::load();
        s2.tema = "terang".into();
        s2.save().unwrap();
        assert_eq!(sandi_di_berkas(), t);

        // Sengaja dikosongkan: benar-benar kosong.
        s2.db_sandi.clear();
        s2.save().unwrap();
        assert_eq!(sandi_di_berkas(), "");
        assert_eq!(Settings::load().db_sandi, "");
        let _ = std::fs::remove_dir_all(&d);
    }
}

//! Klien protokol MySQL sekecil mungkin: masuk lewat TCP lalu menjalankan
//! satu pernyataan tanpa hasil baris (`SHUTDOWN`, `ALTER USER`, ...).
//!
//! Kenapa tidak cukup mysqladmin.exe: saat Windows log off/restart, daemon
//! menghentikan MySQL dari WM_ENDSESSION, dan proses konsol baru di sesi yang
//! sedang dibongkar gagal start (0xc0000142, popup "Application Error").
//! MySQL 8 tidak membuat event MySQLShutdown<PID> (lihat `services/db.rs`),
//! jadi satu-satunya jalan rapinya dulu mysqladmin - yang justru tidak bisa
//! lahir di saat itu. Klien ini tidak melahirkan apa pun.
//!
//! Yang didukung (cukup untuk MySQL 5.7/8.x dan MariaDB bawaan Laragon/XAMPP):
//! - `mysql_native_password` (SHA1);
//! - `caching_sha2_password`: fast auth, dan full auth TANPA TLS dengan
//!   meminta kunci publik RSA server lalu mengenkripsi sandi (RSA-OAEP SHA1,
//!   lewat CNG Windows; di macOS crate `rsa` + `sha1`);
//! - AuthSwitchRequest di antara keduanya.
//!
//! Plugin lain -> galat, pemanggil jatuh ke mysqladmin.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;
#[cfg(windows)]
use windows_sys::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptDestroyKey, BCryptEncrypt, BCryptHash, BCryptOpenAlgorithmProvider,
    CryptDecodeObjectEx, CryptImportPublicKeyInfoEx2, CryptStringToBinaryW, BCRYPT_ALG_HANDLE, BCRYPT_KEY_HANDLE,
    BCRYPT_OAEP_PADDING_INFO, BCRYPT_PAD_OAEP, CERT_PUBLIC_KEY_INFO, CRYPT_DECODE_ALLOC_FLAG,
    CRYPT_STRING_BASE64HEADER, X509_ASN_ENCODING, X509_PUBLIC_KEY_INFO,
};

const CLIENT_LONG_PASSWORD: u32 = 0x0000_0001;
const CLIENT_PROTOCOL_41: u32 = 0x0000_0200;
const CLIENT_SECURE_CONNECTION: u32 = 0x0000_8000;
const CLIENT_PLUGIN_AUTH: u32 = 0x0008_0000;
const COM_QUERY: u8 = 0x03;

const NATIVE: &str = "mysql_native_password";
const SHA2: &str = "caching_sha2_password";

#[cfg(windows)]
fn lebar(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// SHA1/SHA256 lewat CNG. `alg` = "SHA1" atau "SHA256".
#[cfg(windows)]
fn hash(alg: &str, bagian: &[&[u8]]) -> Vec<u8> {
    let data: Vec<u8> = bagian.concat();
    let n = if alg == "SHA1" { 20 } else { 32 };
    let mut out = vec![0u8; n];
    let nama = lebar(alg);
    // SAFETY: handle dibuka lalu ditutup; buffer berukuran tepat.
    unsafe {
        let mut h: BCRYPT_ALG_HANDLE = std::ptr::null_mut();
        if BCryptOpenAlgorithmProvider(&mut h, nama.as_ptr(), std::ptr::null(), 0) != 0 {
            return Vec::new();
        }
        let st = BCryptHash(h, std::ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), n as u32);
        BCryptCloseAlgorithmProvider(h, 0);
        if st != 0 {
            return Vec::new();
        }
    }
    out
}

/// SHA1/SHA256 di macOS lewat crate `sha1`/`sha2` (murni Rust, tanpa
/// unsafe). `alg` = "SHA1" atau "SHA256"; nama lain -> kosong, sama seperti
/// CNG yang menolak algoritma tak dikenal.
#[cfg(unix)]
fn hash(alg: &str, bagian: &[&[u8]]) -> Vec<u8> {
    use sha1::Digest;
    match alg {
        "SHA1" => {
            let mut h = sha1::Sha1::new();
            for b in bagian {
                h.update(b);
            }
            h.finalize().to_vec()
        }
        "SHA256" => {
            let mut h = sha2::Sha256::new();
            for b in bagian {
                h.update(b);
            }
            h.finalize().to_vec()
        }
        _ => Vec::new(),
    }
}

fn xor(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter().zip(b).map(|(x, y)| x ^ y).collect()
}

/// Jawaban `mysql_native_password`: SHA1(p) XOR SHA1(scramble + SHA1(SHA1(p))).
pub(crate) fn jawab_native(sandi: &[u8], scramble: &[u8]) -> Vec<u8> {
    if sandi.is_empty() {
        return Vec::new();
    }
    let h1 = hash("SHA1", &[sandi]);
    let h2 = hash("SHA1", &[&h1]);
    xor(&h1, &hash("SHA1", &[scramble, &h2]))
}

/// Jawaban `caching_sha2_password`:
/// SHA256(p) XOR SHA256(SHA256(SHA256(p)) + scramble).
pub(crate) fn jawab_sha2(sandi: &[u8], scramble: &[u8]) -> Vec<u8> {
    if sandi.is_empty() {
        return Vec::new();
    }
    let h1 = hash("SHA256", &[sandi]);
    let h2 = hash("SHA256", &[&h1]);
    xor(&h1, &hash("SHA256", &[&h2, scramble]))
}

fn jawab(plugin: &str, sandi: &[u8], scramble: &[u8]) -> Result<Vec<u8>, String> {
    match plugin {
        NATIVE => Ok(jawab_native(sandi, scramble)),
        SHA2 => Ok(jawab_sha2(sandi, scramble)),
        // Server kadang mengumumkan plugin lain sebagai bawaan; dengan jawaban
        // kosong ia mengirim AuthSwitchRequest ke plugin akun sebenarnya.
        _ if sandi.is_empty() => Ok(Vec::new()),
        lain => Err(format!("plugin autentikasi {lain} tidak didukung")),
    }
}

/// Enkripsi RSA-OAEP(SHA1) dengan kunci publik PEM ("BEGIN PUBLIC KEY"),
/// lewat crate `rsa`. Hanya enkripsi dengan kunci publik - celah waktu
/// dekripsi crate itu (RUSTSEC-2023-0071) tidak menyentuh jalur ini. PEM
/// PKCS#1 ("BEGIN RSA PUBLIC KEY") ikut diterima sebagai cadangan.
#[cfg(unix)]
fn rsa_oaep(pem: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    use rsa::pkcs1::DecodeRsaPublicKey;
    use rsa::pkcs8::DecodePublicKey;
    let teks = String::from_utf8_lossy(pem);
    let teks = teks.trim_end_matches('\0').trim();
    let kunci = rsa::RsaPublicKey::from_public_key_pem(teks)
        .or_else(|_| rsa::RsaPublicKey::from_pkcs1_pem(teks))
        .map_err(|_| "kunci publik server tidak terbaca".to_string())?;
    kunci
        .encrypt(&mut rsa::rand_core::OsRng, rsa::Oaep::new::<sha1::Sha1>(), data)
        .map_err(|e| format!("enkripsi RSA gagal ({e})"))
}

/// Enkripsi RSA-OAEP(SHA1) dengan kunci publik PEM ("BEGIN PUBLIC KEY").
#[cfg(windows)]
fn rsa_oaep(pem: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    let w: Vec<u16> = String::from_utf8_lossy(pem).trim_end_matches('\0').encode_utf16().collect();
    // SAFETY: setiap buffer berukuran sesuai yang dilaporkan API; memori dan
    // handle dibebaskan di semua jalur.
    unsafe {
        let mut n = 0u32;
        let ok = CryptStringToBinaryW(
            w.as_ptr(),
            w.len() as u32,
            CRYPT_STRING_BASE64HEADER,
            std::ptr::null_mut(),
            &mut n,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if ok == 0 || n == 0 {
            return Err("kunci publik server tidak terbaca".into());
        }
        let mut der = vec![0u8; n as usize];
        if CryptStringToBinaryW(
            w.as_ptr(),
            w.len() as u32,
            CRYPT_STRING_BASE64HEADER,
            der.as_mut_ptr(),
            &mut n,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) == 0
        {
            return Err("kunci publik server tidak terbaca".into());
        }
        der.truncate(n as usize);

        let mut info: *mut CERT_PUBLIC_KEY_INFO = std::ptr::null_mut();
        let mut ni = 0u32;
        if CryptDecodeObjectEx(
            X509_ASN_ENCODING,
            X509_PUBLIC_KEY_INFO,
            der.as_ptr(),
            der.len() as u32,
            CRYPT_DECODE_ALLOC_FLAG,
            std::ptr::null(),
            (&mut info as *mut *mut CERT_PUBLIC_KEY_INFO).cast(),
            &mut ni,
        ) == 0
            || info.is_null()
        {
            return Err("kunci publik server tidak terurai".into());
        }
        let mut kunci: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
        let ok = CryptImportPublicKeyInfoEx2(X509_ASN_ENCODING, info, 0, std::ptr::null(), &mut kunci);
        windows_sys::Win32::Foundation::LocalFree(info.cast());
        if ok == 0 || kunci.is_null() {
            return Err("kunci publik server tidak bisa dipakai".into());
        }
        let alg = lebar("SHA1");
        let pad = BCRYPT_OAEP_PADDING_INFO { pszAlgId: alg.as_ptr(), pbLabel: std::ptr::null_mut(), cbLabel: 0 };
        let padp = &pad as *const BCRYPT_OAEP_PADDING_INFO as *const core::ffi::c_void;
        let mut m = 0u32;
        let st = BCryptEncrypt(
            kunci,
            data.as_ptr(),
            data.len() as u32,
            padp,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            &mut m,
            BCRYPT_PAD_OAEP,
        );
        if st != 0 || m == 0 {
            BCryptDestroyKey(kunci);
            return Err(format!("enkripsi RSA gagal (0x{st:08x})"));
        }
        let mut out = vec![0u8; m as usize];
        let st = BCryptEncrypt(
            kunci,
            data.as_ptr(),
            data.len() as u32,
            padp,
            std::ptr::null_mut(),
            0,
            out.as_mut_ptr(),
            m,
            &mut m,
            BCRYPT_PAD_OAEP,
        );
        BCryptDestroyKey(kunci);
        if st != 0 {
            return Err(format!("enkripsi RSA gagal (0x{st:08x})"));
        }
        out.truncate(m as usize);
        Ok(out)
    }
}

/// Sambungan dengan nomor urut paket.
struct Sambungan {
    s: TcpStream,
    urut: u8,
}

impl Sambungan {
    fn baca(&mut self) -> Result<Vec<u8>, String> {
        let mut kepala = [0u8; 4];
        self.s.read_exact(&mut kepala).map_err(|e| format!("sambungan terputus: {e}"))?;
        let n = kepala[0] as usize | (kepala[1] as usize) << 8 | (kepala[2] as usize) << 16;
        self.urut = kepala[3].wrapping_add(1);
        let mut isi = vec![0u8; n];
        self.s.read_exact(&mut isi).map_err(|e| format!("sambungan terputus: {e}"))?;
        Ok(isi)
    }

    fn kirim(&mut self, isi: &[u8]) -> Result<(), String> {
        let n = isi.len();
        let mut p = Vec::with_capacity(n + 4);
        p.extend_from_slice(&[n as u8, (n >> 8) as u8, (n >> 16) as u8, self.urut]);
        p.extend_from_slice(isi);
        self.urut = self.urut.wrapping_add(1);
        self.s.write_all(&p).map_err(|e| format!("gagal mengirim: {e}"))
    }
}

/// Pesan dari paket ERR (0xFF, kode, '#', sqlstate, pesan).
fn galat(p: &[u8]) -> String {
    if p.len() < 3 {
        return "galat tanpa keterangan".into();
    }
    let kode = u16::from_le_bytes([p[1], p[2]]);
    let mut i = 3;
    if p.get(3) == Some(&b'#') {
        i = 9usize.min(p.len());
    }
    format!("galat MySQL {kode}: {}", String::from_utf8_lossy(&p[i..]))
}

fn sampai_nol(p: &[u8], mulai: usize) -> (&[u8], usize) {
    let akhir = p[mulai.min(p.len())..].iter().position(|&c| c == 0).map(|x| mulai + x).unwrap_or(p.len());
    (&p[mulai.min(akhir)..akhir], (akhir + 1).min(p.len()))
}

/// Isi paket salam awal yang kita butuhkan.
#[derive(Debug, PartialEq)]
pub(crate) struct Salam {
    pub scramble: Vec<u8>,
    pub plugin: String,
}

pub(crate) fn urai_salam(p: &[u8]) -> Result<Salam, String> {
    match p.first() {
        Some(0xFF) => return Err(galat(p)),
        Some(10) => {}
        _ => return Err("bukan server MySQL (salam protokol 10 tidak ada)".into()),
    }
    let (_versi, i) = sampai_nol(p, 1);
    // id sambungan (4), scramble bagian 1 (8), pengisi (1), kapabilitas bawah (2)
    let s1 = p.get(i + 4..i + 12).ok_or("salam terlalu pendek")?;
    let mut scramble = s1.to_vec();
    let mut j = i + 12 + 1;
    let bawah = p.get(j..j + 2).ok_or("salam terlalu pendek")?;
    let mut kap = u16::from_le_bytes([bawah[0], bawah[1]]) as u32;
    j += 2;
    let mut plugin = NATIVE.to_string();
    // Lanjutan: charset (1), status (2), kapabilitas atas (2), panjang data
    // auth (1), cadangan (10), lalu scramble bagian 2 dan nama plugin.
    if let Some(lanjut) = p.get(j..j + 16) {
        kap |= (u16::from_le_bytes([lanjut[3], lanjut[4]]) as u32) << 16;
        let panjang = lanjut[5] as usize;
        j += 16;
        if kap & CLIENT_SECURE_CONNECTION != 0 {
            // Bagian 2 diakhiri NUL; scramble total 20 bita.
            let n2 = panjang.saturating_sub(8).max(13);
            let s2 = p.get(j..(j + n2).min(p.len())).unwrap_or(&[]);
            scramble.extend(s2.iter().take(12));
            j += n2;
        }
        if kap & CLIENT_PLUGIN_AUTH != 0 && j < p.len() {
            let (nama, _) = sampai_nol(p, j);
            plugin = String::from_utf8_lossy(nama).into_owned();
        }
    }
    Ok(Salam { scramble, plugin })
}

/// Masuk ke MySQL di 127.0.0.1:`port`. Galat berisi alasan yang bisa dicatat.
fn masuk(port: u16, pengguna: &str, sandi: &str, batas: Duration) -> Result<Sambungan, String> {
    let alamat = SocketAddr::from(([127, 0, 0, 1], port));
    let s = TcpStream::connect_timeout(&alamat, batas).map_err(|e| format!("tidak tersambung ke port {port}: {e}"))?;
    let _ = s.set_read_timeout(Some(batas));
    let _ = s.set_write_timeout(Some(batas));
    let _ = s.set_nodelay(true);
    let mut c = Sambungan { s, urut: 0 };
    let salam = urai_salam(&c.baca()?)?;
    let sandi_b = sandi.as_bytes();
    let mut plugin = salam.plugin.clone();
    let mut scramble = salam.scramble.clone();

    let auth = jawab(&plugin, sandi_b, &scramble)?;
    let mut r = Vec::new();
    let kap = CLIENT_LONG_PASSWORD | CLIENT_PROTOCOL_41 | CLIENT_SECURE_CONNECTION | CLIENT_PLUGIN_AUTH;
    r.extend_from_slice(&kap.to_le_bytes());
    r.extend_from_slice(&(16u32 << 20).to_le_bytes());
    r.push(33); // utf8_general_ci
    r.extend_from_slice(&[0u8; 23]);
    r.extend_from_slice(pengguna.as_bytes());
    r.push(0);
    r.push(auth.len() as u8);
    r.extend_from_slice(&auth);
    r.extend_from_slice(plugin.as_bytes());
    r.push(0);
    c.kirim(&r)?;

    let mut minta_kunci = false;
    for _ in 0..8 {
        let p = c.baca()?;
        match p.first() {
            Some(0x00) => return Ok(c),
            Some(0xFF) => return Err(galat(&p)),
            Some(0xFE) => {
                // AuthSwitchRequest: plugin baru + scramble baru.
                let (nama, i) = sampai_nol(&p, 1);
                plugin = String::from_utf8_lossy(nama).into_owned();
                let data = &p[i..];
                scramble = data.iter().take(20).copied().collect();
                let a = jawab(&plugin, sandi_b, &scramble)?;
                c.kirim(&a)?;
            }
            Some(0x01) if plugin == SHA2 && !minta_kunci => match p.get(1) {
                Some(3) => {} // fast auth berhasil; OK menyusul
                Some(4) => {
                    // Full auth tanpa TLS: minta kunci publik RSA server.
                    minta_kunci = true;
                    c.kirim(&[0x02])?;
                }
                _ => return Err("jawaban caching_sha2_password tidak dikenal".into()),
            },
            Some(0x01) if plugin == SHA2 => {
                // Kunci publik PEM: sandi+NUL di-XOR scramble, lalu RSA-OAEP.
                if scramble.is_empty() {
                    return Err("scramble server kosong".into());
                }
                let mut polos = sandi_b.to_vec();
                polos.push(0);
                let campur: Vec<u8> = polos.iter().enumerate().map(|(i, b)| b ^ scramble[i % scramble.len()]).collect();
                let sandi_rsa = rsa_oaep(&p[1..], &campur)?;
                c.kirim(&sandi_rsa)?;
            }
            _ => return Err("jawaban autentikasi tidak dikenal".into()),
        }
    }
    Err("autentikasi tidak selesai".into())
}

/// Jalankan satu pernyataan yang tidak mengembalikan baris.
pub fn jalankan(port: u16, pengguna: &str, sandi: &str, sql: &str) -> Result<(), String> {
    let mut c = masuk(port, pengguna, sandi, Duration::from_secs(5))?;
    c.urut = 0;
    let mut q = vec![COM_QUERY];
    q.extend_from_slice(sql.as_bytes());
    c.kirim(&q)?;
    let p = c.baca()?;
    match p.first() {
        Some(0x00) => Ok(()),
        Some(0xFF) => Err(galat(&p)),
        _ => Err("pernyataan itu mengembalikan hasil, bukan OK".into()),
    }
}

/// Minta MySQL berhenti dengan rapi (`SHUTDOWN`, MySQL 5.7.9+/MariaDB
/// 10.0.4+). Ok = permintaan diterima; pemanggil tetap menunggu prosesnya
/// keluar. Sambungan yang diputus server sesudah perintah terkirim juga
/// dianggap diterima - server yang sedang berhenti boleh tidak menjawab.
pub fn shutdown(port: u16, pengguna: &str, sandi: &str) -> Result<(), String> {
    let mut c = masuk(port, pengguna, sandi, Duration::from_secs(5))?;
    c.urut = 0;
    let mut q = vec![COM_QUERY];
    q.extend_from_slice(b"SHUTDOWN");
    c.kirim(&q)?;
    match c.baca() {
        Ok(p) if p.first() == Some(&0xFF) => Err(galat(&p)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod uji {
    use super::*;

    fn heks(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    // Vektor dihitung terpisah dengan SHA1/SHA256 .NET.
    #[test]
    fn jawaban_native_sesuai_rumus() {
        assert_eq!(heks(&jawab_native(b"rahasia", b"abcdefghijklmnopqrst")), "f80821c8757e447fa48676fe57b3dfb292f2140b");
        assert!(jawab_native(b"", b"abcdefghijklmnopqrst").is_empty());
    }

    #[test]
    fn jawaban_sha2_sesuai_rumus() {
        assert_eq!(
            heks(&jawab_sha2(b"rahasia", b"abcdefghijklmnopqrst")),
            "b15649bf6feaaffd684c0db0232f883e54d4fcb05f219192fcb2e4d52ae25564"
        );
        assert!(jawab_sha2(b"", b"abcdefghijklmnopqrst").is_empty());
    }

    fn salam_contoh(plugin: &str) -> Vec<u8> {
        let mut p = vec![10];
        p.extend_from_slice(b"8.0.30\0");
        p.extend_from_slice(&7u32.to_le_bytes());
        p.extend_from_slice(b"ABCDEFGH");
        p.push(0);
        let kap: u32 = CLIENT_LONG_PASSWORD | CLIENT_PROTOCOL_41 | CLIENT_SECURE_CONNECTION | CLIENT_PLUGIN_AUTH;
        p.extend_from_slice(&(kap as u16).to_le_bytes());
        p.push(255);
        p.extend_from_slice(&2u16.to_le_bytes());
        p.extend_from_slice(&((kap >> 16) as u16).to_le_bytes());
        p.push(21);
        p.extend_from_slice(&[0u8; 10]);
        p.extend_from_slice(b"IJKLMNOPQRST\0");
        p.extend_from_slice(plugin.as_bytes());
        p.push(0);
        p
    }

    #[test]
    fn salam_terurai() {
        let s = urai_salam(&salam_contoh(SHA2)).unwrap();
        assert_eq!(s.scramble, b"ABCDEFGHIJKLMNOPQRST");
        assert_eq!(s.plugin, SHA2);
        let s = urai_salam(&salam_contoh(NATIVE)).unwrap();
        assert_eq!(s.plugin, NATIVE);
    }

    #[test]
    fn salam_galat_dan_sampah_ditolak() {
        let mut err = vec![0xFF, 0x13, 0x04, b'#'];
        err.extend_from_slice(b"HY000Host tidak diizinkan");
        assert!(urai_salam(&err).unwrap_err().contains("1043"));
        assert!(urai_salam(b"HTTP/1.1 400").is_err());
        assert!(urai_salam(&[10, b'x', 0]).is_err());
    }

    #[test]
    fn port_tertutup_galat_bukan_panik() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        assert!(shutdown(port, "root", "").is_err());
    }
}

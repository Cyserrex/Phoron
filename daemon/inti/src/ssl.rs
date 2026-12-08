//! Fitur: HTTPS untuk situs lokal (SslTool.cs) - CA lokal dan sertifikat situs
//! lewat openssl.exe milik paket Apache, serta pemasangan CA ke Trusted Root.
//!
//! Daftar periksa (tiap butir kasus nyata di versi C#, dan punya uji):
//! - DUA sertifikat: CA lokal (phoron-ca.crt) yang dipercayai Windows, dan
//!   sertifikat situs (phoron.crt, CA:FALSE) yang ditandatangani CA itu. Dulu
//!   satu sertifikat self-signed ber-CA:TRUE: Firefox menolaknya selamanya
//!   (MOZILLA_PKIX_ERROR_CA_CERT_USED_AS_END_ENTITY).
//! - [`exists`] mensyaratkan CA juga: instalasi lama yang hanya punya
//!   phoron.crt model lama dibuatkan pasangan baru.
//! - CA yang sudah ada DIPAKAI ULANG, jadi kepercayaan yang sudah dipasang
//!   tetap berlaku; hanya sertifikat situs yang dibuat ulang.
//! - CA punya nameConstraints (kritis): hanya akhiran situs aktif, akhiran
//!   profil lain, "test", localhost, 127.0.0.1, ::1. pathlen:0 saja tidak
//!   membatasi nama - tanpa ini kunci CA di cakram cukup untuk memalsukan
//!   google.com yang diterima semua browser di mesin ini.
//! - CA tanpa batasan (buatan sebelum 1.39) atau yang tidak mencakup akhiran
//!   ini dibuang BESERTA kuncinya, lalu dibuat baru. Kecocokan per nama utuh:
//!   "test" tidak cocok dengan "testing".
//! - SAN wajib: localhost, 127.0.0.1, ::1, lalu NAMA TIAP SITUS satu per satu
//!   ([`nama_untuk_san`]). Bukan wildcard *.akhiran: mozilla::pkix menolak
//!   wildcard dengan kurang dari dua label sesudahnya, jadi *.test tidak
//!   pernah cocok di Firefox - dan sejak CA punya nameConstraints, SAN *.test
//!   membuat SELURUH sertifikat ditolak (SEC_ERROR_BAD_DER), localhost
//!   sekalipun. Nama yang tercakup dicatat di phoron-nama.txt; situs baru di
//!   luar daftar itu membuat sertifikat situs dibuat ulang (CA tetap).
//! - Ekstensi lewat berkas konfigurasi, bukan -addext (baru ada di OpenSSL
//!   1.1.1; paket Apache lama membawa 1.0.2).
//! - OPENSSL_CONF disetel ke berkas cnf kita: tanpa itu openssl bawaan Apache
//!   mencari config di jalur build-nya dan gagal membingungkan.
//! - Nomor seri acak, bukan -CAcreateserial: seri yang berulang sesudah CA
//!   dibuat ulang ditolak Firefox (SEC_ERROR_REUSED_ISSUER_AND_SERIAL).
//! - crt/key ditulis ke nama ".baru" lalu dipindah: Apache yang sedang jalan
//!   tidak boleh melihat pasangan crt/key yang tidak cocok. Tidak ada sisa.
//! - Sertifikat baru menandai config web berubah (perlu restart).
//! - "Sudah dipercaya" dibandingkan lewat sidik jari, bukan nama subjek, di
//!   gudang Root pengguna DAN mesin; jawabannya disinggahkan 20 detik dan
//!   dilupakan begitu CA dibuat atau dipasang.
//! - Pemasangan (certutil -addstore Root) butuh Administrator; sesudahnya akar
//!   Phoron lama (self-signed, O=Phoron Local Development, sidik jari lain)
//!   dibuang, gagal diam-diam.
//!
//! macOS (MAC.md):
//! - openssl dicari sendiri, TIDAK dari paket Apache (httpd Homebrew tidak
//!   membawanya): `<prefix Homebrew>/opt/openssl@3/bin/openssl`, lalu PATH,
//!   lalu `/usr/bin/openssl` (LibreSSL; semua opsi di sini didukungnya).
//!   Sertifikat juga dibuat untuk nginx - sertifikatnya sama.
//! - Sertifikat situs berlaku 825 hari, bukan 3650: macOS 10.15+ menolak
//!   sertifikat server TLS yang lebih panjang (Apple HT210176, juga untuk
//!   akar yang dipasang pengguna). Karena itu sertifikat situs yang tinggal
//!   30 hari dibuat ulang (CA tetap).
//! - CA dibaca langsung dari DER-nya (nameConstraints, masa berlaku), tanpa
//!   proses: [`der`].
//! - Percaya = `security add-trusted-cert -r trustRoot -k
//!   ~/Library/Keychains/login.keychain-db` (dialog sandi pengguna, tanpa
//!   root); "sudah dipercaya" = `security verify-cert` atas CA itu.
//! - cnf dan phoron-nama.txt ber-LF.

use crate::model::BinPackage;
use crate::paths;
use crate::protokol::Pesan;
use crate::shell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub fn crt_path() -> PathBuf {
    paths::etc_ssl().join("phoron.crt")
}

pub fn key_path() -> PathBuf {
    paths::etc_ssl().join("phoron.key")
}

pub fn ca_crt_path() -> PathBuf {
    paths::etc_ssl().join("phoron-ca.crt")
}

pub fn ca_key_path() -> PathBuf {
    paths::etc_ssl().join("phoron-ca.key")
}

/// Daftar nama situs yang tercakup sertifikat situs saat ini, satu per baris.
pub fn nama_path() -> PathBuf {
    paths::etc_ssl().join("phoron-nama.txt")
}

/// CA ikut disyaratkan: instalasi lama hanya punya phoron.crt model lama, dan
/// dengan begini pasangan baru dibuat pada penerapan berikutnya alih-alih terus
/// menyajikan sertifikat yang ditolak Firefox.
pub fn exists() -> bool {
    crt_path().is_file() && key_path().is_file() && ca_crt_path().is_file()
}

const ORGANISASI: &str = "Phoron Local Development";

/// openssl.exe ikut dalam paket Apache; tidak perlu unduhan terpisah.
#[cfg(windows)]
pub fn find_openssl(apache: Option<&BinPackage>) -> Option<PathBuf> {
    let p = Path::new(&apache?.path).join("bin").join("openssl.exe");
    p.is_file().then_some(p)
}

/// macOS: openssl tidak bergantung paket web server (`apache` diabaikan).
/// Urutan: openssl@3 Homebrew, PATH, lalu `/usr/bin/openssl` bawaan macOS.
#[cfg(unix)]
pub fn find_openssl(_apache: Option<&BinPackage>) -> Option<PathBuf> {
    #[cfg(test)]
    if uji::OPENSSL_DISEMBUNYIKAN.with(|t| t.get()) {
        return None;
    }
    calon_openssl().into_iter().find(|p| p.is_file())
}

/// Prefix Homebrew: `$HOMEBREW_PREFIX` bila ada (shell pengguna), lalu dua
/// prefix bawaannya - `/opt/homebrew` (Apple Silicon) dan `/usr/local`
/// (Intel). Tidak menjalankan `brew --prefix`: lambat (Ruby), dan daemon
/// dari LaunchAgent belum tentu punya `brew` di PATH.
#[cfg(unix)]
fn calon_openssl() -> Vec<PathBuf> {
    let mut prefix: Vec<PathBuf> = std::env::var_os("HOMEBREW_PREFIX")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .into_iter()
        .collect();
    for p in ["/opt/homebrew", "/usr/local"] {
        if !prefix.iter().any(|x| x == Path::new(p)) {
            prefix.push(PathBuf::from(p));
        }
    }
    let mut v = Vec::new();
    for p in &prefix {
        v.push(p.join("opt").join("openssl@3").join("bin").join("openssl"));
        v.push(p.join("opt").join("openssl").join("bin").join("openssl"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        v.extend(std::env::split_paths(&path).filter(|d| d.is_absolute()).map(|d| d.join("openssl")));
    }
    v.push(PathBuf::from("/usr/bin/openssl"));
    v
}

/// Masa berlaku sertifikat situs (hari). macOS membatasi 825 hari.
#[cfg(windows)]
const HARI_SITUS: u32 = 3650;
#[cfg(unix)]
const HARI_SITUS: u32 = 825;

/// Pesan saat openssl tidak ada.
#[cfg(windows)]
const TANPA_OPENSSL: &str = "openssl.exe tidak ditemukan di paket Apache yang dipilih.";
#[cfg(unix)]
const TANPA_OPENSSL: &str = "openssl tidak ditemukan (pasang lewat Homebrew: brew install openssl@3).";

/// Akhiran dirapikan: tanpa spasi, tanpa titik di tepi, huruf kecil; kosong = "test".
fn akhiran(s: &str) -> String {
    let t = s.trim();
    if t.is_empty() {
        "test".into()
    } else {
        t.trim_matches('.').to_lowercase()
    }
}

/// Nilai nameConstraints untuk CA baru. Akhiran profil lain ikut supaya
/// berganti profil tidak memaksa CA dibuat dan dipercayai ulang. "DNS:test"
/// mencakup test sendiri dan semua nama di bawahnya (RFC 5280 4.2.1.10).
pub fn batasan_nama<S: AsRef<str>>(suffix: &str, akhiran_lain: &[S]) -> String {
    let mut semua = vec![akhiran(suffix), "test".into(), "localhost".into()];
    semua.extend(akhiran_lain.iter().map(|a| a.as_ref()).filter(|a| !a.trim().is_empty()).map(akhiran));
    let mut unik: Vec<String> = Vec::new();
    for a in semua {
        if !unik.iter().any(|u| crate::teks::sama_abaikan_besar(u, &a)) {
            unik.push(a);
        }
    }
    let mut s = String::from("critical");
    for a in &unik {
        s.push_str(", permitted;DNS:");
        s.push_str(a);
    }
    s.push_str(", permitted;IP:127.0.0.1/255.255.255.255");
    s.push_str(", permitted;IP:0:0:0:0:0:0:0:1/FFFF:FFFF:FFFF:FFFF:FFFF:FFFF:FFFF:FFFF");
    s
}

/// Akhir baris cnf dan phoron-nama.txt: CRLF di Windows, LF di macOS.
#[cfg(windows)]
const EOL: &str = "\r\n";
#[cfg(unix)]
const EOL: &str = "\n";

fn baris(v: &[&str]) -> String {
    let mut s = String::new();
    for l in v {
        s.push_str(l);
        s.push_str(EOL);
    }
    s
}

/// Berkas konfigurasi openssl untuk CA.
pub fn isi_cnf_ca<S: AsRef<str>>(suffix: &str, akhiran_lain: &[S]) -> String {
    let o = format!("O = {ORGANISASI}");
    let nc = format!("nameConstraints = {}", batasan_nama(suffix, akhiran_lain));
    baris(&[
        "[req]",
        "default_bits = 2048",
        "prompt = no",
        "default_md = sha256",
        "distinguished_name = dn",
        "x509_extensions = ca",
        "",
        "[dn]",
        "C = ID",
        &o,
        "CN = Phoron Local CA",
        "",
        "[ca]",
        // pathlen:0 - hanya boleh menandatangani sertifikat situs, bukan CA lain.
        "basicConstraints = critical, CA:TRUE, pathlen:0",
        "keyUsage = critical, keyCertSign, cRLSign",
        "subjectKeyIdentifier = hash",
        &nc,
    ])
}

/// Nama situs yang masuk SAN, padanan `SslTool.NamaUntukSan`: huruf kecil,
/// tanpa titik di tepi, hanya [a-z0-9.-] dengan label tidak kosong dan tidak
/// diawali/diakhiri '-', dan harus BERADA DI BAWAH salah satu akhiran yang
/// diizinkan batasan nama CA (akhiran aktif, "test", akhiran profil lain).
/// Satu nama di luar batasan membuat Firefox menolak seluruh sertifikat.
/// "localhost" dibuang (selalu ada sebagai DNS.1). Unik, urut ordinal.
pub fn nama_untuk_san<S: AsRef<str>>(suffix: &str, akhiran_lain: &[S], nama: &[String]) -> Vec<String> {
    let mut izin = vec![akhiran(suffix), "test".to_string()];
    izin.extend(akhiran_lain.iter().map(|a| a.as_ref()).filter(|a| !a.trim().is_empty()).map(akhiran));
    let mut hasil: Vec<String> = Vec::new();
    for n in nama {
        let n = n.trim().trim_matches('.').to_lowercase();
        if n.is_empty() || n == "localhost" {
            continue;
        }
        if !n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.') {
            continue;
        }
        if n.split('.').any(|l| l.is_empty() || l.starts_with('-') || l.ends_with('-')) {
            continue;
        }
        let di_bawah = izin.iter().any(|a| n.len() > a.len() + 1 && n.ends_with(&format!(".{a}")));
        if di_bawah && !hasil.contains(&n) {
            hasil.push(n);
        }
    }
    hasil.sort();
    hasil
}

/// Semua nama ini sudah ada di sertifikat situs sekarang (menurut
/// phoron-nama.txt). Berkas yang tidak ada = belum tercakup: sertifikat dari
/// versi sebelum 1.42.6 masih ber-SAN *.test dan harus diganti.
pub fn nama_tercakup(nama: &[String]) -> bool {
    let Ok(isi) = std::fs::read_to_string(nama_path()) else { return false };
    let ada: Vec<&str> = isi.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    nama.iter().all(|n| ada.contains(&n.as_str()))
}

/// Berkas konfigurasi openssl untuk sertifikat situs (CSR + ekstensi "leaf").
/// `nama` sudah disaring [`nama_untuk_san`].
pub fn isi_cnf_situs(nama: &[String]) -> String {
    let o = format!("O = {ORGANISASI}");
    let alt: Vec<String> = nama.iter().enumerate().map(|(i, n)| format!("DNS.{} = {n}", i + 2)).collect();
    let mut v: Vec<&str> = vec![
        "[req]",
        "default_bits = 2048",
        "prompt = no",
        "default_md = sha256",
        "distinguished_name = dn",
        "",
        "[dn]",
        "C = ID",
        o.as_str(),
        "CN = localhost",
        "",
        "[leaf]",
        "basicConstraints = critical, CA:FALSE",
        "keyUsage = critical, digitalSignature, keyEncipherment",
        "extendedKeyUsage = serverAuth",
        "subjectKeyIdentifier = hash",
        "authorityKeyIdentifier = keyid",
        "subjectAltName = @alt",
        "",
        "[alt]",
        "DNS.1 = localhost",
    ];
    v.extend(alt.iter().map(String::as_str));
    v.extend(["IP.1 = 127.0.0.1", "IP.2 = ::1"]);
    baris(&v)
}

fn jalankan_openssl(openssl: &Path, cnf: &Path, args: &str) -> shell::RunResult {
    let mut env = HashMap::new();
    env.insert("OPENSSL_CONF".to_string(), cnf.to_string_lossy().into_owned());
    let kerja = openssl.parent().map(Path::to_path_buf);
    shell::run(&openssl.to_string_lossy(), args, kerja.as_deref(), 120_000, Some(&env), None)
        .unwrap_or_else(|e| shell::RunResult { exit_code: -1, stderr: e.to_string(), ..Default::default() })
}

fn tambah(p: &Path, akhir: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(akhir);
    PathBuf::from(s)
}

/// 16 digit heksadesimal acak untuk nomor seri.
#[cfg(windows)]
fn seri_acak() -> String {
    use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut b = [0u8; 8];
    let st = unsafe { BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), 8, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if st != 0 {
        // Sangat tidak mungkin; waktu nano tetap jauh dari seri berulang.
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        b = (n as u64).to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// 16 digit heksadesimal acak untuk nomor seri (macOS: /dev/urandom).
#[cfg(unix)]
fn seri_acak() -> String {
    use std::io::Read;
    let mut b = [0u8; 8];
    let ok = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).is_ok();
    if !ok {
        // Sangat tidak mungkin; waktu nano tetap jauh dari seri berulang.
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        b = (n as u64).to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn ganti_berkas(sumber: &Path, tujuan: &Path) -> std::io::Result<()> {
    if tujuan.exists() {
        std::fs::remove_file(tujuan)?;
    }
    std::fs::rename(sumber, tujuan)
}

/// Buat sertifikat situs untuk localhost, loopback, dan `nama_situs` (disaring
/// [`nama_untuk_san`]), ditandatangani CA lokal. CA yang sudah ada (dan
/// mencakup akhiran ini) dipakai ulang.
pub fn generate<S: AsRef<str>>(
    apache: Option<&BinPackage>,
    suffix: &str,
    akhiran_lain: &[S],
    nama_situs: &[String],
) -> Result<(), Pesan> {
    let Some(openssl) = find_openssl(apache) else {
        return Err(Pesan::baru(TANPA_OPENSSL));
    };
    let suffix = akhiran(suffix);
    let ssl = paths::etc_ssl();
    let _ = std::fs::create_dir_all(&ssl);
    let (ca_crt, ca_key, crt, key) = (ca_crt_path(), ca_key_path(), crt_path(), key_path());

    // Kunci CA lama yang tidak dibatasi itulah yang berbahaya: siapa pun yang
    // bisa membacanya bisa menerbitkan sertifikat apa saja yang dipercaya
    // seluruh mesin. Tanpa kunci, akar lamanya di Trusted Root tidak bisa
    // menandatangani apa pun lagi, dan trust() berikutnya membuangnya.
    if ca_crt.exists() && !ca_mencakup(&suffix) {
        let _ = std::fs::remove_file(&ca_key);
        let _ = std::fs::remove_file(&ca_crt);
    }
    let tmp = paths::tmp();

    if !ca_crt.exists() || !ca_key.exists() {
        let ca_cnf = tmp.join("phoron-ca.cnf");
        if let Err(e) = std::fs::write(&ca_cnf, isi_cnf_ca(&suffix, akhiran_lain)) {
            return Err(Pesan::dengan("openssl gagal membuat CA: {0}", &[&e.to_string()]));
        }
        let res = jalankan_openssl(
            &openssl,
            &ca_cnf,
            &format!(
                "req -x509 -nodes -days 3650 -newkey rsa:2048 -keyout \"{}\" -out \"{}\" -config \"{}\"",
                ca_key.display(),
                ca_crt.display(),
                ca_cnf.display()
            ),
        );
        // CA baru: jawaban "sudah dipercaya" yang tersimpan menyangkut CA lain.
        lupakan_kepercayaan();
        if !ca_crt.exists() || !ca_key.exists() {
            return Err(Pesan::dengan("openssl gagal membuat CA: {0}", &[&res.all()]));
        }
    }

    let cnf = tmp.join("phoron-ssl.cnf");
    let csr = tmp.join("phoron.csr");
    let nama = nama_untuk_san(&suffix, akhiran_lain, nama_situs);
    if let Err(e) = std::fs::write(&cnf, isi_cnf_situs(&nama)) {
        return Err(Pesan::dengan("openssl gagal: {0}", &[&e.to_string()]));
    }

    let crt_baru = tambah(&crt, ".baru");
    let key_baru = tambah(&key, ".baru");
    for f in [&crt_baru, &key_baru, &csr] {
        let _ = std::fs::remove_file(f);
    }

    let res = jalankan_openssl(
        &openssl,
        &cnf,
        &format!(
            "req -new -nodes -newkey rsa:2048 -keyout \"{}\" -out \"{}\" -config \"{}\"",
            key_baru.display(),
            csr.display(),
            cnf.display()
        ),
    );
    if !key_baru.exists() || !csr.exists() {
        return Err(Pesan::dengan("openssl gagal: {0}", &[&res.all()]));
    }

    let res = jalankan_openssl(
        &openssl,
        &cnf,
        &format!(
            "x509 -req -sha256 -days {HARI_SITUS} -in \"{}\" -CA \"{}\" -CAkey \"{}\" -set_serial 0x{} -extfile \"{}\" -extensions leaf -out \"{}\"",
            csr.display(),
            ca_crt.display(),
            ca_key.display(),
            seri_acak(),
            cnf.display(),
            crt_baru.display()
        ),
    );
    let _ = std::fs::remove_file(&csr);
    if !crt_baru.exists() {
        let _ = std::fs::remove_file(&key_baru);
        return Err(Pesan::dengan("openssl gagal: {0}", &[&res.all()]));
    }

    if let Err(e) = ganti_berkas(&key_baru, &key).and_then(|_| ganti_berkas(&crt_baru, &crt)) {
        return Err(Pesan::dengan("Sertifikat tidak bisa disimpan: {0}", &[&e.to_string()]));
    }
    // Gagal menulis daftar ini hanya berarti sertifikat dibuat ulang lagi pada
    // penerapan berikutnya - tidak ada yang rusak.
    let refs: Vec<&str> = nama.iter().map(String::as_str).collect();
    let _ = std::fs::write(nama_path(), baris(&refs));
    crate::tulis::tandai_web_berubah();
    Ok(())
}

/// Hasil [`pastikan`], padanan `Engine.PastikanSertifikat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HasilPastikan {
    /// Sudah ada dan mencakup akhiran, atau tidak bisa/tidak perlu dibuat
    /// (nginx, tanpa Apache, paket tanpa openssl - diam saja).
    TidakPerlu,
    /// Sertifikat dibuat pertama kali.
    Dibuat,
    /// CA lama diganti; kepercayaannya hilang, pengguna perlu "Percayai" lagi.
    CaDiganti,
    /// Hanya sertifikat situs yang dibuat ulang karena ada nama situs baru
    /// (CA tetap, kepercayaan tetap) - tidak perlu diberitahukan.
    Diperbarui,
    Gagal(Pesan),
}

/// Buat sertifikat bila perlu. Tanpa ini HTTPS mati total dan browser hanya
/// bilang "tidak dapat tersambung" (Firefox kerap menaikkan http ke https).
pub fn pastikan<S: AsRef<str>>(
    apache: Option<&BinPackage>,
    web_server: &str,
    suffix: &str,
    akhiran_lain: &[S],
    nama_situs: &[String],
) -> HasilPastikan {
    let dasar = perlu_dibuat(suffix);
    if !dasar && nama_tercakup(&nama_untuk_san(suffix, akhiran_lain, nama_situs)) && !situs_segera_habis() {
        return HasilPastikan::TidakPerlu;
    }
    if tanpa_pembuat(apache, web_server) {
        return HasilPastikan::TidakPerlu;
    }
    let ganti_ca = ca_crt_path().is_file() && !ca_mencakup(suffix);
    match generate(apache, suffix, akhiran_lain, nama_situs) {
        Err(p) => HasilPastikan::Gagal(p),
        Ok(()) if ganti_ca => HasilPastikan::CaDiganti,
        Ok(()) if !dasar => HasilPastikan::Diperbarui,
        Ok(()) => HasilPastikan::Dibuat,
    }
}

/// Windows: sertifikat dibuat openssl.exe milik paket Apache, dan hanya
/// untuk Apache.
#[cfg(windows)]
fn tanpa_pembuat(apache: Option<&BinPackage>, web_server: &str) -> bool {
    apache.is_none() || web_server == "nginx" || find_openssl(apache).is_none()
}

/// macOS: openssl tidak bergantung paket web server, dan nginx memakai
/// sertifikat yang sama.
#[cfg(unix)]
fn tanpa_pembuat(_apache: Option<&BinPackage>, _web_server: &str) -> bool {
    find_openssl(None).is_none()
}

/// Windows: sertifikat situs 3650 hari, tidak pernah diperbarui karena umur.
#[cfg(windows)]
fn situs_segera_habis() -> bool {
    false
}

/// macOS: sertifikat situs (825 hari) yang habis dalam 30 hari dibuat ulang.
/// Sertifikat yang tak terbaca TIDAK dianggap habis - pembacaan yang gagal
/// tidak boleh membuat sertifikat dibuat ulang di tiap penerapan.
#[cfg(unix)]
fn situs_segera_habis() -> bool {
    let batas = crate::waktu::Saat::sekarang().detik + 30 * 86_400;
    der::muat(&crt_path()).and_then(|s| s.berlaku_sampai).is_some_and(|t| t < batas)
}

// ------------------------------------------------------------ CryptoAPI

/// macOS: pengganti CryptoAPI untuk yang dibaca dari berkas sertifikat,
/// lewat pengurai DER [`der`] (nama modul sama supaya pemanggilnya satu).
#[cfg(unix)]
mod capi {
    use std::path::Path;

    pub struct Sert(super::der::Sertifikat);

    pub fn muat(path: &Path) -> Option<Sert> {
        super::der::muat(path).map(Sert)
    }

    pub fn dns_diizinkan(c: &Sert) -> Option<Vec<String>> {
        c.0.dns_diizinkan.clone()
    }
}

/// Pengurai X.509 DER secukupnya: nama DNS "permitted" di nameConstraints
/// dan akhir masa berlaku. Dipakai di macOS; di Windows hanya dalam uji,
/// sebagai pembanding hasil CryptoAPI.
///
/// Yang dibaca (RFC 5280): Certificate ::= SEQUENCE { tbsCertificate, ... };
/// tbsCertificate ::= SEQUENCE { [0] version OPSIONAL, serialNumber,
/// signature, issuer, validity, subject, subjectPublicKeyInfo, [1], [2],
/// [3] extensions }; NameConstraints (2.5.29.30) ::= SEQUENCE {
/// permittedSubtrees [0] GeneralSubtrees, ... }; dNSName = [2] IA5String.
#[cfg(any(unix, test))]
pub(crate) mod der {
    use std::path::Path;

    pub struct Sertifikat {
        /// Seperti `capi::dns_diizinkan` Windows: None bila tanpa ekstensi
        /// nameConstraints; daftar kosong bila ekstensinya tak terurai.
        pub dns_diizinkan: Option<Vec<String>>,
        /// notAfter, detik Unix (UTC).
        pub berlaku_sampai: Option<i64>,
    }

    /// OID 2.5.29.30 (id-ce-nameConstraints), isi DER-nya.
    const OID_NAME_CONSTRAINTS: &[u8] = &[0x55, 0x1D, 0x1E];

    /// PEM (keluaran openssl) atau DER.
    pub fn muat(path: &Path) -> Option<Sertifikat> {
        urai(&ke_der(&std::fs::read(path).ok()?)?)
    }

    fn ke_der(b: &[u8]) -> Option<Vec<u8>> {
        const AWAL: &str = "-----BEGIN CERTIFICATE-----";
        if !b.windows(10).any(|w| w == b"-----BEGIN") {
            return Some(b.to_vec());
        }
        let t = String::from_utf8_lossy(b);
        let i = t.find(AWAL)? + AWAL.len();
        let j = t[i..].find("-----END")?;
        crate::rahasia::dari_base64(&t[i..i + j])
    }

    /// Satu TLV: (tag, isi, sisa). Tag satu byte (cukup untuk X.509),
    /// panjang bentuk pendek atau panjang sampai 4 byte.
    fn tlv(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
        let (&tag, b) = b.split_first()?;
        let (&n0, mut b) = b.split_first()?;
        let n = if n0 < 0x80 {
            n0 as usize
        } else {
            let k = (n0 & 0x7F) as usize;
            if k == 0 || k > 4 || b.len() < k {
                return None;
            }
            let n = b[..k].iter().fold(0usize, |a, &x| a << 8 | x as usize);
            b = &b[k..];
            n
        };
        (b.len() >= n).then(|| (tag, &b[..n], &b[n..]))
    }

    /// Anak-anak sebuah SEQUENCE/SET: (tag, isi). Berhenti di TLV rusak.
    fn anak(mut b: &[u8]) -> Vec<(u8, &[u8])> {
        let mut v = Vec::new();
        while let Some((t, isi, sisa)) = tlv(b) {
            v.push((t, isi));
            b = sisa;
        }
        v
    }

    pub fn urai(der: &[u8]) -> Option<Sertifikat> {
        let (0x30, sert, _) = tlv(der)? else { return None };
        let (0x30, tbs, _) = tlv(sert)? else { return None };
        let el = anak(tbs);
        let awal = usize::from(el.first()?.0 == 0xA0);
        // serialNumber, signature, issuer, lalu validity.
        let (t, validity) = *el.get(awal + 3)?;
        if t != 0x30 {
            return None;
        }
        let berlaku_sampai = anak(validity).get(1).and_then(|&(t, i)| waktu(t, i));
        let mut dns_diizinkan = None;
        if let Some(&(_, eks)) = el.iter().find(|e| e.0 == 0xA3) {
            if let Some((0x30, daftar, _)) = tlv(eks) {
                for (_, e) in anak(daftar) {
                    let bagian = anak(e);
                    if bagian.first() != Some(&(0x06, OID_NAME_CONSTRAINTS)) {
                        continue;
                    }
                    // critical (BOOLEAN) opsional, lalu OCTET STRING berisi nilainya.
                    let nilai = bagian.iter().find(|b| b.0 == 0x04).map(|b| b.1).unwrap_or_default();
                    dns_diizinkan = Some(dns_dari_batasan(nilai));
                }
            }
        }
        Some(Sertifikat { dns_diizinkan, berlaku_sampai })
    }

    fn dns_dari_batasan(b: &[u8]) -> Vec<String> {
        let mut hasil = Vec::new();
        let Some((0x30, nc, _)) = tlv(b) else { return hasil };
        for (t, subtrees) in anak(nc) {
            // [0] permittedSubtrees; [1] excludedSubtrees dilewati.
            if t != 0xA0 {
                continue;
            }
            for (t, st) in anak(subtrees) {
                if t != 0x30 {
                    continue;
                }
                if let Some((0x82, nama, _)) = tlv(st) {
                    hasil.push(String::from_utf8_lossy(nama).into_owned());
                }
            }
        }
        hasil
    }

    /// UTCTime (YYMMDDHHMMSSZ, tahun < 50 = 20xx) atau GeneralizedTime
    /// (YYYYMMDDHHMMSSZ) ke detik Unix.
    fn waktu(tag: u8, b: &[u8]) -> Option<i64> {
        let s = std::str::from_utf8(b).ok()?.strip_suffix('Z')?;
        if !s.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let (thn, sisa): (i64, &str) = match (tag, s.len()) {
            (0x17, 12) => {
                let y: i64 = s[..2].parse().ok()?;
                (if y >= 50 { 1900 + y } else { 2000 + y }, &s[2..])
            }
            (0x18, 14) => (s[..4].parse().ok()?, &s[4..]),
            _ => return None,
        };
        let n = |i: usize| sisa[i..i + 2].parse::<u32>().ok();
        let hari = crate::waktu::hari_dari_sipil(thn, n(0)?, n(2)?);
        Some(hari * 86_400 + i64::from(n(4)?) * 3600 + i64::from(n(6)?) * 60 + i64::from(n(8)?))
    }

    #[cfg(test)]
    pub(crate) fn waktu_uji(tag: u8, s: &str) -> Option<i64> {
        waktu(tag, s.as_bytes())
    }
}

#[cfg(windows)]
mod capi {
    use std::path::Path;
    use windows_sys::Win32::Security::Cryptography::*;

    pub const ENC: u32 = X509_ASN_ENCODING | PKCS_7_ASN_ENCODING;
    const CERT_ALT_NAME_DNS_NAME: u32 = 3;

    /// Konteks sertifikat yang dibebaskan otomatis.
    pub struct Sert(pub *mut CERT_CONTEXT);

    impl Drop for Sert {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CertFreeCertificateContext(self.0) };
            }
        }
    }

    /// PEM (openssl) atau DER.
    pub fn muat(path: &Path) -> Option<Sert> {
        let b = std::fs::read(path).ok()?;
        let der = if b.windows(10).any(|w| w == b"-----BEGIN") {
            let w: Vec<u16> = String::from_utf8_lossy(&b).encode_utf16().collect();
            let mut n = 0u32;
            let ok = unsafe {
                CryptStringToBinaryW(w.as_ptr(), w.len() as u32, CRYPT_STRING_BASE64HEADER, std::ptr::null_mut(), &mut n, std::ptr::null_mut(), std::ptr::null_mut())
            };
            if ok == 0 || n == 0 {
                return None;
            }
            let mut d = vec![0u8; n as usize];
            let ok = unsafe {
                CryptStringToBinaryW(w.as_ptr(), w.len() as u32, CRYPT_STRING_BASE64HEADER, d.as_mut_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut())
            };
            if ok == 0 {
                return None;
            }
            d.truncate(n as usize);
            d
        } else {
            b
        };
        let c = unsafe { CertCreateCertificateContext(ENC, der.as_ptr(), der.len() as u32) };
        (!c.is_null()).then_some(Sert(c))
    }

    pub fn sidik_jari(c: *const CERT_CONTEXT) -> Option<Vec<u8>> {
        let mut n = 0u32;
        unsafe {
            if CertGetCertificateContextProperty(c, CERT_SHA1_HASH_PROP_ID, std::ptr::null_mut(), &mut n) == 0 {
                return None;
            }
            let mut v = vec![0u8; n as usize];
            if CertGetCertificateContextProperty(c, CERT_SHA1_HASH_PROP_ID, v.as_mut_ptr().cast(), &mut n) == 0 {
                return None;
            }
            v.truncate(n as usize);
            Some(v)
        }
    }

    /// Nama DNS di subtree "permitted" nameConstraints; None bila CA tidak
    /// punya ekstensi itu sama sekali.
    pub fn dns_diizinkan(c: &Sert) -> Option<Vec<String>> {
        unsafe {
            let info = &*(*c.0).pCertInfo;
            let ext = CertFindExtension(szOID_NAME_CONSTRAINTS, info.cExtension, info.rgExtension);
            if ext.is_null() {
                return None;
            }
            let ext = &*ext;
            let mut p: *mut CERT_NAME_CONSTRAINTS_INFO = std::ptr::null_mut();
            let mut n = 0u32;
            let ok = CryptDecodeObjectEx(
                ENC,
                X509_NAME_CONSTRAINTS,
                ext.Value.pbData,
                ext.Value.cbData,
                CRYPT_DECODE_ALLOC_FLAG,
                std::ptr::null(),
                (&mut p as *mut *mut CERT_NAME_CONSTRAINTS_INFO).cast(),
                &mut n,
            );
            if ok == 0 || p.is_null() {
                return Some(Vec::new());
            }
            let nc = &*p;
            let mut hasil = Vec::new();
            for i in 0..nc.cPermittedSubtree as usize {
                let st = &*nc.rgPermittedSubtree.add(i);
                if st.Base.dwAltNameChoice == CERT_ALT_NAME_DNS_NAME {
                    let w = st.Base.Anonymous.pwszDNSName;
                    if !w.is_null() {
                        let mut len = 0;
                        while *w.add(len) != 0 {
                            len += 1;
                        }
                        hasil.push(String::from_utf16_lossy(std::slice::from_raw_parts(w, len)));
                    }
                }
            }
            windows_sys::Win32::Foundation::LocalFree(p.cast());
            Some(hasil)
        }
    }

    pub fn buka_root(mesin: bool, tulis: bool) -> HCERTSTORE {
        let lokasi = if mesin { CERT_SYSTEM_STORE_LOCAL_MACHINE } else { CERT_SYSTEM_STORE_CURRENT_USER };
        let mut flags = lokasi | CERT_STORE_OPEN_EXISTING_FLAG;
        if !tulis {
            flags |= CERT_STORE_READONLY_FLAG;
        }
        let nama: Vec<u16> = "Root".encode_utf16().chain(Some(0)).collect();
        unsafe { CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, flags, nama.as_ptr().cast()) }
    }

    pub fn ada_di(store: HCERTSTORE, sidik: &[u8]) -> bool {
        let blob = CRYPT_INTEGER_BLOB { cbData: sidik.len() as u32, pbData: sidik.as_ptr() as *mut u8 };
        unsafe {
            let c = CertFindCertificateInStore(store, ENC, 0, CERT_FIND_SHA1_HASH, (&blob as *const CRYPT_INTEGER_BLOB).cast(), std::ptr::null());
            if c.is_null() {
                return false;
            }
            CertFreeCertificateContext(c);
            true
        }
    }

    pub fn subjek(c: *const CERT_CONTEXT) -> String {
        unsafe {
            let info = &*(*c).pCertInfo;
            let n = CertNameToStrW(ENC, &info.Subject, CERT_X500_NAME_STR, std::ptr::null_mut(), 0);
            if n <= 1 {
                return String::new();
            }
            let mut w = vec![0u16; n as usize];
            CertNameToStrW(ENC, &info.Subject, CERT_X500_NAME_STR, w.as_mut_ptr(), n);
            String::from_utf16_lossy(&w[..n as usize - 1])
        }
    }

    pub fn self_signed(c: *const CERT_CONTEXT) -> bool {
        unsafe {
            let info = &*(*c).pCertInfo;
            CertCompareCertificateName(ENC, &info.Subject, &info.Issuer) != 0
        }
    }
}

/// Apakah daftar DNS batasan memuat akhiran ini, per nama utuh.
pub fn batasan_memuat<S: AsRef<str>>(dns: &[S], suffix: &str) -> bool {
    dns.iter().any(|d| crate::teks::sama_abaikan_besar(d.as_ref().trim_start_matches('.'), suffix))
}

/// DNS "permitted" di nameConstraints CA yang ada; None bila tidak ada CA
/// atau CA tanpa batasan.
pub fn batasan_ca() -> Option<Vec<String>> {
    capi::dns_diizinkan(&capi::muat(&ca_crt_path())?)
}

/// CA yang ada punya batasan nama dan batasan itu mencakup akhiran ini.
/// CA tanpa batasan sama sekali selalu false.
pub fn ca_mencakup(suffix: &str) -> bool {
    batasan_ca().is_some_and(|d| batasan_memuat(&d, &akhiran(suffix)))
}

/// Sertifikat perlu dibuat (ulang) untuk akhiran ini.
pub fn perlu_dibuat(suffix: &str) -> bool {
    !exists() || !ca_mencakup(suffix)
}

// ------------------------------------------------------------ Kepercayaan

/// Menelusuri gudang Root berarti membaca ratusan sertifikat, dua gudang
/// sekaligus, dan Beranda menanyakannya beberapa kali per penyegaran.
static PERCAYA: Mutex<Option<(bool, Instant)>> = Mutex::new(None);
const UMUR_PERCAYA: Duration = Duration::from_secs(20);

/// Lupakan jawaban [`is_trusted`] yang tersimpan.
pub fn lupakan_kepercayaan() {
    *PERCAYA.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// CA sudah terpasang di Trusted Root (pengguna atau mesin)? Lewat sidik jari:
/// sertifikat lama bersubjek sama tapi berkunci lain tetap diperingatkan browser.
pub fn is_trusted() -> bool {
    if !exists() {
        return false;
    }
    let mut g = PERCAYA.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((v, t)) = *g {
        if t.elapsed() < UMUR_PERCAYA {
            return v;
        }
    }
    let v = hitung_kepercayaan();
    *g = Some((v, Instant::now()));
    v
}

/// macOS: CA dinilai lewat `security verify-cert` - lolos hanya bila rantai
/// berakhir di akar yang DIPERCAYA (pengaturan kepercayaan pengguna atau
/// sistem), bukan sekadar ada di keychain. `-l`: daunnya memang sertifikat
/// CA (tanpa itu sertifikat ber-CA:TRUE ditolak sebagai daun); `-L`: tanpa
/// jaringan; `-q`: senyap; kebijakan `basic` karena yang dinilai akarnya,
/// bukan sertifikat server (kebijakan `ssl` ikut menuntut syarat daun TLS).
#[cfg(unix)]
fn hitung_kepercayaan() -> bool {
    let ca = ca_crt_path().to_string_lossy().into_owned();
    jalankan_security(&["verify-cert", "-c", &ca, "-p", "basic", "-l", "-L", "-q"], 15_000).ok()
}

/// Jalankan `/usr/bin/security` dengan argumen terpisah (dikutip untuk
/// pemecah kata `shell::run`, jadi jalur berspasi tetap utuh).
#[cfg(unix)]
fn jalankan_security(args: &[&str], batas_ms: i64) -> shell::RunResult {
    let args: Vec<String> = args.iter().map(|a| crate::tulis::kutip_sh(a)).collect();
    shell::run("/usr/bin/security", &args.join(" "), None, batas_ms, None, None)
        .unwrap_or_else(|e| shell::RunResult { exit_code: -1, stderr: e.to_string(), ..Default::default() })
}

/// Keychain login pengguna (`login.keychain-db` sejak macOS 10.12; nama
/// lama `login.keychain`). None = biarkan `security` memakai keychain bawaan.
#[cfg(unix)]
fn keychain_login() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    let d = Path::new(&home).join("Library").join("Keychains");
    ["login.keychain-db", "login.keychain"].into_iter().map(|n| d.join(n)).find(|p| p.is_file())
}

/// Percayai CA Phoron untuk pengguna ini: `security add-trusted-cert -r
/// trustRoot -k ~/Library/Keychains/login.keychain-db <ca>`. Tanpa root;
/// macOS sendiri menampilkan dialog sandi pengguna (pengaturan kepercayaan
/// domain pengguna), jadi harus dari proses di sesi GUI pengguna. Cukup
/// untuk Safari dan Chrome; Firefox memakai gudangnya sendiri kecuali
/// `security.enterprise_roots.enabled` (bawaan menyala sejak Firefox 120).
#[cfg(unix)]
pub fn percayai_ca() -> Result<(), Pesan> {
    if !exists() {
        return Err(Pesan::baru("Sertifikat belum dibuat."));
    }
    let ca = ca_crt_path().to_string_lossy().into_owned();
    let kc = keychain_login().map(|p| p.to_string_lossy().into_owned());
    let mut args = vec!["add-trusted-cert", "-r", "trustRoot"];
    if let Some(kc) = &kc {
        args.extend(["-k", kc.as_str()]);
    }
    args.push(&ca);
    // Menunggu pengguna mengetik sandi di dialog.
    let res = jalankan_security(&args, 180_000);
    // Pengaturan kepercayaannya baru saja (mungkin) berubah.
    lupakan_kepercayaan();
    if !res.ok() {
        return Err(Pesan::dengan("security gagal: {0}", &[&res.all()]));
    }
    Ok(())
}

#[cfg(windows)]
fn hitung_kepercayaan() -> bool {
    let Some(sidik) = capi::muat(&ca_crt_path()).and_then(|c| capi::sidik_jari(c.0)) else {
        return false;
    };
    for mesin in [false, true] {
        let store = capi::buka_root(mesin, false);
        if store.is_null() {
            continue;
        }
        let ada = capi::ada_di(store, &sidik);
        unsafe { windows_sys::Win32::Security::Cryptography::CertCloseStore(store, 0) };
        if ada {
            return true;
        }
    }
    false
}

/// Pasang CA ke keychain login macOS ([`percayai_ca`]); tanpa hak root.
/// Pemeriksaan "Sertifikat belum dibuat." tetap lebih dulu, sama dengan
/// Windows. Akar Phoron lama tidak ada di macOS, jadi tidak ada yang dibuang.
#[cfg(unix)]
pub fn trust() -> Result<(), Pesan> {
    percayai_ca()
}

/// Pasang CA ke Trusted Root Windows. Butuh hak Administrator.
#[cfg(windows)]
pub fn trust() -> Result<(), Pesan> {
    if !exists() {
        return Err(Pesan::baru("Sertifikat belum dibuat."));
    }
    if !crate::tulis::is_admin() {
        return Err(Pesan::baru("Perlu menjalankan Phoron sebagai Administrator."));
    }
    let res = shell::run(
        "certutil.exe",
        &format!("-addstore -f Root \"{}\"", ca_crt_path().display()),
        Some(&paths::root()),
        60_000,
        None,
        None,
    )
    .unwrap_or_else(|e| shell::RunResult { exit_code: -1, stderr: e.to_string(), ..Default::default() });
    // Gudangnya baru saja berubah.
    lupakan_kepercayaan();
    if !res.ok() {
        return Err(Pesan::dengan("certutil gagal: {0}", &[&res.all()]));
    }
    buang_akar_lama();
    Ok(())
}

/// Buang akar Phoron lama dari Trusted Root: self-signed, O=Phoron Local
/// Development, dan bukan CA yang sekarang. Gagal diam-diam - bersih-bersih,
/// bukan syarat HTTPS jalan.
#[cfg(windows)]
fn buang_akar_lama() {
    use windows_sys::Win32::Security::Cryptography::*;
    let Some(sidik) = capi::muat(&ca_crt_path()).and_then(|c| capi::sidik_jari(c.0)) else {
        return;
    };
    let tanda = format!("O={ORGANISASI}");
    for mesin in [true, false] {
        let store = capi::buka_root(mesin, true);
        if store.is_null() {
            continue;
        }
        unsafe {
            let mut c: *mut CERT_CONTEXT = std::ptr::null_mut();
            loop {
                c = CertEnumCertificatesInStore(store, c);
                if c.is_null() {
                    break;
                }
                let milik = capi::self_signed(c) && capi::subjek(c).contains(&tanda);
                if milik && capi::sidik_jari(c).is_some_and(|s| s != sidik) {
                    // Hapus salinannya: CertDeleteCertificateFromStore selalu
                    // membebaskan konteks yang diberikan, sedangkan `c` masih
                    // dipakai untuk melanjutkan penelusuran.
                    CertDeleteCertificateFromStore(CertDuplicateCertificateContext(c));
                }
            }
            CertCloseStore(store, 0);
        }
    }
}

#[cfg(test)]
pub(crate) mod uji {
    use super::*;
    use crate::model::BinKind;

    #[cfg(unix)]
    std::thread_local! {
        /// Uji "tanpa openssl" di macOS, tempat /usr/bin/openssl selalu ada.
        pub(crate) static OPENSSL_DISEMBUNYIKAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// macOS: openssl tidak dari paket Apache; paket tiruan cukup sebagai
    /// argumen. None bila mesin ini tidak punya openssl sama sekali.
    #[cfg(unix)]
    pub(crate) fn apache_uji() -> Option<BinPackage> {
        find_openssl(None)?;
        Some(BinPackage::baru(BinKind::Apache, "httpd", "/tidak-dipakai", ""))
    }

    /// openssl.exe sungguhan dari paket Apache yang ada di mesin ini (hanya
    /// dibaca). `PHORON_OPENSSL_UJI` boleh menunjuk folder paket Apache.
    #[cfg(windows)]
    pub(crate) fn apache_uji() -> Option<BinPackage> {
        let mut calon: Vec<PathBuf> = Vec::new();
        if let Ok(p) = std::env::var("PHORON_OPENSSL_UJI") {
            calon.push(PathBuf::from(p));
        }
        for akar in [r"C:\laragon\bin\apache", r"C:\Phoron\bin\apache", r"C:\Phoron\bin"] {
            if let Ok(rd) = std::fs::read_dir(akar) {
                let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                v.sort();
                calon.extend(v.into_iter().rev());
            }
        }
        calon.into_iter().find(|d| d.join(r"bin\openssl.exe").is_file()).map(|d| {
            BinPackage::baru(BinKind::Apache, &d.file_name().unwrap().to_string_lossy(), &d.to_string_lossy(), "")
        })
    }

    #[test]
    fn batasan_nama_seperti_csharp() {
        assert_eq!(
            batasan_nama(" .Lokal. ", &["test", "", "dev", "LOKAL"]),
            "critical, permitted;DNS:lokal, permitted;DNS:test, permitted;DNS:localhost, permitted;DNS:dev, \
             permitted;IP:127.0.0.1/255.255.255.255, permitted;IP:0:0:0:0:0:0:0:1/FFFF:FFFF:FFFF:FFFF:FFFF:FFFF:FFFF:FFFF"
        );
        assert!(batasan_nama::<&str>("", &[]).starts_with("critical, permitted;DNS:test, permitted;DNS:localhost, permitted;IP"));
    }

    #[test]
    fn batasan_dicocokkan_per_nama_utuh() {
        assert!(batasan_memuat(&["testing", "localhost"], "localhost"));
        assert!(!batasan_memuat(&["testing"], "test"));
        assert!(batasan_memuat(&[".Test"], "test"));
    }

    #[test]
    fn nama_san_disaring_seperti_csharp() {
        let masuk: Vec<String> = [
            " Toko.Test. ", "blog.test", "blog.test", "localhost", "test", "x.com", "a.local", "*.test",
            "bad_name.test", "-awal.test", "a..test", "kafé.test", "dua.tingkat.test", "", "c.lokal",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            nama_untuk_san("lokal", &["local"], &masuk),
            ["a.local", "blog.test", "c.lokal", "dua.tingkat.test", "toko.test"]
        );
        assert!(nama_untuk_san::<&str>("test", &[], &["a.lokal".into()]).is_empty(), "di luar batasan CA");
    }

    /// Akhir baris dinaikkan ke CRLF (macOS menulis LF) supaya harapan byte
    /// di uji berlaku sama di kedua OS. Windows: apa adanya.
    fn crlf(s: String) -> String {
        if EOL == "\n" {
            assert!(!s.contains('\r'), "macOS menulis LF: {s:?}");
            s.replace('\n', "\r\n")
        } else {
            s
        }
    }

    #[test]
    fn cnf_memuat_san_dan_batasan() {
        let s = crlf(isi_cnf_situs(&["blog.test".into(), "toko.test".into()]));
        assert!(s.contains(
            "\r\nDNS.1 = localhost\r\nDNS.2 = blog.test\r\nDNS.3 = toko.test\r\nIP.1 = 127.0.0.1\r\nIP.2 = ::1\r\n"
        ));
        assert!(s.contains("CN = localhost\r\n") && !s.contains('*'), "tanpa wildcard: Firefox menolaknya");
        assert!(crlf(isi_cnf_situs(&[])).contains("\r\nDNS.1 = localhost\r\nIP.1 = 127.0.0.1\r\n"));
        assert!(s.contains("basicConstraints = critical, CA:FALSE\r\n") && s.contains("subjectAltName = @alt"));
        let c = crlf(isi_cnf_ca("test", &["local"]));
        assert!(c.contains("basicConstraints = critical, CA:TRUE, pathlen:0\r\n"));
        assert!(c.contains("nameConstraints = critical, permitted;DNS:test, permitted;DNS:localhost, permitted;DNS:local,"));
        assert!(!c.contains("-addext"));
    }

    #[test]
    fn der_waktu_dan_masukan_rusak() {
        assert_eq!(der::waktu_uji(0x17, "700101000000Z"), Some(0));
        assert_eq!(der::waktu_uji(0x17, "700102010203Z"), Some(86_400 + 3600 + 2 * 60 + 3));
        assert_eq!(der::waktu_uji(0x18, "19700101000000Z"), Some(0));
        let y2049 = der::waktu_uji(0x17, "491231235959Z").unwrap();
        assert_eq!(der::waktu_uji(0x18, "20491231235959Z"), Some(y2049));
        assert!(der::waktu_uji(0x17, "500101000000Z").unwrap() < 0, "UTCTime 50..99 = 19xx");
        for rusak in ["7001010000Z", "700101000000", "+70101000000Z", "70010100000aZ"] {
            assert_eq!(der::waktu_uji(0x17, rusak), None, "{rusak}");
        }
        assert!(der::urai(b"").is_none() && der::urai(&[0x30, 0x84, 0xFF]).is_none());
        assert!(der::urai(&[0x30, 0x03, 0x30, 0x01, 0x02]).is_none());
    }

    /// Pengurai DER (dipakai macOS) membaca sertifikat buatan openssl sungguhan
    /// sama dengan CryptoAPI (Windows): batasan nama CA, tanpa batasan di
    /// sertifikat situs, dan masa berlaku sertifikat situs.
    #[test]
    fn der_membaca_sertifikat_openssl() {
        let Some(apache) = apache_uji() else {
            eprintln!("(dilewati: tidak ada openssl)");
            return;
        };
        let (_g, d) = paths::sandbox_uji("ssl-der");
        generate(Some(&apache), "lokal", &["dev"], &["blog.lokal".into()]).unwrap();
        let ca = der::muat(&ca_crt_path()).unwrap();
        assert_eq!(ca.dns_diizinkan.as_deref(), Some(&["lokal".to_string(), "test".into(), "localhost".into(), "dev".into()][..]));
        #[cfg(windows)]
        assert_eq!(ca.dns_diizinkan, capi::dns_diizinkan(&capi::muat(&ca_crt_path()).unwrap()));
        let situs = der::muat(&crt_path()).unwrap();
        assert!(situs.dns_diizinkan.is_none());
        let kini = crate::waktu::Saat::sekarang().detik;
        let habis = situs.berlaku_sampai.unwrap();
        let hari = i64::from(HARI_SITUS) * 86_400;
        assert!((kini + hari - 86_400..=kini + hari + 86_400).contains(&habis), "{habis} vs {kini}");
        assert!(ca.berlaku_sampai.unwrap() > kini + 3000 * 86_400);
        assert!(!situs_segera_habis());
        assert!(der::muat(&d.join("tidak-ada.crt")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn seri_acak_tidak_berulang() {
        let (a, b) = (seri_acak(), seri_acak());
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn tanpa_openssl_dan_tanpa_sertifikat() {
        let (_g, d) = paths::sandbox_uji("ssl-kosong");
        let palsu = BinPackage::baru(BinKind::Apache, "x", &d.to_string_lossy(), "");
        #[cfg(unix)]
        OPENSSL_DISEMBUNYIKAN.with(|t| t.set(true));
        assert_eq!(generate::<&str>(Some(&palsu), "test", &[], &[]), Err(Pesan::baru(TANPA_OPENSSL)));
        #[cfg(windows)]
        assert_eq!(TANPA_OPENSSL, "openssl.exe tidak ditemukan di paket Apache yang dipilih.");
        assert!(!exists() && perlu_dibuat("test") && !ca_mencakup("test") && !is_trusted());
        assert!(!nama_tercakup(&[]), "tanpa phoron-nama.txt = sertifikat lama, harus diganti");
        // Diperiksa SEBELUM hak Administrator: uji tidak pernah memasang apa pun.
        assert_eq!(trust(), Err(Pesan::baru("Sertifikat belum dibuat.")));
        assert_eq!(pastikan::<&str>(Some(&palsu), "apache", "test", &[], &[]), HasilPastikan::TidakPerlu);
        #[cfg(unix)]
        OPENSSL_DISEMBUNYIKAN.with(|t| t.set(false));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sertifikat_dengan_openssl_sungguhan() {
        let Some(apache) = apache_uji() else {
            eprintln!("(dilewati: tidak ada paket Apache yang membawa openssl.exe)");
            return;
        };
        let (_g, d) = paths::sandbox_uji("ssl-openssl");
        let v0 = crate::tulis::versi_konfig_web();
        let situs: Vec<String> = vec!["blog.test".into()];
        // Windows: nginx tidak dibuatkan sertifikat; macOS: dibuatkan juga.
        #[cfg(windows)]
        assert_eq!(pastikan::<&str>(Some(&apache), "nginx", "test", &[], &situs), HasilPastikan::TidakPerlu);
        #[cfg(unix)]
        assert_eq!(pastikan::<&str>(None, "nginx", "test", &[], &situs), HasilPastikan::Dibuat);
        #[cfg(unix)]
        std::fs::remove_file(ca_crt_path()).unwrap();
        assert_eq!(pastikan::<&str>(Some(&apache), "apache", "test", &[], &situs), HasilPastikan::Dibuat);
        assert!(exists() && ca_key_path().is_file());
        assert!(crate::tulis::versi_konfig_web() > v0);
        assert!(ca_mencakup("test") && ca_mencakup("localhost") && !ca_mencakup("com"));
        assert!(!perlu_dibuat("test") && nama_tercakup(&situs));
        assert_eq!(crlf(std::fs::read_to_string(nama_path()).unwrap()), "blog.test\r\n");
        // Sandbox CA tidak pernah dipasang, jadi tidak mungkin dipercaya.
        assert!(!is_trusted());

        // Situs yang sudah tercakup: tidak dibuat ulang. Situs baru: sertifikat
        // situs saja yang dibuat ulang, diam-diam, CA tetap.
        let ca_awal = std::fs::read(ca_crt_path()).unwrap();
        assert_eq!(pastikan::<&str>(Some(&apache), "apache", "test", &[], &situs), HasilPastikan::TidakPerlu);
        let dua: Vec<String> = vec!["blog.test".into(), "toko.test".into()];
        assert_eq!(pastikan::<&str>(Some(&apache), "apache", "test", &[], &dua), HasilPastikan::Diperbarui);
        assert_eq!(std::fs::read(ca_crt_path()).unwrap(), ca_awal);
        assert!(nama_tercakup(&dua));
        // Situs yang dihapus tidak memaksa pembuatan ulang.
        assert_eq!(pastikan::<&str>(Some(&apache), "apache", "test", &[], &situs), HasilPastikan::TidakPerlu);

        // Membuat ulang: CA tetap, sertifikat situs berganti, tanpa sisa.
        let ca_lama = std::fs::read(ca_crt_path()).unwrap();
        let situs_lama = std::fs::read(crt_path()).unwrap();
        generate::<&str>(Some(&apache), "test", &[], &[]).unwrap();
        assert_eq!(std::fs::read(ca_crt_path()).unwrap(), ca_lama);
        assert_ne!(std::fs::read(crt_path()).unwrap(), situs_lama);
        assert!(!tambah(&crt_path(), ".baru").exists() && !tambah(&key_path(), ".baru").exists());
        assert!(!paths::tmp().join("phoron.csr").exists());

        // Akhiran di luar batasan: CA dibuat ulang, mencakup keduanya.
        assert!(perlu_dibuat("lokal"));
        assert_eq!(pastikan(Some(&apache), "apache", "lokal", &["test"], &[]), HasilPastikan::CaDiganti);
        assert_ne!(std::fs::read(ca_crt_path()).unwrap(), ca_lama);
        assert!(ca_mencakup("lokal") && ca_mencakup("test"));
        assert!(!perlu_dibuat("lokal") && !perlu_dibuat("test"), "tidak perlu dibuat ulang lagi");

        // CA tanpa batasan (model lama): selalu dianggap tidak mencakup.
        std::fs::copy(crt_path(), ca_crt_path()).unwrap();
        assert!(batasan_ca().is_none() && perlu_dibuat("lokal"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Isi sertifikat yang SUNGGUH dihasilkan openssl, bukan hanya berkas
    /// konfigurasinya (padanan UjiSertifikat + UjiPalsuDitolak di Core C#):
    /// ekstensi, SAN, penerbit, rantai, dan bukti nameConstraints ditegakkan.
    /// Diperiksa dengan openssl itu sendiri - CryptoAPI tidak pernah menegakkan
    /// batasan nama untuk akar yang belum dipasang.
    #[test]
    fn sertifikat_sungguhan_diperiksa_openssl() {
        let Some(apache) = apache_uji() else {
            eprintln!("(dilewati: tidak ada paket Apache yang membawa openssl.exe)");
            return;
        };
        let (_g, d) = paths::sandbox_uji("ssl-periksa");
        let openssl = find_openssl(Some(&apache)).unwrap();

        let situs: Vec<String> = vec!["simpdam.test".into(), "Blog.test".into()];
        generate::<&str>(Some(&apache), "test", &[], &situs).unwrap();
        assert!(exists() && ca_key_path().is_file());
        assert_eq!(crlf(std::fs::read_to_string(nama_path()).unwrap()), "blog.test\r\nsimpdam.test\r\n");
        assert!(nama_tercakup(&["blog.test".into()]) && !nama_tercakup(&["toko.test".into()]));

        // Berkas cnf situs sisa generate() dipakai sebagai OPENSSL_CONF.
        let cnf = paths::tmp().join("phoron-ssl.cnf");
        let jalan = |args: String| -> String {
            let r = jalankan_openssl(&openssl, &cnf, &args);
            assert!(r.ok(), "openssl {args}: {}", r.all());
            r.stdout
        };
        let ca = jalan(format!("x509 -in \"{}\" -noout -text", ca_crt_path().display()));
        let leaf = jalan(format!("x509 -in \"{}\" -noout -text", crt_path().display()));

        assert!(ca.contains("CA:TRUE"), "{ca}");
        assert!(leaf.contains("CA:FALSE") && !leaf.contains("CA:TRUE"), "bukan CA (syarat Firefox): {leaf}");
        assert!(leaf.contains("TLS Web Server Authentication"), "autentikasi server: {leaf}");
        assert!(
            leaf.contains("DNS:localhost") && leaf.contains("DNS:blog.test") && leaf.contains("DNS:simpdam.test"),
            "{leaf}"
        );
        assert!(!leaf.contains("DNS:*") && !leaf.contains("DNS:Blog"), "tanpa wildcard, huruf kecil: {leaf}");
        assert!(ca.contains("X509v3 Name Constraints: critical"), "CA tanpa batasan bisa memalsukan situs mana pun: {ca}");

        let penerbit = jalan(format!("x509 -in \"{}\" -noout -issuer", crt_path().display()));
        let subjek_ca = jalan(format!("x509 -in \"{}\" -noout -subject", ca_crt_path().display()));
        assert_eq!(
            penerbit.trim().trim_start_matches("issuer=").trim(),
            subjek_ca.trim().trim_start_matches("subject=").trim(),
            "sertifikat situs diterbitkan CA Phoron"
        );

        // Rantai berakhir di CA ini dan lolos batasan nama.
        let asli = jalankan_openssl(
            &openssl,
            &cnf,
            &format!("verify -CAfile \"{}\" \"{}\"", ca_crt_path().display(), crt_path().display()),
        );
        assert!(asli.ok() && asli.all().contains(": OK"), "{}", asli.all());

        // Kunci CA dipakai menandatangani google.com: harus ditolak karena
        // melanggar batasan nama, bukan sekadar tertulis di sertifikat.
        let palsu_cnf = d.join("palsu.cnf");
        std::fs::write(
            &palsu_cnf,
            "[req]\nprompt = no\ndistinguished_name = dn\n[dn]\nCN = google.com\n\
             [e]\nbasicConstraints = critical, CA:FALSE\nextendedKeyUsage = serverAuth\n\
             subjectAltName = DNS:google.com\n",
        )
        .unwrap();
        let (pkey, pcsr, pcrt) = (d.join("palsu.key"), d.join("palsu.csr"), d.join("palsu.crt"));
        jalankan_openssl(
            &openssl,
            &palsu_cnf,
            &format!(
                "req -new -nodes -newkey rsa:2048 -keyout \"{}\" -out \"{}\" -config \"{}\"",
                pkey.display(),
                pcsr.display(),
                palsu_cnf.display()
            ),
        );
        let r = jalankan_openssl(
            &openssl,
            &palsu_cnf,
            &format!(
                "x509 -req -days 1 -in \"{}\" -CA \"{}\" -CAkey \"{}\" -set_serial 7 -out \"{}\" -extfile \"{}\" -extensions e",
                pcsr.display(),
                ca_crt_path().display(),
                ca_key_path().display(),
                pcrt.display(),
                palsu_cnf.display()
            ),
        );
        assert!(pcrt.is_file(), "sertifikat palsu harus bisa dibuat untuk diuji: {}", r.all());
        let palsu = jalankan_openssl(
            &openssl,
            &cnf,
            &format!("verify -CAfile \"{}\" \"{}\"", ca_crt_path().display(), pcrt.display()),
        );
        // Tidak bergantung kode keluar: verify OpenSSL lama tidak selalu
        // mengembalikan bukan-nol saat gagal.
        assert!(
            !palsu.all().contains(": OK") && palsu.all().to_lowercase().contains("permitted subtree"),
            "{}",
            palsu.all()
        );

        // Instalasi lama: phoron.crt tanpa CA dianggap belum ada.
        std::fs::remove_file(ca_crt_path()).unwrap();
        assert!(!exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}

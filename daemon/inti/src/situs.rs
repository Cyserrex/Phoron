//! Fitur: daftar situs PHP dari folder proyek, dengan nama host .test-nya.
//!
//! Daftar periksa:
//! - Folder proyek kosong di profil = `<akar>\www`. Yang pertama jadi akar utama
//!   (http://localhost); folder lain dijangkau lewat nama situs masing-masing.
//! - Folder proyek yang hilang atau tak terbaca dilaporkan, bukan diam.
//! - Subfolder berawalan "." atau "_" bukan situs.
//! - Nama host hanya a-z, 0-9, "-". Huruf beraksen diturunkan (kafé -> kafe);
//!   dulu "kafé.test" masuk hosts apa adanya, padahal browser mengirim bentuk
//!   punycode - situsnya tidak pernah terbuka.
//! - Nama host unik di seluruh folder proyek: yang bentrok diberi angka (-2,
//!   -3) dan dilaporkan. Dua vhost bernama sama membuat Apache selalu melayani
//!   yang pertama, dan folder kedua seolah tidak pernah ada.
//! - DocumentRoot memakai public/, public_html/, web/, html/ HANYA bila di
//!   dalamnya ada index.php atau index.html; folder "public" berisi aset saja
//!   akan membuat situsnya 404 seluruhnya.

use crate::bin::gabung;
use crate::model::{Profile, Site};
use crate::paths;
use crate::protokol::Pesan;
use std::collections::HashSet;
use std::path::Path;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

const PUBLIC_DIRS: &[&str] = &["public", "public_html", "web", "html"];

/// Akhiran nama situs profil, tanpa titik di depan; kosong = "test".
pub fn suffix(profile: Option<&Profile>) -> String {
    match profile.map(|p| p.site_suffix.trim()) {
        Some(s) if !s.is_empty() => s.trim_start_matches('.').to_string(),
        _ => "test".into(),
    }
}

/// Semua folder proyek profil; selalu minimal satu.
pub fn roots(profile: Option<&Profile>) -> Vec<String> {
    let mut v: Vec<String> = profile
        .map(|p| p.project_roots.iter().map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect())
        .unwrap_or_default();
    if v.is_empty() {
        v.push(paths::www().to_string_lossy().into_owned());
    }
    v
}

/// Akar utama: yang dilayani http://localhost dan dibuka tombol "Buka www".
pub fn document_root(profile: Option<&Profile>) -> String {
    roots(profile).remove(0)
}

pub fn vhost_path(site: &Site) -> std::path::PathBuf {
    paths::sites_enabled().join(format!("auto.{}.conf", site.host_name))
}

/// Nama folder -> bagian nama host yang sah.
pub fn safe_host(folder: &str) -> String {
    let s: String = folder
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(|c| c.to_lowercase())
        .map(|k| if k.is_ascii_lowercase() || k.is_ascii_digit() || k == '-' { k } else { '-' })
        .collect();
    let mut s = s.trim_matches('-').to_string();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    if s.is_empty() { "situs".into() } else { s }
}

/// Semua nama di berkas hosts (dikecilkan), dari teksnya. Baris komentar
/// dilewati; nama pertama tiap baris adalah alamat IP, bukan nama.
pub fn nama_hosts(teks: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    for baris in teks.lines() {
        let t = baris.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        for n in t.split([' ', '\t']).filter(|x| !x.is_empty()).skip(1) {
            set.insert(n.to_lowercase());
        }
    }
    set
}

fn doc_root(dir: &str) -> String {
    for p in PUBLIC_DIRS {
        let calon = gabung(dir, p);
        let c = Path::new(&calon);
        if c.is_dir() && (c.join("index.php").is_file() || c.join("index.html").is_file()) {
            return calon;
        }
    }
    dir.to_string()
}

/// Pindai seluruh folder proyek profil. `nama_di_hosts` = semua nama yang ada
/// di berkas hosts (tidak peka besar-kecil, sudah dikecilkan).
pub fn scan(profile: Option<&Profile>, nama_di_hosts: &HashSet<String>, warnings: &mut Vec<Pesan>) -> Vec<Site> {
    let akhiran = suffix(profile);
    let mut list: Vec<Site> = Vec::new();

    for root in roots(profile) {
        if !Path::new(&root).is_dir() {
            warnings.push(Pesan::dengan("Folder proyek tidak ada: {0}", &[&root]));
            continue;
        }
        let mut dirs: Vec<String> = match std::fs::read_dir(&root) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                // Ikuti junction/symlink seperti C# (lihat bin::subfolder):
                // proyek yang ditautkan ke folder lain tetap jadi situs.
                .filter(|e| e.path().is_dir())
                .map(|e| gabung(&root, &e.file_name().to_string_lossy()))
                .collect(),
            Err(e) => {
                warnings.push(Pesan::dengan("Folder proyek tidak terbaca ({0}): {1}", &[&root, &e.to_string()]));
                continue;
            }
        };
        dirs.sort_by_key(|d| d.to_uppercase());

        for dir in dirs {
            #[cfg(windows)]
            let name = dir.rsplit('\\').next().unwrap_or(&dir).to_string();
            #[cfg(unix)]
            let name = dir.rsplit('/').next().unwrap_or(&dir).to_string();
            if name.starts_with('.') || name.starts_with('_') {
                continue;
            }
            let dasar = safe_host(&name);
            let mut host = format!("{dasar}.{akhiran}");
            let dipakai = |h: &str, l: &[Site]| l.iter().position(|s| s.host_name.eq_ignore_ascii_case(h));
            if let Some(i) = dipakai(&host, &list) {
                let asli = host.clone();
                let mut n = 2;
                while dipakai(&format!("{dasar}-{n}.{akhiran}"), &list).is_some() {
                    n += 1;
                }
                host = format!("{dasar}-{n}.{akhiran}");
                warnings.push(Pesan::dengan(
                    "Nama {0} sudah dipakai {1}; folder {2} memakai {3} sebagai gantinya.",
                    &[&asli, &list[i].path, &dir, &host],
                ));
            }
            let mut site = Site {
                folder: name,
                path: dir.clone(),
                root: root.clone(),
                in_hosts: nama_di_hosts.contains(&host.to_lowercase()),
                doc_root: doc_root(&dir),
                host_name: host,
                has_vhost: false,
            };
            site.has_vhost = vhost_path(&site).is_file();
            list.push(site);
        }
    }
    list
}

#[cfg(test)]
mod uji {
    use super::*;
    use std::fs;

    #[test]
    fn nama_host_aman() {
        assert_eq!(safe_host("Kafé Lama"), "kafe-lama");
        assert_eq!(safe_host("toko_online"), "toko-online");
        assert_eq!(safe_host("--x--y--"), "x-y");
        assert_eq!(safe_host("日本"), "situs");
        assert_eq!(safe_host("blog"), "blog");
    }

    #[test]
    fn situs_bentrok_diberi_angka_dan_public_hanya_bila_ada_index() {
        let (_g, d) = paths::sandbox_uji("situs");
        let www = d.join("proyek");
        for f in ["Kafé", "kafe", "_draf", ".git", "laravel/public", "aset/public"] {
            fs::create_dir_all(paths::gabung(&www, f)).unwrap();
        }
        fs::write(www.join("laravel").join("public").join("index.php"), "").unwrap();
        let p = Profile { project_roots: vec![www.to_string_lossy().into(), r"Z:\tidak-ada".into()], ..Profile::default() };
        let mut hosts = HashSet::new();
        hosts.insert("laravel.test".to_string());
        let mut w = Vec::new();
        let s = scan(Some(&p), &hosts, &mut w);
        let nama: Vec<&str> = s.iter().map(|x| x.host_name.as_str()).collect();
        assert_eq!(nama, vec!["aset.test", "kafe.test", "kafe-2.test", "laravel.test"]);
        assert!(s[3].in_hosts && Path::new(&s[3].doc_root).ends_with(Path::new("laravel").join("public")));
        assert!(s[0].doc_root.ends_with("aset"));
        assert_eq!(w.len(), 2); // bentrok + folder tidak ada
        let _ = fs::remove_dir_all(&d);
    }

    /// Padanan UjiBanyakFolderProyek C#: folder bernama sama di DUA folder
    /// proyek tidak saling menghapus - yang pertama memegang nama aslinya,
    /// yang kedua diberi angka dan dilaporkan.
    #[test]
    fn dua_folder_proyek_bentrok_lintas_akar() {
        let (_g, d) = paths::sandbox_uji("situs-dua-akar");
        let www = d.join("www");
        let kedua = d.join("proyek-lain");
        for f in ["proyek-satu", "laravel-app"] {
            fs::create_dir_all(www.join(f)).unwrap();
        }
        for f in ["toko", "gudang", "laravel-app"] {
            fs::create_dir_all(kedua.join(f)).unwrap();
        }
        let www_s = www.to_string_lossy().into_owned();
        let kedua_s = kedua.to_string_lossy().into_owned();
        let p = Profile { project_roots: vec![www_s.clone(), kedua_s.clone()], ..Profile::default() };
        let mut w = Vec::new();
        let s = scan(Some(&p), &HashSet::new(), &mut w);

        assert!(s.iter().any(|x| x.host_name == "toko.test" && x.root == kedua_s), "situs folder kedua");
        assert!(s.iter().any(|x| x.host_name == "proyek-satu.test" && x.root == www_s), "situs folder pertama");
        assert_eq!(document_root(Some(&p)), www_s, "akar utama tetap yang pertama");

        let bentrok: Vec<&Site> = s.iter().filter(|x| x.folder == "laravel-app").collect();
        assert_eq!(bentrok.len(), 2, "folder bernama sama tidak saling menghapus");
        assert!(bentrok.iter().any(|x| x.host_name == "laravel-app.test" && x.root == www_s));
        assert!(bentrok.iter().any(|x| x.host_name == "laravel-app-2.test" && x.root == kedua_s));
        let teks: Vec<String> = w.iter().map(crate::config::teks).collect();
        assert!(teks.iter().any(|t| t.contains("laravel-app.test")), "{teks:?}");
        let mut unik: Vec<String> = s.iter().map(|x| x.host_name.to_lowercase()).collect();
        unik.sort();
        unik.dedup();
        assert_eq!(unik.len(), s.len(), "nama host unik seluruhnya");

        // Folder yang salah ketik berbunyi, bukan diam-diam kosong.
        let hilang = d.join("tidak-ada-folder-ini").to_string_lossy().into_owned();
        let salah = Profile { project_roots: vec![hilang.clone()], ..Profile::default() };
        let mut w2 = Vec::new();
        assert!(scan(Some(&salah), &HashSet::new(), &mut w2).is_empty());
        assert_eq!(crate::config::teks(&w2[0]), format!("Folder proyek tidak ada: {hilang}"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn akhiran_dan_akar_bawaan() {
        let (_g, d) = paths::sandbox_uji("situs-akar");
        let p = Profile { site_suffix: " .local ".into(), ..Profile::default() };
        assert_eq!(suffix(Some(&p)), "local");
        assert_eq!(suffix(None), "test");
        assert_eq!(document_root(Some(&p)), d.join("www").to_string_lossy());
        let _ = fs::remove_dir_all(&d);
    }
}

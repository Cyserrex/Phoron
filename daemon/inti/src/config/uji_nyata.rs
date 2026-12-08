//! Uji config terhadap biner SUNGGUHAN (php.exe, httpd.exe, nginx.exe): hakim
//! terakhir apakah berkas yang ditulis Phoron benar-benar diterima. Padanan
//! UjiPhpIni, UjiBeranda, UjiHalamanSambutan, UjiKonfigurasiApache,
//! UjiKonfigurasiNginx, UjiFastCgi, dan UjiPhpPerSitus versi C#, yang semuanya
//! menjalankan binernya sendiri.
//!
//! Paket diambil dari folder pengelola lain yang terpasang (Laragon, XAMPP,
//! WAMP; lihat `deteksi`) - hanya DIBACA: semua config ditulis ke sandbox, dan
//! folder paket yang dipakai dipotret sebelum lalu diperiksa utuh sesudahnya.
//! Tanpa paketnya (mis. di CI) tiap uji melewati dirinya sendiri.
//!
//! macOS: paketnya dari prefix Homebrew (`deteksi` -> `bin::scan_all`), jadi
//! di runner CI macOS yang memasang php/httpd/nginx lewat brew uji ini
//! benar-benar menjalankan `php`, `httpd -t/-S`, dan `nginx -t`.

use super::*;
use crate::model::BinKind;
use crate::uji_paket::JagaPaket;
use std::collections::HashSet;
use std::fs;
use std::process::Command;

/// Paket di komputer ini, seperti `Nyata()` di uji C#.
fn nyata() -> Vec<BinPackage> {
    let akar = crate::deteksi::folder_bin_terpasang();
    if akar.is_empty() {
        return Vec::new();
    }
    crate::bin::scan_all(&akar)
}

/// Paket satu jenis yang exe-nya benar-benar ada.
fn jenis(semua: &[BinPackage], k: BinKind) -> Vec<BinPackage> {
    semua.iter().filter(|p| p.kind == k && Path::new(&p.main_exe).is_file()).cloned().collect()
}

fn jaga(paket: &[&BinPackage]) -> JagaPaket {
    let folder: Vec<&str> = paket.iter().map(|p| p.path.as_str()).collect();
    JagaPaket::baru(&folder)
}

fn berkas(p: &Path, t: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, t).unwrap();
}

/// Jalankan exe; (berhasil, stdout, stderr). `path_depan` ditaruh di depan
/// PATH, seperti `services::env_for` saat Phoron menyalakan Apache.
fn jalankan(exe: &str, args: &[&str], dir: &str, path_depan: Option<&str>) -> (bool, String, String) {
    let mut c = Command::new(exe);
    c.args(args).current_dir(dir);
    #[cfg(windows)]
    let pemisah = ';';
    #[cfg(unix)]
    let pemisah = ':';
    if let Some(p) = path_depan {
        c.env("PATH", format!("{p}{pemisah}{}", std::env::var("PATH").unwrap_or_default()));
    }
    // macOS: PHP Homebrew memindai etc/php/<X.Y>/conf.d (ext-opcache.ini
    // memuat opcache) selain php.ini yang diberikan. Phoron mengosongkannya
    // saat menyalakan PHP (MAC.md); uji ini meniru keadaan yang sama.
    #[cfg(unix)]
    c.env("PHP_INI_SCAN_DIR", "");
    match c.output() {
        Ok(o) => (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        ),
        Err(e) => (false, String::new(), e.to_string()),
    }
}

/// `httpd.exe <saklar> -f <conf> -d <ServerRoot>`; keluaran gabungan.
fn httpd(apache: &BinPackage, php: Option<&BinPackage>, conf: &Path, saklar: &str) -> String {
    #[cfg(windows)]
    let exe = gabung(&gabung(&apache.path, "bin"), "httpd.exe");
    #[cfg(unix)]
    let exe = apache.main_exe.clone();
    let conf = jalur(conf);
    let (_, out, err) = jalankan(&exe, &[saklar, "-f", conf.as_str(), "-d", apache.path.as_str()], &apache.path, php.map(|p| p.path.as_str()));
    format!("{out}{err}")
}

/// UjiPhpIni: php.exe sendiri yang jadi hakim - direktif salah bentuk atau DLL
/// yang tidak cocok membuatnya mengeluh "Unable to load".
#[test]
fn nyata_php_ini_diterima_php() {
    let php = jenis(&nyata(), BinKind::Php);
    if php.is_empty() {
        eprintln!("dilewati: tidak ada PHP terpasang");
        return;
    }
    let (_g, _d) = paths::sandbox_uji("cfg-nyata-phpini");
    let j = jaga(&php.iter().collect::<Vec<_>>());
    for v in &php {
        let mut p = Profile { name: format!("Uji {}", v.version), ..Profile::default() };
        // Dipilih dari yang benar-benar ada: yang diuji penulisan php.ini, bukan
        // ketersediaan DLL.
        p.php_extensions = available_extensions(Some(v))
            .into_iter()
            .filter(|x| ["curl", "mbstring", "openssl"].contains(&x.as_str()))
            .collect();
        kamus_set(&mut p.php_ini_overrides, "memory_limit", "333M");
        let dir = write_php_ini(&p, v, &mut Hasil::default(), false, true).unwrap();
        let t = fs::read_to_string(Path::new(&dir).join("php.ini")).unwrap();
        #[cfg(windows)]
        assert!(t.contains(&format!("extension_dir = \"{}/ext\"", fwd(&v.path))), "{}: extension_dir", v.id);
        // macOS: folder ekstensi milik paket (lib/php/<API>) bila ada.
        #[cfg(unix)]
        assert!(t.contains("\nextension_dir = \""), "{}: extension_dir", v.id);
        assert!(t.contains("memory_limit = 333M"), "{}: memory_limit profil", v.id);

        let (_, out, err) = jalankan(&v.main_exe, &["-c", dir.as_str(), "-m"], &v.path, None);
        let log = fs::read_to_string(paths::logs().join("php-error.log")).unwrap_or_default();
        let semua = format!("{out}\n{err}\n{log}").to_lowercase();
        assert!(!semua.contains("unable to load"), "{}: php.exe mengeluh: {err}{log}", v.id);
        let modul: Vec<String> = out.lines().map(|l| l.trim().to_lowercase()).collect();
        for e in &p.php_extensions {
            assert!(modul.contains(e), "{}: ekstensi {e} tidak dimuat: {out}", v.id);
        }
        let (_, out, err) = jalankan(&v.main_exe, &["-c", dir.as_str(), "-r", "echo ini_get('memory_limit');"], &v.path, None);
        assert_eq!(out.trim(), "333M", "{}: {err}", v.id);
    }
    j.pastikan_utuh();
}

/// UjiBeranda + UjiHalamanSambutan: keduanya dikirim ke pengguna, jadi harus
/// sah di SEMUA versi PHP yang bisa dipilih - termasuk 5.6 yang tidak
/// mengenal "??" - dan nama berpetik tidak boleh merusak beranda.
#[test]
fn nyata_beranda_dan_sambutan_lolos_php_l() {
    let php = jenis(&nyata(), BinKind::Php);
    if php.is_empty() {
        eprintln!("dilewati: tidak ada PHP terpasang");
        return;
    }
    let (_g, _d) = paths::sandbox_uji("cfg-nyata-lint");
    let p = Profile { name: "Uji beranda".into(), http_port: 8080, mysql_port: 3307, ..Profile::default() };
    let situs = vec![
        Site { folder: "toko".into(), path: r"C:\proyek\toko".into(), host_name: "toko.test".into(), ..Site::default() },
        Site {
            folder: r"d'Art\beta".into(),
            path: r"C:\proyek\d'Art".into(),
            host_name: "d-art.test".into(),
            ..Site::default()
        },
    ];
    let palsu = BinPackage::baru(BinKind::Php, "php-uji", "", "8.3.0");
    crate::beranda::tulis(Some(&p), &situs, Some(&palsu), None, None, None).unwrap();
    let beranda = jalur(&beranda_folder().join("index.php"));
    assert!(fs::read_to_string(&beranda).unwrap().contains(r"d\'Art"), "petik dalam nama tidak diamankan");
    let sambutan = jalur(&paths::tmp().join("sambutan.php"));
    fs::write(&sambutan, crate::engine::HALAMAN_SAMBUTAN).unwrap();

    let j = jaga(&php.iter().collect::<Vec<_>>());
    for v in &php {
        for f in [&beranda, &sambutan] {
            let (ok, out, err) = jalankan(&v.main_exe, &["-n", "-l", f.as_str()], &v.path, None);
            assert!(ok, "{}: {f} tidak lolos php -l: {out}{err}", v.version);
        }
    }
    j.pastikan_utuh();
}

/// UjiKonfigurasiApache + UjiFastCgi + UjiPhpPerSitus: httpd.exe -t dan -S
/// atas config buatan Phoron, untuk tiap Apache, jalur FastCGI, dan kolam.
#[test]
fn nyata_httpd_menerima_konfigurasi() {
    let semua = nyata();
    let apaches = jenis(&semua, BinKind::Apache);
    let phps = jenis(&semua, BinKind::Php);
    if apaches.is_empty() {
        eprintln!("dilewati: tidak ada Apache terpasang");
        return;
    }
    let (_g, d) = paths::sandbox_uji("cfg-nyata-httpd");
    let www = d.join("www");
    berkas(&paths::gabung(&www, r"situs-uji\index.php"), "<?php echo 1;");
    berkas(&paths::gabung(&www, r"baru\index.php"), "<?php echo 2;");
    let dipakai: Vec<&BinPackage> = apaches.iter().chain(phps.iter()).collect();
    let j = jaga(&dipakai);
    // Pasangan seperti `profile_store::pick_apache`: arsitektur sepadan dan
    // toolset sama (PHP x86 XAMPP + Apache x64 = "%1 is not a valid Win32
    // application" tanpa menyebut sebab).
    let pasangan = |a: &BinPackage, ts: bool| {
        phps.iter().find(|p| {
            crate::profile_store::arsitektur_sepadan(&p.arch, &a.arch)
                && sama_abaikan_besar(&p.compiler, &a.compiler)
                && (!ts || !pakai_fastcgi(Some(*p)))
        })
    };
    let profil = |a: &BinPackage, php: Option<&BinPackage>| Profile {
        name: format!("Uji {}", a.id),
        apache_id: a.id.clone(),
        php_id: php.map(|p| p.id.clone()).unwrap_or_default(),
        http_port: 8080,
        https_port: 8443,
        project_roots: vec![jalur(&www)],
        ..Profile::default()
    };

    for apache in &apaches {
        let php = pasangan(apache, false);
        let p = profil(apache, php);
        let situs = situs::scan(Some(&p), &HashSet::new(), &mut Vec::new());
        let r = build(&p, php, Some(apache), None, None, &situs, &Opsi::default(), Vec::new()).unwrap();
        let conf = r.httpd_conf.clone().unwrap_or_else(|| panic!("{}: httpd.conf tidak terbentuk", apache.id));
        let h = fs::read_to_string(&conf).unwrap();
        assert!(h.contains(&fwd(&apache.path)), "{}: ServerRoot", apache.id);
        assert!(h.contains("Listen 127.0.0.1:8080"), "{}: port profil, hanya 127.0.0.1", apache.id);
        assert!(!h.contains("C:/laragon/etc") && !h.contains(r"C:\laragon\etc"), "{}: Include luar", apache.id);
        if let Some(php) = php.filter(|p| !pakai_fastcgi(Some(*p))) {
            let mp = fs::read_to_string(paths::etc_apache().join("mod_php.conf")).unwrap();
            assert!(mp.contains(crate::bin::apache_module_name(Some(php))), "{}: modul PHP {}", apache.id, php.version);
        }
        let t = httpd(apache, php, &conf, "-t");
        assert!(t.contains("Syntax OK"), "{}: httpd -t menolak: {t}", apache.id);
        // Vhost otomatis benar-benar dikenali Apache, bukan sekadar ada berkasnya.
        let s = httpd(apache, php, &conf, "-S");
        assert!(s.contains("situs-uji.test"), "{}: vhost tidak terdaftar: {s}", apache.id);
    }

    // FastCGI: PHP NTS buatan (php-cgi.exe kosong cukup), dan NTS yang foldernya
    // tidak menyebut "nts" (thread_safe ditebak true, DLL modul tidak ada).
    let apache = &apaches[0];
    let folder = d.join("php-nts-uji");
    #[cfg(windows)]
    berkas(&folder.join("php-cgi.exe"), "");
    #[cfg(unix)]
    berkas(&folder.join("bin").join("php-cgi"), "");
    fs::create_dir_all(folder.join("ext")).unwrap();
    for ts in [false, true] {
        let mut nts = BinPackage::baru(BinKind::Php, "php-8.3-uji", &jalur(&folder), "8.3.12");
        nts.arch = "x64".into();
        nts.thread_safe = ts;
        let p = profil(apache, Some(&nts));
        let r = build(&p, Some(&nts), Some(apache), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
        assert!(r.php_fastcgi, "thread_safe={ts}: tidak lewat FastCGI");
        let t = httpd(apache, None, r.httpd_conf.as_ref().unwrap(), "-t");
        assert!(t.contains("Syntax OK"), "thread_safe={ts}: httpd -t menolak config FastCGI: {t}");
    }

    // mod_php dan kolam FastCGI bersamaan.
    let kombinasi = apaches.iter().find_map(|a| {
        let ts = pasangan(a, true)?;
        let lain = phps.iter().find(|x| x.path != ts.path && Path::new(&php_cgi(x)).is_file())?;
        Some((a, ts, lain))
    });
    match kombinasi {
        Some((a, ts, lain)) => {
            let mut p = profil(a, Some(ts));
            p.php_extensions = vec!["mbstring".into()];
            let situs = situs::scan(Some(&p), &HashSet::new(), &mut Vec::new());
            let b: Vec<Site> = situs.iter().filter(|s| s.folder == "baru").cloned().collect();
            let kolam = vec![Kolam::baru(lain.clone(), Vec::new(), Vec::new(), b)];
            let r = build(&p, Some(ts), Some(a), None, None, &situs, &Opsi::default(), kolam).unwrap();
            let t = httpd(a, Some(ts), r.httpd_conf.as_ref().unwrap(), "-t");
            assert!(t.contains("Syntax OK"), "{}: httpd -t menolak mod_php + kolam: {t}", a.id);
        }
        None => eprintln!("kolam dilewati: butuh Apache, PHP thread-safe yang cocok, dan satu PHP lain"),
    }
    j.pastikan_utuh();
}

/// UjiKonfigurasiNginx: nginx.exe -t atas nginx.conf buatan Phoron, dengan
/// nama situs panjang dan kedua sakelar (log rinci, beranda di akar).
#[test]
fn nyata_nginx_menerima_konfigurasi() {
    let semua = nyata();
    let Some(nginx) = jenis(&semua, BinKind::Nginx).into_iter().next() else {
        eprintln!("dilewati: tidak ada Nginx terpasang");
        return;
    };
    let php = jenis(&semua, BinKind::Php).into_iter().next();
    let (_g, d) = paths::sandbox_uji("cfg-nyata-nginx");
    let www = d.join("www");
    berkas(&paths::gabung(&www, r"situs-nginx\index.php"), "<?php echo 1;");
    // 34 aksara: baku server_names_hash_bucket_size (32) menolak SELURUH config.
    berkas(&paths::gabung(&www, r"bandarmasih-mobile-pm-service\index.php"), "<?php echo 1;");
    let p = Profile {
        name: "Uji Nginx".into(),
        web_server: "nginx".into(),
        nginx_id: nginx.id.clone(),
        php_id: php.as_ref().map(|x| x.id.clone()).unwrap_or_default(),
        http_port: 8080,
        project_roots: vec![jalur(&www)],
        ..Profile::default()
    };
    let situs = situs::scan(Some(&p), &HashSet::new(), &mut Vec::new());
    let mut dipakai = vec![&nginx];
    dipakai.extend(php.as_ref());
    let j = jaga(&dipakai);
    // Prefiks sandbox (logs\ dan temp\ seperti paket nginx): nginx -t tidak
    // menulis apa pun ke folder bin.
    let prefiks = d.join("nginx-prefiks");
    fs::create_dir_all(prefiks.join("logs")).unwrap();
    fs::create_dir_all(prefiks.join("temp")).unwrap();
    let pref = format!("{}{}", jalur(&prefiks), std::path::MAIN_SEPARATOR);
    // macOS: tanpa -e, nginx membuka log galat bawaan Homebrew
    // (<prefix>/var/log/nginx/error.log) sebelum membaca config.
    #[cfg(unix)]
    let log_galat = jalur(&prefiks.join("logs").join("error.log"));

    let mati = Opsi { log_akses: false, beranda_di_akar: false, ..Opsi::default() };
    for opsi in [Opsi::default(), mati] {
        let r = build(&p, php.as_ref(), None, None, Some(&nginx), &situs, &opsi, Vec::new()).unwrap();
        let conf = r.nginx_conf.clone().unwrap();
        let n = fs::read_to_string(&conf).unwrap();
        assert!(n.contains("bandarmasih-mobile-pm-service"), "situs bernama panjang tidak terdaftar");
        for b in n.lines().map(str::trim).filter(|b| b.starts_with("include ")) {
            let f = b.split('"').nth(1).unwrap_or_else(|| panic!("include bernama telanjang: {b}"));
            assert!(Path::new(f).is_file(), "berkas include tidak ada: {f}");
        }
        let conf = jalur(&conf);
        #[cfg(windows)]
        let args = ["-t", "-p", pref.as_str(), "-c", conf.as_str()];
        #[cfg(unix)]
        let args = ["-t", "-p", pref.as_str(), "-e", log_galat.as_str(), "-c", conf.as_str()];
        let (_, out, err) = jalankan(&nginx.main_exe, &args, &nginx.path, None);
        let t = format!("{out}{err}");
        assert!(t.contains("test is successful"), "nginx -t menolak (log_akses={}): {t}", opsi.log_akses);
    }
    j.pastikan_utuh();
}

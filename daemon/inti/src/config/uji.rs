//! Uji butir daftar periksa config.rs.

use super::*;
use crate::model::BinKind;
use std::fs;

fn isi(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn berkas(p: &Path, t: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, t).unwrap();
}

/// PHP palsu: cukup berkas yang diperiksa config (tidak ada yang dijalankan).
fn php_palsu(akar: &Path, nama: &str, versi: &str, ts: bool, ext: &[&str], ini_dev: &str) -> BinPackage {
    let dir = akar.join(nama);
    for e in ext {
        berkas(&paths::gabung(&dir, &format!(r"ext\php_{e}.dll")), "");
    }
    berkas(&dir.join("php-cgi.exe"), "");
    if !ini_dev.is_empty() {
        berkas(&dir.join("php.ini-development"), ini_dev);
    }
    let mut p = BinPackage::baru(BinKind::Php, nama, &jalur(&dir), versi);
    p.arch = "x64".into();
    if ts {
        p.apache_module_dll = jalur(&dir.join("php8apache2_4.dll"));
        berkas(Path::new(&p.apache_module_dll), "");
    }
    p
}

fn apache_palsu(akar: &Path, versi: &str, conf: &str) -> BinPackage {
    let dir = akar.join(format!("httpd-{versi}"));
    berkas(&paths::gabung(&dir, r"conf\httpd.conf"), conf);
    for m in ["rewrite", "headers", "ssl", "proxy", "proxy_fcgi"] {
        berkas(&paths::gabung(&dir, &format!(r"modules\mod_{m}.so")), "");
    }
    BinPackage::baru(BinKind::Apache, &format!("httpd-{versi}"), &jalur(&dir), versi)
}

const CONF: &str = "Define SRVROOT \"C:/lama\"\nServerRoot \"C:/lama\"\nListen 80\nListen 8080\n\
Include \"C:/laragon/etc/apache2/x.conf\"\nIncludeOptional conf/extra/*.conf\n\x20\x20\
  DocumentRoot \"${SRVROOT}/htdocs\"\nLoadModule dir_module modules/mod_dir.so\n";

fn profil(d: &Path) -> Profile {
    Profile {
        name: "Uji".into(),
        apache_id: "httpd".into(),
        project_roots: vec![jalur(&d.join("www"))],
        ..Profile::default()
    }
}

#[test]
fn teks_pesan_disisipi_sekali() {
    let p = Pesan::dengan("a {0} b {1} {2}", &["{1}", "x"]);
    assert_eq!(teks(&p), "a {1} b x {2}");
}

#[cfg(windows)]
#[test]
fn httpd_conf_dari_bawaan_vendor() {
    let (_g, d) = paths::sandbox_uji("cfg-httpd");
    fs::create_dir_all(d.join("www")).unwrap();
    let ap = apache_palsu(&d.join("bin"), "2.4.54", CONF);
    let php = php_palsu(&d.join("bin"), "php-8.3.12", "8.3.12", true, &["mbstring"], "");
    let r = build(&profil(&d), Some(&php), Some(&ap), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    let h = isi(r.httpd_conf.as_ref().unwrap());
    let srv = fwd(&ap.path);
    assert!(h.contains(&format!("Define SRVROOT \"{srv}\"\r\nServerRoot \"{srv}\"\r\nListen 127.0.0.1:80\r\n")));
    assert_eq!(h.matches("\nListen ").count(), 1, "Listen hanya sekali");
    assert!(!h.contains("C:/laragon"), "Include mutlak dibuang");
    assert!(h.contains("IncludeOptional conf/extra/*.conf"), "Include relatif dipertahankan");
    assert!(h.contains("#   DocumentRoot \"${SRVROOT}/htdocs\"   # dinonaktifkan Phoron"));
    // Hanya modul yang ada berkasnya; PHP TS tidak butuh proxy.
    assert!(h.contains("LoadModule rewrite_module modules/mod_rewrite.so"));
    assert!(!h.contains("deflate_module") && !h.contains("proxy_module"));
    assert!(h.contains("Alias /phoron \""));
    assert!(!h.contains("RewriteRule"), "pengalihan beranda tidak di konteks server");
    assert!(h.contains("CustomLog "));
    let mp = isi(&paths::etc_apache().join("mod_php.conf"));
    assert!(mp.contains("LoadModule php_module \""));
    assert!(mp.contains(&format!("PHPIniDir \"{}\"", fwd(r.php_ini_dir.as_ref().unwrap()))));
    assert!(!r.php_fastcgi);

    // Tanpa log akses; beranda tidak di akar.
    let o = Opsi { log_akses: false, beranda_di_akar: false, ..Opsi::default() };
    build(&profil(&d), Some(&php), Some(&ap), None, None, &[], &o, Vec::new()).unwrap();
    let h = isi(&paths::etc_apache().join("httpd.conf"));
    assert!(h.contains("# Log akses dimatikan") && !h.contains("CustomLog"));
    assert!(!isi(&paths::sites_enabled().join("000-default.conf")).contains("RewriteRule"));
    let _ = fs::remove_dir_all(&d);
}

/// Log bawaan vendor (relatif ke ServerRoot = folder paket di bin) tidak
/// boleh tersalin: Apache akan menulis ke folder paket, apa pun setelan log
/// rinci. Yang tersisa hanya log milik Phoron di folder logs.
#[cfg(windows)]
#[test]
fn log_vendor_tidak_tersalin() {
    let (_g, d) = paths::sandbox_uji("cfg-logvendor");
    fs::create_dir_all(d.join("www")).unwrap();
    let conf = format!(
        "{CONF}ErrorLog \"logs/error.log\"\nErrorLogFormat \"[%t] %M\"\n<IfModule log_config_module>\n\
         \x20   CustomLog \"logs/access.log\" common\n\x20   customlog logs/lain.log combined\n</IfModule>\n\
         TransferLog \"C:/vendor/transfer.log\"\n"
    );
    let ap = apache_palsu(&d.join("bin"), "2.4.54", &conf);
    let logs = fwd_p(&paths::logs());
    for log_akses in [true, false] {
        let o = Opsi { log_akses, ..Opsi::default() };
        build(&profil(&d), None, Some(&ap), None, None, &[], &o, Vec::new()).unwrap();
        let h = isi(&paths::etc_apache().join("httpd.conf"));
        let aktif: Vec<&str> = h
            .lines()
            .map(str::trim_start)
            .filter(|b| {
                let l = b.to_ascii_lowercase();
                l.starts_with("customlog") || l.starts_with("transferlog") || l.starts_with("errorlog ")
            })
            .collect();
        let mut harap = vec![format!("ErrorLog \"{logs}/apache-error.log\"")];
        if log_akses {
            harap.push(format!("CustomLog \"{logs}/apache-access.log\" common"));
        }
        assert_eq!(aktif, harap, "log_akses={log_akses}");
        assert!(h.contains("#     CustomLog \"logs/access.log\" common   # dinonaktifkan Phoron"));
        assert!(h.contains("# ErrorLog \"logs/error.log\"   # dinonaktifkan Phoron"));
        assert!(h.contains("\r\nErrorLogFormat \"[%t] %M\"\r\n"), "ErrorLogFormat bukan direktif log");
    }
    let _ = fs::remove_dir_all(&d);
}

/// Bawaan: web server hanya di 127.0.0.1. "Bisa diakses dari jaringan"
/// membukanya ke semua antarmuka - kecuali di uji yang menyalakan server
/// sungguhan. MySQL selalu lokal.
#[cfg(windows)]
#[test]
fn dengar_lokal_kecuali_akses_jaringan() {
    let (_g, d) = paths::sandbox_uji("cfg-dengar");
    fs::create_dir_all(d.join("www")).unwrap();
    let ap = apache_palsu(&d.join("bin"), "2.4.54", CONF);
    let m = BinPackage::baru(BinKind::MySql, "mysql-8", &jalur(&d.join(r"bin\mysql-8")), "8.0.30");
    let p = Profile { http_port: 8085, mysql_port: 3309, mysql_id: m.id.clone(), ..profil(&d) };
    let my = "[mysqld]\r\nport=3309\r\nbind-address=127.0.0.1\r\n";
    build(&p, None, Some(&ap), Some(&m), None, &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(isi(&paths::etc_apache().join("httpd.conf")).contains("\r\nListen 127.0.0.1:8085\r\n"));
    assert!(isi(&paths::etc_mysql().join("my.ini")).contains(my));
    let jaringan = Opsi { akses_jaringan: true, ..Opsi::default() };
    build(&p, None, Some(&ap), Some(&m), None, &[], &jaringan, Vec::new()).unwrap();
    assert!(isi(&paths::etc_apache().join("httpd.conf")).contains("\r\nListen 8085\r\n"));
    assert!(isi(&paths::etc_mysql().join("my.ini")).contains(my), "MySQL tetap lokal");
    uji_dengar_lokal(true);
    build(&p, None, Some(&ap), Some(&m), None, &[], &jaringan, Vec::new()).unwrap();
    uji_dengar_lokal(false);
    assert!(isi(&paths::etc_apache().join("httpd.conf")).contains("\r\nListen 127.0.0.1:8085\r\n"));
    assert!(isi(&paths::etc_mysql().join("my.ini")).contains("[mysqld]\r\nport=3309\r\nbind-address=127.0.0.1\r\n"));
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn fastcgi_ditentukan_dll_dan_versi_apache() {
    let (_g, d) = paths::sandbox_uji("cfg-fcgi");
    // NTS di folder tanpa kata "nts": tetap FastCGI, dan modul proxy dimuat.
    let php = php_palsu(&d.join("bin"), "php-8.3", "8.3.0", false, &[], "");
    let ap = apache_palsu(&d.join("bin"), "2.4.54", CONF);
    let r = build(&profil(&d), Some(&php), Some(&ap), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(r.php_fastcgi && pakai_fastcgi(Some(&php)));
    let h = isi(&paths::etc_apache().join("httpd.conf"));
    assert!(h.contains("LoadModule proxy_fcgi_module"));
    let mp = isi(&paths::etc_apache().join("mod_php.conf"));
    assert!(mp.contains("SetHandler \"proxy:fcgi://127.0.0.1:9123/\""));
    assert!(mp.contains(r"m#^proxy:fcgi://127\.0\.0\.1:\d+/(.*)$#"));
    assert_eq!(mp.matches("ProxyFCGISetEnvIf").count(), 1);

    // Apache lama: tanpa ProxyFCGISetEnvIf, dengan peringatan.
    let lama = apache_palsu(&d.join("bin"), "2.4.25", CONF);
    fs::remove_file(gabung(&php.path, "php-cgi.exe")).unwrap();
    let r = build(&profil(&d), Some(&php), Some(&lama), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    let mp = isi(&paths::etc_apache().join("mod_php.conf"));
    assert!(!mp.contains("ProxyFCGISetEnvIf \""));
    let k: Vec<&str> = r.peringatan.iter().map(|p| p.kunci.as_str()).collect();
    assert!(k.iter().any(|x| x.starts_with("Apache {0} belum mengenal ProxyFCGISetEnvIf")));
    assert!(k.contains(&"php-cgi.exe tidak ada di {0}; PHP tidak akan jalan lewat Apache."));
    // Versi tak terbaca dianggap baru.
    assert!(proxy_fcgi_setenvif_ada(Some(&BinPackage::baru(BinKind::Apache, "x", "x", ""))));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn web_server_menurut_pilihan_profil() {
    let (_g, d) = paths::sandbox_uji("cfg-pilih");
    let ap = apache_palsu(&d.join("bin"), "2.4.54", CONF);
    let mut p = profil(&d);
    p.web_server = "nginx".into();
    p.nginx_id = "nginx-1".into();
    let r = build(&p, None, Some(&ap), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(r.httpd_conf.is_none() && r.nginx_conf.is_none());
    assert!(r.peringatan[0].kunci.starts_with("Versi Nginx yang dicatat profil"));

    // Tanpa web server: diam.
    let p = Profile { project_roots: profil(&d).project_roots, ..Profile::default() };
    let r = build(&p, None, Some(&ap), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(r.peringatan.is_empty() && r.httpd_conf.is_none());
    // Beranda tetap ditulis, web = apache bila ada.
    assert!(isi(&beranda_folder().join("index.php")).contains(&format!("'web'     => '{}',", ap.id)));
    let _ = fs::remove_dir_all(&d);
}

fn situs_uji(d: &Path, nama: &str) -> Site {
    let path = jalur(&d.join("www").join(nama));
    fs::create_dir_all(&path).unwrap();
    Site {
        folder: nama.into(),
        path: path.clone(),
        host_name: format!("{nama}.test"),
        root: jalur(&d.join("www")),
        doc_root: path,
        ..Site::default()
    }
}

#[test]
fn ssl_dan_vhost() {
    let (_g, d) = paths::sandbox_uji("cfg-ssl");
    let ap = apache_palsu(&d.join("bin"), "2.4.54", CONF);
    let s = [situs_uji(&d, "blog"), situs_uji(&d, "toko")];
    berkas(&paths::sites_enabled().join("auto.lama.test.conf"), "");
    berkas(&paths::sites_enabled().join("buatan-tangan.conf"), "");
    // Sertifikat + kunci tanpa CA: ssl.conf menyala, vhost belum.
    berkas(&ssl::crt_path(), "x");
    berkas(&ssl::key_path(), "x");
    let r = build(&profil(&d), None, Some(&ap), None, None, &s, &Opsi::default(), Vec::new()).unwrap();
    assert!(r.ssl_enabled);
    // macOS: port < 1024 didengar di semua antarmuka (127.0.0.1:443 ditolak
    // kernel untuk pengguna biasa), dijaga "Require ip 127.0.0.1 ::1" di httpd.conf.
    let harap = if cfg!(unix) { "    Listen 443" } else { "    Listen 127.0.0.1:443" };
    assert!(isi(&paths::etc_apache().join("ssl.conf")).contains(harap));
    let v = isi(&paths::sites_enabled().join("auto.blog.test.conf"));
    assert!(v.contains("<VirtualHost *:80>") && !v.contains("SSLEngine"));
    assert!(!paths::sites_enabled().join("auto.lama.test.conf").exists(), "vhost basi dihapus");
    assert!(paths::sites_enabled().join("buatan-tangan.conf").exists());
    let def = isi(&paths::sites_enabled().join("000-default.conf"));
    assert!(def.contains("<VirtualHost _default_:80>") && def.contains("RewriteRule \"^/?$\" \"/phoron/index.php\" [PT,L]"));
    assert!(isi(&paths::etc_apache().join("mod_php.conf")).contains("# Profil ini tidak memakai PHP."));

    berkas(&ssl::ca_crt_path(), "x");
    build(&profil(&d), None, Some(&ap), None, None, &s, &Opsi::default(), Vec::new()).unwrap();
    let v = isi(&paths::sites_enabled().join("auto.toko.test.conf"));
    assert!(v.contains("<VirtualHost *:443>") && v.contains("SSLEngine on"));
    assert!(isi(&paths::sites_enabled().join("000-default.conf")).contains("_default_:443"));

    // Kunci hilang: HTTPS mati di keduanya.
    fs::remove_file(ssl::key_path()).unwrap();
    let r = build(&profil(&d), None, Some(&ap), None, None, &s, &Opsi::default(), Vec::new()).unwrap();
    assert!(!r.ssl_enabled);
    assert!(isi(&paths::etc_apache().join("ssl.conf")).contains("HTTPS dimatikan"));
    assert!(!isi(&paths::sites_enabled().join("auto.toko.test.conf")).contains("443"));
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
const INI_DASAR: &str = "[PHP]\r\nshort_open_tag = On\r\nmemory_limit = 128M\r\n;extension_dir = \"ext\"\r\n\
extension=mbstring\r\n;extension=curl\r\nzend_extension=php_xdebug.dll\r\n[Date]\r\n;date.timezone =\r\n\
[Session]\r\nsession.save_path = \"/tmp\"\r\n[Lain]\r\nmemory_limit = 64M\r\n";

#[cfg(windows)]
#[test]
fn php_ini_dari_dasar_dengan_penimpaan() {
    let (_g, d) = paths::sandbox_uji("cfg-phpini");
    let php = php_palsu(&d.join("bin"), "php-8.3.12", "8.3.12", true, &["mbstring", "curl", "opcache", "xdebug"], "");
    berkas(Path::new(&gabung(&php.path, "php.ini")), INI_DASAR);
    let mut p = profil(&d);
    kamus_set(&mut p.php_ini_overrides, "Memory_Limit", "512M");
    kamus_set(&mut p.php_ini_overrides, "opcache.enable", "0");
    kamus_set(&mut p.php_ini_overrides, "upload_max_filesize", "64M");
    let mut r = Hasil::default();
    let dir = write_php_ini(&p, &php, &mut r, false, true).unwrap();
    assert_eq!(dir, jalur(&d.join(r"etc\php\php-8.3.12")));
    let t = isi(&Path::new(&dir).join("php.ini"));
    assert!(t.starts_with("; php.ini untuk profil \"Uji\" - dibuat otomatis oleh Phoron.\r\n"));
    assert!(t.contains("short_open_tag = On"), "php.ini yang dipakai jadi dasar");
    assert!(t.contains("\r\nmemory_limit = 512M\r\n"), "kunci asli dipertahankan, nilai profil");
    assert!(t.contains("\r\n;memory_limit = 64M\r\n"), "kemunculan kedua dimatikan");
    assert!(t.contains("\r\n;extension=mbstring\r\n") && t.contains("\r\n;zend_extension=php_xdebug.dll\r\n"));
    assert!(t.contains("\r\ndate.timezone = Asia/Makassar\r\n"));
    assert!(t.contains(&format!("extension_dir = \"{}/ext\"", fwd(&php.path))));
    // opcache.enable ditimpa profil; sisanya setelan Phoron.
    assert!(t.contains("opcache.enable = 0\r\n") && t.contains("opcache.revalidate_freq = 0\r\n"));
    assert!(t.contains("upload_max_filesize = 64M"));
    // Ekstensi diambil alih dari dasar (mbstring, xdebug) dengan direktif benar.
    assert_eq!(r.ekstensi_diambil, Some(vec!["mbstring".to_string(), "xdebug".to_string()]));
    assert!(t.contains("\r\nextension = mbstring\r\nzend_extension = xdebug\r\n"));
    assert!(t.contains("; --- opcache (setelan Phoron, bukan daftar ekstensi profil) ---\r\nzend_extension = opcache\r\n"));

    // Keluaran Phoron sendiri tidak jadi dasar: tulis ke folder PHP, lalu ulangi.
    let mut r = Hasil::default();
    berkas(&d.join(r"bin\php-8.3.12\php.ini-production"), "[PHP]\nprod = 1\n");
    write_php_ini(&p, &php, &mut r, true, false).unwrap();
    assert!(Path::new(&gabung(&php.path, "php.ini.sebelum-phoron")).is_file(), "asli dicadangkan");
    assert!(r.peringatan.is_empty(), "folder di bawah bin Phoron: tanpa peringatan");
    let pertama = isi(&Path::new(&php.path).join("php.ini"));
    write_php_ini(&p, &php, &mut Hasil::default(), true, false).unwrap();
    assert_eq!(isi(&Path::new(&php.path).join("php.ini")), pertama, "tidak menumpuk");
    assert!(!pertama.contains("opcache.revalidate_freq"), "opcache mati: tanpa setelan opcache");
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn ekstensi_disaring_dan_bentuk_lama() {
    let (_g, d) = paths::sandbox_uji("cfg-ext");
    let php = php_palsu(&d.join("bin"), "php-5.6.40", "5.6.40", true, &["mbstring", "gd2", "oci8_12c"], "[PHP]\n");
    berkas(&d.join(r"bin\php-5.6.40\ext\php_mysqli.dllaaa"), "");
    assert_eq!(available_extensions(Some(&php)), vec!["gd2", "mbstring", "oci8_12c"]);
    assert_eq!(ekstensi_disarankan(Some(&php)), vec!["mbstring", "gd2"]);
    let mut p = profil(&d);
    p.php_extensions = vec!["mbstring".into(), "MBString".into(), "mysqli".into(), "oci8_12c".into()];
    let mut r = Hasil::default();
    let dir = write_php_ini(&p, &php, &mut r, false, true).unwrap();
    let t = isi(&Path::new(&dir).join("php.ini"));
    assert_eq!(t.matches("extension = php_mbstring.dll").count(), 1, "PHP < 7.2: nama DLL, sekali saja");
    assert!(!t.contains("mysqli"));
    assert!(r.ekstensi_diambil.is_none());
    let k: Vec<String> = r.peringatan.iter().map(teks).collect();
    assert!(k.iter().any(|x| x.contains("tidak ada DLL-nya di php-5.6.40") && x.contains(": mysqli.")));
    // Instant Client: tergantung mesin, tapi oci8 hanya ditulis bila layak.
    let layak = oracle::periksa(Some(&php), None).layak;
    assert_eq!(t.contains("php_oci8_12c.dll"), layak);
    // Profil asli tidak diubah.
    assert_eq!(p.php_extensions.len(), 4);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn ekstensi_aktif_dari_teks() {
    let t = "extension=php_MBSTRING.dll\n  zend_extension = \"C:\\php\\ext\\php_xdebug.dll\" ; x\n;extension=curl\n\
extension_dir=ext\nextension = \"gd\"\nextension=mbstring\nextension= ;kosong\n";
    assert_eq!(ekstensi_aktif(t), vec!["mbstring", r"c:\php\ext\php_xdebug", "gd"]);
    assert!(baris_ekstensi(";  Zend_Extension  =x") && !baris_ekstensi("extension_dir = x"));
    assert_eq!(kunci_ini("; session.save_path = x"), Some("session.save_path"));
    assert_eq!(kunci_ini("[PHP]"), None);
    assert!(include_mutlak("IncludeOptional \"d:/x\"") && include_mutlak("include  C:/x"));
    assert!(!include_mutlak("Include conf/x.conf") && !include_mutlak("IncludeC:/x"));
    let p = BinPackage::baru(BinKind::Php, "p", "p", "7.2.0");
    assert_eq!(extension_value(&p, "gd"), "gd");
}

#[cfg(windows)]
#[test]
fn kolam_php_per_situs() {
    let (_g, d) = paths::sandbox_uji("cfg-kolam");
    let php = php_palsu(&d.join("bin"), "php-8.3.12", "8.3.12", true, &["mbstring"], "");
    let k56 = php_palsu(&d.join("bin"), "php-5.6.40", "5.6.40", false, &["mbstring", "gd2"], "extension=php_gd2.dll\n");
    let k74 = php_palsu(&d.join("bin"), "php-7.4.0", "7.4.0", false, &[], "");
    fs::remove_file(gabung(&k74.path, "php-cgi.exe")).unwrap();
    let ap = apache_palsu(&d.join("bin"), "2.4.54", CONF);
    let lama = situs_uji(&d, "lama");
    let ci = situs_uji(&d, "ci 2");
    let s = [lama.clone(), ci.clone(), situs_uji(&d, "baru")];
    let kolam = vec![
        Kolam::baru(k56.clone(), Vec::new(), vec![("memory_limit".into(), "1G".into())], vec![lama.clone(), ci.clone()]),
        Kolam::baru(k74.clone(), Vec::new(), Vec::new(), vec![situs_uji(&d, "baru")]),
        Kolam::baru(k56.clone(), Vec::new(), Vec::new(), Vec::new()),
    ];
    let mut p = profil(&d);
    p.php_extensions = vec!["mbstring".into()];
    let r = build(&p, Some(&php), Some(&ap), None, None, &s, &Opsi::default(), kolam.clone()).unwrap();
    assert_eq!(r.kolam.len(), 1);
    assert_eq!(r.kolam[0].port, 9124);
    assert_eq!(r.kolam[0].folder_ini, jalur(&d.join(r"etc\php\php-5.6.40")));
    assert!(r.ekstensi_diambil.is_none(), "ambil alih kolam tidak bocor ke profil");
    let kolam_ini = isi(&d.join(r"etc\php\php-5.6.40\php.ini"));
    assert!(kolam_ini.contains("profil \"Uji - PHP 5.6.40 per situs\""));
    assert!(kolam_ini.contains("extension = php_gd2.dll") && kolam_ini.contains("memory_limit = 1G"));
    assert!(r.peringatan.iter().any(|w| w.kunci == "php-cgi.exe tidak ada di {0}, jadi {1} memakai PHP profil."));
    let mp = isi(&paths::etc_apache().join("mod_php.conf"));
    assert!(mp.contains(&format!("<Directory \"{}\">\r\n    CGIPassAuth On", fwd(&ci.path))));
    assert!(mp.contains("SetHandler \"proxy:fcgi://127.0.0.1:9124/\""));
    assert_eq!(mp.matches("ProxyFCGISetEnvIf \"").count(), 1);
    assert!(isi(&paths::etc_apache().join("httpd.conf")).contains("proxy_fcgi_module"));
    let b = isi(&beranda_folder().join("index.php"));
    assert!(b.contains("'nama' => 'lama'") && b.contains("'php' => '5.6.40'") && b.contains("'php' => '8.3.12'"));

    // Apache lama: semua situs ikut PHP profil.
    let tua = apache_palsu(&d.join("bin"), "2.4.23", CONF);
    let r = build(&p, Some(&php), Some(&tua), None, None, &s, &Opsi::default(), kolam.clone()).unwrap();
    assert!(r.kolam.is_empty());
    let w = r.peringatan.iter().find(|w| w.kunci.starts_with("Versi PHP per situs butuh Apache 2.4.26")).unwrap();
    assert_eq!(w.args, vec!["2.4.23".to_string()]);

    // Nginx: server situs kolam ke port kolam, location berkutip di localhost.
    let ng = BinPackage::baru(BinKind::Nginx, "nginx-1.27", &jalur(&d.join(r"bin\nginx")), "1.27.0");
    p.web_server = "nginx".into();
    p.nginx_id = ng.id.clone();
    let r = build(&p, Some(&php), None, None, Some(&ng), &s, &Opsi::default(), kolam).unwrap();
    let n = isi(r.nginx_conf.as_ref().unwrap());
    assert!(n.contains("        location ^~ \"/ci 2/\" {   # PHP 5.6.40\r\n"));
    assert!(n.contains("server_name  lama.test;\r\n") && n.matches("fastcgi_pass   127.0.0.1:9124;").count() >= 3);
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn nginx_params_dan_hash() {
    let (_g, d) = paths::sandbox_uji("cfg-nginx");
    let ng = BinPackage::baru(BinKind::Nginx, "nginx-1.27", &jalur(&d.join(r"bin\nginx")), "1.27.0");
    let mut p = profil(&d);
    p.web_server = "nginx".into();
    p.nginx_id = ng.id.clone();
    let panjang = Site { host_name: "bandarmasih-mobile-pm-service.test".into(), ..situs_uji(&d, "x") };
    let o = Opsi { log_akses: false, ..Opsi::default() };
    let r = build(&p, None, None, None, Some(&ng), &[panjang], &o, Vec::new()).unwrap();
    assert!(r.php_fastcgi);
    assert_eq!(r.peringatan[0].kunci, "Nginx melayani PHP lewat FastCGI; php-cgi.exe tidak ditemukan.");
    let n = isi(r.nginx_conf.as_ref().unwrap());
    let fp = paths::etc_nginx().join("fastcgi_params");
    assert!(fp.is_file(), "fastcgi_params minimal ditulis Phoron");
    assert!(n.contains(&format!("include        \"{}\";", fwd_p(&fp))));
    assert!(n.contains("server_names_hash_bucket_size 64;") && n.contains("access_log off;"));
    assert!(n.contains("location = / { rewrite ^ /phoron/index.php last; }"));
    assert_eq!(n.matches("location = /").count(), 1, "beranda di akar hanya server bawaan");

    // Paket membawa fastcgi_params sendiri.
    berkas(&d.join(r"bin\nginx\conf\fastcgi_params"), "x");
    build(&p, None, None, None, Some(&ng), &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(isi(&paths::etc_nginx().join("nginx.conf")).contains("/bin/nginx/conf/fastcgi_params\";"));

    assert_eq!(ember_hash(&["a".repeat(57)]), 128);
    assert_eq!(ember_hash(&["a".repeat(56)]), 64);
    assert_eq!(ember_hash(&["a".repeat(5000)]), 1024);
    assert_eq!(maks_hash(65), 1024);
    assert_eq!(maks_hash(10_000), 16384);
    assert_eq!(kutip_nginx(r#"a\"b"#), r#"a\\\"b"#);
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn folder_data_mysql_tidak_dipakai_bersama() {
    let (_g, d) = paths::sandbox_uji("cfg-mysql");
    let a_dir = d.join(r"x1\mysql");
    let b_dir = d.join(r"x2\mysql");
    fs::create_dir_all(&a_dir).unwrap();
    fs::create_dir_all(&b_dir).unwrap();
    let mut a = BinPackage::baru(BinKind::MySql, "mysql", &jalur(&a_dir), "10.1.36");
    a.source_root = r"C:\x1".into();
    a.kembar = true;
    let mut b = BinPackage::baru(BinKind::MySql, "mysql", &jalur(&b_dir), "10.1.38");
    b.source_root = r"C:\x2".into();
    b.kembar = true;
    b.kunci = "mysql@C-x2".into();

    let da = mysql_data_dir(&a);
    assert_eq!(da, jalur(&d.join(r"data\mysql")));
    fs::create_dir_all(&da).unwrap();
    catat_pemilik_data(&da, Some(&a));
    // Kembaran kedua tidak boleh ikut folder data yang pertama.
    assert_eq!(mysql_data_dir(&b), jalur(&d.join(r"data\mysql@C-x2")));
    // Ejaan lain jalur pemilik tetap dikenali.
    fs::write(Path::new(&da).join(BERKAS_PEMILIK), fwd(&a.path).to_uppercase() + "/").unwrap();
    assert_eq!(mysql_data_dir(&a), da);

    // Paket unik yang pindah tempat memakai folder lamanya.
    let mut u = BinPackage::baru(BinKind::MySql, "mysql-8", &jalur(&d.join(r"baru\mysql-8")), "8.0.30");
    u.source_root = jalur(&d.join("baru"));
    let lama = d.join(r"data\mysql-8");
    fs::create_dir_all(&lama).unwrap();
    fs::write(lama.join(BERKAS_PEMILIK), r"Z:\hilang\mysql-8").unwrap();
    assert_eq!(mysql_data_dir(&u), jalur(&lama));
    catat_pemilik_data(&jalur(&lama), Some(&u));
    assert_eq!(pemilik_data(&jalur(&lama)), Some(u.path.clone()));

    let m = write_my_ini(&Profile { mysql_port: 3307, ..Profile::default() }, &u, false).unwrap();
    let t = isi(&m);
    assert!(t.contains("[mysqld]\r\nport=3307\r\n") && t.contains(&format!("datadir=\"{}\"", fwd_p(&lama))));
    // Port klasik DAN X Plugin MySQL 8 (33060) sama-sama hanya lokal, selalu.
    assert!(t.contains("\r\nbind-address=127.0.0.1\r\nloose-mysqlx_bind_address=127.0.0.1\r\nbasedir="));
    assert!(t.ends_with("sql_mode=\"NO_ENGINE_SUBSTITUTION\"\r\n"));
    assert!(!t.contains("flush_log_at_trx_commit") && !t.contains("sync_binlog"), "mode cepat bawaan mati");

    // Mode cepat: dua baris berawalan loose- di akhir [mysqld], sisanya tetap.
    let m = write_my_ini(&Profile { mysql_port: 3307, ..Profile::default() }, &u, true).unwrap();
    let cepat = isi(&m);
    assert!(cepat.starts_with(t.trim_end_matches("\r\n")));
    assert!(cepat.ends_with(
        "loose-innodb_flush_log_at_trx_commit=2\r\nloose-sync_binlog=0\r\n"
    ));
    assert!(!cepat.contains("performance_schema") && !cepat.contains("skip-name-resolve"));
    assert!(nama_pendek(&jalur(&d)).is_some());
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn tanpa_php_ini_contoh_dan_folder_luar_bin() {
    let (_g, d) = paths::sandbox_uji("cfg-luar");
    let php = php_palsu(&d.join("luar"), "php-8.2", "8.2.0", true, &[], "");
    let mut r = Hasil::default();
    write_php_ini(&profil(&d), &php, &mut r, true, true).unwrap();
    let k: Vec<&str> = r.peringatan.iter().map(|p| p.kunci.as_str()).collect();
    assert!(k[0].starts_with("php.ini ditulis ke {0}, folder yang TIDAK milik Phoron."));
    assert_eq!(k[1], "Tidak ada php.ini contoh di {0}; dibuat dari nol.");
    let t = isi(&Path::new(&php.path).join("php.ini"));
    assert!(t.contains("; --- disetel Phoron ---\r\nextension_dir = "));
    // Tanpa apa pun di ext: tidak ada yang diambil alih.
    assert!(r.ekstensi_diambil.is_none());
    let _ = fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// Butir yang dulu hanya dijaga uji C# (UjiKonfigurasiIkutWebServer, UjiFastCgi,
// UjiOpcache, UjiXdebug, UjiWarisanPhpIni, UjiPhpIniKeFolderPhp, UjiPemindai,
// UjiPhpPerSitus, UjiKonfigurasiNginx, UjiPaketKembar). Uji dengan biner
// sungguhan ada di `uji_nyata`.

/// Baris LoadModule yang AKTIF untuk modul ini. Sekadar mencari nama berkas
/// selalu lulus bila httpd.conf vendor memuat "#LoadModule ..." yang
/// dikomentari - penjaga C# pernah buta karena itu.
fn modul_aktif(conf: &str, modul: &str) -> bool {
    let nama = format!("{modul}_module");
    conf.lines().any(|b| {
        let mut k = b.split_whitespace();
        k.next().is_some_and(|x| x.eq_ignore_ascii_case("LoadModule")) && k.next() == Some(nama.as_str())
    })
}

/// Nilai kunci yang BERLAKU: baris terakhir yang tidak dikomentari (PHP
/// membaca dari atas ke bawah, blok Phoron ada di bawah berkas dasar).
fn nilai_ini(isi: &str, kunci: &str) -> Option<String> {
    let mut hasil = None;
    for b in isi.lines() {
        let t = b.trim();
        if t.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            if k.trim() == kunci {
                hasil = Some(v.trim().to_string());
            }
        }
    }
    hasil
}

/// Jumlah baris aktif `<direktif> = ...` yang nilainya menyebut `nama`.
/// `direktif` "extension" TIDAK mencakup zend_extension.
fn baris_muat(isi: &str, direktif: &str, nama: &str) -> usize {
    isi.lines()
        .filter(|b| {
            let t = b.trim().to_ascii_lowercase();
            match t.split_once('=') {
                Some((k, v)) => k.trim() == direktif && v.trim().trim_start_matches("php_").starts_with(nama),
                None => false,
            }
        })
        .count()
}

#[test]
fn web_server_kosong_atau_hilang_dikeluhkan_dengan_benar() {
    let (_g, d) = paths::sandbox_uji("cfg-pilih-kosong");
    let ap = apache_palsu(&d.join("bin"), "2.4.54", CONF);
    // Profil bernginx yang versinya dikosongkan, Apache kebetulan ada (apache_id
    // terisi): tidak boleh jatuh ke config Apache, dan tidak menyebut Apache.
    let mut p = profil(&d);
    p.web_server = "nginx".into();
    p.nginx_id = String::new();
    let r = build(&p, None, Some(&ap), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(r.httpd_conf.is_none() && r.nginx_conf.is_none());
    assert!(!paths::etc_apache().join("httpd.conf").exists(), "config Apache ditulis untuk profil bernginx");
    let k: Vec<String> = r.peringatan.iter().map(teks).collect();
    assert!(!k.iter().any(|x| x.contains("Apache")), "{k:?}");

    // Web server yang DIMINTA tapi tidak ada tetap dikeluhkan, menyebut jenisnya.
    p.nginx_id = "nginx-9.9.9".into();
    let r = build(&p, None, None, None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(r.peringatan.iter().map(teks).any(|x| x.contains("Nginx") && !x.contains("Apache")));
    let r = build(&profil(&d), None, None, None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(r.httpd_conf.is_none());
    assert!(r.peringatan.iter().map(teks).any(|x| x.contains("Apache")));
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn fastcgi_alamat_script_filename_dan_modul_proxy() {
    let (_g, d) = paths::sandbox_uji("cfg-fcgi2");
    let ap = apache_palsu(&d.join("bin"), "2.4.54", CONF);
    // Pemindai menebak thread-safe dari nama folder, tapi DLL modul Apache-nya
    // tidak ada: tetap FastCGI, dan modul proxy ikut dimuat.
    let mut php = php_palsu(&d.join("bin"), "php-8.3-uji", "8.3.12", false, &[], "");
    php.thread_safe = true;
    let r = build(&profil(&d), Some(&php), Some(&ap), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(r.php_fastcgi, "malah memakai mod_php");
    let h = isi(r.httpd_conf.as_ref().unwrap());
    assert!(modul_aktif(&h, "proxy") && modul_aktif(&h, "proxy_fcgi"), "jalur FastCGI tanpa modulnya");
    let mp = isi(&paths::etc_apache().join("mod_php.conf"));
    assert!(mp.contains(&format!("fcgi://127.0.0.1:{}/\"", r.fastcgi_port)), "alamat FastCGI tanpa garis miring");
    assert!(mp.contains("SCRIPT_FILENAME") && mp.contains(setel_nama_berkas_fcgi()));
    assert!(!mp.contains("%{DOCUMENT_ROOT}%{REQUEST_URI}"), "rakitan lama salah untuk Alias /phoron");
    assert!(!mp.contains("LoadModule php"), "FastCGI tidak memuat modul PHP Apache");

    // PHP thread-safe tanpa kolam: tidak ada modul proxy maupun blok FastCGI.
    let ts = php_palsu(&d.join("bin"), "php-8.3.12", "8.3.12", true, &[], "");
    let r = build(&profil(&d), Some(&ts), Some(&ap), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(!r.php_fastcgi);
    let h = isi(r.httpd_conf.as_ref().unwrap());
    assert!(!modul_aktif(&h, "proxy") && !modul_aktif(&h, "proxy_fcgi"));
    let mp = isi(&paths::etc_apache().join("mod_php.conf"));
    assert!(!mp.contains("proxy:fcgi") && !mp.contains("ProxyFCGISetEnvIf"));
    assert!(mp.contains("LoadModule php_module \""));
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn opcache_dan_xdebug_lewat_zend_extension() {
    let (_g, d) = paths::sandbox_uji("cfg-opcache");
    let php = php_palsu(&d.join("bin"), "php-8.3.12", "8.3.12", true, &["mbstring", "opcache", "xdebug"], "");
    let tulis = |p: &Profile, opcache: bool| -> String {
        let dir = write_php_ini(p, &php, &mut Hasil::default(), false, opcache).unwrap();
        isi(&Path::new(&dir).join("php.ini"))
    };
    // Profil SENGAJA tidak menyebut opcache: profil lama tidak akan pernah menyebutnya.
    let mut p = profil(&d);
    p.php_extensions = vec!["mbstring".into()];
    let t = tulis(&p, true);
    assert_eq!(baris_muat(&t, "zend_extension", "opcache"), 1, "opcache tidak dimuat");
    assert_eq!(baris_muat(&t, "extension", "opcache"), 0, "opcache sebagai extension biasa tidak dimuat PHP");
    assert_eq!(nilai_ini(&t, "opcache.enable").as_deref(), Some("1"));
    // Dua syarat ngoding: berkas yang baru disimpan berlaku pada permintaan berikutnya.
    assert_eq!(nilai_ini(&t, "opcache.validate_timestamps").as_deref(), Some("1"));
    assert_eq!(nilai_ini(&t, "opcache.revalidate_freq").as_deref(), Some("0"));
    assert_eq!(nilai_ini(&t, "opcache.enable_cli").as_deref(), Some("0"));

    // Sakelar mati benar-benar mematikan.
    let t = tulis(&p, false);
    assert_eq!(baris_muat(&t, "zend_extension", "opcache"), 0);
    assert_eq!(nilai_ini(&t, "opcache.enable"), None);

    // Profil tetap berhak menimpa setelan opcache.
    let mut timpa = p.clone();
    kamus_set(&mut timpa.php_ini_overrides, "opcache.memory_consumption", "256");
    assert_eq!(nilai_ini(&tulis(&timpa, true), "opcache.memory_consumption").as_deref(), Some("256"));

    // Profil yang MEMANG menyebut opcache tidak memuatnya dua kali.
    let mut sebut = p.clone();
    sebut.php_extensions = vec!["mbstring".into(), "opcache".into()];
    assert_eq!(baris_muat(&tulis(&sebut, true), "zend_extension", "opcache"), 1);

    // xdebug lewat zend_extension ("Xdebug MUST be loaded as a Zend extension").
    let mut xd = p.clone();
    xd.php_extensions = vec!["mbstring".into(), "xdebug".into()];
    let t = tulis(&xd, false);
    assert!(t.contains("\r\nzend_extension = xdebug\r\n"));
    assert_eq!(baris_muat(&t, "extension", "xdebug"), 0);
    assert!(t.contains("\r\nextension = mbstring\r\n"), "ekstensi biasa tetap extension");
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn ekstensi_bentuk_dll_menurut_versi() {
    let p = |v: &str| BinPackage::baru(BinKind::Php, "p", "p", v);
    assert_eq!(extension_value(&p("5.6.40"), "curl"), "php_curl.dll");
    assert_eq!(extension_value(&p("7.1.33"), "curl"), "php_curl.dll");
    assert_eq!(extension_value(&p("7.2.0"), "curl"), "curl");
    assert_eq!(extension_value(&p("8.3.12"), "curl"), "curl");
}

#[cfg(windows)]
#[test]
fn warisan_php_ini_php_lama_dan_keluaran_phoron() {
    let (_g, d) = paths::sandbox_uji("cfg-warisan");
    let php = php_palsu(
        &d.join("bin"),
        "php-5.6.40",
        "5.6.40",
        true,
        &["mbstring", "exif", "gd2"],
        "short_open_tag = Off\nmemory_limit = 128M\nmax_input_vars = 1000\n",
    );
    let ini_php = Path::new(&php.path).join("php.ini");
    // Folder PHP pinjaman dari Laragon: short_open_tag=On bertahun-tahun.
    berkas(
        &ini_php,
        "short_open_tag = On\nmax_input_vars = 5000\nextension=php_mbstring.dll\n\
         extension=php_exif.dll   ; harus setelah mbstring\n;extension=php_tidak_dipakai.dll\nextension=php_gd2.dll\n",
    );
    let tulis = |p: &Profile| -> (String, Hasil) {
        let mut r = Hasil::default();
        let dir = write_php_ini(p, &php, &mut r, false, false).unwrap();
        (isi(&Path::new(&dir).join("php.ini")), r)
    };

    // Profil belum punya daftar: php.ini yang dipakai jadi dasar, ekstensinya diambil alih.
    let (t, r) = tulis(&profil(&d));
    assert!(t.contains("\r\nshort_open_tag = On\r\n"), "short_open_tag dari php.ini yang dipakai");
    assert!(t.contains("\r\nmax_input_vars = 5000\r\n"));
    assert_eq!(r.ekstensi_diambil, Some(vec!["mbstring".to_string(), "exif".into(), "gd2".into()]));
    assert!(t.contains("\r\nextension = php_mbstring.dll\r\n"), "PHP < 7.2: nama DLL");
    let (im, ie) = (t.find("extension = php_mbstring.dll").unwrap(), t.find("extension = php_exif.dll").unwrap());
    assert!(im < ie, "urutan dipertahankan (exif setelah mbstring)");

    // Profil yang sudah punya daftar tidak diambil alih.
    let mut punya = profil(&d);
    punya.php_extensions = vec!["gd2".into()];
    let (t, r) = tulis(&punya);
    assert!(r.ekstensi_diambil.is_none());
    assert!(!t.contains("extension = php_mbstring.dll") && t.contains("\r\nextension = php_gd2.dll\r\n"));

    // Penimpaan profil mengalahkan php.ini dasar.
    let mut timpa = profil(&d);
    kamus_set(&mut timpa.php_ini_overrides, "short_open_tag", "Off");
    assert_eq!(nilai_ini(&tulis(&timpa).0, "short_open_tag").as_deref(), Some("Off"));

    // php.ini yang ternyata keluaran Phoron tidak dijadikan dasar (tidak menumpuk).
    let (pertama, _) = tulis(&profil(&d));
    fs::write(&ini_php, &pertama).unwrap();
    let (kedua, _) = tulis(&profil(&d));
    assert_eq!(kedua.matches(PENANDA_BUATAN_PHORON).count(), 1, "keluaran Phoron dipakai sebagai dasar");
    assert!(kedua.len() < pertama.len() + 200, "{} lalu {}", pertama.len(), kedua.len());
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn cadangan_bukan_keluaran_phoron() {
    let (_g, d) = paths::sandbox_uji("cfg-cadangan");
    // Folder PHP TANPA php.ini (zip windows.php.net): hanya bawaan vendor.
    let php = php_palsu(&d.join("bin"), "php-8.4.1", "8.4.1", true, &[], "[PHP]\nshort_open_tag = Off\nmemory_limit = 128M\n");
    let ini_php = Path::new(&php.path).join("php.ini");
    let cadangan = Path::new(&php.path).join("php.ini.sebelum-phoron");
    let mut p = profil(&d);
    kamus_set(&mut p.php_ini_overrides, "memory_limit", "1G");

    write_php_ini(&p, &php, &mut Hasil::default(), true, false).unwrap();
    assert!(isi(&ini_php).contains("\r\nmemory_limit = 1G\r\n"));
    // Terapkan kedua: php.ini yang ada keluaran Phoron, bukan yang asli.
    write_php_ini(&p, &php, &mut Hasil::default(), true, false).unwrap();
    assert!(!cadangan.exists(), "keluaran Phoron ikut dicadangkan sebagai php.ini asli");

    // Penimpaan dibuang dari profil: nilainya kembali ke bawaan vendor.
    p.php_ini_overrides.clear();
    write_php_ini(&p, &php, &mut Hasil::default(), true, false).unwrap();
    let t = isi(&ini_php);
    assert!(t.contains("\r\nmemory_limit = 128M\r\n") && !t.contains("1G"), "penimpaan lama membeku: {t}");

    // Cadangan tercemar dari versi lama tidak dijadikan dasar, dan tidak dihapus.
    fs::write(&cadangan, "; php.ini untuk profil \"Lama\" - dibuat otomatis oleh Phoron.\r\nmemory_limit = 2G\r\n")
        .unwrap();
    write_php_ini(&p, &php, &mut Hasil::default(), true, false).unwrap();
    let t = isi(&ini_php);
    assert!(t.contains("\r\nmemory_limit = 128M\r\n") && !t.contains("2G"), "cadangan tercemar jadi dasar: {t}");
    assert!(cadangan.is_file());
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn php_ini_ke_folder_php_cadangan_sekali_dan_baku_tidak_menyentuh() {
    let (_g, d) = paths::sandbox_uji("cfg-kefolder");
    // Folder PHP TIRUAN di luar bin Phoron (mis. milik Laragon).
    let php = php_palsu(&d.join("luar"), "php-palsu", "8.3.0", true, &[], "memory_limit = 128M\nextension=php_bawaan.dll\n");
    let ini_php = Path::new(&php.path).join("php.ini");
    let cadangan = Path::new(&php.path).join("php.ini.sebelum-phoron");
    berkas(&ini_php, "; punya pengelola lain\nmemory_limit = 999M\nextension=php_punya_orang.dll\n");
    let mut p = profil(&d);
    kamus_set(&mut p.php_ini_overrides, "memory_limit", "256M");

    let mut r1 = Hasil::default();
    let dir = write_php_ini(&p, &php, &mut r1, true, false).unwrap();
    assert_eq!(dir, php.path, "php.ini ditulis ke folder PHP");
    assert!(isi(&cadangan).contains("punya pengelola lain"), "cadangan berisi berkas asli");
    let isi1 = isi(&ini_php);
    assert!(isi1.contains("\r\nmemory_limit = 256M\r\n"));
    assert!(!isi1.contains("\nextension=php_punya_orang.dll"), "ekstensi pengelola lain tidak dimatikan");
    assert!(r1.peringatan.iter().map(teks).any(|w| w.contains("TIDAK milik Phoron")));

    // Ditulis dua kali: tidak menumpuk, cadangan tidak ditimpa hasil Phoron.
    write_php_ini(&p, &php, &mut Hasil::default(), true, false).unwrap();
    assert_eq!(isi(&ini_php).len(), isi1.len());
    assert!(isi(&cadangan).contains("punya pengelola lain"));

    // Baku (mati): menulis ke etc\php, folder PHP tidak disentuh.
    fs::write(&ini_php, "; disentuh pengelola lain\n").unwrap();
    let dir4 = write_php_ini(&p, &php, &mut Hasil::default(), false, false).unwrap();
    assert_eq!(dir4, jalur(&d.join(r"etc\php\php-palsu")));
    assert_eq!(isi(&ini_php), "; disentuh pengelola lain\n");
    let _ = fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn kolam_tidak_menyentuh_situs_lain_dan_profil_tetap_mod_php() {
    let (_g, d) = paths::sandbox_uji("cfg-kolam2");
    let ts = php_palsu(&d.join("bin"), "php-8.3.12", "8.3.12", true, &["mbstring"], "");
    let lain = php_palsu(&d.join("bin"), "php-7.4.0", "7.4.0", false, &["curl"], "extension=curl\n");
    let ap = apache_palsu(&d.join("bin"), "2.4.54", CONF);
    let (a, b) = (situs_uji(&d, "lama"), situs_uji(&d, "baru"));
    let s = [a.clone(), b.clone()];
    let mut p = profil(&d);
    p.php_extensions = vec!["mbstring".into()];

    // Tanpa penimpaan: tidak ada kolam, tidak ada ongkos proxy.
    let r = build(&p, Some(&ts), Some(&ap), None, None, &s, &Opsi::default(), Vec::new()).unwrap();
    assert!(r.kolam.is_empty());
    assert!(!modul_aktif(&isi(r.httpd_conf.as_ref().unwrap()), "proxy_fcgi"));
    assert!(!isi(&paths::etc_apache().join("mod_php.conf")).contains("proxy:fcgi"));

    let kolam = vec![Kolam::baru(lain.clone(), vec!["curl".into()], Vec::new(), vec![b.clone()])];
    let r = build(&p, Some(&ts), Some(&ap), None, None, &s, &Opsi::default(), kolam).unwrap();
    assert_eq!(r.kolam.len(), 1);
    assert_eq!(r.kolam[0].port, r.fastcgi_port + 1, "port sesudah php-cgi profil");
    assert!(!r.php_fastcgi, "PHP profil tetap mod_php");
    let mp = isi(&paths::etc_apache().join("mod_php.conf"));
    assert!(mp.contains("LoadModule php_module \""));
    assert!(mp.contains(&format!("<Directory \"{}\">", fwd(&b.path))));
    assert!(mp.contains(&format!("SetHandler \"proxy:fcgi://127.0.0.1:{}/\"", r.fastcgi_port + 1)));
    assert!(!mp.contains(&fwd(&a.path)), "folder situs A ikut disentuh");
    assert!(mp.contains("CGIPassAuth On") && mp.contains(setel_nama_berkas_fcgi()));
    assert!(modul_aktif(&isi(r.httpd_conf.as_ref().unwrap()), "proxy_fcgi"));
    // php.ini kolam memakai daftar ekstensinya SENDIRI.
    let ki = isi(&Path::new(&r.kolam[0].folder_ini).join("php.ini"));
    assert_eq!(baris_muat(&ki, "extension", "curl"), 1);
    assert_eq!(baris_muat(&ki, "extension", "mbstring"), 0, "daftar profil bocor ke PHP versi lain");
    assert!(r.ekstensi_diambil.is_none());
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn nginx_log_akses_beranda_dan_include_ada() {
    let (_g, d) = paths::sandbox_uji("cfg-nginx2");
    let ng = BinPackage::baru(BinKind::Nginx, "nginx-1.27", &jalur(&paths::gabung(&d, r"bin\nginx")), "1.27.0");
    berkas(&paths::gabung(&d, r"bin\nginx\conf\mime.types"), "types {}\n");
    let php = php_palsu(&d.join("bin"), "php-8.3.12", "8.3.12", false, &[], "");
    let mut p = profil(&d);
    p.web_server = "nginx".into();
    p.nginx_id = ng.id.clone();
    let s = [situs_uji(&d, "toko")];

    let r = build(&p, Some(&php), None, None, Some(&ng), &s, &Opsi::default(), Vec::new()).unwrap();
    let n = isi(r.nginx_conf.as_ref().unwrap());
    assert!(n.contains("nginx-access.log") && !n.contains("access_log off"), "log rinci menyala");
    assert_eq!(n.matches("location = / ").count(), 1, "beranda di akar hanya server bawaan");
    // Setiap berkas yang di-include ada (nginx menolak SELURUH config bila tidak),
    // dan tidak ada include bernama telanjang.
    for b in n.lines().map(str::trim).filter(|b| b.starts_with("include ")) {
        let j = b.split('"').nth(1).unwrap_or_else(|| panic!("include tanpa jalur penuh: {b}"));
        assert!(Path::new(j).is_file(), "berkas include tidak ada: {j}");
    }

    let o = Opsi { log_akses: false, beranda_di_akar: false, ..Opsi::default() };
    let r = build(&p, Some(&php), None, None, Some(&ng), &s, &o, Vec::new()).unwrap();
    let n = isi(r.nginx_conf.as_ref().unwrap());
    assert!(n.contains("access_log off;") && !n.contains("nginx-access.log"));
    assert!(!n.contains("location = /"), "beranda di akar mati: tidak ada pengalihan");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn folder_php_ini_paket_kembar_terpisah() {
    let (_g, d) = paths::sandbox_uji("cfg-kembar-ini");
    let pk = |path: &str, root: &str, versi: &str| {
        let mut p = BinPackage::baru(BinKind::Php, "php", path, versi);
        p.source_root = root.into();
        p
    };
    let mut v = vec![pk(r"D:\xampp\php", r"D:\xampp", "5.6.40"), pk(r"C:\xampp\php", r"C:\xampp", "5.6.38")];
    crate::bin::tandai_kembar(&mut v);
    assert_ne!(folder_php_ini(&v[0], false), folder_php_ini(&v[1], false), "php.ini kembar dipakai bersama");
    // Paket yang selama ini dipakai tidak berpindah folder php.ini.
    assert_eq!(folder_php_ini(&v[0], false), jalur(&paths::gabung(&d, r"etc\php\php")));
    assert_eq!(folder_php_ini(&v[1], true), r"C:\xampp\php");
    let _ = fs::remove_dir_all(&d);
}

/// Padanan UjiFolderDataKembar C#: folder data lama tanpa penanda tetap milik
/// paket yang dulu memakainya, catatan pemilik tidak ditimpa kembaran, dan
/// urutan folder bin yang berubah tidak membuat kembaran mengambilnya.
#[test]
fn folder_data_kembar_saat_urutan_bin_berubah() {
    let (_g, d) = paths::sandbox_uji("cfg-mysql-urutan");
    let buat = |root: &Path, versi: &str| {
        let dir = root.join("mysql");
        fs::create_dir_all(&dir).unwrap();
        let mut m = BinPackage::baru(BinKind::MySql, "mysql", &jalur(&dir), versi);
        m.source_root = jalur(root);
        m
    };
    let (rd, rc) = (d.join("xd"), d.join("xc"));
    let mut v = vec![buat(&rd, "10.1.38"), buat(&rc, "10.1.36")];
    crate::bin::tandai_kembar(&mut v);
    let (dm, cm) = (v[0].clone(), v[1].clone());
    assert_ne!(mysql_data_dir(&dm), mysql_data_dir(&cm));

    let lama = jalur(&paths::gabung(&d, r"data\mysql"));
    fs::create_dir_all(&lama).unwrap();
    assert_eq!(mysql_data_dir(&dm), lama, "folder lama tanpa penanda milik paket yang dulu memakainya");
    assert_ne!(mysql_data_dir(&cm), lama, "... dan TIDAK dipakai kembarannya");
    catat_pemilik_data(&lama, Some(&dm));
    assert_eq!(pemilik_data(&lama), Some(dm.path.clone()));
    catat_pemilik_data(&lama, Some(&cm));
    assert_eq!(pemilik_data(&lama), Some(dm.path.clone()), "catatan pemilik ditimpa kembaran");

    // Urutan bin berubah: kini xc yang "pertama" dan berkunci polos "mysql".
    let mut v2 = vec![buat(&rc, "10.1.36"), buat(&rd, "10.1.38")];
    crate::bin::tandai_kembar(&mut v2);
    assert_eq!(v2[0].kunci(), "mysql");
    assert_eq!(mysql_data_dir(&v2[1]), lama, "pemilik tetap menemukan folder datanya");
    assert_ne!(mysql_data_dir(&v2[0]), lama, "kembaran mengambil folder yang bukan miliknya");
    let _ = fs::remove_dir_all(&d);
}

/// Padanan UjiFolderDataPindah C#, cabang pemilik yang MASIH ADA di cakram
/// (`pemilik_pindah` == false): folder itu milik instalasi MySQL lain yang
/// tidak dipindai, jadi tidak diambil alih dan catatan pemiliknya tidak
/// ditimpa. Pemilik yang sudah tidak ada = paket yang sama, hanya pindah.
#[cfg(windows)]
#[test]
fn folder_data_milik_mysql_lain_yang_masih_ada_tidak_diambil_alih() {
    let (_g, d) = paths::sandbox_uji("cfg-mysql-masih-ada");
    let id = "mysql-uji-pindah-5.7.38-winx64";
    let polos = jalur(&d.join("data").join(id));
    let buat = |root: &Path| {
        fs::create_dir_all(root.join(id).join("bin")).unwrap();
        let mut v = vec![BinPackage::baru(BinKind::MySql, id, &jalur(&root.join(id)), "5.7.38")];
        v[0].source_root = jalur(root);
        crate::bin::tandai_kembar(&mut v);
        v.remove(0)
    };
    let tanda = |pemilik: &str| {
        fs::create_dir_all(Path::new(&polos).join("mysql")).unwrap();
        fs::write(Path::new(&polos).join(BERKAS_PEMILIK), pemilik).unwrap();
    };
    let sekarang = buat(&d.join(r"pindahan\bin"));
    assert!(!sekarang.kembar);

    // Pemilik tercatat di jalur yang sudah tidak ada: paket yang sama, pindah.
    tanda(&format!(r"X:\tidak-ada-lagi\bin\{id}"));
    assert_eq!(mysql_data_dir(&sekarang), polos);
    // Jalur yang sama dengan ejaan lain.
    tanda(&(fwd(&sekarang.path).to_uppercase() + "/"));
    assert_eq!(mysql_data_dir(&sekarang), polos);

    // Pemilik tercatat MASIH ADA di cakram: bukan milik paket ini.
    let lain = d.join("luar").join(id);
    fs::create_dir_all(lain.join("bin")).unwrap();
    tanda(&jalur(&lain));
    let bertanda = jalur(&d.join("data").join(format!("{id}@{}", tanda_asal(&sekarang.source_root))));
    assert_ne!(mysql_data_dir(&sekarang), polos, "folder milik MySQL lain diambil alih");
    assert_eq!(mysql_data_dir(&sekarang), bertanda);
    catat_pemilik_data(&polos, Some(&sekarang));
    assert_eq!(pemilik_data(&polos), Some(jalur(&lain)), "catatan pemilik yang masih ada ditimpa");

    // Pemilik masih ada dan itu folder paket ini dalam bentuk nama pendek 8.3.
    let nyata = d.join(r"luar\bin-panjang-sekali").join(id);
    fs::create_dir_all(nyata.join("bin")).unwrap();
    match nama_pendek(&jalur(&nyata)) {
        Some(pendek) if !pendek.eq_ignore_ascii_case(&jalur(&nyata)) => {
            tanda(&pendek);
            let p = buat(nyata.parent().unwrap());
            assert_eq!(mysql_data_dir(&p), polos, "{pendek}");
        }
        _ => eprintln!("dilewati: nama pendek 8.3 tidak aktif di volume ini"),
    }

    // Penanda diperbarui ke jalur baru paket yang pindah.
    tanda(&format!(r"X:\tidak-ada-lagi\bin\{id}"));
    catat_pemilik_data(&polos, Some(&sekarang));
    assert_eq!(pemilik_data(&polos), Some(sekarang.path.clone()));
    let _ = fs::remove_dir_all(&d);
}

/// Padanan UjiLayananTidakDipakai + UjiKonfigurasiIkutWebServer C#: profil
/// bernginx yang versi Nginx-nya dikosongkan, dengan apache_id terisi dan
/// paket Apache DAN Nginx tersedia, tidak memakai web sama sekali - tidak ada
/// config Apache/Nginx/vhost yang ditulis dan tidak ada keluhan. Yang dilihat
/// web server YANG DIPILIH, bukan sembarang id yang terisi.
#[test]
fn profil_bernginx_tanpa_versi_dengan_apache_terisi() {
    let (_g, d) = paths::sandbox_uji("cfg-nginx-kosong");
    let ap = apache_palsu(&d.join("bin"), "2.4.57", CONF);
    let ng_dir = paths::gabung(&d, r"bin\nginx-1.27.1");
    berkas(&paths::gabung(&ng_dir, r"conf\fastcgi_params"), "fastcgi_param QUERY_STRING $query_string;\n");
    berkas(&ng_dir.join("nginx.exe"), "");
    let ng = BinPackage::baru(BinKind::Nginx, "nginx-1.27.1", &jalur(&ng_dir), "1.27.1");
    let s = [situs_uji(&d, "toko")];

    let mut p = profil(&d);
    p.apache_id = ap.id.clone();
    p.web_server = "nginx".into();
    p.nginx_id = String::new();
    assert!(!p.pakai_web(), "nginx dipilih tapi kosong berarti tidak memakai web");
    assert_eq!(p.web_id(), "");

    let r = build(&p, None, Some(&ap), None, Some(&ng), &s, &Opsi::default(), Vec::new()).unwrap();
    assert!(r.httpd_conf.is_none() && r.nginx_conf.is_none());
    assert!(r.peringatan.is_empty(), "{:?}", r.peringatan.iter().map(teks).collect::<Vec<_>>());
    assert!(!paths::etc_apache().join("httpd.conf").exists(), "config Apache ditulis untuk profil bernginx");
    assert!(!paths::etc_nginx().join("nginx.conf").exists(), "config Nginx ditulis tanpa versi Nginx");
    assert!(!paths::sites_enabled().join("auto.toko.test.conf").exists(), "vhost ditulis tanpa web server");

    // Versinya diisi: kini memakai web, dan id yang dibaca milik Nginx.
    p.nginx_id = ng.id.clone();
    assert!(p.pakai_web());
    assert_eq!(p.web_id(), "nginx-1.27.1");
    // Nginx diminta tapi paketnya tidak ada: keluhannya menyebut Nginx, bukan Apache.
    let r = build(&p, None, Some(&ap), None, None, &s, &Opsi::default(), Vec::new()).unwrap();
    assert!(r.httpd_conf.is_none());
    let k: Vec<String> = r.peringatan.iter().map(teks).collect();
    assert!(k.iter().any(|x| x.contains("Nginx")) && !k.iter().any(|x| x.contains("Apache")), "{k:?}");
    let _ = fs::remove_dir_all(&d);
}

// ---------------------------------------------------------------------------
// macOS: tata letak Homebrew palsu di sandbox. Prefix `<d>/brew` berisi
// Cellar/<formula>/<versi> dan etc/ seperti aslinya; php palsu berupa skrip sh
// yang menjawab `-n -m` dan `-n -i` supaya modul bawaan ikut teruji.

#[cfg(unix)]
const CONF_BREW: &str = "ServerRoot \"/opt/homebrew/opt/httpd\"\nListen 8080\n\
LoadModule mpm_prefork_module lib/httpd/modules/mod_mpm_prefork.so\n\
#LoadModule rewrite_module lib/httpd/modules/mod_rewrite.so\n\
<IfModule unixd_module>\nUser _www\nGroup _www\n</IfModule>\n\
DocumentRoot \"/opt/homebrew/var/www\"\nErrorLog \"/opt/homebrew/var/log/httpd/error_log\"\n\
#Include /opt/homebrew/etc/httpd/extra/httpd-ssl.conf\n";

#[cfg(unix)]
fn kanonik(p: &Path) -> String {
    jalur(&fs::canonicalize(p).unwrap())
}

#[cfg(unix)]
fn httpd_brew(b: &Path) -> BinPackage {
    let cel = b.join("Cellar/httpd/2.4.62");
    berkas(&cel.join("bin/httpd"), "");
    for m in ["rewrite", "headers", "ssl", "socache_shmcb", "proxy", "proxy_fcgi", "mpm_prefork"] {
        berkas(&cel.join(format!("lib/httpd/modules/mod_{m}.so")), "");
    }
    berkas(&b.join("etc/httpd/original/httpd.conf"), CONF_BREW);
    // httpd.conf di sebelahnya sudah disunting: yang pristine harus menang.
    berkas(&b.join("etc/httpd/httpd.conf"), "Listen 9999\n");
    let mut p = BinPackage::baru(BinKind::Apache, "httpd-2.4.62", &kanonik(&cel), "2.4.62");
    p.main_exe = format!("{}/bin/httpd", p.path);
    p
}

/// PHP Homebrew palsu: bin/php (skrip), bin/php-cgi, opcache.so dan
/// xdebug.so di lib/php/20230831, redis.so di folder pecl prefix, dan
/// php.ini "yang dipakai" di etc/php/8.3.
#[cfg(unix)]
fn php_brew(b: &Path, ini: &str) -> BinPackage {
    use std::os::unix::fs::PermissionsExt;
    let cel = b.join("Cellar/php/8.3.12_1");
    let skrip = "#!/bin/sh\ncase \"$2\" in\n\
-m) printf '[PHP Modules]\\nCore\\ncurl\\nmbstring\\nmysqli\\nPDO\\npdo_mysql\\n\\n[Zend Modules]\\n\\n' ;;\n\
-i) printf 'phpinfo()\\nPHP Extension => 20230831\\nextension_dir => /tidak-ada/pecl/20230831 => /tidak-ada/pecl/20230831\\n' ;;\n\
esac\n";
    berkas(&cel.join("bin/php"), skrip);
    fs::set_permissions(cel.join("bin/php"), fs::Permissions::from_mode(0o755)).unwrap();
    berkas(&cel.join("bin/php-cgi"), "");
    berkas(&cel.join("lib/php/20230831/opcache.so"), "");
    berkas(&cel.join("lib/php/20230831/xdebug.so"), "");
    berkas(&b.join("lib/php/pecl/20230831/redis.so"), "");
    // API lain tidak boleh ikut.
    berkas(&b.join("lib/php/pecl/20220829/apcu.so"), "");
    berkas(&b.join("etc/php/8.3/php.ini"), ini);
    let mut p = BinPackage::baru(BinKind::Php, "php-8.3.12", &kanonik(&cel), "8.3.12");
    p.main_exe = format!("{}/bin/php", p.path);
    p
}

#[cfg(unix)]
const INI_BREW: &str = "[PHP]\nshort_open_tag = On\nmemory_limit = 128M\n\
extension_dir = \"/opt/homebrew/lib/php/pecl/20230831\"\nextension=xdebug.so\n\
zend_extension=\"/opt/homebrew/opt/php/lib/php/20230831/opcache.so\"\nextension=mbstring\n";

#[cfg(unix)]
#[test]
fn mac_httpd_conf_dari_etc_homebrew() {
    let (_g, d) = paths::sandbox_uji("cfg-mac-httpd");
    fs::create_dir_all(d.join("www")).unwrap();
    let b = d.join("brew");
    let ap = httpd_brew(&b);
    let php = php_brew(&b, INI_BREW);
    assert_eq!(crate::bin::prefiks_homebrew(&ap.path), Some(fs::canonicalize(&b).unwrap()));
    let r = build(&profil(&d), Some(&php), Some(&ap), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    let h = isi(r.httpd_conf.as_ref().unwrap());
    assert!(!h.contains('\r'), "akhir baris LF di macOS");
    // Port 80 di macOS: semua antarmuka + "Require ip" loopback (lihat
    // config::port_istimewa_unix).
    assert!(h.contains(&format!("ServerRoot \"{}\"\nListen 80\n", ap.path)), "{h}");
    assert!(h.contains("<Location \"/\">\n    Require ip 127.0.0.1 ::1\n</Location>\n"), "{h}");
    assert_eq!(h.matches("\nListen ").count(), 1, "Listen hanya sekali");
    assert!(!h.contains("9999"), "conf pristine (original/) didahulukan");
    assert!(h.contains("# User _www   # dinonaktifkan Phoron"));
    assert!(h.contains("# Group _www   # dinonaktifkan Phoron"));
    assert!(h.contains("# DocumentRoot \"/opt/homebrew/var/www\"   # dinonaktifkan Phoron"));
    assert!(h.contains("# ErrorLog \"/opt/homebrew/var/log/httpd/error_log\"   # dinonaktifkan Phoron"));
    assert!(h.contains("#Include /opt/homebrew/etc/httpd/extra/httpd-ssl.conf"));
    assert!(!h.contains("AcceptFilter"), "AcceptFilter khas Windows");
    // LoadModule relatif ke ServerRoot (folder Cellar), hanya yang ada .so-nya.
    assert!(h.contains("\nLoadModule rewrite_module lib/httpd/modules/mod_rewrite.so\n"));
    assert!(modul_aktif(&h, "proxy") && modul_aktif(&h, "proxy_fcgi"), "PHP macOS selalu FastCGI");
    assert!(!modul_aktif(&h, "deflate"), "modul tanpa .so tidak dimuat");
    assert!(h.contains(&format!("PidFile \"{}\"", jalur(&paths::tmp().join("httpd.pid")))));
    // PHP lewat FastCGI ke php-cgi profil.
    assert!(r.php_fastcgi && pakai_fastcgi(Some(&php)));
    let mp = isi(&paths::etc_apache().join("mod_php.conf"));
    assert!(mp.contains("SetHandler \"proxy:fcgi://127.0.0.1:9123/\"") && mp.contains(setel_nama_berkas_fcgi()));
    assert!(!mp.contains("LoadModule php"));
    let k: Vec<String> = r.peringatan.iter().map(teks).collect();
    assert!(!k.iter().any(|x| x.contains("php-cgi")), "php-cgi ada di bin/: {k:?}");

    // php-cgi hilang: dikeluhkan dengan nama unix-nya.
    fs::remove_file(format!("{}/bin/php-cgi", php.path)).unwrap();
    let r = build(&profil(&d), Some(&php), Some(&ap), None, None, &[], &Opsi::default(), Vec::new()).unwrap();
    assert!(r.peringatan.iter().any(|w| w.kunci == "php-cgi tidak ada di {0}; PHP tidak akan jalan lewat Apache."));
}

#[cfg(unix)]
#[test]
fn mac_php_ini_modul_bawaan_dan_so_mutlak() {
    let (_g, d) = paths::sandbox_uji("cfg-mac-phpini");
    let b = d.join("brew");
    let php = php_brew(&b, INI_BREW);
    let lib = format!("{}/lib/php/20230831", php.path);
    let pecl = format!("{}/lib/php/pecl/20230831", kanonik(&b));
    assert_eq!(
        available_extensions(Some(&php)),
        vec!["core", "curl", "mbstring", "mysqli", "opcache", "pdo", "pdo_mysql", "redis", "xdebug"]
    );
    assert!(ada_opcache(Some(&php)));
    assert_eq!(extension_value(&php, "redis"), format!("\"{pecl}/redis.so\""));
    assert_eq!(extension_value(&php, "mbstring"), "mbstring");

    // Profil tanpa daftar: diambil alih dari php.ini yang dipakai Homebrew.
    let mut r = Hasil::default();
    let dir = write_php_ini(&profil(&d), &php, &mut r, false, true).unwrap();
    assert_eq!(dir, jalur(&d.join("etc").join("php").join("php-8.3.12")));
    let t = isi(&Path::new(&dir).join("php.ini"));
    assert!(!t.contains('\r'), "akhir baris LF di macOS");
    assert!(t.contains("\nshort_open_tag = On\n"), "php.ini etc/php/8.3 jadi dasar");
    assert!(t.contains(&format!("\nextension_dir = \"{lib}\"\n")), "{t}");
    assert!(t.contains("\n;extension=xdebug.so\n"), "baris ekstensi dasar dimatikan");
    assert_eq!(r.ekstensi_diambil, Some(vec!["xdebug".to_string(), "opcache".into(), "mbstring".into()]));
    assert!(t.contains(&format!("\nzend_extension = \"{lib}/xdebug.so\"\n")));
    assert!(t.contains(&format!("\nzend_extension = \"{lib}/opcache.so\"\n")));
    assert!(t.contains("\n; mbstring: bawaan build ini, selalu aktif\n"));
    assert_eq!(baris_muat(&t, "extension", "mbstring"), 0, "modul bawaan tidak dimuat ulang");
    assert!(r.peringatan.is_empty(), "{:?}", r.peringatan.iter().map(teks).collect::<Vec<_>>());
    assert_eq!(nilai_ini(&t, "opcache.revalidate_freq").as_deref(), Some("0"));

    // Daftar profil: bawaan dilewati, pecl dengan jalur mutlak, yang tidak ada
    // diperingatkan; opcache tetap dimuat terpisah.
    let mut p = profil(&d);
    p.php_extensions = vec!["mbstring".into(), "redis".into(), "intl".into(), "apcu".into()];
    let mut r = Hasil::default();
    let dir = write_php_ini(&p, &php, &mut r, false, true).unwrap();
    let t = isi(&Path::new(&dir).join("php.ini"));
    assert!(t.contains(&format!("\nextension = \"{pecl}/redis.so\"\n")));
    assert!(!t.contains("apcu.so"), "pecl ber-API lain tidak dimuat");
    assert!(t.contains(&format!("; --- opcache (setelan Phoron, bukan daftar ekstensi profil) ---\nzend_extension = \"{lib}/opcache.so\"\n")));
    let k: Vec<String> = r.peringatan.iter().map(teks).collect();
    assert!(k.iter().any(|x| x.contains("bukan bawaan php-8.3.12") && x.contains("intl, apcu")), "{k:?}");
    assert_eq!(ekstensi_disarankan(Some(&php)), vec!["xdebug", "opcache", "mbstring"]);
}

#[cfg(unix)]
#[test]
fn mac_ekstensi_aktif_dari_so_dan_jalur_mutlak() {
    let t = "extension=xdebug.so\nzend_extension=\"/opt/homebrew/opt/php/lib/php/20230831/opcache.so\"\nextension=redis\n";
    assert_eq!(ekstensi_aktif(t), vec!["xdebug", "opcache", "redis"]);
    assert_eq!(urai_modul_php("[PHP Modules]\nCore\nPDO\n\n[Zend Modules]\nZend OPcache\nXdebug\n"), vec!["core", "pdo", "opcache", "xdebug"]);
    let i = urai_info_php("PHP Extension => 20240924\nextension_dir => /a => /b\n");
    assert_eq!((i.api.as_str(), i.ext_dir.as_str()), ("20240924", "/a"));
}

#[cfg(unix)]
#[test]
fn mac_my_ini_socket_dan_pid_di_akar_phoron() {
    let (_g, d) = paths::sandbox_uji("cfg-mac-mysql");
    let m = BinPackage::baru(BinKind::MySql, "mysql@8.0-8.0.40", &jalur(&d.join("Cellar/mysql@8.0/8.0.40")), "8.0.40");
    let t = isi(&write_my_ini(&Profile { mysql_port: 3307, ..Profile::default() }, &m, false).unwrap());
    assert!(!t.contains('\r'), "akhir baris LF di macOS");
    let sock = soket_mysql("mysql.sock");
    assert!(sock.as_os_str().len() <= BATAS_SOKET);
    assert!(t.contains(&format!("[client]\nport=3307\ndefault-character-set=utf8mb4\nsocket=\"{}\"\n", jalur(&sock))));
    assert!(t.contains(&format!("\nsocket=\"{}\"\nloose-mysqlx_socket=\"{}\"\npid-file=\"{}\"\n",
        jalur(&sock), jalur(&soket_mysql("mysqlx.sock")), jalur(&paths::tmp().join("mysql.pid")))));
    assert!(t.contains("\nbind-address=127.0.0.1\nloose-mysqlx_bind_address=127.0.0.1\n"));
    for opsi_windows in ["named-pipe", "shared-memory", "enable-named-pipe", "console"] {
        assert!(!t.contains(opsi_windows), "{opsi_windows}");
    }
    assert!(soket_mysql("mysql.sock").starts_with(paths::tmp()) || sock.starts_with("/tmp/phoron-"));

    // Akar Phoron yang terlalu dalam: socket pindah ke /tmp/phoron-<uid>.
    paths::set_root(d.join("a".repeat(60)).join("b".repeat(60)));
    let jauh = soket_mysql("mysql.sock");
    assert!(jauh.starts_with("/tmp") && jauh.ends_with("mysql.sock"), "{}", jauh.display());
    assert!(jauh.as_os_str().len() <= BATAS_SOKET);
    paths::set_root(&d);
}

/// Folder socket cadangan harus benar milik kita: symlink (mis. dipasang
/// pengguna lain di /tmp) ditolak, folder sendiri dirapikan ke 0700.
#[cfg(unix)]
#[test]
fn mac_folder_soket_menolak_symlink() {
    use std::os::unix::fs::PermissionsExt;
    let (_g, d) = paths::sandbox_uji("cfg-mac-soket");
    let asli = d.join("asli");
    fs::create_dir_all(&asli).unwrap();
    fs::set_permissions(&asli, fs::Permissions::from_mode(0o777)).unwrap();
    assert!(super::folder_soket_aman(&asli));
    assert_eq!(fs::metadata(&asli).unwrap().permissions().mode() & 0o777, 0o700);
    let tautan = d.join("tautan");
    std::os::unix::fs::symlink(&asli, &tautan).unwrap();
    assert!(!super::folder_soket_aman(&tautan), "symlink diterima");
    assert!(super::folder_soket_aman(&d.join("baru")));
}

#[cfg(unix)]
#[test]
fn mac_nginx_berkas_vendor_dari_etc_homebrew() {
    let (_g, d) = paths::sandbox_uji("cfg-mac-nginx");
    let b = d.join("brew");
    let cel = b.join("Cellar/nginx/1.27.2");
    berkas(&cel.join("bin/nginx"), "");
    berkas(&b.join("etc/nginx/mime.types"), "types {}\n");
    berkas(&b.join("etc/nginx/fastcgi_params"), "fastcgi_param QUERY_STRING $query_string;\n");
    let ng = BinPackage::baru(BinKind::Nginx, "nginx-1.27.2", &kanonik(&cel), "1.27.2");
    let mut p = profil(&d);
    p.web_server = "nginx".into();
    p.nginx_id = ng.id.clone();
    let php = php_brew(&b, INI_BREW);
    let r = build(&p, Some(&php), None, None, Some(&ng), &[], &Opsi::default(), Vec::new()).unwrap();
    let n = isi(r.nginx_conf.as_ref().unwrap());
    let etc = kanonik(&b.join("etc/nginx"));
    assert!(n.contains(&format!("include \"{etc}/mime.types\";")), "{n}");
    assert!(n.contains(&format!("include        \"{etc}/fastcgi_params\";")));
    assert!(!n.lines().any(|b| b.trim_start().starts_with("daemon")), "daemon off lewat argumen -g");
    assert!(!n.contains('\r'));
    assert!(r.peringatan.is_empty(), "{:?}", r.peringatan.iter().map(teks).collect::<Vec<_>>());

    // Paket tanpa berkas vendor: Phoron menulis keduanya, include tetap sah.
    let lepas = d.join("bin").join("nginx-1.27.2");
    berkas(&lepas.join("sbin/nginx"), "");
    let ng2 = BinPackage::baru(BinKind::Nginx, "nginx-1.27.2", &jalur(&lepas), "1.27.2");
    let r = build(&p, Some(&php), None, None, Some(&ng2), &[], &Opsi::default(), Vec::new()).unwrap();
    let n = isi(r.nginx_conf.as_ref().unwrap());
    for b in n.lines().map(str::trim).filter(|b| b.starts_with("include ")) {
        let j = b.split('"').nth(1).unwrap();
        assert!(Path::new(j).is_file(), "berkas include tidak ada: {j}");
        assert!(j.starts_with(&jalur(&paths::etc_nginx())), "{j}");
    }
}

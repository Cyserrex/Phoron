//! Pelaksana sungguhan: setiap perintah pipe dan butir menu baki dijalankan
//! oleh `phoron_inti::engine::Engine`.
//!
//! Isi menu baki meniru menu baki Phoron C# (Pengendali.IsiMenuBaki): daya,
//! proyek Node, situs PHP terakhir, ganti profil, folder proyek, localhost.
//! Teksnya mengikuti bahasa antarmuka di phoron.ini; terjemahannya disalin
//! dari kamus C# (Lang.cs, LangLayar*.cs) - kunci sama, jadi tetap satu sumber.

use crate::pelaksana::{ItemMenu, Pelaksana};
use crate::penyiar::Penyiar;
use phoron_inti::engine::{self, Engine};
use phoron_inti::model::ServiceState;
use phoron_inti::node_pakai;
use phoron_inti::protokol::{HasilHalo, IsiJawaban, Perintah};
use phoron_inti::situs;

pub struct PelaksanaEngine {
    engine: Engine,
}

impl PelaksanaEngine {
    /// Membuat Engine (memuat setelan, profil, paket, situs) dan menyambungkan
    /// kabarnya ke semua klien pipe.
    pub fn baru(penyiar: Penyiar) -> Self {
        let p = penyiar.clone();
        let engine = Engine::baru(move |k| p.siar(&k));
        PelaksanaEngine { engine }
    }

    /// Nyalakan layanan saat daemon mulai bila setelan "auto_start" hidup -
    /// padanan AutoStartServices di Pengendali C#. Di utas sendiri: menyalakan
    /// MySQL bisa makan puluhan detik dan pipe harus sudah melayani.
    pub fn mulai_otomatis(&self) -> bool {
        self.engine.settings().auto_start_services
    }

    fn t(&self, kunci: &str) -> String {
        terjemah(&self.engine.settings().bahasa, kunci)
    }

    // Menu baki hanya ada di daemon Windows (menu bar macOS milik UI).
    #[cfg_attr(unix, allow(dead_code))]
    fn t1(&self, kunci: &str, a: &str) -> String {
        self.t(kunci).replace("{0}", a)
    }

    /// Alamat situs PHP, padanan Engine.SiteUrl C#.
    #[cfg_attr(unix, allow(dead_code))]
    fn url_situs(&self, site_path: &str, host: &str) -> Option<String> {
        let active = self.engine.active()?;
        let port = if active.http_port == 80 { String::new() } else { format!(":{}", active.http_port) };
        if self.engine.settings().auto_vhost {
            return Some(format!("http://{host}{port}/"));
        }
        let utama = situs::document_root(Some(&active));
        let rel = relatif(site_path, &utama)?;
        Some(format!("http://localhost{port}/{}", if rel.is_empty() { String::new() } else { rel + "/" }))
    }

    #[cfg_attr(unix, allow(dead_code))]
    fn root_url(&self) -> String {
        match self.engine.active() {
            Some(a) if a.http_port != 80 => format!("http://localhost:{}/", a.http_port),
            _ => "http://localhost/".into(),
        }
    }
}

/// Jalur situs relatif terhadap akar proyek utama, dipisah '/' (kosong =
/// akar itu sendiri); `None` bila situsnya di luar akar. Windows: tidak peka
/// huruf, pemisah '\', dibandingkan pada BATAS folder ("proyek-lain" bukan
/// di dalam "proyek").
#[cfg(windows)]
fn relatif(site_path: &str, utama: &str) -> Option<String> {
    let jalur = site_path.trim_end_matches('\\');
    let akar = utama.trim_end_matches('\\');
    if jalur.is_empty() || akar.is_empty() {
        return None;
    }
    let rel = if jalur.eq_ignore_ascii_case(akar) {
        ""
    } else if jalur.len() > akar.len()
        && jalur.is_char_boundary(akar.len())
        && jalur[..akar.len()].eq_ignore_ascii_case(akar)
        && jalur[akar.len()..].starts_with('\\')
    {
        jalur[akar.len()..].trim_matches('\\')
    } else {
        return None;
    };
    Some(rel.replace('\\', "/"))
}

/// Padanan unix: `Path::strip_prefix` membandingkan per komponen (batas
/// folder) dan mengabaikan '/' di ujung. Peka huruf: jalur situs dan akar
/// sama-sama berasal dari pindaian Engine, ejaannya sama.
#[cfg(unix)]
#[cfg_attr(not(test), allow(dead_code))]
fn relatif(site_path: &str, utama: &str) -> Option<String> {
    use std::path::{Component, Path};
    if site_path.trim_end_matches('/').is_empty() || utama.trim_end_matches('/').is_empty() {
        return None;
    }
    let rel = Path::new(site_path).strip_prefix(Path::new(utama)).ok()?;
    let mut bagian = Vec::new();
    for k in rel.components() {
        match k {
            Component::Normal(s) => bagian.push(s.to_string_lossy().into_owned()),
            Component::CurDir => {}
            // ".." di tengah jalur: bukan alamat di bawah localhost.
            _ => return None,
        }
    }
    Some(bagian.join("/"))
}

/// Teks galat pembantu hosts macOS.
#[cfg(unix)]
pub const PESAN_HOSTS_DIBATALKAN: &str = "Sandi administrator tidak diberikan; berkas hosts tidak diubah.";
#[cfg(unix)]
pub const PESAN_HOSTS_GAGAL: &str = "Pembantu hosts gagal (kode {0}).";
#[cfg(unix)]
pub const PESAN_HOSTS_TIDAK_JALAN: &str = "Pembantu hosts tidak bisa dijalankan: {0}";

/// macOS tidak punya `mulai_ulang_admin` (lihat unix.rs), jadi jawaban
/// `perlu_admin` dari Engine tidak boleh sampai ke UI sebagai tawaran
/// "jalankan ulang sebagai administrator":
/// - `daftarkan_hosts` menjalankan pembantu `phorond --sinkron-hosts` sebagai
///   root lewat dialog sandi macOS (`hosts::sinkron_lewat_admin`);
/// - `perlu_admin` lainnya menjadi `gagal` dengan pesan Engine apa adanya;
/// - `keadaan.admin` selalu false: daemon macOS tidak pernah berjalan
///   sebagai pembantu admin.
#[cfg(unix)]
fn tangani_unix(e: &Engine, perintah: Perintah) -> IsiJawaban {
    use phoron_inti::protokol::Galat;
    let daftarkan = matches!(perintah, Perintah::DaftarkanHosts);
    let keadaan = matches!(perintah, Perintah::Keadaan);
    match engine::tangani(e, perintah) {
        IsiJawaban::Galat { galat: Galat::PerluAdmin { .. } } if daftarkan => daftarkan_lewat_admin(),
        IsiJawaban::Galat { galat: Galat::PerluAdmin { pesan } } => IsiJawaban::Galat { galat: Galat::Gagal { pesan } },
        IsiJawaban::Ok { mut hasil, peringatan } if keadaan => {
            if let Some(o) = hasil.as_object_mut() {
                o.insert("admin".into(), serde_json::Value::Bool(false));
            }
            IsiJawaban::Ok { hasil, peringatan }
        }
        lain => lain,
    }
}

/// `daftarkan_hosts` lewat pembantu root. Hasilnya sama dengan jalur
/// Windows: daftar nama situs yang ditulis.
#[cfg(unix)]
fn daftarkan_lewat_admin() -> IsiJawaban {
    use phoron_inti::hosts;
    use phoron_inti::protokol::{Galat, Pesan};
    let gagal = |pesan: Pesan| IsiJawaban::Galat { galat: Galat::Gagal { pesan } };
    let exe = match std::env::current_exe() {
        Ok(x) => x,
        Err(e) => return gagal(Pesan::dengan(PESAN_HOSTS_TIDAK_JALAN, &[&e.to_string()])),
    };
    // Folder yang disentuh pembantu root (paths::sub membuat folder yang belum
    // ada) dibuat lebih dulu oleh daemon sebagai pengguna, supaya tidak ada
    // folder milik root di akar Phoron. Cadangan hosts sendiri sudah
    // dikembalikan ke pemilik akar oleh pembantunya.
    for f in [phoron_inti::paths::data(), phoron_inti::paths::etc(), phoron_inti::paths::tmp(), phoron_inti::paths::logs(), phoron_inti::paths::profiles()] {
        let _ = std::fs::create_dir_all(&f);
    }
    let _ = std::fs::create_dir_all(phoron_inti::paths::data().join("hosts-backup"));
    match hosts::sinkron_lewat_admin(&exe, &phoron_inti::paths::root()) {
        Ok(hosts::KELUAR_BERHASIL) => IsiJawaban::Ok {
            hasil: serde_json::to_value(hosts::semua_nama_situs()).unwrap_or_default(),
            peringatan: Vec::new(),
        },
        Ok(hosts::KELUAR_DIBATALKAN) => gagal(Pesan::baru(PESAN_HOSTS_DIBATALKAN)),
        Ok(kode) => gagal(Pesan::dengan(PESAN_HOSTS_GAGAL, &[&kode.to_string()])),
        Err(e) => gagal(Pesan::dengan(PESAN_HOSTS_TIDAK_JALAN, &[&e.to_string()])),
    }
}

impl Pelaksana for PelaksanaEngine {
    fn tangani(&self, perintah: Perintah) -> IsiJawaban {
        match perintah {
            Perintah::Halo { .. } => IsiJawaban::Ok {
                hasil: serde_json::to_value(HasilHalo {
                    versi_daemon: phoron_inti::VERSI.to_string(),
                    protokol: phoron_inti::protokol::VERSI_PROTOKOL,
                    akar: phoron_inti::paths::root().to_string_lossy().into_owned(),
                })
                .unwrap_or_default(),
                peringatan: Vec::new(),
            },
            #[cfg(windows)]
            lain => engine::tangani(&self.engine, lain),
            #[cfg(unix)]
            lain => tangani_unix(&self.engine, lain),
        }
    }

    fn teks(&self, kunci: &str) -> String {
        self.t(kunci)
    }

    fn menu_baki(&self) -> Vec<ItemMenu> {
        let mut m = Vec::new();
        let st = self.engine.layanan().status();
        let hidup = matches!(st.web, ServiceState::Jalan | ServiceState::Menyalakan)
            || matches!(st.db, ServiceState::Jalan | ServiceState::Menyalakan);
        m.push(if hidup {
            ItemMenu::biasa(&self.t("Matikan semua"), Perintah::MatikanSemua)
        } else {
            ItemMenu::biasa(&self.t("Nyalakan semua"), Perintah::NyalakanSemua)
        });

        // Proyek Node: yang berjalan punya sub-menu (buka, hentikan, folder).
        // Urutannya sama dengan Beranda dan halaman Node (paling sering
        // dijalankan dulu), bukan urutan apps.ini.
        let apps = node_pakai::urutkan(&self.engine.node_apps());
        if !apps.is_empty() {
            m.push(ItemMenu::Pemisah);
            let node = self.engine.node();
            let mut isi = Vec::new();
            for a in &apps {
                if node.is_running(&a.path) {
                    let mut sub = Vec::new();
                    if let Some(url) = node.url_of(&a.path) {
                        sub.push(ItemMenu::Buka { teks: self.t("Buka di browser"), target: url });
                    }
                    sub.push(ItemMenu::biasa(&self.t("Hentikan"), Perintah::HentikanNode { path: a.path.clone() }));
                    sub.push(ItemMenu::Buka { teks: self.t("Buka folder"), target: a.path.clone() });
                    isi.push(ItemMenu::Sub { teks: format!("{} \u{25CF}", a.display_name()), isi: sub });
                } else {
                    isi.push(ItemMenu::biasa(
                        &self.t1("Jalankan {0}", &a.display_name()),
                        Perintah::JalankanNode { path: a.path.clone(), port_sekali: 0 },
                    ));
                }
            }
            m.push(ItemMenu::Sub { teks: self.t("Proyek Node"), isi });
        }

        // Situs PHP yang terakhir dibuka.
        let terakhir = self.engine.situs_terakhir(5);
        if !terakhir.is_empty() {
            let isi: Vec<ItemMenu> = terakhir
                .iter()
                .filter_map(|s| {
                    let url = self.url_situs(&s.path, &s.host_name)?;
                    Some(ItemMenu::Buka { teks: s.folder.clone(), target: url })
                })
                .collect();
            if !isi.is_empty() {
                m.push(ItemMenu::Sub { teks: self.t("Situs PHP terakhir"), isi });
            }
        }

        // Ganti profil: profil aktif dicentang.
        let profiles = self.engine.profiles();
        if profiles.len() > 1 {
            let aktif = self.engine.active().map(|a| a.file_name).unwrap_or_default();
            let isi = profiles
                .iter()
                .map(|p| ItemMenu::Perintah {
                    teks: p.name.clone(),
                    perintah: Perintah::GantiProfil { file_name: p.file_name.clone(), restart: true },
                    aktif: p.file_name != aktif,
                    tercentang: p.file_name == aktif,
                })
                .collect();
            m.push(ItemMenu::Pemisah);
            m.push(ItemMenu::Sub { teks: self.t("Ganti profil"), isi });
        }

        m.push(ItemMenu::Pemisah);
        if let Some(a) = self.engine.active() {
            m.push(ItemMenu::Buka { teks: self.t("Buka folder proyek"), target: situs::document_root(Some(&a)) });
        }
        m.push(ItemMenu::Buka { teks: self.t("Buka localhost"), target: self.root_url() });
        m
    }

    fn sebelum_keluar(&self) {
        // Web server dan php-cgi dimatikan, MySQL dengan shutdown rapi, proyek
        // Node dihentikan beserta pohon prosesnya.
        self.engine.tutup();
    }

    fn layanan_hidup(&self) -> Vec<String> {
        let st = self.engine.layanan().status();
        let mut v = Vec::new();
        if matches!(st.web, ServiceState::Jalan | ServiceState::Menyalakan) {
            v.push("web".into());
        }
        if matches!(st.db, ServiceState::Jalan | ServiceState::Menyalakan) {
            v.push("db".into());
        }
        for n in self.engine.node().status_semua() {
            if n.berjalan {
                v.push(format!("node:{}", n.path));
            }
        }
        v
    }

    fn nyalakan_awal(&self, daftar: &[String]) {
        // MySQL lebih dulu, seperti StartAllAsync: aplikasi PHP yang dibuka
        // begitu web hidup langsung bisa tersambung ke basis datanya.
        if daftar.iter().any(|d| d == "db") {
            let _ = self.engine.nyalakan_db();
        }
        if daftar.iter().any(|d| d == "web") {
            let _ = self.engine.nyalakan_web();
        }
        for d in daftar {
            if let Some(path) = d.strip_prefix("node:") {
                // Dipulihkan, bukan dijalankan pengguna: tidak menambah hitungan.
                let _ = self.engine.pulihkan_node(path);
            }
        }
    }
}

/// Teks menu baki per bahasa (id, en, jv, bjn), disalin dari kamus C#.
fn terjemah(bahasa: &str, kunci: &str) -> String {
    const KAMUS: &[[&str; 4]] = &[
        ["Buka Phoron", "Open Phoron", "Bukak Phoron", "Buka Phoron"],
        ["Keluar", "Quit", "Metu", "Kaluar"],
        ["Nyalakan semua", "Start all", "Uripake kabeh", "Hidupakan samunyaan"],
        ["Matikan semua", "Stop all", "Patenana kabeh", "Pajahakan samunyaan"],
        ["Proyek Node", "Node projects", "Proyek Node", "Proyek Node"],
        ["Jalankan {0}", "Run {0}", "Uripake {0}", "Jalanakan {0}"],
        ["Hentikan", "Stop", "Patenana", "Pajahakan"],
        ["Buka di browser", "Open in browser", "Bukak ing browser", "Buka di browser"],
        ["Buka folder", "Open folder", "Bukak folder", "Buka folder"],
        ["Situs PHP terakhir", "Recent PHP sites", "Situs PHP pungkasan", "Situs PHP tarakhir"],
        ["Ganti profil", "Switch profile", "Ganti profil", "Ganti profil"],
        ["Buka folder proyek", "Open project folder", "Bukak folder proyek", "Buka folder proyek"],
        ["Buka localhost", "Open localhost", "Bukak localhost", "Buka localhost"],
    ];
    let i = match bahasa {
        "en" => 1,
        "jv" => 2,
        "bjn" => 3,
        _ => 0,
    };
    KAMUS
        .iter()
        .find(|b| b[0] == kunci)
        .map(|b| b[i].to_string())
        .unwrap_or_else(|| kunci.to_string())
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn terjemahan_menu() {
        assert_eq!(terjemah("en", "Keluar"), "Quit");
        assert_eq!(terjemah("bjn", "Nyalakan semua"), "Hidupakan samunyaan");
        assert_eq!(terjemah("id", "Keluar"), "Keluar");
        assert_eq!(terjemah("xx", "Hentikan"), "Hentikan");
        assert_eq!(terjemah("en", "kunci tak dikenal"), "kunci tak dikenal");
    }

    /// Akar Phoron dan berkas hosts adalah keadaan seluruh proses; uji di
    /// crate ini yang menggantinya harus bergiliran.
    static KUNCI_AKAR: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Folder uji di %TEMP% yang dihapus saat uji selesai, juga bila gagal.
    struct Sandbox {
        d: std::path::PathBuf,
        _kunci: std::sync::MutexGuard<'static, ()>,
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            phoron_inti::paths::set_hosts_file(None);
            let _ = std::fs::remove_dir_all(&self.d);
        }
    }

    fn sandbox(nama: &str) -> Sandbox {
        let kunci = KUNCI_AKAR.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("phorond-{}-{}", nama, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        phoron_inti::paths::set_root(&d);
        // Berkas hosts sistem tidak boleh tersentuh, walau kelola_hosts mati.
        std::fs::write(d.join("hosts"), "127.0.0.1 localhost\r\n").unwrap();
        phoron_inti::paths::set_hosts_file(Some(d.join("hosts")));
        Sandbox { d, _kunci: kunci }
    }

    /// Padanan unix bagian jalur `url_situs`: batas folder, '/' di ujung,
    /// akar sendiri, dan jalur di luar akar.
    #[cfg(unix)]
    #[test]
    fn relatif_unix() {
        assert_eq!(relatif("/u/proyek", "/u/proyek").as_deref(), Some(""));
        assert_eq!(relatif("/u/proyek/", "/u/proyek").as_deref(), Some(""));
        assert_eq!(relatif("/u/proyek/toko/", "/u/proyek/").as_deref(), Some("toko"));
        assert_eq!(relatif("/u/proyek/toko/api", "/u/proyek").as_deref(), Some("toko/api"));
        assert_eq!(relatif("/u/proyek-lain/gudang", "/u/proyek"), None, "awalan teks bukan batas folder");
        assert_eq!(relatif("/u/lain", "/u/proyek"), None);
        assert_eq!(relatif("", "/u/proyek"), None);
        assert_eq!(relatif("/u/proyek/x", ""), None);
    }

    fn jalur(p: &std::path::Path) -> String {
        p.to_string_lossy().into_owned()
    }

    fn isi_situs_terakhir(m: &[ItemMenu]) -> Vec<(String, String)> {
        m.iter()
            .find_map(|b| match b {
                ItemMenu::Sub { teks, isi } if teks == "Situs PHP terakhir" => Some(isi.clone()),
                _ => None,
            })
            .unwrap_or_default()
            .into_iter()
            .filter_map(|b| match b {
                ItemMenu::Buka { teks, target } => Some((teks, target)),
                _ => None,
            })
            .collect()
    }

    /// Padanan bagian alamat UjiVirtualHostMati C#: alamat yang ditawarkan
    /// menu baki harus yang BENAR-BENAR bekerja. Dengan Virtual Host: nama
    /// .test. Tanpanya: jalur di bawah http://localhost untuk situs di akar
    /// utama, dan TIDAK ADA alamat untuk situs di folder proyek kedua - akar
    /// yang dilayani web server cuma yang pertama, dan alamat yang "jalan" tapi
    /// menampilkan proyek lain lebih menyesatkan daripada tidak ada alamat.
    #[test]
    fn url_situs_ikut_virtual_host() {
        let sb = sandbox("url-situs");
        let d = sb.d.clone();
        // "proyek-lain" sengaja berawalan sama dengan "proyek": perbandingan
        // harus pada batas folder, bukan awalan teks.
        let utama = d.join("proyek");
        let kedua = d.join("proyek-lain");
        std::fs::create_dir_all(utama.join("toko")).unwrap();
        std::fs::create_dir_all(kedua.join("gudang")).unwrap();
        std::fs::write(
            d.join("phoron.ini"),
            format!("[umum]\r\nbin_roots={}\r\nauto_vhost=1\r\nkelola_hosts=0\r\n", jalur(&d.join("bin-kosong"))),
        )
        .unwrap();
        let mut p = phoron_inti::model::Profile {
            name: "Uji".into(),
            project_roots: vec![jalur(&utama), jalur(&kedua)],
            site_suffix: "test".into(),
            ..phoron_inti::model::Profile::default()
        };
        phoron_inti::profile_store::save(&mut p).unwrap();

        let pe = PelaksanaEngine::baru(Penyiar::baru());
        let e = &pe.engine;
        let situs = |folder: &str| e.sites().into_iter().find(|s| s.folder == folder).unwrap();
        let url = |folder: &str| {
            let s = situs(folder);
            pe.url_situs(&s.path, &s.host_name)
        };
        assert_eq!(e.sites().len(), 2, "{:?}", e.sites());
        assert_eq!(situs("toko").host_name, "toko.test");

        // --- Virtual Host menyala (port 80 tidak ditulis) ---
        assert_eq!(url("toko").as_deref(), Some("http://toko.test/"));
        assert_eq!(url("gudang").as_deref(), Some("http://gudang.test/"), "akar kedua terjangkau lewat vhost");

        // Menu baki memakai alamat yang sama.
        e.catat_situs_dibuka(&situs("gudang").path);
        e.catat_situs_dibuka(&situs("toko").path);
        assert_eq!(
            isi_situs_terakhir(&pe.menu_baki()),
            [
                ("toko".to_string(), "http://toko.test/".to_string()),
                ("gudang".to_string(), "http://gudang.test/".to_string())
            ]
        );

        // --- Virtual Host dimatikan ---
        let mut st = e.settings();
        st.auto_vhost = false;
        e.simpan_setelan(st).unwrap();
        assert_eq!(url("toko").as_deref(), Some("http://localhost/toko/"));
        assert_eq!(url("gudang"), None, "situs di folder proyek kedua tidak terjangkau tanpa vhost");
        // Akar utama sendiri, ejaan lain, dan garis miring di ujung.
        assert_eq!(pe.url_situs(&jalur(&utama), "").as_deref(), Some("http://localhost/"));
        #[cfg(windows)]
        {
            assert_eq!(
                pe.url_situs(&(jalur(&utama).to_uppercase() + "\\toko\\"), "").as_deref(),
                Some("http://localhost/toko/")
            );
            assert_eq!(
                pe.url_situs(&(jalur(&utama) + "\\toko\\api"), "").as_deref(),
                Some("http://localhost/toko/api/"),
                "folder bersarang memakai garis miring maju"
            );
        }
        #[cfg(unix)]
        {
            assert_eq!(pe.url_situs(&(jalur(&utama) + "/toko/"), "").as_deref(), Some("http://localhost/toko/"));
            assert_eq!(
                pe.url_situs(&(jalur(&utama) + "/toko/api"), "").as_deref(),
                Some("http://localhost/toko/api/"),
                "folder bersarang"
            );
        }
        assert_eq!(pe.url_situs("", "x.test"), None);
        // Yang tidak terjangkau tidak ditawarkan di menu baki.
        assert_eq!(
            isi_situs_terakhir(&pe.menu_baki()),
            [("toko".to_string(), "http://localhost/toko/".to_string())]
        );

        // Port selain 80 ikut di kedua bentuk alamat.
        let mut p = e.active().unwrap();
        p.http_port = 8081;
        phoron_inti::profile_store::save(&mut p).unwrap();
        e.muat_ulang();
        assert_eq!(url("toko").as_deref(), Some("http://localhost:8081/toko/"));
        assert_eq!(pe.root_url(), "http://localhost:8081/");

        // --- dinyalakan lagi: pulih seutuhnya ---
        let mut st = e.settings();
        st.auto_vhost = true;
        e.simpan_setelan(st).unwrap();
        assert_eq!(url("toko").as_deref(), Some("http://toko.test:8081/"));
        assert_eq!(url("gudang").as_deref(), Some("http://gudang.test:8081/"));
        // Engine dilepas sebelum folder sandbox dihapus (urutan drop terbalik
        // dari deklarasi sudah menjamin ini; ditulis eksplisit supaya jelas).
        drop(pe);
    }
}

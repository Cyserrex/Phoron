//! Prototipe Beranda Phoron dalam Rust + Slint.
//!
//! Pembagian kerjanya sama dengan UI WPF: berkas (profil) dibaca SENDIRI
//! lewat crate `phoron_inti`, sedangkan aksi dan keadaan layanan lewat pipe
//! daemon. Bedanya, parser profil di sini adalah kode yang sama persis dengan
//! milik daemon, bukan salinan C#.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod klien;

use phoron_inti::model::{BinPackage, Profile, ServiceState};
use phoron_inti::protokol::{BarisLogJarak, Kabar, Keadaan, Perintah};
use phoron_inti::{paths, profile_store, waktu};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

slint::include_modules!();

const BATAS_LOG: usize = 500;

#[derive(Default)]
struct Data {
    tersambung: bool,
    galat: String,
    versi_daemon: String,
    akar: String,
    profil: Vec<Profile>,
    paket: Vec<BinPackage>,
    keadaan: Option<Keadaan>,
    /// Terbaru di depan.
    log: Vec<String>,
    sibuk: bool,
    /// Profil aktif terakhir yang dipasang ke ComboBox: pilihan orang di
    /// ComboBox tidak boleh ditimpa setiap ada kabar status.
    indeks_untuk: Option<String>,
    /// Selisih waktu lokal - UTC (detik), untuk cap waktu log.
    geser_lokal: i64,
}

type Bersama = Arc<Mutex<Data>>;

fn main() -> Result<(), slint::PlatformError> {
    let mulai = Instant::now();
    let ui = Beranda::new()?;
    let data: Bersama = Arc::new(Mutex::new(Data { geser_lokal: geser_lokal(), ..Default::default() }));

    pasang_aksi(&ui, &data);
    muat_di_latar(ui.as_weak(), data.clone(), Some(mulai));
    dengar_di_latar(ui.as_weak(), data.clone());

    ui.run()
}

// ---------------------------------------------------------------- aksi

fn pasang_aksi(ui: &Beranda, data: &Bersama) {
    {
        let (w, d) = (ui.as_weak(), data.clone());
        ui.on_ganti_profil(move |indeks, jalankan| {
            let file_name = {
                let g = d.lock().unwrap();
                match g.profil.get(indeks as usize) {
                    Some(p) => p.file_name.clone(),
                    None => return,
                }
            };
            let mut daftar = vec![Perintah::GantiProfil { file_name, restart: true }];
            if jalankan {
                daftar.push(Perintah::NyalakanSemua);
            }
            jalankan_aksi(w.clone(), d.clone(), daftar);
        });
    }
    {
        let (w, d) = (ui.as_weak(), data.clone());
        ui.on_daya(move |nyala| {
            let p = if nyala { Perintah::NyalakanSemua } else { Perintah::MatikanSemua };
            jalankan_aksi(w.clone(), d.clone(), vec![p]);
        });
    }
}

/// Perintah dijalankan berurutan di utas latar; tombol dikunci selama itu.
/// Galat dan peringatan masuk ke Aktivitas, seperti di UI WPF.
fn jalankan_aksi(w: Weak<Beranda>, d: Bersama, daftar: Vec<Perintah>) {
    d.lock().unwrap().sibuk = true;
    gambar_ulang(&w, &d);
    std::thread::spawn(move || {
        for p in daftar {
            let nama = format!("{p:?}");
            let nama = nama.split([' ', '{']).next().unwrap_or("").to_string();
            match klien::minta(p) {
                Ok(h) => {
                    let mut g = d.lock().unwrap();
                    for x in &h.peringatan {
                        let baris = format!("{}  ! {}", jam_lokal_sekarang(g.geser_lokal), klien::teks(x));
                        tambah_log(&mut g, baris);
                    }
                }
                Err(e) => {
                    let mut g = d.lock().unwrap();
                    let baris = format!("{}  ! {nama}: {e}", jam_lokal_sekarang(g.geser_lokal));
                    tambah_log(&mut g, baris);
                    break;
                }
            }
        }
        d.lock().unwrap().sibuk = false;
        muat(&w, &d, None);
    });
}

// ---------------------------------------------------------------- muat

fn muat_di_latar(w: Weak<Beranda>, d: Bersama, mulai: Option<Instant>) {
    std::thread::spawn(move || muat(&w, &d, mulai));
}

/// Isi ulang semuanya: halo (folder akar), profil dari berkas, paket,
/// keadaan, riwayat log.
fn muat(w: &Weak<Beranda>, d: &Bersama, mulai: Option<Instant>) {
    let hasil = (|| -> Result<(), String> {
        let halo = klien::halo()?;
        // Berkas yang dibaca harus milik daemon ini, bukan folder exe
        // prototipe (yang ada di bawah repo).
        if !halo.akar.is_empty() {
            paths::set_root(&halo.akar);
        }
        let profil = profile_store::load_all(None);
        let paket: Vec<BinPackage> = match klien::minta(Perintah::Paket) {
            Ok(h) => serde_json::from_value(h.nilai).map_err(|e| e.to_string())?,
            Err(_) => Vec::new(), // daemon 1.42.0-1.42.2 tanpa `paket`: label versi kosong saja
        };
        let keadaan: Keadaan =
            serde_json::from_value(klien::minta(Perintah::Keadaan)?.nilai).map_err(|e| e.to_string())?;
        let riwayat: Vec<BarisLogJarak> =
            serde_json::from_value(klien::minta(Perintah::RiwayatLog)?.nilai).unwrap_or_default();

        let mut g = d.lock().unwrap();
        g.tersambung = true;
        g.galat.clear();
        g.versi_daemon = halo.versi_daemon;
        g.akar = paths::root().display().to_string();
        g.profil = profil;
        g.paket = paket;
        g.keadaan = Some(keadaan);
        let geser = g.geser_lokal;
        g.log = riwayat.iter().rev().take(BATAS_LOG).map(|b| baris_log(b, geser)).collect();
        if let Some(t) = mulai {
            let baris = format!(
                "{}  [prototipe] jendela + data pertama siap dalam {} ms",
                jam_lokal_sekarang(geser),
                t.elapsed().as_millis()
            );
            tambah_log(&mut g, baris);
        }
        Ok(())
    })();
    if let Err(e) = hasil {
        let mut g = d.lock().unwrap();
        g.tersambung = false;
        g.galat = e;
    }
    gambar_ulang(w, d);
}

/// Satu sambungan panjang untuk kabar; putus -> tunggu, sambung, muat ulang.
fn dengar_di_latar(w: Weak<Beranda>, d: Bersama) {
    std::thread::spawn(move || loop {
        let alasan = klien::dengar(|k| {
            match k {
                Kabar::Status(s) => {
                    let mut g = d.lock().unwrap();
                    if let Some(k) = g.keadaan.as_mut() {
                        k.status = s;
                    }
                }
                Kabar::Log(b) => {
                    let mut g = d.lock().unwrap();
                    let baris = baris_log(&b, g.geser_lokal);
                    tambah_log(&mut g, baris);
                }
                Kabar::PerluMuatUlang | Kabar::ProfilDiubah => {
                    muat_di_latar(w.clone(), d.clone(), None);
                    return;
                }
                Kabar::Pamit(_) => {
                    let mut g = d.lock().unwrap();
                    g.tersambung = false;
                    g.galat = "Daemon berhenti (pamit)".into();
                }
                Kabar::Node(_) | Kabar::NodeKeluaran { .. } => return,
            }
            gambar_ulang(&w, &d);
        });
        {
            let mut g = d.lock().unwrap();
            g.tersambung = false;
            g.galat = alasan;
        }
        gambar_ulang(&w, &d);
        std::thread::sleep(Duration::from_secs(2));
        muat(&w, &d, None);
    });
}

// ---------------------------------------------------------------- tampilan

fn gambar_ulang(w: &Weak<Beranda>, d: &Bersama) {
    let d = d.clone();
    let _ = w.upgrade_in_event_loop(move |ui| {
        let mut g = d.lock().unwrap();
        render(&ui, &mut g);
    });
}

fn render(ui: &Beranda, g: &mut Data) {
    ui.set_tersambung(g.tersambung);
    ui.set_sibuk(g.sibuk);

    let nama: Vec<SharedString> = g.profil.iter().map(|p| SharedString::from(p.name.as_str())).collect();
    ui.set_profil_nama(ModelRc::new(VecModel::from(nama)));
    ui.set_log(ModelRc::new(VecModel::from(
        g.log.iter().map(|s| SharedString::from(s.as_str())).collect::<Vec<_>>(),
    )));

    let Some(k) = g.keadaan.clone().filter(|_| g.tersambung) else {
        ui.set_status_ringkas(4);
        ui.set_ringkas("Tidak tersambung ke daemon".into());
        ui.set_ringkas_rinci(g.galat.clone().into());
        ui.set_ada_yang_hidup(false);
        ui.set_kartu(ModelRc::new(VecModel::from(Vec::<Kartu>::new())));
        ui.set_peringatan("".into());
        return;
    };

    let aktif = g.profil.iter().find(|p| p.file_name == k.profil_aktif).cloned();
    if g.indeks_untuk.as_deref() != Some(k.profil_aktif.as_str()) {
        if let Some(i) = g.profil.iter().position(|p| p.file_name == k.profil_aktif) {
            ui.set_profil_index(i as i32);
        }
        g.indeks_untuk = Some(k.profil_aktif.clone());
    }

    let (web, db) = (k.status.web, k.status.db);
    let pakai_web = aktif.as_ref().is_some_and(|p| p.pakai_web());
    let pakai_db = aktif.as_ref().is_some_and(|p| p.pakai_mysql());
    let dipakai: Vec<ServiceState> =
        [(pakai_web, web), (pakai_db, db)].iter().filter(|x| x.0).map(|x| x.1).collect();

    let (st, teks) = if dipakai.is_empty() {
        (0, "Profil ini tidak memakai layanan apa pun")
    } else if dipakai.contains(&ServiceState::Gagal) {
        (4, "Ada layanan yang gagal")
    } else if dipakai.iter().any(|s| matches!(s, ServiceState::Menyalakan | ServiceState::Mematikan)) {
        (1, "Sedang memproses...")
    } else if dipakai.iter().all(|s| *s == ServiceState::Jalan) {
        (2, "Semua layanan berjalan")
    } else if dipakai.iter().any(|s| s.hidup()) {
        (1, "Sebagian layanan berjalan")
    } else {
        (0, "Layanan mati")
    };
    ui.set_status_ringkas(st);
    ui.set_ringkas(teks.into());
    let mut rinci = format!(
        "Profil {} · daemon {} · {}",
        aktif.as_ref().map(|p| p.name.as_str()).unwrap_or("(belum ada)"),
        g.versi_daemon,
        g.akar
    );
    if !k.admin {
        rinci.push_str(" · tanpa hak Administrator");
    }
    ui.set_ringkas_rinci(rinci.into());
    ui.set_ada_yang_hidup(web.hidup() || db.hidup());

    let kartu = match &aktif {
        Some(p) => kartu_layanan(p, &g.paket, &k),
        None => Vec::new(),
    };
    ui.set_kartu(ModelRc::new(VecModel::from(kartu)));

    let mut catatan: Vec<String> = Vec::new();
    if k.perlu_restart_web {
        catatan.push("Config web server berubah sejak dinyalakan: nyalakan ulang supaya berlaku.".into());
    }
    if k.perlu_restart_db {
        catatan.push("Config MySQL berubah sejak dinyalakan: nyalakan ulang supaya berlaku.".into());
    }
    catatan.extend(k.peringatan_terapkan.iter().map(klien::teks));
    catatan.extend(k.masalah_muat.iter().map(klien::teks));
    ui.set_peringatan(catatan.join("\n").into());
}

fn kartu_layanan(p: &Profile, paket: &[BinPackage], k: &Keadaan) -> Vec<Kartu> {
    let cari = |id: &str| -> Option<&BinPackage> {
        if id.is_empty() {
            return None;
        }
        paket.iter().find(|b| b.kunci() == id || b.id == id || b.path == id)
    };
    let label = |id: &str| -> String {
        if id.is_empty() {
            "(tidak dipakai)".into()
        } else {
            cari(id).map(|b| b.label()).unwrap_or_else(|| id.to_string())
        }
    };
    let nama_web = if p.web_server == "nginx" { "Nginx" } else { "Apache" };
    let galat = |g: &Option<phoron_inti::protokol::Pesan>| g.as_ref().map(klien::teks);

    let php = Kartu {
        judul: "PHP".into(),
        versi: label(&p.php_id).into(),
        sub: format!("{} ekstensi aktif", p.php_extensions.len()).into(),
        status: if p.pakai_web() { angka(k.status.web) } else { 0 },
        status_teks: format!("Lewat {nama_web}: {}", nama_status(k.status.web)).into(),
    };
    let web = Kartu {
        judul: nama_web.into(),
        versi: label(p.web_id()).into(),
        sub: format!("HTTP {} · HTTPS {}", p.http_port, p.https_port).into(),
        status: angka(k.status.web),
        status_teks: galat(&k.status.galat_web).unwrap_or_else(|| nama_status(k.status.web).into()).into(),
    };
    let nama_db = match cari(&p.mysql_id) {
        Some(b) if b.id.to_lowercase().contains("mariadb") => "MariaDB",
        _ => "MySQL",
    };
    let db = Kartu {
        judul: nama_db.into(),
        versi: label(&p.mysql_id).into(),
        sub: format!("Port {}", p.mysql_port).into(),
        status: angka(k.status.db),
        status_teks: galat(&k.status.galat_db).unwrap_or_else(|| nama_status(k.status.db).into()).into(),
    };
    vec![php, web, db]
}

fn angka(s: ServiceState) -> i32 {
    match s {
        ServiceState::Berhenti => 0,
        ServiceState::Menyalakan => 1,
        ServiceState::Jalan => 2,
        ServiceState::Mematikan => 3,
        ServiceState::Gagal => 4,
    }
}

fn nama_status(s: ServiceState) -> &'static str {
    match s {
        ServiceState::Berhenti => "Berhenti",
        ServiceState::Menyalakan => "Menyalakan...",
        ServiceState::Jalan => "Jalan",
        ServiceState::Mematikan => "Mematikan...",
        ServiceState::Gagal => "Gagal",
    }
}

// ---------------------------------------------------------------- log & waktu

fn tambah_log(g: &mut Data, baris: String) {
    g.log.insert(0, baris);
    g.log.truncate(BATAS_LOG);
}

fn baris_log(b: &BarisLogJarak, geser: i64) -> String {
    let jam = waktu::Saat::urai_o(&b.waktu).map(|s| jam(s.detik + geser)).unwrap_or_default();
    format!("{jam}  {}", klien::teks(&b.pesan))
}

fn jam(detik: i64) -> String {
    let s = detik.rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

fn jam_lokal_sekarang(geser: i64) -> String {
    jam(waktu::Saat::sekarang().detik + geser)
}

/// Lokal - UTC dalam detik, dibulatkan ke 15 menit (zona waktu selalu
/// kelipatannya; pembulatan menyerap detik yang lewat di antara dua bacaan).
fn geser_lokal() -> i64 {
    let utc = waktu::Saat::sekarang().detik;
    let lokal = waktu::lokal_detik().replacen(' ', "T", 1);
    match waktu::Saat::urai_o(&lokal) {
        Some(l) => ((l.detik - utc) as f64 / 900.0).round() as i64 * 900,
        None => 0,
    }
}

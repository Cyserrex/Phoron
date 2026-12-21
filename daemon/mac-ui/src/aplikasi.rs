//! Aplikasi menu bar + jendela Phoron untuk macOS.
//!
//! Pembagian kerjanya sama dengan UI WPF dan prototipe Slint: berkas
//! (profil, apps.ini, phoron.ini, situs, log) dibaca SENDIRI lewat crate
//! `phoron_inti`, sedangkan aksi dan keadaan layanan lewat socket daemon
//! (protokol v2, lihat daemon/PROTOKOL.md). phoron.ini hanya ditulis daemon
//! (`ubah_setelan`); profil dan apps.ini ditulis UI lalu `muat_ulang`.
//!
//! Utas: semua objek Slint dan menu bar hidup di utas utama (event loop).
//! Kerja jaringan/berkas berjalan di utas latar yang mengubah `Data` lalu
//! meminta gambar ulang lewat `slint::invoke_from_event_loop`.

use crate::baki::{Aksi, Baki, IsiMenu, NodeMenu, ProfilMenu, SitusMenu};
use crate::{klien, login, sistem};
use phoron_inti::model::{BinKind, BinPackage, Profile, ServiceState, Site};
use phoron_inti::node_apps::{self, NodeApp};
use phoron_inti::protokol::{BarisLogJarak, Kabar, Keadaan, Perintah, StatusNode};
use phoron_inti::settings::Settings;
use phoron_inti::{paths, profile_store, situs, waktu};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tray_icon::menu::MenuEvent;
use tray_icon::TrayIconEvent;

slint::include_modules!();

const BATAS_LOG: usize = 500;
const BATAS_KELUARAN: usize = 1000;
/// Berkas log dibaca dari ekornya saja: log Apache bisa ratusan MB.
const BATAS_BACA_LOG: u64 = 512 * 1024;
const BATAS_BARIS_LOG: usize = 2000;
const SITUS_TERAKHIR: usize = 5;
/// Kartu proyek Node di Beranda (satu baris); sisanya di halaman Node / TS.
const NODE_BERANDA: usize = 3;

#[derive(Default)]
struct Data {
    tersambung: bool,
    galat: String,
    versi_daemon: String,
    akar: String,
    profil: Vec<Profile>,
    paket: Vec<BinPackage>,
    keadaan: Option<Keadaan>,
    setelan: Settings,
    situs: Vec<Site>,
    situs_peringatan: Vec<String>,
    /// Proyek Node dari apps.ini + kerangka (next, vite, ...) hasil deteksi.
    node: Vec<(NodeApp, String)>,
    /// Keluaran per folder proyek Node.
    keluaran: HashMap<String, Vec<String>>,
    /// Aktivitas, terbaru di depan.
    log: Vec<String>,
    sibuk: bool,
    keluar: bool,
    /// Selisih waktu lokal - UTC (detik), untuk cap waktu log.
    geser_lokal: i64,

    // --- pilihan tampilan (kunci, bukan indeks: daftar bisa berubah)
    halaman: i32,
    /// Profil aktif terakhir yang dipasang ke ComboBox Beranda.
    indeks_untuk: Option<String>,
    situs_cari: String,
    situs_pilih: Option<String>,
    node_pilih: Option<String>,
    profil_pilih: Option<String>,
    /// Profil yang isian ComboBox-nya sudah dipasang (pilihan orang tidak
    /// ditimpa tiap kabar status).
    sunting_untuk: Option<String>,
    pilihan_php: Vec<String>,
    pilihan_web: Vec<(String, String)>,
    pilihan_db: Vec<String>,
    log_berkas: Vec<PathBuf>,
    log_pilih: Option<PathBuf>,
    log_isi: Vec<String>,
    log_info: String,
    log_untuk: Option<Vec<PathBuf>>,

    // --- pengaturan
    pesan_setelan: String,
    sumber_untuk: Option<String>,
    login_aktif: bool,
    brew: Option<String>,
}

type Bersama = Arc<Mutex<Data>>;

struct Tampilan {
    utama: Utama,
    setelan: Pengaturan,
    baki: Option<Baki>,
}

thread_local! {
    static TAMPILAN: RefCell<Option<Tampilan>> = const { RefCell::new(None) };
}

/// Gambar ulang sudah diminta dan belum dijalankan: kabar beruntun (keluaran
/// Node bisa ratusan baris per detik) digabung jadi satu gambar ulang.
static GAMBAR_TERTUNDA: AtomicBool = AtomicBool::new(false);

pub fn jalankan() -> ExitCode {
    let baki_saja = std::env::args().skip(1).any(|a| a == "--baki");

    // Instans tunggal. Salinan kedua (autostart yang dimuat ulang launchd,
    // atau Phoron yang dijalankan dari Terminal) menitip pesan "tampilkan
    // jendela" untuk salinan pertama lalu keluar.
    let tmp = paths::tmp();
    let Some(_kunci) = sistem::kunci_instans(&tmp.join("phoron-ui.lock")) else {
        if !baki_saja {
            let _ = std::fs::write(sistem::berkas_tampil(&tmp), b"");
        }
        return ExitCode::SUCCESS;
    };
    let _ = std::fs::remove_file(sistem::berkas_tampil(&tmp));

    // Menu bar memakai kanal MenuEvent muda. Slint memasang penangan muda
    // globalnya sendiri untuk menu konteks native, dan penangan itu menelan
    // event menu bar. SLINT_NO_MUDA membuat Slint menggambar menu konteksnya
    // sendiri; penangan None dikunci di sini (OnceLock muda) supaya tidak
    // bisa dipasang siapa pun sesudahnya.
    std::env::set_var("SLINT_NO_MUDA", "1");
    MenuEvent::set_event_handler(None::<fn(MenuEvent)>);

    if let Err(e) = pasang_backend() {
        eprintln!("Phoron: backend jendela gagal disiapkan: {e}");
        return ExitCode::FAILURE;
    }
    match mulai(baki_saja) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Phoron: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Backend winit dengan dua setelan macOS yang tidak ada di
/// `slint::BackendSelector`:
/// - tanpa menu aplikasi bawaan Slint: menu itu memetakan Cmd+Q ke
///   `terminate:` yang mematikan UI tanpa `keluar` ke daemon. Cmd+Q, Cmd+,
///   dan Cmd+W ditangani sendiri di app.slint (komponen Pintasan);
/// - activation policy Accessory: tanpa ikon Dock juga saat biner dijalankan
///   di luar Phoron.app (di dalam bundel, LSUIElement di Info.plist sama).
fn pasang_backend() -> Result<(), String> {
    use i_slint_backend_winit::winit::event_loop::EventLoop;
    use i_slint_backend_winit::winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
    let mut el: i_slint_backend_winit::EventLoopBuilder = EventLoop::with_user_event();
    el.with_activation_policy(ActivationPolicy::Accessory);
    let backend = i_slint_backend_winit::Backend::builder()
        .with_default_menu_bar(false)
        .with_event_loop_builder(el)
        .build()
        .map_err(|e| e.to_string())?;
    slint::platform::set_platform(Box::new(backend)).map_err(|e| format!("{e:?}"))
}

fn mulai(baki_saja: bool) -> Result<(), String> {
    let utama = Utama::new().map_err(|e| e.to_string())?;
    let setelan = Pengaturan::new().map_err(|e| e.to_string())?;
    login::selaraskan();
    let data: Bersama = Arc::new(Mutex::new(Data {
        geser_lokal: geser_lokal(),
        login_aktif: login::aktif(),
        brew: sistem::prefix_homebrew(),
        ..Default::default()
    }));

    pasang_aksi_utama(&utama, &data);
    pasang_aksi_setelan(&setelan, &data);
    TAMPILAN.with(|t| *t.borrow_mut() = Some(Tampilan { utama, setelan, baki: None }));
    render_semua(&data);
    if !baki_saja {
        tampilkan_utama();
    }

    // Ikon menu bar dibuat sesudah event loop berjalan: NSStatusItem butuh
    // NSApplication yang sudah selesai disiapkan winit.
    {
        let d = data.clone();
        slint::Timer::single_shot(Duration::from_millis(100), move || {
            match Baki::baru(sistem::tampilan_gelap()) {
                Ok(b) => TAMPILAN.with(|t| {
                    if let Some(t) = t.borrow_mut().as_mut() {
                        t.baki = Some(b);
                    }
                }),
                Err(e) => {
                    let mut g = d.lock().unwrap();
                    let baris = format!("{}  ! Ikon menu bar gagal dibuat: {e}", jam_lokal_sekarang(g.geser_lokal));
                    tambah_log(&mut g, baris);
                    drop(g);
                    // Tanpa menu bar, jendela adalah satu-satunya jalan masuk.
                    tampilkan_utama();
                }
            }
            render_semua(&d);
        });
    }

    // Event menu bar dibaca berkala dari kanal muda/tray-icon.
    let pemantau = slint::Timer::default();
    {
        let d = data.clone();
        let tmp = paths::tmp();
        let mut putaran = 0u32;
        pemantau.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
            while let Ok(e) = MenuEvent::receiver().try_recv() {
                let aksi = TAMPILAN.with(|t| t.borrow().as_ref().and_then(|t| t.baki.as_ref()?.aksi(&e.id)));
                if let Some(a) = aksi {
                    // Butir centang muda membalik centangnya sendiri saat
                    // diklik; menu dibangun ulang dari keadaan sebenarnya.
                    TAMPILAN.with(|t| {
                        if let Some(b) = t.borrow_mut().as_mut().and_then(|t| t.baki.as_mut()) {
                            b.lupakan_isi();
                        }
                    });
                    aksi_menu(&d, a);
                }
            }
            // Klik ikon sudah membuka menu (menu_on_left_click); event-nya
            // tidak dipakai, tetapi kanalnya dikuras supaya tidak menumpuk.
            while TrayIconEvent::receiver().try_recv().is_ok() {}
            putaran = putaran.wrapping_add(1);
            if putaran % 5 == 0 {
                let tanda = sistem::berkas_tampil(&tmp);
                if tanda.exists() {
                    let _ = std::fs::remove_file(&tanda);
                    tampilkan_utama();
                }
            }
        });
    }

    // Tampilan gelap sistem menentukan warna huruf ikon menu bar.
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(20));
        let gelap = sistem::tampilan_gelap();
        let _ = slint::invoke_from_event_loop(move || {
            TAMPILAN.with(|t| {
                if let Some(b) = t.borrow_mut().as_mut().and_then(|t| t.baki.as_mut()) {
                    b.atur_gelap(gelap);
                }
            })
        });
    });

    muat_di_latar(&data);
    dengar_di_latar(data.clone());

    let hasil = slint::run_event_loop_until_quit().map_err(|e| e.to_string());
    drop(pemantau);
    TAMPILAN.with(|t| *t.borrow_mut() = None);
    hasil
}

// ---------------------------------------------------------------- jendela

fn utama() -> Option<Utama> {
    TAMPILAN.with(|t| t.borrow().as_ref().map(|t| t.utama.clone_strong()))
}

fn jendela_setelan() -> Option<Pengaturan> {
    TAMPILAN.with(|t| t.borrow().as_ref().map(|t| t.setelan.clone_strong()))
}

/// Tampilkan lalu majukan jendela. Aplikasi Accessory tidak otomatis jadi
/// aktif saat jendelanya muncul; focus_window winit memanggil
/// `activateIgnoringOtherApps` + `makeKeyAndOrderFront`. Ditunda sebentar
/// karena jendela winit baru ada sesudah show() diproses event loop.
fn majukan<C: ComponentHandle + 'static>(c: &C) {
    let _ = c.show();
    let w = c.as_weak();
    slint::Timer::single_shot(Duration::from_millis(60), move || {
        use i_slint_backend_winit::WinitWindowAccessor;
        if let Some(c) = w.upgrade() {
            c.window().with_winit_window(|w| w.focus_window());
        }
    });
}

fn tampilkan_utama() {
    if let Some(u) = utama() {
        majukan(&u);
    }
}

fn tampilkan_setelan(d: &Bersama) {
    {
        let mut g = d.lock().unwrap();
        g.login_aktif = login::aktif();
        g.brew = sistem::prefix_homebrew();
        g.pesan_setelan.clear();
    }
    render_semua(d);
    if let Some(s) = jendela_setelan() {
        majukan(&s);
    }
}

fn pilih_halaman(d: &Bersama, i: i32) {
    let i = i.clamp(0, 6);
    d.lock().unwrap().halaman = i;
    match i {
        2 => muat_keluaran_node(d),
        6 => muat_log_di_latar(d, true),
        _ => {}
    }
    render_semua(d);
}

/// "Keluar Phoron": kirim `keluar` ke daemon (layanan dimatikan dengan rapi),
/// lalu UI ikut keluar. Daemon yang tidak berjalan tidak dilahirkan.
fn keluar_phoron(d: &Bersama) {
    {
        let mut g = d.lock().unwrap();
        if g.keluar {
            return;
        }
        g.keluar = true;
    }
    if let Some(u) = utama() {
        let _ = u.hide();
    }
    if let Some(s) = jendela_setelan() {
        let _ = s.hide();
    }
    std::thread::spawn(|| {
        if let Err(e) = klien::keluar_bila_hidup() {
            eprintln!("Phoron: keluar ke daemon gagal: {e}");
        }
        let _ = slint::invoke_from_event_loop(|| {
            let _ = slint::quit_event_loop();
        });
    });
}

// ---------------------------------------------------------------- aksi

fn aksi_menu(d: &Bersama, a: Aksi) {
    match a {
        Aksi::Daya(nyala) => kirim(d, vec![if nyala { Perintah::NyalakanSemua } else { Perintah::MatikanSemua }]),
        Aksi::Profil(file_name) => kirim(d, vec![Perintah::GantiProfil { file_name, restart: true }]),
        Aksi::BukaUrl { url, path } => buka_situs(d, &url, path),
        Aksi::NodeJalankan(path) => kirim(d, vec![Perintah::JalankanNode { path, port_sekali: 0 }]),
        Aksi::NodeHentikan(path) => kirim(d, vec![Perintah::HentikanNode { path }]),
        Aksi::BukaPhoron => tampilkan_utama(),
        Aksi::BukaHalaman(i) => {
            pilih_halaman(d, i);
            tampilkan_utama();
        }
        Aksi::Pengaturan => tampilkan_setelan(d),
        Aksi::Keluar => keluar_phoron(d),
    }
}

fn pasang_aksi_utama(ui: &Utama, data: &Bersama) {
    let d = data.clone();
    ui.on_pilih_halaman(move |i| pilih_halaman(&d, i));

    let d = data.clone();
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
        kirim(&d, daftar);
    });

    let d = data.clone();
    ui.on_daya(move |nyala| kirim(&d, vec![if nyala { Perintah::NyalakanSemua } else { Perintah::MatikanSemua }]));

    let d = data.clone();
    ui.on_db_daya(move |nyala| kirim(&d, vec![if nyala { Perintah::NyalakanDb } else { Perintah::MatikanDb }]));

    let d = data.clone();
    ui.on_buka_url(move |url| {
        // URL Node atau situs terakhir; situs terakhir dicatat ulang supaya
        // urutannya ikut naik.
        let path = {
            let g = d.lock().unwrap();
            let aktif = profil_aktif(&g);
            g.situs.iter().find(|s| url_situs(aktif, &g.setelan, s).as_deref() == Some(url.as_str())).map(|s| s.path.clone())
        };
        buka_situs(&d, &url, path);
    });

    let d = data.clone();
    ui.on_buka_pengaturan(move || tampilkan_setelan(&d));
    let d = data.clone();
    ui.on_keluar(move || keluar_phoron(&d));
    let w = ui.as_weak();
    ui.on_tutup(move || {
        if let Some(u) = w.upgrade() {
            let _ = u.hide();
        }
    });

    // --- situs
    let d = data.clone();
    ui.on_situs_dipilih(move |i| {
        {
            let mut g = d.lock().unwrap();
            let p = situs_tampil(&g).get(i as usize).map(|s| s.path.clone());
            g.situs_pilih = p;
        }
        render_semua(&d);
    });
    let d = data.clone();
    ui.on_situs_buka(move |i| {
        let x = {
            let g = d.lock().unwrap();
            let aktif = profil_aktif(&g);
            situs_tampil(&g).get(i as usize).map(|s| (url_situs(aktif, &g.setelan, s), s.path.clone()))
        };
        match x {
            Some((Some(url), path)) => buka_situs(&d, &url, Some(path)),
            Some((None, _)) => catat_galat(
                &d,
                "Situs ini di luar akar utama. Nyalakan \"Beri tiap folder proyek alamat .test\" di Pengaturan.",
            ),
            None => {}
        }
    });
    let d = data.clone();
    ui.on_situs_finder(move |i| {
        let p = situs_tampil(&d.lock().unwrap()).get(i as usize).map(|s| s.path.clone());
        if let Some(p) = p {
            hasil_sistem(&d, sistem::tampilkan_di_finder(&p));
        }
    });
    let d = data.clone();
    ui.on_situs_terminal(move |i| {
        let p = situs_tampil(&d.lock().unwrap()).get(i as usize).map(|s| s.path.clone());
        if let Some(p) = p {
            hasil_sistem(&d, sistem::buka_terminal(&p));
        }
    });
    let d = data.clone();
    ui.on_situs_cari_ubah(move |t| {
        d.lock().unwrap().situs_cari = t.to_string();
        render_semua(&d);
    });
    let d = data.clone();
    ui.on_daftarkan_hosts(move || kirim(&d, vec![Perintah::DaftarkanHosts]));
    let d = data.clone();
    ui.on_segarkan(move || kirim(&d, vec![Perintah::MuatUlang]));

    // --- node
    let d = data.clone();
    ui.on_node_dipilih(move |i| {
        {
            let mut g = d.lock().unwrap();
            let p = g.node.get(i as usize).map(|n| n.0.path.clone());
            g.node_pilih = p;
        }
        muat_keluaran_node(&d);
        render_semua(&d);
    });
    let d = data.clone();
    ui.on_node_jalankan(move |i| {
        if let Some(path) = path_node(&d, i) {
            kirim(&d, vec![Perintah::JalankanNode { path, port_sekali: 0 }]);
        }
    });
    let d = data.clone();
    ui.on_node_hentikan(move |i| {
        if let Some(path) = path_node(&d, i) {
            kirim(&d, vec![Perintah::HentikanNode { path }]);
        }
    });
    let d = data.clone();
    ui.on_node_finder(move |i| {
        if let Some(path) = path_node(&d, i) {
            hasil_sistem(&d, sistem::tampilkan_di_finder(&path));
        }
    });
    let d = data.clone();
    ui.on_node_tambah(move || tambah_node(&d));
    let d = data.clone();
    ui.on_node_hapus(move |i| {
        if let Some(path) = path_node(&d, i) {
            hapus_node(&d, path);
        }
    });

    // --- profil
    let d = data.clone();
    ui.on_profil_dipilih(move |i| {
        {
            let mut g = d.lock().unwrap();
            let f = g.profil.get(i as usize).map(|p| p.file_name.clone());
            g.profil_pilih = f;
        }
        render_semua(&d);
    });
    let d = data.clone();
    ui.on_profil_aktifkan(move |i| {
        let f = d.lock().unwrap().profil.get(i as usize).map(|p| p.file_name.clone());
        if let Some(file_name) = f {
            kirim(&d, vec![Perintah::GantiProfil { file_name, restart: true }]);
        }
    });
    let d = data.clone();
    ui.on_profil_simpan(move |i, php, web, db| simpan_profil(&d, i, php, web, db));

    // --- versi dan log
    let d = data.clone();
    ui.on_pindai_ulang(move || kirim(&d, vec![Perintah::MuatUlang]));
    let d = data.clone();
    ui.on_log_dipilih(move |i| {
        {
            let mut g = d.lock().unwrap();
            let p = g.log_berkas.get(i as usize).cloned();
            g.log_pilih = p;
        }
        muat_log_di_latar(&d, false);
    });
    let d = data.clone();
    ui.on_log_finder(move || {
        let p = {
            let g = d.lock().unwrap();
            g.log_pilih.clone().unwrap_or_else(paths::logs)
        };
        hasil_sistem(&d, sistem::tampilkan_di_finder(&p.to_string_lossy()));
    });
}

fn pasang_aksi_setelan(ui: &Pengaturan, data: &Bersama) {
    let d = data.clone();
    ui.on_ubah_tema(move |i| {
        let tema = match i {
            1 => "terang",
            2 => "gelap",
            _ => "sistem",
        };
        d.lock().unwrap().setelan.tema = tema.into();
        ubah_setelan(&d, "tema", serde_json::json!(tema));
    });
    let d = data.clone();
    ui.on_ubah_setelan(move |kunci, nilai| {
        {
            let mut g = d.lock().unwrap();
            match kunci.as_str() {
                "auto_start_services" => g.setelan.auto_start_services = nilai,
                "auto_vhost" => g.setelan.auto_vhost = nilai,
                "akses_jaringan" => g.setelan.akses_jaringan = nilai,
                "mysql_cepat" => g.setelan.mysql_cepat = nilai,
                _ => {}
            }
        }
        ubah_setelan(&d, kunci.as_str(), serde_json::json!(nilai));
    });
    let d = data.clone();
    ui.on_simpan_sumber(move |teks| simpan_sumber(&d, teks.as_str()));
    let d = data.clone();
    ui.on_pakai_brew(move || {
        let teks = {
            let g = d.lock().unwrap();
            let Some(brew) = g.brew.clone() else { return };
            let mut v = g.setelan.bin_roots.clone();
            if !v.iter().any(|x| x.trim_end_matches('/') == brew) {
                v.push(brew);
            }
            v.join(";")
        };
        simpan_sumber(&d, &teks);
    });
    let d = data.clone();
    ui.on_ubah_login(move |nyala| {
        let d = d.clone();
        std::thread::spawn(move || {
            let hasil = login::atur(nyala);
            {
                let mut g = d.lock().unwrap();
                g.login_aktif = login::aktif();
                g.pesan_setelan = hasil.err().unwrap_or_default();
            }
            gambar_ulang(&d);
        });
    });
    let d = data.clone();
    ui.on_keluar(move || keluar_phoron(&d));
    let w = ui.as_weak();
    ui.on_tutup(move || {
        if let Some(s) = w.upgrade() {
            let _ = s.hide();
        }
    });
}

/// Perintah dijalankan berurutan di utas latar; tombol dikunci selama itu.
/// Galat dan peringatan masuk ke Aktivitas, seperti di UI WPF.
fn kirim(d: &Bersama, daftar: Vec<Perintah>) {
    d.lock().unwrap().sibuk = true;
    render_semua(d);
    let d = d.clone();
    std::thread::spawn(move || {
        for p in daftar {
            let nama = nama_perintah(&p);
            let daftarkan = matches!(p, Perintah::DaftarkanHosts);
            match klien::minta(p) {
                Ok(h) => {
                    let mut g = d.lock().unwrap();
                    let jam = jam_lokal_sekarang(g.geser_lokal);
                    for x in &h.peringatan {
                        tambah_log(&mut g, format!("{jam}  ! {}", klien::teks(x)));
                    }
                    if daftarkan {
                        let nama: Vec<String> = serde_json::from_value(h.nilai).unwrap_or_default();
                        tambah_log(&mut g, format!("{jam}  Terdaftar di hosts: {}", nama.join(", ")));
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
        muat(&d);
    });
}

fn nama_perintah(p: &Perintah) -> String {
    // Nama varian dari Debug: "GantiProfil { .. }" -> "GantiProfil".
    let s = format!("{p:?}");
    s.split([' ', '{', '(']).next().unwrap_or("").to_string()
}

fn ubah_setelan(d: &Bersama, kunci: &str, nilai: serde_json::Value) {
    let mut perubahan = serde_json::Map::new();
    perubahan.insert(kunci.to_string(), nilai);
    d.lock().unwrap().pesan_setelan.clear();
    render_semua(d);
    let d = d.clone();
    std::thread::spawn(move || {
        if let Err(e) = klien::minta(Perintah::UbahSetelan { perubahan }) {
            d.lock().unwrap().pesan_setelan = e;
            // Kembalikan tampilan ke isi phoron.ini yang sebenarnya.
            muat(&d);
        }
    });
}

/// Sumber paket = `bin_roots`. Sesudah setelan berubah, `muat_ulang` memindai
/// ulang paket dengan daftar baru (setelan di memori daemon sudah baru).
fn simpan_sumber(d: &Bersama, teks: &str) {
    let akar: Vec<String> =
        teks.split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    {
        let mut g = d.lock().unwrap();
        g.pesan_setelan.clear();
        g.setelan.bin_roots = akar.clone();
        g.sumber_untuk = None;
    }
    render_semua(d);
    let d = d.clone();
    std::thread::spawn(move || {
        let mut perubahan = serde_json::Map::new();
        perubahan.insert("bin_roots".into(), serde_json::json!(akar));
        let hasil =
            klien::minta(Perintah::UbahSetelan { perubahan }).and_then(|_| klien::minta(Perintah::MuatUlang));
        if let Err(e) = hasil {
            d.lock().unwrap().pesan_setelan = e;
        }
        d.lock().unwrap().sumber_untuk = None;
        muat(&d);
    });
}

fn buka_situs(d: &Bersama, url: &str, path: Option<String>) {
    if let Err(e) = sistem::buka_url(url) {
        catat_galat(d, &format!("Gagal membuka {url}: {e}"));
        return;
    }
    if let Some(path) = path {
        std::thread::spawn(move || {
            let _ = klien::minta(Perintah::CatatSitusDibuka { path });
        });
    }
}

fn hasil_sistem(d: &Bersama, h: Result<(), String>) {
    if let Err(e) = h {
        catat_galat(d, &e);
    }
}

fn catat_galat(d: &Bersama, teks: &str) {
    {
        let mut g = d.lock().unwrap();
        let baris = format!("{}  ! {teks}", jam_lokal_sekarang(g.geser_lokal));
        tambah_log(&mut g, baris);
    }
    gambar_ulang(d);
}

fn path_node(d: &Bersama, i: i32) -> Option<String> {
    d.lock().unwrap().node.get(i as usize).map(|n| n.0.path.clone())
}

fn nama_folder(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

/// "Tambah folder...": pilih folder lewat dialog macOS, daftarkan ke apps.ini
/// (UI penulis apps.ini, lihat protokol.rs), lalu `muat_ulang`.
fn tambah_node(d: &Bersama) {
    let d = d.clone();
    std::thread::spawn(move || {
        let folder = match sistem::pilih_folder("Pilih folder proyek Node/TypeScript (berisi package.json)") {
            Ok(Some(f)) => f,
            Ok(None) => return,
            Err(e) => return catat_galat(&d, &format!("Dialog pilih folder gagal: {e}")),
        };
        if !node_apps::looks_like_node_project(&folder) {
            return catat_galat(&d, &format!("{folder} tidak berisi package.json."));
        }
        let mut apps = node_apps::load_all();
        if !apps.iter().any(|a| a.path.eq_ignore_ascii_case(&folder)) {
            let skrip = node_apps::scripts(&folder);
            let script = if skrip.iter().any(|s| s == "dev") {
                "dev".to_string()
            } else {
                skrip.first().cloned().unwrap_or_else(|| "dev".into())
            };
            apps.push(NodeApp {
                path: folder.clone(),
                name: nama_folder(&folder),
                script,
                manager: node_apps::detect_manager(&folder).to_string(),
                ..NodeApp::default()
            });
            if let Err(e) = node_apps::save_all(&apps) {
                return catat_galat(&d, &format!("apps.ini tidak bisa ditulis: {e}"));
            }
            if let Err(e) = klien::minta(Perintah::MuatUlang) {
                catat_galat(&d, &format!("muat_ulang: {e}"));
            }
        }
        d.lock().unwrap().node_pilih = Some(folder);
        muat(&d);
        muat_keluaran_node(&d);
    });
}

fn hapus_node(d: &Bersama, path: String) {
    let d = d.clone();
    std::thread::spawn(move || {
        let mut apps = node_apps::load_all();
        apps.retain(|a| !a.path.eq_ignore_ascii_case(&path));
        if let Err(e) = node_apps::save_all(&apps) {
            return catat_galat(&d, &format!("apps.ini tidak bisa ditulis: {e}"));
        }
        if let Err(e) = klien::minta(Perintah::MuatUlang) {
            catat_galat(&d, &format!("muat_ulang: {e}"));
        }
        {
            let mut g = d.lock().unwrap();
            g.keluaran.remove(&path);
            g.node_pilih = None;
        }
        muat(&d);
    });
}

/// Simpan pilihan versi profil (UI penulis profiles/*.ini), lalu
/// `muat_ulang`; profil aktif juga `terapkan` supaya config-nya ditulis ulang.
fn simpan_profil(d: &Bersama, i: i32, php: i32, web: i32, db: i32) {
    let (mut p, aktif) = {
        let g = d.lock().unwrap();
        let Some(mut p) = g.profil.get(i as usize).cloned() else { return };
        if let Some(x) = g.pilihan_php.get(php as usize) {
            p.php_id = x.clone();
        }
        if let Some((server, id)) = g.pilihan_web.get(web as usize).cloned() {
            if server.is_empty() {
                // "(tidak dipakai)": jenis server tetap, id-nya dikosongkan.
                if p.web_server == "nginx" {
                    p.nginx_id.clear();
                } else {
                    p.apache_id.clear();
                }
            } else {
                if server == "nginx" {
                    p.nginx_id = id;
                } else {
                    p.apache_id = id;
                }
                p.web_server = server;
            }
        }
        if let Some(x) = g.pilihan_db.get(db as usize) {
            p.mysql_id = x.clone();
        }
        let aktif = g.keadaan.as_ref().is_some_and(|k| k.profil_aktif == p.file_name);
        (p, aktif)
    };
    d.lock().unwrap().sibuk = true;
    render_semua(d);
    let d = d.clone();
    std::thread::spawn(move || {
        let hasil = profile_store::save(&mut p)
            .map_err(|e| format!("Profil {} tidak bisa disimpan: {e}", p.name))
            .and_then(|_| klien::minta(Perintah::MuatUlang).map(|_| ()))
            .and_then(|_| if aktif { klien::minta(Perintah::Terapkan).map(|_| ()) } else { Ok(()) });
        {
            let mut g = d.lock().unwrap();
            let jam = jam_lokal_sekarang(g.geser_lokal);
            let baris = match hasil {
                Ok(()) => format!("{jam}  Profil {} disimpan", p.name),
                Err(e) => format!("{jam}  ! {e}"),
            };
            tambah_log(&mut g, baris);
            g.sibuk = false;
            g.sunting_untuk = None;
        }
        muat(&d);
    });
}

// ---------------------------------------------------------------- muat

fn muat_di_latar(d: &Bersama) {
    let d = d.clone();
    std::thread::spawn(move || muat(&d));
}

struct Muatan {
    versi_daemon: String,
    setelan: Settings,
    profil: Vec<Profile>,
    paket: Vec<BinPackage>,
    keadaan: Keadaan,
    riwayat: Vec<BarisLogJarak>,
    node: Vec<(NodeApp, String)>,
    situs: Vec<Site>,
    situs_peringatan: Vec<String>,
}

/// Isi ulang semuanya: halo (folder akar), setelan dan profil dari berkas,
/// paket, keadaan, riwayat log, proyek Node, situs.
fn muat(d: &Bersama) {
    let hasil = (|| -> Result<Muatan, String> {
        let halo = klien::halo()?;
        // Berkas yang dibaca harus milik daemon ini.
        if !halo.akar.is_empty() {
            paths::set_root(&halo.akar);
        }
        let setelan = Settings::load();
        let profil = profile_store::load_all(None);
        let paket: Vec<BinPackage> = match klien::minta(Perintah::Paket) {
            Ok(h) => serde_json::from_value(h.nilai).map_err(|e| e.to_string())?,
            Err(_) => Vec::new(),
        };
        let keadaan: Keadaan =
            serde_json::from_value(klien::minta(Perintah::Keadaan)?.nilai).map_err(|e| e.to_string())?;
        let riwayat: Vec<BarisLogJarak> =
            serde_json::from_value(klien::minta(Perintah::RiwayatLog)?.nilai).unwrap_or_default();
        let node = node_apps::load_all()
            .into_iter()
            .map(|a| {
                let k = node_apps::detect_framework(&a.path).to_string();
                (a, k)
            })
            .collect();
        let aktif = profil.iter().find(|p| p.file_name == keadaan.profil_aktif);
        let hosts = std::fs::read(paths::hosts_file()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let mut w = Vec::new();
        let situs = situs::scan(aktif, &situs::nama_hosts(&hosts), &mut w);
        Ok(Muatan {
            versi_daemon: halo.versi_daemon,
            setelan,
            profil,
            paket,
            keadaan,
            riwayat,
            node,
            situs,
            situs_peringatan: w.iter().map(klien::teks).collect(),
        })
    })();
    {
        let mut g = d.lock().unwrap();
        match hasil {
            Ok(m) => {
                g.tersambung = true;
                g.galat.clear();
                g.versi_daemon = m.versi_daemon;
                g.akar = paths::root().display().to_string();
                g.setelan = m.setelan;
                // Isian ComboBox profil dibangun ulang bila daftar paket atau
                // profilnya berubah (pindai ulang, profil diubah klien lain).
                if g.paket != m.paket || g.profil != m.profil {
                    g.sunting_untuk = None;
                }
                g.profil = m.profil;
                g.paket = m.paket;
                g.keadaan = Some(m.keadaan);
                g.node = m.node;
                g.situs = m.situs;
                g.situs_peringatan = m.situs_peringatan;
                let geser = g.geser_lokal;
                g.log = m.riwayat.iter().rev().take(BATAS_LOG).map(|b| baris_log(b, geser)).collect();
                if g.profil_pilih.is_none() {
                    g.profil_pilih = g.keadaan.as_ref().map(|k| k.profil_aktif.clone()).filter(|s| !s.is_empty());
                }
                if g.node_pilih.is_none() {
                    g.node_pilih = g.node.first().map(|n| n.0.path.clone());
                }
            }
            Err(e) => {
                g.tersambung = false;
                g.galat = e;
            }
        }
    }
    gambar_ulang(d);
}

fn muat_keluaran_node(d: &Bersama) {
    let Some(path) = d.lock().unwrap().node_pilih.clone() else { return };
    let d = d.clone();
    std::thread::spawn(move || {
        if let Ok(h) = klien::minta(Perintah::RiwayatNode { path: path.clone() }) {
            let baris: Vec<String> = serde_json::from_value(h.nilai).unwrap_or_default();
            let mut g = d.lock().unwrap();
            let n = baris.len().saturating_sub(BATAS_KELUARAN);
            g.keluaran.insert(path, baris[n..].to_vec());
        }
        gambar_ulang(&d);
    });
}

/// Halaman Log: daftar berkas di `<akar>/logs` (terbaru dulu) dan ekor isi
/// berkas yang dipilih. `daftar` = pindai ulang daftar berkasnya juga.
fn muat_log_di_latar(d: &Bersama, daftar: bool) {
    let d = d.clone();
    std::thread::spawn(move || {
        if daftar {
            let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(paths::logs())
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .filter_map(|e| {
                            let m = e.metadata().ok()?;
                            m.is_file().then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), e.path()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            v.sort_by(|a, b| b.0.cmp(&a.0));
            let mut g = d.lock().unwrap();
            g.log_berkas = v.into_iter().map(|x| x.1).collect();
            if g.log_pilih.as_ref().is_none_or(|p| !g.log_berkas.contains(p)) {
                g.log_pilih = g.log_berkas.first().cloned();
            }
        }
        let pilih = d.lock().unwrap().log_pilih.clone();
        let (isi, info) = match pilih {
            Some(p) => match baca_ekor(&p) {
                Ok((isi, ukuran)) => {
                    let info = format!("{} · {}", p.display(), ukuran_teks(ukuran));
                    (isi, info)
                }
                Err(e) => (Vec::new(), format!("{}: {e}", p.display())),
            },
            None => (Vec::new(), format!("Belum ada berkas log di {}", paths::logs().display())),
        };
        {
            let mut g = d.lock().unwrap();
            g.log_isi = isi;
            g.log_info = info;
        }
        gambar_ulang(&d);
    });
}

fn baca_ekor(p: &Path) -> std::io::Result<(Vec<String>, u64)> {
    let mut f = std::fs::File::open(p)?;
    let ukuran = f.metadata()?.len();
    let mulai = ukuran.saturating_sub(BATAS_BACA_LOG);
    f.seek(SeekFrom::Start(mulai))?;
    let mut b = Vec::new();
    f.take(BATAS_BACA_LOG).read_to_end(&mut b)?;
    let teks = String::from_utf8_lossy(&b);
    let mut baris: Vec<String> = teks.lines().map(|s| s.trim_end_matches('\r').to_string()).collect();
    // Baris pertama potongan tengah berkas hampir pasti terpotong.
    if mulai > 0 && !baris.is_empty() {
        baris.remove(0);
    }
    let n = baris.len().saturating_sub(BATAS_BARIS_LOG);
    Ok((baris.split_off(n), ukuran))
}

fn ukuran_teks(b: u64) -> String {
    if b >= 1024 * 1024 {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    } else if b >= 1024 {
        format!("{:.0} KB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

/// Satu sambungan panjang untuk kabar; putus -> tunggu, sambung, muat ulang.
fn dengar_di_latar(d: Bersama) {
    std::thread::spawn(move || loop {
        if d.lock().unwrap().keluar {
            return;
        }
        let alasan = klien::dengar(|k| tangani_kabar(&d, k));
        if d.lock().unwrap().keluar {
            return;
        }
        {
            let mut g = d.lock().unwrap();
            g.tersambung = false;
            g.galat = alasan;
        }
        gambar_ulang(&d);
        std::thread::sleep(Duration::from_secs(2));
        muat(&d);
    });
}

fn tangani_kabar(d: &Bersama, k: Kabar) {
    match k {
        Kabar::Status(s) => {
            if let Some(k) = d.lock().unwrap().keadaan.as_mut() {
                k.status = s;
            }
        }
        Kabar::Log(b) => {
            let mut g = d.lock().unwrap();
            let baris = baris_log(&b, g.geser_lokal);
            tambah_log(&mut g, baris);
        }
        Kabar::Node(st) => {
            if let Some(k) = d.lock().unwrap().keadaan.as_mut() {
                match k.node.iter_mut().find(|n| n.path.eq_ignore_ascii_case(&st.path)) {
                    Some(n) => *n = st,
                    None => k.node.push(st),
                }
            }
        }
        Kabar::NodeKeluaran { path, baris, pesan } => {
            let teks = pesan.as_ref().map(klien::teks).unwrap_or(baris);
            let mut g = d.lock().unwrap();
            let v = g.keluaran.entry(path).or_default();
            v.push(teks);
            if v.len() > BATAS_KELUARAN {
                let lebih = v.len() - BATAS_KELUARAN;
                v.drain(..lebih);
            }
        }
        Kabar::PerluMuatUlang | Kabar::ProfilDiubah => {
            muat_di_latar(d);
            return;
        }
        Kabar::Pamit(_) => {
            // Daemon berhenti (perintah keluar dari klien mana pun): UI ikut
            // keluar, sesuai PROTOKOL.md.
            d.lock().unwrap().keluar = true;
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
            return;
        }
    }
    gambar_ulang(d);
}

// ---------------------------------------------------------------- tampilan

fn gambar_ulang(d: &Bersama) {
    if GAMBAR_TERTUNDA.swap(true, Ordering::AcqRel) {
        return;
    }
    let d = d.clone();
    let _ = slint::invoke_from_event_loop(move || render_semua(&d));
}

fn render_semua(d: &Bersama) {
    GAMBAR_TERTUNDA.store(false, Ordering::Release);
    let Ok(mut g) = d.lock() else { return };
    TAMPILAN.with(|t| {
        let Ok(mut t) = t.try_borrow_mut() else { return };
        let Some(t) = t.as_mut() else { return };
        render_utama(&t.utama, &mut g);
        render_setelan(&t.setelan, &mut g);
        if let Some(b) = t.baki.as_mut() {
            b.perbarui(isi_menu(&g));
        }
    });
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn teks_model(v: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    model(v.into_iter().map(SharedString::from).collect())
}

/// Pasang model hanya bila isinya berubah. Gambar ulang terjadi tiap kabar
/// status/log; model baru setiap kali membuat ListView kembali ke atas dan
/// menutup ComboBox yang sedang terbuka.
fn pasang<T: Clone + PartialEq + 'static>(lama: ModelRc<T>, baru: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    let sama = lama.row_count() == baru.len() && baru.iter().enumerate().all(|(i, x)| lama.row_data(i).as_ref() == Some(x));
    if !sama {
        set(model(baru));
    }
}

fn pasang_teks(lama: ModelRc<SharedString>, baru: &[String], set: impl FnOnce(ModelRc<SharedString>)) {
    let sama = lama.row_count() == baru.len()
        && baru.iter().enumerate().all(|(i, s)| lama.row_data(i).is_some_and(|x| x.as_str() == s));
    if !sama {
        set(teks_model(baru.iter().cloned()));
    }
}

fn profil_aktif(g: &Data) -> Option<&Profile> {
    let k = g.keadaan.as_ref()?;
    g.profil.iter().find(|p| p.file_name == k.profil_aktif)
}

fn tema_angka(t: &str) -> i32 {
    match t {
        "terang" => 1,
        "gelap" => 2,
        _ => 0,
    }
}

/// Ringkasan status: (angka status, teks), sama dengan prototipe/UI WPF.
fn ringkasan(g: &Data) -> (i32, String) {
    let Some(k) = g.keadaan.as_ref().filter(|_| g.tersambung) else {
        return (4, "Tidak tersambung ke daemon".into());
    };
    let aktif = profil_aktif(g);
    let pakai_web = aktif.is_some_and(|p| p.pakai_web());
    let pakai_db = aktif.is_some_and(|p| p.pakai_mysql());
    let dipakai: Vec<ServiceState> =
        [(pakai_web, k.status.web), (pakai_db, k.status.db)].iter().filter(|x| x.0).map(|x| x.1).collect();
    let (st, t) = if dipakai.is_empty() {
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
    (st, t.into())
}

fn ada_yang_hidup(g: &Data) -> bool {
    g.tersambung && g.keadaan.as_ref().is_some_and(|k| k.status.web.hidup() || k.status.db.hidup())
}

fn cari_paket<'a>(paket: &'a [BinPackage], id: &str) -> Option<&'a BinPackage> {
    if id.is_empty() {
        return None;
    }
    paket.iter().find(|b| b.kunci() == id || b.id == id || b.path == id)
}

fn label_paket(paket: &[BinPackage], id: &str) -> String {
    if id.is_empty() {
        "(tidak dipakai)".into()
    } else {
        cari_paket(paket, id).map(|b| b.label()).unwrap_or_else(|| id.to_string())
    }
}

fn versi_paket(paket: &[BinPackage], id: &str) -> String {
    cari_paket(paket, id).map(|b| b.version.clone()).unwrap_or_else(|| id.to_string())
}

fn nama_db(paket: &[BinPackage], id: &str) -> &'static str {
    match cari_paket(paket, id) {
        Some(b) if b.id.to_lowercase().contains("mariadb") => "MariaDB",
        _ => "MySQL",
    }
}

fn nama_jenis(b: &BinPackage) -> &'static str {
    match b.kind {
        BinKind::Php => "PHP",
        BinKind::Apache => "Apache",
        BinKind::Nginx => "Nginx",
        BinKind::MySql if b.id.to_lowercase().contains("mariadb") => "MariaDB",
        BinKind::MySql => "MySQL",
        BinKind::Node => "Node",
    }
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

/// Alamat situs PHP, padanan `url_situs` daemon (Engine.SiteUrl C#), dengan
/// perbandingan jalur lewat Path (pemisah "/").
fn url_situs(aktif: Option<&Profile>, setelan: &Settings, s: &Site) -> Option<String> {
    let p = aktif?;
    let port = if p.http_port == 80 { String::new() } else { format!(":{}", p.http_port) };
    if setelan.auto_vhost {
        return Some(format!("http://{}{port}/", s.host_name));
    }
    let utama = PathBuf::from(situs::document_root(Some(p)));
    let rel = Path::new(&s.path).strip_prefix(&utama).ok()?;
    let bagian: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let rel = if bagian.is_empty() { String::new() } else { bagian.join("/") + "/" };
    Some(format!("http://localhost{port}/{rel}"))
}

/// Situs yang tampil di halaman Situs (sesudah saringan "Cari").
fn situs_tampil(g: &Data) -> Vec<&Site> {
    let cari = g.situs_cari.trim().to_lowercase();
    g.situs
        .iter()
        .filter(|s| {
            cari.is_empty() || s.host_name.to_lowercase().contains(&cari) || s.folder.to_lowercase().contains(&cari)
        })
        .collect()
}

/// Jalur dengan folder rumah disingkat "~".
fn singkat(p: &str) -> String {
    match std::env::var("HOME") {
        Ok(h) if !h.is_empty() && p.starts_with(&h) && p[h.len()..].starts_with('/') => format!("~{}", &p[h.len()..]),
        Ok(h) if !h.is_empty() && p == h => "~".into(),
        _ => p.to_string(),
    }
}

fn status_node<'a>(g: &'a Data, path: &str) -> Option<&'a StatusNode> {
    g.keadaan.as_ref()?.node.iter().find(|n| n.path.eq_ignore_ascii_case(path))
}

fn baris_node(g: &Data) -> Vec<NodeBaris> {
    g.node
        .iter()
        .map(|(a, kerangka)| {
            let st = status_node(g, &a.path);
            let berjalan = st.is_some_and(|s| s.berjalan);
            let url = st.filter(|s| s.berjalan).and_then(|s| s.url.clone()).unwrap_or_default();
            let mut rinci: Vec<String> = Vec::new();
            if !kerangka.is_empty() {
                rinci.push(kerangka.clone());
            }
            rinci.push(format!("{} run {}", a.manager, a.script));
            if !berjalan {
                rinci.push("berhenti".into());
            }
            NodeBaris {
                nama: nama_node(a).into(),
                rinci: rinci.join(" · ").into(),
                url: url.into(),
                berjalan,
            }
        })
        .collect()
}

fn nama_node(a: &NodeApp) -> String {
    if a.name.trim().is_empty() {
        nama_folder(&a.path)
    } else {
        a.name.clone()
    }
}

fn baris_situs(g: &Data, s: &Site) -> SitusBaris {
    let url = url_situs(profil_aktif(g), &g.setelan, s).unwrap_or_default();
    SitusBaris {
        nama: s.host_name.clone().into(),
        url: url.into(),
        folder: singkat(&s.path).into(),
        hosts: if s.in_hosts { "Aktif" } else { "Belum" }.into(),
        di_hosts: s.in_hosts,
    }
}

fn render_utama(ui: &Utama, g: &mut Data) {
    ui.set_tema(tema_angka(&g.setelan.tema));
    ui.set_halaman(g.halaman);
    ui.set_tersambung(g.tersambung);
    ui.set_sibuk(g.sibuk);
    // Versi Phoron untuk macOS punya nomor sendiri (Cargo.toml crate ini),
    // terpisah dari versi Windows di phoron_inti::VERSI.
    let mut kaki = format!("Phoron {} · {}", env!("CARGO_PKG_VERSION"), sistem::nama_arsitektur());
    if g.brew.is_some() {
        kaki.push_str("\nPaket dari Homebrew");
    }
    ui.set_versi_teks(kaki.into());

    let (st, ringkas) = ringkasan(g);
    ui.set_status_ringkas(st);
    ui.set_ringkas(ringkas.into());
    ui.set_ada_yang_hidup(ada_yang_hidup(g));
    pasang_teks(ui.get_log(), &g.log, |m| ui.set_log(m));
    let nama: Vec<String> = g.profil.iter().map(|p| p.name.clone()).collect();
    pasang_teks(ui.get_profil_nama(), &nama, |m| ui.set_profil_nama(m));

    // --- Beranda
    let node = baris_node(g);
    let jalan = node.iter().filter(|n| n.berjalan).count();
    ui.set_node_ringkas(if node.is_empty() { String::new() } else { format!("{jalan} dari {} berjalan", node.len()) }.into());
    let terakhir: Vec<SitusBaris> = g
        .setelan
        .situs_terakhir
        .iter()
        .filter_map(|p| g.situs.iter().find(|s| s.path.eq_ignore_ascii_case(p)))
        .map(|s| baris_situs(g, s))
        .filter(|s| !s.url.is_empty())
        .take(SITUS_TERAKHIR)
        .collect();
    pasang(ui.get_situs_terakhir(), terakhir, |m| ui.set_situs_terakhir(m));

    let aktif = profil_aktif(g).cloned();
    match g.keadaan.clone().filter(|_| g.tersambung) {
        None => {
            ui.set_ringkas_rinci(g.galat.clone().into());
            pasang(ui.get_kartu(), Vec::new(), |m| ui.set_kartu(m));
            ui.set_peringatan("".into());
        }
        Some(k) => {
            if g.indeks_untuk.as_deref() != Some(k.profil_aktif.as_str()) {
                if let Some(i) = g.profil.iter().position(|p| p.file_name == k.profil_aktif) {
                    ui.set_profil_index(i as i32);
                }
                g.indeks_untuk = Some(k.profil_aktif.clone());
            }
            let mut rinci = format!(
                "Profil {} · {} situs PHP · {} proyek Node · daemon {}",
                aktif.as_ref().map(|p| p.name.as_str()).unwrap_or("(belum ada)"),
                g.situs.len(),
                g.node.len(),
                g.versi_daemon
            );
            rinci.push_str(&format!(" · {}", singkat(&g.akar)));
            ui.set_ringkas_rinci(rinci.into());
            let kartu = match &aktif {
                Some(p) => kartu_layanan(p, &g.paket, &k),
                None => Vec::new(),
            };
            pasang(ui.get_kartu(), kartu, |m| ui.set_kartu(m));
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
    }

    // --- Situs
    let tampil: Vec<SitusBaris> = situs_tampil(g).into_iter().map(|s| baris_situs(g, s)).collect();
    let pilih = g
        .situs_pilih
        .as_ref()
        .and_then(|p| situs_tampil(g).iter().position(|s| &s.path == p))
        .map(|i| i as i32)
        .unwrap_or(-1);
    pasang(ui.get_situs(), tampil, |m| ui.set_situs(m));
    ui.set_situs_pilih(pilih);
    let akar = situs::roots(aktif.as_ref());
    let akar_teks: Vec<String> = akar
        .iter()
        .enumerate()
        .map(|(i, r)| if i == 0 { format!("{}  (akar utama, dilayani http://localhost)", singkat(r)) } else { singkat(r) })
        .collect();
    ui.set_situs_akar(akar_teks.join("\n").into());
    ui.set_situs_belum_hosts(g.setelan.auto_vhost && g.situs.iter().any(|s| !s.in_hosts));
    let mut catatan = g.situs_peringatan.clone();
    if !g.setelan.auto_vhost && g.situs.len() > 1 {
        catatan.push(
            "Alamat .test mati: hanya situs di akar utama yang terjangkau (http://localhost/<folder>/). Nyalakan di Pengaturan."
                .into(),
        );
    }
    ui.set_situs_catatan(catatan.join("\n").into());

    // --- Node
    let ni = g.node_pilih.as_ref().and_then(|p| g.node.iter().position(|n| &n.0.path == p));
    let beranda: Vec<NodeBaris> = node.iter().take(NODE_BERANDA).cloned().collect();
    pasang(ui.get_node_beranda(), beranda, |m| ui.set_node_beranda(m));
    pasang(ui.get_node(), node, |m| ui.set_node(m));
    ui.set_node_pilih(ni.map(|i| i as i32).unwrap_or(-1));
    if let Some((a, kerangka)) = ni.and_then(|i| g.node.get(i)) {
        ui.set_node_judul(nama_node(a).into());
        let mut info = vec![singkat(&a.path), format!("{} run {}", a.manager, a.script)];
        if !kerangka.is_empty() {
            info.push(format!("Kerangka: {kerangka}"));
        }
        if a.port > 0 {
            info.push(format!("Port tetap: {}", a.port));
        }
        if let Some(st) = status_node(g, &a.path) {
            if let Some(u) = st.url.as_ref().filter(|_| st.berjalan) {
                info.push(format!("Alamat: {u}"));
            }
            if let Some(pb) = st.port_bentrok {
                info.push(format!("Port {pb} dipakai proses lain pada jalan terakhir."));
            }
        }
        ui.set_node_info(info.join("\n").into());
        let kosong = Vec::new();
        let keluaran = g.keluaran.get(&a.path).unwrap_or(&kosong);
        pasang_teks(ui.get_node_keluaran(), keluaran, |m| ui.set_node_keluaran(m));
    } else {
        pasang_teks(ui.get_node_keluaran(), &[], |m| ui.set_node_keluaran(m));
    }

    // --- Basis data
    let (db_kartu, dipakai, port) = match (&aktif, &g.keadaan) {
        (Some(p), Some(k)) => (
            Kartu {
                judul: nama_db(&g.paket, &p.mysql_id).into(),
                versi: label_paket(&g.paket, &p.mysql_id).into(),
                sub: format!("Port {}", p.mysql_port).into(),
                status: angka(k.status.db),
                status_teks: k
                    .status
                    .galat_db
                    .as_ref()
                    .map(klien::teks)
                    .unwrap_or_else(|| nama_status(k.status.db).into())
                    .into(),
            },
            p.pakai_mysql(),
            p.mysql_port,
        ),
        _ => (
            Kartu { judul: "MySQL".into(), versi: "-".into(), status_teks: "Tidak tersambung".into(), ..Kartu::default() },
            false,
            3306,
        ),
    };
    ui.set_db_kartu(db_kartu);
    ui.set_db_dipakai(dipakai);
    ui.set_db_host("127.0.0.1".into());
    ui.set_db_port(port.to_string().into());
    let pengguna = if g.setelan.db_pengguna.is_empty() { "root".to_string() } else { g.setelan.db_pengguna.clone() };
    ui.set_db_pengguna(pengguna.clone().into());
    let klien_mysql = aktif
        .as_ref()
        .and_then(|p| cari_paket(&g.paket, &p.mysql_id))
        .map(|b| Path::new(&b.path).join("bin").join("mysql"))
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mysql".into());
    ui.set_db_perintah(format!("{klien_mysql} -h 127.0.0.1 -P {port} -u {pengguna} -p").into());

    // --- Profil
    render_profil(ui, g);

    // --- Versi
    let mut paket: Vec<&BinPackage> = g.paket.iter().collect();
    paket.sort_by_key(|b| (b.kind as u8, std::cmp::Reverse(b.parsed())));
    let paket: Vec<PaketBaris> = paket
        .iter()
        .map(|b| PaketBaris { jenis: nama_jenis(b).into(), versi: b.label().into(), jalur: singkat(&b.path).into() })
        .collect();
    pasang(ui.get_paket(), paket, |m| ui.set_paket(m));
    ui.set_paket_petunjuk(petunjuk_paket(g).into());

    // --- Log
    if g.log_untuk.as_ref() != Some(&g.log_berkas) {
        ui.set_log_berkas(teks_model(
            g.log_berkas.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
        ));
        g.log_untuk = Some(g.log_berkas.clone());
    }
    let li = g.log_pilih.as_ref().and_then(|p| g.log_berkas.iter().position(|x| x == p));
    ui.set_log_idx(li.map(|i| i as i32).unwrap_or(-1));
    pasang_teks(ui.get_log_isi(), &g.log_isi, |m| ui.set_log_isi(m));
    ui.set_log_info(g.log_info.clone().into());
}

fn kartu_layanan(p: &Profile, paket: &[BinPackage], k: &Keadaan) -> Vec<Kartu> {
    let nama_web = if p.web_server == "nginx" { "Nginx" } else { "Apache" };
    let galat = |g: &Option<phoron_inti::protokol::Pesan>| g.as_ref().map(klien::teks);
    let php = Kartu {
        judul: "PHP".into(),
        versi: label_paket(paket, &p.php_id).into(),
        sub: format!("{} ekstensi aktif · lewat {nama_web}", p.php_extensions.len()).into(),
        status: if p.pakai_web() { angka(k.status.web) } else { 0 },
        status_teks: nama_status(k.status.web).into(),
    };
    let web = Kartu {
        judul: nama_web.into(),
        versi: label_paket(paket, p.web_id()).into(),
        sub: format!("port {} · {}", p.http_port, p.https_port).into(),
        status: angka(k.status.web),
        status_teks: galat(&k.status.galat_web).unwrap_or_else(|| nama_status(k.status.web).into()).into(),
    };
    let db = Kartu {
        judul: nama_db(paket, &p.mysql_id).into(),
        versi: label_paket(paket, &p.mysql_id).into(),
        sub: format!("port {}", p.mysql_port).into(),
        status: angka(k.status.db),
        status_teks: galat(&k.status.galat_db).unwrap_or_else(|| nama_status(k.status.db).into()).into(),
    };
    vec![php, web, db]
}

/// Petunjuk halaman Versi: jenis yang belum terdeteksi + perintah brew.
fn petunjuk_paket(g: &Data) -> String {
    let ada = |k: BinKind| g.paket.iter().any(|b| b.kind == k);
    let kurang: Vec<(&str, &str)> =
        [(BinKind::Php, "PHP", "php"), (BinKind::Apache, "Apache", "httpd"), (BinKind::MySql, "MySQL", "mysql")]
            .into_iter()
            .filter(|x| !ada(x.0))
            .map(|x| (x.1, x.2))
            .collect();
    if kurang.is_empty() {
        return String::new();
    }
    let mut t = format!(
        "Belum terdeteksi: {}.\n",
        kurang.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")
    );
    match &g.brew {
        Some(_) => t.push_str(&format!(
            "Pasang lewat Homebrew, lalu tekan Pindai ulang:\n  brew install {}\n",
            kurang.iter().map(|x| x.1).collect::<Vec<_>>().join(" ")
        )),
        None => t.push_str("Homebrew belum terpasang. Pasang dulu dari https://brew.sh, lalu:\n  brew install httpd php mysql\n"),
    }
    t.push_str(&format!(
        "Sumber paket sekarang: {} (ubah di Pengaturan > Paket).",
        if g.setelan.bin_roots.is_empty() { "(kosong)".to_string() } else { g.setelan.bin_roots.join("; ") }
    ));
    t
}

fn render_profil(ui: &Utama, g: &mut Data) {
    let aktif_file = g.keadaan.as_ref().map(|k| k.profil_aktif.clone()).unwrap_or_default();
    let baris: Vec<ProfilBaris> = g
        .profil
        .iter()
        .map(|p| ProfilBaris {
            nama: p.name.clone().into(),
            rinci: rinci_profil(p, &g.paket).into(),
            aktif: p.file_name == aktif_file,
        })
        .collect();
    pasang(ui.get_profil(), baris, |m| ui.set_profil(m));
    let pi = g.profil_pilih.as_ref().and_then(|f| g.profil.iter().position(|p| &p.file_name == f));
    ui.set_profil_pilih(pi.map(|i| i as i32).unwrap_or(-1));
    let Some(p) = pi.and_then(|i| g.profil.get(i)).cloned() else { return };
    ui.set_profil_info(
        format!(
            "Port HTTP {} · HTTPS {} · MySQL {} · berkas profiles/{}.ini",
            p.http_port, p.https_port, p.mysql_port, p.file_name
        )
        .into(),
    );
    if g.sunting_untuk.as_deref() == Some(p.file_name.as_str()) {
        return;
    }

    // Pilihan dari paket terdeteksi. Id profil yang tidak ada di daftar
    // (paketnya dihapus) tetap jadi pilihan supaya Simpan tidak membuangnya.
    let mut nilai_php = vec![String::new()];
    let mut teks_php = vec!["(tidak dipakai)".to_string()];
    let mut nilai_web = vec![(String::new(), String::new())];
    let mut teks_web = vec!["(tidak dipakai)".to_string()];
    let mut nilai_db = vec![String::new()];
    let mut teks_db = vec!["(tidak dipakai)".to_string()];
    for b in &g.paket {
        match b.kind {
            BinKind::Php => {
                nilai_php.push(b.nilai_simpan().to_string());
                teks_php.push(format!("PHP {}", b.label()));
            }
            BinKind::Apache => {
                nilai_web.push(("apache".into(), b.nilai_simpan().to_string()));
                teks_web.push(format!("Apache {}", b.label()));
            }
            BinKind::Nginx => {
                nilai_web.push(("nginx".into(), b.nilai_simpan().to_string()));
                teks_web.push(format!("Nginx {}", b.label()));
            }
            BinKind::MySql => {
                nilai_db.push(b.nilai_simpan().to_string());
                teks_db.push(format!("{} {}", nama_jenis(b), b.label()));
            }
            BinKind::Node => {}
        }
    }
    let cocok = |id: &str, nilai: &str| -> bool {
        !id.is_empty() && (id == nilai || cari_paket(&g.paket, id).is_some_and(|b| b.nilai_simpan() == nilai))
    };
    let indeks = |nilai: &mut Vec<String>, teks: &mut Vec<String>, id: &str| -> i32 {
        if id.is_empty() {
            return 0;
        }
        if let Some(i) = nilai.iter().position(|n| cocok(id, n)) {
            return i as i32;
        }
        nilai.push(id.to_string());
        teks.push(format!("{id} (tidak terdeteksi)"));
        (nilai.len() - 1) as i32
    };
    let php_idx = indeks(&mut nilai_php, &mut teks_php, &p.php_id);
    let db_idx = indeks(&mut nilai_db, &mut teks_db, &p.mysql_id);
    let server = if p.web_server == "nginx" { "nginx" } else { "apache" };
    let web_id = p.web_id().to_string();
    let web_idx = if web_id.is_empty() {
        0
    } else if let Some(i) = nilai_web.iter().position(|(s, n)| s == server && cocok(&web_id, n)) {
        i as i32
    } else {
        nilai_web.push((server.to_string(), web_id.clone()));
        teks_web.push(format!("{web_id} (tidak terdeteksi)"));
        (nilai_web.len() - 1) as i32
    };

    ui.set_php_pilihan(teks_model(teks_php));
    ui.set_web_pilihan(teks_model(teks_web));
    ui.set_db_pilihan(teks_model(teks_db));
    ui.set_php_idx(php_idx);
    ui.set_web_idx(web_idx);
    ui.set_db_idx(db_idx);
    g.pilihan_php = nilai_php;
    g.pilihan_web = nilai_web;
    g.pilihan_db = nilai_db;
    g.sunting_untuk = Some(p.file_name.clone());
}

fn rinci_profil(p: &Profile, paket: &[BinPackage]) -> String {
    let mut v = Vec::new();
    if !p.php_id.is_empty() {
        v.push(format!("PHP {}", versi_paket(paket, &p.php_id)));
    }
    if p.pakai_web() {
        let n = if p.web_server == "nginx" { "Nginx" } else { "Apache" };
        v.push(format!("{n} {}", versi_paket(paket, p.web_id())));
    }
    if p.pakai_mysql() {
        v.push(format!("{} {}", nama_db(paket, &p.mysql_id), versi_paket(paket, &p.mysql_id)));
    }
    if v.is_empty() {
        "(tanpa layanan)".into()
    } else {
        v.join(" · ")
    }
}

fn render_setelan(ui: &Pengaturan, g: &mut Data) {
    ui.set_tema(tema_angka(&g.setelan.tema));
    ui.set_tersambung(g.tersambung);
    ui.set_buka_saat_login(g.login_aktif);
    ui.set_nyala_otomatis(g.setelan.auto_start_services);
    ui.set_alamat_test(g.setelan.auto_vhost);
    ui.set_akses_jaringan(g.setelan.akses_jaringan);
    ui.set_mysql_cepat(g.setelan.mysql_cepat);
    // Isian teks hanya ditimpa bila nilai tersimpannya berubah, bukan tiap
    // kabar status (orang mungkin sedang mengetik).
    let sumber = g.setelan.bin_roots.join(";");
    if g.sumber_untuk.as_deref() != Some(sumber.as_str()) {
        ui.set_sumber_paket(sumber.clone().into());
        g.sumber_untuk = Some(sumber);
    }
    ui.set_brew_terdeteksi(g.brew.clone().unwrap_or_default().into());
    let pesan = if g.tersambung { g.pesan_setelan.clone() } else { format!("Tidak tersambung ke daemon: {}", g.galat) };
    ui.set_pesan(pesan.into());
    ui.set_akar(singkat(&g.akar).into());
}

fn isi_menu(g: &Data) -> IsiMenu {
    let (status, ringkas) = ringkasan(g);
    let aktif = profil_aktif(g);
    let rinci = match aktif {
        Some(p) if g.tersambung => {
            let jalan = g.keadaan.as_ref().map_or(0, |k| k.node.iter().filter(|n| n.berjalan).count());
            format!("Profil {} · {} situs · {} proyek Node berjalan", p.name, g.situs.len(), jalan)
        }
        _ if !g.tersambung => g.galat.clone(),
        _ => String::new(),
    };
    let mut versi = Vec::new();
    if let Some(p) = aktif.filter(|_| g.tersambung) {
        if p.pakai_web() {
            let n = if p.web_server == "nginx" { "Nginx" } else { "Apache" };
            versi.push((format!("{n} {}", versi_paket(&g.paket, p.web_id())), format!(":{} · :{}", p.http_port, p.https_port)));
        }
        if !p.php_id.is_empty() {
            versi.push((format!("PHP {}", versi_paket(&g.paket, &p.php_id)), String::new()));
        }
        if p.pakai_mysql() {
            versi.push((
                format!("{} {}", nama_db(&g.paket, &p.mysql_id), versi_paket(&g.paket, &p.mysql_id)),
                format!(":{}", p.mysql_port),
            ));
        }
    }
    let aktif_file = g.keadaan.as_ref().map(|k| k.profil_aktif.as_str()).unwrap_or("");
    IsiMenu {
        status,
        ringkas,
        rinci,
        tersambung: g.tersambung,
        sibuk: g.sibuk,
        ada_yang_hidup: ada_yang_hidup(g),
        versi,
        profil: g
            .profil
            .iter()
            .map(|p| ProfilMenu {
                nama: format!("{} ({})", p.name, rinci_profil(p, &g.paket)),
                file: p.file_name.clone(),
                aktif: p.file_name == aktif_file,
            })
            .collect(),
        situs: g
            .situs
            .iter()
            .map(|s| SitusMenu {
                nama: s.host_name.clone(),
                url: url_situs(aktif, &g.setelan, s).unwrap_or_default(),
                path: s.path.clone(),
            })
            .collect(),
        node: g
            .node
            .iter()
            .map(|(a, _)| {
                let st = status_node(g, &a.path);
                NodeMenu {
                    nama: nama_node(a),
                    path: a.path.clone(),
                    rinci: st.filter(|s| s.berjalan).and_then(|s| s.url.clone()).unwrap_or_default(),
                    berjalan: st.is_some_and(|s| s.berjalan),
                }
            })
            .collect(),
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
    format!("{:02}.{:02}.{:02}", s / 3600, (s / 60) % 60, s % 60)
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

//! Menu bar Phoron (padanan ikon baki Windows): ikon + titik status, dan
//! menu aksi harian. Dibuat dengan crate `tray-icon` (NSStatusItem + NSMenu
//! lewat `muda`).
//!
//! Aturan AppKit: semua objek di sini hanya boleh disentuh di utas utama
//! (event loop Slint). `Baki` disimpan di thread_local milik aplikasi.rs dan
//! dibuat SESUDAH event loop berjalan (NSApplication sudah ada).
//!
//! Klik butir menu tidak memanggil apa pun langsung: muda mengirim
//! `MenuEvent` ke kanal globalnya, dan aplikasi.rs membacanya dengan timer
//! lalu memetakan id ke `Aksi` lewat [`Baki::aksi`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// Penghitung id butir menu, naik terus selama aplikasi hidup.
static ID_MENU: AtomicU64 = AtomicU64::new(1);

/// Batas butir per submenu: menu yang lebih panjang dari layar tidak terpakai.
const BATAS_SITUS: usize = 15;

#[derive(Debug, Clone, PartialEq)]
pub enum Aksi {
    Daya(bool),
    Profil(String),
    /// URL situs; `path` = folder situs PHP untuk `catat_situs_dibuka`.
    BukaUrl { url: String, path: Option<String> },
    NodeJalankan(String),
    NodeHentikan(String),
    BukaPhoron,
    BukaHalaman(i32),
    Pengaturan,
    Keluar,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProfilMenu {
    pub nama: String,
    pub file: String,
    pub aktif: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SitusMenu {
    pub nama: String,
    pub url: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct NodeMenu {
    pub nama: String,
    pub path: String,
    pub rinci: String,
    pub berjalan: bool,
}

/// Isi menu yang diturunkan dari keadaan. Menu dibangun ulang hanya bila isi
/// ini berubah.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct IsiMenu {
    /// 0 berhenti, 1 proses, 2 jalan, 4 gagal (sama dengan Kartu di UI).
    pub status: i32,
    pub ringkas: String,
    pub rinci: String,
    pub tersambung: bool,
    pub sibuk: bool,
    pub ada_yang_hidup: bool,
    /// "Apache 2.4.62", ":80 · :443"
    pub versi: Vec<(String, String)>,
    pub profil: Vec<ProfilMenu>,
    pub situs: Vec<SitusMenu>,
    pub node: Vec<NodeMenu>,
}

pub struct Baki {
    ikon: TrayIcon,
    isi: Option<IsiMenu>,
    aksi: HashMap<MenuId, Aksi>,
    gelap: bool,
    status_ikon: i32,
}

impl Baki {
    pub fn baru(gelap: bool) -> Result<Baki, String> {
        let ikon = TrayIconBuilder::new()
            .with_icon(gambar_ikon(0, gelap))
            .with_tooltip("Phoron")
            .with_menu_on_left_click(true)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Baki { ikon, isi: None, aksi: HashMap::new(), gelap, status_ikon: 0 })
    }

    pub fn aksi(&self, id: &MenuId) -> Option<Aksi> {
        self.aksi.get(id).cloned()
    }

    /// Paksa menu dibangun ulang pada `perbarui` berikutnya.
    pub fn lupakan_isi(&mut self) {
        self.isi = None;
    }

    /// Tampilan gelap/terang sistem berganti: warna huruf ikon ikut.
    pub fn atur_gelap(&mut self, gelap: bool) {
        if gelap != self.gelap {
            self.gelap = gelap;
            let _ = self.ikon.set_icon(Some(gambar_ikon(self.status_ikon, gelap)));
        }
    }

    pub fn perbarui(&mut self, isi: IsiMenu) {
        if isi.status != self.status_ikon {
            self.status_ikon = isi.status;
            let _ = self.ikon.set_icon(Some(gambar_ikon(isi.status, self.gelap)));
        }
        if self.isi.as_ref() == Some(&isi) {
            return;
        }
        let _ = self.ikon.set_tooltip(Some(format!("Phoron - {}", isi.ringkas)));
        let (menu, aksi) = bangun_menu(&isi);
        self.ikon.set_menu(Some(Box::new(menu)));
        self.aksi = aksi;
        self.isi = Some(isi);
    }
}

fn bangun_menu(isi: &IsiMenu) -> (Menu, HashMap<MenuId, Aksi>) {
    let menu = Menu::new();
    let mut aksi: HashMap<MenuId, Aksi> = HashMap::new();
    // Id unik lintas pembangunan (penghitung global, bukan per menu): klik
    // dari menu lama yang masih terbuka, atau yang belum dikuras timer, tidak
    // boleh terpetakan ke aksi butir baru - id lama tidak ada di peta baru,
    // jadi `Baki::aksi` mengembalikan None dan klik itu diabaikan.
    let id = |a: Aksi, aksi: &mut HashMap<MenuId, Aksi>| -> MenuId {
        let n = ID_MENU.fetch_add(1, Ordering::Relaxed);
        let i = MenuId::new(format!("phoron-{n}"));
        aksi.insert(i.clone(), a);
        i
    };
    let teks = |t: &str| MenuItem::new(t, false, None);
    let pemisah = PredefinedMenuItem::separator;
    let cmd = |c: Code| Some(Accelerator::new(Modifiers::META, c));

    let mut butir: Vec<Box<dyn IsMenuItem>> = Vec::new();

    // --- status ringkas + Hentikan/Nyalakan semua
    butir.push(Box::new(teks(&isi.ringkas)));
    if !isi.rinci.is_empty() {
        butir.push(Box::new(teks(&isi.rinci)));
    }
    if isi.tersambung {
        let (label, a) = if isi.ada_yang_hidup {
            ("Hentikan semua", Aksi::Daya(false))
        } else {
            ("Nyalakan semua", Aksi::Daya(true))
        };
        butir.push(Box::new(MenuItem::with_id(id(a, &mut aksi), label, !isi.sibuk, None)));
    }

    // --- versi layanan profil aktif
    if !isi.versi.is_empty() {
        butir.push(Box::new(pemisah()));
        for (nama, ket) in &isi.versi {
            let t = if ket.is_empty() { nama.clone() } else { format!("{nama}    {ket}") };
            butir.push(Box::new(teks(&t)));
        }
    }

    // --- profil (centang = aktif, klik = switch)
    if !isi.profil.is_empty() {
        butir.push(Box::new(pemisah()));
        butir.push(Box::new(teks("Profil")));
        for p in &isi.profil {
            let i = id(Aksi::Profil(p.file.clone()), &mut aksi);
            butir.push(Box::new(CheckMenuItem::with_id(i, &p.nama, isi.tersambung && !isi.sibuk, p.aktif, None)));
        }
    }

    // --- situs
    if isi.tersambung {
        butir.push(Box::new(pemisah()));
        let sub = Submenu::new("Situs", true);
        if isi.situs.is_empty() {
            let _ = sub.append(&teks("(belum ada situs)"));
        }
        for s in isi.situs.iter().take(BATAS_SITUS) {
            let a = Aksi::BukaUrl { url: s.url.clone(), path: Some(s.path.clone()) };
            let _ = sub.append(&MenuItem::with_id(id(a, &mut aksi), &s.nama, !s.url.is_empty(), None));
        }
        let _ = sub.append(&pemisah());
        let _ = sub.append(&MenuItem::with_id(id(Aksi::BukaHalaman(1), &mut aksi), "Semua situs...", true, None));
        butir.push(Box::new(sub));

        // --- Node (jalankan/hentikan)
        let sub = Submenu::new("Node", true);
        if isi.node.is_empty() {
            let _ = sub.append(&teks("(belum ada proyek)"));
        }
        for p in &isi.node {
            let (a, label) = if p.berjalan {
                (Aksi::NodeHentikan(p.path.clone()), format!("Hentikan {}", p.nama))
            } else {
                (Aksi::NodeJalankan(p.path.clone()), format!("Jalankan {}", p.nama))
            };
            let label = if p.rinci.is_empty() { label } else { format!("{label}  ({})", p.rinci) };
            let _ = sub.append(&CheckMenuItem::with_id(id(a, &mut aksi), &label, true, p.berjalan, None));
        }
        let _ = sub.append(&pemisah());
        let _ = sub.append(&MenuItem::with_id(id(Aksi::BukaHalaman(2), &mut aksi), "Kelola proyek...", true, None));
        butir.push(Box::new(sub));
    }

    // --- jendela dan keluar
    butir.push(Box::new(pemisah()));
    butir.push(Box::new(MenuItem::with_id(id(Aksi::BukaPhoron, &mut aksi), "Buka Phoron", true, cmd(Code::KeyO))));
    butir.push(Box::new(MenuItem::with_id(id(Aksi::Pengaturan, &mut aksi), "Pengaturan...", true, cmd(Code::Comma))));
    butir.push(Box::new(pemisah()));
    butir.push(Box::new(MenuItem::with_id(id(Aksi::Keluar, &mut aksi), "Keluar Phoron", true, cmd(Code::KeyQ))));

    let rujukan: Vec<&dyn IsMenuItem> = butir.iter().map(|b| b.as_ref()).collect();
    let _ = menu.append_items(&rujukan);
    (menu, aksi)
}

// ------------------------------------------------------------------ ikon

/// Ukuran ikon dalam piksel: 22 pt (tinggi maksimum tray-icon) x 2 untuk
/// layar Retina. Digambar sendiri (tanpa dekoder PNG): kotak membulat
/// berhuruf "P" seperti mockup, dan titik status di pojok kanan bawah.
const SISI: u32 = 44;

/// Ikon tidak dijadikan template (template = satu warna, titik status
/// kehilangan warnanya), jadi warna hurufnya mengikuti tampilan gelap/terang
/// sistem. Catatan: menu bar yang ikut warna wallpaper (macOS 11+) bisa
/// berbeda dari tampilan sistem; kasus itu tidak terdeteksi di sini.
fn gambar_ikon(status: i32, gelap: bool) -> Icon {
    let huruf: [u8; 3] = if gelap { [245, 245, 247] } else { [29, 29, 31] };
    let titik: [u8; 3] = match status {
        2 => [31, 157, 85],
        4 => [214, 69, 69],
        1 | 3 => [217, 162, 27],
        _ => [154, 156, 161],
    };
    let s = SISI as f32 / 22.0; // satuan desain 22 x 22
    let mut rgba = vec![0u8; (SISI * SISI * 4) as usize];
    for y in 0..SISI {
        for x in 0..SISI {
            let p = ((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
            // Kotak membulat (3,3)-(17,17), sudut 3.5, garis 1.5.
            let kotak = garis(jarak_kotak(p, (10.0, 10.0), (7.0, 7.0), 3.5), 1.5, s);
            // Huruf P: batang + mangkuk setengah lingkaran.
            let batang = garis(jarak_ruas(p, (8.0, 14.0), (8.0, 6.5)), 1.5, s);
            let atas = garis(jarak_ruas(p, (8.0, 6.5), (10.5, 6.5)), 1.5, s);
            let bawah = garis(jarak_ruas(p, (8.0, 11.0), (10.5, 11.0)), 1.5, s);
            let mangkuk = garis(jarak_busur_kanan(p, (10.5, 8.75), 2.25), 1.5, s);
            let mut a_huruf = kotak.max(batang).max(atas).max(bawah).max(mangkuk);
            // Titik status di (17,17) dengan celah bening di sekelilingnya.
            let d_titik = panjang((p.0 - 17.0, p.1 - 17.0));
            let a_titik = ((3.2 - d_titik) * s + 0.5).clamp(0.0, 1.0);
            let celah = ((d_titik - 4.6) * s + 0.5).clamp(0.0, 1.0);
            a_huruf *= celah;
            let i = ((y * SISI + x) * 4) as usize;
            let a = a_titik + a_huruf * (1.0 - a_titik);
            if a > 0.0 {
                for k in 0..3 {
                    let c = (titik[k] as f32 * a_titik + huruf[k] as f32 * a_huruf * (1.0 - a_titik)) / a;
                    rgba[i + k] = c.round().clamp(0.0, 255.0) as u8;
                }
                rgba[i + 3] = (a * 255.0).round() as u8;
            }
        }
    }
    Icon::from_rgba(rgba, SISI, SISI).expect("ukuran ikon sah")
}

fn panjang(v: (f32, f32)) -> f32 {
    (v.0 * v.0 + v.1 * v.1).sqrt()
}

/// Liputan garis setebal `tebal` (satuan desain) dari jarak ke pusat garis,
/// dihaluskan satu piksel.
fn garis(jarak: f32, tebal: f32, s: f32) -> f32 {
    ((tebal / 2.0 - jarak) * s + 0.5).clamp(0.0, 1.0)
}

/// Jarak bertanda ke tepi kotak membulat; dipakai nilai mutlaknya (garis).
fn jarak_kotak(p: (f32, f32), c: (f32, f32), h: (f32, f32), r: f32) -> f32 {
    let q = ((p.0 - c.0).abs() - h.0 + r, (p.1 - c.1).abs() - h.1 + r);
    let luar = panjang((q.0.max(0.0), q.1.max(0.0)));
    let dalam = q.0.max(q.1).min(0.0);
    (luar + dalam - r).abs()
}

fn jarak_ruas(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let ab = (b.0 - a.0, b.1 - a.1);
    let ap = (p.0 - a.0, p.1 - a.1);
    let t = ((ap.0 * ab.0 + ap.1 * ab.1) / (ab.0 * ab.0 + ab.1 * ab.1)).clamp(0.0, 1.0);
    panjang((ap.0 - ab.0 * t, ap.1 - ab.1 * t))
}

/// Jarak ke setengah lingkaran kanan (pusat `c`, jari-jari `r`).
fn jarak_busur_kanan(p: (f32, f32), c: (f32, f32), r: f32) -> f32 {
    if p.0 >= c.0 {
        (panjang((p.0 - c.0, p.1 - c.1)) - r).abs()
    } else {
        panjang((p.0 - c.0, p.1 - (c.1 - r))).min(panjang((p.0 - c.0, p.1 - (c.1 + r))))
    }
}

//! Fitur dari ProcessJob.cs - Job Object: anak proses ikut mati bersama Phoron.
//!
//! Semua proses anak (httpd, mysqld, php-cgi, node) diikat ke satu Job Object
//! milik daemon dengan `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. Begitu daemon
//! berakhir - dengan cara apa pun, termasuk dihentikan paksa Task Manager atau
//! ditutup pemasang - Windows menutup handle job itu dan ikut mematikan seluruh
//! anggotanya.
//!
//! Daftar periksa (pelajaran dari versi C#):
//! - Tanpa job, anak jadi yatim dan tetap memegang port 80/3306 tanpa ada
//!   jendela yang mengaku memilikinya. Kasus nyatanya: pemasang menutup Phoron,
//!   penutupan dibatalkan "mengecil ke baki", pemasang lalu menghentikan
//!   prosesnya, dan pembersihan normal tidak sempat berjalan. Uji:
//!   `menutup_job_mematikan_anak_dan_cucu`.
//! - Job TANPA nama: hanya proses ini yang memegangnya, jadi dua salinan
//!   Phoron tidak saling membunuh anak masing-masing. Uji:
//!   `dua_job_tidak_saling_mematikan`.
//! - Kegagalan membuat atau mengikat job didiamkan: job hanya jaring
//!   pengaman, layanan harus tetap bisa jalan walau Windows menolak. Uji:
//!   `spawn_tetap_jalan_tanpa_job`.
//! - Penghentian lewat job tidak santun (mysqld tidak sempat menutup InnoDB
//!   dengan rapi); jalur biasa tetap mysqladmin shutdown di ServiceManager.
//!   Ini jaring, bukan jalur utama.
//!
//! Beda yang disengaja dengan C#: C# mengikat proses SESUDAH `Process.Start`,
//! sehingga cmd.exe sempat memunculkan node.exe sebelum masuk job, dan cucu
//! itu lolos dari jaring. Di sini proses dibuat tertangguh
//! (`CREATE_SUSPENDED`), diikat, baru dijalankan - cucu mana pun pasti lahir
//! di dalam job. Uji: `spawn_terikat_sebelum_jalan`.
//!
//! macOS (`process_job/unix.rs`): tidak ada Job Object. Tiap proses dilahirkan
//! sebagai pemimpin grup proses sendiri (`process_group(0)`), sehingga cucu
//! ikut grupnya; `Job` mencatat grup itu dan mematikannya (`killpg` TERM lalu
//! KILL) saat ditutup. Karena macOS tidak mematikan anak saat daemon mati
//! paksa, layanan juga dicatat di pidfile `tmp/proses/*.pid` dan sisanya
//! dibersihkan saat daemon mulai (`catat_pidfile` / `bersihkan_sisa`).
//! API publiknya sama; parameter `flags` diabaikan di macOS.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

/// Keturunan `akar` dari satu potret, dijaga dari PID daur ulang: anak yang
/// lahir SEBELUM induknya bukan anak sungguhan (induk aslinya sudah mati dan
/// PID-nya dipakai ulang), jadi tidak ikut dibunuh. Waktu yang tak terbaca
/// tidak menolak - sama dengan taskkill.
pub(crate) fn keturunan_terjaga(akar: u32, potret: &[(u32, u32)], lahir: &dyn Fn(u32) -> Option<u64>) -> Vec<u32> {
    let mut hasil = Vec::new();
    let mut antre = vec![akar];
    while let Some(induk) = antre.pop() {
        let t_induk = lahir(induk);
        for &(p, pp) in potret {
            if pp != induk || p == induk || p == akar || hasil.contains(&p) {
                continue;
            }
            if let (Some(ti), Some(ta)) = (t_induk, lahir(p)) {
                if ta < ti {
                    continue;
                }
            }
            hasil.push(p);
            antre.push(p);
        }
    }
    hasil
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn keturunan_terjaga_menolak_anak_yang_lebih_tua_dari_induk() {
        // 10 = akar (lahir 100); 11 anak sah (lahir 150); 12 lahir 50, induk
        // tercatatnya 10 tapi lebih tua - PID 10 daur ulang; 13 cucu sah dari
        // 11; 14 anak dari 12 tidak boleh ikut terbawa.
        let potret = [(10, 1), (11, 10), (12, 10), (13, 11), (14, 12), (15, 2)];
        let lahir = |p: u32| -> Option<u64> {
            match p {
                10 => Some(100),
                11 => Some(150),
                12 => Some(50),
                13 => Some(200),
                14 => Some(60),
                _ => None,
            }
        };
        let mut h = keturunan_terjaga(10, &potret, &lahir);
        h.sort();
        assert_eq!(h, vec![11, 13]);
        // Waktu tak terbaca tidak menolak.
        let mut h = keturunan_terjaga(10, &potret, &|_: u32| -> Option<u64> { None });
        h.sort();
        assert_eq!(h, vec![11, 12, 13, 14]);
    }
}

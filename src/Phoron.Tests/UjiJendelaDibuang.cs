using System;

namespace Phoron.Tests
{
    public static partial class Program
    {
        /// <summary>
        /// Penjaga untuk jendela yang dibuang saat ditutup, bukan disembunyikan.
        ///
        /// Dulu menutup jendela berarti Hide(): Phoron yang hanya tampil sebagai
        /// ikon baki tetap memegang seluruh pohon visual WPF - 152 MB terukur di
        /// 1.37.1. Sejak 1.43 ikon baki milik phorond dan menutup jendela berarti
        /// UI keluar. Sesudah 1.43.12 jendela yang ditutup disembunyikan dulu
        /// selama Pengendali.BatasTersembunyi supaya membukanya lagi dari baki
        /// tidak menunggu ~1 detik - TANPA halaman (dilepas) dan dengan working
        /// set dipangkas, jadi yang 152 MB dulu tidak kembali. Yang dijaga di
        /// sini: halaman tetap dilepas, isiannya tersimpan, persembunyiannya
        /// berbatas waktu, dan jalur keluarnya tunggal.
        /// </summary>
        static void UjiJendelaDibuang()
        {
            Bagian("Jendela dibuang saat ditutup");

            var mw = BacaSumber("Phoron.App", "MainWindow.xaml.cs");
            var pg = BacaSumber("Phoron.App", "Pengendali.cs");
            var pr = BacaSumber("Phoron.App", "Program.cs");
            if (mw == null || pg == null || pr == null) return;

            Ok("Jendela tidak menyembunyikan dirinya sendiri (keputusan milik Pengendali)",
               !mw.Contains("Hide();") && !mw.Contains("e.Cancel = true"),
               "dua tempat yang memutuskan sembunyi-atau-keluar saling bertabrakan");
            var tampil = Potong(pg, "public void Tampilkan(string tab)", "void Sembunyikan(MainWindow w)");
            var sembunyi = Potong(pg, "void Sembunyikan(MainWindow w)", "void HentikanTimerTersembunyi()");
            Ok("Jendela disembunyikan hanya bila bukan jalur keluar",
               tampil.Contains("if (!_keluar)") && tampil.Contains("e.Cancel = true;") && tampil.Contains("Sembunyikan(w);"),
               "tombol Keluar/pamit daemon tidak lagi menutup UI");
            Ok("Jendela tersembunyi berbatas waktu lalu UI keluar",
               pg.Contains("BatasTersembunyi = TimeSpan.FromMinutes(") && sembunyi.Contains("KeluarUi();"),
               "UI tersembunyi hidup selamanya");
            Ok("Working set jendela tersembunyi dipangkas",
               sembunyi.Contains("PangkasMemori()") && pg.Contains("SetProcessWorkingSetSize("),
               "jendela tersembunyi memegang RAM fisik sebesar jendela terbuka");
            Ok("Halaman dibuat ulang saat jendela tersembunyi dimunculkan",
               tampil.Contains("PulihkanHalaman(") && mw.Contains("Nav.SelectedIndex = -1;"),
               "jendela muncul kosong karena halamannya sudah dilepas");
            Ok("Akhir sesi Windows tidak mencoba menyembunyikan jendela",
               pg.Contains("SessionEnding +=") && pg.Contains("_keluar = true; };"), "");
            Ok("Jendela tidak melanggan peristiwa Engine",
               !mw.Contains("StateChanged +=") && !mw.Contains(".Log +="),
               "pelanggan menahan jendela tetap hidup selama Engine hidup");
            // Dilepas di Closing, BUKAN Closed: sesudah Closed pohon visualnya
            // sudah hancur, LostFocus tidak lagi menyala, dan isian kotak teks
            // yang sedang diketik saat X ditekan hilang tanpa jejak.
            var tutup = Potong(mw, "void OnClosing(", "\n        }");
            Ok("Halaman dilepas sebelum jendela hancur",
               tutup.Contains("Host.Content = null;"),
               "Unloaded halaman tidak menyala dan langganannya tertinggal");
            Ok("Isian yang sedang diketik tersimpan saat jendela ditutup",
               tutup.Contains("Host.Content = null;") && !mw.Contains("Closed += (s, e) => Host.Content = null"),
               "LostFocus kotak teks tidak menyala, isian yang belum disimpan hilang");
            Ok("UI tidak memegang ikon baki sendiri (milik phorond)",
               !pg.Contains("NotifyIcon") && !mw.Contains("NotifyIcon"), "");
            Ok("Program memulai lewat Pengendali",
               pr.Contains("new Pengendali(engine).Mulai()") && !pr.Contains("new MainWindow("), "");
            Ok("Jalur Shutdown apa pun tetap melepas sambungan dan sinyal",
               pg.Contains("Application.Current.Exit +="), "");
            Ok("Keputusan keluar ditunda sampai sesudah Closed",
               Potong(pg, "void JendelaTertutup(", "public void SegarkanStatus()").Contains("Dispatcher.BeginInvoke"),
               "Closed saat Shutdown akan memanggil KeluarUi() kedua di tengah dirinya sendiri");
        }
    }
}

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
        /// UI keluar; yang dijaga di sini adalah bahwa jendela tetap dibuang
        /// dengan rapi, isiannya tersimpan, dan jalur keluarnya tunggal.
        /// </summary>
        static void UjiJendelaDibuang()
        {
            Bagian("Jendela dibuang saat ditutup");

            var mw = BacaSumber("Phoron.App", "MainWindow.xaml.cs");
            var pg = BacaSumber("Phoron.App", "Pengendali.cs");
            var pr = BacaSumber("Phoron.App", "Program.cs");
            if (mw == null || pg == null || pr == null) return;

            Ok("Menutup jendela tidak lagi menyembunyikannya",
               !mw.Contains("Hide();") && !mw.Contains("e.Cancel = true"),
               "jendela tersembunyi menahan seluruh pohon visualnya di memori");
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

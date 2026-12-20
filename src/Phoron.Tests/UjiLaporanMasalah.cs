using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using Phoron.Core;

namespace Phoron.Tests
{
    public static partial class Program
    {
        /// <summary>
        /// Laporan masalah: catatan galat ditemukan, ditawarkan sekali, dan
        /// disusun jadi laporan yang tidak membocorkan nama akun.
        /// </summary>
        static void UjiLaporanMasalah()
        {
            Bagian("Laporan masalah");
            var akarLama = Paths.Root;
            var akar = Path.Combine(Path.GetTempPath(),
                                    "phoron-lapor-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                Directory.CreateDirectory(akar);
                Paths.Root = akar;
                UjiMencariMasalah();
                UjiIsiLaporan();
            }
            finally
            {
                Paths.Root = akarLama;
                try { Directory.Delete(akar, true); } catch { }
            }
            UjiSamarkan();
            UjiHitungMacet();
            UjiKematianMendadak();
            UjiKabelLaporan();
        }

        static string Cap(DateTime w) { return w.ToString("yyyyMMdd-HHmmss"); }

        static void UjiMencariMasalah()
        {
            var kini = DateTime.Now;
            Ok("Tanpa catatan galat tidak ada yang ditawarkan", LaporanMasalah.BelumDilihat().Count == 0);

            var daemon = Path.Combine(Paths.Logs, "crash-phorond-" + Cap(kini.AddMinutes(-5)) + ".txt");
            File.WriteAllText(daemon, "panik");
            File.WriteAllText(Path.Combine(Paths.Logs, "crash-" + Cap(kini.AddHours(-3)) + ".log"), "x");
            File.WriteAllText(Path.Combine(Paths.Logs, "macet-" + Cap(kini.AddHours(-2)) + ".log"), "x");
            File.WriteAllText(Path.Combine(Paths.Logs, "crash-windows-" + Cap(kini.AddHours(-4)) + ".log"), "x");
            // Waktu ubahnya baru, tapi kejadiannya sebulan lalu.
            File.WriteAllText(Path.Combine(Paths.Logs, "crash-" + Cap(kini.AddDays(-30)) + ".log"), "x");
            File.WriteAllText(Path.Combine(Paths.Logs, "phoron.log"), "x");

            var semua = LaporanMasalah.BelumDilihat();
            Ok("Keempat jenis catatan dikenali, terbaru lebih dulu",
               semua.Select(m => m.Jenis).SequenceEqual(new[]
                   { JenisMasalah.Daemon, JenisMasalah.Macet, JenisMasalah.Galat, JenisMasalah.Mendadak }),
               string.Join(", ", semua.Select(m => m.Nama)));

            var susulan = daemon.Replace(".txt", "-2.txt");
            File.WriteAllText(susulan, "panik susulan");
            Ok("Dari dua panik di detik yang sama, yang pertama didahulukan",
               LaporanMasalah.BelumDilihat()[0].Jalur == daemon && LaporanMasalah.BelumDilihat()[1].Jalur == susulan);
            File.Delete(susulan);

            LaporanMasalah.Tandai(daemon);
            Ok("Catatan yang sudah dilihat tidak ditawarkan lagi",
               !LaporanMasalah.BelumDilihat().Any(m => m.Jalur == daemon));
            Ok("Catatan lain tetap ditawarkan", LaporanMasalah.BelumDilihat().Count == 3);
            var semula = Lang.Kode;
            Lang.Pakai(Lang.Inggris);
            Ok("Ganti bahasa tidak memunculkan lagi yang sudah ditutup", LaporanMasalah.BelumDilihat().Count == 3);
            Lang.Pakai(semula);
            LaporanMasalah.Tandai(null, null);
            Ok("Menandai jalur null tidak meledak", true);

            var catatan = Crash.TulisMacet(10, "   at Contoh.Tunggu()",
                new[] { new BarisLog { Waktu = kini, Teks = "Membuka halaman Situs." } });
            var isi = catatan != null ? File.ReadAllText(catatan) : "";
            Ok("Catatan macet memuat jejak utas dan Aktivitas",
               isi.Contains("Contoh.Tunggu") && isi.Contains("Membuka halaman Situs."), catatan ?? "(null)");
            for (int i = 0; i < Crash.LaporanMaks + 5; i++) Crash.TulisMacet(10, null);
            Ok("Catatan macet dipangkas tanpa membuang catatan galat",
               Directory.GetFiles(Paths.Logs, "macet-*.log").Length <= Crash.LaporanMaks
               && Directory.GetFiles(Paths.Logs, "crash-*.log").Length == 3);
        }

        static void UjiIsiLaporan()
        {
            var w = DateTime.Now.AddMinutes(-30);
            // InvariantCulture: di Windows berbahasa Indonesia ':' ditulis '.',
            // sedangkan phoron.log ditulis daemon dan selalu memakai ':'.
            Func<DateTime, string, string> baris = (t, teks) =>
                t.ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture) + "  " + teks + "\r\n";
            var log = string.Concat(Enumerable.Range(0, 60).Select(i => baris(w.AddSeconds(i - 70), "langkah " + i + ".")))
                      + baris(w.AddMinutes(1), "Daemon pengganti menyala.");
            File.WriteAllText(Path.Combine(Paths.Logs, "phoron.log"), log);
            var profil = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            var f = Path.Combine(Paths.Logs, "crash-phorond-" + Cap(w) + ".txt");
            File.WriteAllText(f, "panicked at engine.rs\r\nfolder: " + profil + "\\proyek\r\n" + new string('x', 100000) + "\r\nEKOR");

            var m = LaporanMasalah.Semua(TimeSpan.FromDays(1)).First(x => x.Jalur == f);
            var isi = LaporanMasalah.Susun("Phoron 9.9.9", m, null);
            Ok("Laporan memuat versi dan rinciannya", isi.Contains("Phoron 9.9.9") && isi.Contains("panicked at engine.rs"));
            Ok("Laporan daemon disertai Aktivitas sebelum kejadian",
               isi.Contains("langkah 59.") && isi.Contains("langkah 20.") && !isi.Contains("langkah 19."));
            Ok("Aktivitas sesudah kejadian tidak ikut", !isi.Contains("Daemon pengganti menyala."));
            Ok("Rincian panjang dipotong di tengah, muat di GitHub",
               isi.Length < 65536 && isi.Contains("(dipotong)") && isi.Contains("EKOR"), isi.Length.ToString());
            Ok("Folder akun Windows tidak ikut terbawa",
               isi.IndexOf(profil, StringComparison.OrdinalIgnoreCase) < 0 && isi.Contains("%USERPROFILE%\\proyek"));

            var umum = LaporanMasalah.Susun("Phoron 9.9.9", null,
                new[] { new BarisLog { Waktu = DateTime.Now, Teks = "Apache jalan." } });
            Ok("Tanpa catatan galat, Aktivitas yang tampil dilampirkan", umum.Contains("Apache jalan."));

            var galat = Crash.Tulis(new InvalidOperationException("rahasia di D:\\klien\\toko"), "uji");
            var judul = LaporanMasalah.Judul(LaporanMasalah.Semua(TimeSpan.FromDays(1)).First(x => x.Jalur == galat));
            Ok("Judul menyebut versi dan jenis galatnya",
               judul.Contains(AppInfo.Version) && judul.Contains("System.InvalidOperationException"), judul);
            Ok("Judul tidak memuat pesan galatnya", !judul.Contains("rahasia") && !judul.Contains("klien"), judul);

            var semula = Lang.Kode;
            foreach (var kode in Lang.Semua)
            {
                Lang.Pakai(kode);
                var alamat = LaporanMasalah.Alamat(judul);
                Uri u;
                Ok("Alamat GitHub sah dan cukup pendek untuk Windows (" + kode + ")",
                   Uri.TryCreate(alamat, UriKind.Absolute, out u) && u.Host == "github.com" && alamat.Length < 2000,
                   alamat.Length.ToString());
            }
            Lang.Pakai(semula);
        }

        static void UjiSamarkan()
        {
            const string p = @"C:\Users\adi";
            Ok("Folder akun disamarkan apa pun bentuk pemisahnya",
               LaporanMasalah.Samarkan(@"C:\Users\adi\a c:/users/ADI/b C:\\Users\\adi\\c C:\Users\adi.", p)
               == @"%USERPROFILE%\a %USERPROFILE%/b %USERPROFILE%\\c %USERPROFILE%.");
            Ok("Akun lain yang berawalan sama tidak terpotong",
               LaporanMasalah.Samarkan(@"C:\Users\adinda\a", p) == @"C:\Users\adinda\a");
            Ok("Profil kosong tidak mengubah apa pun", LaporanMasalah.Samarkan("abc", "") == "abc");
        }

        static void UjiHitungMacet()
        {
            long t = 0;
            var h = new HitungMacet(2000, 10000);
            var salah = false;
            for (int i = 0; i < 50; i++)
            {
                if (h.Detak(t += 2000) != HitungMacet.Tindakan.Kirim) salah = true;
                if (h.Dijawab() != null) salah = true;
            }
            Ok("Jendela yang selalu menjawab tidak pernah dicatat", !salah);

            h.Detak(t += 2000);
            var urut = Enumerable.Range(0, 8).Select(_ => h.Detak(t += 2000)).ToList();
            Ok("Macet dicatat tepat sekali, sesudah 10 detik",
               urut.IndexOf(HitungMacet.Tindakan.Catat) == 4 && urut.Count(x => x == HitungMacet.Tindakan.Catat) == 1,
               string.Join(",", urut));
            Ok("Lama macetnya dilaporkan saat pulih", h.Dijawab() == 16);
            Ok("Sesudah pulih hitungannya mulai dari awal",
               h.Detak(t += 2000) == HitungMacet.Tindakan.Kirim && h.Dijawab() == null);

            // Laptop tidur delapan jam di antara dua detak.
            h.Detak(t += 2000);
            Ok("Komputer yang ditidurkan tidak dituduh macet",
               h.Detak(t += 8L * 3600 * 1000) == HitungMacet.Tindakan.Tunggu && h.Dijawab() == null);
        }

        static void UjiKematianMendadak()
        {
            const string ui = @"C:\Phoron\Phoron.exe", dm = @"C:\Phoron\phorond.exe";
            var w = new DateTime(2026, 12, 20, 10, 0, 0);
            Func<int, DateTime, string, string, KematianMendadak.Kejadian> k = (id, t, kode, jalur) =>
                new KematianMendadak.Kejadian
                {
                    Id = id, Waktu = t, Teks = "kejadian " + Path.GetFileName(jalur),
                    Isian = new List<string> { Path.GetFileName(jalur), "1.0", kode, jalur },
                };
            var exe = new[] { ui, dm };
            var kosong = new List<Masalah>();

            var hasil = KematianMendadak.Pilih(new[]
            {
                k(1000, w, "c0000005", dm), k(1000, w.AddHours(-2), "c0000005", dm),
                k(1000, w, "c0000005", @"C:\lain\phorond.exe"), k(1002, w.AddHours(-1), "", ui.ToUpperInvariant()),
            }, exe, kosong);
            Ok("Kematian mendadak diambil yang terbaru per exe, jalur persis",
               hasil.Count == 2 && hasil.Any(x => x.Id == 1000 && x.Waktu == w) && hasil.Any(x => x.Id == 1002),
               hasil.Count.ToString());
            Ok("Exception .NET dilewati: penangkap galat sudah mencatatnya",
               KematianMendadak.Pilih(new[] { k(1000, w, "e0434352", ui) }, exe, kosong).Count == 0);
            Ok("Kejadian yang sudah punya catatan sendiri tidak digandakan",
               KematianMendadak.Pilih(new[] { k(1000, w, "c0000409", dm) }, exe,
                   new[] { new Masalah { Jalur = "crash-phorond-x.txt", Waktu = w.AddSeconds(-3) } }).Count == 0);

            var net = new KematianMendadak.Kejadian { Id = 1026, Waktu = w.AddSeconds(1), Teks = "Application: Phoron.exe at Contoh()" };
            var digabung = KematianMendadak.Pilih(new[] { k(1000, w, "c00000fd", ui), net }, exe, kosong);
            Ok("Jejak .NET Runtime digabungkan ke kejadiannya",
               digabung.Count == 1 && digabung[0].Teks.Contains("at Contoh()"));
        }

        /// <summary>Yang butuh WPF dijaga di sumbernya; perilakunya diuji UjiAsapUi.</summary>
        static void UjiKabelLaporan()
        {
            var app = BacaSumber("Phoron.App", "App.xaml.cs");
            var tanya = Potong(app ?? "", "static bool TanyaTutup(", "static string BisaDilaporkan(");
            Ok("Dialog galat punya cadangan kotak pesan Windows",
               tanya.Contains("new GalatDialog(") && tanya.Contains("catch") && tanya.Contains("MessageBoxButton.YesNo"));

            var pengendali = BacaSumber("Phoron.App", "Pengendali.cs") ?? "";
            Ok("Penjaga macet dijeda selama jendela tersembunyi",
               Potong(pengendali, "void Sembunyikan(", "_batasTersembunyi.Start();").Contains("_penjaga.Jeda()"));
            Ok("Penjaga macet jalan lagi di kedua cara membuka jendela",
               Potong(pengendali, "public void Tampilkan(string tab)", "void Sembunyikan(")
                   .Split(new[] { "_penjaga.Jalan()" }, StringSplitOptions.None).Length == 3);

            Ok("Halaman Log menampilkan berkas crash daemon",
               (BacaSumber("Phoron.App", "Pages", "LogPage.xaml.cs") ?? "").Contains("LaporanMasalah.PolaDaemon"));
            var rust = File.ReadAllText(Path.Combine(AkarRepo(), "daemon", "phorond", "src", "main.rs"));
            Ok("Nama berkas crash daemon sama dengan yang dicari UI",
               rust.Contains("\"" + LaporanMasalah.PolaDaemon.Replace("*", "{cap}") + "\""));
        }
    }
}

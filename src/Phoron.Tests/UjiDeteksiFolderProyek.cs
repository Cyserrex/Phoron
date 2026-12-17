using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using Phoron.Core;

namespace Phoron.Tests
{
    public static partial class Program
    {
        /// <summary>
        /// Deteksi folder proyek di halaman Situs: konfigurasi pengelola dibaca
        /// lebih dulu daripada tempat bakunya, folder yang tidak ada dibuang,
        /// dan yang sudah terdaftar tidak ditawarkan lagi. "Drive" diganti
        /// folder sementara supaya isi C:\ mesin pengujinya tidak ikut.
        /// </summary>
        static void UjiDeteksiFolderProyek()
        {
            Bagian("Deteksi folder proyek");
            var akar = Path.Combine(Paths.Root, "deteksi-proyek");
            if (Directory.Exists(akar)) Directory.Delete(akar, true);
            var c = Path.Combine(akar, "c") + "\\";
            var d = Path.Combine(akar, "d") + "\\";

            // Laragon di C: www-nya dipindah ke D:\kerja lewat laragon.ini;
            // C:\laragon\www bawaan tetap ada. Satu entri DocumentRootList
            // menunjuk folder yang sudah dihapus.
            var kerja = Path.Combine(d, "kerja");
            Directory.CreateDirectory(kerja);
            Directory.CreateDirectory(Path.Combine(c, @"laragon\www"));
            Directory.CreateDirectory(Path.Combine(c, @"laragon\usr"));
            File.WriteAllText(Path.Combine(c, @"laragon\usr\laragon.ini"),
                "[laragon]\r\nDocumentRootList=" + kerja + "|" + Path.Combine(d, "hilang") + "|\r\n"
                + "[www]\r\nDocumentRoot=" + kerja + "\\\r\n");

            // XAMPP di D: disalin dari drive lain - httpd.conf masih menyebut
            // jalur yang tidak ada, jadi htdocs bawaannya yang dipakai. Baris
            // DocumentRoot berkomentar harus diabaikan.
            Directory.CreateDirectory(Path.Combine(d, @"xampp\htdocs"));
            Directory.CreateDirectory(Path.Combine(d, @"xampp\apache\conf"));
            File.WriteAllText(Path.Combine(d, @"xampp\apache\conf\httpd.conf"),
                "# DocumentRoot \"" + c.Replace('\\', '/') + "salah\"\r\nDocumentRoot \"Z:/xampp/htdocs\"\r\n");

            // WAMP tanpa folder www: tidak boleh muncul.
            Directory.CreateDirectory(Path.Combine(c, @"wamp64\bin"));

            var temuan = Deteksi.FolderProyekTerpasang(new[] { c, d });
            var jalur = temuan.Select(t => t.Jalur.ToLowerInvariant()).ToList();
            Ok("Folder Laragon dari laragon.ini ditemukan, lebih dulu dari www bawaan",
               jalur.Count >= 2 && jalur[0] == kerja.ToLowerInvariant()
               && jalur.Contains(Path.Combine(c, @"laragon\www").ToLowerInvariant()),
               string.Join(" | ", jalur));
            Ok("Garis miring akhir dibuang, tanpa ganda",
               jalur.Count(j => j == kerja.ToLowerInvariant()) == 1);
            Ok("Folder yang tidak ada tidak ditawarkan",
               !jalur.Any(j => j.EndsWith("hilang") || j.StartsWith("z:")));
            Ok("htdocs XAMPP tetap ditemukan walau httpd.conf menunjuk drive lain",
               temuan.Any(t => t.Sumber == "XAMPP" && t.Jalur.ToLowerInvariant() == Path.Combine(d, @"xampp\htdocs").ToLowerInvariant()));
            Ok("WAMP tanpa folder www tidak muncul", temuan.All(t => t.Sumber != "WAMP"));

            // Folder yang sudah terdaftar (beda huruf besar dan garis miring
            // akhir) tidak ditawarkan; folder profil lain ditawarkan sekali.
            var lain = new Profile { Name = "Lama" };
            var proyekLain = Path.Combine(d, "proyek-lama");
            Directory.CreateDirectory(proyekLain);
            lain.ProjectRoots = new List<string> { proyekLain, kerja, Path.Combine(d, "tidak-ada") };
            var belum = Deteksi.FolderProyekBelumTerdaftar(new[] { kerja.ToUpperInvariant() + "\\" }, new[] { lain }, new[] { c, d });
            Ok("Folder yang sudah terdaftar tidak ditawarkan lagi",
               !belum.Any(t => string.Equals(t.Jalur, kerja, System.StringComparison.OrdinalIgnoreCase)));
            Ok("Folder profil lain ditawarkan dengan nama profilnya",
               belum.Count(t => string.Equals(t.Jalur, proyekLain, System.StringComparison.OrdinalIgnoreCase)) == 1
               && belum.First(t => string.Equals(t.Jalur, proyekLain, System.StringComparison.OrdinalIgnoreCase)).Sumber.Contains("Lama"));
            Ok("Folder profil lain yang tidak ada dibuang",
               !belum.Any(t => t.Jalur.EndsWith("tidak-ada")));

            try { Directory.Delete(akar, true); } catch { }
        }

        /// <summary>
        /// Deteksi otomatis di halaman Node: folder induk dari proyek terdaftar,
        /// folder proyek PHP, dan folder dev lazim; akar drive dan folder
        /// pengguna sendiri tidak dipindai; hanya proyek baru yang ditawarkan.
        /// </summary>
        static void UjiDeteksiNode()
        {
            Bagian("Deteksi proyek Node");
            var akar = Path.Combine(Paths.Root, "deteksi-node");
            if (Directory.Exists(akar)) Directory.Delete(akar, true);
            System.Action<string> pkg = rel =>
            {
                var d = Path.Combine(akar, rel);
                Directory.CreateDirectory(d);
                File.WriteAllText(Path.Combine(d, "package.json"), "{ \"scripts\": { \"dev\": \"vite\" } }");
            };
            pkg(@"kerja\lama-a");
            pkg(@"kerja\lama-b");
            pkg(@"kerja\baru-c");
            pkg(@"rumah\source\repos\baru-d");
            pkg(@"rumah\proyek-di-rumah");
            Directory.CreateDirectory(Path.Combine(akar, @"kerja\sub"));
            Directory.CreateDirectory(Path.Combine(akar, "www"));
            Directory.CreateDirectory(Path.Combine(akar, @"drv\Projects"));

            var apps = new List<NodeApp>
            {
                NodeApp.DariFolder(Path.Combine(akar, @"kerja\lama-a")),
                NodeApp.DariFolder(Path.Combine(akar, @"kerja\lama-b")),
                NodeApp.DariFolder(Path.Combine(akar, @"rumah\proyek-di-rumah")),
                NodeApp.DariFolder(@"Q:\solo"),
            };
            var profil = new Profile { Name = "P" };
            profil.ProjectRoots = new List<string> { Path.Combine(akar, "www"), Path.Combine(akar, @"kerja\sub"), Path.Combine(akar, "tidak-ada") };
            var rumah = Path.Combine(akar, "rumah");

            var hasilAkar = NodePindai.AkarDeteksi(apps, new[] { profil }, rumah, new[] { Path.Combine(akar, "drv") + "\\" })
                .Select(x => x.Substring(akar.Length + 1).ToLowerInvariant()).ToList();
            Ok("Induk proyek terdaftar dipindai sekali",
               hasilAkar.Count(x => x == "kerja") == 1, string.Join(" | ", hasilAkar));
            Ok("Folder proyek PHP dan folder dev lazim ikut, yang tidak ada dibuang",
               hasilAkar.Contains("www") && hasilAkar.Contains(@"rumah\source\repos")
               && hasilAkar.Contains(@"drv\projects") && !hasilAkar.Contains("tidak-ada"),
               string.Join(" | ", hasilAkar));
            Ok("Folder di dalam akar lain tidak dipindai dua kali", !hasilAkar.Contains(@"kerja\sub"));
            var akarPenuh = NodePindai.AkarDeteksi(apps, new[] { profil }, rumah, new[] { Path.Combine(akar, "drv") + "\\" });
            // Q:\solo terdaftar: induknya Q:\ (akar drive) harus dilewati.
            Ok("Folder pengguna sendiri dan akar drive tidak dipindai",
               !hasilAkar.Contains("rumah") && !hasilAkar.Contains("drv")
               && akarPenuh.All(x => x.TrimEnd('\\').Length > 3), string.Join(" | ", akarPenuh));
            var temuan = NodePindai.CariBanyak(akarPenuh, apps).Proyek
                .Select(t => Path.GetFileName(t.Folder)).ToList();
            Ok("Hanya proyek yang belum terdaftar yang ditawarkan",
               temuan.SequenceEqual(new[] { "baru-c", "baru-d" }), string.Join(" | ", temuan));

            // Waktu aktif: tanggal folder proyeknya sendiri sengaja dibuat paling
            // baru supaya terbukti tidak dipakai; yang menentukan berkas penanda.
            var sekarang = DateTime.UtcNow;
            System.Func<string, DateTime, string> proyek = (nama, waktu) =>
            {
                var f = Path.Combine(akar, @"urut\" + nama);
                Directory.CreateDirectory(f);
                var pj = Path.Combine(f, "package.json");
                File.WriteAllText(pj, "{ \"scripts\": { \"dev\": \"vite\" } }");
                File.SetLastWriteTimeUtc(pj, waktu);
                return f;
            };
            var lama = proyek("lama", sekarang.AddDays(-400));
            var gitBaru = proyek("git-baru", sekarang.AddDays(-400));
            Directory.CreateDirectory(Path.Combine(gitBaru, ".git"));
            File.WriteAllText(Path.Combine(gitBaru, @".git\index"), "x");
            File.SetLastWriteTimeUtc(Path.Combine(gitBaru, @".git\index"), sekarang.AddDays(-2));
            Directory.SetLastWriteTimeUtc(Path.Combine(gitBaru, ".git"), sekarang.AddDays(-400));
            var nextBaru = proyek("next-jalan", sekarang.AddDays(-400));
            Directory.CreateDirectory(Path.Combine(nextBaru, ".next"));
            File.WriteAllText(Path.Combine(nextBaru, @".next\trace"), "x");
            File.SetLastWriteTimeUtc(Path.Combine(nextBaru, @".next\trace"), sekarang.AddHours(-1));
            Directory.SetLastWriteTimeUtc(Path.Combine(nextBaru, ".next"), sekarang.AddDays(-400));
            var masaDepan = proyek("jam-ngawur", sekarang.AddYears(5));
            foreach (var f in new[] { lama, gitBaru, nextBaru, masaDepan })
                Directory.SetLastWriteTimeUtc(f, sekarang);

            var urut = NodePindai.UrutAktif(NodePindai.Cari(Path.Combine(akar, "urut")).Proyek);
            var nama = urut.Select(t => t.Nama).ToList();
            Ok("Urut dari yang terakhir aktif menurut berkas penanda, bukan tanggal folder",
               nama.SequenceEqual(new[] { "next-jalan", "git-baru", "lama", "jam-ngawur" }), string.Join(" | ", nama));
            Ok("Tanggal di masa depan diabaikan", urut.Last().TerakhirAktif == DateTime.MinValue);
            Ok("Proyek lebih dari 90 hari tidak dianggap aktif",
               NodePindai.MasihAktif(urut[1], sekarang) && !NodePindai.MasihAktif(urut[2], sekarang)
               && !NodePindai.MasihAktif(urut[3], sekarang));
            Ok("Teks waktu aktif per tanggal kalender",
               NodePindai.TeksAktif(sekarang, sekarang) == "aktif hari ini"
               && NodePindai.TeksAktif(sekarang.AddDays(-1), sekarang) == "aktif kemarin"
               && NodePindai.TeksAktif(sekarang.AddDays(-5), sekarang) == "aktif 5 hari lalu"
               && NodePindai.TeksAktif(sekarang.AddDays(-95), sekarang) == "aktif 3 bulan lalu"
               && NodePindai.TeksAktif(sekarang.AddDays(-800), sekarang) == "aktif 2 tahun lalu"
               && NodePindai.TeksAktif(DateTime.MinValue, sekarang) == "waktu aktif tidak diketahui");

            try { Directory.Delete(akar, true); } catch { }
        }
    }
}

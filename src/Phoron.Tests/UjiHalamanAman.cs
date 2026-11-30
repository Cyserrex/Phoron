using System;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using Phoron.Core;

namespace Phoron.Tests
{
    public static partial class Program
    {
        /// <summary>
        /// Halaman yang tidak menyimpan kerusakan. Kabel-kabelnya dijaga di
        /// sumbernya: pola yang kalau dicabut membuat bug yang sama kembali.
        /// (Dulu bagian dari uji siklus hidup layanan, yang ikut dipensiunkan
        /// bersama pengendali layanan dalam-proses.)
        /// </summary>
        static void UjiHalamanAman()
        {
            Bagian("Halaman yang tidak menyimpan kerusakan");

            var prof = BacaSumber("Phoron.App", "Pages", "ProfilesPage.xaml.cs");
            if (prof != null)
            {
                // Dibuktikan dengan halaman Profil sungguhan: kode lama menyimpan
                // php= dan mysql= kosong begitu sebuah kotak teks ditinggalkan.
                Ok("Versi yang tidak ada di komputer ini tetap tersimpan",
                   Regex.IsMatch(prof, @"return row\.IdHilang \?\? """";"),
                   "profil dari komputer lain kehilangan versinya saat disimpan");
                Ok("Port HTTP dan HTTPS yang sama ditolak",
                   prof.Contains("if (p.HttpPort == p.HttpsPort)"), "");
            }

            var dash = BacaSumber("Phoron.App", "Pages", "DashboardPage.xaml.cs");
            if (dash != null)
            {
                Ok("Pemeriksaan port Beranda tidak di utas layar",
                   Regex.IsMatch(dash, @"await System\.Threading\.Tasks\.Task\.Run\(\(\) => new\s*\{\s*Bentrok"),
                   "netstat.exe dijalankan di utas layar pada setiap perubahan status");
                Ok("Port MySQL tidak diperiksa saat mysqld milik Phoron sendiri sedang jalan",
                   dash.Contains("periksaDb = _e.Services.DbState != ServiceState.Jalan"),
                   "\"port 3306 dipakai mysqld\" tentang mysqld milik sendiri");
            }

            var situs = BacaSumber("Phoron.App", "Pages", "SitesPage.xaml.cs");
            if (situs != null)
                Ok("Nama folder situs baru dikodekan sebelum masuk ke PHP",
                   situs.Contains("WebUtility.HtmlEncode(nama)"),
                   "folder bernama O'Neil menghasilkan index.php yang galat sintaks");
        }

        /// <summary>
        /// Versi PHP per situs: pilihannya disimpan UI di berkas profil.
        /// Konfigurasi web server untuk kolam php-cgi-nya, dan Instant Client
        /// yang dipilih sesuai oci8-nya, urusan daemon (diuji di daemon/,
        /// oracle::folder_untuk).
        /// </summary>
        static void UjiPhpPerSitus()
        {
            Bagian("Versi PHP per situs");

            // --- Penyimpanan: pulang-pergi lewat berkas profil.
            var p = new Profile { Name = "Uji php situs", FileName = "uji-php-situs" };
            p.PhpPerSitus[@"C:\www\api-bacameter"] = "php-8.3.12-Win32-vs16-x64";
            p.PhpPerSitus[@"D:\kerja\lama"] = "php-5.6.40-Win32-VC11-x64";
            ProfileStore.Save(p);
            var dibaca = ProfileStore.Load(Path.Combine(Paths.Profiles, "uji-php-situs.ini"));
            Ok("Pilihan PHP per situs tersimpan dan terbaca kembali",
               dibaca.PhpPerSitus.Count == 2
               && dibaca.PhpPerSitus[@"C:\www\api-bacameter"] == "php-8.3.12-Win32-vs16-x64"
               && dibaca.PhpPerSitus[@"d:\kerja\lama"] == "php-5.6.40-Win32-VC11-x64",
               string.Join("; ", dibaca.PhpPerSitus.Select(kv => kv.Key + "=" + kv.Value)));
            Ok("Kunci jalur tidak peka huruf besar-kecil", dibaca.PhpPerSitus.ContainsKey(@"c:\WWW\API-BACAMETER"), "");
            Ok("Profil yang digandakan membawa pilihannya", p.Clone().PhpPerSitus.Count == 2, "");
            try { File.Delete(Path.Combine(Paths.Profiles, "uji-php-situs.ini")); } catch { }
        }
    }
}
using System;
using System.IO;
using System.Text.RegularExpressions;
using Phoron.Core;

namespace Phoron.Tests
{
    public static partial class Program
    {
        /// <summary>
        /// Kegagalan yang tidak bersuara: tidak ada galat, tidak ada pesan,
        /// hanya akibat yang menumpuk sampai seseorang menyadarinya.
        ///
        /// - Halaman yang berlangganan di konstruktor bocor bila tidak pernah
        ///   Loaded (jendela dibuat ulang dari baki ke tab lain).
        /// - Sandi DB tersandi tertimpa kosong setelah satu kali DPAPI gagal.
        ///
        /// (Init MySQL dan mysql-error.log kini urusan daemon; ujinya di daemon/.)
        /// </summary>
        static void UjiGagalDiam(string sandbox)
        {
            Bagian("Kegagalan yang diam");

            // ------------------------------------------- Langganan halaman
            foreach (var halaman in new[] { "DashboardPage.xaml.cs", "DatabasePage.xaml.cs", "NodePage.xaml.cs", "ProfilesPage.xaml.cs" })
            {
                var isi = BacaSumber("Phoron.App", "Pages", halaman);
                if (isi == null) continue;
                var ktor = Potong(isi, "public " + halaman.Replace(".xaml.cs", "") + "()", "\n        }\n");
                // Di konstruktor, setiap "+=" ke peristiwa milik objek berumur
                // panjang harus berada di dalam penangan Loaded.
                var tanpaLoaded = Regex.Replace(ktor, @"Loaded \+= \(s, \w+\) =>\s*\{.*?\n            \};",
                                                "", RegexOptions.Singleline);
                Ok(halaman + ": tidak berlangganan peristiwa luar langsung di konstruktor",
                   ktor.Length > 0 && !Regex.IsMatch(tanpaLoaded, @"(_e\.|AppState\.)[\w.]+ \+= "),
                   "langganan di konstruktor tidak dilepas bila halaman tidak pernah Loaded");
            }

            // ------------------------------------------- Sandi tetap selamat
            var tersandi = Rahasia.Tutup("rahasia");
            Ok("Sandi yang tidak diubah ditulis ulang apa adanya",
               Rahasia.TutupUntukSimpan("rahasia", tersandi, "rahasia") == tersandi);
            Ok("Sandi yang gagal dibuka tidak tertimpa kosong",
               Rahasia.TutupUntukSimpan("", "dari-mesin-lain==", "") == "dari-mesin-lain==",
               "satu kali DPAPI gagal menghapus sandi selamanya");
            var baru = Rahasia.TutupUntukSimpan("sandi-baru", tersandi, "rahasia");
            Ok("Sandi yang diganti disandi ulang",
               baru != tersandi && Rahasia.Buka(baru) == "sandi-baru");
            Ok("Sandi yang sengaja dikosongkan benar-benar kosong",
               Rahasia.TutupUntukSimpan("", tersandi, "rahasia") == "");
            Ok("Belum pernah ada sandi tetap kosong",
               Rahasia.TutupUntukSimpan("", "", "") == "");
        }
    }
}

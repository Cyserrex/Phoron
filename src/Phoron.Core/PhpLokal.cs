using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Phoron.Core
{
    /// <summary>
    /// PHP milik profil sebagaimana dibutuhkan UI di prosesnya sendiri: di mana
    /// php.ini profil itu berada, ekstensi apa yang tersedia dan disarankan, dan
    /// lingkungan untuk menjalankan php.exe atau httpd -t dari jendela.
    ///
    /// Dulu semua ini bagian ConfigWriter, penulis seluruh konfigurasi. Menulis
    /// kini pekerjaan phorond; yang tersisa di sini hanya MEMBACA, dan aturannya
    /// harus sama dengan milik daemon (daemon/inti) - kalau UI menunjuk folder
    /// php.ini yang berbeda dari yang ditulis daemon, halaman Ekstensi menyunting
    /// berkas yang tidak pernah dibaca siapa pun.
    /// </summary>
    public static class PhpLokal
    {
        /// <summary>
        /// Folder tempat php.ini profil ini ditulis - SATU-SATUNYA tempat hal ini
        /// diputuskan di UI. PHPRC untuk terminal Phoron, php.exe yang dijalankan
        /// halaman, dan halaman Ekstensi semuanya harus menunjuk ke sini.
        ///
        /// Dulu PHPRC selalu menunjuk etc\php\&lt;versi&gt;, walau sakelar "Tulis
        /// php.ini ke dalam folder PHP" menyala. Berkas lama dari sebelum sakelar
        /// itu dinyalakan masih tertinggal di sana, dan php-cgi - Nginx, atau
        /// Apache dengan PHP NTS - serta terminal membacanya lebih dulu: ekstensi
        /// dan opcache yang diubah tidak pernah sampai ke mereka.
        /// </summary>
        public static string FolderPhpIni(BinPackage php, bool keFolderPhp)
        {
            // Kunci, bukan Id: dua PHP XAMPP sama-sama bernama "php" dan dulu
            // berbagi satu php.ini. Paket yang selama ini dipakai tetap di
            // folder lamanya - kuncinya Id polos.
            return keFolderPhp ? php.Path : Path.Combine(Paths.Etc, "php", php.Kunci);
        }

        /// <summary>
        /// Lingkungan untuk proses PHP yang dijalankan UI sendiri (php -m, httpd -t):
        /// folder PHP di depan PATH supaya exec() dari skrip memakai versi profil
        /// ini, dan PHPRC ke folder php.ini yang BENAR-BENAR ditulis - lihat
        /// <see cref="FolderPhpIni"/>.
        /// </summary>
        public static IDictionary<string, string> EnvFor(BinPackage php, string folderPhpIni = null)
        {
            var env = new Dictionary<string, string>();
            if (php != null)
            {
                env["PATH"] = php.Path + ";" + Environment.GetEnvironmentVariable("PATH");
                env["PHPRC"] = folderPhpIni ?? FolderPhpIni(php, false);
            }
            return env;
        }

        /// <summary>Penanda di baris awal berkas php.ini yang dihasilkan Phoron sendiri.</summary>
        const string PenandaBuatanPhoron = "dibuat otomatis oleh Phoron";

        /// <summary>
        /// php.ini contoh yang jadi dasar, menurut urutan kepercayaan:
        ///
        ///   1. php.ini.sebelum-phoron  - salinan asli yang Phoron simpan sendiri
        ///   2. php.ini                 - yang SELAMA INI dipakai di folder itu
        ///   3. php.ini-development / -production - bawaan vendor
        ///
        /// php.ini yang sudah ada didahulukan di atas bawaan vendor dengan
        /// sengaja. Folder PHP sering dipinjam dari pengelola lain yang sudah
        /// menyetelnya bertahun-tahun; memulai dari bawaan vendor berarti
        /// setelan seperti short_open_tag diam-diam kembali ke Off. Urutan ini
        /// sama dengan yang dipakai daemon saat menulis php.ini.
        /// </summary>
        static string PhpIniTemplate(BinPackage php)
        {
            // Cadangan yang ternyata keluaran Phoron (dibuat daemon lama yang
            // mencadangkan php.ini buatannya sendiri) dilewati, sama dengan
            // config::php_ini_template di daemon.
            var asli = Path.Combine(php.Path, "php.ini.sebelum-phoron");
            if (File.Exists(asli))
            {
                var t = File.ReadAllText(asli);
                if (!BuatanPhoron(t)) return t;
            }

            foreach (var name in new[] { "php.ini", "php.ini-development", "php.ini-production" })
            {
                var p = Path.Combine(php.Path, name);
                if (!File.Exists(p)) continue;
                var teks = File.ReadAllText(p);
                // php.ini yang ternyata keluaran Phoron sendiri dilewati: itu
                // bukan keadaan sebelum Phoron ikut campur.
                if (name == "php.ini" && BuatanPhoron(teks)) continue;
                return teks;
            }
            return null;
        }

        /// <summary>Teks php.ini keluaran Phoron: penanda di 300 aksara pertama.</summary>
        static bool BuatanPhoron(string teks)
        {
            return !string.IsNullOrEmpty(teks)
                && teks.Substring(0, Math.Min(300, teks.Length)).Contains(PenandaBuatanPhoron);
        }

        /// <summary>
        /// Ekstensi yang AKTIF (tidak dikomentari) di sebuah teks php.ini, dalam
        /// nama tanpa awalan php_ dan tanpa akhiran .dll - bentuk yang dipakai
        /// profil. Urutannya dipertahankan: di PHP, ekstensi tertentu harus
        /// dimuat setelah ekstensi yang jadi sandarannya (exif butuh mbstring).
        /// </summary>
        public static List<string> EkstensiAktif(string iniText)
        {
            var hasil = new List<string>();
            if (string.IsNullOrEmpty(iniText)) return hasil;
            var rx = new Regex(@"^\s*(?:zend_)?extension\s*=\s*""?([^"";\r\n]+)",
                               RegexOptions.IgnoreCase);
            foreach (var baris in iniText.Split('\n'))
            {
                var t = baris.TrimStart();
                if (t.StartsWith(";")) continue;
                var m = rx.Match(t);
                if (!m.Success) continue;
                var nama = m.Groups[1].Value.Trim();
                if (nama.EndsWith(".dll", StringComparison.OrdinalIgnoreCase))
                    nama = nama.Substring(0, nama.Length - 4);
                if (nama.StartsWith("php_", StringComparison.OrdinalIgnoreCase))
                    nama = nama.Substring(4);
                nama = nama.ToLowerInvariant();
                if (nama.Length > 0 && !hasil.Contains(nama)) hasil.Add(nama);
            }
            return hasil;
        }

        /// <summary>
        /// Ekstensi yang aktif di php.ini dasar milik sebuah paket PHP - yaitu
        /// keadaan yang benar-benar berlaku sebelum Phoron ikut campur. Dipakai
        /// tombol "Ambil dari php.ini asli" di halaman Ekstensi PHP.
        /// </summary>
        public static List<string> EkstensiDariPhpIniDasar(BinPackage php)
        {
            if (php == null) return new List<string>();
            return EkstensiAktif(PhpIniTemplate(php));
        }

        /// <summary>
        /// Daftar baku untuk build PHP yang php.ini-nya belum mengaktifkan apa
        /// pun - yaitu PHP yang baru diunduh, yang hanya membawa
        /// php.ini-development dengan semua ekstensi dikomentari. Tanpa daftar
        /// ini, profil baru lahir tanpa satu pun ekstensi dan aplikasi apa pun
        /// langsung mati di pemanggilan fungsi pertama.
        ///
        /// Urutannya penting: exif menyandarkan diri pada mbstring, jadi harus
        /// dimuat sesudahnya. gd2 (PHP 5/7) dan gd (PHP 8) dua-duanya disebut;
        /// yang tidak punya DLL-nya tersaring sendiri.
        /// </summary>
        static readonly string[] BakuDisarankan =
        {
            "curl", "fileinfo", "openssl", "mbstring", "exif", "intl",
            "gd2", "gd", "mysqli", "pdo_mysql", "pdo_sqlite", "sqlite3", "zip",
        };

        /// <summary>
        /// Ekstensi yang sepatutnya dipakai profil baru: apa yang sudah aktif di
        /// php.ini paket itu, atau - kalau tidak ada - daftar baku yang masuk akal.
        /// Selalu disaring ke DLL yang benar-benar ada di build tersebut.
        /// </summary>
        public static List<string> EkstensiDisarankan(BinPackage php)
        {
            if (php == null) return new List<string>();
            var dariIni = EkstensiDariPhpIniDasar(php);
            var calon = dariIni.Count > 0 ? dariIni : new List<string>(BakuDisarankan);
            var tersedia = new HashSet<string>(AvailableExtensions(php), StringComparer.OrdinalIgnoreCase);
            return calon.Where(tersedia.Contains).ToList();
        }

        /// <summary>Daftar ekstensi yang tersedia di sebuah build PHP (nama tanpa awalan php_).</summary>
        public static List<string> AvailableExtensions(BinPackage php)
        {
            if (php == null) return new List<string>();
            var dir = Path.Combine(php.Path, "ext");
            if (!Directory.Exists(dir)) return new List<string>();
            return Directory.GetFiles(dir, "php_*.dll")
                // Pola "*.dll" di Windows JUGA cocok dengan php_oci8_12c.dllaaa:
                // FindFirstFile masih mencocokkan nama pendek 8.3, jadi akhiran
                // apa pun setelah .dll ikut terjaring. Berkas semacam itu justru
                // sengaja dinonaktifkan orang dengan mengganti namanya - kalau
                // ikut terdaftar, daftarnya berisi entri kembar yang tidak bisa
                // dipakai sama sekali.
                .Where(f => string.Equals(Path.GetExtension(f), ".dll", StringComparison.OrdinalIgnoreCase))
                .Select(f => Path.GetFileNameWithoutExtension(f).Substring(4).ToLowerInvariant())
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .OrderBy(x => x, StringComparer.OrdinalIgnoreCase).ToList();
        }
    }
}

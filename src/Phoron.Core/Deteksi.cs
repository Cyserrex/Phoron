using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Phoron.Core
{
    /// <summary>
    /// Menemukan pengelola stack lain yang terpasang di komputer INI.
    ///
    /// Berkas phoron.ini dan berkas profil sering berpindah komputer - disalin,
    /// ikut backup, atau dibawa bersama folder Phoron. Yang tercatat di dalamnya
    /// adalah keadaan komputer ASAL: folder bin yang ada di sana, nomor versi
    /// yang ada di sana. Di komputer lain semua itu belum tentu berlaku, dan
    /// Phoron harus menyesuaikan diri, bukan memaksakan catatan lama.
    /// </summary>
    public static class Deteksi
    {
        /// <summary>
        /// Tempat baku pengelola yang lazim. Jalur "bin" ditulis apa adanya
        /// sesuai tata letak masing-masing: Laragon dan WAMP menaruh paketnya di
        /// bawah bin, XAMPP dan MAMP langsung di akar instalasinya.
        /// </summary>
        static readonly string[] PolaJalur =
        {
            @"{0}:\laragon\bin",
            @"{0}:\xampp",
            @"{0}:\wamp64\bin",
            @"{0}:\wamp\bin",
            @"{0}:\MAMP\bin",
        };

        static readonly string[] Drive = { "C", "D", "E", "F" };

        /// <summary>Folder bin milik pengelola lain yang benar-benar ada di komputer ini.</summary>
        public static List<string> FolderBinTerpasang()
        {
            var hasil = new List<string>();
            foreach (var d in Drive)
                foreach (var pola in PolaJalur)
                {
                    var p = string.Format(pola, d);
                    if (Directory.Exists(p)
                        && !hasil.Any(x => string.Equals(x, p, StringComparison.OrdinalIgnoreCase)))
                        hasil.Add(p);
                }
            return hasil;
        }

        /// <summary>
        /// Folder bin terpasang yang BELUM terdaftar - dipakai untuk menawarkan
        /// diri, bukan menambah diam-diam. Menambah folder bin mengubah daftar
        /// versi yang terlihat, dan itu harus jadi keputusan pengguna.
        /// </summary>
        public static List<string> BelumTerdaftar(IEnumerable<string> terdaftar)
        {
            var ada = new HashSet<string>(
                (terdaftar ?? Enumerable.Empty<string>()).Select(x => (x ?? "").TrimEnd('\\')),
                StringComparer.OrdinalIgnoreCase);
            return FolderBinTerpasang().Where(p => !ada.Contains(p.TrimEnd('\\'))).ToList();
        }

        /// <summary>Satu folder proyek yang ditemukan, berikut asalnya untuk ditampilkan.</summary>
        public sealed class FolderProyek
        {
            public string Jalur { get; set; }
            /// <summary>"Laragon", "XAMPP", "WAMP", atau profil Phoron lain.</summary>
            public string Sumber { get; set; }
        }

        /// <summary>
        /// Folder proyek (document root) milik pengelola lain di komputer ini.
        ///
        /// Konfigurasi pengelolanya dibaca DULU, baru tempat bakunya: orang yang
        /// memindahkan www Laragon ke D:\kerja tetap ditemukan, dan itulah yang
        /// benar-benar dipakai Laragon - bukan C:\laragon\www yang mungkin
        /// tertinggal kosong. Tempat baku tetap ikut kalau isinya ada, karena
        /// XAMPP yang disalin ke drive lain masih menyebut jalur drive asalnya.
        /// Hanya folder yang benar-benar ada yang dikembalikan.
        /// </summary>
        /// <param name="akarDrive">Akar yang dipindai, mis. "C:\". Bawaan C: sampai F:; uji memakai folder sementara.</param>
        public static List<FolderProyek> FolderProyekTerpasang(IEnumerable<string> akarDrive = null)
        {
            var hasil = new List<FolderProyek>();
            Action<string, string> tambah = (jalur, sumber) =>
            {
                if (string.IsNullOrWhiteSpace(jalur)) return;
                jalur = jalur.Trim().Trim('"').Replace('/', '\\').TrimEnd('\\');
                // Jalur ber-${VAR} milik httpd.conf tidak bisa diurai di sini.
                if (jalur.Length == 0 || jalur.Contains("$") || !Directory.Exists(jalur)) return;
                if (hasil.Any(x => string.Equals(x.Jalur, jalur, StringComparison.OrdinalIgnoreCase))) return;
                hasil.Add(new FolderProyek { Jalur = jalur, Sumber = sumber });
            };

            foreach (var akar in akarDrive ?? Drive.Select(d => d + @":\"))
            {
                // Laragon: usr\laragon.ini mencatat DocumentRoot dan daftar
                // folder yang pernah dipakai (DocumentRootList, dipisah "|").
                var laragon = Path.Combine(akar, "laragon");
                foreach (var nilai in NilaiIni(Path.Combine(laragon, @"usr\laragon.ini"), "DocumentRoot", "DocumentRootList"))
                    foreach (var j in nilai.Split('|')) tambah(j, "Laragon");
                tambah(Path.Combine(laragon, "www"), "Laragon");

                // XAMPP: baris DocumentRoot di httpd.conf-nya, lalu htdocs.
                var xampp = Path.Combine(akar, "xampp");
                tambah(DocumentRootApache(Path.Combine(xampp, @"apache\conf\httpd.conf")), "XAMPP");
                tambah(Path.Combine(xampp, "htdocs"), "XAMPP");

                tambah(Path.Combine(akar, @"wamp64\www"), "WAMP");
                tambah(Path.Combine(akar, @"wamp\www"), "WAMP");
            }
            return hasil;
        }

        /// <summary>
        /// Folder proyek yang belum terdaftar - untuk DITAWARKAN, sama seperti
        /// folder bin: menambah folder proyek mengubah daftar situs dan bisa
        /// memunculkan nama bentrok, jadi itu keputusan pengguna. Folder milik
        /// profil Phoron lain ikut ditawarkan; berguna saat membuat profil baru.
        /// </summary>
        /// <param name="terdaftar">Folder profil ini, plus www bawaan Phoron bila daftarnya kosong.</param>
        public static List<FolderProyek> FolderProyekBelumTerdaftar(
            IEnumerable<string> terdaftar, IEnumerable<Profile> profilLain = null, IEnumerable<string> akarDrive = null)
        {
            var ada = new HashSet<string>(
                (terdaftar ?? Enumerable.Empty<string>()).Select(x => (x ?? "").Trim().TrimEnd('\\')),
                StringComparer.OrdinalIgnoreCase);
            var hasil = new List<FolderProyek>();
            Action<FolderProyek> tambah = f =>
            {
                if (ada.Add(f.Jalur)) hasil.Add(f);
            };
            foreach (var f in FolderProyekTerpasang(akarDrive)) tambah(f);
            foreach (var p in profilLain ?? Enumerable.Empty<Profile>())
                foreach (var r in p.ProjectRoots ?? new List<string>())
                {
                    var j = (r ?? "").Trim().TrimEnd('\\');
                    if (j.Length > 0 && Directory.Exists(j))
                        tambah(new FolderProyek { Jalur = j, Sumber = Lang.T("profil \"{0}\"", p.Name) });
                }
            return hasil;
        }

        /// <summary>Nilai kunci "kunci=nilai" dari berkas ini, di seksi mana pun.</summary>
        static IEnumerable<string> NilaiIni(string berkas, params string[] kunci)
        {
            if (!File.Exists(berkas)) yield break;
            string[] baris;
            try { baris = File.ReadAllLines(berkas); } catch (IOException) { yield break; } catch (UnauthorizedAccessException) { yield break; }
            foreach (var b in baris)
            {
                var i = b.IndexOf('=');
                if (i <= 0) continue;
                var k = b.Substring(0, i).Trim();
                if (kunci.Any(x => string.Equals(x, k, StringComparison.OrdinalIgnoreCase)))
                    yield return b.Substring(i + 1);
            }
        }

        /// <summary>DocumentRoot pertama yang tidak dikomentari di httpd.conf, atau null.</summary>
        static string DocumentRootApache(string httpdConf)
        {
            if (!File.Exists(httpdConf)) return null;
            try
            {
                foreach (var b in File.ReadAllLines(httpdConf))
                {
                    var t = b.Trim();
                    if (t.StartsWith("DocumentRoot ", StringComparison.OrdinalIgnoreCase)
                        || t.StartsWith("DocumentRoot\t", StringComparison.OrdinalIgnoreCase))
                        return t.Substring("DocumentRoot".Length).Trim();
                }
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
            return null;
        }
    }
}

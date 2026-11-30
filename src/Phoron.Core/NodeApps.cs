using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;

namespace Phoron.Core
{
    /// <summary>
    /// Satu proyek Node/TypeScript yang didaftarkan pengguna - Next.js, Astro,
    /// Vite, apa pun yang dijalankan lewat skrip di package.json.
    /// </summary>
    public class NodeApp
    {
        /// <summary>Folder proyek. Jadi kunci; boleh di mana saja, tidak harus di www.</summary>
        public string Path { get; set; }
        public string Name { get; set; }
        /// <summary>Nama skrip di package.json, mis. "dev".</summary>
        public string Script { get; set; }
        /// <summary>npm | pnpm | yarn | bun</summary>
        public string Manager { get; set; }
        /// <summary>Nama folder paket Node yang dipakai; kosong = ikut PATH sistem.</summary>
        public string NodeId { get; set; }
        /// <summary>Port tetap proyek ini; 0 = biarkan server pengembangannya memilih.</summary>
        public int Port { get; set; }

        public NodeApp()
        {
            Script = "dev";
            Manager = "npm";
            NodeId = "";
            Name = "";
        }

        public string DisplayName
        {
            get
            {
                if (!string.IsNullOrWhiteSpace(Name)) return Name;
                return string.IsNullOrEmpty(Path) ? "(tanpa nama)" : System.IO.Path.GetFileName(Path.TrimEnd('\\'));
            }
        }

        public override string ToString() { return DisplayName; }
    }

    /// <summary>Baca/tulis daftar proyek Node di &lt;root&gt;\apps.ini.</summary>
    public static class NodeAppStore
    {
        static string FilePath { get { return System.IO.Path.Combine(Paths.Root, "apps.ini"); } }

        public static List<NodeApp> LoadAll()
        {
            var list = new List<NodeApp>();
            var ini = Ini.Load(FilePath);
            foreach (var section in ini.Sections)
            {
                if (string.IsNullOrWhiteSpace(section)) continue;
                list.Add(new NodeApp
                {
                    Path = section,
                    Name = ini.Get(section, "nama", ""),
                    Script = ini.Get(section, "skrip", "dev"),
                    Manager = ini.Get(section, "manager", "npm"),
                    NodeId = ini.Get(section, "node", ""),
                    Port = Math.Max(0, ini.GetInt(section, "port", 0)),
                });
            }
            return list;
        }

        public static void SaveAll(IEnumerable<NodeApp> apps)
        {
            var ini = new Ini();
            foreach (var a in apps)
            {
                if (string.IsNullOrWhiteSpace(a.Path)) continue;
                var s = a.Path.TrimEnd('\\');
                ini.Set(s, "nama", a.Name ?? "");
                ini.Set(s, "skrip", a.Script ?? "dev");
                ini.Set(s, "manager", a.Manager ?? "npm");
                ini.Set(s, "node", a.NodeId ?? "");
                ini.Set(s, "port", a.Port > 0 ? a.Port.ToString() : "");
            }
            ini.Save(FilePath,
                "Proyek Node/TypeScript yang terdaftar di Phoron.\n" +
                "Nama seksi = folder proyeknya. Boleh disunting tangan.");
            Jarak.BerkasPengguna.Tandai();
        }
    }

    /// <summary>
    /// Seberapa sering tiap proyek Node dijalankan dari jendela Phoron, untuk
    /// mengurutkan kartu di Beranda.
    ///
    /// Sengaja berkas sendiri (node_pakai.ini), bukan kunci baru di apps.ini:
    /// apps.ini juga dibaca phorond dan dijaga setara byte demi byte dengan
    /// versi Rust, sedangkan catatan ini murni urusan tampilan di UI. Ditulis
    /// hanya oleh UI, jadi tidak berebut dengan daemon. Gagal baca/tulis
    /// diabaikan: paling buruk urutannya kembali ke urutan apps.ini.
    /// </summary>
    public static class NodePemakaian
    {
        public sealed class Catatan
        {
            public int Kali;
            public DateTime Terakhir;
        }

        const string FormatWaktu = "yyyy-MM-dd HH:mm:ss";
        static readonly object _kunci = new object();
        static Dictionary<string, Catatan> _cache;
        static string _cacheJalur;

        static string FilePath { get { return System.IO.Path.Combine(Paths.Root, "node_pakai.ini"); } }

        static string Kunci(string folder) { return (folder ?? "").Trim().TrimEnd('\\'); }

        /// <summary>
        /// Catatan semua proyek, kunci = folder (tanpa beda besar-kecil huruf).
        /// Dibaca dari disk sekali lalu disimpan di memori: Beranda menggambar
        /// ulang kartu Node tiap kali server pengembangan mencetak sesuatu.
        /// </summary>
        public static Dictionary<string, Catatan> Semua()
        {
            lock (_kunci)
            {
                var jalur = FilePath;
                if (_cache != null && string.Equals(_cacheJalur, jalur, StringComparison.OrdinalIgnoreCase)) return _cache;
                var hasil = new Dictionary<string, Catatan>(StringComparer.OrdinalIgnoreCase);
                try
                {
                    var ini = Ini.Load(jalur);
                    foreach (var s in ini.Sections)
                    {
                        var k = Kunci(s);
                        if (k.Length == 0) continue;
                        DateTime t;
                        DateTime.TryParseExact(ini.Get(s, "terakhir", ""), FormatWaktu,
                            System.Globalization.CultureInfo.InvariantCulture,
                            System.Globalization.DateTimeStyles.None, out t);
                        hasil[k] = new Catatan { Kali = Math.Max(0, ini.GetInt(s, "kali", 0)), Terakhir = t };
                    }
                }
                catch { }
                _cache = hasil;
                _cacheJalur = jalur;
                return hasil;
            }
        }

        /// <summary>Tambah satu pemakaian proyek ini dan simpan.</summary>
        public static void Catat(string folder) { Catat(folder, DateTime.Now); }

        public static void Catat(string folder, DateTime waktu)
        {
            var k = Kunci(folder);
            if (k.Length == 0) return;
            lock (_kunci)
            {
                var semua = Semua();
                Catatan c;
                if (!semua.TryGetValue(k, out c)) semua[k] = c = new Catatan();
                c.Kali++;
                c.Terakhir = waktu;
                try
                {
                    var ini = new Ini();
                    foreach (var kv in semua.OrderBy(x => x.Key, StringComparer.OrdinalIgnoreCase))
                    {
                        ini.Set(kv.Key, "kali", kv.Value.Kali.ToString(System.Globalization.CultureInfo.InvariantCulture));
                        ini.Set(kv.Key, "terakhir", kv.Value.Terakhir == default(DateTime) ? ""
                            : kv.Value.Terakhir.ToString(FormatWaktu, System.Globalization.CultureInfo.InvariantCulture));
                    }
                    ini.Save(FilePath,
                        "Seberapa sering tiap proyek Node dijalankan dari Phoron.\n" +
                        "Hanya untuk urutan kartu di Beranda; boleh dihapus.");
                }
                catch { }
            }
        }

        /// <summary>
        /// Urutan tampil: paling sering dijalankan dulu, seri = yang terakhir
        /// dipakai, seri lagi = urutan apps.ini (OrderBy LINQ stabil). Sengaja
        /// TIDAK mendahulukan yang sedang jalan: kartu tidak boleh melompat
        /// tempat hanya karena proyeknya dijalankan atau dihentikan.
        /// </summary>
        public static List<NodeApp> Urutkan(IEnumerable<NodeApp> apps)
        {
            var pakai = Semua();
            Func<NodeApp, Catatan> ambil = a =>
            {
                Catatan c;
                return pakai.TryGetValue(Kunci(a.Path), out c) ? c : null;
            };
            return (apps ?? Enumerable.Empty<NodeApp>())
                .OrderByDescending(a => { var c = ambil(a); return c == null ? 0 : c.Kali; })
                .ThenByDescending(a => { var c = ambil(a); return c == null ? default(DateTime) : c.Terakhir; })
                .ToList();
        }

        /// <summary>Lupakan salinan di memori (uji, atau berkas disunting di luar).</summary>
        public static void Lupakan() { lock (_kunci) { _cache = null; _cacheJalur = null; } }
    }

    /// <summary>Membaca package.json tanpa pustaka JSON - hanya bagian yang benar-benar dipakai.</summary>
    public static class PackageJson
    {
        /// <summary>
        /// Nama-nama skrip di package.json, menurut urutan tulisnya.
        ///
        /// Sengaja tidak memakai pengurai JSON penuh: Core tidak menarik satu pun
        /// dependensi, dan yang dibutuhkan di sini hanya kunci di dalam objek
        /// "scripts". Nilainya diabaikan, jadi tanda kutip di dalam perintah
        /// (mis. "astro check && astro build") tidak perlu diurai sama sekali.
        /// </summary>
        public static List<string> Scripts(string folder)
        {
            var hasil = new List<string>();
            var file = Path.Combine(folder ?? "", "package.json");
            if (!File.Exists(file)) return hasil;

            string teks;
            try { teks = File.ReadAllText(file); } catch { return hasil; }

            var mulai = teks.IndexOf("\"scripts\"", StringComparison.Ordinal);
            if (mulai < 0) return hasil;
            var buka = teks.IndexOf('{', mulai);
            if (buka < 0) return hasil;

            // Cari kurung tutup pasangannya dengan menghitung kedalaman, sambil
            // melewati isi string - nilai skrip bisa memuat { atau } sendiri.
            int dalam = 0, i = buka;
            bool diString = false;
            for (; i < teks.Length; i++)
            {
                var c = teks[i];
                if (diString)
                {
                    if (c == '\\') { i++; continue; }
                    if (c == '"') diString = false;
                    continue;
                }
                if (c == '"') { diString = true; continue; }
                if (c == '{') dalam++;
                else if (c == '}') { dalam--; if (dalam == 0) break; }
            }
            if (i >= teks.Length) return hasil;

            var isi = teks.Substring(buka + 1, i - buka - 1);
            foreach (Match m in Regex.Matches(isi, "\"((?:[^\"\\\\]|\\\\.)*)\"\\s*:"))
            {
                var nama = m.Groups[1].Value;
                if (nama.Length > 0 && !hasil.Contains(nama)) hasil.Add(nama);
            }
            return hasil;
        }

        /// <summary>Pengelola paket menurut berkas kunci yang ada di folder proyek.</summary>
        public static string DetectManager(string folder)
        {
            if (string.IsNullOrEmpty(folder)) return "npm";
            if (File.Exists(Path.Combine(folder, "pnpm-lock.yaml"))) return "pnpm";
            if (File.Exists(Path.Combine(folder, "yarn.lock"))) return "yarn";
            if (File.Exists(Path.Combine(folder, "bun.lockb"))
                || File.Exists(Path.Combine(folder, "bun.lock"))) return "bun";
            return "npm";
        }

        /// <summary>Kerangka yang terdeteksi, sekadar keterangan di layar.</summary>
        public static string DetectFramework(string folder)
        {
            var file = Path.Combine(folder ?? "", "package.json");
            if (!File.Exists(file)) return "";
            string teks;
            try { teks = File.ReadAllText(file); } catch { return ""; }
            foreach (var k in new[] { "next", "astro", "nuxt", "vite", "@sveltejs/kit",
                                      "@angular/core", "react-scripts", "express", "nest" })
                if (Regex.IsMatch(teks, "\"" + Regex.Escape(k) + "\"\\s*:")) return k;
            return "";
        }

        public static bool LooksLikeNodeProject(string folder)
        {
            return !string.IsNullOrEmpty(folder) && File.Exists(Path.Combine(folder, "package.json"));
        }

        public static bool HasNodeModules(string folder)
        {
            return !string.IsNullOrEmpty(folder) && Directory.Exists(Path.Combine(folder, "node_modules"));
        }
    }
}

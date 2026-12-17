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

        /// <summary>
        /// Proyek baru dari sebuah folder: pengelola paket dari berkas kunci,
        /// skrip baku dari yang benar-benar ada - "dev" pada kebanyakan proyek,
        /// tapi sebagian hanya punya "start".
        /// </summary>
        public static NodeApp DariFolder(string folder)
        {
            var app = new NodeApp
            {
                Path = (folder ?? "").TrimEnd('\\'),
                Manager = PackageJson.DetectManager(folder),
            };
            var skrip = PackageJson.Scripts(folder);
            app.Script = skrip.FirstOrDefault(s => s == "dev")
                      ?? skrip.FirstOrDefault(s => s == "start")
                      ?? skrip.FirstOrDefault() ?? "dev";
            return app;
        }

        /// <summary>Salin isi proyek lain ke objek INI (lihat Engine.Reload).</summary>
        public void SalinDari(NodeApp a)
        {
            Path = a.Path;
            Name = a.Name;
            Script = a.Script;
            Manager = a.Manager;
            NodeId = a.NodeId;
            Port = a.Port;
        }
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
    /// Seberapa sering tiap proyek Node dijalankan, untuk mengurutkan kartu di
    /// Beranda dan daftar di halaman Node (menu baki phorond memakai urutan
    /// yang sama).
    ///
    /// Sejak 1.43 berkas node_pakai.ini DITULIS phorond (node_pakai.rs) tiap
    /// kali proyek berhasil dijalankan - dari jendela ini maupun dari menu
    /// baki. Dulu UI yang menulis, sehingga proyek yang dijalankan dari baki
    /// tidak terhitung. Di sini hanya dibaca; formatnya tidak berubah.
    /// Sengaja berkas sendiri, bukan kunci baru di apps.ini: apps.ini disunting
    /// halaman Node, sedangkan catatan ini murni urusan urutan tampil. Gagal
    /// baca diabaikan: paling buruk urutannya kembali ke urutan apps.ini.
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
        static long _cacheWaktu, _cachePanjang;

        static string FilePath { get { return System.IO.Path.Combine(Paths.Root, "node_pakai.ini"); } }

        static string Kunci(string folder) { return (folder ?? "").Trim().TrimEnd('\\'); }

        /// <summary>
        /// Catatan semua proyek, kunci = folder (tanpa beda besar-kecil huruf).
        /// Disimpan di memori: Beranda menggambar ulang kartu Node tiap kali
        /// server pengembangan mencetak sesuatu. Tapi penulisnya daemon, jadi
        /// tiap panggilan memeriksa waktu tulis dan panjang berkasnya - satu
        /// stat, jauh lebih murah daripada mengurai ulang - dan membaca ulang
        /// bila berubah.
        /// </summary>
        public static Dictionary<string, Catatan> Semua()
        {
            lock (_kunci)
            {
                var jalur = FilePath;
                long waktu = 0, panjang = -1;
                try
                {
                    var fi = new FileInfo(jalur);
                    if (fi.Exists) { waktu = fi.LastWriteTimeUtc.Ticks; panjang = fi.Length; }
                }
                catch { }
                if (_cache != null && string.Equals(_cacheJalur, jalur, StringComparison.OrdinalIgnoreCase)
                    && waktu == _cacheWaktu && panjang == _cachePanjang) return _cache;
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
                _cacheWaktu = waktu;
                _cachePanjang = panjang;
                return hasil;
            }
        }

        /// <summary>
        /// Urutan tampil: paling sering dijalankan dulu, seri = yang terakhir
        /// dipakai, seri lagi = urutan apps.ini (OrderBy LINQ stabil). Sengaja
        /// TIDAK mendahulukan yang sedang jalan: kartu tidak boleh melompat
        /// tempat hanya karena proyeknya dijalankan atau dihentikan. Padanannya
        /// di daemon: node_pakai::urutkan.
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

        /// <summary>Lupakan salinan di memori (uji).</summary>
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

        /// <summary>
        /// Monorepo: package.json memuat "workspaces" (npm, yarn, bun) atau ada
        /// pnpm-workspace.yaml. Aplikasinya biasanya di apps\* atau packages\*,
        /// jadi pemindaian tetap masuk ke dalamnya.
        /// </summary>
        public static bool PunyaWorkspaces(string folder)
        {
            if (string.IsNullOrEmpty(folder)) return false;
            if (File.Exists(Path.Combine(folder, "pnpm-workspace.yaml"))) return true;
            var file = Path.Combine(folder, "package.json");
            if (!File.Exists(file)) return false;
            try { return Regex.IsMatch(File.ReadAllText(file), "\"workspaces\"\\s*:"); }
            catch { return false; }
        }
    }

    /// <summary>
    /// Satu proyek yang ditemukan saat memindai folder induk. Belum terdaftar
    /// apa-apa - pengguna yang memilih mana yang ditambahkan.
    /// </summary>
    public sealed class TemuanNode
    {
        public string Folder { get; set; }
        public string Kerangka { get; set; }
        public List<string> Skrip { get; set; }

        /// <summary>
        /// Punya skrip "dev" atau "start": hampir pasti aplikasi yang bisa
        /// dijalankan. Tanpa keduanya biasanya pustaka atau paket bersama di
        /// monorepo - tetap ditampilkan, hanya tidak dicentang dari awal.
        /// </summary>
        public bool BisaDijalankan
        {
            get { return Skrip != null && (Skrip.Contains("dev") || Skrip.Contains("start")); }
        }

        public string Nama { get { return Path.GetFileName(Folder.TrimEnd('\\')); } }

        /// <summary>
        /// Perkiraan kapan proyek ini terakhir disentuh (UTC), dari berkas
        /// penanda - lihat NodePindai.TerakhirAktif. MinValue = tidak diketahui.
        /// </summary>
        public DateTime TerakhirAktif { get; set; }
    }

    public sealed class HasilPindai
    {
        public List<TemuanNode> Proyek = new List<TemuanNode>();
        /// <summary>Batas jumlah folder tercapai: mungkin masih ada proyek yang terlewat.</summary>
        public bool Terpotong;
        /// <summary>
        /// Ada folder di batas kedalaman yang masih punya subfolder dan tidak
        /// dimasuki: proyek di bawahnya (kalau ada) tidak ikut terlihat. Tanpa
        /// tanda ini daftar yang tampil terkesan lengkap padahal belum tentu.
        /// </summary>
        public bool AdaLebihDalam;
    }

    /// <summary>
    /// Mencari proyek Node di bawah satu folder induk, supaya pengguna cukup
    /// menunjuk D:\Claude alih-alih membuka dialog folder sekali per proyek.
    ///
    /// Aturannya sengaja ketat, karena yang dicari aplikasi, bukan setiap
    /// package.json di disk:
    /// - Begitu sebuah folder punya package.json, isinya tidak ditelusuri
    ///   lagi. Tanpa aturan ini satu proyek bisa memunculkan puluhan entri
    ///   dari paket-paket di dalamnya. Pengecualiannya monorepo
    ///   (lihat PackageJson.PunyaWorkspaces).
    /// - node_modules, folder hasil build, folder bertitik (.git, .next),
    ///   folder tersembunyi/sistem, dan junction dilewati. Junction juga
    ///   mencegah putaran tanpa ujung (folder yang menunjuk induknya).
    /// - Kedalaman dan jumlah folder dibatasi, jadi salah pilih D:\ tidak
    ///   membuat layar menunggu bermenit-menit.
    /// </summary>
    public static class NodePindai
    {
        public const int KedalamanBaku = 3;
        public const int BatasFolder = 5000;

        static readonly HashSet<string> Lewati = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
        {
            "node_modules", "bower_components", "vendor", "dist", "build", "out",
            "target", "bin", "obj", "coverage",
            "$RECYCLE.BIN", "System Volume Information", "Windows",
            "Program Files", "Program Files (x86)", "ProgramData", "AppData",
        };

        public static HasilPindai Cari(string akar, int kedalaman = KedalamanBaku, int batasFolder = BatasFolder)
        {
            var hasil = new HasilPindai();
            if (string.IsNullOrEmpty(akar) || !Directory.Exists(akar)) return hasil;
            // "C:\" dibiarkan apa adanya: "C:" tanpa garis miring berarti folder
            // kerja saat ini di drive C, bukan akar drive-nya.
            var a = akar.Length > 3 ? akar.TrimEnd('\\') : akar;
            int dikunjungi = 0;
            Telusuri(a, 0, kedalaman, hasil, ref dikunjungi, batasFolder);
            hasil.Proyek = hasil.Proyek.OrderBy(t => t.Folder, StringComparer.OrdinalIgnoreCase).ToList();
            return hasil;
        }

        static void Telusuri(string folder, int tingkat, int maks, HasilPindai hasil, ref int dikunjungi, int batas)
        {
            if (dikunjungi >= batas) { hasil.Terpotong = true; return; }
            dikunjungi++;

            if (PackageJson.LooksLikeNodeProject(folder))
            {
                hasil.Proyek.Add(new TemuanNode
                {
                    Folder = folder,
                    Kerangka = PackageJson.DetectFramework(folder),
                    Skrip = PackageJson.Scripts(folder),
                    TerakhirAktif = TerakhirAktif(folder),
                });
                if (!PackageJson.PunyaWorkspaces(folder)) return;
                // Aplikasi monorepo ada di apps\web atau packages\x: beri dua
                // tingkat lagi walau batas kedalamannya sudah habis.
                maks = Math.Max(maks, tingkat + 2);
            }
            string[] anak;
            try { anak = Directory.GetDirectories(folder); }
            catch { return; }
            if (tingkat >= maks)
            {
                if (anak.Any(BolehDimasuki)) hasil.AdaLebihDalam = true;
                return;
            }
            Array.Sort(anak, StringComparer.OrdinalIgnoreCase);
            foreach (var d in anak)
            {
                if (!BolehDimasuki(d)) continue;
                Telusuri(d, tingkat + 1, maks, hasil, ref dikunjungi, batas);
            }
        }

        static bool BolehDimasuki(string folder)
        {
            var nama = Path.GetFileName(folder);
            if (string.IsNullOrEmpty(nama) || nama[0] == '.' || Lewati.Contains(nama)) return false;
            try
            {
                var atr = File.GetAttributes(folder);
                if ((atr & (FileAttributes.ReparsePoint | FileAttributes.Hidden | FileAttributes.System)) != 0)
                    return false;
            }
            catch { return false; }
            return true;
        }

        static string Kunci(string folder) { return (folder ?? "").Trim().TrimEnd('\\'); }

        public static bool SudahTerdaftar(IEnumerable<NodeApp> apps, string folder)
        {
            var k = Kunci(folder);
            return apps.Any(x => string.Equals(Kunci(x.Path), k, StringComparison.OrdinalIgnoreCase));
        }

        /// <summary>
        /// Proyek terdaftar yang foldernya hilang, dipasangkan dengan temuan
        /// bernama folder sama - biasanya proyek yang dipindah ke drive lain
        /// (C:\Claude\x -> D:\Claude\x). Hanya pasangan yang tidak ragu:
        /// tepat satu calon, dan calon itu belum terdaftar atau diklaim proyek
        /// lain. Ini tetap tebakan dari nama, jadi pengguna yang memutuskan.
        /// </summary>
        public static List<KeyValuePair<NodeApp, TemuanNode>> CocokkanFolderHilang(
            IEnumerable<NodeApp> apps, IEnumerable<TemuanNode> temuan)
        {
            var daftar = apps.ToList();
            var bebas = temuan.Where(t => !SudahTerdaftar(daftar, t.Folder)).ToList();
            var hasil = new List<KeyValuePair<NodeApp, TemuanNode>>();
            var hilang = daftar.Where(a => !string.IsNullOrWhiteSpace(a.Path) && !Directory.Exists(a.Path)).ToList();
            foreach (var a in hilang)
            {
                var nama = Path.GetFileName(Kunci(a.Path));
                var calon = bebas.Where(t => string.Equals(t.Nama, nama, StringComparison.OrdinalIgnoreCase)).ToList();
                if (calon.Count != 1) continue;
                // Dua proyek hilang yang sama-sama bernama "web" berebut satu
                // calon: tidak ada yang dipasangkan.
                if (hilang.Count(h => string.Equals(Path.GetFileName(Kunci(h.Path)), nama, StringComparison.OrdinalIgnoreCase)) != 1)
                    continue;
                hasil.Add(new KeyValuePair<NodeApp, TemuanNode>(a, calon[0]));
            }
            return hasil;
        }

        /// <summary>Proyek yang tidak aktif lebih lama dari ini tidak dicentang dari awal.</summary>
        public const int HariMasihAktif = 90;

        /// <summary>
        /// Berkas penanda aktivitas. Tanggal folder proyek sendiri TIDAK bisa
        /// dipakai - ia hanya berubah bila isi langsungnya ditambah atau
        /// dihapus, bukan saat src\app\page.tsx disunting - dan memeriksa
        /// seluruh berkas terlalu mahal. Berkas-berkas ini berubah pada kegiatan
        /// yang nyata: git (commit, checkout, add, status dari editor), server
        /// pengembangan dijalankan (.next\trace, cache Vite/Astro/Nuxt/SvelteKit),
        /// npm/pnpm/yarn install, dan berkas ditambah di folder kode.
        /// </summary>
        static readonly string[] PenandaAktif =
        {
            @".git\index", @".git\logs\HEAD", ".git",
            @".next\trace", ".next", ".astro", ".nuxt", ".svelte-kit", @"node_modules\.vite",
            "package.json", "package-lock.json", "pnpm-lock.yaml", "yarn.lock", "bun.lockb",
            @"node_modules\.package-lock.json", @"node_modules\.modules.yaml",
            "src", "app", "pages",
        };

        /// <summary>Tanggal ubah terbaru di antara berkas penanda proyek ini (UTC), atau MinValue.</summary>
        public static DateTime TerakhirAktif(string folder)
        {
            var hasil = DateTime.MinValue;
            foreach (var rel in PenandaAktif)
            {
                var p = Path.Combine(folder, rel);
                DateTime t;
                try
                {
                    if (File.Exists(p)) t = File.GetLastWriteTimeUtc(p);
                    else if (Directory.Exists(p)) t = Directory.GetLastWriteTimeUtc(p);
                    else continue;
                }
                catch { continue; }
                // Jam berkas dari arsip/komputer lain bisa di masa depan: jangan
                // biarkan satu berkas aneh menang atas semua proyek lain.
                if (t > DateTime.UtcNow.AddDays(1)) continue;
                if (t > hasil) hasil = t;
            }
            return hasil;
        }

        /// <summary>Yang terakhir aktif lebih dulu; seri (atau tak diketahui) urut nama folder.</summary>
        public static List<TemuanNode> UrutAktif(IEnumerable<TemuanNode> temuan)
        {
            return (temuan ?? Enumerable.Empty<TemuanNode>())
                .OrderByDescending(t => t.TerakhirAktif)
                .ThenBy(t => t.Folder, StringComparer.OrdinalIgnoreCase).ToList();
        }

        public static bool MasihAktif(TemuanNode t, DateTime sekarangUtc)
        {
            return t.TerakhirAktif != DateTime.MinValue
                   && (sekarangUtc - t.TerakhirAktif).TotalDays <= HariMasihAktif;
        }

        /// <summary>"aktif 3 hari lalu" - dihitung per tanggal kalender setempat, bukan per 24 jam.</summary>
        public static string TeksAktif(DateTime terakhirUtc, DateTime sekarangUtc)
        {
            if (terakhirUtc == DateTime.MinValue) return Lang.T("waktu aktif tidak diketahui");
            var hari = (int)(sekarangUtc.ToLocalTime().Date - terakhirUtc.ToLocalTime().Date).TotalDays;
            if (hari <= 0) return Lang.T("aktif hari ini");
            if (hari == 1) return Lang.T("aktif kemarin");
            if (hari < 60) return Lang.T("aktif {0} hari lalu", hari);
            if (hari < 365) return Lang.T("aktif {0} bulan lalu", hari / 30);
            return Lang.T("aktif {0} tahun lalu", hari / 365);
        }

        /// <summary>
        /// Folder dev yang lazim, relatif terhadap folder pengguna dan akar
        /// drive. Hanya pelengkap: dipindai kalau memang ada.
        /// </summary>
        static readonly string[] FolderDevPengguna = { @"source\repos", @"Documents\GitHub", "projects", "dev", "code" };
        static readonly string[] FolderDevDrive = { "Projects", "dev", "code" };

        /// <summary>
        /// Folder induk yang layak dipindai untuk "Deteksi otomatis".
        ///
        /// Proyek Node tidak punya tempat baku seperti laragon\www, jadi yang
        /// dipakai petunjuk, urut dari yang paling kuat: (1) induk proyek yang
        /// sudah terdaftar - proyek baru hampir selalu tinggal bersebelahan
        /// dengan yang lama; (2) folder proyek PHP di profil; (3) folder dev yang
        /// lazim. Akar drive dan folder pengguna itu sendiri TIDAK dipindai: isinya
        /// terlalu luas, dan batas 5000 folder akan habis sebelum menemukan apa pun.
        /// Folder yang berada di dalam akar lain dibuang - sudah ikut terpindai.
        /// </summary>
        public static List<string> AkarDeteksi(IEnumerable<NodeApp> apps, IEnumerable<Profile> profil,
                                               string rumah = null, IEnumerable<string> akarDrive = null)
        {
            if (rumah == null) rumah = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            var calon = new List<string>();
            foreach (var a in apps ?? Enumerable.Empty<NodeApp>())
            {
                var k = Kunci(a.Path);
                if (k.Length > 0) calon.Add(Path.GetDirectoryName(k));
            }
            foreach (var p in profil ?? Enumerable.Empty<Profile>())
                calon.AddRange(p.ProjectRoots ?? new List<string>());
            if (!string.IsNullOrEmpty(rumah))
                calon.AddRange(FolderDevPengguna.Select(f => Path.Combine(rumah, f)));
            foreach (var d in akarDrive ?? new[] { @"C:\", @"D:\", @"E:\", @"F:\" })
                calon.AddRange(FolderDevDrive.Select(f => Path.Combine(d, f)));

            var rumahK = Kunci(rumah);
            var unik = new List<string>();
            foreach (var c in calon)
            {
                var k = Kunci(c);
                if (k.Length <= 3 || string.Equals(k, rumahK, StringComparison.OrdinalIgnoreCase)) continue;
                if (!Directory.Exists(k)) continue;
                if (!unik.Any(u => string.Equals(u, k, StringComparison.OrdinalIgnoreCase))) unik.Add(k);
            }
            return unik.Where(u => !unik.Any(lain => !ReferenceEquals(lain, u)
                       && u.StartsWith(lain + "\\", StringComparison.OrdinalIgnoreCase))).ToList();
        }

        /// <summary>
        /// Memindai beberapa akar sekaligus dan hanya mengembalikan proyek yang
        /// BELUM terdaftar. Berbeda dari "Tambah proyek" yang sengaja
        /// menampilkan proyek terdaftar (abu-abu) supaya terlihat pemindaiannya
        /// sampai ke sana: di sini sebagian besar temuan pasti proyek terdaftar,
        /// dan menampilkannya hanya menenggelamkan yang baru.
        /// </summary>
        public static HasilPindai CariBanyak(IEnumerable<string> akar, IEnumerable<NodeApp> apps)
        {
            var terdaftar = (apps ?? Enumerable.Empty<NodeApp>()).ToList();
            var hasil = new HasilPindai();
            foreach (var a in akar ?? Enumerable.Empty<string>())
            {
                var h = Cari(a);
                hasil.Terpotong |= h.Terpotong;
                hasil.AdaLebihDalam |= h.AdaLebihDalam;
                foreach (var t in h.Proyek)
                    if (!SudahTerdaftar(terdaftar, t.Folder)
                        && !hasil.Proyek.Any(x => string.Equals(Kunci(x.Folder), Kunci(t.Folder), StringComparison.OrdinalIgnoreCase)))
                        hasil.Proyek.Add(t);
            }
            hasil.Proyek = hasil.Proyek.OrderBy(t => t.Folder, StringComparer.OrdinalIgnoreCase).ToList();
            return hasil;
        }
    }
}

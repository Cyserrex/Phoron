using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Phoron.Core
{
    /// <summary>Satu versi yang bisa diunduh.</summary>
    public class RemotePackage
    {
        public BinKind Kind;
        /// <summary>
        /// Nama folder tujuan. Properti, bukan field: ComboBox menampilkannya
        /// lewat DisplayMemberPath, dan binding WPF tidak bisa membaca field -
        /// gagalnya berupa daftar yang tampil kosong tanpa pesan apa pun.
        /// </summary>
        public string Name { get; set; }
        public string Url { get; set; }
        public string Version { get; set; }
        public string Note { get; set; }

        public RemotePackage() { Version = ""; Note = ""; }

        public override string ToString() { return Name; }
    }

    /// <summary>
    /// Mengunduh dan mengekstrak versi baru ke folder bin milik Phoron.
    /// Daftar PHP diambil langsung dari windows.php.net dan daftar Apache dari
    /// apachelounge.com; MySQL dan Nginx dari katalog di etc\catalog.ini.
    /// </summary>
    public static class Downloader
    {
        const string PhpBase = "https://windows.php.net/downloads/releases/";
        const string ApacheBase = "https://www.apachelounge.com";

        /// <summary>
        /// Halaman unduh Apache Lounge, yang terbaru lebih dulu. Halaman utamanya
        /// hanya memuat toolset terbaru; build terakhir tiap toolset lama ada di
        /// halamannya sendiri, dan masih berguna untuk PHP dari toolset itu.
        /// </summary>
        static readonly string[] HalamanApache =
            { "/download/", "/download/VS18/", "/download/VS17/", "/download/VS16/" };

        /// <summary>
        /// Alamat bawaan katalog sampai 1.43.23 yang sudah mati, beserta gantinya
        /// (null = buang; Apache kini punya daftarnya sendiri). catalog.ini yang
        /// sudah terlanjur ada di komputer orang masih memuatnya, dan berkas itu
        /// milik pengguna: yang diganti bacaannya, bukan isinya.
        /// </summary>
        static readonly Dictionary<string, string> AlamatMati =
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            { "https://www.apachelounge.com/download/VS17/binaries/httpd-2.4.62-240904-win64-VS17.zip", null },
            { "https://www.apachelounge.com/download/VS17/binaries/httpd-2.4.58-win64-VS17.zip", null },
            { "https://dev.mysql.com/get/Downloads/MySQL-8.0/mysql-8.0.39-winx64.zip", MySql80 },
            { "https://dev.mysql.com/get/Downloads/MySQL-5.7/mysql-5.7.44-winx64.zip", MySql57 },
        };

        // dev.mysql.com menolak klien otomatis (403); CDN-nya tidak, dan folder
        // archives di sana menyimpan versi lama seterusnya.
        const string MySql80 = "https://cdn.mysql.com/archives/mysql-8.0/mysql-8.0.39-winx64.zip";
        const string MySql57 = "https://cdn.mysql.com/archives/mysql-5.7/mysql-5.7.44-winx64.zip";

        static Downloader()
        {
            // .NET Framework 4.8 masih default ke protokol lama pada beberapa mesin;
            // tanpa baris ini unduhan gagal dengan "koneksi ditutup" yang menyesatkan.
            try { ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12 | (SecurityProtocolType)3072; }
            catch { }
        }

        public static async Task<List<RemotePackage>> ListPhpAsync()
        {
            var list = new List<RemotePackage>();
            string html;
            try { html = await GetStringAsync(PhpBase); }
            catch (Exception ex) { throw new Exception(Lang.T("Tidak bisa membaca daftar PHP: {0}", ex.Message)); }

            // Indeks berkasnya HTML biasa; nama arsip yang menarik selalu berbentuk
            // php-<versi>-Win32-<toolset>-x64.zip. Paket debug dan devel dilewati.
            var rx = new Regex("php-(\\d+\\.\\d+\\.\\d+)-(nts-)?Win32-(vc|vs)(\\d+)-(x64|x86)\\.zip",
                               RegexOptions.IgnoreCase);
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (Match m in rx.Matches(html))
            {
                var name = m.Value;
                if (!seen.Add(name)) continue;
                list.Add(new RemotePackage
                {
                    Kind = BinKind.Php,
                    Name = Path.GetFileNameWithoutExtension(name),
                    Url = PhpBase + name,
                    Version = m.Groups[1].Value,
                    Note = string.IsNullOrEmpty(m.Groups[2].Value) ? Lang.T("Thread Safe") : Lang.T("Non Thread Safe"),
                });
            }
            return list.OrderByDescending(p => new BinPackage { Version = p.Version }.Parsed)
                       .ThenBy(p => p.Name).ToList();
        }

        /// <summary>
        /// Apache yang SEDANG tersedia di Apache Lounge. Tidak ditulis mati di
        /// katalog: situs itu menghapus build lama tiap kali versi baru terbit,
        /// dan nama berkasnya memuat tanggal - jadi alamat yang ditulis hari ini
        /// mati beberapa minggu kemudian.
        /// </summary>
        public static async Task<List<RemotePackage>> ListApacheAsync()
        {
            Exception galat = null;
            var isi = await Task.WhenAll(HalamanApache.Select(async h =>
            {
                // Satu halaman toolset yang hilang tidak boleh membatalkan sisanya.
                try { return await GetStringAsync(ApacheBase + h); }
                catch (Exception ex) { galat = ex; return ""; }
            }));
            var list = UraiApache(string.Concat(isi));
            if (list.Count == 0)
                throw new Exception(Lang.T("Tidak bisa membaca daftar Apache: {0}",
                    galat != null ? galat.Message : ApacheBase + HalamanApache[0]));
            return list;
        }

        /// <summary>
        /// Tautan httpd di halaman Apache Lounge. Dipisah dari pengambilannya
        /// supaya bisa diuji tanpa jaringan.
        ///
        /// Namanya disusun ulang tanpa tanggal ("httpd-2.4.72-win64-VS18"),
        /// bentuk yang sama dengan folder milik Laragon: dari situlah pemindai
        /// membaca versi, arsitektur, dan toolsetnya.
        /// </summary>
        public static List<RemotePackage> UraiApache(string html)
        {
            // Tanda kutip di ujung memisahkan arsipnya dari .zip.asc dan .zip.txt.
            var rx = new Regex("/download/vs\\d+/binaries/httpd-(\\d+\\.\\d+\\.\\d+)(?:-\\d+)?-(win64|win32)-(vs\\d+)\\.zip(?=[\"'])",
                               RegexOptions.IgnoreCase);
            var sudah = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var list = new List<RemotePackage>();
            foreach (Match m in rx.Matches(html ?? ""))
            {
                var nama = "httpd-" + m.Groups[1].Value + "-" + m.Groups[2].Value.ToLowerInvariant()
                           + "-" + m.Groups[3].Value.ToUpperInvariant();
                if (!sudah.Add(nama)) continue;
                list.Add(new RemotePackage
                {
                    Kind = BinKind.Apache,
                    Name = nama,
                    Url = ApacheBase + m.Value,
                    Version = m.Groups[1].Value,
                });
            }
            // 64-bit lebih dulu: yang teratas terpilih sendiri, dan Apache 32-bit
            // tidak bisa memuat PHP 64-bit.
            return list.OrderBy(p => p.Name.Contains("-win32-"))
                       .ThenByDescending(p => new BinPackage { Version = p.Version }.Parsed)
                       .ToList();
        }

        /// <summary>Katalog MySQL/Nginx (dan apa pun yang ditambahkan pengguna) di etc\catalog.ini.</summary>
        public static List<RemotePackage> Catalog()
        {
            var path = Path.Combine(Paths.Etc, "catalog.ini");
            if (!File.Exists(path)) WriteDefaultCatalog(path);
            var ini = Ini.Load(path);
            var list = new List<RemotePackage>();
            foreach (var section in new[] { "apache", "mysql", "nginx" })
            {
                var kind = section == "apache" ? BinKind.Apache
                         : section == "mysql" ? BinKind.MySql : BinKind.Nginx;
                foreach (var kv in ini.Items(section))
                {
                    var url = kv.Value;
                    string ganti;
                    if (AlamatMati.TryGetValue(url.Trim(), out ganti))
                    {
                        if (ganti == null) continue;
                        url = ganti;
                    }
                    var m = Regex.Match(kv.Key, "(\\d+\\.\\d+(?:\\.\\d+)?)");
                    list.Add(new RemotePackage
                    {
                        Kind = kind,
                        Name = kv.Key,
                        Url = url,
                        Version = m.Success ? m.Groups[1].Value : "",
                    });
                }
            }
            return list;
        }

        static void WriteDefaultCatalog(string path)
        {
            var ini = new Ini();
            ini.Set("mysql", "mysql-8.0.39-winx64", MySql80);
            ini.Set("mysql", "mysql-5.7.44-winx64", MySql57);
            ini.Set("nginx", "nginx-1.27.1", "https://nginx.org/download/nginx-1.27.1.zip");
            ini.Save(path,
                "Katalog unduhan Phoron.\nTambahkan baris sendiri: <nama folder>=<url zip>,\n" +
                "di bagian [apache], [mysql], atau [nginx].\n" +
                "Tautan bisa mati sewaktu-waktu; ganti dengan yang baru bila perlu.");
        }

        /// <summary>Unduh lalu ekstrak ke bin\&lt;jenis&gt;\&lt;nama&gt;. Melaporkan kemajuan 0-100.</summary>
        public static async Task<string> InstallAsync(RemotePackage pkg, IProgress<int> progress,
                                                      CancellationToken token)
        {
            var kindDir = Path.Combine(Paths.Bin, KindFolder(pkg.Kind));
            Directory.CreateDirectory(kindDir);
            var target = Path.Combine(kindDir, pkg.Name);
            if (Directory.Exists(target)) return Lang.T("Folder {0} sudah ada.", pkg.Name);

            var zip = Path.Combine(Paths.Tmp, pkg.Name + ".zip");
            try
            {
                await DownloadAsync(pkg.Url, zip, progress, token);
                if (progress != null) progress.Report(100);
                // Situs yang menghapus sebuah berkas sering membalas halaman HTML
                // dengan status 200, bukan 404. Tanpa pemeriksaan ini yang terbaca
                // "End of Central Directory record could not be found".
                if (!ArsipZip(zip))
                    return Lang.T("Yang diterima dari {0} bukan arsip zip, jadi tidak ada yang dipasang. "
                                  + "Berkasnya kemungkinan sudah dipindah atau dihapus dari situs itu. "
                                  + "Pilih versi lain, atau perbarui alamatnya di etc\\catalog.ini.",
                                  new Uri(pkg.Url).Host);
                Extract(zip, target);
                return null;
            }
            catch (OperationCanceledException)
            {
                SafeDelete(zip);
                SafeDeleteDir(target);
                return Lang.T("Dibatalkan.");
            }
            catch (Exception ex)
            {
                SafeDeleteDir(target);
                return Lang.T("Gagal: {0}", ex.Message);
            }
            finally { SafeDelete(zip); }
        }

        public static string KindFolder(BinKind kind)
        {
            switch (kind)
            {
                case BinKind.Php: return "php";
                case BinKind.Apache: return "apache";
                case BinKind.Nginx: return "nginx";
                default: return "mysql";
            }
        }

        /// <summary>Dua bita pertama zip selalu "PK".</summary>
        static bool ArsipZip(string berkas)
        {
            using (var f = File.OpenRead(berkas))
                return f.ReadByte() == 'P' && f.ReadByte() == 'K';
        }

        /// <summary>
        /// Ekstrak dengan membuang satu lapis folder pembungkus (Apache
        /// membungkus semuanya dalam "Apache24", MySQL dalam
        /// "mysql-8.0.39-winx64"). Tanpa ini paketnya dikenali sebagai
        /// "Apache24": versi dan toolset di nama foldernya hilang, dan Apache
        /// kedua yang dipasang bernama sama persis.
        ///
        /// Berkas lepas di sebelah pembungkus tidak membatalkannya: arsip Apache
        /// Lounge selalu menaruh ReadMe.txt dan "-- Win64 VS18  --" di sana.
        /// </summary>
        static void Extract(string zipPath, string target)
        {
            var staging = target + ".tmp";
            SafeDeleteDir(staging);
            ZipFile.ExtractToDirectory(zipPath, staging);

            var dirs = Directory.GetDirectories(staging);
            var files = Directory.GetFiles(staging);
            var source = dirs.Length == 1 && (files.Length == 0 || BerisiPaket(dirs[0])) ? dirs[0] : staging;
            Directory.Move(source, target);
            SafeDeleteDir(staging);
        }

        static bool BerisiPaket(string dir)
        {
            return new[] { @"bin\httpd.exe", @"bin\mysqld.exe", "nginx.exe", "php.exe" }
                .Any(x => File.Exists(Path.Combine(dir, x)));
        }

        static async Task DownloadAsync(string url, string dest, IProgress<int> progress,
                                        CancellationToken token)
        {
            var req = (HttpWebRequest)WebRequest.Create(url);
            req.UserAgent = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Phoron/" + AppInfo.Version;
            req.AllowAutoRedirect = true;
            req.Timeout = 60000;
            using (var resp = (HttpWebResponse)await req.GetResponseAsync())
            using (var input = resp.GetResponseStream())
            using (var output = File.Create(dest))
            {
                long total = resp.ContentLength;
                long done = 0;
                var buf = new byte[81920];
                int n;
                while ((n = await input.ReadAsync(buf, 0, buf.Length, token)) > 0)
                {
                    token.ThrowIfCancellationRequested();
                    await output.WriteAsync(buf, 0, n, token);
                    done += n;
                    if (progress != null && total > 0)
                        progress.Report((int)Math.Min(99, done * 100 / total));
                }
                // Sambungan yang putus di tengah terbaca sebagai akhir berkas biasa.
                if (total > 0 && done != total)
                    throw new IOException(Lang.T("Unduhan terputus: {0} dari {1}. Coba unduh lagi.",
                                                 KemajuanUnduh.Ukuran(done), KemajuanUnduh.Ukuran(total)));
            }
        }

        static async Task<string> GetStringAsync(string url)
        {
            var req = (HttpWebRequest)WebRequest.Create(url);
            req.UserAgent = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Phoron/" + AppInfo.Version;
            req.Timeout = 30000;
            using (var resp = await req.GetResponseAsync())
            using (var reader = new StreamReader(resp.GetResponseStream()))
                return await reader.ReadToEndAsync();
        }

        static void SafeDelete(string f) { try { if (File.Exists(f)) File.Delete(f); } catch { } }
        static void SafeDeleteDir(string d) { try { if (Directory.Exists(d)) Directory.Delete(d, true); } catch { } }
    }
}

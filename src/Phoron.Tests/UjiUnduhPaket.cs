using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using Phoron.Core;

namespace Phoron.Tests
{
    public static partial class Program
    {
        /// <summary>
        /// Memasang Apache dan MySQL di komputer yang belum punya apa pun.
        ///
        /// Sampai 1.43.23 keempat alamat Apache dan MySQL bawaan sudah mati, dan
        /// tidak ada yang tahu: di mesin pengembang paketnya datang dari Laragon.
        /// Alamat sungguhan tidak dihubungi di sini; yang dijaga adalah penguraian
        /// halamannya, katalog lama, dan apa yang terjadi pada berkas yang datang.
        /// </summary>
        static void UjiUnduhPaket()
        {
            Bagian("Memasang Apache dan MySQL dari internet");

            // Potongan halaman Apache Lounge yang sesungguhnya: huruf besar-kecil
            // campur, tanda tangan dan checksum di sebelahnya, modul, dan tautan
            // yang sama muncul di dua halaman.
            const string halaman =
                "<a href=\"/download/VS18/binaries/httpd-2.4.72-261209-win32-vs18.zip\">httpd-2.4.72-261209-win32-vs18.zip</a>\n"
                + "<a href=\"/download/VS18/binaries/httpd-2.4.72-261209-Win64-VS18.zip\">httpd-2.4.72-261209-Win64-VS18.zip</a>\n"
                + "<a href=\"/download/VS18/binaries/httpd-2.4.72-261209-Win64-VS18.zip.asc\">PGP</a>\n"
                + "<a href=\"/download/VS18/binaries/httpd-2.4.72-261209-Win64-VS18.zip.txt\">Checksums</a>\n"
                + "<a href=\"/download/VS18/modules/mod_fcgid-2.3.10-win64-VS18.zip\">mod_fcgid</a>\n"
                + "<a href=\"/download/VS18/binaries/httpd-2.4.72-261209-Win64-VS18.zip\">httpd-2.4.72-261209-Win64-VS18.zip</a>\n"
                + "<a href=\"/download/VS16/binaries/httpd-2.4.57-win64-VS16.zip\">httpd-2.4.57-win64-VS16.zip</a>\n"
                + "<a href=\"/download/vs17/binaries/httpd-2.4.66-251206-Win64-vs17.zip\">httpd-2.4.66-251206-Win64-vs17.zip</a>\n";
            var apache = Downloader.UraiApache(halaman);
            Ok("Daftar Apache terurai: 64-bit dan terbaru lebih dulu, tanpa kembar",
               string.Join(",", apache.Select(p => p.Name).ToArray())
                   == "httpd-2.4.72-win64-VS18,httpd-2.4.66-win64-VS17,httpd-2.4.57-win64-VS16,httpd-2.4.72-win32-VS18",
               string.Join(",", apache.Select(p => p.Name).ToArray()));
            Ok("Alamat Apache menunjuk arsipnya, bukan tanda tangannya",
               apache.Count > 0 && apache[0].Url
                   == "https://www.apachelounge.com/download/VS18/binaries/httpd-2.4.72-261209-Win64-VS18.zip",
               apache.Count > 0 ? apache[0].Url : "(kosong)");
            Ok("Halaman tanpa tautan httpd menghasilkan daftar kosong",
               Downloader.UraiApache("<html>Oops</html>").Count == 0 && Downloader.UraiApache(null).Count == 0);

            UjiKatalogLama();

            var sementara = Path.Combine(Paths.Tmp, "uji-unduh");
            Directory.CreateDirectory(sementara);
            // Bentuk arsip Apache Lounge: pembungkus Apache24 DITAMBAH berkas lepas.
            var zipApache = BuatZip(sementara, "Apache24/bin/httpd.exe", "Apache24/conf/httpd.conf",
                                    "ReadMe.txt", "Security.txt", "-- Win64 VS18  --");
            var zipMySql = BuatZip(sementara, "mysql-8.0.39-winx64/bin/mysqld.exe", "mysql-8.0.39-winx64/LICENSE");
            var zipPhp = BuatZip(sementara, "php.exe", "ext/php_curl.dll", "extras/ssl/openssl.cnf");
            var html = Encoding.ASCII.GetBytes("<html>Oops... the requested URL was not found on this server.</html>");

            using (var server = new ServerBerkas())
            {
                server.Isi["/apache.zip"] = new Balasan { Isi = zipApache };
                server.Isi["/mysql.zip"] = new Balasan { Isi = zipMySql };
                server.Isi["/php.zip"] = new Balasan { Isi = zipPhp };
                server.Isi["/hilang.zip"] = new Balasan { Isi = html };
                server.Isi["/putus.zip"] = new Balasan { Isi = zipMySql, Kurang = 5000 };

                var galat = Pasang(server, BinKind.Apache, "httpd-2.4.72-win64-VS18", "/apache.zip");
                var pkg = BinScanner.Identify(Path.Combine(Paths.Bin, "apache", "httpd-2.4.72-win64-VS18"));
                Ok("Arsip Apache Lounge terpasang tanpa lapisan Apache24", galat == null && pkg != null,
                   galat ?? "httpd.exe tidak di bin folder versinya");
                Ok("Versi, toolset, dan arsitektur Apache terbaca dari foldernya",
                   pkg != null && pkg.Version == "2.4.72" && pkg.Compiler == "VS18" && pkg.Arch == "x64",
                   pkg == null ? "-" : pkg.Version + "/" + pkg.Compiler + "/" + pkg.Arch);

                galat = Pasang(server, BinKind.MySql, "mysql-8.0.39-winx64", "/mysql.zip");
                Ok("Arsip MySQL terpasang tanpa lapisan pembungkus", galat == null
                   && File.Exists(Path.Combine(Paths.Bin, "mysql", "mysql-8.0.39-winx64", "bin", "mysqld.exe")), galat);

                galat = Pasang(server, BinKind.Php, "php-8.6.1-Win32-vs18-x64", "/php.zip");
                var php = Path.Combine(Paths.Bin, "php", "php-8.6.1-Win32-vs18-x64");
                Ok("Arsip PHP tanpa pembungkus terpasang utuh", galat == null
                   && File.Exists(Path.Combine(php, "php.exe")) && File.Exists(Path.Combine(php, "ext", "php_curl.dll")), galat);

                galat = Pasang(server, BinKind.Apache, "httpd-2.4.62-win64-VS17", "/hilang.zip");
                Ok("Halaman HTML yang datang sebagai zip ditolak dengan sebab yang jelas",
                   galat != null && galat.Contains("bukan arsip zip") && galat.Contains("127.0.0.1"), galat ?? "diterima");
                galat = Pasang(server, BinKind.MySql, "mysql-5.7.44-winx64", "/putus.zip");
                Ok("Unduhan paket yang terputus ditolak", galat != null, "diterima");
                Ok("Unduhan yang gagal tidak meninggalkan folder versi",
                   !Directory.Exists(Path.Combine(Paths.Bin, "apache", "httpd-2.4.62-win64-VS17"))
                   && !Directory.Exists(Path.Combine(Paths.Bin, "mysql", "mysql-5.7.44-winx64")));
            }
            foreach (var k in new[] { "apache", "mysql", "php" })
                try { Directory.Delete(Path.Combine(Paths.Bin, k), true); } catch { }
        }

        static void UjiKatalogLama()
        {
            var berkas = Path.Combine(Paths.Etc, "catalog.ini");
            Directory.CreateDirectory(Paths.Etc);
            try { File.Delete(berkas); } catch { }

            var bawaan = Downloader.Catalog();
            Ok("Katalog bawaan menawarkan MySQL 8.0, MySQL 5.7, dan Nginx",
               bawaan.Count(p => p.Kind == BinKind.MySql) == 2 && bawaan.Count(p => p.Kind == BinKind.Nginx) == 1,
               string.Join(",", bawaan.Select(p => p.Name).ToArray()));

            // Isi catalog.ini yang ditulis Phoron sampai 1.43.23, ditambah satu
            // baris milik pengguna sendiri.
            var lama = "[apache]\r\n"
                + "httpd-2.4.62-win64-VS17=https://www.apachelounge.com/download/VS17/binaries/httpd-2.4.62-240904-win64-VS17.zip\r\n"
                + "httpd-2.4.58-win64-VS17=https://www.apachelounge.com/download/VS17/binaries/httpd-2.4.58-win64-VS17.zip\r\n"
                + "httpd-milik-saya=https://contoh.test/httpd.zip\r\n"
                + "[mysql]\r\n"
                + "mysql-8.0.39-winx64=https://dev.mysql.com/get/Downloads/MySQL-8.0/mysql-8.0.39-winx64.zip\r\n"
                + "mysql-5.7.44-winx64=https://dev.mysql.com/get/Downloads/MySQL-5.7/mysql-5.7.44-winx64.zip\r\n"
                + "[nginx]\r\nnginx-1.27.1=https://nginx.org/download/nginx-1.27.1.zip\r\n";
            File.WriteAllText(berkas, lama);
            var dibaca = Downloader.Catalog();
            Ok("Alamat MySQL yang mati di katalog lama diganti",
               dibaca.Where(p => p.Kind == BinKind.MySql).Select(p => p.Url)
                   .SequenceEqual(bawaan.Where(p => p.Kind == BinKind.MySql).Select(p => p.Url))
               && dibaca.All(p => !p.Url.Contains("dev.mysql.com")),
               string.Join(",", dibaca.Select(p => p.Url).ToArray()));
            Ok("Apache yang mati dibuang, tambahan pengguna tetap ada",
               dibaca.Where(p => p.Kind == BinKind.Apache).Select(p => p.Url)
                   .SequenceEqual(new[] { "https://contoh.test/httpd.zip" }));
            Ok("catalog.ini milik pengguna tidak ditulis ulang", File.ReadAllText(berkas) == lama);
            try { File.Delete(berkas); } catch { }
        }

        static string Pasang(ServerBerkas server, BinKind jenis, string nama, string jalur)
        {
            return Downloader.InstallAsync(
                new RemotePackage { Kind = jenis, Name = nama, Url = server.Alamat + jalur },
                null, CancellationToken.None).GetAwaiter().GetResult();
        }

        static byte[] BuatZip(string folder, params string[] entri)
        {
            var berkas = Path.Combine(folder, Guid.NewGuid().ToString("N") + ".zip");
            using (var z = ZipFile.Open(berkas, ZipArchiveMode.Create))
                foreach (var e in entri)
                    using (var w = new StreamWriter(z.CreateEntry(e).Open())) w.Write("isi " + e);
            return File.ReadAllBytes(berkas);
        }

        class Balasan
        {
            public byte[] Isi;
            /// <summary>Bita yang dijanjikan Content-Length tapi tidak pernah dikirim.</summary>
            public int Kurang;
        }

        /// <summary>
        /// Server HTTP sekecil mungkin di 127.0.0.1. Soket mentah, bukan
        /// HttpListener: yang ini bisa memutus sambungan di tengah berkas.
        /// </summary>
        class ServerBerkas : IDisposable
        {
            readonly TcpListener _dengar = new TcpListener(IPAddress.Loopback, 0);
            public readonly Dictionary<string, Balasan> Isi = new Dictionary<string, Balasan>();

            public ServerBerkas()
            {
                _dengar.Start();
                new Thread(Layani) { IsBackground = true }.Start();
            }

            public string Alamat { get { return "http://127.0.0.1:" + ((IPEndPoint)_dengar.LocalEndpoint).Port; } }

            void Layani()
            {
                while (true)
                {
                    try
                    {
                        using (var k = _dengar.AcceptTcpClient())
                        using (var s = k.GetStream())
                        {
                            var baca = new StreamReader(s, Encoding.ASCII);
                            var jalur = Regex.Match(baca.ReadLine() ?? "", "^GET (\\S+)").Groups[1].Value;
                            while (!string.IsNullOrEmpty(baca.ReadLine())) { }
                            var b = Isi[jalur];
                            var kepala = Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nContent-Length: "
                                + (b.Isi.Length + b.Kurang) + "\r\nConnection: close\r\n\r\n");
                            s.Write(kepala, 0, kepala.Length);
                            s.Write(b.Isi, 0, b.Isi.Length);
                        }
                    }
                    catch (SocketException) { return; }      // Stop() membatalkan Accept
                    catch (ObjectDisposedException) { return; }
                    catch (InvalidOperationException) { return; }
                    catch { /* klien memutus lebih dulu: layani yang berikutnya */ }
                }
            }

            public void Dispose() { _dengar.Stop(); }
        }
    }
}

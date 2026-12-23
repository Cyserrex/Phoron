using System;
using System.IO;
using System.Linq;
using System.Text;
using Phoron.Core;

namespace Phoron.Tests
{
    public static partial class Program
    {
        /// <summary>
        /// Nama host ASCII, berkas hosts ANSI yang tetap terbaca, keadaan
        /// sertifikat, dan port tetap proyek Node. Menulis hosts dan mengenali
        /// port bentrok kini urusan daemon (diuji di daemon/).
        /// </summary>
        static void UjiHostDanPort(string sandbox)
        {
            Bagian("Nama host, hosts ANSI, sertifikat, port Node");

            // ------------------------------------------- Nama host ASCII
            Ok("Huruf beraksen diturunkan ke huruf dasar", SiteScanner.SafeHost("kafé") == "kafe", SiteScanner.SafeHost("kafé"));
            Ok("Spasi dan aksen jadi nama host yang sah", SiteScanner.SafeHost("Résumé App") == "resume-app",
               SiteScanner.SafeHost("Résumé App"));
            Ok("Aksara non-Latin tidak lolos ke nama host", SiteScanner.SafeHost("日本") == "situs", SiteScanner.SafeHost("日本"));
            Ok("Nama biasa tidak berubah", SiteScanner.SafeHost("sotk_bsc") == "sotk-bsc");

            // ------------------------------------------- hosts ANSI
            var hostsLama = Paths.HostsFile;
            var akarLama = Paths.Root;
            Paths.Root = Path.Combine(sandbox, "hosts-ansi-akar");
            Directory.CreateDirectory(Paths.Root);
            var hosts = Path.Combine(Paths.Root, "hosts");
            Paths.HostsFile = hosts;
            try
            {
                var ansi = Encoding.Default;
                var asli = ansi.GetBytes("# komentar café\r\n127.0.0.1 localhost\r\n10.0.0.5 kafé-lama.test\r\n");
                File.WriteAllBytes(hosts, asli);
                Ok("Berkas ANSI dikenali sebagai bukan UTF-8",
                   !(HostsFile.DeteksiEncoding(asli) is UTF8Encoding) || ansi is UTF8Encoding);
                // Dibaca dengan encoding-nya sendiri: nama di baris ber-aksen
                // tidak berubah jadi U+FFFD dan tetap dikenali sebagai terdaftar.
                var nama = HostsFile.AllNames();
                Ok("Nama dari berkas ANSI terbaca utuh",
                   nama.Contains("localhost") && (nama.Contains("kafé-lama.test") || ansi is UTF8Encoding),
                   string.Join(", ", nama.ToArray()));
                Ok("Tidak ada karakter pengganti U+FFFD", !nama.Any(n => n.Contains('\uFFFD')));

                // Daftar cadangan (halaman Setelan): cadangan tulisan daemon di
                // folder data, terbaru dulu, dan yang asli dikenali.
                var folder = HostsFile.FolderCadangan;
                File.WriteAllText(Path.Combine(folder, HostsFile.NamaAsli), "asli");
                File.WriteAllText(Path.Combine(folder, "hosts-20260101-000000.bak"), "lama");
                File.WriteAllText(Path.Combine(folder, "hosts-20260102-000000.bak"), "baru");
                File.WriteAllText(Path.Combine(folder, "catatan.txt"), "bukan cadangan");
                File.SetLastWriteTime(Path.Combine(folder, HostsFile.NamaAsli), new DateTime(2025, 1, 1));
                File.SetLastWriteTime(Path.Combine(folder, "hosts-20260101-000000.bak"), new DateTime(2026, 1, 1));
                File.SetLastWriteTime(Path.Combine(folder, "hosts-20260102-000000.bak"), new DateTime(2026, 1, 2));
                var cadangan = HostsFile.DaftarCadangan();
                Ok("Cadangan hosts terdaftar terbaru dulu, berkas lain tidak ikut",
                   cadangan.Select(c => c.Nama).SequenceEqual(new[] { "hosts-20260102-000000.bak", "hosts-20260101-000000.bak", HostsFile.NamaAsli }),
                   string.Join(", ", cadangan.Select(c => c.Nama)));
                Ok("Cadangan asli dikenali", cadangan.Count(c => c.Asli) == 1 && cadangan.Last().Asli);
            }
            finally { Paths.HostsFile = hostsLama; Paths.Root = akarLama; }

            // ------------------------------------------- Sertifikat
            // Instalasi lama hanya punya phoron.crt model lama, tanpa CA. Harus
            // dianggap belum ada, supaya daemon membuatkan pasangan baru dan
            // Beranda tidak menawarkan mempercayai sertifikat yang ditolak Firefox.
            var akarSsl = Paths.Root;
            Paths.Root = Path.Combine(sandbox, "ssl-akar");
            try
            {
                Directory.CreateDirectory(Paths.EtcSsl);
                File.WriteAllText(SslTool.CrtPath, "x");
                File.WriteAllText(SslTool.KeyPath, "x");
                Ok("Sertifikat model lama (tanpa CA) dianggap belum ada", !SslTool.Exists);
                Ok("Sertifikat yang tidak ada tidak dipercaya", !SslTool.IsTrusted);
                File.WriteAllText(SslTool.CaCrtPath, "x");
                Ok("CA, sertifikat situs, dan kuncinya = sertifikat ada", SslTool.Exists);
                SslTool.LupakanKepercayaan();
                Ok("CA yang tidak terbaca tidak dianggap dipercaya", !SslTool.IsTrusted);
                // Gudang Trusted Root sungguhan tidak pernah disentuh uji: CA-nya
                // ditolak saat dibaca, sebelum gudangnya dibuka.
                Ok("CA yang tidak terbaca tidak ditawarkan", SslTool.SidikCa() == null);
                bool melempar = false;
                try { SslTool.PercayaiUntukPengguna(); }
                catch (System.Security.Cryptography.CryptographicException) { melempar = true; }
                Ok("Memasang CA rusak dilaporkan sebagai galat", melempar);
            }
            finally { SslTool.LupakanKepercayaan(); Paths.Root = akarSsl; }

            var appsLama = Paths.Root;
            try
            {
                Paths.Root = Path.Combine(sandbox, "apps-port");
                Directory.CreateDirectory(Paths.Root);
                NodeAppStore.SaveAll(new[] { new NodeApp { Path = @"C:\proyek-a", Port = 3005 }, new NodeApp { Path = @"C:\proyek-b" } });
                var muat = NodeAppStore.LoadAll();
                Ok("Port tetap proyek tersimpan dan terbaca lagi",
                   muat.Count == 2 && muat[0].Port == 3005 && muat[1].Port == 0,
                   string.Join(",", muat.Select(x => x.Port)));
            }
            finally { Paths.Root = appsLama; }
        }
    }
}

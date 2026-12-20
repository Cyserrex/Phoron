using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace Phoron.Core
{
    public enum JenisMasalah { Galat, Daemon, Macet, Mendadak }

    /// <summary>Satu catatan masalah di folder logs.</summary>
    public sealed class Masalah
    {
        public string Jalur;
        public DateTime Waktu;
        public JenisMasalah Jenis;

        public string Nama { get { return Path.GetFileName(Jalur); } }
    }

    /// <summary>
    /// Dari catatan galat di komputer pengguna menjadi laporan yang bisa dikirim.
    ///
    /// Phoron tidak pernah mengirim apa pun sendiri. Catatannya memuat jalur
    /// folder dan nama proyek, sedangkan laporannya dibaca publik di GitHub -
    /// jadi orangnya yang melihat isinya dulu, menyuntingnya, lalu menempelkannya
    /// sendiri. Tanpa token dan tanpa server: alamat yang dibuka hanya memuat
    /// judul pendek, isinya lewat papan klip.
    /// </summary>
    public static class LaporanMasalah
    {
        /// <summary>Berkas crash yang ditulis panic hook phorond (main.rs).</summary>
        public const string PolaDaemon = "crash-phorond-*.txt";

        /// <summary>Catatan yang lebih tua dari ini tidak lagi ditawarkan untuk dilaporkan.</summary>
        public const int UmurMaksHari = 7;

        /// <summary>
        /// Batas isi satu berkas di dalam laporan. GitHub menolak isian di atas
        /// 65.536 aksara; sisanya untuk keterangan versi dan Aktivitas.
        /// </summary>
        public const int RincianMaks = 45000;

        /// <summary>
        /// Nama halaman di CatatanDitutup. Yang diingat nama berkasnya, bukan
        /// kalimatnya: kalimat berubah bila bahasanya diganti.
        /// </summary>
        const string Ingatan = "masalah";

        // ------------------------------------------------------------- Mencari

        /// <summary>Catatan masalah yang umurnya di bawah <paramref name="umur"/>, terbaru lebih dulu.</summary>
        public static List<Masalah> Semua(TimeSpan umur)
        {
            var hasil = new List<Masalah>();
            string folder;
            try { folder = Paths.Logs; } catch { return hasil; }
            Kumpulkan(hasil, folder, Crash.AwalanGalat + "*.log", JenisMasalah.Galat);
            Kumpulkan(hasil, folder, Crash.AwalanMacet + "*.log", JenisMasalah.Macet);
            Kumpulkan(hasil, folder, PolaDaemon, JenisMasalah.Daemon);
            var batas = DateTime.Now - umur;
            // Di detik yang sama, yang tanpa akhiran "-2" ditulis lebih dulu: ia
            // penyebabnya, sisanya susulan.
            return hasil.Where(m => m.Waktu >= batas).OrderByDescending(m => m.Waktu)
                        .ThenBy(m => m.Nama.Length).ThenBy(m => m.Nama, StringComparer.Ordinal).ToList();
        }

        static void Kumpulkan(List<Masalah> ke, string folder, string pola, JenisMasalah jenis)
        {
            try
            {
                foreach (var f in Directory.GetFiles(folder, pola))
                    ke.Add(new Masalah
                    {
                        Jalur = f,
                        Waktu = WaktuDari(f),
                        Jenis = Path.GetFileName(f).StartsWith(Crash.AwalanWindows, StringComparison.OrdinalIgnoreCase)
                            ? JenisMasalah.Mendadak : jenis,
                    });
            }
            catch { /* folder logs yang tidak terbaca berarti tidak ada yang bisa dilaporkan */ }
        }

        /// <summary>
        /// Waktu kejadian dari nama berkasnya. Waktu ubah berkas hanya cadangan:
        /// catatan macet masih ditambahi saat jendelanya pulih, dan folder yang
        /// disalin membuat semua berkasnya tampak baru.
        /// </summary>
        static DateTime WaktuDari(string jalur)
        {
            var m = Regex.Match(Path.GetFileName(jalur), @"\d{8}-\d{6}");
            DateTime w;
            if (m.Success && DateTime.TryParseExact(m.Value, "yyyyMMdd-HHmmss", CultureInfo.InvariantCulture,
                                                    DateTimeStyles.None, out w)) return w;
            try { return File.GetLastWriteTime(jalur); } catch { return DateTime.MinValue; }
        }

        /// <summary>Catatan yang belum pernah dilihat atau ditutup pengguna, terbaru lebih dulu.</summary>
        public static List<Masalah> BelumDilihat()
        {
            var semua = Semua(TimeSpan.FromDays(UmurMaksHari));
            var sisa = new HashSet<string>(CatatanDitutup.Saring(Ingatan, semua.Select(m => m.Nama)));
            return semua.Where(m => sisa.Contains(m.Nama)).ToList();
        }

        /// <summary>Catatan ini sudah dilihat: jangan ditawarkan lagi di Beranda.</summary>
        public static void Tandai(params string[] jalur)
        {
            try { CatatanDitutup.Tutup(Ingatan, jalur.Where(j => j != null).Select(Path.GetFileName)); }
            catch { /* paling buruk catatannya tampil sekali lagi */ }
        }

        /// <summary>Kalimat untuk panel Perhatian di Beranda.</summary>
        public static string Kalimat(Masalah m)
        {
            var waktu = m.Waktu.ToString("dd/MM/yyyy HH:mm", CultureInfo.InvariantCulture);
            string apa;
            switch (m.Jenis)
            {
                case JenisMasalah.Daemon: apa = Lang.T("Daemon Phoron (phorond.exe) menemui galat pada {0}.", waktu); break;
                case JenisMasalah.Macet: apa = Lang.T("Jendela Phoron sempat tidak merespons pada {0}.", waktu); break;
                case JenisMasalah.Mendadak: apa = Lang.T("Phoron berhenti mendadak pada {0}.", waktu); break;
                default: apa = Lang.T("Phoron menemui galat pada {0}.", waktu); break;
            }
            return apa + " " + Lang.T("Tekan \"Laporkan masalah\" di bawah untuk melihat rinciannya dan melaporkannya.");
        }

        // ------------------------------------------------------------ Menyusun

        /// <summary>Versi Phoron dan paket yang dipakai, satu blok siap tempel.</summary>
        public static string InfoVersi(Engine e)
        {
            var sb = new StringBuilder();
            sb.AppendLine("Phoron " + AppInfo.Version);
            sb.AppendLine(AppInfo.HakCipta);
            sb.AppendLine("Profil : " + (e.Active != null ? e.Active.Name : "-"));
            sb.AppendLine("PHP    : " + Paket(e.Php));
            sb.AppendLine("Web    : " + Paket(e.WebPackage));
            sb.AppendLine("MySQL  : " + Paket(e.MySql));
            sb.AppendLine("Windows: " + AppInfo.VersiWindows
                          + (Environment.Is64BitOperatingSystem ? " (64-bit)" : " (32-bit)"));
            sb.AppendLine(".NET   : " + Environment.Version);
            sb.AppendLine("Admin  : " + (e.HakAdmin ? "ya" : "tidak"));
            return sb.ToString();
        }

        static string Paket(BinPackage p) { return p == null ? "-" : p.Label; }

        /// <summary>
        /// Isi laporan. <paramref name="m"/> null berarti melapor tanpa catatan
        /// galat (tombol di halaman Tentang), jadi yang dilampirkan Aktivitas
        /// yang sedang tampil.
        /// </summary>
        public static string Susun(string infoVersi, Masalah m, IEnumerable<BarisLog> riwayat)
        {
            var sb = new StringBuilder();
            Blok(sb, "Versi", infoVersi);
            if (m != null)
            {
                Blok(sb, "Rincian (" + m.Nama + ")", Ringkas(BacaAman(m.Jalur), RincianMaks));
                // Berkas galat UI sudah memuat Aktivitasnya sendiri. Yang ditulis
                // daemon dan yang disalin dari Windows tidak: baris terakhir
                // phoron.log sebelum kejadian itulah yang menceritakannya.
                if (m.Jenis == JenisMasalah.Daemon || m.Jenis == JenisMasalah.Mendadak)
                    Blok(sb, "Aktivitas sebelum kejadian", EkorLog(Path.Combine(Paths.Logs, "phoron.log"), m.Waktu));
            }
            else if (riwayat != null)
                Blok(sb, "Aktivitas terakhir", string.Join(Environment.NewLine, Crash.BarisTerakhir(riwayat)));
            return Samarkan(sb.ToString().TrimEnd() + Environment.NewLine);
        }

        static void Blok(StringBuilder sb, string judul, string isi)
        {
            if (string.IsNullOrWhiteSpace(isi)) return;
            sb.AppendLine("### " + judul);
            // Empat tilde, bukan tiga backtick: isi log boleh memuat backtick
            // tanpa menutup bloknya lebih awal.
            sb.AppendLine("~~~~text");
            sb.AppendLine(isi.TrimEnd());
            sb.AppendLine("~~~~");
            sb.AppendLine();
        }

        static string BacaAman(string jalur)
        {
            try
            {
                using (var fs = new FileStream(jalur, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (var r = new StreamReader(fs)) return r.ReadToEnd();
            }
            catch (Exception ex) { return "(berkasnya tidak bisa dibaca: " + ex.Message + ")"; }
        }

        /// <summary>Potong TENGAHNYA: galatnya ada di awal, Aktivitasnya di akhir.</summary>
        static string Ringkas(string isi, int maks)
        {
            if (isi.Length <= maks) return isi;
            var depan = maks * 3 / 4;
            return isi.Substring(0, depan) + Environment.NewLine + "... (dipotong) ..." + Environment.NewLine
                   + isi.Substring(isi.Length - (maks - depan));
        }

        /// <summary>
        /// <see cref="Crash.BarisRiwayat"/> baris terakhir phoron.log sampai
        /// <paramref name="sampai"/>. Yang sesudahnya milik daemon pengganti dan
        /// tidak menjelaskan apa pun tentang yang mati.
        /// </summary>
        static string EkorLog(string jalur, DateTime sampai)
        {
            try
            {
                string teks;
                using (var fs = new FileStream(jalur, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    const long Batas = 200 * 1024;
                    if (fs.Length > Batas) fs.Seek(-Batas, SeekOrigin.End);
                    using (var r = new StreamReader(fs)) teks = r.ReadToEnd();
                }
                // Cap waktu "yyyy-MM-dd HH:mm:ss" berurutan sebagai teks. Baris
                // tanpa cap (lanjutan pesan berbaris) mengikuti baris sebelumnya.
                var batas = sampai.AddSeconds(2).ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture);
                var ambil = teks.Replace("\r\n", "\n").TrimEnd('\n').Split('\n')
                    .TakeWhile(b => !Regex.IsMatch(b, @"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d")
                                    || string.CompareOrdinal(b.Substring(0, 19), batas) <= 0).ToList();
                return string.Join(Environment.NewLine, ambil.Skip(Math.Max(0, ambil.Count - Crash.BarisRiwayat)));
            }
            catch { return null; }
        }

        /// <summary>
        /// Ganti folder profil Windows dengan %USERPROFILE%: ia memuat nama akun,
        /// dan laporannya dibaca publik. Sisanya diperiksa orangnya sendiri.
        /// </summary>
        public static string Samarkan(string teks)
        {
            string profil;
            try { profil = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile); } catch { return teks; }
            return Samarkan(teks, profil);
        }

        public static string Samarkan(string teks, string profil)
        {
            if (string.IsNullOrEmpty(teks) || string.IsNullOrWhiteSpace(profil)) return teks;
            profil = profil.TrimEnd('\\', '/');
            if (profil.Length < 4) return teks;
            // Pemisahnya boleh \, /, atau \\ (jalur di dalam JSON dan teks Rust).
            // Batas di belakang menjaga C:\Users\adi tidak memotong C:\Users\adinda.
            var pola = string.Join(@"(?:\\{1,2}|/)", profil.Split('\\', '/').Select(Regex.Escape)) + @"(?!\w)";
            return Regex.Replace(teks, pola, "%USERPROFILE%", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        }

        // ------------------------------------------------------------ Mengirim

        /// <summary>Judul pendek tanpa pesan galatnya: pesan bisa memuat jalur dan nama proyek.</summary>
        public static string Judul(Masalah m)
        {
            var apa = "Laporan masalah";
            if (m != null)
                switch (m.Jenis)
                {
                    case JenisMasalah.Daemon: apa = "phorond: galat tak terduga"; break;
                    case JenisMasalah.Macet: apa = "Jendela tidak merespons"; break;
                    case JenisMasalah.Mendadak: apa = "Berhenti mendadak"; break;
                    default:
                        var t = Regex.Match(BacaAman(m.Jalur), @"^--- Galat ---\r?\n([\w.+`]+):", RegexOptions.Multiline);
                        apa = t.Success ? "Galat: " + t.Groups[1].Value : "Galat tak terduga";
                        break;
                }
            return "[" + AppInfo.Version + "] " + (apa.Length > 100 ? apa.Substring(0, 100) : apa);
        }

        /// <summary>
        /// Halaman "new issue" GitHub dengan judul terisi. Isi laporannya SENGAJA
        /// tidak ikut di alamat: alamat yang panjang ditolak Windows, dan yang
        /// tertulis di alamat tersimpan di riwayat browser.
        /// </summary>
        public static string Alamat(string judul)
        {
            return AppInfo.Repo + "/issues/new?title=" + Uri.EscapeDataString(judul ?? "")
                   + "&body=" + Uri.EscapeDataString(Lang.T("Tempel laporannya di sini dengan Ctrl+V (Phoron sudah menyalinnya), lalu kirim."));
        }
    }
}

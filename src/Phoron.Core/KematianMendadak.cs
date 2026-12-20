using System;
using System.Collections.Generic;
using System.Diagnostics.Eventing.Reader;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Phoron.Core
{
    /// <summary>
    /// Kematian yang tidak sempat dicatat Phoron sendiri.
    ///
    /// Access violation, tumpukan habis, dan jendela macet yang ditutup paksa
    /// lewat Windows mengakhiri proses tanpa memanggil satu pun kait kita -
    /// panic hook phorond maupun penangkap galat UI. Windows tetap mencatatnya di
    /// Event Log (Application Error 1000, Application Hang 1002), jadi catatan
    /// itulah yang disalin ke folder logs saat Phoron dibuka lagi.
    ///
    /// Sesudah disalin ia berkas biasa: tampil di halaman Log, ikut dipangkas,
    /// dan dilaporkan lewat jalur yang sama dengan galat lain.
    /// </summary>
    public static class KematianMendadak
    {
        const int IdGalat = 1000, IdMacet = 1002, IdNet = 1026;

        /// <summary>Kode galat CLR untuk exception yang tidak tertangkap.</summary>
        const string KodeNet = "e0434352";

        public sealed class Kejadian
        {
            public int Id;
            public DateTime Waktu;
            /// <summary>Isian mentah kejadian: nama, versi, modul, kode galat, jalur exe.</summary>
            public List<string> Isian = new List<string>();
            public string Teks = "";
        }

        static string BerkasIngatan { get { return Path.Combine(Paths.Etc, "masalah.ini"); } }

        /// <summary>
        /// Periksa Event Log sejak pemeriksaan terakhir. Mengembalikan jalur
        /// catatan yang baru ditulis. Dipanggil di utas latar: membaca Event Log
        /// penuh (20 MB) memakan sekitar 0,1 detik.
        /// </summary>
        public static List<string> Periksa(params string[] exe)
        {
            var hasil = new List<string>();
            try
            {
                var sekarang = DateTime.UtcNow;
                var paling = sekarang.AddDays(-LaporanMasalah.UmurMaksHari);
                var sejak = TerakhirDiperiksa() ?? paling;
                if (sejak < paling) sejak = paling;

                var sudah = LaporanMasalah.Semua(TimeSpan.FromDays(LaporanMasalah.UmurMaksHari + 1));
                foreach (var k in Pilih(Baca(sejak), exe, sudah))
                {
                    var jalur = Crash.TulisBerkas(Crash.AwalanWindows, k.Waktu, Susun(k));
                    if (jalur != null) hasil.Add(jalur);
                }
                // Mundur dua menit: Windows menulis kejadiannya beberapa detik
                // SESUDAH prosesnya mati, dan Phoron bisa sudah dibuka lagi.
                Ingat(sekarang.AddMinutes(-2));
            }
            catch { /* Event Log yang tertutup bukan alasan mengganggu start */ }
            return hasil;
        }

        /// <summary>
        /// Kejadian yang perlu dicatat: milik <paramref name="exe"/> di jalur
        /// PERSIS itu (bukan hasil build lain), terbaru saja untuk tiap exe, dan
        /// belum diceritakan catatan lain. Terpisah supaya bisa diuji tanpa Event Log.
        /// </summary>
        public static List<Kejadian> Pilih(IEnumerable<Kejadian> semua, string[] exe, IEnumerable<Masalah> sudahAda)
        {
            var daftar = semua.OrderByDescending(k => k.Waktu).ToList();
            var ada = sudahAda.ToList();
            var hasil = new List<Kejadian>();
            foreach (var jalur in exe.Where(x => !string.IsNullOrEmpty(x)).Distinct(StringComparer.OrdinalIgnoreCase))
            {
                var k = daftar.FirstOrDefault(x => (x.Id == IdGalat || x.Id == IdMacet)
                    && x.Isian.Any(i => string.Equals(i, jalur, StringComparison.OrdinalIgnoreCase))
                    // Exception .NET selalu lewat App.TanganiFatal, yang sudah
                    // menulis berkasnya sendiri dengan jejak yang lebih lengkap.
                    && !x.Isian.Any(i => string.Equals(i, KodeNet, StringComparison.OrdinalIgnoreCase)));
                if (k == null) continue;
                if (ada.Any(m => m.Waktu >= k.Waktu.AddMinutes(-10) && m.Waktu <= k.Waktu.AddMinutes(1))) continue;

                // .NET Runtime menulis jejak tumpukannya di kejadian terpisah.
                var net = daftar.FirstOrDefault(x => x.Id == IdNet
                    && Math.Abs((x.Waktu - k.Waktu).TotalSeconds) <= 10
                    && x.Teks.IndexOf(Path.GetFileName(jalur), StringComparison.OrdinalIgnoreCase) >= 0);
                hasil.Add(net == null ? k : new Kejadian
                {
                    Id = k.Id,
                    Waktu = k.Waktu,
                    Isian = k.Isian,
                    Teks = k.Teks + Environment.NewLine + Environment.NewLine + net.Teks,
                });
            }
            return hasil;
        }

        static string Susun(Kejadian k)
        {
            var sb = new StringBuilder();
            Crash.Kepala(sb, k.Waktu, k.Id == IdMacet ? "ditutup Windows karena tidak merespons"
                                                      : "proses mati tanpa sempat mencatat galatnya");
            sb.AppendLine("--- Catatan Windows (Event " + k.Id + ") ---");
            sb.AppendLine(k.Teks.Trim());
            return sb.ToString();
        }

        static List<Kejadian> Baca(DateTime sejakUtc)
        {
            var hasil = new List<Kejadian>();
            var kueri = new EventLogQuery("Application", PathType.LogName,
                "*[System[(EventID=" + IdGalat + " or EventID=" + IdMacet + " or EventID=" + IdNet + ")"
                + " and TimeCreated[@SystemTime>='" + sejakUtc.ToString("o", CultureInfo.InvariantCulture) + "']]]");
            using (var pembaca = new EventLogReader(kueri))
            {
                EventRecord r;
                while ((r = pembaca.ReadEvent()) != null)
                    using (r)
                    {
                        var k = new Kejadian { Id = r.Id, Waktu = r.TimeCreated ?? DateTime.MinValue };
                        try { k.Isian = r.Properties.Select(p => Convert.ToString(p.Value, CultureInfo.InvariantCulture)).ToList(); }
                        catch { }
                        // Kejadian aplikasi lain tidak perlu dirangkai teksnya:
                        // itu bagian yang mahal, dan bukan urusan Phoron.
                        if (!k.Isian.Any(i => i.IndexOf("phoron", StringComparison.OrdinalIgnoreCase) >= 0)) continue;
                        try { k.Teks = r.FormatDescription(); } catch { }
                        if (string.IsNullOrWhiteSpace(k.Teks)) k.Teks = string.Join(Environment.NewLine, k.Isian);
                        hasil.Add(k);
                    }
            }
            return hasil;
        }

        static DateTime? TerakhirDiperiksa()
        {
            try
            {
                DateTime w;
                var t = File.Exists(BerkasIngatan) ? Ini.Load(BerkasIngatan).Get("windows", "diperiksa") : null;
                if (DateTime.TryParse(t, CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out w)) return w.ToUniversalTime();
            }
            catch { }
            return null;
        }

        static void Ingat(DateTime utc)
        {
            var ini = new Ini();
            ini.Set("windows", "diperiksa", utc.ToString("o", CultureInfo.InvariantCulture));
            ini.Save(BerkasIngatan, "Kapan Phoron terakhir memeriksa Event Log Windows. Boleh dihapus kapan saja.");
        }
    }
}

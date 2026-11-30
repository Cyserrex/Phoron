using System;
using System.IO;

namespace Phoron.Tests
{
    public static partial class Program
    {
        /// <summary>
        /// Isi berkas sumber di repo (src\...), dengan akhir baris dinormalkan
        /// ke \n. Uji sumber menjaga hal yang tidak bisa dibuktikan dari dalam
        /// harness tanpa WPF: urutan langkah start, jalur keluar, dan semacamnya.
        /// </summary>
        static string BacaSumber(params string[] bagian)
        {
            var jalur = Path.Combine(AkarRepo(), "src");
            foreach (var b in bagian) jalur = Path.Combine(jalur, b);
            if (!File.Exists(jalur)) { Ok("Berkas sumber ada: " + jalur, false, ""); return null; }
            return File.ReadAllText(jalur).Replace("\r\n", "\n");
        }

        /// <summary>Potongan <paramref name="isi"/> dari <paramref name="awal"/> sampai <paramref name="akhir"/> (inklusif).</summary>
        static string Potong(string isi, string awal, string akhir)
        {
            int i = isi.IndexOf(awal, StringComparison.Ordinal);
            if (i < 0) return "";
            int j = isi.IndexOf(akhir, i, StringComparison.Ordinal);
            return j < 0 ? isi.Substring(i) : isi.Substring(i, j - i + akhir.Length);
        }
    }
}
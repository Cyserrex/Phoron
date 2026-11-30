using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Principal;
using System.Text;

namespace Phoron.Core
{
    /// <summary>
    /// Membaca berkas hosts Windows dan daftar cadangannya, untuk ditampilkan UI.
    ///
    /// MENULIS berkas hosts (blok bertanda Phoron, cadangan sebelum menulis,
    /// pemulihan) adalah pekerjaan phorond - dialah yang dinaikkan ke
    /// Administrator, dan satu penulis berarti satu set penjaga "jangan buang
    /// baris orang lain". Yang tersisa di sini hanya pembacaan.
    /// </summary>
    public static class HostsFile
    {
        /// <summary>Cadangan pertama: keadaan hosts sebelum Phoron pernah menyentuhnya.</summary>
        public const string NamaAsli = "hosts-asli.bak";

        public static bool IsAdmin()
        {
            try
            {
                using (var id = WindowsIdentity.GetCurrent())
                    return new WindowsPrincipal(id).IsInRole(WindowsBuiltInRole.Administrator);
            }
            catch { return false; }
        }

        /// <summary>
        /// Pembacaan yang boleh gagal - dipakai pembaca yang sekadar menampilkan
        /// sesuatu. Larik kosong yang dikembalikannya tidak bisa dibedakan dari
        /// berkas hosts yang memang kosong, jadi jangan pernah jadi dasar penulisan.
        /// </summary>
        static string[] ReadAll()
        {
            try { Encoding e; return BacaBaris(Paths.HostsFile, out e); }
            catch { return new string[0]; }
        }

        /// <summary>
        /// Baca baris berkas dengan encoding yang benar-benar dipakainya.
        ///
        /// Berkas hosts lama kerap tersimpan ANSI (codepage Windows) dengan
        /// komentar berhuruf seperti "é". Dibaca sebagai UTF-8, huruf itu jadi
        /// U+FFFD - dan nama di baris yang sama bisa ikut tidak dikenali.
        /// </summary>
        public static string[] BacaBaris(string path, out Encoding encoding)
        {
            var b = File.ReadAllBytes(path);
            encoding = DeteksiEncoding(b);
            var teks = encoding.GetString(b);
            if (teks.Length > 0 && teks[0] == '﻿') teks = teks.Substring(1);
            var hasil = new List<string>();
            using (var r = new StringReader(teks))
            {
                string l;
                while ((l = r.ReadLine()) != null) hasil.Add(l);
            }
            return hasil.ToArray();
        }

        /// <summary>UTF-8 (dengan BOM bila ada) bila isinya UTF-8 yang sah, selain itu ANSI.</summary>
        public static Encoding DeteksiEncoding(byte[] b)
        {
            if (b != null && b.Length >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF)
                return new UTF8Encoding(true);
            try
            {
                new UTF8Encoding(false, true).GetString(b ?? new byte[0]);
                return new UTF8Encoding(false);
            }
            catch (DecoderFallbackException) { return Encoding.Default; }
        }

        /// <summary>Semua nama host yang ada di berkas hosts (blok siapa pun).</summary>
        public static HashSet<string> AllNames()
        {
            var set = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var line in ReadAll())
            {
                var t = line.Trim();
                if (t.Length == 0 || t.StartsWith("#")) continue;
                var parts = t.Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries);
                for (int i = 1; i < parts.Length; i++) set.Add(parts[i]);
            }
            return set;
        }

        // ------------------------------------------------------------ Cadangan

        /// <summary>
        /// Cadangan disimpan di bawah folder data Phoron, BUKAN di sebelah berkas
        /// hosts. Berkas asing di System32\drivers\etc justru memancing antivirus,
        /// dan Phoron tanpa hak admin tidak akan bisa membersihkannya lagi.
        /// Daemon menulis ke folder yang sama.
        /// </summary>
        public static string FolderCadangan
        {
            get
            {
                var p = Path.Combine(Paths.Data, "hosts-backup");
                try { Directory.CreateDirectory(p); } catch { }
                return p;
            }
        }

        public class Cadangan
        {
            public string Path;
            public DateTime Waktu;
            public long Ukuran;
            /// <summary>Keadaan sebelum Phoron dipasang; tidak pernah dibuang.</summary>
            public bool Asli;
            public string Nama { get { return System.IO.Path.GetFileName(Path); } }
        }

        /// <summary>Cadangan yang ada, terbaru lebih dulu.</summary>
        public static List<Cadangan> DaftarCadangan()
        {
            var hasil = new List<Cadangan>();
            try
            {
                foreach (var f in Directory.GetFiles(FolderCadangan, "hosts-*.bak"))
                {
                    var fi = new FileInfo(f);
                    hasil.Add(new Cadangan
                    {
                        Path = f,
                        Waktu = fi.LastWriteTime,
                        Ukuran = fi.Length,
                        Asli = string.Equals(fi.Name, NamaAsli, StringComparison.OrdinalIgnoreCase),
                    });
                }
            }
            catch { }
            return hasil.OrderByDescending(x => x.Waktu).ToList();
        }
    }
}

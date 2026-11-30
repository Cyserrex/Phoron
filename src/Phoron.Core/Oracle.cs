using System;
using System.Collections.Generic;
using System.IO;

namespace Phoron.Core
{
    /// <summary>
    /// Memeriksa Oracle Instant Client yang akan ditemukan PHP di komputer ini.
    ///
    /// Ekstensi oci8 dan pdo_oci tidak berdiri sendiri: keduanya memanggil
    /// oci.dll milik Instant Client, dan Instant Client itu TIDAK ikut dalam
    /// paket PHP - pengguna memasangnya sendiri. Jadi DLL ekstensinya boleh ada
    /// dan arsitekturnya boleh benar, tapi pemuatannya tetap gagal.
    ///
    /// Yang membuatnya sulit: pesan Windows-nya sama sekali tidak menyebut
    /// Oracle. Instant Client 32-bit dengan PHP 64-bit berbunyi
    /// "%1 is not a valid Win32 application", dan tanpa Instant Client sama
    /// sekali berbunyi "The specified module could not be found" - keduanya
    /// menunjuk berkas php_oci8_*.dll yang sebenarnya baik-baik saja.
    ///
    /// Dua kalimat itu dibuktikan langsung: PHP 5.6 x64 dengan PATH berisi
    /// HANYA client 32-bit menghasilkan kalimat pertama; PATH tanpa client
    /// sama sekali menghasilkan kalimat kedua.
    ///
    /// Memilih Instant Client untuk kolam php-cgi per situs dan menyaring
    /// ekstensi oci8 yang tidak bisa termuat adalah pekerjaan penulis
    /// konfigurasi di daemon (daemon/inti/src/oracle.rs); UI hanya memeriksa,
    /// untuk peringatan di halaman Ekstensi.
    /// </summary>
    public static class Oracle
    {
        public class Hasil
        {
            /// <summary>oci.dll pertama yang akan ditemukan PHP, atau null.</summary>
            public string JalurDll;
            public string Arsitektur = "";
            public string ArsitekturPhp = "";
            public bool Ada { get { return JalurDll != null; } }
            /// <summary>Benar bila oci8 punya peluang termuat.</summary>
            public bool Layak;
            /// <summary>Penjelasan siap tampil; kosong bila tidak ada masalah.</summary>
            public string Pesan = "";
        }

        /// <summary>
        /// Urutan pencarian mengikuti aturan Windows untuk DLL yang diimpor:
        /// folder exe lebih dulu, baru PATH.
        ///
        /// SELURUH PATH ditelusuri, bukan berhenti di oci.dll pertama. Sudah
        /// dibuktikan dengan php.exe sungguhan: PATH berisi client 32-bit di
        /// posisi PALING DEPAN diikuti client 64-bit tetap memuat oci8 dengan
        /// mulus - Windows melewati yang tidak sepadan dan meneruskan pencarian.
        /// Berhenti di yang pertama akan membuat Phoron menuduh keadaan yang
        /// sebenarnya sehat, lalu membuang oci8 dari php.ini tanpa alasan.
        /// </summary>
        public static Hasil Periksa(BinPackage php, string path = null)
        {
            var h = new Hasil();
            if (php == null) { h.Layak = true; return h; }
            h.ArsitekturPhp = string.IsNullOrEmpty(php.Arch) ? BinProbe.Arsitektur(php.MainExe) : php.Arch;

            var folder = new List<string> { php.Path };
            var daftarPath = path ?? Environment.GetEnvironmentVariable("PATH") ?? "";
            folder.AddRange(daftarPath.Split(';'));

            string pertama = null, pertamaArch = "";
            foreach (var d in folder)
            {
                if (string.IsNullOrWhiteSpace(d)) continue;
                string calon;
                try { calon = Path.Combine(d.Trim(), "oci.dll"); }
                catch { continue; }
                if (!File.Exists(calon)) continue;

                var arch = BinProbe.Arsitektur(calon);
                if (pertama == null) { pertama = calon; pertamaArch = arch; }

                if (ProfileStore.ArsitekturSepadan(arch, h.ArsitekturPhp))
                {
                    // Ketemu yang sepadan; itulah yang akan dipakai Windows.
                    h.JalurDll = calon;
                    h.Arsitektur = arch;
                    h.Layak = true;
                    return h;
                }
            }

            h.JalurDll = pertama;
            h.Arsitektur = pertamaArch;
            h.Layak = false;
            h.Pesan = h.Ada
                ? Lang.T("Oracle Instant Client yang ada di komputer ini ({0}) berarsitektur {1}, "
                         + "sedangkan PHP {2} berarsitektur {3}. Keduanya HARUS sama, dan tidak ada client "
                         + "{3} lain di PATH. Pasang Instant Client {3} lalu tambahkan foldernya ke PATH "
                         + "Windows, atau pakai PHP {1}.",
                         h.JalurDll, h.Arsitektur, php.Version, h.ArsitekturPhp)
                : h.ArsitekturPhp.Length > 0
                    ? Lang.T("Oracle Instant Client tidak ditemukan di PATH, jadi oci8 dan pdo_oci tidak akan "
                             + "bisa dimuat. Pasang Instant Client {0}, lalu tambahkan foldernya ke PATH Windows.",
                             h.ArsitekturPhp)
                    : Lang.T("Oracle Instant Client tidak ditemukan di PATH, jadi oci8 dan pdo_oci tidak akan "
                             + "bisa dimuat. Pasang Instant Client yang sesuai arsitektur PHP, lalu tambahkan "
                             + "foldernya ke PATH Windows.");
            return h;
        }
    }
}

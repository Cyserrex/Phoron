using System;
using System.IO;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;

namespace Phoron.Core
{
    /// <summary>
    /// Keadaan sertifikat HTTPS lokal, untuk ditampilkan UI: sudah dibuat, dan
    /// sudah dipercayai Windows atau belum.
    ///
    /// Dua sertifikat: CA lokal (phoron-ca.crt) yang dipercayai Windows, dan
    /// sertifikat situs (phoron.crt) yang ditandatangani CA itu dan dipakai web
    /// server. MEMBUAT-nya pekerjaan phorond (buat_sertifikat), begitu juga
    /// mempercayainya untuk seluruh komputer (percayai_sertifikat) - dialah yang
    /// dinaikkan ke Administrator. Tanpa Administrator, CA dipercayai untuk akun
    /// ini saja: lihat <see cref="PercayaiUntukPengguna"/>.
    /// </summary>
    public static class SslTool
    {
        public static string CrtPath { get { return Path.Combine(Paths.EtcSsl, "phoron.crt"); } }
        public static string KeyPath { get { return Path.Combine(Paths.EtcSsl, "phoron.key"); } }
        public static string CaCrtPath { get { return Path.Combine(Paths.EtcSsl, "phoron-ca.crt"); } }

        /// <summary>
        /// CA ikut disyaratkan: instalasi lama hanya punya phoron.crt model
        /// lama, dan daemon membuatkan pasangan baru pada penerapan berikutnya
        /// alih-alih terus menyajikan sertifikat yang ditolak Firefox.
        /// </summary>
        public static bool Exists
        {
            get { return File.Exists(CrtPath) && File.Exists(KeyPath) && File.Exists(CaCrtPath); }
        }

        /// <summary>
        /// CA-nya sudah terpasang di Trusted Root Windows? Dibandingkan lewat sidik jari,
        /// bukan nama subjek: sertifikat lama dengan subjek sama tapi kunci berbeda
        /// tetap membuat browser memperingatkan, dan itu justru keadaan yang paling
        /// membingungkan - "kan sudah saya pasang".
        /// </summary>
        public static bool IsTrusted
        {
            get
            {
                if (!Exists) return false;
                lock (_kunciPercaya)
                {
                    if (_adaJawaban && DateTime.UtcNow - _percayaWaktu < UmurPercaya)
                        return _percaya;
                    _percaya = HitungKepercayaan();
                    _adaJawaban = true;
                    _percayaWaktu = DateTime.UtcNow;
                    return _percaya;
                }
            }
        }

        // Jawabannya disinggahkan. Menelusuri gudang Trusted Root berarti
        // membaca RATUSAN sertifikat, dua gudang sekaligus - dan halaman Beranda
        // menanyakannya beberapa kali dalam satu penyegaran.
        //
        // Umurnya pendek, dan singgahannya dibuang tegas begitu sertifikatnya
        // dipercayai lewat Phoron. Yang tidak boleh terjadi: orang menekan
        // "percayai sertifikat", Windows menerimanya, lalu layar tetap berkata
        // belum dipercaya.
        static readonly object _kunciPercaya = new object();
        static bool _percaya;
        static bool _adaJawaban;
        static DateTime _percayaWaktu = DateTime.MinValue;
        static readonly TimeSpan UmurPercaya = TimeSpan.FromSeconds(20);

        /// <summary>Lupakan jawaban <see cref="IsTrusted"/> yang tersimpan.</summary>
        public static void LupakanKepercayaan()
        {
            lock (_kunciPercaya) { _adaJawaban = false; }
        }

        /// <summary>
        /// Pasang CA ke Trusted Root milik AKUN INI. Tidak butuh Administrator;
        /// sebagai gantinya Windows sendiri bertanya lewat dialog "Security
        /// Warning". Dialog itu persetujuan pengguna dan tidak boleh diakali.
        ///
        /// Dijalankan di proses UI, bukan phorond: dialog dari proses latar
        /// muncul di belakang jendela lain. Memblokir selama dialognya terbuka,
        /// jadi panggil di utas latar.
        /// </summary>
        /// <returns>false bila pengguna menjawab No. Galat lain dilempar.</returns>
        public static bool PercayaiUntukPengguna()
        {
            using (var ca = new X509Certificate2(CaCrtPath))
            {
                var store = new X509Store(StoreName.Root, StoreLocation.CurrentUser);
                store.Open(OpenFlags.ReadWrite);
                try { store.Add(ca); }
                catch (CryptographicException ex) when (ex.HResult == Dibatalkan) { return false; }
                finally { store.Close(); LupakanKepercayaan(); }
            }
            return true;
        }

        /// <summary>HRESULT ERROR_CANCELLED: No di dialog Windows.</summary>
        const int Dibatalkan = unchecked((int)0x800704C7);

        /// <summary>Sidik jari CA sekarang, atau null bila tidak terbaca.</summary>
        public static string SidikCa()
        {
            try { using (var ca = new X509Certificate2(CaCrtPath)) return ca.Thumbprint; }
            catch (CryptographicException) { return null; }
        }

        static bool HitungKepercayaan()
        {
            string sidik;
            try
            {
                // Dibuang sesudah dipakai: X509Certificate2 memegang sumber daya
                // tak terkelola, dan properti ini dibaca berkali-kali per menit.
                using (var punya = new X509Certificate2(CaCrtPath)) sidik = punya.Thumbprint;
            }
            catch { return false; }

            foreach (var lokasi in new[] { StoreLocation.CurrentUser, StoreLocation.LocalMachine })
            {
                try
                {
                    var store = new X509Store(StoreName.Root, lokasi);
                    store.Open(OpenFlags.ReadOnly);
                    try
                    {
                        foreach (var c in store.Certificates)
                        {
                            bool sama = string.Equals(c.Thumbprint, sidik,
                                                      StringComparison.OrdinalIgnoreCase);
                            c.Dispose();
                            if (sama) return true;
                        }
                    }
                    finally { store.Close(); }
                }
                catch { }
            }
            return false;
        }
    }
}

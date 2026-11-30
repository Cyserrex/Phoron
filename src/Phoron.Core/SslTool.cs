using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography.X509Certificates;
using System.Text;

namespace Phoron.Core
{
    /// <summary>
    /// Membuat sertifikat untuk localhost dan situs *.test supaya situs lokal
    /// bisa diakses lewat https tanpa peringatan (setelah CA-nya dipasang ke
    /// Trusted Root). SAN-nya nama situs satu per satu, bukan wildcard - lihat
    /// <see cref="NamaUntukSan"/>.
    ///
    /// Dua sertifikat, bukan satu: CA lokal (phoron-ca.crt) yang dipercayai
    /// Windows, dan sertifikat situs (phoron.crt) yang ditandatangani CA itu dan
    /// dipakai Apache. Dulu keduanya satu sertifikat self-signed ber-CA:TRUE.
    /// Chrome dan Edge menerimanya, tapi Firefox TIDAK PERNAH - sekalipun sudah
    /// dipasang ke Trusted Root dan enterprise_roots aktif - karena mozilla::pkix
    /// menolak sertifikat CA yang dipakai sebagai sertifikat server
    /// (MOZILLA_PKIX_ERROR_CA_CERT_USED_AS_END_ENTITY). Dengan CA terpisah,
    /// sertifikat situs juga bisa dibuat ulang tanpa harus dipercayai lagi.
    /// </summary>
    public static class SslTool
    {
        public static string CrtPath { get { return Path.Combine(Paths.EtcSsl, "phoron.crt"); } }
        public static string KeyPath { get { return Path.Combine(Paths.EtcSsl, "phoron.key"); } }
        public static string CaCrtPath { get { return Path.Combine(Paths.EtcSsl, "phoron-ca.crt"); } }
        public static string CaKeyPath { get { return Path.Combine(Paths.EtcSsl, "phoron-ca.key"); } }

        /// <summary>
        /// CA ikut disyaratkan: instalasi lama hanya punya phoron.crt model
        /// lama, dan dengan begini Engine membuatkan pasangan baru pada Apply
        /// berikutnya alih-alih terus menyajikan sertifikat yang ditolak Firefox.
        /// </summary>
        public static bool Exists
        {
            get { return File.Exists(CrtPath) && File.Exists(KeyPath) && File.Exists(CaCrtPath); }
        }

        const string Organisasi = "Phoron Local Development";

        /// <summary>openssl.exe ikut dalam paket Apache; tidak perlu unduhan terpisah.</summary>
        public static string FindOpenSsl(BinPackage apache)
        {
            if (apache == null) return null;
            var p = Path.Combine(apache.Path, "bin", "openssl.exe");
            return File.Exists(p) ? p : null;
        }

        /// <summary>Daftar nama situs yang tercakup sertifikat situs saat ini, satu per baris.</summary>
        public static string NamaPath { get { return Path.Combine(Paths.EtcSsl, "phoron-nama.txt"); } }

        /// <summary>
        /// Nama situs yang masuk SAN: huruf kecil, tanpa titik di tepi, hanya
        /// [a-z0-9.-] dengan label tidak kosong dan tidak diawali/diakhiri '-',
        /// dan harus BERADA DI BAWAH salah satu akhiran yang diizinkan batasan
        /// nama CA (akhiran aktif, "test", akhiran profil lain) - satu nama di
        /// luar batasan membuat Firefox menolak seluruh sertifikat. "localhost"
        /// dibuang (selalu ada sebagai DNS.1). Unik, urut ordinal.
        ///
        /// Dulu SAN-nya wildcard *.akhiran. mozilla::pkix menolak wildcard
        /// dengan kurang dari dua label sesudahnya, jadi *.test tidak pernah
        /// cocok di Firefox - dan sejak CA punya nameConstraints, SAN *.test
        /// membuat SELURUH sertifikat ditolak (SEC_ERROR_BAD_DER), localhost
        /// sekalipun.
        /// </summary>
        public static List<string> NamaUntukSan(string siteSuffix, IEnumerable<string> akhiranLain,
                                                IEnumerable<string> nama)
        {
            var izin = new List<string> { Akhiran(siteSuffix), "test" };
            if (akhiranLain != null)
                foreach (var a in akhiranLain)
                    if (!string.IsNullOrWhiteSpace(a)) izin.Add(Akhiran(a));
            var hasil = new List<string>();
            if (nama != null)
                foreach (var mentah in nama)
                {
                    var n = (mentah ?? "").Trim().Trim('.').ToLowerInvariant();
                    if (n.Length == 0 || n == "localhost") continue;
                    if (!n.All(c => (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '.')) continue;
                    if (n.Split('.').Any(l => l.Length == 0 || l.StartsWith("-") || l.EndsWith("-"))) continue;
                    bool diBawah = izin.Any(a => n.Length > a.Length + 1 && n.EndsWith("." + a, StringComparison.Ordinal));
                    if (diBawah && !hasil.Contains(n)) hasil.Add(n);
                }
            hasil.Sort(StringComparer.Ordinal);
            return hasil;
        }

        /// <summary>
        /// Semua nama ini sudah ada di sertifikat situs sekarang (menurut
        /// phoron-nama.txt). Berkas yang tidak ada = belum tercakup: sertifikat
        /// dari versi sebelum 1.42.6 masih ber-SAN *.test dan harus diganti.
        /// </summary>
        public static bool NamaTercakup(IEnumerable<string> nama)
        {
            string[] baris;
            try { baris = File.ReadAllLines(NamaPath); } catch { return false; }
            var ada = new HashSet<string>(baris.Select(b => b.Trim()).Where(b => b.Length > 0), StringComparer.Ordinal);
            return (nama ?? Enumerable.Empty<string>()).All(ada.Contains);
        }

        /// <summary>
        /// Buat sertifikat situs untuk localhost, loopback, dan nama situs
        /// (disaring <see cref="NamaUntukSan"/>), ditandatangani CA lokal. CA
        /// yang sudah ada DIPAKAI ULANG, jadi kepercayaan yang sudah dipasang
        /// tetap berlaku. Mengembalikan pesan kesalahan, atau null bila berhasil.
        /// </summary>
        public static string Generate(BinPackage apache, string siteSuffix,
                                      IEnumerable<string> akhiranLain = null,
                                      IEnumerable<string> namaSitus = null)
        {
            var openssl = FindOpenSsl(apache);
            if (openssl == null) return Lang.T("openssl.exe tidak ditemukan di paket Apache yang dipilih.");

            var suffix = Akhiran(siteSuffix);
            Directory.CreateDirectory(Paths.EtcSsl);

            // CA tanpa batasan nama (buatan Phoron sebelum 1.39), atau yang tidak
            // mencakup akhiran ini, dibuang BESERTA kuncinya. Kunci itulah yang
            // berbahaya: siapa pun yang bisa membacanya bisa menerbitkan
            // sertifikat untuk situs apa saja yang dipercaya seluruh mesin.
            // Sertifikat lamanya mungkin masih ada di Trusted Root, tapi tanpa
            // kunci ia tidak bisa menandatangani apa pun lagi - dan Trust()
            // berikutnya membuangnya lewat BuangAkarLama.
            if (File.Exists(CaCrtPath) && !CaMencakup(suffix))
            {
                try { File.Delete(CaKeyPath); } catch { }
                try { File.Delete(CaCrtPath); } catch { }
            }
            Directory.CreateDirectory(Paths.Tmp);
            var kerja = Path.GetDirectoryName(openssl);

            // Ekstensi ditulis lewat berkas konfigurasi, bukan -addext: opsi itu
            // baru ada di OpenSSL 1.1.1, sedangkan paket Apache lama membawa 1.0.2.
            if (!File.Exists(CaCrtPath) || !File.Exists(CaKeyPath))
            {
                var caCnf = Path.Combine(Paths.Tmp, "phoron-ca.cnf");
                var ca = new StringBuilder();
                ca.AppendLine("[req]");
                ca.AppendLine("default_bits = 2048");
                ca.AppendLine("prompt = no");
                ca.AppendLine("default_md = sha256");
                ca.AppendLine("distinguished_name = dn");
                ca.AppendLine("x509_extensions = ca");
                ca.AppendLine();
                ca.AppendLine("[dn]");
                ca.AppendLine("C = ID");
                ca.AppendLine("O = " + Organisasi);
                ca.AppendLine("CN = Phoron Local CA");
                ca.AppendLine();
                ca.AppendLine("[ca]");
                // pathlen:0 - CA ini hanya boleh menandatangani sertifikat situs,
                // bukan CA lain. Kuncinya tergeletak di disk; batasi apa yang
                // bisa dilakukan dengannya.
                ca.AppendLine("basicConstraints = critical, CA:TRUE, pathlen:0");
                ca.AppendLine("keyUsage = critical, keyCertSign, cRLSign");
                ca.AppendLine("subjectKeyIdentifier = hash");
                // Batasan nama: CA ini HANYA sah untuk akhiran situs Phoron,
                // localhost, dan loopback. pathlen:0 tidak membatasi nama apa
                // pun - tanpa ini kunci di disk cukup untuk memalsukan
                // sertifikat google.com yang diterima setiap browser di mesin ini.
                ca.AppendLine("nameConstraints = " + BatasanNama(suffix, akhiranLain));
                File.WriteAllText(caCnf, ca.ToString(), new UTF8Encoding(false));

                var resCa = JalankanOpenSsl(openssl, kerja, caCnf,
                    "req -x509 -nodes -days 3650 -newkey rsa:2048"
                    + " -keyout \"" + CaKeyPath + "\" -out \"" + CaCrtPath + "\""
                    + " -config \"" + caCnf + "\"");
                // CA baru berarti jawaban "sudah dipercaya" yang tersimpan
                // menjawab pertanyaan tentang CA yang sudah tidak ada lagi.
                LupakanKepercayaan();
                if (!File.Exists(CaCrtPath) || !File.Exists(CaKeyPath))
                    return Lang.T("openssl gagal membuat CA: {0}", resCa.All);
            }

            var cnf = Path.Combine(Paths.Tmp, "phoron-ssl.cnf");
            var csr = Path.Combine(Paths.Tmp, "phoron.csr");
            var sb = new StringBuilder();
            sb.AppendLine("[req]");
            sb.AppendLine("default_bits = 2048");
            sb.AppendLine("prompt = no");
            sb.AppendLine("default_md = sha256");
            sb.AppendLine("distinguished_name = dn");
            sb.AppendLine();
            sb.AppendLine("[dn]");
            sb.AppendLine("C = ID");
            sb.AppendLine("O = " + Organisasi);
            sb.AppendLine("CN = localhost");
            sb.AppendLine();
            sb.AppendLine("[leaf]");
            sb.AppendLine("basicConstraints = critical, CA:FALSE");
            sb.AppendLine("keyUsage = critical, digitalSignature, keyEncipherment");
            sb.AppendLine("extendedKeyUsage = serverAuth");
            sb.AppendLine("subjectKeyIdentifier = hash");
            sb.AppendLine("authorityKeyIdentifier = keyid");
            // Tanpa subjectAltName, browser modern menolak sertifikatnya mentah-mentah.
            sb.AppendLine("subjectAltName = @alt");
            sb.AppendLine();
            sb.AppendLine("[alt]");
            var nama = NamaUntukSan(suffix, akhiranLain, namaSitus);
            sb.AppendLine("DNS.1 = localhost");
            for (int i = 0; i < nama.Count; i++)
                sb.AppendLine("DNS." + (i + 2) + " = " + nama[i]);
            sb.AppendLine("IP.1 = 127.0.0.1");
            sb.AppendLine("IP.2 = ::1");
            File.WriteAllText(cnf, sb.ToString(), new UTF8Encoding(false));

            // Ditulis ke nama sementara lalu dipindah: Apache yang sedang jalan
            // tidak boleh sempat melihat pasangan crt/key yang tidak cocok.
            var crtBaru = CrtPath + ".baru";
            var keyBaru = KeyPath + ".baru";
            try { File.Delete(crtBaru); File.Delete(keyBaru); File.Delete(csr); } catch { }

            var res = JalankanOpenSsl(openssl, kerja, cnf,
                "req -new -nodes -newkey rsa:2048"
                + " -keyout \"" + keyBaru + "\" -out \"" + csr + "\""
                + " -config \"" + cnf + "\"");
            if (!File.Exists(keyBaru) || !File.Exists(csr)) return Lang.T("openssl gagal: {0}", res.All);

            // Nomor seri acak, bukan -CAcreateserial yang mulai dari angka kecil
            // di berkas .srl: kalau CA dibuat ulang dengan nama yang sama, seri
            // yang berulang membuat Firefox menolak dengan
            // SEC_ERROR_REUSED_ISSUER_AND_SERIAL.
            var seri = "0x" + Guid.NewGuid().ToString("N").Substring(0, 16);
            res = JalankanOpenSsl(openssl, kerja, cnf,
                "x509 -req -sha256 -days 3650"
                + " -in \"" + csr + "\""
                + " -CA \"" + CaCrtPath + "\" -CAkey \"" + CaKeyPath + "\""
                + " -set_serial " + seri
                + " -extfile \"" + cnf + "\" -extensions leaf"
                + " -out \"" + crtBaru + "\"");
            try { File.Delete(csr); } catch { }
            if (!File.Exists(crtBaru)) return Lang.T("openssl gagal: {0}", res.All);

            try
            {
                GantiBerkas(keyBaru, KeyPath);
                GantiBerkas(crtBaru, CrtPath);
            }
            catch (Exception ex) { return Lang.T("Sertifikat tidak bisa disimpan: {0}", ex.Message); }
            // Gagal menulis daftar ini hanya berarti sertifikat dibuat ulang lagi
            // pada penerapan berikutnya - tidak ada yang rusak.
            try { File.WriteAllText(NamaPath, string.Concat(nama.Select(n => n + "\r\n")), new UTF8Encoding(false)); }
            catch { }
            ConfigWriter.TandaiWebBerubah();
            return null;
        }

        static Shell.RunResult JalankanOpenSsl(string openssl, string kerja, string cnf, string args)
        {
            var env = new System.Collections.Generic.Dictionary<string, string>
            {
                // Tanpa OPENSSL_CONF, openssl bawaan Apache mencari berkas config di
                // jalur build-nya (c:\...\ssl) dan gagal dengan pesan yang membingungkan.
                { "OPENSSL_CONF", cnf },
            };
            return Shell.Run(openssl, args, kerja, 120000, env);
        }

        static void GantiBerkas(string sumber, string tujuan)
        {
            if (File.Exists(tujuan)) File.Delete(tujuan);
            File.Move(sumber, tujuan);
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
        // Umurnya pendek, dan singgahannya dibuang tegas begitu Phoron sendiri
        // memasang sertifikatnya. Yang tidak boleh terjadi: orang menekan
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

        static string Akhiran(string siteSuffix)
        {
            return string.IsNullOrWhiteSpace(siteSuffix) ? "test" : siteSuffix.Trim().Trim('.').ToLowerInvariant();
        }

        /// <summary>
        /// Nilai nameConstraints untuk CA baru: akhiran aktif, akhiran profil
        /// lain (supaya berganti profil tidak memaksa CA dibuat dan dipercayai
        /// ulang), "test", localhost, dan alamat loopback. "DNS:test" mencakup
        /// test itu sendiri dan semua nama di bawahnya (RFC 5280 4.2.1.10).
        /// </summary>
        public static string BatasanNama(string siteSuffix, IEnumerable<string> akhiranLain = null)
        {
            var semua = new List<string> { Akhiran(siteSuffix), "test", "localhost" };
            if (akhiranLain != null)
                foreach (var a in akhiranLain)
                    if (!string.IsNullOrWhiteSpace(a)) semua.Add(Akhiran(a));
            var sb = new StringBuilder("critical");
            foreach (var a in semua.Distinct(StringComparer.OrdinalIgnoreCase))
                sb.Append(", permitted;DNS:").Append(a);
            sb.Append(", permitted;IP:127.0.0.1/255.255.255.255");
            sb.Append(", permitted;IP:0:0:0:0:0:0:0:1/FFFF:FFFF:FFFF:FFFF:FFFF:FFFF:FFFF:FFFF");
            return sb.ToString();
        }

        /// <summary>
        /// Apakah CA yang ada punya batasan nama dan batasan itu mencakup
        /// akhiran ini. CA tanpa batasan sama sekali selalu false.
        /// </summary>
        public static bool CaMencakup(string siteSuffix)
        {
            if (!File.Exists(CaCrtPath)) return false;
            try
            {
                using (var ca = new X509Certificate2(CaCrtPath))
                {
                    var ext = ca.Extensions.Cast<X509Extension>()
                                .FirstOrDefault(x => x.Oid.Value == "2.5.29.30");
                    if (ext == null) return false;
                    return BatasanMemuat(ext.Format(false), Akhiran(siteSuffix));
                }
            }
            catch { return false; }
        }

        /// <summary>
        /// Teks hasil Format() dari CryptoAPI, mis. "Permitted=Subtrees[1]...
        /// DNS Name=test, ...". Dicocokkan per nama utuh, jadi "test" tidak
        /// ikut cocok dengan "testing".
        /// </summary>
        public static bool BatasanMemuat(string teks, string akhiran)
        {
            if (string.IsNullOrEmpty(teks)) return false;
            foreach (System.Text.RegularExpressions.Match m in
                     System.Text.RegularExpressions.Regex.Matches(teks, @"DNS Name=([^\s,]+)"))
                if (string.Equals(m.Groups[1].Value.TrimStart('.'), akhiran, StringComparison.OrdinalIgnoreCase))
                    return true;
            return false;
        }

        /// <summary>Sertifikat perlu dibuat (ulang) untuk akhiran ini.</summary>
        public static bool PerluDibuat(string siteSuffix)
        {
            return !Exists || !CaMencakup(siteSuffix);
        }

        /// <summary>Pasang CA ke Trusted Root Windows. Butuh hak admin.</summary>
        public static string Trust()
        {
            if (!Exists) return Lang.T("Sertifikat belum dibuat.");
            if (!HostsFile.IsAdmin()) return Lang.T("Perlu menjalankan Phoron sebagai Administrator.");
            var res = Shell.Run("certutil.exe", "-addstore -f Root \"" + CaCrtPath + "\"", Paths.Root, 60000);
            // Jawaban lama tidak berlaku lagi - gudangnya baru saja berubah.
            LupakanKepercayaan();
            if (!res.Ok) return Lang.T("certutil gagal: {0}", res.All);
            BuangAkarLama();
            return null;
        }

        /// <summary>
        /// Buang sertifikat Phoron lama dari Trusted Root: setiap "buat ulang"
        /// model lama meninggalkan satu akar yang kuncinya sudah tidak dipakai.
        /// Hanya yang diterbitkan Phoron sendiri (O=Phoron Local Development,
        /// self-signed) dan bukan CA yang sekarang. Gagal diam-diam: ini bersih-
        /// bersih, bukan syarat supaya HTTPS jalan.
        /// </summary>
        static void BuangAkarLama()
        {
            string sidik;
            try { using (var punya = new X509Certificate2(CaCrtPath)) sidik = punya.Thumbprint; }
            catch { return; }

            foreach (var lokasi in new[] { StoreLocation.LocalMachine, StoreLocation.CurrentUser })
            {
                try
                {
                    var store = new X509Store(StoreName.Root, lokasi);
                    store.Open(OpenFlags.ReadWrite);
                    try
                    {
                        foreach (var c in store.Certificates)
                        {
                            bool milikPhoron = c.Subject == c.Issuer
                                && c.Subject.IndexOf("O=" + Organisasi, StringComparison.Ordinal) >= 0;
                            if (milikPhoron && !string.Equals(c.Thumbprint, sidik, StringComparison.OrdinalIgnoreCase))
                            {
                                try { store.Remove(c); } catch { }
                            }
                            c.Dispose();
                        }
                    }
                    finally { store.Close(); }
                }
                catch { }
            }
        }
    }
}

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;

namespace Phoron.Core
{
    /// <summary>
    /// Perekat seluruh bagian yang dilihat UI: setelan, daftar paket, profil,
    /// situs, dan keadaan layanan. UI hanya berbicara dengan kelas ini.
    ///
    /// Sejak 1.43 Engine selalu klien phorond (lihat Jarak\EngineJarak.cs):
    /// berkas pengguna dibaca sendiri, sedangkan menulis konfigurasi dan
    /// menyalakan layanan dikerjakan daemon. Core dalam-proses yang dulu
    /// memegang Apache dan MySQL di proses UI ini sudah dipensiunkan - dua
    /// pemilik layanan yang sama hanya menghasilkan dua Apache berebut port 80.
    /// </summary>
    public partial class Engine
    {
        public Settings Settings { get; private set; }
        public List<BinPackage> Packages { get; private set; }
        public List<Profile> Profiles { get; private set; }
        public Profile Active { get; private set; }
        /// <summary>Keadaan Apache/MySQL: cerminan keadaan di phorond (Jarak.LayananJarak).</summary>
        public ILayanan Services { get; private set; }
        /// <summary>Proyek Node/TypeScript yang berjalan di phorond (Jarak.NodeJarak).</summary>
        public IProsesNode Node { get; private set; }

        public List<NodeApp> NodeAppsList { get; private set; }
        /// <summary>Hasil pengecekan rilis terakhir; null bila belum pernah dicek.</summary>
        public HasilCek Pembaruan { get; private set; }
        /// <summary>Peringatan terapan terakhir dari daemon, dan folder php.ini profil.</summary>
        public HasilTerapkan LastBuild { get; private set; }
        public List<Site> Sites { get; private set; }

        public event Action<string> Log;

        /// <summary>
        /// Keluhan saat memuat setelan dan profil: berkas cacat, profil yang
        /// tidak terbaca. Ikut ditampilkan di panel Perhatian pada Beranda,
        /// sebab kalau tidak, satu-satunya tandanya adalah setelan yang
        /// diam-diam kembali ke bawaan.
        /// </summary>
        public readonly List<string> MasalahMuat = new List<string>();

        /// <summary>
        /// Port profil yang dipegang proses jenis milik Phoron (httpd, mysqld,
        /// nginx, php-cgi) padahal daemon tidak merasa menjalankannya - sisa
        /// salinan sebelumnya yang berakhir tanpa sempat membersihkan diri.
        /// Daemon yang memeriksa: dialah pemilik layanan yang sah.
        /// </summary>
        public List<PortCheck.Usage> SisaProses()
        {
            return SisaProsesJarak();
        }

        /// <summary>
        /// Hentikan sisa proses itu. Daemon meminta MySQL berhenti dengan rapi
        /// lebih dulu - dimatikan mendadak, InnoDB harus memulihkan diri saat
        /// start berikutnya, dan itu bisa memakan waktu lama.
        /// </summary>
        public Task<List<string>> HentikanSisaAsync()
        {
            return AksiJarakAsync("hentikan_sisa", null, BatasLama);
        }

        /// <summary>
        /// Cek rilis terbaru di GitHub. Dengan <paramref name="paksa"/> false,
        /// pengecekan dilewati bila baru saja dilakukan - API GitHub tanpa token
        /// dibatasi 60 permintaan per jam per IP, dan menanyakannya tiap kali
        /// jendela dibuka menghabiskan jatah itu tanpa menghasilkan apa pun baru.
        /// </summary>
        public System.Threading.Tasks.Task<HasilCek> CekPembaruanAsync(bool paksa)
        {
            if (!paksa)
            {
                if (!Settings.CekPembaruan) return Task.FromResult<HasilCek>(null);
                if ((DateTime.UtcNow - Settings.CekTerakhir).TotalHours < 6) return Task.FromResult(Pembaruan);
            }
            // Pengecekan yang sedang berjalan dipakai bersama: tombol di Setelan
            // dan Tentang, ditambah cek saat mulai, tidak menembak GitHub dua kali.
            var jalan = _cekBerjalan;
            if (jalan != null && !jalan.IsCompleted) return jalan;
            return _cekBerjalan = CekSekarangAsync();
        }

        Task<HasilCek> _cekBerjalan;
        string _galatCekTerakhir;
        DateTime _galatCekWaktu;

        async Task<HasilCek> CekSekarangAsync()
        {
            var hasil = await Updater.CekAsync();
            Settings.CekTerakhir = DateTime.UtcNow;
            Settings.Save();
            Pembaruan = hasil;
            if (hasil.Galat != null)
            {
                // Galat yang sama berulang dalam semenit (orang menekan "Cek" lagi
                // karena jaringan sedang putus) cukup dicatat sekali di log.
                bool ulang = hasil.Galat == _galatCekTerakhir
                             && (DateTime.UtcNow - _galatCekWaktu).TotalSeconds < 60;
                _galatCekTerakhir = hasil.Galat;
                _galatCekWaktu = DateTime.UtcNow;
                if (!ulang) Say("Cek pembaruan: " + hasil.Galat);
            }
            else
            {
                _galatCekTerakhir = null;
                if (hasil.LebihBaru) Say("Pembaruan tersedia: Phoron " + hasil.Versi + ".");
                else Say("Phoron " + AppInfo.Version + " sudah versi terbaru.");
            }
            return hasil;
        }

        /// <summary>Sebanyak ini baris riwayat disimpan untuk ditampilkan di layar.</summary>
        const int RiwayatMaks = 200;

        readonly Queue<BarisLog> _riwayat = new Queue<BarisLog>();

        /// <summary>
        /// Salinan riwayat log terakhir.
        ///
        /// Riwayatnya dipegang di sini, bukan di halaman Beranda, karena halaman
        /// itu DIBUAT ULANG setiap kali navigasi berpindah - dan antrian yang
        /// tinggal di dalamnya ikut hilang bersamanya. Gejalanya: panel Aktivitas
        /// mendadak kosong sepulang dari tab lain, seolah tidak pernah terjadi
        /// apa-apa. Engine hidup selama aplikasi hidup, jadi di sinilah tempatnya.
        ///
        /// Dikembalikan sebagai salinan: Say() bisa dipanggil dari utas layanan,
        /// sementara yang membacanya utas layar.
        /// </summary>
        public List<BarisLog> Riwayat()
        {
            lock (_riwayat) return new List<BarisLog>(_riwayat);
        }

        public void Say(string text)
        {
            // Log Aktivitas milik daemon. Barisnya kembali sebagai kabar log,
            // dan baru di situ masuk riwayat dan dikabarkan.
            if (CatatJarak(text)) return;
            // Tidak tersambung: tetap tampil di layar. Dicatat SEBELUM
            // pendengarnya dipanggil, supaya penggambar layar yang membaca
            // Riwayat() sudah melihat baris ini di dalamnya. phoron.log tidak
            // ditulis di sini - satu-satunya penulisnya daemon.
            lock (_riwayat)
            {
                _riwayat.Enqueue(new BarisLog { Waktu = DateTime.Now, Teks = text ?? "" });
                while (_riwayat.Count > RiwayatMaks) _riwayat.Dequeue();
            }

            var h = Log;
            if (h != null) h(text);
        }

        // ------------------------------------------------------------- Pemuatan

        /// <summary>Pindai ulang versi dan muat profil. Aman dipanggil berkali-kali.</summary>
        public void Reload()
        {
            // Daftar milik daemon (lihat PaketDariDaemon). Handshake hanya
            // menyamakan versi PROTOKOL, bukan versi rilis: daemon 1.42.0-1.42.2
            // yang belum mengenal "paket" masih bisa tersambung, dan untuk itu
            // UI memindai sendiri seperti dulu.
            Packages = PaketDariDaemon() ?? BinScanner.ScanAll(Settings.BinRoots);
            NodeAppsList = PakaiUlang(NodeAppsList, NodeAppStore.LoadAll(), a => a.Path, (lama, baru) => lama.SalinDari(baru));
            MasalahMuat.RemoveAll(x => x.StartsWith("Profil "));
            var profil = ProfileStore.LoadAll(MasalahMuat);
            if (profil.Count == 0 && Packages.Any(p => p.Kind == BinKind.Php))
            {
                Say("Belum ada profil - membuatkan satu profil per versi PHP yang ditemukan.");
                profil = ProfileStore.Seed(Packages);
            }
            Profiles = PakaiUlang(Profiles, profil, p => p.FileName, (lama, baru) => lama.SalinDari(baru));
            Active = Profiles.FirstOrDefault(p => p.FileName == Settings.ActiveProfile)
                     ?? ProfilBawaan();
            RefreshSites();
        }

        /// <summary>
        /// Isi <paramref name="baru"/> dengan objek LAMA yang kuncinya sama
        /// (isinya disalin dari yang baru), di dalam daftar lama itu sendiri.
        ///
        /// Halaman memegang rujukan profil, proyek Node, dan daftarnya. Dulu
        /// Reload membuat objek baru semua: halaman Profil dan Node menyunting
        /// objek yatim, lalu halaman Ekstensi atau Situs menyimpan _e.Active
        /// yang sudah berbeda - suntingan port tertimpa nilai lama tanpa pesan,
        /// dan "Hapus proyek" tidak menemukan objeknya di daftar baru.
        /// </summary>
        static List<T> PakaiUlang<T>(List<T> lama, List<T> baru, Func<T, string> kunci, Action<T, T> salin)
            where T : class
        {
            if (lama == null) return baru;
            var peta = new Dictionary<string, T>(StringComparer.OrdinalIgnoreCase);
            foreach (var x in lama)
            {
                var k = kunci(x);
                if (k != null && !peta.ContainsKey(k)) peta[k] = x;
            }
            var hasil = new List<T>(baru.Count);
            foreach (var b in baru)
            {
                T l;
                var k = kunci(b);
                if (k != null && peta.TryGetValue(k, out l))
                {
                    peta.Remove(k);
                    salin(l, b);
                    hasil.Add(l);
                }
                else hasil.Add(b);
            }
            lama.Clear();
            lama.AddRange(hasil);
            return lama;
        }

        /// <summary>
        /// Pindai ulang folder bin dan situs: tombol Pindai ulang, dan sesudah
        /// paket diunduh ke bin. Daemon yang memindai ulang - Reload saja hanya
        /// meminta daftar yang sudah dipegangnya.
        /// </summary>
        public void PindaiUlang()
        {
            PindaiUlangJarak();
        }

        /// <summary>
        /// Tanpa profil aktif tersimpan, yang dipilih adalah profil dengan PHP
        /// paling baru - bukan yang pertama menurut abjad nama berkas, yang
        /// kebetulan selalu versi paling tua.
        /// </summary>
        Profile ProfilBawaan()
        {
            return Profiles
                .OrderByDescending(p =>
                {
                    var php = Find(BinKind.Php, p.PhpId);
                    return php != null ? php.Parsed : new Version(0, 0, 0);
                })
                .FirstOrDefault();
        }

        /// <summary>Peringatan dari pemindaian situs terakhir (folder hilang, nama bentrok).</summary>
        public List<string> SiteWarnings { get; private set; }

        public void RefreshSites()
        {
            SiteWarnings = new List<string>();
            Sites = Active != null ? SiteScanner.Scan(Active, SiteWarnings) : new List<Site>();

            // Catatan dari pemindai situs seluruhnya tentang NAMA host - nama
            // yang bentrok lalu diberi akhiran -2, dan seterusnya. Tanpa Virtual
            // Host, nama itu tidak dipakai siapa pun: alamatnya jalur localhost,
            // dan dua folder berbeda tidak pernah berebut apa pun. Menampilkan
            // keberatan tentang sesuatu yang tidak berlaku hanya melatih orang
            // mengabaikan panel catatan.
            if (!Settings.AutoVhost) SiteWarnings.Clear();
        }

        // ------------------------------------------------------------- Resolusi

        /// <summary>
        /// Paket yang ditunjuk sebuah nilai profil - nama folder, atau jalur
        /// lengkap untuk paket yang nama foldernya kembar (lihat
        /// BinPackage.NilaiSimpan).
        ///
        /// Jalur yang tidak ada di komputer ini - profil dibawa dari komputer
        /// lain - jatuh ke nama folder terakhirnya, sehingga penyesuaian antar
        /// perangkat tetap bekerja seperti dulu.
        /// </summary>
        public BinPackage Find(BinKind kind, string id)
        {
            if (string.IsNullOrEmpty(id)) return null;
            if (id.IndexOf('\\') >= 0 || id.IndexOf('/') >= 0)
            {
                var tepat = Packages.FirstOrDefault(p => p.Kind == kind && SamaJalur(p.Path, id));
                if (tepat != null) return tepat;
                id = Path.GetFileName(id.TrimEnd('\\', '/'));
                if (string.IsNullOrEmpty(id)) return null;
            }
            return Packages.FirstOrDefault(p => p.Kind == kind
                && string.Equals(p.Id, id, StringComparison.OrdinalIgnoreCase));
        }

        /// <summary>Dua nilai profil menunjuk paket yang sama (atau sama-sama kosong).</summary>
        public bool SamaPaket(BinKind kind, string a, string b)
        {
            if (string.IsNullOrEmpty(a) || string.IsNullOrEmpty(b))
                return string.IsNullOrEmpty(a) && string.IsNullOrEmpty(b);
            var pa = Find(kind, a);
            var pb = Find(kind, b);
            if (pa == null || pb == null) return string.Equals(a, b, StringComparison.OrdinalIgnoreCase);
            return SamaJalur(pa.Path, pb.Path);
        }

        public IEnumerable<BinPackage> Of(BinKind kind) { return Packages.Where(p => p.Kind == kind); }

        /// <summary>
        /// Paket yang dipakai untuk sebuah entri profil, DENGAN penyesuaian
        /// kalau yang tercatat tidak ada di komputer ini.
        ///
        /// Berkas profil menyimpan NAMA folder, dan nama itu adalah keadaan
        /// komputer tempat profil dibuat. Dibawa ke komputer lain, namanya kerap
        /// tidak cocok - versi PHP-nya beda, atau Laragon-nya tidak terpasang.
        /// Dulu hasilnya null, dan php.ini ditulis tanpa PHP sama sekali:
        /// Apache menyala, tapi berkas .php diunduh mentah alih-alih dijalankan,
        /// tanpa satu pun pesan yang menyebutkan sebabnya.
        ///
        /// Berkas profilnya TIDAK diubah. Kalau diubah, membawa profil kembali
        /// ke komputer asal akan menemukannya sudah tertimpa.
        /// </summary>
        public BinPackage Pakai(BinKind jenis, string id)
        {
            // Kosong berarti TIDAK DIPAKAI, dan itu pilihan yang disengaja -
            // ada entri "(tidak dipakai)" di ComboBox-nya. Menggantinya dengan
            // versi tertinggi yang kebetulan terpasang adalah kebalikan dari
            // yang diminta orang.
            //
            // Akibatnya nyata dan tidak terlihat sama sekali: profil tanpa
            // MySQL tetap menyalakan MySQL, dan yang dipilih adalah versi
            // tertinggi di seluruh folder bin yang dipindai - termasuk milik
            // XAMPP atau Laragon. Di mesin penulis, profil yang MySQL-nya
            // "(tidak dipakai)" menyalakan MariaDB 10.1.38 dari D:\xampp di
            // port 3306, dan panel Perhatian tidak berkata apa-apa.
            //
            // Penggantian di bawah memang untuk keadaan LAIN: id yang DISEBUT
            // profil tapi tidak ada di komputer ini - penyesuaian antar
            // perangkat. Penyesuaian() sudah memakai batas yang sama sejak
            // awal; hanya di sinilah keduanya tidak sepakat.
            if (string.IsNullOrEmpty(id)) return null;

            var tepat = Find(jenis, id);
            if (tepat != null) return tepat;

            var tersedia = Of(jenis).ToList();
            if (tersedia.Count == 0) return null;

            // Apache dipilih lewat pencocokan toolset, bukan sekadar versi
            // tertinggi: Apache VS16 dengan PHP VC11 mati seketika tanpa pesan.
            if (jenis == BinKind.Apache)
                return ProfileStore.PickApache(Pakai(BinKind.Php, Active != null ? Active.PhpId : null),
                                               tersedia);
            return tersedia.OrderByDescending(x => x.Parsed).FirstOrDefault();
        }

        public BinPackage Php { get { return Active == null ? null : Pakai(BinKind.Php, Active.PhpId); } }
        public BinPackage Apache { get { return Active == null ? null : Pakai(BinKind.Apache, Active.ApacheId); } }
        public BinPackage Nginx { get { return Active == null ? null : Pakai(BinKind.Nginx, Active.NginxId); } }
        public BinPackage MySql { get { return Active == null ? null : Pakai(BinKind.MySql, Active.MySqlId); } }

        /// <summary>
        /// Penyesuaian yang sedang berlaku, untuk dilaporkan ke layar. Diam-diam
        /// memakai versi lain lebih buruk daripada gagal terang-terangan.
        /// </summary>
        public List<string> Penyesuaian()
        {
            var pesan = new List<string>();
            if (Active == null) return pesan;

            Action<BinKind, string, string> periksa = (jenis, id, sebutan) =>
            {
                if (string.IsNullOrEmpty(id)) return;
                if (Find(jenis, id) != null) return;
                var ganti = Pakai(jenis, id);
                pesan.Add(ganti == null
                    ? sebutan + " \"" + id + "\" yang dicatat profil tidak ada di komputer ini, "
                      + "dan tidak ada gantinya. Pasang versinya di halaman Versi, atau pilih yang lain di Profil."
                    : sebutan + " \"" + id + "\" tidak ada di komputer ini; Phoron memakai \""
                      + ganti.Id + "\". Simpan di halaman Profil kalau ingin penggantian ini tetap.");
            };

            periksa(BinKind.Php, Active.PhpId, "Versi PHP");
            if (Active.WebServer == "nginx") periksa(BinKind.Nginx, Active.NginxId, "Versi Nginx");
            else periksa(BinKind.Apache, Active.ApacheId, "Versi Apache");
            periksa(BinKind.MySql, Active.MySqlId, "Versi MySQL");

            // Versi PHP per situs yang tidak ada di komputer ini. Pilihannya
            // TIDAK dihapus dari profil - dibawa pulang ke komputer asalnya,
            // situs itu harus kembali ke versinya sendiri.
            foreach (var kv in Active.PhpPerSitus)
                if (Find(BinKind.Php, kv.Value) == null)
                    pesan.Add("Situs " + Path.GetFileName(kv.Key.TrimEnd('\\')) + " memakai PHP \""
                              + kv.Value + "\", yang tidak ada di komputer ini; sementara ia "
                              + "dilayani PHP profil.");
            return pesan;
        }

        static bool SamaJalur(string a, string b)
        {
            return string.Equals((a ?? "").TrimEnd('\\'), (b ?? "").TrimEnd('\\'),
                                 StringComparison.OrdinalIgnoreCase);
        }

        /// <summary>
        /// Paket PHP yang sungguh melayani situs ini: pilihannya sendiri bila ada
        /// dan terpasang, selain itu PHP profil.
        /// </summary>
        public BinPackage PhpUntuk(Site s)
        {
            if (s != null && Active != null)
                foreach (var kv in Active.PhpPerSitus)
                    if (SamaJalur(kv.Key, s.Path))
                    {
                        var p = Find(BinKind.Php, kv.Value);
                        if (p != null) return p;
                    }
            return Php;
        }

        public BinPackage WebPackage
        {
            get { return Active != null && Active.WebServer == "nginx" ? Nginx : Apache; }
        }

        // --------------------------------------------------------------- Profil

        /// <summary>
        /// Jadikan sebuah profil aktif. Daemon yang mematikan layanan yang
        /// sedang hidup, menulis ulang konfigurasi, lalu - bila diminta -
        /// menyalakannya lagi dengan profil baru.
        /// </summary>
        public async Task<List<string>> SwitchAsync(Profile profile, bool restartIfRunning = true)
        {
            // Satu ganti profil dalam satu waktu. Dua yang berjalan bersamaan
            // (dobel klik, atau Beranda dan Profil berbarengan) saling membaca
            // keadaan setengah jadi milik yang lain.
            await _gantiProfil.WaitAsync();
            try
            {
                return await GantiProfilJarakAsync(profile, restartIfRunning);
            }
            finally { _gantiProfil.Release(); }
        }

        readonly System.Threading.SemaphoreSlim _gantiProfil = new System.Threading.SemaphoreSlim(1, 1);

        /// <summary>Tulis ulang konfigurasi profil aktif (oleh daemon) tanpa menyentuh layanan.</summary>
        public List<string> Apply()
        {
            if (Active == null) return new List<string> { "Belum ada profil." };
            return TerapkanJarak();
        }

        // -------------------------------------------------------------- Layanan

        public Task<bool> StartWebAsync() { return NyalakanJarakAsync("nyalakan_web", ServiceKind.Web); }

        /// <summary>
        /// Web server sedang jalan, tapi konfigurasinya sudah berubah di cakram
        /// sejak ia menyala - jadi yang dilayaninya masih keadaan lama. Tanda
        /// ini milik daemon (Keadaan.perlu_restart_web).
        /// </summary>
        public bool PerluRestartWeb { get { return _perluRestartWebJarak; } }

        /// <summary>Sama dengan <see cref="PerluRestartWeb"/>, untuk my.ini dan MySQL.</summary>
        public bool PerluRestartDb { get { return _perluRestartDbJarak; } }

        public Task StopWebAsync() { return AksiJarakAsync("matikan_web", null, BatasLama); }

        public Task<bool> StartDbAsync() { return NyalakanJarakAsync("nyalakan_db", ServiceKind.Db); }

        public Task StopDbAsync() { return AksiJarakAsync("matikan_db", null, BatasLama); }

        public Task StartAllAsync() { return AksiJarakAsync("nyalakan_semua", null, BatasLama); }

        public Task StopAllAsync() { return AksiJarakAsync("matikan_semua", null, BatasLama); }

        // ------------------------------------------------------------- Kemudahan

        /// <summary>
        /// Lingkungan untuk terminal yang dibuka Phoron.
        ///
        /// Dengan situs: PHP yang melayani SITUS ITU yang ada di PATH, bukan PHP
        /// profil. Proyek Laravel yang butuh PHP 8.2 tetap bisa menjalankan
        /// php artisan dan composer walau profilnya PHP 5.6.
        /// </summary>
        public IDictionary<string, string> ToolEnv(Site situs = null)
        {
            var php = situs != null ? PhpUntuk(situs) : Php;
            bool milikProfil = php != null && Php != null && SamaJalur(php.Path, Php.Path);
            var parts = new List<string>();
            if (php != null) parts.Add(php.Path);
            if (MySql != null) parts.Add(Path.Combine(MySql.Path, "bin"));
            var composer = Path.Combine(Paths.Bin, "composer");
            if (Directory.Exists(composer)) parts.Add(composer);
            var env = new Dictionary<string, string>
            {
                { "PATH", string.Join(";", parts) + ";" + Environment.GetEnvironmentVariable("PATH") },
            };
            // php.ini kolam selalu di etc\php\<versi>, apa pun sakelar "tulis ke
            // folder PHP" - sakelar itu hanya berlaku untuk PHP profil.
            if (php != null)
                env["PHPRC"] = PhpLokal.FolderPhpIni(php, milikProfil && Settings.PhpIniKeFolderPhp);
            return env;
        }

        /// <summary>
        /// Alamat sebuah situs, MENGIKUTI keadaan Virtual Host.
        ///
        /// Tanpa Virtual Host, nama seperti toko.test tidak dilayani vhost mana
        /// pun. Menampilkannya tetap membuat orang mengira alamat itu bekerja -
        /// dan selama namanya masih tertinggal di berkas hosts, ia memang
        /// "menjawab", tapi yang menjawab adalah vhost bawaan dengan isi proyek
        /// LAIN, atau galat 500. Alamat yang salah lebih menyesatkan daripada
        /// alamat yang jelas-jelas tidak ada.
        ///
        /// Yang benar-benar bekerja tanpa vhost adalah jalur di bawah akar
        /// utama. Situs dari folder proyek KEDUA dan seterusnya tidak terjangkau
        /// sama sekali - untuk itu dikembalikan kosong, dan layar menampilkannya
        /// apa adanya.
        /// </summary>
        public string SiteUrl(Site site)
        {
            if (Active == null || site == null) return "http://localhost/";
            var port = Active.HttpPort == 80 ? "" : ":" + Active.HttpPort;
            if (Settings.AutoVhost) return "http://" + site.HostName + port + "/";

            var utama = SiteScanner.DocumentRoot(Active);
            if (string.IsNullOrEmpty(utama) || string.IsNullOrEmpty(site.Path)) return "";
            var jalur = site.Path.TrimEnd('\\');
            var akar = utama.TrimEnd('\\');
            // Dibandingkan pada BATAS FOLDER, bukan sebagai teks biasa. Tanpa
            // pemisah di belakang, "proyek-lain" dikira berada di dalam
            // "proyek", dan alamatnya keluar sebagai http://localhost/-lain/...
            if (!string.Equals(jalur, akar, StringComparison.OrdinalIgnoreCase)
                && !jalur.StartsWith(akar + Path.DirectorySeparatorChar,
                                     StringComparison.OrdinalIgnoreCase)) return "";

            var relatif = jalur.Substring(akar.Length).Trim('\\').Replace('\\', '/');
            return "http://localhost" + port + "/" + (relatif.Length > 0 ? relatif + "/" : "");
        }

        // ---------------------------------------------------- Situs dan proyek

        /// <summary>
        /// Buka situs di browser dan ingat bahwa ia baru dibuka. Mengembalikan
        /// alamatnya, atau null bila situs ini tidak punya alamat tanpa Virtual
        /// Host (ia ada di folder proyek kedua).
        /// </summary>
        public string BukaSitus(Site site)
        {
            if (site == null) return null;
            var url = SiteUrl(site);
            if (string.IsNullOrEmpty(url)) return null;
            CatatSitusDibuka(site.Path);
            Shell.Open(url);
            return url;
        }

        /// <summary>Taruh situs ini paling depan di daftar terakhir dibuka.</summary>
        public void CatatSitusDibuka(string path)
        {
            if (string.IsNullOrEmpty(path) || Settings == null) return;
            var daftar = Settings.SitusTerakhir ?? new List<string>();
            daftar.RemoveAll(x => string.Equals(x, path, StringComparison.OrdinalIgnoreCase));
            daftar.Insert(0, path);
            while (daftar.Count > Core.Settings.BatasSitusTerakhir) daftar.RemoveAt(daftar.Count - 1);
            Settings.SitusTerakhir = daftar;
            // Daemon yang mencatat ke phoron.ini; salinan di atas hanya supaya
            // daftar di layar langsung benar.
            CatatSitusJarak(path);
        }

        /// <summary>
        /// Situs yang terakhir dibuka dan masih ada di profil ini, terbaru dulu.
        /// Folder yang sudah dihapus atau milik profil lain dilewati diam-diam.
        /// </summary>
        public List<Site> SitusTerakhirDaftar(int maks)
        {
            var hasil = new List<Site>();
            if (Settings == null || Settings.SitusTerakhir == null) return hasil;
            foreach (var p in Settings.SitusTerakhir)
            {
                var s = Sites.FirstOrDefault(x => string.Equals(x.Path, p, StringComparison.OrdinalIgnoreCase));
                if (s != null) hasil.Add(s);
                if (hasil.Count >= maks) break;
            }
            return hasil;
        }

        /// <summary>
        /// Jalankan proyek Node dengan Node pilihannya. Mengembalikan pesan galat,
        /// atau null bila prosesnya dimulai. Dipakai halaman Node dan Beranda -
        /// satu jalur, supaya keduanya berperilaku sama.
        /// </summary>
        public string JalankanNode(NodeApp app) { return JalankanNode(app, 0); }

        /// <summary>Seperti <see cref="JalankanNode(NodeApp)"/>, dengan port untuk kali ini saja.</summary>
        public string JalankanNode(NodeApp app, int portSekali)
        {
            if (app == null) return Lang.T("Proyek belum dipilih.");
            // Hitungan pemakaian (urutan kartu Node) dicatat phorond saat
            // proyeknya berhasil dimulai, supaya proyek yang dijalankan dari
            // menu baki ikut terhitung. Jangan dicatat lagi di sini.
            return JalankanNodeJarak(app, portSekali);
        }

        /// <summary>
        /// Seperti <see cref="JalankanNode(NodeApp, int)"/>, tanpa memblokir
        /// pemanggil. Untuk tombol: daemon menjalankan perintah satu klien satu
        /// per satu, jadi jalankan_node bisa mengantre di belakang Nyalakan
        /// semua yang menunggu MySQL memulihkan diri - dulu utas layar ikut
        /// menunggu ("Not Responding") lalu menampilkan galat batas waktu palsu.
        /// </summary>
        public Task<string> JalankanNodeAsync(NodeApp app, int portSekali = 0)
        {
            if (app == null) return Task.FromResult(Lang.T("Proyek belum dipilih."));
            return JalankanNodeJarakAsync(app, portSekali);
        }

        /// <summary>
        /// Port bebas pertama mulai dari <paramref name="mulai"/>, melewati port
        /// web server dan MySQL profil ini. 0 bila 50 port berturut-turut terpakai.
        /// </summary>
        public int CariPortBebas(int mulai)
        {
            if (mulai <= 0) mulai = 3001;
            for (int p = mulai; p < mulai + 50 && p < 65536; p++)
            {
                if (Active != null && (p == Active.HttpPort || p == Active.HttpsPort || p == Active.MySqlPort)) continue;
                if (PortCheck.IsFree(p)) return p;
            }
            return 0;
        }

        /// <summary>Port yang ditawarkan untuk proyek yang gagal karena portnya terpakai; 0 bila tidak ada.</summary>
        public int PortTawaran(NodeApp app)
        {
            if (app == null) return 0;
            var bentrok = Node.PortBentrok(app.Path);
            return bentrok > 0 ? CariPortBebas(bentrok + 1) : 0;
        }

        public string RootUrl()
        {
            if (Active == null) return "http://localhost/";
            return "http://localhost" + (Active.HttpPort == 80 ? "" : ":" + Active.HttpPort) + "/";
        }
    }

    /// <summary>
    /// Hasil terapan terakhir sebagaimana dibaca UI: peringatannya (sudah
    /// diterjemahkan, digabung dengan keluhan muat) dan folder php.ini profil
    /// aktif. Berkas konfigurasi lainnya milik daemon, jadi tidak ikut.
    /// </summary>
    public sealed class HasilTerapkan
    {
        public string PhpIniDir;
        public readonly List<string> Warnings = new List<string>();
    }
}
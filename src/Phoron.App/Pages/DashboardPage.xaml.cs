using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Documents;
using System.Windows.Threading;
using Phoron.Core;

namespace Phoron.App.Pages
{
    public partial class DashboardPage : UserControl
    {
        readonly Engine _e = AppState.Engine;
        bool _loading;

        public DashboardPage()
        {
            InitializeComponent();
            // Berlangganan di Loaded, BUKAN di konstruktor. Unloaded hanya datang
            // untuk elemen yang pernah Loaded. Saat jendela dibuat ulang dari baki
            // dengan tab lain, halaman ini dibuat lalu langsung diganti sebelum
            // sempat tampil - langganan dari konstruktor tidak pernah dilepas,
            // dan Engine memegang halaman yatim itu selamanya, tetap menggambar
            // ulang log walau Phoron hanya ada di baki.
            Loaded += (s, ev) =>
            {
                _e.Log -= OnLog;
                _e.Log += OnLog;
                // Riwayat yang sudah ada digambar seketika. Halaman ini dibuat
                // ulang tiap kali navigasi berpindah, jadi tanpa ini panel
                // Aktivitas selalu tampak kosong sepulang dari tab lain.
                GambarLog();
            };
            Unloaded += (s, ev) => _e.Log -= OnLog;
            // Kartu proyek Node ikut hidup: keluaran, keadaan, dan alamatnya.
            // Pola yang sama: pasang di Loaded, lepas di Unloaded.
            Loaded += (s, ev) =>
            {
                LepasNode();
                _e.Node.Output += OnNode;
                _e.Node.StateChanged += OnNodeState;
                _e.Node.UrlFound += OnNode;
                // Profil diganti atau dimuat ulang dari luar (menu baki,
                // halaman Profil): kotak profil ikut diisi ulang. Dulu hanya
                // diisi di konstruktor - kotaknya tetap menunjuk profil lama
                // dan tombol Ganti muncul padahal tidak ada yang perlu diganti.
                AppState.Changed += OnProfilBerubah;
                LoadProfiles();
                IsiNode();
                IsiSitusTerakhir();
            };
            Unloaded += (s, ev) => LepasNode();
            // Pindah Wi-Fi atau kabel dicabut: alamat yang tertulis ikut berganti.
            // Event statis, jadi wajib dilepas - alasan yang sama dengan _e.Log.
            Loaded += (s, ev) =>
            {
                System.Net.NetworkInformation.NetworkChange.NetworkAddressChanged -= OnAlamatBerubah;
                System.Net.NetworkInformation.NetworkChange.NetworkAddressChanged += OnAlamatBerubah;
                BacaAlamat();
            };
            Unloaded += (s, ev) =>
                System.Net.NetworkInformation.NetworkChange.NetworkAddressChanged -= OnAlamatBerubah;
            LoadProfiles();
            RefreshState();
        }

        int _logTertunda;

        /// <summary>
        /// Barisnya sudah dicatat Engine sebelum pendengar ini dipanggil; di
        /// sini tinggal menggambar ulang. Kotak ini untuk melihat sekilas -
        /// riwayat lengkapnya ada di halaman Log.
        ///
        /// DUA HAL YANG DULU SALAH DI SATU BARIS INI.
        ///
        /// Pertama, Invoke MEMBLOKIR pemanggilnya, dan pemanggilnya adalah utas
        /// yang membaca keluaran httpd dan mysqld. Selama panel ini menggambar,
        /// utas itu berhenti membaca - dan kalau utas layar sedang sibuk, ia
        /// berhenti lebih lama lagi. BeginInvoke tidak menunggu siapa pun.
        ///
        /// Kedua, tiap baris memicu satu penggambaran ulang penuh. mysqld
        /// mencetak belasan baris beruntun tiap kali menyala, masing-masing
        /// menggambar ulang dua ratus paragraf yang hampir seluruhnya sama -
        /// dan hanya gambar yang terakhir yang sempat dilihat mata. Sekarang
        /// permintaan yang datang selagi satu penggambaran masih mengantre
        /// ikut menumpang padanya, jadi satu semburan cukup sekali gambar.
        /// </summary>
        void OnLog(string text)
        {
            // Sudah ada yang mengantre - biarkan ia yang menggambar.
            if (System.Threading.Interlocked.Exchange(ref _logTertunda, 1) == 1) return;
            Dispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.Background,
                new Action(() =>
                {
                    // Dilepas SEBELUM menggambar: baris yang datang di tengah
                    // penggambaran harus bisa memesan giliran berikutnya, bukan
                    // hilang diam-diam.
                    System.Threading.Interlocked.Exchange(ref _logTertunda, 0);
                    GambarLog();
                }));
        }

        /// <summary>
        /// Menggambar ulang seluruh panel Aktivitas dengan warna per baris.
        ///
        /// Digambar ulang seluruhnya, bukan ditambah satu paragraf: antriannya
        /// dibatasi 200 baris, jadi yang tertua harus ikut hilang dari layar -
        /// dan menyelaraskan dokumen dengan antrian jauh lebih mudah dipercaya
        /// daripada menambah di bawah sambil membuang di atas.
        /// </summary>
        void GambarLog()
        {
            // FlowDocument yang dibuat lewat kode TIDAK mewarisi font dari
            // RichTextBox-nya, dan perataan bawaannya Justify - itu yang bikin
            // hurufnya membesar dan barisnya melar merenggang. Ketiganya
            // disetel tegas supaya panel ini tetap terlihat seperti keluaran
            // terminal, persis seperti sebelum diwarnai.
            var dok = new FlowDocument
            {
                PagePadding = new Thickness(4, 2, 4, 2),
                FontFamily = TxtLog.FontFamily,
                FontSize = TxtLog.FontSize,
                TextAlignment = TextAlignment.Left,
            };
            foreach (var baris in _e.Riwayat())
            {
                var par = new Paragraph { Margin = new Thickness(0) };

                // Jam dipisah dan diredupkan: ia berulang di setiap baris, jadi
                // menuntut perhatian yang sama dengan isinya justru mengaburkan
                // mana yang penting. Waktunya diambil dari saat baris itu DICATAT,
                // bukan saat digambar - kalau tidak, seluruh riwayat akan tampak
                // terjadi bersamaan setiap kali halaman ini dibuka.
                var jam = baris.Waktu.ToString("HH:mm:ss") + "  ";
                var isi = baris.Teks;

                if (jam.Length > 0)
                    par.Inlines.Add(new Run(jam) { Foreground = KuasLog.Jam });

                var run = new Run(isi);
                // Kuasnya diambil dari daftar yang sudah beku, bukan dirakit
                // ulang per baris - lihat KuasLog.
                var jenis = LogWarna.Golongkan(isi);
                var kuas = KuasLog.Untuk(jenis);
                if (kuas != null)
                {
                    run.Foreground = kuas;
                    if (KuasLog.Tebal(jenis)) run.FontWeight = FontWeights.SemiBold;
                }
                par.Inlines.Add(run);
                dok.Blocks.Add(par);
            }
            TxtLog.Document = dok;
            GulungKeBawah();
        }

        /// <summary>
        /// Selalu perlihatkan baris terbaru.
        ///
        /// Memanggil ScrollToEnd sekali saja tidak cukup. GambarLog()
        /// pertama kali jalan dari konstruktor, saat kotak ini belum ditata
        /// sama sekali - belum ada tinggi, belum ada yang bisa digulung - jadi
        /// panggilan itu tidak berbuat apa-apa dan panel diam di baris TERTUA.
        /// Justru itulah keadaan yang paling sering terlihat: halaman ini
        /// dibuat ulang setiap kali navigasi berpindah, jadi tiap kali kembali
        /// ke Beranda seluruh riwayat tampil dari awal, bukan dari ujungnya.
        ///
        /// Karena itu gulungannya diulang sekali lagi SETELAH tata letak
        /// selesai. Yang pertama melayani hal yang lazim - satu baris baru
        /// masuk ke panel yang sudah terbuka; yang kedua melayani halaman yang
        /// baru saja dibuat.
        /// </summary>
        void GulungKeBawah()
        {
            TxtLog.ScrollToEnd();
            Dispatcher.BeginInvoke(DispatcherPriority.Loaded,
                                   new Action(() => TxtLog.ScrollToEnd()));
        }

        void LoadProfiles()
        {
            _loading = true;
            // Dikosongkan dulu: Reload mengisi ulang daftar yang SAMA, dan
            // ItemsSource dengan rujukan yang sama tidak menggambar ulang.
            CmbProfil.ItemsSource = null;
            CmbProfil.ItemsSource = _e.Profiles;
            CmbProfil.DisplayMemberPath = "Name";
            CmbProfil.SelectedItem = _e.Active;
            _loading = false;
            SegarkanTombolGanti();
        }

        void OnProfilBerubah()
        {
            if (!Dispatcher.CheckAccess()) { Dispatcher.BeginInvoke(new Action(OnProfilBerubah)); return; }
            LoadProfiles();
        }

        public void RefreshState()
        {
            // Penjaga utas: kabar daemon datang dari utas pembaca
            // pipe, dan satu jalur saja yang lupa pindah ke utas layar sudah
            // cukup membuat Phoron mati saat dibuka. Dipindahkan di sini, di
            // titik masuk, bukan di tiap pemanggil.
            if (!Dispatcher.CheckAccess()) { Dispatcher.BeginInvoke(new Action(RefreshState)); return; }
            var php = _e.Php;
            var web = _e.WebPackage;
            var db = _e.MySql;
            var p = _e.Active;

            TxtPhp.Text = php != null ? php.Version : "-";
            TxtPhpSub.Text = php != null ? php.Label : Lang.T("belum dipilih di profil");
            TxtWebKind.Text = p != null && p.WebServer == "nginx" ? "Nginx" : "Apache";
            TxtWeb.Text = web != null ? web.Version : "-";
            // Status HTTPS ikut ditulis: tanpa sertifikat, port 443 tidak dibuka
            // sama sekali, dan browser hanya menjawab "tidak dapat tersambung"
            // tanpa menyebutkan sebabnya di mana pun.
            var https = SslTool.Exists
                ? " · https " + (p != null ? p.HttpsPort.ToString() : "?")
                : " · " + Lang.T("https mati");
            TxtWebSub.Text = web != null
                ? web.Label + " · port " + (p != null ? p.HttpPort.ToString() : "?") + https
                : Lang.T("belum dipilih di profil");
            TxtDb.Text = db != null ? db.Version : "-";
            TxtDbSub.Text = db != null
                ? db.Label + " · port " + (p != null ? p.MySqlPort.ToString() : "?")
                : Lang.T("belum dipilih di profil");

            TitikKartu();
            SegarkanRingkas();
            GambarJaringan();

            var ssl = ItemSsl();
            if (ssl != null)
                ssl.Header = Lang.T(!SslTool.Exists ? "Buat sertifikat SSL"
                           : !SslTool.IsTrusted ? "Percayai sertifikat SSL"
                           : "Buat ulang sertifikat SSL");
            ShowConflicts();
        }

        /// <summary>
        /// Titik penanda di pojok tiap kartu: hijau saat layanannya benar-benar
        /// melayani, kelabu saat berhenti atau memang tidak dipakai, merah saat
        /// gagal.
        ///
        /// Kartu PHP mengikuti keadaan WEB SERVER, dan itu disengaja. PHP tidak
        /// punya proses sendiri yang bisa "jalan": ia dimuat ke dalam httpd
        /// (mod_php) atau dilayani php-cgi yang hanya hidup selama web server
        /// hidup. Titik hijau di kartu PHP karena itu berarti satu hal yang
        /// benar - halaman PHP sedang dilayani - bukan "ada proses php.exe".
        ///
        /// Warnanya sama persis dengan titik di panel kiri; keduanya memakai
        /// WarnaLayanan supaya tidak pernah berbeda untuk keadaan yang sama.
        /// </summary>
        void TitikKartu()
        {
            var p = _e.Active;
            var web = _e.Services.WebState;
            var db = _e.Services.DbState;
            var namaWeb = p != null && p.WebServer == "nginx" ? "Nginx" : "Apache";

            var pakaiWeb = p == null || p.PakaiWeb;
            var pakaiDb = p == null || p.PakaiMySql;
            var adaPhp = _e.Php != null;

            // Kelabu untuk yang tidak dipakai: titik merah pada layanan yang
            // memang sengaja tidak dipilih membaca seperti kerusakan.
            var keadaanWeb = pakaiWeb ? web : ServiceState.Berhenti;
            var keadaanDb = pakaiDb ? db : ServiceState.Berhenti;
            var keadaanPhp = adaPhp && pakaiWeb ? web : ServiceState.Berhenti;

            DotKartuWeb.Fill = WarnaLayanan.Titik(keadaanWeb);
            DotKartuDb.Fill = WarnaLayanan.Titik(keadaanDb);
            DotKartuPhp.Fill = WarnaLayanan.Titik(keadaanPhp);

            // Keterangan saat disentuh, supaya artinya tidak hanya dibawa warna.
            DotKartuWeb.ToolTip = namaWeb + " " + Lang.T(pakaiWeb
                ? web.ToString().ToLowerInvariant() : "tidak dipakai");
            DotKartuDb.ToolTip = Lang.T("MySQL") + " " + Lang.T(pakaiDb
                ? db.ToString().ToLowerInvariant() : "tidak dipakai");
            DotKartuPhp.ToolTip = !adaPhp
                ? "PHP " + Lang.T("tidak dipakai")
                : "PHP " + Lang.T(keadaanPhp == ServiceState.Jalan ? "dilayani" : "belum dilayani");

            // Keadaannya juga ditulis, bukan hanya diwarnai.
            TxtStatusKartuWeb.Text = pakaiWeb ? WarnaLayanan.Teks(web)
                                              : WarnaLayanan.Besar(Lang.T("tidak dipakai"));
            TxtStatusKartuDb.Text = pakaiDb ? WarnaLayanan.Teks(db)
                                            : WarnaLayanan.Besar(Lang.T("tidak dipakai"));
            TxtStatusKartuPhp.Text = !adaPhp || !pakaiWeb
                ? WarnaLayanan.Besar(Lang.T("tidak dipakai"))
                : WarnaLayanan.Besar(Lang.T(keadaanPhp == ServiceState.Jalan ? "dilayani" : "belum dilayani"));
        }

        // Statis: halaman ini dibuat ulang tiap pindah tab, sedangkan nyala-ulang
        // yang dimulai halaman lama masih berjalan. Hanya disentuh utas layar.
        static bool _mengubahJaringan;
        List<string> _alamat = new List<string>();
        DispatcherTimer _tandaSalin;

        void OnAlamatBerubah(object sender, EventArgs e)
        {
            Dispatcher.BeginInvoke(new Action(BacaAlamat));
        }

        async void BacaAlamat()
        {
            _alamat = await System.Threading.Tasks.Task.Run(() => JaringanLokal.Alamat());
            GambarJaringan();
        }

        /// <summary>
        /// Sakelar akses jaringan dan alamat untuk diketik di HP. Alamatnya hanya
        /// tampil selama memang bisa dibuka: akses menyala DAN web server jalan.
        /// </summary>
        void GambarJaringan()
        {
            var nyala = _e.Settings.AksesJaringan;
            var web = _e.Services.WebState;
            SwJaringan.IsChecked = nyala;
            SwJaringan.IsEnabled = !_mengubahJaringan
                && web != ServiceState.Menyalakan && web != ServiceState.Mematikan;
            // Berwarna selama terbuka: keadaan ini mudah terlupa menyala.
            PanelJaringan.Background = nyala
                ? new SolidColorBrush(Color.FromArgb(0x33, 0xE0, 0xA0, 0x20)) : Brushes.Transparent;

            BtnAlamatJaringan.Visibility = nyala && web == ServiceState.Jalan && !_mengubahJaringan
                ? Visibility.Visible : Visibility.Collapsed;
            var ada = _alamat.Count > 0;
            var port = _e.Active != null ? _e.Active.HttpPort : 80;
            var url = _alamat.Select(ip => JaringanLokal.Url(ip, port)).ToList();
            TxtAlamatJaringan.Text = ada ? url[0] : Lang.T("tidak tersambung ke jaringan");
            IkonSalinJaringan.Visibility = ada ? Visibility.Visible : Visibility.Collapsed;
            BtnAlamatJaringan.IsEnabled = ada;
            System.Windows.Automation.AutomationProperties.SetName(BtnAlamatJaringan, TxtAlamatJaringan.Text);
            BtnAlamatJaringan.ToolTip = Lang.T("Klik untuk menyalin. Proyek dibuka lewat {0}/nama-proyek/. Pakai http, bukan https: sertifikat Phoron tidak berlaku untuk alamat IP.",
                                               ada ? url[0] : "")
                + (url.Count > 1 ? Environment.NewLine + Lang.T("Alamat lain: {0}", string.Join(", ", url.Skip(1))) : "");
        }

        /// <summary>
        /// Setelan yang sama dengan sakelar di Pengaturan, tapi langsung berlaku:
        /// alamat Listen hanya dibaca web server saat menyala.
        /// </summary>
        async void SwJaringan_Ubah(object sender, RoutedEventArgs e)
        {
            var mau = SwJaringan.IsChecked == true;
            // GambarJaringan menyamakan sakelar dengan setelan, dan itu juga
            // mengangkat event ini. Bukan Click: pembaca layar tidak memicunya.
            if (mau == _e.Settings.AksesJaringan || _mengubahJaringan) return;

            // Diambil sekarang: pindah tab di tengah jalan melepas halaman ini.
            var main = Window.GetWindow(this) as MainWindow;
            _mengubahJaringan = true;
            try
            {
                _e.Settings.AksesJaringan = mau;
                _e.Settings.Save();
                GambarJaringan();
                _e.Apply();
                if (_e.Services.WebState == ServiceState.Jalan)
                {
                    await _e.StopWebAsync();
                    await _e.StartWebAsync();
                }
            }
            finally { _mengubahJaringan = false; }
            if (main != null) main.RefreshStatus();
            RefreshState();
        }

        void BtnAlamatJaringan_Click(object sender, RoutedEventArgs e)
        {
            if (_alamat.Count == 0) return;
            try { Clipboard.SetText(TxtAlamatJaringan.Text); }
            catch (Exception ex) { AppState.Warn(Lang.T("Gagal menyalin: {0}", ex.Message)); return; }
            // Centang sebentar, bukan kotak pesan yang harus ditutup.
            IkonSalinJaringan.Text = "\uE73E";
            if (_tandaSalin == null)
            {
                _tandaSalin = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1.5) };
                _tandaSalin.Tick += (s, ev) => { _tandaSalin.Stop(); IkonSalinJaringan.Text = "\uE8C8"; };
            }
            _tandaSalin.Stop();
            _tandaSalin.Start();
        }

        int _nomorPeringatan;

        /// <summary>
        /// Panel peringatan kuning.
        ///
        /// Bagian yang lambat - memeriksa port, yang menjalankan netstat.exe bila
        /// ada yang terpakai, dan mencari sisa proses - dikerjakan di utas latar.
        /// Dulu semuanya di utas layar, pada SETIAP perubahan status layanan, dan
        /// jendela membeku sesaat tiap kali lampu berganti warna.
        ///
        /// Hanya hasil permintaan TERAKHIR yang digambar. Menyalakan layanan
        /// memicu beberapa perubahan status beruntun; tanpa nomor ini jawaban
        /// yang lebih lama bisa tiba belakangan dan menimpa yang benar.
        /// </summary>
        async void ShowConflicts()
        {
            var nomor = ++_nomorPeringatan;
            var aktif = _e.Active;
            // Port hanya diperiksa untuk layanan yang BELUM jalan. Yang sudah
            // jalan memegang portnya sendiri - dulu MySQL yang jalan selagi web
            // server belum menghasilkan keluhan "port 3306 dipakai mysqld" tentang
            // mysqld milik Phoron sendiri.
            bool periksaWeb = _e.Services.WebState != ServiceState.Jalan;
            bool periksaDb = _e.Services.DbState != ServiceState.Jalan;
            List<string> bentrok;
            List<PortCheck.Usage> sisa;
            List<Masalah> masalah;
            try
            {
                var latar = await System.Threading.Tasks.Task.Run(() => new
                {
                    Bentrok = aktif == null ? new List<string>()
                        : PortCheck.Conflicts(aktif, false, periksaWeb, periksaDb)
                                   .Select(u => u.Describe()).ToList(),
                    Sisa = _e.SisaProses(),
                    Masalah = LaporanMasalah.BelumDilihat(),
                });
                bentrok = latar.Bentrok;
                sisa = latar.Sisa;
                masalah = latar.Masalah;
            }
            catch { bentrok = new List<string>(); sisa = new List<PortCheck.Usage>(); masalah = new List<Masalah>(); }
            if (nomor != _nomorPeringatan) return;   // sudah ada permintaan yang lebih baru

            var pesan = new List<string>();
            // Tanpa PHP, membuat profil sendiri hanya menghasilkan profil kosong:
            // yang pertama dibuat daemon begitu PHP-nya ada.
            if (aktif == null)
                pesan.Add(_e.Of(BinKind.Php).Any()
                    ? Lang.T("Belum ada profil. Buat satu di halaman Profil.")
                    : Lang.T("Belum ada PHP di komputer ini. Pasang lewat halaman Versi - profilnya dibuat sendiri, dan Apache serta MySQL yang dipasang sesudahnya langsung dipakai."));
            else pesan.AddRange(bentrok);

            // Galat, jendela macet, atau kematian mendadak sejak terakhir kali.
            // Cukup yang terbaru: satu kerusakan sering menghasilkan beberapa
            // catatan beruntun, dan yang lama tetap ada di halaman Log.
            string barisMasalah = null;
            if (masalah.Count > 0) pesan.Add(barisMasalah = LaporanMasalah.Kalimat(masalah[0]));

            // Konfigurasi sudah berubah di cakram, tapi server yang sedang jalan
            // masih memakai yang lama. Dulu tidak ada tanda apa pun: sakelar
            // Virtual Host, folder proyek, situs baru - semuanya "tersimpan",
            // dan Apache tetap melayani keadaan sebelumnya. Situs yang baru saja
            // diumumkan siap di toko.test dijawab vhost bawaan.
            // Selama sakelar jaringan sedang menyalakannya ulang, tidak ada yang
            // perlu diminta: catatannya hanya berkedip lalu hilang.
            bool restartWeb = _e.PerluRestartWeb && !_mengubahJaringan, restartDb = _e.PerluRestartDb;
            string barisRestart = null, barisHosts = null, barisPembaruan = null, barisSisa = null;
            var barisAdmin = new List<string>();
            if (restartWeb || restartDb)
                pesan.Add(barisRestart = Lang.T(restartWeb && restartDb
                    ? "Konfigurasi web server dan MySQL sudah berubah, tapi keduanya masih memakai yang lama. Nyalakan ulang supaya perubahannya berlaku."
                    : restartWeb
                        ? "Konfigurasi web server sudah berubah, tapi yang sedang jalan masih memakai yang lama. Nyalakan ulang supaya perubahannya berlaku."
                        : "Konfigurasi MySQL sudah berubah, tapi yang sedang jalan masih memakai yang lama. Nyalakan ulang supaya perubahannya berlaku."));
            // Sebagian pesan di panel ini bisa ditindak tanpa hak apa pun, sebagian
            // lagi memang mentok tanpa Administrator. Hanya yang kedua yang boleh
            // memunculkan tombol naik hak akses.
            bool perluAdmin = false;
            string barisSsl = null;
            if (!SslTool.Exists)
                pesan.Add(barisSsl = Lang.T("HTTPS belum aktif: sertifikat belum ada, jadi port {0} tidak dibuka. Pakai http:// (bukan https://), atau tekan \"Buat sertifikat SSL\" di bawah.",
                          _e.Active != null ? _e.Active.HttpsPort.ToString() : "443"));
            else if (!SslTool.IsTrusted)
            {
                // Sertifikat yang ada tapi belum tepercaya adalah keadaan paling
                // menjebak: https menjawab, lalu browser menuduh situsnya palsu.
                // Pada host ber-HSTS (mis. localhost yang pernah dipasangi header
                // itu), tombol "tambah pengecualian" pun tidak ditawarkan.
                pesan.Add(barisSsl = Lang.T("Sertifikat HTTPS sudah ada tapi belum tepercaya, jadi browser akan memperingatkan - dan pada host ber-HSTS tidak ada tombol pengecualian sama sekali. Tekan \"Percayai sertifikat SSL\" di bawah."));
            }
            // Versi yang dicatat profil tapi tidak ada di komputer ini. Phoron
            // sudah memakai penggantinya, dan itu HARUS terlihat - diam-diam
            // menjalankan versi lain dari yang tertulis di profil adalah cara
            // tercepat membuat orang tidak percaya pada tampilan versinya.
            foreach (var p in _e.Penyesuaian()) pesan.Add(p);

            var baru = _e.Pembaruan;
            if (baru != null && baru.Galat == null && baru.LebihBaru)
                pesan.Add(barisPembaruan = Lang.T("Phoron {0} sudah rilis; yang terpasang {1}.",
                          baru.Versi, AppInfo.Version));
            // Autostart Windows memakai kunci Run, dan Windows SELALU menjalankan
            // entri Run tanpa hak admin. Jadi keadaan ini normal, bukan kerusakan,
            // dan kalimatnya harus mengatakan begitu - lalu menunjukkan bahwa
            // cukup sekali izin, tidak selamanya.
            var belumDaftar = BelumDaftar();
            if (_e.Settings.ManageHosts && !_e.HakAdmin && belumDaftar.Count > 0)
            {
                pesan.Add(barisHosts = Lang.T("Phoron jalan tanpa hak Administrator - itu wajar, Windows selalu begitu untuk aplikasi yang menyala sendiri saat boot. Akibatnya {0} nama situs .test belum terdaftar di berkas hosts. Alamat http://localhost/proyek/ tetap jalan normal. Daftarkan sekali saja, sesudah itu tidak perlu Administrator lagi.",
                          belumDaftar.Count));
                barisAdmin.Add(barisHosts);
                perluAdmin = true;
            }
            // Tidak ada cabang "else" di sini dengan sengaja. Kalau seluruh nama
            // sudah terdaftar, jalan tanpa Administrator TIDAK merugikan apa pun:
            // entri hosts menetap, .test tetap kebuka, localhost tidak pernah
            // terpengaruh. Memasang panel kuning untuk keadaan yang tidak bisa -
            // dan tidak perlu - ditindak cuma melatih orang mengabaikan panelnya.

            // Sisa proses dari salinan Phoron sebelumnya: port terpakai, tapi
            // yang memegangnya justru httpd/mysqld - bukan aplikasi asing.
            // Menyebutkannya tanpa menyediakan tombolnya hanya memaksa orang
            // membuka Task Manager dan menebak PID mana yang boleh dimatikan.
            if (sisa.Count > 0)
                pesan.Add(barisSisa = Lang.T("Proses itu BISA JADI sisa Phoron yang sebelumnya berakhir tanpa sempat membersihkan diri - tapi bisa juga milik Laragon atau XAMPP yang memang sedang Anda pakai. Jalur berkasnya ditampilkan sebelum dihentikan."));

            // Catatan yang sudah ditutup (X) tidak ditampilkan lagi selama masih
            // sama; tombol aksinya ikut tersembunyi bersama catatannya.
            var tampil = CatatanDitutup.Saring("beranda", pesan);
            _peringatanTampil = tampil;
            Func<string, bool> terlihat = b => b != null && tampil.Contains(b);
            TxtPeringatan.Text = string.Join(Environment.NewLine, tampil);
            PanelPeringatan.Visibility = tampil.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            BtnRestartKonfig.Visibility = terlihat(barisRestart) ? Visibility.Visible : Visibility.Collapsed;
            _masalahTampil = terlihat(barisMasalah) ? masalah : new List<Masalah>();
            BtnLaporkan.Visibility = terlihat(barisMasalah) ? Visibility.Visible : Visibility.Collapsed;
            // Kalimatnya menyuruh menekan tombol "di bawah" - jadi tombolnya
            // memang harus ada di sini, bukan hanya di menu "...".
            BtnSslPeringatan.Content = Lang.T(SslTool.Exists ? "Percayai sertifikat SSL" : "Buat sertifikat SSL");
            BtnSslPeringatan.Visibility = terlihat(barisSsl) ? Visibility.Visible : Visibility.Collapsed;
            if (terlihat(barisSsl) && SslTool.Exists) TawarkanHttps();
            BtnAdmin.Visibility = perluAdmin && !_e.HakAdmin && barisAdmin.Any(terlihat)
                ? Visibility.Visible : Visibility.Collapsed;
            BtnDaftarHosts.Visibility = (barisHosts != null ? terlihat(barisHosts) : belumDaftar.Count > 0)
                ? Visibility.Visible : Visibility.Collapsed;
            BtnPembaruan.Visibility = terlihat(barisPembaruan) ? Visibility.Visible : Visibility.Collapsed;
            BtnBebaskan.Visibility = terlihat(barisSisa) ? Visibility.Visible : Visibility.Collapsed;
        }

        List<string> _peringatanTampil = new List<string>();
        List<Masalah> _masalahTampil = new List<Masalah>();

        void BtnTutupPeringatan_Click(object sender, RoutedEventArgs e)
        {
            CatatanDitutup.Tutup("beranda", _peringatanTampil);
            LaporanMasalah.Tandai(_masalahTampil.Select(m => m.Jalur).ToArray());
            PanelPeringatan.Visibility = Visibility.Collapsed;
        }

        void BtnLaporkan_Click(object sender, RoutedEventArgs e)
        {
            var semua = _masalahTampil;
            if (semua.Count == 0) return;
            // Ditutup tanpa menyalin berarti belum dilaporkan: catatannya tetap
            // ada sampai orangnya sendiri yang menekan X.
            if (!LaporanDialog.Buka(Window.GetWindow(this), _e, semua[0])) return;
            LaporanMasalah.Tandai(semua.Select(m => m.Jalur).ToArray());
            RefreshState();
        }

        async void BtnRestartKonfig_Click(object sender, RoutedEventArgs e)
        {
            BtnRestartKonfig.IsEnabled = false;
            try
            {
                // Basis data lebih dulu - alasannya sama dengan tombol serupa di
                // halaman Profil: aplikasi PHP menyambung ke MySQL saat halamannya
                // dibuka.
                if (_e.PerluRestartDb) { await _e.StopDbAsync(); await _e.StartDbAsync(); }
                if (_e.PerluRestartWeb) { await _e.StopWebAsync(); await _e.StartWebAsync(); }
            }
            finally { BtnRestartKonfig.IsEnabled = true; }
            var main = Window.GetWindow(this) as MainWindow;
            if (main != null) main.RefreshStatus();
            RefreshState();
        }

        void BtnPembaruan_Click(object sender, RoutedEventArgs e)
        {
            UpdateDialog.Tawarkan(_e, _e.Pembaruan);
        }

        async void BtnBebaskan_Click(object sender, RoutedEventArgs e)
        {
            var sisa = _e.SisaProses();
            if (sisa.Count == 0) { RefreshState(); return; }
            // Jalur berkasnya ikut ditampilkan. Phoron tidak punya cara
            // membuktikan bahwa proses ini miliknya - ia memindai folder bin
            // Laragon dan XAMPP juga, jadi httpd yang sama persis bisa saja
            // dijalankan Laragon sendiri. Yang bisa diperbuat adalah menyodorkan
            // keterangan secukupnya supaya orang memutuskan, bukan mengaku-aku.
            if (!AppState.Ask(Lang.T("Hentikan proses berikut?") + Environment.NewLine + Environment.NewLine
                              + string.Join(Environment.NewLine, sisa.Select(u =>
                                    "  " + Lang.T("{0} (PID {1}) di port {2}", u.ProcessName, u.Pid, u.Port)
                                    + (string.IsNullOrEmpty(u.Jalur)
                                       ? "" : Environment.NewLine + "      " + u.Jalur)))
                              + Environment.NewLine + Environment.NewLine
                              + Lang.T("Periksa jalurnya dulu: kalau ia berada di folder Laragon atau XAMPP, kemungkinan besar itu milik aplikasi lain yang sedang berjalan.")
                              + Environment.NewLine + Environment.NewLine
                              + Lang.T("MySQL diminta berhenti dengan rapi lebih dulu."))) return;

            BtnBebaskan.IsEnabled = false;
            try
            {
                var gagal = await _e.HentikanSisaAsync();
                RefreshState();
                var main = Window.GetWindow(this) as MainWindow;
                if (main != null) main.RefreshStatus();
                if (gagal.Count > 0) AppState.Warn(string.Join(Environment.NewLine + Environment.NewLine, gagal));
                else AppState.Info(Lang.T("Proses yang tertinggal sudah dihentikan; portnya bebas."));
            }
            finally { BtnBebaskan.IsEnabled = true; }
        }

        // RefreshState ikut setiap perubahan status layanan, sedangkan
        // BelumTerdaftar() memindai folder proyek SELURUH profil - puluhan
        // pembacaan direktori. Jawabannya hampir tidak pernah berubah, jadi
        // dihitung sekali per halaman dan hanya dibatalkan setelah pendaftaran.
        List<string> _belumDaftar;

        List<string> BelumDaftar()
        {
            if (_belumDaftar != null) return _belumDaftar;
            if (!_e.Settings.ManageHosts || _e.HakAdmin)
                return _belumDaftar = new List<string>();
            try { _belumDaftar = HostsTool.BelumTerdaftar(); }
            catch { _belumDaftar = new List<string>(); }
            return _belumDaftar;
        }

        void BtnDaftarHosts_Click(object sender, RoutedEventArgs e)
        {
            DaftarHosts.Jalankan(Window.GetWindow(this));
            _belumDaftar = null;   // hasilnya berubah; hitung ulang sekali
            RefreshState();        // peringatan dan tombolnya hilang kalau sudah beres
        }

        void BtnAdmin_Click(object sender, RoutedEventArgs e)
        {
            Program.RestartAsAdmin(Lang.T("Menyunting berkas hosts hanya bisa dilakukan dengan hak Administrator."));
        }

        // ------------------------------------------------------------------ Aksi

        void CmbProfil_Changed(object sender, SelectionChangedEventArgs e)
        {
            if (_loading) return;
            BtnSwitchRun.Appearance = Wpf.Ui.Controls.ControlAppearance.Primary;
            SegarkanTombolGanti();
        }

        /// <summary>
        /// Tombol ganti profil hanya muncul bila kotaknya menunjuk profil lain.
        /// Selebihnya keduanya cuma menambah dua tombol yang tidak berbuat apa-apa.
        /// </summary>
        void SegarkanTombolGanti()
        {
            // Dibandingkan lewat nama berkas, bukan rujukan objek: objek profil
            // bukan identitasnya.
            var pilih = CmbProfil.SelectedItem as Profile;
            var beda = pilih != null && (_e.Active == null
                       || !string.Equals(pilih.FileName, _e.Active.FileName, StringComparison.OrdinalIgnoreCase));
            BtnSwitchRun.Visibility = BtnSwitch.Visibility = beda ? Visibility.Visible : Visibility.Collapsed;
        }

        // ------------------------------------------------------ Baris PHP

        void SegarkanRingkas()
        {
            var r = RingkasanLayanan.Hitung(_e);
            DotRingkas.Fill = WarnaLayanan.Titik(r.Keadaan);
            TxtRingkas.Text = r.Judul;
            TxtRingkasRinci.Text = r.Rincian;
            BtnDayaBeranda.Content = Lang.T(r.AdaYangHidup ? "Hentikan" : "Nyalakan");
            BtnDayaBeranda.Appearance = r.AdaYangHidup
                ? Wpf.Ui.Controls.ControlAppearance.Secondary
                : Wpf.Ui.Controls.ControlAppearance.Primary;
            BtnDayaBeranda.IsEnabled = !r.Sibuk && _e.Active != null;
            SegarkanTombolGanti();
        }

        async void BtnDayaBeranda_Click(object sender, RoutedEventArgs e)
        {
            BtnDayaBeranda.IsEnabled = false;
            try
            {
                var main = Window.GetWindow(this) as MainWindow;
                if (main != null) await main.TogglePower();
            }
            finally { SegarkanRingkas(); }
        }

        ContextMenu MenuPintasan { get { return TryFindResource("MenuPintasan") as ContextMenu; } }

        /// <summary>Butir sertifikat di menu pintasan; teksnya mengikuti keadaan sertifikat.</summary>
        MenuItem ItemSsl()
        {
            var menu = MenuPintasan;
            return menu == null ? null
                : menu.Items.OfType<MenuItem>().FirstOrDefault(m => "ssl".Equals(m.Tag));
        }

        void BtnPintasan_Click(object sender, RoutedEventArgs e)
        {
            var menu = MenuPintasan;
            if (menu == null) return;
            menu.PlacementTarget = BtnPintasan;
            menu.Placement = System.Windows.Controls.Primitives.PlacementMode.Bottom;
            menu.IsOpen = true;
        }

        /// <summary>Nama kerangka dari package.json sebagaimana dikenal orang.</summary>
        static string NamaKerangka(string k)
        {
            switch ((k ?? "").ToLowerInvariant())
            {
                case "next": return "Next.js";
                case "nuxt": return "Nuxt";
                case "vite": return "Vite";
                case "astro": return "Astro";
                case "remix": return "Remix";
                case "sveltekit": return "SvelteKit";
                case "gatsby": return "Gatsby";
                case "express": return "Express";
                case "nest": case "nestjs": return "NestJS";
                default: return k;
            }
        }

        // ---------------------------------------------------- Proyek Node

        int _nodeTertunda;
        readonly Dictionary<string, string> _kerangka = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        void LepasNode()
        {
            _e.Node.Output -= OnNode;
            _e.Node.StateChanged -= OnNodeState;
            _e.Node.UrlFound -= OnNode;
            AppState.Changed -= OnProfilBerubah;
        }

        void OnNode(string folder, string baris) { MintaIsiNode(); }
        void OnNodeState(string folder, bool jalan) { MintaIsiNode(); }

        /// <summary>
        /// Peristiwa Node datang dari utas pembaca keluaran, dan server
        /// pengembangan mencetak puluhan baris sekaligus. Seperti panel
        /// Aktivitas: permintaan yang datang selagi satu penggambaran masih
        /// mengantre ikut menumpang padanya, pada prioritas Background.
        /// </summary>
        void MintaIsiNode()
        {
            if (System.Threading.Interlocked.Exchange(ref _nodeTertunda, 1) == 1) return;
            Dispatcher.BeginInvoke(DispatcherPriority.Background, new Action(() =>
            {
                System.Threading.Interlocked.Exchange(ref _nodeTertunda, 0);
                if (IsLoaded) IsiNode();
            }));
        }

        void IsiNode()
        {
            var daftar = _e.NodeAppsList ?? new List<NodeApp>();
            int jalan = daftar.Count(a => _e.Node.IsRunning(a.Path));
            TxtJumlahNode.Text = daftar.Count == 0 ? "" : Lang.T("{0} jalan · {1} proyek", jalan, daftar.Count);
            TxtNodeKosong.Visibility = daftar.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            DaftarNode.Children.Clear();
            // Paling sering dijalankan lebih dulu. Bukan "yang sedang jalan dulu":
            // dengan aturan itu kartu melompat ke bawah begitu dihentikan.
            foreach (var a in NodePemakaian.Urutkan(daftar))
                DaftarNode.Children.Add(KartuNode(a));
        }

        Border KartuNode(NodeApp a)
        {
            bool jalan = _e.Node.IsRunning(a.Path);
            var url = jalan ? _e.Node.UrlOf(a.Path) : null;
            // Dibaca sekali per proyek per halaman: kartu ini digambar ulang tiap
            // kali server pengembangan mencetak sesuatu, dan package.json di disk
            // tidak perlu dibuka ulang untuk itu.
            string kerangka;
            if (!_kerangka.TryGetValue(a.Path ?? "", out kerangka))
            {
                try { kerangka = NamaKerangka(PackageJson.DetectFramework(a.Path)); } catch { kerangka = null; }
                _kerangka[a.Path ?? ""] = kerangka;
            }

            var isi = new StackPanel();
            var kepala = new Grid();
            kepala.ColumnDefinitions.Add(new ColumnDefinition());
            kepala.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var nama = new StackPanel();
            nama.Children.Add(new TextBlock { Text = a.DisplayName, FontSize = 16, FontWeight = FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis });
            nama.Children.Add(new TextBlock
            {
                Text = (string.IsNullOrEmpty(kerangka) ? "" : kerangka + " · ") + a.Manager + " run " + a.Script,
                FontSize = 12, Opacity = 0.7, TextTrimming = TextTrimming.CharacterEllipsis,
            });
            kepala.Children.Add(nama);
            var status = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(8, 2, 0, 0) };
            // Gagal karena portnya dipakai proses lain: tandai merah dan tawarkan
            // port bebas berikutnya - di sini, bukan di halaman lain.
            var bentrok = jalan ? 0 : _e.Node.PortBentrok(a.Path);
            var tawaran = bentrok > 0 ? _e.PortTawaran(a) : 0;
            var keadaan = jalan ? ServiceState.Jalan : bentrok > 0 ? ServiceState.Gagal : ServiceState.Berhenti;
            status.Children.Add(new System.Windows.Shapes.Ellipse { Width = 10, Height = 10, Fill = WarnaLayanan.Titik(keadaan), VerticalAlignment = VerticalAlignment.Center });
            status.Children.Add(new TextBlock { Text = WarnaLayanan.Teks(keadaan), FontSize = 12, Opacity = 0.85, Margin = new Thickness(6, 0, 0, 0) });
            Grid.SetColumn(status, 1);
            kepala.Children.Add(status);
            isi.Children.Add(kepala);

            if (!string.IsNullOrEmpty(url))
                isi.Children.Add(new TextBlock { Text = url, FontSize = 15, FontWeight = FontWeights.SemiBold, Margin = new Thickness(0, 8, 0, 0) });

            // Tiga baris terakhir keluarannya - galat saat start terlihat di sini
            // tanpa perlu pindah ke halaman Node.
            var ekor = _e.Node.Riwayat(a.Path).Where(b => !string.IsNullOrWhiteSpace(b)).Reverse().Take(3).Reverse().ToList();
            if (ekor.Count > 0)
            {
                var kotak = new Border
                {
                    Background = new SolidColorBrush(Color.FromRgb(0x1E, 0x1E, 0x1E)),
                    CornerRadius = new CornerRadius(6), Padding = new Thickness(10, 8, 10, 8), Margin = new Thickness(0, 10, 0, 0),
                };
                kotak.Child = new TextBlock
                {
                    Text = string.Join(Environment.NewLine, ekor),
                    FontFamily = new FontFamily("Consolas"), FontSize = 11,
                    Foreground = new SolidColorBrush(Color.FromRgb(0xD4, 0xD4, 0xD4)),
                    TextTrimming = TextTrimming.CharacterEllipsis,
                };
                isi.Children.Add(kotak);
            }

            if (bentrok > 0)
                isi.Children.Add(new TextBlock
                {
                    Text = Lang.T("Port {0} sudah dipakai proses lain.", bentrok),
                    Margin = new Thickness(0, 8, 0, 0), TextWrapping = TextWrapping.Wrap,
                });

            var tombol = new WrapPanel { Margin = new Thickness(0, 12, 0, 0) };
            if (tawaran > 0)
            {
                var lain = new Wpf.Ui.Controls.Button
                {
                    Content = Lang.T("Jalankan di port {0}", tawaran),
                    Appearance = Wpf.Ui.Controls.ControlAppearance.Primary, Margin = new Thickness(0, 0, 8, 0),
                };
                lain.Click += async (s, e) =>
                {
                    if (!_nodeDimulai.Add(a.Path ?? "")) return;
                    lain.IsEnabled = false;
                    try
                    {
                        var err = await _e.JalankanNodeAsync(a, tawaran);
                        if (err != null) AppState.Warn(err);
                    }
                    finally { _nodeDimulai.Remove(a.Path ?? ""); }
                    IsiNode();
                };
                tombol.Children.Add(lain);
            }
            if (!string.IsNullOrEmpty(url))
            {
                var buka = new Wpf.Ui.Controls.Button { Content = Lang.T("Buka"), Appearance = Wpf.Ui.Controls.ControlAppearance.Primary, Margin = new Thickness(0, 0, 8, 0) };
                buka.Click += (s, e) => Shell.Open(url);
                tombol.Children.Add(buka);
            }
            var aksi = new Wpf.Ui.Controls.Button
            {
                Content = Lang.T(jalan ? "Hentikan" : "Jalankan"),
                Appearance = jalan ? Wpf.Ui.Controls.ControlAppearance.Secondary : Wpf.Ui.Controls.ControlAppearance.Primary,
                Margin = new Thickness(0, 0, 8, 0),
            };
            aksi.Click += (s, e) => JalankanAtauHentikan(a, aksi);
            tombol.Children.Add(aksi);
            var folder = new Wpf.Ui.Controls.Button { Content = Lang.T("Folder") };
            folder.Click += (s, e) => Shell.Open(a.Path);
            tombol.Children.Add(folder);
            isi.Children.Add(tombol);

            return new Border
            {
                Background = (Brush)FindResource("ControlFillColorDefaultBrush"),
                CornerRadius = new CornerRadius(8), Padding = new Thickness(14), Margin = new Thickness(0, 0, 12, 12),
                ToolTip = a.Path, Child = isi,
            };
        }

        /// <summary>Proyek yang perintah jalankannya masih menunggu daemon (cegah klik ganda).</summary>
        readonly HashSet<string> _nodeDimulai = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        async void JalankanAtauHentikan(NodeApp a, UIElement tombol)
        {
            if (_e.Node.IsRunning(a.Path)) { _e.Node.Stop(a.Path); IsiNode(); return; }
            // Sama dengan halaman Node: tanpa node_modules perintahnya hampir pasti gagal.
            if (!PackageJson.HasNodeModules(a.Path)
                && !AppState.Ask(Lang.T("Folder node_modules belum ada di proyek ini, jadi perintahnya kemungkinan besar gagal.")
                                 + "\n\n" + Lang.T("Jalankan juga?"))) return;
            // Ditunggu tanpa memblokir layar: perintahnya bisa mengantre di
            // belakang aksi lain di daemon (lihat Engine.JalankanNodeAsync).
            if (!_nodeDimulai.Add(a.Path ?? "")) return;
            if (tombol != null) tombol.IsEnabled = false;
            try
            {
                var err = await _e.JalankanNodeAsync(a);
                if (err != null) AppState.Warn(err);
            }
            finally { _nodeDimulai.Remove(a.Path ?? ""); }
            IsiNode();
        }

        void BtnKelolaNode_Click(object sender, RoutedEventArgs e)
        {
            var main = Window.GetWindow(this) as MainWindow;
            if (main != null) main.GoTo("node");
        }

        // ------------------------------------------------- Situs terakhir

        void IsiSitusTerakhir()
        {
            PanelSitusTerakhir.Children.Clear();
            var situs = _e.SitusTerakhirDaftar(5);
            foreach (var st in situs)
            {
                var site = st;
                var b = new Wpf.Ui.Controls.Button { Content = site.Folder, Margin = new Thickness(0, 0, 8, 8), ToolTip = _e.SiteUrl(site) };
                b.Click += (s, e) => { _e.BukaSitus(site); IsiSitusTerakhir(); };
                PanelSitusTerakhir.Children.Add(b);
            }
            if (situs.Count == 0)
                PanelSitusTerakhir.Children.Add(new TextBlock
                {
                    Text = Lang.T("Situs yang kamu buka dari Phoron akan muncul di sini."),
                    Opacity = 0.7, Margin = new Thickness(0, 0, 12, 8), VerticalAlignment = VerticalAlignment.Center,
                });
            var semua = new Wpf.Ui.Controls.Button { Content = Lang.T("Semua situs"), Appearance = Wpf.Ui.Controls.ControlAppearance.Transparent, Margin = new Thickness(0, 0, 0, 8) };
            semua.Click += (s, e) => { var main = Window.GetWindow(this) as MainWindow; if (main != null) main.GoTo("situs"); };
            PanelSitusTerakhir.Children.Add(semua);
        }

        void BtnSwitch_Click(object sender, RoutedEventArgs e) { Pindah(false); }

        void BtnSwitchRun_Click(object sender, RoutedEventArgs e) { Pindah(true); }

        /// <summary>
        /// Pindah ke profil terpilih. Dengan <paramref name="lalimJalankan"/>,
        /// layanan ikut dinyalakan setelahnya - tanpa itu SwitchAsync hanya
        /// mengembalikan keadaan seperti semula (yang tadinya mati tetap mati).
        /// </summary>
        async void Pindah(bool lalimJalankan)
        {
            var p = CmbProfil.SelectedItem as Profile;
            if (p == null) return;
            BtnSwitch.IsEnabled = BtnSwitchRun.IsEnabled = false;
            try
            {
                var warnings = await _e.SwitchAsync(p);
                AppState.RaiseChanged();
                var main = Window.GetWindow(this) as MainWindow;

                if (lalimJalankan)
                {
                    // Peringatan ditampilkan SETELAH layanan dicoba dinyalakan:
                    // kotak pesan modal di tengah proses akan menahan start
                    // sampai pengguna menekan OK.
                    await _e.StartAllAsync();
                }

                // Profil lain bisa menunjuk folder proyek yang lain pula, jadi
                // daftar nama yang belum terdaftar ikut berubah.
                _belumDaftar = null;
                RefreshState();
                if (main != null) main.RefreshStatus();
            }
            finally { BtnSwitch.IsEnabled = BtnSwitchRun.IsEnabled = true; }
        }

        void BtnWww_Click(object sender, RoutedEventArgs e)
        {
            Shell.Open(SiteScanner.DocumentRoot(_e.Active));
        }

        void BtnLocalhost_Click(object sender, RoutedEventArgs e) { Shell.Open(_e.RootUrl()); }

        /// <summary>
        /// Beranda Phoron ada di /phoron, bukan di akar. Akar itu milik folder
        /// proyek pengguna - kalau folder itu sudah punya index.php sendiri,
        /// halaman itulah yang muncul di localhost, dan memang seharusnya begitu.
        /// </summary>
        void BtnBeranda_Click(object sender, RoutedEventArgs e)
        {
            Shell.Open(_e.RootUrl().TrimEnd('/') + Beranda.Alias + "/");
        }

        void BtnEtc_Click(object sender, RoutedEventArgs e) { Shell.Open(Paths.Etc); }

        void BtnTerminal_Click(object sender, RoutedEventArgs e)
        {
            Shell.OpenTerminal(_e.Settings.Terminal, SiteScanner.DocumentRoot(_e.Active), _e.ToolEnv());
        }

        /// <summary>
        /// Menulis phpinfo.php ke akar www lalu membukanya. Cara tercepat
        /// memastikan versi yang benar-benar dilayani Apache sama dengan yang
        /// tertulis di profil - bukan sekadar yang dikira Phoron.
        /// </summary>
        void BtnPhpInfo_Click(object sender, RoutedEventArgs e)
        {
            try
            {
                var file = Path.Combine(SiteScanner.DocumentRoot(_e.Active), "phoron-phpinfo.php");
                File.WriteAllText(file, "<?php phpinfo();", new UTF8Encoding(false));
                Shell.Open(_e.RootUrl() + "phoron-phpinfo.php");
            }
            catch (Exception ex) { AppState.Warn(Lang.T("Gagal membuat phpinfo: {0}", ex.Message)); }
        }

        void BtnTest_Click(object sender, RoutedEventArgs e)
        {
            var apache = _e.Apache;
            if (apache == null) { AppState.Warn(Lang.T("Profil ini belum menunjuk Apache.")); return; }
            _e.Apply();
            var httpd = Path.Combine(apache.Path, "bin", "httpd.exe");
            var conf = Path.Combine(Paths.EtcApache, "httpd.conf");
            var res = Shell.Run(httpd, "-f \"" + conf + "\" -d \"" + apache.Path + "\" -t",
                                apache.Path, 30000, PhpLokal.EnvFor(_e.Php, PhpLokal.FolderPhpIni(_e.Php, _e.Settings.PhpIniKeFolderPhp)));
            AppState.Info(string.IsNullOrWhiteSpace(res.All) ? Lang.T("Konfigurasi OK.") : res.All,
                          Lang.T(res.Ok ? "Konfigurasi OK" : "Konfigurasi bermasalah"));
        }

        void BtnSsl_Click(object sender, RoutedEventArgs e)
        {
            // Yang dipercayai adalah CA-nya, jadi membuat ulang sertifikat situs
            // tidak membatalkan kepercayaan itu - CA yang sama dipakai lagi.
            if (SslTool.Exists && !SslTool.IsTrusted) { PercayaiSertifikat(true); return; }
            if (SslTool.Exists
                && !AppState.Ask(Lang.T("Sertifikat sudah ada dan CA-nya sudah tepercaya. Buat ulang sertifikat situs? CA yang sama dipakai lagi, jadi tidak perlu dipercayai ulang.")))
                return;

            // Lewat Engine: sertifikatnya dibuat daemon.
            var h = _e.BuatSertifikat();
            if (!h.Ok) { AppState.Warn(h.Galat); return; }
            _e.Apply();
            RefreshState();
            if (!SslTool.IsTrusted) PercayaiSertifikat(true);
        }

        // Statis: halaman dibuat ulang tiap pindah tab, sedangkan kotak tanya dan
        // dialog Windows-nya tetap terbuka. Hanya disentuh utas layar.
        static bool _sedangPercayai;

        /// <summary>
        /// Tawaran satu kali per CA, begitu sertifikatnya ada: pemasang baru tidak
        /// perlu menemukan sendiri tombolnya. Ditolak = tidak ditanya lagi; catatan
        /// kuning dan tombolnya tetap ada.
        /// </summary>
        void TawarkanHttps()
        {
            var jendela = Window.GetWindow(this);
            if (_sedangPercayai || jendela == null || !jendela.IsVisible
                || jendela.WindowState == WindowState.Minimized) return;
            var sidik = SslTool.SidikCa();
            if (sidik == null || CatatanDitutup.Saring("tawaran-https", new[] { sidik }).Count == 0) return;
            // Dicatat sebelum bertanya: Phoron yang ditutup selagi kotaknya
            // terbuka tidak bertanya lagi.
            CatatanDitutup.Tutup("tawaran-https", new[] { sidik });
            _sedangPercayai = true;
            bool mau;
            try
            {
                mau = AppState.Ask(Lang.T("Aktifkan HTTPS tanpa peringatan browser?\n\nPhoron membuat sertifikat untuk situs lokal Anda. Supaya browser mempercayainya, Windows akan menampilkan satu pertanyaan keamanan - pilih Yes. Sertifikat ini hanya berlaku untuk localhost dan situs lokal Phoron.\n\nTidak wajib: alamat http:// tetap jalan, dan ini bisa dilakukan kapan saja dari Beranda."));
            }
            finally { _sedangPercayai = false; }
            if (mau) PercayaiSertifikat(false);
        }

        /// <param name="tanya">
        /// Tanyakan dulu bila Windows tidak akan bertanya sendiri, yaitu saat
        /// berjalan sebagai Administrator.
        /// </param>
        async void PercayaiSertifikat(bool tanya)
        {
            if (_sedangPercayai) return;
            _sedangPercayai = true;
            try
            {
                if (_e.HakAdmin)
                {
                    // Untuk seluruh komputer, lewat daemon; tanpa dialog Windows.
                    if (tanya && !AppState.Ask(Lang.T("Pasang CA Phoron ke Trusted Root Windows supaya browser tidak memberi peringatan?"))) return;
                    var h = _e.PercayaiSertifikat();
                    if (!h.Ok) { AppState.Warn(h.Galat); return; }
                }
                else
                {
                    // Di utas latar: dialog Windows bisa terbuka lama, dan utas
                    // layar yang menunggunya dicatat sebagai jendela macet.
                    if (!await System.Threading.Tasks.Task.Run(() => SslTool.PercayaiUntukPengguna())) return;
                }
            }
            catch (System.Security.Cryptography.CryptographicException ex)
            {
                AppState.Warn(Lang.T("Sertifikat gagal dipasang: {0}", ex.Message));
                return;
            }
            finally { _sedangPercayai = false; }

            RefreshState();
            // Firefox punya daftar sertifikat sendiri dan tidak selalu ikut
            // Windows, jadi "sudah terpasang" saja bukan jawaban lengkap bagi
            // pengguna Firefox - dan diam soal ini membuat orang mengira
            // pemasangannya gagal.
            AppState.Info(Lang.T("CA Phoron terpasang di Trusted Root Windows. Tutup dan buka ulang browser.\n\nChrome dan Edge langsung ikut. Firefox memakai daftar sertifikatnya sendiri: buka about:config, setel security.enterprise_roots.enabled jadi true, lalu jalankan ulang Firefox.\n\nKalau sebuah nama (mis. localhost) pernah dipasangi HSTS, Firefox menolak menampilkan tombol pengecualian sampai sertifikatnya benar-benar tepercaya - atau entri HSTS-nya dibuang lewat Riwayat > klik kanan situs > Lupakan Situs Ini."));
        }
    }
}

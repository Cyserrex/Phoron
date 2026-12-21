using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using Phoron.Core;
using Forms = System.Windows.Forms;

namespace Phoron.App.Pages
{
    public partial class ProfilesPage : UserControl
    {
        readonly Engine _e = AppState.Engine;
        Profile _current;
        bool _loading;

        /// <summary>Profil aktif sudah berubah tapi layanan masih memakai yang lama.</summary>
        // Dipisah web dan basis data. Sebelumnya hanya ada SATU tanda, dan
        // tanda itu cuma menyala kalau WEB server jalan - jadi mengubah versi
        // atau port MySQL selagi MySQL menyala tidak memunculkan apa pun, dan
        // server tetap melayani dengan setelan lamanya tanpa ada yang tahu.
        bool _perluRestartWeb;
        bool _perluRestartDb;

        /// <summary>Baris ComboBox versi; entri kosong dipakai untuk "tidak dipakai".</summary>
        class Row
        {
            public BinPackage Pkg;
            /// <summary>
            /// ID versi yang dicatat profil tapi TIDAK ada di komputer ini.
            /// Hanya terisi pada baris pengganti buatan PilihPkg.
            /// </summary>
            public string IdHilang;
            public string Text { get; set; }
            public override string ToString() { return Text; }
        }

        public ProfilesPage()
        {
            InitializeComponent();
            IsiComboVersi();
            IsiDaftar(_e.Active);
            // Dipasang di Loaded supaya berpasangan dengan Unloaded (lihat
            // DatabasePage): halaman yang tak pernah tampil tidak menerima
            // Unloaded, dan langganan dari konstruktor akan bocor.
            Unloaded += (s, ev) => AppState.Changed -= OnProfilBerubah;
            Loaded += (s, ev) =>
            {
                AppState.Changed -= OnProfilBerubah;
                AppState.Changed += OnProfilBerubah;
            };
        }

        void OnProfilBerubah() { Dispatcher.BeginInvoke(new Action(SegarkanVersi)); }

        /// <summary>
        /// Profil atau daftar versi berubah di luar halaman ini, misalnya daemon
        /// mengisi versi yang masih kosong begitu paket pertama sebuah jenis
        /// datang. Objek profilnya sudah dimuat ulang di tempat (Engine.Reload
        /// memakai SalinDari), tapi combo masih menampilkan pilihan lama - dan
        /// Simpan membaca SEMUA combo, jadi suntingan berikutnya menulis pilihan
        /// lama itu dan isian daemon hilang untuk selamanya.
        ///
        /// Hanya daftar dan pilihan versi yang diisi ulang. Kotak teks sengaja
        /// tidak disentuh: isinya baru disimpan saat fokus lepas, jadi menimpanya
        /// di sini membuang ketikan yang belum tersimpan.
        /// </summary>
        void SegarkanVersi()
        {
            if (!IsLoaded || _loading) return;
            // Mengganti ItemsSource mengosongkan pilihan dan menyalakan
            // SelectionChanged -> Simpan; tanpa _loading, Simpan itu menulis
            // "(tidak dipakai)" ke semua versi.
            _loading = true;
            try
            {
                IsiComboVersi();
                if (_current == null || !_e.Profiles.Contains(_current)) return;
                Pilih(CmbWeb, _current.WebServer);
                PilihPkg(CmbPhp, BinKind.Php, _current.PhpId);
                PilihPkg(CmbApache, BinKind.Apache, _current.ApacheId);
                PilihPkg(CmbNginx, BinKind.Nginx, _current.NginxId);
                PilihPkg(CmbMysql, BinKind.MySql, _current.MySqlId);
            }
            finally { _loading = false; }
            AturTampilanWeb();
        }

        void IsiComboVersi()
        {
            CmbPhp.ItemsSource = Rows(BinKind.Php);
            CmbApache.ItemsSource = Rows(BinKind.Apache);
            CmbNginx.ItemsSource = Rows(BinKind.Nginx);
            CmbMysql.ItemsSource = Rows(BinKind.MySql);
        }

        List<Row> Rows(BinKind kind)
        {
            var list = new List<Row> { new Row { Pkg = null, Text = Lang.T("(tidak dipakai)") } };
            list.AddRange(_e.Of(kind).Select(p => new Row { Pkg = p, Text = LabelPaket(p) }));
            return list;
        }

        /// <summary>
        /// Baris untuk sebuah paket versi.
        ///
        /// Nama folder ditaruh di depan karena itulah yang tersimpan di berkas
        /// profil - memudahkan mencocokkan saat menyunting manual. Nomor versi
        /// dan toolset tidak diulang lagi kalau sudah ada di nama folder itu;
        /// mengulangnya membuat tiap baris panjang dan mirip satu sama lain.
        ///
        /// Folder bin asal SELALU ikut ditulis. Dua folder bin bisa memuat nama
        /// folder yang sama persis - lazim terjadi saat bin Phoron dan bin
        /// Laragon dipakai bersama - dan tanpa penanda ini kedua barisnya tidak
        /// bisa dibedakan sama sekali.
        /// </summary>
        static string LabelPaket(BinPackage p)
        {
            var bagian = new List<string> { p.Id };

            var tambahan = new List<string>();
            if (!string.IsNullOrEmpty(p.Compiler)
                && p.Id.IndexOf(p.Compiler, StringComparison.OrdinalIgnoreCase) < 0)
                tambahan.Add(p.Compiler);
            // Arsitektur ditulis bermacam-macam di nama folder: x64, win64,
            // winx64, Win32. Mencari "x64" harfiah membuat httpd-...-win64-...
            // tetap diberi embel-embel "x64" yang mengulang isi namanya sendiri.
            if (!string.IsNullOrEmpty(p.Arch) && !ArsitekturTersirat(p.Id, p.Arch))
                tambahan.Add(p.Arch);
            if (p.Kind == BinKind.Php) tambahan.Add(p.ThreadSafe ? "TS" : "NTS");
            if (tambahan.Count > 0) bagian.Add(string.Join(" · ", tambahan));

            if (!string.IsNullOrEmpty(p.SourceRoot)) bagian.Add(p.SourceRoot);
            return string.Join("   —   ", bagian);
        }

        static bool ArsitekturTersirat(string id, string arch)
        {
            var l = (id ?? "").ToLowerInvariant();
            if (string.Equals(arch, "x64", StringComparison.OrdinalIgnoreCase))
                return l.Contains("x64") || l.Contains("win64") || l.Contains("amd64");
            if (string.Equals(arch, "x86", StringComparison.OrdinalIgnoreCase))
                return l.Contains("x86") || l.Contains("win32");
            return false;
        }

        void IsiDaftar(Profile pilih)
        {
            _loading = true;
            // Penanda profil aktif disetel di sini, tiap kali daftarnya diisi
            // ulang. Profile tidak tahu apa-apa soal Engine, jadi ia tidak bisa
            // menyimpulkannya sendiri - dan daftar ini memang selalu diisi ulang
            // sesudah apa pun yang bisa mengubah profil aktif.
            foreach (var p in _e.Profiles)
                p.Aktif = _e.Active != null
                       && string.Equals(p.FileName, _e.Active.FileName,
                                        StringComparison.OrdinalIgnoreCase);

            Daftar.ItemsSource = null;
            Daftar.ItemsSource = _e.Profiles;
            _loading = false;
            Daftar.SelectedItem = _e.Profiles.FirstOrDefault(p => pilih != null && p.FileName == pilih.FileName)
                                  ?? _e.Profiles.FirstOrDefault();
        }

        void Daftar_Changed(object sender, SelectionChangedEventArgs e)
        {
            if (_loading) return;
            _current = Daftar.SelectedItem as Profile;
            TampilkanProfil(_current);
        }

        void TampilkanProfil(Profile p)
        {
            Editor.IsEnabled = p != null;
            if (p == null) return;
            _loading = true;
            TxtNama.Text = p.Name;
            Pilih(CmbWeb, p.WebServer);
            PilihPkg(CmbPhp, BinKind.Php, p.PhpId);
            PilihPkg(CmbApache, BinKind.Apache, p.ApacheId);
            PilihPkg(CmbNginx, BinKind.Nginx, p.NginxId);
            PilihPkg(CmbMysql, BinKind.MySql, p.MySqlId);
            TxtPortHttp.Text = p.HttpPort.ToString();
            TxtPortHttps.Text = p.HttpsPort.ToString();
            TxtPortMysql.Text = p.MySqlPort.ToString();
            TxtRingkasRoot.Text = RingkasRoot(p);
            TxtSuffix.Text = p.SiteSuffix ?? "test";
            TxtCatatan.Text = p.Notes ?? "";
            _loading = false;
            AturTampilanWeb();
        }

        /// <summary>
        /// Ringkasan folder proyek untuk halaman Profil. Menyebut jumlah DAN
        /// tempat menyuntingnya - ringkasan yang tidak memberi tahu ke mana
        /// harus pergi hanya memindahkan kebingungan, bukan menghilangkannya.
        /// </summary>
        static string RingkasRoot(Profile p)
        {
            var n = p.ProjectRoots.Count;
            var isi = n == 0
                ? Lang.T("Belum diisi - memakai folder www bawaan Phoron.")
                : string.Join(", ", p.ProjectRoots.ToArray());
            return isi + "  " + Lang.T("(diatur di halaman Situs)");
        }

        static void Pilih(ComboBox box, string tag)
        {
            foreach (ComboBoxItem item in box.Items)
                if ((item.Tag ?? "").ToString() == tag) { box.SelectedItem = item; return; }
            box.SelectedIndex = 0;
        }

        /// <summary>
        /// Pilih baris untuk ID versi yang dicatat profil.
        ///
        /// Kalau versinya TIDAK ada di komputer ini, yang dipilih bukan
        /// "(tidak dipakai)" melainkan baris pengganti yang MEMBAWA ID aslinya.
        /// Dulu pilihannya jatuh ke "(tidak dipakai)", dan halaman ini menyimpan
        /// sendiri setiap kali sebuah kotak teks ditinggalkan - jadi profil yang
        /// dibawa dari komputer lain kehilangan versi PHP, Apache, dan MySQL-nya
        /// hanya karena orang mengeklik kotak nama lalu pindah ke kotak lain.
        /// Dibawa pulang ke komputer asalnya, profil itu sudah tidak menyala.
        ///
        /// Sama dengan janji Engine.Pakai: berkas profil TIDAK diubah hanya
        /// karena komputer ini kebetulan tidak punya versi yang sama. Pengguna
        /// tetap bebas memilih versi lain - saat itulah ID-nya berganti.
        ///
        /// Dicocokkan lewat Engine.Find dan JALUR paketnya, bukan teks Id: nama
        /// folder bisa kembar (bin Phoron dan bin Laragon, XAMPP di C:\ dan D:\),
        /// dan dulu memilih salinan kedua diam-diam menjalankan yang pertama.
        /// </summary>
        void PilihPkg(ComboBox box, BinKind jenis, string id)
        {
            var semula = box.ItemsSource as List<Row>;
            if (semula == null) return;

            // Baris pengganti milik profil yang dibuka SEBELUMNYA dibuang dulu.
            var rows = semula.Where(r => r.IdHilang == null).ToList();
            var paket = _e.Find(jenis, id);
            var cocok = paket == null ? null : rows.FirstOrDefault(r => r.Pkg != null
                            && string.Equals(r.Pkg.Path, paket.Path, StringComparison.OrdinalIgnoreCase));
            if (cocok == null && !string.IsNullOrWhiteSpace(id))
            {
                cocok = new Row
                {
                    IdHilang = id,
                    Text = Lang.T("{0} - tidak ada di komputer ini", id),
                };
                rows.Insert(1, cocok);   // tepat di bawah "(tidak dipakai)"
            }
            // Daftar baru, bukan disunting di tempat: ItemsSource berupa List
            // biasa yang tidak memberi kabar perubahan ke ComboBox.
            if (rows.Count != semula.Count || rows.Where((r, i) => !ReferenceEquals(r, semula[i])).Any())
                box.ItemsSource = rows;
            box.SelectedItem = cocok ?? rows[0];
        }

        static string IdDari(ComboBox box)
        {
            var row = box.SelectedItem as Row;
            if (row == null) return "";
            // Nama folder bila unik, jalur lengkap bila kembar - lihat
            // BinPackage.NilaiSimpan.
            if (row.Pkg != null) return row.Pkg.NilaiSimpan;
            return row.IdHilang ?? "";
        }

        void CmbWeb_Changed(object sender, SelectionChangedEventArgs e) { AturTampilanWeb(); Simpan(); }

        /// <summary>Sembunyikan pilihan yang tidak relevan - profil Nginx tidak memakai Apache dan sebaliknya.</summary>
        void AturTampilanWeb()
        {
            var item = CmbWeb.SelectedItem as ComboBoxItem;
            bool nginx = item != null && (item.Tag ?? "").ToString() == "nginx";
            LblNginx.Visibility = CmbNginx.Visibility = nginx ? Visibility.Visible : Visibility.Collapsed;
            LblApache.Visibility = CmbApache.Visibility = nginx ? Visibility.Collapsed : Visibility.Visible;
        }

        // ------------------------------------------------------------------ Aksi

        /// <summary>
        /// Pindahkan isi layar ke profil. TIDAK memunculkan dialog: fungsi ini
        /// berjalan setiap kali kendali berubah, dan dialog di tengah ketikan
        /// jauh lebih mengganggu daripada tombol simpan yang tadinya ada.
        /// Keberatan dikembalikan sebagai teks untuk ditempel di layar.
        /// Kolom yang nilainya tidak masuk akal TIDAK ditulis - nilai lamanya
        /// dipertahankan, bukan ditimpa dengan sesuatu yang rusak.
        /// </summary>
        List<string> Kumpulkan(Profile p)
        {
            var masalah = new List<string>();

            if (string.IsNullOrWhiteSpace(TxtNama.Text)) masalah.Add(Lang.T("Nama profil belum diisi."));
            else p.Name = TxtNama.Text.Trim();

            var httpLama = p.HttpPort;
            var httpsLama = p.HttpsPort;
            p.HttpPort = Port(TxtPortHttp.Text, p.HttpPort, "HTTP", masalah);
            p.HttpsPort = Port(TxtPortHttps.Text, p.HttpsPort, "HTTPS", masalah);
            p.MySqlPort = Port(TxtPortMysql.Text, p.MySqlPort, "MySQL", masalah);

            // Port HTTP dan HTTPS yang sama menghasilkan dua baris "Listen N", dan
            // Apache menolak start dengan keluhan tentang pendengar ganda yang
            // tidak menyebut profil sama sekali. KEDUANYA dikembalikan: kalau
            // hanya HTTPS, bentroknya tetap ada saat yang diubah justru HTTP.
            if (p.HttpPort == p.HttpsPort)
            {
                masalah.Add(Lang.T("Port HTTP dan HTTPS tidak boleh sama ({0}), jadi keduanya tetap {1} dan {2}.",
                                   p.HttpPort, httpLama, httpsLama));
                p.HttpPort = httpLama;
                p.HttpsPort = httpsLama;
            }

            var item = CmbWeb.SelectedItem as ComboBoxItem;
            p.WebServer = item != null ? (item.Tag ?? "apache").ToString() : "apache";
            p.PhpId = IdDari(CmbPhp);
            p.ApacheId = IdDari(CmbApache);
            p.NginxId = IdDari(CmbNginx);
            p.MySqlId = IdDari(CmbMysql);
            p.SiteSuffix = string.IsNullOrWhiteSpace(TxtSuffix.Text) ? "test" : TxtSuffix.Text.Trim();
            p.Notes = TxtCatatan.Text;

            var hilang = p.ProjectRoots.Where(r => !System.IO.Directory.Exists(r)).ToList();
            if (hilang.Count > 0)
                masalah.Add(Lang.T("Folder ini belum ada: {0}", string.Join(", ", hilang)));

            var php = _e.Find(BinKind.Php, p.PhpId);
            var apache = _e.Find(BinKind.Apache, p.ApacheId);
            if (p.WebServer == "apache" && php != null && apache != null)
            {
                // Arsitektur lebih dulu, dan nadanya lebih keras: mod_php DIMUAT
                // KE DALAM httpd.exe, jadi beda arsitektur TIDAK PERNAH jalan -
                // bukan "biasanya gagal". Lazim terjadi begitu XAMPP (x86) dan
                // Laragon (x64) dipakai berdampingan, misalnya PHP 5 dari XAMPP
                // dipasangkan dengan Apache milik Laragon.
                if (!ProfileStore.ArsitekturSepadan(php.Arch, apache.Arch))
                    masalah.Add(Lang.T("PHP {0} berarsitektur {1} sedangkan Apache {2} berarsitektur {3}. Kombinasi ini TIDAK AKAN pernah jalan - Apache memuat modul PHP ke dalam dirinya sendiri, jadi keduanya harus sama. Tekan \"Sarankan otomatis\".",
                                       php.Version, php.Arch, apache.Version, apache.Arch));
                else if (!string.IsNullOrEmpty(php.Compiler) && !string.IsNullOrEmpty(apache.Compiler)
                    && !string.Equals(php.Compiler, apache.Compiler, StringComparison.OrdinalIgnoreCase))
                    // Bukan penghalang - ada kombinasi yang tetap jalan - tapi ini
                    // penyebab paling umum Apache mati seketika tanpa pesan.
                    masalah.Add(Lang.T("PHP dibangun dengan {0} sedangkan Apache dengan {1}. Kombinasi beda toolset biasanya membuat Apache gagal start.",
                                       php.Compiler, apache.Compiler));
            }

            // Runtime Visual C++ tidak ikut dalam arsip PHP maupun Apache. Kalau
            // belum terpasang, Apache gagal start dengan pesan yang menunjuk
            // berkas PHP - jadi disebut di sini, sebelum orang mencoba lalu
            // menghabiskan waktu mencurigai versi PHP-nya.
            foreach (var m in RuntimeVc.PeriksaSemua(php, apache)) masalah.Add(m);
            return masalah;
        }

        static int Port(string teks, int lama, string nama, List<string> masalah)
        {
            int n;
            if (int.TryParse((teks ?? "").Trim(), out n) && n >= 1 && n <= 65535) return n;
            masalah.Add(Lang.T("Port {0} tidak masuk akal, jadi tetap {1}.", nama, lama));
            return lama;
        }

        /// <summary>
        /// Mengisikan Apache dan MySQL yang cocok untuk PHP yang sedang dipilih.
        ///
        /// Pertanyaan yang dijawab tombol ini: "versi mana yang cocok dengan
        /// mana". Jawabannya tidak sepele begitu ada lebih dari satu pengelola -
        /// PHP 5 dari XAMPP (x86) berdampingan dengan Apache milik Laragon (x64),
        /// dan pilihan yang salah membuat Apache mati seketika tanpa pesan.
        /// </summary>
        void BtnSaran_Click(object sender, RoutedEventArgs e)
        {
            if (_current == null) return;
            var phpRow = CmbPhp.SelectedItem as Row;
            var php = phpRow != null ? phpRow.Pkg : null;
            if (php == null)
            {
                AppState.Warn(Lang.T("Pilih dulu versi PHP-nya; sisanya disesuaikan dengan itu."));
                return;
            }

            var apache = ProfileStore.PickApache(php, _e.Of(BinKind.Apache));
            var mysql = ProfileStore.PickMySql(_e.Of(BinKind.MySql));

            var rincian = new List<string>();
            if (apache != null)
            {
                PilihPkg(CmbApache, BinKind.Apache, apache.NilaiSimpan);
                rincian.Add(Lang.T("Apache {0} ({1}) dari {2}", apache.Version,
                            apache.Arch + (apache.Compiler.Length > 0 ? " " + apache.Compiler : ""), apache.SourceRoot));
            }
            else rincian.Add(Lang.T("Tidak ada Apache yang cocok dengan PHP {0} di komputer ini.", php.Arch));

            if (mysql != null)
            {
                PilihPkg(CmbMysql, BinKind.MySql, mysql.NilaiSimpan);
                rincian.Add(Lang.T("MySQL {0} dari {1}", mysql.Version, mysql.SourceRoot));
            }

            Simpan();
            AppState.Info(Lang.T("Disesuaikan dengan PHP {0} ({1}) dari {2}:", php.Version, php.Arch, php.SourceRoot)
                          + Environment.NewLine + Environment.NewLine
                          + string.Join(Environment.NewLine, rincian.ToArray()));
        }

        void Kendali_Ubah(object sender, SelectionChangedEventArgs e) { Simpan(); }

        void Teks_Lepas(object sender, RoutedEventArgs e) { Simpan(); }

        /// <summary>
        /// Tulis profil ke berkasnya. Dipanggil sendiri setiap kali ada
        /// perubahan; tidak ada tombol simpan lagi.
        /// </summary>
        Profile Simpan()
        {
            if (_loading || _current == null) return null;

            var masalah = Kumpulkan(_current);
            ProfileStore.Save(_current);

            // _e.Reload() sengaja TIDAK dipanggil: ia membaca ulang seluruh
            // profil dari disk dan mengganti objeknya dengan yang baru, sehingga
            // _current jadi menunjuk objek yatim dan suntingan berikutnya masuk
            // ke tempat yang salah. Nama di daftar cukup digambar ulang.
            Daftar.Items.Refresh();
            AppState.RaiseChanged();

            // Berkas profil sudah berubah. Berkas konfigurasi yang DIBANGKITKAN
            // darinya - httpd.conf, my.ini, php.ini - harus ikut berubah sekarang,
            // bukan menunggu ada hal lain yang kebetulan memanggil Apply.
            //
            // Tanpa ini, etc\mysql\my.ini bisa tertinggal berhari-hari di
            // belakang profilnya. Di mesin penulis my.ini bertanggal enam hari
            // lebih tua daripada profilnya, dan basedir di dalamnya masih
            // menunjuk pemasangan MariaDB milik XAMPP - sehingga MySQL menjawab
            // setiap galat dengan "Unknown error 1146", tanpa keterangan apa pun.
            //
            // Hanya untuk profil yang sedang AKTIF: menyunting profil lain tidak
            // ada hubungannya dengan berkas yang sedang dipakai, dan membangun
            // ulang di tiap ketukan kendali akan terasa berat tanpa guna.
            bool profilAktif = _e.Active != null && _e.Active.FileName == _current.FileName;
            if (profilAktif)
            {
                _e.Apply();
                // Layanan membaca konfigurasinya HANYA saat start, jadi yang
                // sedang menyala tetap memakai yang lama sampai dinyalakan ulang.
                if (_e.Services.WebState == ServiceState.Jalan) _perluRestartWeb = true;
                if (_e.Services.DbState == ServiceState.Jalan) _perluRestartDb = true;
            }

            TxtStatusSimpan.Text = Lang.T("Tersimpan {0} ke {1}", DateTime.Now.ToString("HH:mm:ss"),
                "profiles\\" + _current.FileName + ".ini");
            TampilkanMasalah(masalah);
            SegarkanBilah();
            return _current;
        }

        void TampilkanMasalah(List<string> masalah)
        {
            PanelMasalah.Visibility = masalah.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            if (masalah.Count > 0) TxtMasalah.Text = string.Join(Environment.NewLine, masalah);
        }

        void SegarkanBilah()
        {
            // Tanda hanya berlaku selama layanannya masih menyala. Yang sudah
            // dimatikan sendiri oleh pengguna akan membaca konfigurasi baru
            // begitu dinyalakan lagi, jadi tidak ada yang perlu diperingatkan.
            bool web = _perluRestartWeb && _e.Services.WebState == ServiceState.Jalan;
            bool db = _perluRestartDb && _e.Services.DbState == ServiceState.Jalan;
            PanelRestart.Visibility = web || db ? Visibility.Visible : Visibility.Collapsed;
            if (PanelRestart.Visibility != Visibility.Visible) return;

            // Yang disebut hanya yang benar-benar perlu dinyalakan ulang. Kalimat
            // yang menyebut web server padahal yang berubah MySQL membuat orang
            // mencari akibatnya di tempat yang salah.
            string apa = web && db ? Lang.T("web server dan MySQL")
                       : web ? Lang.T("web server")
                       : "MySQL";
            TxtRestart.Text = Lang.T("Profil yang sedang dipakai sudah berubah, tapi {0} membaca konfigurasinya HANYA saat start - jadi perubahan ini belum berlaku.", apa);
            BtnRestart.Content = web && db ? Lang.T("Nyalakan ulang keduanya")
                               : web ? Lang.T("Nyalakan ulang web server")
                               : Lang.T("Nyalakan ulang MySQL");
        }

        async void BtnRestart_Click(object sender, RoutedEventArgs e)
        {
            Simpan();
            // Peringatannya sudah masuk Aktivitas lewat Engine.Apply, berwarna
            // dan tinggal di sana. Kotak dialog di atasnya cuma menggandakan
            // hal yang sama sambil menghalangi jalan.
            _e.Apply();
            var main = Window.GetWindow(this) as MainWindow;
            BtnRestart.IsEnabled = false;
            try
            {
                // Basis data lebih dulu: aplikasi PHP menyambung ke MySQL saat
                // halamannya dibuka, jadi web server yang menyala lebih dulu
                // sempat melayani permintaan yang basis datanya belum ada.
                if (_perluRestartDb && _e.Services.DbState == ServiceState.Jalan)
                {
                    await _e.StopDbAsync();
                    await _e.StartDbAsync();
                }
                if (_perluRestartWeb && _e.Services.WebState == ServiceState.Jalan)
                {
                    await _e.StopWebAsync();
                    await _e.StartWebAsync();
                }
            }
            finally { BtnRestart.IsEnabled = true; }
            if (main != null) main.RefreshStatus();
            _perluRestartWeb = false;
            _perluRestartDb = false;
            SegarkanBilah();
        }

        async void BtnSwitch_Click(object sender, RoutedEventArgs e)
        {
            var p = Simpan();
            if (p == null) return;
            var target = _e.Profiles.FirstOrDefault(x => x.FileName == p.FileName);
            if (target == null) return;
            // Dinonaktifkan selama berjalan: dobel klik dulu menjalankan dua
            // ganti profil bersamaan dan dialog "Sekarang memakai" muncul dua kali.
            var tombol = sender as UIElement;
            if (tombol != null) tombol.IsEnabled = false;
            List<string> warnings;
            try { warnings = await _e.SwitchAsync(target); }
            finally { if (tombol != null) tombol.IsEnabled = true; }
            AppState.RaiseChanged();
            var main = Window.GetWindow(this) as MainWindow;
            if (main != null) main.RefreshStatus();
            _perluRestartWeb = false;
            _perluRestartDb = false;
            SegarkanBilah();
            AppState.Info(Lang.T("Sekarang memakai profil \"{0}\".", target.Name));
        }

        void BtnBaru_Click(object sender, RoutedEventArgs e)
        {
            var php = _e.Of(BinKind.Php).FirstOrDefault();
            var p = new Profile { Name = Lang.T("Profil baru") };
            if (php != null)
            {
                p.PhpId = php.NilaiSimpan;
                var apache = ProfileStore.PickApache(php, _e.Of(BinKind.Apache));
                if (apache != null) p.ApacheId = apache.NilaiSimpan;
                // Sama seperti profil bawaan: lahir dengan daftar ekstensi yang
                // masuk akal, bukan kosong.
                p.PhpExtensions = PhpLokal.EkstensiDisarankan(php);
            }
            var db = _e.Of(BinKind.MySql).FirstOrDefault();
            if (db != null) p.MySqlId = db.NilaiSimpan;
            p.FileName = ProfileStore.UniqueFileName(p.Name);
            ProfileStore.Save(p);
            _e.Reload();
            AppState.RaiseChanged();
            IsiDaftar(p);
        }

        void BtnDuplikat_Click(object sender, RoutedEventArgs e)
        {
            if (_current == null) return;
            var copy = _current.Clone();
            copy.Name = Lang.T("{0} (salinan)", _current.Name);
            copy.FileName = ProfileStore.UniqueFileName(copy.Name);
            ProfileStore.Save(copy);
            _e.Reload();
            AppState.RaiseChanged();
            IsiDaftar(copy);
        }

        void BtnHapus_Click(object sender, RoutedEventArgs e)
        {
            if (_current == null) return;
            if (_e.Profiles.Count <= 1) { AppState.Warn(Lang.T("Sisakan minimal satu profil.")); return; }
            if (!AppState.Ask(Lang.T("Hapus profil \"{0}\"?", _current.Name))) return;
            ProfileStore.Delete(_current);
            _e.Reload();
            AppState.RaiseChanged();
            IsiDaftar(_e.Active);
        }

    }
}

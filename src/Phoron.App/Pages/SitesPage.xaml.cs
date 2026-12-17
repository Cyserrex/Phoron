using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using Phoron.Core;
using Forms = System.Windows.Forms;

namespace Phoron.App.Pages
{
    public partial class SitesPage : UserControl
    {
        readonly Engine _e = AppState.Engine;

        public class Baris
        {
            public string Alamat { get; set; }
            public string Folder { get; set; }
            public string Root { get; set; }
            public string DocRoot { get; set; }
            public string Hosts { get; set; }
            public string Vhost { get; set; }
            /// <summary>Baris kecil ketiga di kolom Situs: document root dan folder proyek bila perlu.</summary>
            public string Keterangan { get; set; }
            /// <summary>Nama .test bila sudah terdaftar dan punya vhost.</summary>
            public string StatusTest { get; set; }
            public string JalurLengkap { get; set; }
            public List<PilihanPhp> PilihanPhp { get; set; }
            public PilihanPhp PhpTerpilih { get; set; }
            /// <summary>php.ini yang dipakai situs ini - tooltip kotak PHP.</summary>
            public string KeteranganPhp { get; set; }
            public Site Situs;
        }

        /// <summary>
        /// "Document root: public · D:\kerja": hanya yang berbeda dari biasanya.
        /// Situs yang dilayani dari akar foldernya sendiri, di satu-satunya
        /// folder proyek, tidak perlu keterangan apa pun.
        /// </summary>
        static string KeteranganSitus(Site s, bool banyakAkar)
        {
            var bagian = new List<string>();
            if (s.DocRoot != null && s.Path != null && s.DocRoot.Length > s.Path.Length
                && s.DocRoot.StartsWith(s.Path, StringComparison.OrdinalIgnoreCase))
                bagian.Add(Lang.T("Document root: {0}", s.DocRoot.Substring(s.Path.Length).TrimStart('\\')));
            if (banyakAkar && !string.IsNullOrEmpty(s.Root)) bagian.Add(s.Root);
            return string.Join("  ·  ", bagian);
        }

        /// <summary>Satu pilihan di kotak PHP. Id kosong = ikut PHP profil.</summary>
        public class PilihanPhp
        {
            /// <summary>Yang disimpan ke profil - BinPackage.NilaiSimpan.</summary>
            public string Id { get; set; }
            /// <summary>Jalur paketnya, untuk mencocokkan pilihan tersimpan.</summary>
            public string Jalur { get; set; }
            public string Teks { get; set; }
            public override string ToString() { return Teks; }
        }

        public SitesPage()
        {
            InitializeComponent();
            Isi();
        }

        void Isi()
        {
            _e.RefreshSites();
            var roots = SiteScanner.Roots(_e.Active);
            TxtInfo.Text = roots.Count == 1
                ? Lang.T("Tiap subfolder di {0} otomatis dapat alamat sendiri. Klik ganda untuk membuka di browser.", roots[0])
                : Lang.T("Memindai {0} folder proyek: {1}. Klik ganda untuk membuka di browser.",
                         roots.Count, string.Join(", ", roots));

            LblFolderProyek.Text = _e.Active != null
                ? Lang.T("Folder proyek profil \"{0}\"", _e.Active.Name)
                : Lang.T("Folder proyek");
            _mengisi = true;
            TxtDocRoot.Text = _e.Active != null
                ? string.Join(Environment.NewLine, _e.Active.ProjectRoots)
                : "";
            _mengisi = false;

            CmbRootBaru.ItemsSource = roots;
            CmbRootBaru.SelectedIndex = 0;
            CmbRootBaru.Visibility = roots.Count > 1 ? Visibility.Visible : Visibility.Collapsed;

            Daftar.ItemsSource = _e.Sites.Select(s => new Baris
            {
                // Kosong berarti situs ini tidak terjangkau tanpa Virtual Host -
                // ia berada di folder proyek kedua, yang tidak dilayani akar utama.
                Alamat = Kosong(_e.SiteUrl(s)),
                Folder = s.Folder,
                Root = s.Root,
                // Ditampilkan relatif terhadap folder situsnya sendiri; yang perlu
                // terlihat di kolom ini cuma apakah Phoron memilih subfolder public/.
                DocRoot = s.DocRoot != null && s.Path != null
                          && s.DocRoot.Length > s.Path.Length
                          && s.DocRoot.StartsWith(s.Path, StringComparison.OrdinalIgnoreCase)
                    ? s.DocRoot.Substring(s.Path.Length).TrimStart('\\')
                    : Lang.T("(akar folder)"),
                Hosts = s.InHosts ? Lang.T("ada") : "-",
                Vhost = s.HasVhost ? Lang.T("ada") : "-",
                Keterangan = KeteranganSitus(s, roots.Count > 1),
                StatusTest = !s.HasVhost ? "-"
                           : s.InHosts ? (s.HostName ?? "-")
                           : Lang.T("belum di hosts"),
                JalurLengkap = s.Path,
                Situs = s,
            }).ToList();
            // Kolom nama .test hanya berarti bila Virtual Host menyala; tanpa
            // itu isinya selalu "-" dan cuma memakan tempat.
            var kolom = ((GridView)Daftar.View).Columns;
            bool pakaiVhost = _e.Settings != null && _e.Settings.AutoVhost;
            if (!pakaiVhost && kolom.Contains(KolomNamaTest)) kolom.Remove(KolomNamaTest);
            else if (pakaiVhost && !kolom.Contains(KolomNamaTest)) kolom.Add(KolomNamaTest);
            foreach (Baris b in (List<Baris>)Daftar.ItemsSource) IsiPilihanPhp(b);

            TampilkanInfo();
        }

        /// <summary>
        /// Keterangan tentang daftar situs, ditempel di halaman - bukan
        /// dimunculkan sebagai kotak dialog yang menghalangi.
        /// </summary>
        /// <summary>
        /// Pilihan PHP untuk satu situs: "Ikut profil", lalu setiap versi yang
        /// terpasang. Versi yang dicatat profil tapi tidak ada di komputer ini
        /// tetap muncul - dan terpilih - dengan ID aslinya, supaya pilihannya
        /// tidak hilang diam-diam; pola yang sama dengan halaman Profil.
        /// </summary>
        void IsiPilihanPhp(Baris b)
        {
            var profil = _e.Php;
            var daftar = new List<PilihanPhp>
            {
                new PilihanPhp
                {
                    Id = "",
                    Teks = Lang.T("Ikut profil") + (profil != null ? " (" + profil.Version + ")" : ""),
                },
            };
            // Urutan paket persis seperti di Engine: versi tertinggi dulu, lalu
            // urutan folder bin. Nilai yang disimpan tiap pilihan adalah
            // NilaiSimpan - jalur lengkap bila nama foldernya kembar - jadi
            // salinan di bin Laragon dan di bin Phoron benar-benar dua pilihan.
            var semuaPhp = _e.Of(BinKind.Php).ToList();
            foreach (var p in semuaPhp)
                daftar.Add(new PilihanPhp
                {
                    Id = p.NilaiSimpan, Jalur = p.Path,
                    Teks = LabelPhp(p, semuaPhp.Count(x => x.Version == p.Version && x.Arch == p.Arch) > 1),
                });

            string simpan = null;
            if (_e.Active != null && b.Situs != null) _e.Active.PhpPerSitus.TryGetValue(b.Situs.Path, out simpan);
            // Dicari lewat Engine.Find, bukan dicocokkan teksnya: pilihan lama
            // tersimpan sebagai nama folder, yang baru bisa berupa jalur.
            var paketSimpan = string.IsNullOrEmpty(simpan) ? null : _e.Find(BinKind.Php, simpan);
            var pilih = string.IsNullOrEmpty(simpan) ? daftar[0]
                      : paketSimpan == null ? null
                      : daftar.FirstOrDefault(x => string.Equals(x.Jalur, paketSimpan.Path, StringComparison.OrdinalIgnoreCase));
            if (pilih == null)
            {
                pilih = new PilihanPhp { Id = simpan, Teks = Lang.T("{0} - tidak ada di komputer ini", simpan) };
                daftar.Insert(1, pilih);
            }
            b.PilihanPhp = daftar;
            b.PhpTerpilih = pilih;

            var dipakai = _e.PhpUntuk(b.Situs);
            bool milikProfil = dipakai != null && _e.Php != null
                               && string.Equals(dipakai.Path, _e.Php.Path, StringComparison.OrdinalIgnoreCase);
            b.KeteranganPhp = dipakai == null ? ""
                : "PHP " + dipakai.Version + " - " + dipakai.Path + Environment.NewLine
                  + "php.ini: " + Path.Combine(PhpLokal.FolderPhpIni(dipakai,
                        milikProfil && _e.Settings.PhpIniKeFolderPhp), "php.ini");
        }

        /// <summary>
        /// "8.3.12 · x64 — C:\laragon\bin": versi, arsitektur, dan folder bin
        /// asalnya - pola yang sama dengan halaman Profil. Toolset dan TS/NTS
        /// tidak ditulis: situs yang memilih versi sendiri dilayani php-cgi
        /// sebagai proses terpisah, jadi keduanya tidak berpengaruh.
        ///
        /// Folder bin asal ditulis bila versinya KEMBAR - di bin Phoron dan bin
        /// Laragon, atau "php" milik XAMPP di C:\ dan D:\ - karena dulu dua
        /// pilihan tampak sama persis tanpa ada cara membedakannya. Bila tidak
        /// kembar, ia hanya membuat kotaknya terpotong di tabel; jalur lengkap
        /// paket yang dipakai tetap ada di tooltip kotaknya.
        /// </summary>
        static string LabelPhp(BinPackage p, bool kembar)
        {
            var teks = p.Version + (string.IsNullOrEmpty(p.Arch) ? "" : " · " + p.Arch);
            if (kembar && !string.IsNullOrEmpty(p.SourceRoot)) teks += "  —  " + p.SourceRoot;
            return teks;
        }

        /// <summary>
        /// Versi PHP sebuah situs diganti.
        ///
        /// SelectionChanged juga menyala saat kotaknya pertama kali digambar -
        /// karena itu pilihan dibandingkan dulu dengan yang tersimpan, dan hanya
        /// perubahan sungguhan yang menulis profil dan konfigurasi.
        /// </summary>
        void CmbPhpSitus_Changed(object sender, SelectionChangedEventArgs e)
        {
            var cmb = sender as ComboBox;
            var b = cmb != null ? cmb.DataContext as Baris : null;
            var pilih = cmb != null ? cmb.SelectedItem as PilihanPhp : null;
            if (b == null || b.Situs == null || pilih == null || _e.Active == null) return;

            string lama;
            _e.Active.PhpPerSitus.TryGetValue(b.Situs.Path, out lama);
            // Dibandingkan sebagai PAKET, bukan teks: pilihan lama berupa nama
            // folder dan pilihan di kotak berupa jalur bisa menunjuk paket yang
            // sama. Tanpa ini, sekadar membuka halaman menulis ulang profil.
            if (_e.SamaPaket(BinKind.Php, lama, pilih.Id)) return;

            if (string.IsNullOrEmpty(pilih.Id)) _e.Active.PhpPerSitus.Remove(b.Situs.Path);
            else _e.Active.PhpPerSitus[b.Situs.Path] = pilih.Id;
            b.PhpTerpilih = pilih;
            ProfileStore.Save(_e.Active);
            _e.Apply();

            var dipakai = _e.PhpUntuk(b.Situs);
            _e.Say("Situs " + b.Situs.Folder + " kini memakai PHP "
                   + (dipakai != null ? dipakai.Version : "profil") + ".");

            // php_value dan php_flag di .htaccess hanya dimengerti mod_php. Di
            // bawah FastCGI keduanya diabaikan TANPA SUARA - setelan yang selama
            // ini dipakai aplikasi lenyap begitu saja.
            bool lewatKolam = dipakai != null && (_e.Php == null
                || !string.Equals(dipakai.Path, _e.Php.Path, StringComparison.OrdinalIgnoreCase));
            if (lewatKolam)
            {
                var berkas = PhpValueDiHtaccess(b.Situs);
                if (berkas != null)
                    AppState.Warn(Lang.T(".htaccess di {0} memakai php_value atau php_flag ({1}). Di PHP {2} situs ini dilayani lewat FastCGI, dan baris semacam itu diabaikan. Pindahkan setelannya ke .user.ini di folder yang sama.",
                                         b.Situs.Folder, berkas, dipakai.Version));
            }
            IsiPilihanPhp(b);
            TampilkanPerluRestart();
        }

        /// <summary>Berkas .htaccess situs yang memuat php_value/php_flag, atau null.</summary>
        static string PhpValueDiHtaccess(Site s)
        {
            foreach (var folder in new[] { s.Path, s.DocRoot })
            {
                if (string.IsNullOrEmpty(folder)) continue;
                var f = Path.Combine(folder, ".htaccess");
                try
                {
                    if (File.Exists(f) && File.ReadAllLines(f).Any(l =>
                            System.Text.RegularExpressions.Regex.IsMatch(l, @"^\s*php_(value|flag|admin_value|admin_flag)\b",
                                System.Text.RegularExpressions.RegexOptions.IgnoreCase)))
                        return f;
                }
                catch { }
            }
            return null;
        }

        List<string> _infoTampil = new List<string>();

        void TampilkanInfo()
        {
            TampilkanPerluRestart();
            TampilkanTemuan();
            // Catatan yang sudah ditutup (X) tidak ditampilkan lagi selama masih sama.
            var pesan = CatatanDitutup.Saring("situs", _e.SiteWarnings ?? new List<string>());
            _infoTampil = pesan;
            PanelInfo.Visibility = pesan.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            if (pesan.Count == 0) return;
            LblInfo.Text = pesan.Count == 1
                ? Lang.T("1 catatan tentang daftar situs")
                : Lang.T("{0} catatan tentang daftar situs", pesan.Count);
            TxtInfoSitus.Text = string.Join(Environment.NewLine + Environment.NewLine, pesan.ToArray());
        }

        void BtnTutupInfo_Click(object sender, RoutedEventArgs e)
        {
            CatatanDitutup.Tutup("situs", _infoTampil);
            PanelInfo.Visibility = Visibility.Collapsed;
        }

        List<string> _temuanTampil = new List<string>();

        /// <summary>
        /// Folder yang sedang dipakai profil ini. Daftar kosong berarti www bawaan
        /// Phoron - itu juga "sudah terdaftar", jangan ditawarkan lagi.
        /// </summary>
        List<string> FolderTerpakai()
        {
            var r = _e.Active != null ? new List<string>(_e.Active.ProjectRoots) : new List<string>();
            if (r.Count == 0) r.Add(Paths.Www);
            return r;
        }

        List<Deteksi.FolderProyek> CariTemuan()
        {
            return Deteksi.FolderProyekBelumTerdaftar(FolderTerpakai(),
                (_e.Profiles ?? new List<Profile>()).Where(p => !ReferenceEquals(p, _e.Active)));
        }

        void TampilkanTemuan()
        {
            PanelTemuan.Visibility = Visibility.Collapsed;
            if (_e.Active == null || _e.Active.ProjectRoots.Count > 0) return;
            var temuan = CariTemuan();
            if (temuan.Count == 0) return;
            var pesan = Lang.T("Profil ini belum punya folder proyek, jadi Phoron memakai www bawaannya. Di komputer ini ada folder proyek lain: {0}",
                string.Join(", ", temuan.Select(t => t.Jalur + " (" + t.Sumber + ")").ToArray()));
            // Ditutup (X) = tidak muncul lagi selama temuannya sama persis.
            _temuanTampil = CatatanDitutup.Saring("situs-temuan", new[] { pesan });
            if (_temuanTampil.Count == 0) return;
            TxtTemuan.Text = pesan;
            PanelTemuan.Visibility = Visibility.Visible;
        }

        void BtnTutupTemuan_Click(object sender, RoutedEventArgs e)
        {
            CatatanDitutup.Tutup("situs-temuan", _temuanTampil);
            PanelTemuan.Visibility = Visibility.Collapsed;
        }

        void BtnDeteksiFolder_Click(object sender, RoutedEventArgs e)
        {
            if (_e.Active == null) return;
            var temuan = CariTemuan();
            if (temuan.Count == 0)
            {
                AppState.Info(Lang.T("Tidak ada folder proyek lain yang ditemukan di komputer ini."));
                return;
            }
            var d = new PilihFolderProyekDialog(Window.GetWindow(this), _e.Active.Name, temuan);
            if (d.ShowDialog() != true) return;

            var baru = new List<string>(_e.Active.ProjectRoots);
            // Daftar kosong = www bawaan Phoron sedang dipakai. Kalau isinya ada,
            // ia dipertahankan sebagai akar utama; tanpa itu menambah satu folder
            // saja diam-diam membuang semua situs yang selama ini dilayani.
            if (baru.Count == 0 && Directory.Exists(Paths.Www)
                && Directory.EnumerateDirectories(Paths.Www).Any())
                baru.Add(Paths.Www);
            baru.AddRange(d.Terpilih);
            TxtDocRoot.Text = string.Join(Environment.NewLine, baru);
            TxtDocRoot_Lepas(sender, e);
        }

        void TampilkanPerluRestart()
        {
            PanelRestart.Visibility = _e.Services.WebState == ServiceState.Jalan && _e.PerluRestartWeb
                ? Visibility.Visible : Visibility.Collapsed;
        }

        async void BtnRestartWeb_Click(object sender, RoutedEventArgs e)
        {
            BtnRestartWeb.IsEnabled = false;
            try { await _e.StopWebAsync(); await _e.StartWebAsync(); }
            finally { BtnRestartWeb.IsEnabled = true; }
            var main = Window.GetWindow(this) as MainWindow;
            if (main != null) main.RefreshStatus();
            TampilkanPerluRestart();
        }

        Site Terpilih()
        {
            var b = Daftar.SelectedItem as Baris;
            return b != null ? b.Situs : null;
        }

        /// <summary>Menahan penangan saat kotak diisi program, bukan oleh pengguna.</summary>
        bool _mengisi;

        /// <summary>
        /// Folder proyek adalah setelan PROFIL, bukan setelan global - jadi yang
        /// disunting di sini adalah profil yang sedang aktif, dan labelnya
        /// menyebut namanya supaya itu tidak jadi kejutan.
        /// </summary>
        void TxtDocRoot_Lepas(object sender, RoutedEventArgs e)
        {
            if (_mengisi || _e.Active == null) return;
            var sebelum = string.Join(";", _e.Active.ProjectRoots);
            _e.Active.ProjectRoots = (TxtDocRoot.Text ?? "")
                .Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries)
                .Select(x => x.Trim().TrimEnd('\\')).Where(x => x.Length > 0)
                .Distinct(StringComparer.OrdinalIgnoreCase).ToList();
            if (string.Join(";", _e.Active.ProjectRoots) == sebelum) return;

            ProfileStore.Save(_e.Active);
            // Daftar situs di bawah langsung ikut berubah - itulah gunanya kotak
            // ini berada di halaman yang sama.
            foreach (var w in _e.Apply()) _e.Say(w);
            AppState.RaiseChanged();
            Isi();

            var hilang = _e.Active.ProjectRoots
                .Where(r => !System.IO.Directory.Exists(r)).ToList();
            TxtStatusRoot.Text = hilang.Count > 0
                ? Lang.T("Tersimpan, tapi folder ini belum ada: {0}", string.Join(", ", hilang.ToArray()))
                : Lang.T("Tersimpan {0}.", DateTime.Now.ToString("HH:mm:ss"));
        }

        void BtnPilihFolder_Click(object sender, RoutedEventArgs e)
        {
            if (_e.Active == null) return;
            using (var dlg = new Forms.FolderBrowserDialog())
            {
                dlg.Description = Lang.T("Pilih folder proyek untuk ditambahkan ke profil ini");
                dlg.SelectedPath = Paths.Www;
                if (dlg.ShowDialog() != Forms.DialogResult.OK) return;
                // Ditambahkan sebagai baris baru, bukan menimpa: tombol ini ada
                // justru untuk menyusun daftar berisi beberapa folder.
                var ada = (TxtDocRoot.Text ?? "").TrimEnd();
                if (ada.Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries)
                       .Any(x => string.Equals(x.Trim().TrimEnd('\\'),
                                               dlg.SelectedPath.TrimEnd('\\'),
                                               StringComparison.OrdinalIgnoreCase)))
                {
                    AppState.Info(Lang.T("Folder itu sudah ada di daftar."));
                    return;
                }
                TxtDocRoot.Text = ada.Length == 0
                    ? dlg.SelectedPath
                    : ada + Environment.NewLine + dlg.SelectedPath;
                TxtDocRoot_Lepas(sender, e);
            }
        }

        void Daftar_DoubleClick(object sender, RoutedEventArgs e) { BtnBuka_Click(sender, e); }

        static string Kosong(string url)
        {
            return string.IsNullOrEmpty(url)
                ? Lang.T("(tidak terjangkau tanpa Virtual Host)") : url;
        }

        void BtnBuka_Click(object sender, RoutedEventArgs e)
        {
            var s = Terpilih();
            if (s == null) return;
            var url = _e.SiteUrl(s);
            if (string.IsNullOrEmpty(url))
            {
                AppState.Info(Lang.T("Situs ini ada di folder proyek kedua, yang hanya terjangkau lewat Virtual Host. Nyalakan Virtual Host di Pengaturan, atau pindahkan foldernya ke folder proyek utama."));
                return;
            }
            if (_e.Services.WebState != ServiceState.Jalan
                && !AppState.Ask(Lang.T("Web server belum jalan, jadi halamannya kemungkinan besar tidak terbuka. Tetap buka?"))) return;
            // Lewat Engine supaya ia ikut tercatat di "situs terakhir" Beranda dan menu baki.
            _e.BukaSitus(s);
        }

        void BtnFolder_Click(object sender, RoutedEventArgs e)
        {
            var s = Terpilih();
            Shell.Open(s != null ? s.Path : SiteScanner.DocumentRoot(_e.Active));
        }

        void BtnTerminal_Click(object sender, RoutedEventArgs e)
        {
            var s = Terpilih();
            // PHP milik SITUS ini yang ada di PATH - php artisan dan composer
            // untuk proyek Laravel butuh PHP 8.x walau profilnya PHP 5.6.
            Shell.OpenTerminal(_e.Settings.Terminal,
                s != null ? s.Path : SiteScanner.DocumentRoot(_e.Active), _e.ToolEnv(s));
        }

        void BtnSegarkan_Click(object sender, RoutedEventArgs e)
        {
            var warnings = _e.Apply();
            Isi();
            if (warnings.Any(w => w.Contains("Administrator")))
                Program.RestartAsAdmin(Lang.T("Berkas hosts hanya bisa disunting dengan hak Administrator."));
            TampilkanInfo();
        }

        void BtnHosts_Click(object sender, RoutedEventArgs e) { Shell.Open(Paths.HostsFile); }

        void BtnBuat_Click(object sender, RoutedEventArgs e)
        {
            var nama = InputDialog.Tanya(Window.GetWindow(this), Lang.T("Buat situs"),
                Lang.T("Nama folder proyek baru. Phoron membuat foldernya berikut index.php contoh, lalu mendaftarkan alamatnya."),
                Lang.T("Akan dibuat di {0}", CmbRootBaru.SelectedItem as string
                                             ?? SiteScanner.DocumentRoot(_e.Active)));
            if (nama == null) return;
            if (nama.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
            { AppState.Warn(Lang.T("Nama folder mengandung karakter yang tidak boleh dipakai.")); return; }

            var root = CmbRootBaru.SelectedItem as string ?? SiteScanner.DocumentRoot(_e.Active);
            var dir = Path.Combine(root, nama);
            if (Directory.Exists(dir)) { AppState.Warn(Lang.T("Folder itu sudah ada.")); return; }
            try
            {
                Directory.CreateDirectory(dir);
                var host = SiteScanner.SafeHost(nama) + "." + SiteScanner.Suffix(_e.Active);
                File.WriteAllText(Path.Combine(dir, "index.php"),
                    "<?php\n"
                    + "// Dibuat oleh Phoron.\n"
                    // Nama folder dikodekan sebagai HTML sebelum masuk ke string PHP
                    // berkutip tunggal. Dulu disisipkan mentah, jadi folder
                    // bernama O'Neil memutus stringnya dan halaman pertama situs
                    // baru itu langsung berupa galat sintaks PHP. HtmlEncode
                    // mengubah apostrof jadi &#39;, dan nama folder Windows tidak
                    // bisa memuat garis miring terbalik - jadi tidak ada lagi yang
                    // bisa memutus string.
                    + "echo '<h1>" + System.Net.WebUtility.HtmlEncode(nama) + "</h1>';\n"
                    + "echo '<p>PHP ' . PHP_VERSION . ' lewat ' . php_sapi_name() . '</p>';\n",
                    new UTF8Encoding(false));
                _e.Apply();
                Isi();
                _e.Say("Situs " + host + " dibuat.");
                AppState.Info(Lang.T("Situs siap di {0}.", host));
            }
            catch (Exception ex) { AppState.Warn(Lang.T("Gagal membuat situs: {0}", ex.Message)); }
        }
    }
}

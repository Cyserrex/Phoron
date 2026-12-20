using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using Phoron.Core;
using Forms = System.Windows.Forms;

namespace Phoron.App.Pages
{
    public partial class VersionsPage : UserControl
    {
        readonly Engine _e = AppState.Engine;

        public class Baris
        {
            public string Jenis { get; set; }
            public string Versi { get; set; }
            public string Toolset { get; set; }
            public string Arsitektur { get; set; }
            public string Folder { get; set; }
            public string Sumber { get; set; }
            public BinPackage Pkg;
        }

        /// <summary>Menahan penangan saat kotak diisi program, bukan oleh pengguna.</summary>
        bool _mengisi;

        public VersionsPage()
        {
            InitializeComponent();
            IsiRoots();
            IsiDaftar();
            IsiPaket();
        }

        void IsiRoots()
        {
            _mengisi = true;
            TxtRoots.Text = string.Join(Environment.NewLine, _e.Settings.BinRoots);
            _mengisi = false;
        }

        void TxtRoots_Lepas(object sender, RoutedEventArgs e)
        {
            if (_mengisi) return;
            var s = _e.Settings;
            var sebelum = string.Join(";", s.BinRoots);
            s.BinRoots = (TxtRoots.Text ?? "")
                .Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries)
                .Select(x => x.Trim()).Where(x => x.Length > 0).Distinct().ToList();
            // Daftar kosong berarti "kembali ke bawaan", bukan "jangan pindai apa
            // pun" - tanpa ini Phoron kehilangan seluruh versinya begitu kotaknya
            // tak sengaja dikosongkan.
            if (s.BinRoots.Count == 0) s.BinRoots = Settings.DefaultBinRoots();
            s.Save();

            if (string.Join(";", s.BinRoots) == sebelum) return;
            _e.Reload();
            AppState.RaiseChanged();
            IsiRoots();
            IsiDaftar();
        }

        void IsiDaftar()
        {
            Daftar.ItemsSource = _e.Packages.Select(p => new Baris
            {
                Jenis = NamaJenis(p.Kind),
                Versi = p.Version,
                Toolset = p.Compiler + (p.Kind == BinKind.Php ? (p.ThreadSafe ? " TS" : " NTS") : ""),
                Arsitektur = p.Arch,
                Folder = p.Id,
                Sumber = p.SourceRoot,
                Pkg = p,
            }).ToList();
        }

        /// <summary>
        /// Nama jenis seperti yang ditulis orang, bukan nama anggota enum:
        /// "MySql" dan "Php" adalah ejaan kode, di layar harus "MySQL" dan "PHP".
        /// </summary>
        static string NamaJenis(BinKind jenis)
        {
            switch (jenis)
            {
                case BinKind.Php: return "PHP";
                case BinKind.MySql: return "MySQL";
                case BinKind.Apache: return "Apache";
                case BinKind.Nginx: return "Nginx";
                case BinKind.Node: return "Node.js";
                default: return jenis.ToString();
            }
        }

        void BtnPindai_Click(object sender, RoutedEventArgs e)
        {
            // PindaiUlang, bukan Reload: Reload hanya meminta
            // daftar yang sudah dipegang daemon - folder yang baru disalin ke
            // bin tidak akan terlihat.
            _e.PindaiUlang();
            AppState.RaiseChanged();
            IsiDaftar();
            _e.Say("Pindai ulang selesai: " + _e.Packages.Count + " paket ditemukan.");
        }

        void BtnTambahRoot_Click(object sender, RoutedEventArgs e)
        {
            using (var dlg = new Forms.FolderBrowserDialog())
            {
                dlg.Description = Lang.T("Pilih folder bin tambahan (mis. C:\\xampp atau bin milik Laragon)");
                if (dlg.ShowDialog() != Forms.DialogResult.OK) return;
                if (_e.Settings.BinRoots.Any(r => string.Equals(r, dlg.SelectedPath, StringComparison.OrdinalIgnoreCase)))
                { AppState.Info(Lang.T("Folder itu sudah terdaftar.")); return; }
                _e.Settings.BinRoots.Add(dlg.SelectedPath);
                _e.Settings.Save();
                _e.Reload();
                AppState.RaiseChanged();
                IsiRoots();
                IsiDaftar();
            }
        }

        /// <summary>
        /// Menawarkan folder bin pengelola lain yang terpasang di komputer INI.
        /// DefaultBinRoots hanya berlaku saat pertama kali jalan; pengguna yang
        /// phoron.ini-nya sudah ada - atau membawanya dari komputer lain - tidak
        /// akan pernah mendapat XAMPP dan WAMP-nya tanpa jalan sadar seperti ini.
        /// </summary>
        void BtnDeteksi_Click(object sender, RoutedEventArgs e)
        {
            var baru = Deteksi.BelumTerdaftar(_e.Settings.BinRoots);
            if (baru.Count == 0)
            {
                var ada = Deteksi.FolderBinTerpasang();
                AppState.Info(ada.Count == 0
                    ? Lang.T("Tidak ada Laragon, XAMPP, atau WAMP yang terpasang di tempat bakunya. "
                             + "Kalau punya, tambahkan foldernya sendiri lewat \"Tambah folder bin\".")
                    : Lang.T("Semua yang terdeteksi sudah terdaftar: {0}", string.Join(", ", ada)));
                return;
            }
            if (!AppState.Ask(Lang.T("Ditemukan folder bin ini di komputer Anda:\n\n{0}\n\n"
                                     + "Tambahkan ke daftar yang dipindai? Phoron tidak pernah menulis "
                                     + "ke dalam folder itu.",
                                     string.Join(Environment.NewLine, baru)))) return;

            _e.Settings.BinRoots.AddRange(baru);
            _e.Settings.Save();
            _e.Reload();
            AppState.RaiseChanged();
            IsiRoots();
            IsiDaftar();
            AppState.Info(Lang.T("{0} folder ditambahkan. Sekarang ada {1} paket terdeteksi.",
                                 baru.Count, _e.Packages.Count));
        }

        void BtnBuka_Click(object sender, RoutedEventArgs e)
        {
            var b = Daftar.SelectedItem as Baris;
            Shell.Open(b != null ? b.Pkg.Path : Paths.Bin);
        }

        void BtnKatalog_Click(object sender, RoutedEventArgs e)
        {
            Downloader.Catalog();   // membuat berkasnya bila belum ada
            Shell.Open(Path.Combine(Paths.Etc, "catalog.ini"));
        }

        // -------------------------------------------------------------- Unduhan

        /// <summary>Nomor permintaan daftar terakhir; jawaban yang lebih tua diabaikan.</summary>
        int _permintaan;

        async void IsiPaket()
        {
            // Dua sumber mengambil daftarnya dari internet. Tanpa nomor ini,
            // jawaban PHP yang lambat menimpa daftar Apache yang baru dipilih.
            var nomor = ++_permintaan;
            var item = CmbSumber.SelectedItem as ComboBoxItem;
            var tag = item != null ? (item.Tag ?? "").ToString() : "php";
            CmbPaket.ItemsSource = null;
            if (tag == "katalog")
            {
                CmbPaket.ItemsSource = Downloader.Catalog();
                CmbPaket.DisplayMemberPath = "Name";
                CmbPaket.SelectedIndex = 0;
                TxtStatus.Text = Lang.T("Paket diunduh ke folder bin milik Phoron, tidak menyentuh folder Laragon.");
                return;
            }

            bool apache = tag == "apache";
            TxtStatus.Text = apache ? Lang.T("Mengambil daftar versi Apache...")
                                    : Lang.T("Mengambil daftar versi PHP...");
            try
            {
                var list = apache ? await Downloader.ListApacheAsync() : await Downloader.ListPhpAsync();
                if (nomor != _permintaan) return;
                CmbPaket.ItemsSource = list;
                CmbPaket.DisplayMemberPath = "Name";
                CmbPaket.SelectedIndex = 0;
                TxtStatus.Text = apache ? Lang.T("{0} arsip Apache tersedia di apachelounge.com.", list.Count)
                                        : Lang.T("{0} arsip PHP tersedia di windows.php.net.", list.Count);
            }
            catch (Exception ex)
            {
                if (nomor != _permintaan) return;
                TxtStatus.Text = Lang.T("{0} (perlu koneksi internet)", ex.Message);
            }
        }

        void CmbSumber_Changed(object sender, SelectionChangedEventArgs e)
        {
            if (!IsLoaded) return;
            IsiPaket();
        }

        async void BtnPasang_Click(object sender, RoutedEventArgs e)
        {
            var pkg = CmbPaket.SelectedItem as RemotePackage;
            if (pkg == null) { AppState.Warn(Lang.T("Pilih dulu paket yang mau dipasang.")); return; }

            BtnPasang.IsEnabled = false;
            Bar.Visibility = Visibility.Visible;
            Bar.Value = 0;
            TxtStatus.Text = Lang.T("Mengunduh {0}...", pkg.Name);
            var progress = new Progress<int>(v => Bar.Value = v);
            try
            {
                var err = await Downloader.InstallAsync(pkg, progress, CancellationToken.None);
                if (err != null) { TxtStatus.Text = err; AppState.Warn(err); return; }
                TxtStatus.Text = Lang.T("{0} terpasang.", pkg.Name);
                _e.Say("Paket " + pkg.Name + " dipasang ke folder bin Phoron.");
                _e.PindaiUlang();   // daemon belum tahu ada folder baru di bin
                if (DipakaiProfilAktif(pkg))
                    TxtStatus.Text = Lang.T("{0} terpasang dan langsung dipakai di profil \"{1}\".",
                                            pkg.Name, _e.Active.Name);
                AppState.RaiseChanged();
                IsiRoots();
                IsiDaftar();
            }
            finally
            {
                BtnPasang.IsEnabled = true;
                Bar.Visibility = Visibility.Collapsed;
            }
        }

        /// <summary>
        /// Paket yang baru dipasang sudah tercatat di profil aktif: paket pertama
        /// dari jenisnya diisikan daemon saat memindai ulang.
        /// </summary>
        bool DipakaiProfilAktif(RemotePackage pkg)
        {
            var a = _e.Active;
            if (a == null) return false;
            var p = _e.Find(pkg.Kind, pkg.Kind == BinKind.Php ? a.PhpId
                                    : pkg.Kind == BinKind.MySql ? a.MySqlId : a.WebId);
            return p != null && string.Equals(p.Path,
                Path.Combine(Paths.Bin, Downloader.KindFolder(pkg.Kind), pkg.Name), StringComparison.OrdinalIgnoreCase);
        }
    }
}

using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using Phoron.Core;

namespace Phoron.App.Pages
{
    public partial class SettingsPage : UserControl
    {
        readonly Engine _e = AppState.Engine;

        public SettingsPage()
        {
            InitializeComponent();
            Isi();
        }

        /// <summary>Menahan handler saat kotak diisi program, supaya tidak dianggap klik pengguna.</summary>
        bool _mengisi;

        void Isi()
        {
            _mengisi = true;
            var s = _e.Settings;
            SwWindows.IsChecked = Autostart.Aktif;
            var asing = Autostart.EntriAsing();
            TxtWindows.Text = asing == null
                ? Lang.T("Phoron mulai langsung mengecil ke baki sistem, tanpa memunculkan jendela.")
                : Lang.T("Ada entri autostart milik salinan Phoron lain: {0}. Menyalakan sakelar ini akan menggantinya dengan yang ini.", asing);
            SwAutoStart.IsChecked = s.AutoStartServices;
            SwTray.IsChecked = s.MinimizeToTray;
            SwVhost.IsChecked = s.AutoVhost;
            SwOpcache.IsChecked = s.Opcache;
            SwHosts.IsChecked = s.ManageHosts;
            SwPhpIni.IsChecked = s.PhpIniKeFolderPhp;
            SwLogRinci.IsChecked = s.LogRinci;
            SwBerandaAkar.IsChecked = s.BerandaDiAkar;
            SwJaringan.IsChecked = s.AksesJaringan;
            foreach (ComboBoxItem it in CmbTema.Items)
                if ((it.Tag ?? "").ToString() == s.Tema) CmbTema.SelectedItem = it;
            if (CmbTema.SelectedItem == null) CmbTema.SelectedIndex = 0;
            if (CmbBahasa.Items.Count == 0)
                foreach (var kode in Lang.Semua)
                    CmbBahasa.Items.Add(new ComboBoxItem { Content = Lang.NamaBahasa(kode), Tag = kode });
            foreach (ComboBoxItem it in CmbBahasa.Items)
                if ((it.Tag ?? "").ToString() == s.Bahasa) CmbBahasa.SelectedItem = it;
            if (CmbBahasa.SelectedItem == null) CmbBahasa.SelectedIndex = 0;
            SwCekPembaruan.IsChecked = s.CekPembaruan;
            foreach (ComboBoxItem item in CmbTerminal.Items)
                if ((item.Tag ?? "").ToString() == s.Terminal) CmbTerminal.SelectedItem = item;
            if (CmbTerminal.SelectedItem == null) CmbTerminal.SelectedIndex = 0;
            TxtDbPengguna.Text = string.IsNullOrEmpty(s.DbPengguna) ? "root" : s.DbPengguna;
            TxtDbSandi.Password = s.DbSandi ?? "";
            SwMysqlCepat.IsChecked = s.MysqlCepat;

            bool admin = _e.HakAdmin;
            TxtAdmin.Text = admin
                ? Lang.T("Phoron berjalan sebagai Administrator. Berkas hosts dan pemasangan sertifikat bisa dilakukan.")
                : Lang.T("Phoron berjalan tanpa hak Administrator. Menyunting berkas hosts dan memasang sertifikat ke Trusted Root tidak akan berhasil.");
            BtnAdmin.IsEnabled = !admin;
            TxtRoot.Text = Paths.Root;
            TxtVersi.Text = Lang.T("Phoron {0}", AppInfo.Version);
            SegarkanKeteranganPembaruan();
            _mengisi = false;
        }

        /// <summary>
        /// Autostart ditulis SEKETIKA, tidak menunggu tombol Simpan: tempatnya di
        /// registri Windows, bukan di phoron.ini, jadi menggabungkannya dengan
        /// tombol Simpan hanya membuat dua sumber kebenaran yang bisa berbeda.
        /// </summary>
        void SwWindows_Ubah(object sender, RoutedEventArgs e)
        {
            if (_mengisi) return;
            var mau = SwWindows.IsChecked == true;
            var err = Autostart.Set(mau);
            if (err != null)
            {
                AppState.Warn(Lang.T(err));
                _mengisi = true;
                SwWindows.IsChecked = Autostart.Aktif;
                _mengisi = false;
                return;
            }
            _e.Say(mau
                ? "Phoron akan ikut menyala saat Windows dinyalakan."
                : "Phoron tidak lagi menyala otomatis saat Windows dinyalakan.");
            // HANYA keterangannya yang disegarkan, bukan Isi() seluruh halaman.
            // Isi() membaca ulang SEMUA kotak dari setelan tersimpan, sehingga
            // sakelar lain yang baru saja diubah pengguna ikut dikembalikan ke
            // nilai lamanya - persis gejala "sakelar kembali off sendiri".
            SegarkanKeteranganWindows();
        }

        void SegarkanKeteranganWindows()
        {
            var asing = Autostart.EntriAsing();
            TxtWindows.Text = asing == null
                ? Lang.T("Phoron mulai langsung mengecil ke baki sistem, tanpa memunculkan jendela.")
                : Lang.T("Ada entri autostart milik salinan Phoron lain: {0}. Menyalakan sakelar ini akan menggantinya dengan yang ini.", asing);
        }

        /// <summary>
        /// Semua sakelar dan pilihan disimpan SEKETIKA. Sebelumnya sebagian
        /// menunggu tombol "Simpan pengaturan" di ujung bawah halaman yang
        /// panjang, sementara sakelar autostart Windows menyimpan sendiri -
        /// dua perilaku berbeda di satu halaman, dan yang menunggu tombol itu
        /// tampak seperti tidak berfungsi.
        /// </summary>
        void Sw_Ubah(object sender, RoutedEventArgs e) { SimpanSeketika(); }

        void CmbTema_Ubah(object sender, SelectionChangedEventArgs e)
        {
            if (_mengisi) return;
            var it = CmbTema.SelectedItem as ComboBoxItem;
            _e.Settings.Tema = it != null ? (it.Tag ?? "sistem").ToString() : "sistem";
            _e.Settings.Save();
            MainWindow.TerapkanTema(_e.Settings.Tema);
        }

        void CmbBahasa_Ubah(object sender, SelectionChangedEventArgs e)
        {
            if (_mengisi) return;
            var it = CmbBahasa.SelectedItem as ComboBoxItem;
            var kode = it != null ? (it.Tag ?? Lang.Indonesia).ToString() : Lang.Indonesia;
            if (kode == _e.Settings.Bahasa) return;
            _e.Settings.Bahasa = kode;
            _e.Settings.Save();
            Lang.Pakai(kode);
            // Halaman digambar ulang seluruhnya; penerjemahnya bekerja saat XAML
            // dimuat, jadi teks yang sudah terlanjur tampil tidak berubah sendiri.
            var utama = Window.GetWindow(this) as MainWindow;
            if (utama != null) utama.TerapkanBahasa();
        }

        void CmbTerminal_Ubah(object sender, SelectionChangedEventArgs e) { SimpanSeketika(); }

        // Disimpan saat fokus lepas, bukan tiap ketukan tombol: menyandi sandi
        // dan menulis ulang phoron.ini pada setiap huruf yang diketik adalah
        // kerja cakram yang tidak ada gunanya.
        void Db_Lepas(object sender, RoutedEventArgs e) { SimpanSeketika(); }

        void SimpanSeketika(bool pindaiUlang = false)
        {
            if (_mengisi) return;
            var s = _e.Settings;
            var vhostLama = s.AutoVhost;
            var hostsLama = s.ManageHosts;
            var logLama = s.LogRinci;
            var berandaLama = s.BerandaDiAkar;
            var phpIniLama = s.PhpIniKeFolderPhp;
            var opcacheLama = s.Opcache;
            var jaringanLama = s.AksesJaringan;
            var mysqlCepatLama = s.MysqlCepat;
            var rootsLama = string.Join(";", s.BinRoots);

            s.AutoStartServices = SwAutoStart.IsChecked == true;
            s.MinimizeToTray = SwTray.IsChecked == true;
            s.AutoVhost = SwVhost.IsChecked == true;
            s.Opcache = SwOpcache.IsChecked == true;
            s.ManageHosts = SwHosts.IsChecked == true;
            s.LogRinci = SwLogRinci.IsChecked == true;
            s.BerandaDiAkar = SwBerandaAkar.IsChecked == true;
            s.AksesJaringan = SwJaringan.IsChecked == true;
            s.CekPembaruan = SwCekPembaruan.IsChecked == true;
            s.PhpIniKeFolderPhp = SwPhpIni.IsChecked == true;
            var item = CmbTerminal.SelectedItem as ComboBoxItem;
            s.Terminal = item != null ? (item.Tag ?? "cmd").ToString() : "cmd";
            var pengguna = (TxtDbPengguna.Text ?? "").Trim();
            s.DbPengguna = pengguna.Length > 0 ? pengguna : "root";
            s.DbSandi = TxtDbSandi.Password ?? "";
            s.MysqlCepat = SwMysqlCepat.IsChecked == true;
            s.Save();

            // Pemindaian ulang dan penulisan konfigurasi hanya dijalankan kalau
            // setelan yang MEMPENGARUHINYA benar-benar berubah. Menjalankannya
            // di tiap ketukan sakelar membuat halaman ini terasa berat tanpa
            // alasan.
            bool rootsBerubah = string.Join(";", s.BinRoots) != rootsLama;
            if (pindaiUlang && rootsBerubah)
            {
                _e.Reload();
                AppState.RaiseChanged();
            }
            if (rootsBerubah || s.AutoVhost != vhostLama || s.ManageHosts != hostsLama
                || s.LogRinci != logLama || s.PhpIniKeFolderPhp != phpIniLama
                || s.BerandaDiAkar != berandaLama || s.Opcache != opcacheLama
                || s.AksesJaringan != jaringanLama || s.MysqlCepat != mysqlCepatLama)
            {
                // Peringatannya cukup masuk log; kotak pesan modal tiap kali
                // sakelar disentuh justru mengganggu.
                _e.Apply();
            }
        }

        void SegarkanKeteranganPembaruan()
        {
            var h = _e.Pembaruan;
            if (h == null)
                TxtPembaruan.Text = Lang.T("Versi terpasang {0}. Belum dicek.", AppInfo.Version);
            else if (h.Galat != null)
                TxtPembaruan.Text = Lang.T("Versi terpasang {0}. {1}", AppInfo.Version, Lang.T(h.Galat));
            else if (h.LebihBaru)
                TxtPembaruan.Text = Lang.T("Phoron {0} sudah rilis; yang terpasang {1}.", h.Versi, AppInfo.Version);
            else
                TxtPembaruan.Text = Lang.T("Phoron {0} sudah versi terbaru.", AppInfo.Version);
        }

        async void BtnCek_Click(object sender, RoutedEventArgs e)
        {
            BtnCek.IsEnabled = false;
            TxtPembaruan.Text = Lang.T("Menghubungi GitHub...");
            try
            {
                // Dipaksa: tombol ini ditekan justru ketika orang ingin tahu
                // SEKARANG, jadi jeda enam jam tidak berlaku di sini.
                var hasil = await _e.CekPembaruanAsync(true);
                SegarkanKeteranganPembaruan();
                if (hasil != null && hasil.Galat == null && hasil.LebihBaru)
                    UpdateDialog.Tawarkan(_e, hasil);
                else if (hasil != null && hasil.Galat != null) AppState.Warn(Lang.T(hasil.Galat));
                else AppState.Info(Lang.T("Phoron {0} sudah versi terbaru.", AppInfo.Version));
            }
            finally { BtnCek.IsEnabled = true; }
        }

        void BtnRilis_Click(object sender, RoutedEventArgs e) { Shell.Open(Updater.HalamanRilis); }

        void BtnAdmin_Click(object sender, RoutedEventArgs e)
        {
            Program.RestartAsAdmin(Lang.T("Beberapa fungsi Phoron perlu hak Administrator."));
        }

        void BtnRoot_Click(object sender, RoutedEventArgs e) { Shell.Open(Paths.Root); }
        void BtnIni_Click(object sender, RoutedEventArgs e) { Shell.Open(Paths.SettingsFile); }

        void BtnDaftarHosts_Click(object sender, RoutedEventArgs e)
        {
            DaftarHosts.Jalankan(Window.GetWindow(this));
        }

        void BtnFolderCadangan_Click(object sender, RoutedEventArgs e)
        {
            Shell.Open(HostsFile.FolderCadangan);
        }

        /// <summary>
        /// Kembalikan berkas hosts ke salah satu cadangan.
        ///
        /// Yang paling berguna hampir selalu cadangan ASLI - keadaan sebelum
        /// Phoron pernah menyentuh berkas itu - jadi ia ditawarkan lebih dulu dan
        /// disebut apa adanya, bukan sekadar sebuah tanggal.
        /// </summary>
        void BtnPulihkanHosts_Click(object sender, RoutedEventArgs e)
        {
            var daftar = HostsFile.DaftarCadangan();
            if (daftar.Count == 0)
            {
                AppState.Info(Lang.T("Belum ada cadangan berkas hosts. Cadangan pertama dibuat sendiri saat Phoron menulis berkas hosts untuk pertama kalinya."));
                return;
            }

            var asli = daftar.FirstOrDefault(c => c.Asli);
            var pilihan = asli ?? daftar[0];
            var keterangan = asli != null
                ? Lang.T("cadangan asli, yaitu keadaan sebelum Phoron dipasang")
                : Lang.T("cadangan terbaru, {0}", pilihan.Waktu.ToString("d MMMM yyyy HH:mm"));

            if (!AppState.Ask(Lang.T("Kembalikan berkas hosts ke {0}?", keterangan)
                              + Environment.NewLine + Environment.NewLine
                              + pilihan.Nama + " (" + pilihan.Ukuran + " byte)"
                              + Environment.NewLine + Environment.NewLine
                              + Lang.T("Keadaan sekarang ikut dicadangkan lebih dulu, jadi langkah ini masih bisa dibatalkan. Cadangan lain ada di folder cadangan.")))
                return;

            // Lewat Engine: yang menulis hosts adalah daemon.
            var h = _e.PulihkanHosts(pilihan);
            if (h.Ok) AppState.Info(Lang.T("Berkas hosts dikembalikan dari {0}.", pilihan.Nama));
            else if (h.PerluAdmin) Program.RestartAsAdmin(Lang.T("Menyunting berkas hosts butuh hak Administrator."));
            else AppState.Warn(Lang.T("Gagal memulihkan: {0}", h.Galat));
        }

        void BtnBersihHosts_Click(object sender, RoutedEventArgs e)
        {
            if (!AppState.Ask(Lang.T("Hapus semua baris yang ditambahkan Phoron dari berkas hosts? Baris milik aplikasi lain tidak disentuh."))) return;
            var h = _e.BersihkanHosts();
            if (h.Ok) AppState.Info(Lang.T("Blok Phoron dibuang dari berkas hosts."));
            else if (h.PerluAdmin) Program.RestartAsAdmin(Lang.T("Menyunting berkas hosts butuh hak Administrator."));
            else AppState.Warn(Lang.T("Gagal: {0}", h.Galat));
        }
    }
}

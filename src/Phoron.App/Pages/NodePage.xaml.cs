using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Documents;
using Phoron.Core;
using Forms = System.Windows.Forms;

namespace Phoron.App.Pages
{
    public partial class NodePage : UserControl
    {
        readonly Engine _e = AppState.Engine;
        bool _mengisi;


        public class Baris
        {
            public string Nama { get; set; }
            public string Folder { get; set; }
            public string Kerangka { get; set; }
            public string Perintah { get; set; }
            public string Status { get; set; }
            public string Alamat { get; set; }
            public NodeApp App;
        }

        public NodePage()
        {
            InitializeComponent();
            // Dipasang di Loaded supaya selalu berpasangan dengan Unloaded:
            // halaman yang tidak pernah tampil tidak menerima Unloaded, jadi
            // langganan dari konstruktor akan bocor.
            Loaded += (s, ev) =>
            {
                Lepas();
                _e.Node.Output += OnOutput;
                _e.Node.StateChanged += OnState;
                _e.Node.UrlFound += OnUrl;
            };
            Unloaded += (s, ev) => Lepas();
            IsiNode();
            Isi();
        }

        void Lepas()
        {
            _e.Node.Output -= OnOutput;
            _e.Node.StateChanged -= OnState;
            _e.Node.UrlFound -= OnUrl;
        }

        // ------------------------------------------------------------- Tampilan

        void IsiNode()
        {
            var rows = new List<object>();
            // Entri pertama: Node dari PATH sistem. Itu yang dipakai orang di
            // terminal sehari-hari, jadi jadikan pilihan bakunya.
            rows.Add(new { Teks = Lang.T("Node dari PATH sistem"), Pkg = (BinPackage)null });
            foreach (var n in _e.Of(BinKind.Node))
                rows.Add(new { Teks = n.Id + "   —   " + n.SourceRoot, Pkg = n });
            CmbNode.ItemsSource = rows;
            CmbNode.DisplayMemberPath = "Teks";
            CmbNode.SelectedIndex = 0;
        }

        void Isi()
        {
            _mengisi = true;
            var terpilih = (Daftar.SelectedItem as Baris);
            var jalurTerpilih = terpilih != null ? terpilih.App.Path : null;

            // Urutan sama dengan Beranda dan menu baki: paling sering dijalankan
            // dulu. Hanya tampilan - _e.NodeAppsList (dan apps.ini) tetap
            // menurut urutan daftar, dan pilihan dipulihkan menurut folder,
            // jadi baris yang bergeser setelah dijalankan tetap terpilih.
            Daftar.ItemsSource = NodePemakaian.Urutkan(_e.NodeAppsList).Select(a => new Baris
            {
                Nama = a.DisplayName,
                Folder = a.Path,
                Kerangka = PackageJson.DetectFramework(a.Path),
                Perintah = (a.Manager == "yarn" ? a.Manager + " " : a.Manager + " run ") + a.Script,
                Status = _e.Node.IsRunning(a.Path) ? Lang.T("jalan")
                       : Directory.Exists(a.Path) ? Lang.T("berhenti") : Lang.T("folder hilang"),
                Alamat = _e.Node.UrlOf(a.Path) ?? "",
                App = a,
            }).ToList();

            if (jalurTerpilih != null)
                Daftar.SelectedItem = Daftar.Items.Cast<Baris>()
                    .FirstOrDefault(b => b.App.Path == jalurTerpilih);
            if (Daftar.SelectedItem == null && Daftar.Items.Count > 0) Daftar.SelectedIndex = 0;

            TxtInfo.Text = _e.NodeAppsList.Count == 0
                ? Lang.T("Belum ada proyek. Tekan \"Tambah proyek...\" lalu pilih folder yang berisi package.json - boleh di mana saja, tidak harus di dalam www.")
                : Lang.T("{0} proyek terdaftar. Klik ganda untuk menjalankan atau menghentikan.", _e.NodeAppsList.Count);
            _mengisi = false;
            SegarkanPilihan();
        }

        NodeApp Terpilih()
        {
            var b = Daftar.SelectedItem as Baris;
            return b != null ? b.App : null;
        }

        void SegarkanPilihan()
        {
            var a = Terpilih();
            var jalan = a != null && _e.Node.IsRunning(a.Path);
            BtnJalan.Content = Lang.T(jalan ? "Hentikan" : "Jalankan");
            BtnJalan.Appearance = jalan
                ? Wpf.Ui.Controls.ControlAppearance.Danger
                : Wpf.Ui.Controls.ControlAppearance.Primary;
            BtnJalan.IsEnabled = a != null;

            _mengisi = true;
            if (a != null)
            {
                var skrip = PackageJson.Scripts(a.Path);
                if (skrip.Count == 0) skrip.Add(a.Script);
                if (!skrip.Contains(a.Script)) skrip.Insert(0, a.Script);
                CmbSkrip.ItemsSource = skrip;
                CmbSkrip.SelectedItem = a.Script;
                TxtPort.Text = a.Port > 0 ? a.Port.ToString() : "";

                var rows = CmbNode.ItemsSource as List<object>;
                if (rows != null)
                {
                    var cocok = rows.FirstOrDefault(r =>
                    {
                        var pkg = r.GetType().GetProperty("Pkg").GetValue(r, null) as BinPackage;
                        return pkg != null && string.Equals(pkg.Id, a.NodeId, StringComparison.OrdinalIgnoreCase);
                    });
                    CmbNode.SelectedItem = cocok ?? rows[0];
                }
            }
            else CmbSkrip.ItemsSource = null;
            _mengisi = false;

            TxtJudulLog.Text = a == null ? Lang.T("Keluaran")
                             : Lang.T("Keluaran") + " - " + a.DisplayName;
            TampilkanLog(a != null ? a.Path : null);
        }

        /// <summary>
        /// Menggambar panel keluaran dengan warna per baris, memakai penggolong
        /// yang sama dengan panel Aktivitas di Beranda.
        ///
        /// FlowDocument yang dibuat lewat kode TIDAK mewarisi font dari
        /// RichTextBox-nya, dan perataan bawaannya Justify - itu yang membuat
        /// hurufnya membesar dan barisnya melar. Ketiganya disetel tegas supaya
        /// panel ini tetap terlihat seperti keluaran terminal.
        /// </summary>
        void TampilkanLog(string folder)
        {
            var dok = new FlowDocument
            {
                PagePadding = new Thickness(0),
                FontFamily = TxtLog.FontFamily,
                FontSize = TxtLog.FontSize,
                TextAlignment = TextAlignment.Left,
            };

            // Riwayatnya disimpan Engine.Node, jadi baris yang datang selagi
            // halaman ini tertutup tetap ada saat dibuka lagi.
            {
                foreach (var baris in _e.Node.Riwayat(folder))
                {
                    var par = new Paragraph { Margin = new Thickness(0) };
                    var run = new Run(baris);
                    // Kuas beku yang dipakai bersama panel Aktivitas - lihat KuasLog.
                    var jenis = LogWarna.Golongkan(baris);
                    var kuas = KuasLog.Untuk(jenis);
                    if (kuas != null)
                    {
                        run.Foreground = kuas;
                        if (KuasLog.Tebal(jenis)) run.FontWeight = FontWeights.SemiBold;
                    }
                    par.Inlines.Add(run);
                    dok.Blocks.Add(par);
                }
            }
            TxtLog.Document = dok;
            GulungKeBawah();
        }

        /// <summary>
        /// Selalu perlihatkan baris terbaru. Sekali panggil tidak cukup: saat
        /// halaman ini baru dibuat, kotaknya belum ditata sehingga belum ada
        /// yang bisa digulung - persis kekeliruan yang pernah terjadi di panel
        /// Aktivitas Beranda.
        /// </summary>
        void GulungKeBawah()
        {
            TxtLog.ScrollToEnd();
            Dispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.Loaded,
                                   new Action(() => TxtLog.ScrollToEnd()));
        }

        // -------------------------------------------------------------- Kejadian

        int _keluaranTertunda;

        /// <summary>
        /// Satu baris keluaran dari server pengembangan Node.
        ///
        /// Pemanggilnya utas pembaca keluaran proses itu, jadi ia TIDAK ditahan:
        /// Invoke di sini berarti setiap baris yang dicetak Vite atau Next
        /// menunggu utas layar selesai menggambar dulu.
        ///
        /// Barisnya sendiri harus masuk antrian satu per satu - tidak ada yang
        /// boleh hilang. Yang digabung penggambarannya: alat semacam ini
        /// mencetak puluhan baris sekaligus saat menyala, dan menggambar ulang
        /// seluruh panel untuk tiap barisnya hanya membuang kerja yang
        /// hasilnya tidak pernah sempat terlihat.
        /// </summary>
        void OnOutput(string folder, string baris)
        {
            Dispatcher.BeginInvoke(new Action(() =>
            {
                var a = Terpilih();
                if (a != null && string.Equals(a.Path, folder, StringComparison.OrdinalIgnoreCase))
                    MintaGambarUlang(folder);
            }));
        }

        /// <summary>
        /// Minta panel keluaran digambar ulang, sekali saja walau dimintai
        /// berkali-kali sebelum sempat menggambar.
        /// </summary>
        void MintaGambarUlang(string folder)
        {
            if (System.Threading.Interlocked.Exchange(ref _keluaranTertunda, 1) == 1) return;
            Dispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.Background,
                new Action(() =>
                {
                    System.Threading.Interlocked.Exchange(ref _keluaranTertunda, 0);
                    // Folder yang terpilih bisa sudah berganti selagi permintaan
                    // ini mengantre; yang digambar harus yang sedang dilihat.
                    var a = Terpilih();
                    if (a != null && string.Equals(a.Path, folder, StringComparison.OrdinalIgnoreCase))
                        TampilkanLog(folder);
                }));
        }

        void OnState(string folder, bool jalan) { Dispatcher.BeginInvoke(new Action(Isi)); }

        void OnUrl(string folder, string url)
        {
            // Peristiwa ini datang dari utas pembaca keluaran proyek Node, sama
            // seperti OnOutput - jadi ia juga tidak boleh ditahan.
            // Barisnya "Proyek X siap di ..." dicatat Engine, bukan di sini -
            // supaya tetap tercatat walau halaman ini sedang tidak terbuka.
            Dispatcher.BeginInvoke(new Action(Isi));
        }

        void Daftar_Changed(object sender, SelectionChangedEventArgs e)
        {
            if (_mengisi) return;
            SegarkanPilihan();
        }

        void Daftar_DoubleClick(object sender, RoutedEventArgs e) { BtnJalan_Click(sender, e); }

        void CmbSkrip_Changed(object sender, SelectionChangedEventArgs e)
        {
            if (_mengisi) return;
            var a = Terpilih();
            var s = CmbSkrip.SelectedItem as string;
            if (a == null || s == null) return;
            a.Script = s;
            NodeAppStore.SaveAll(_e.NodeAppsList);
            Isi();
        }

        void TxtPort_Lepas(object sender, RoutedEventArgs e)
        {
            if (_mengisi) return;
            var a = Terpilih();
            if (a == null) return;
            int port;
            var teks = (TxtPort.Text ?? "").Trim();
            if (teks.Length == 0) port = 0;
            else if (!int.TryParse(teks, out port) || port < 1 || port > 65535)
            {
                AppState.Warn(Lang.T("Port harus angka 1 sampai 65535, atau kosong."));
                TxtPort.Text = a.Port > 0 ? a.Port.ToString() : "";
                return;
            }
            if (port == a.Port) return;
            a.Port = port;
            NodeAppStore.SaveAll(_e.NodeAppsList);
        }

        void CmbNode_Changed(object sender, SelectionChangedEventArgs e)
        {
            if (_mengisi) return;
            var a = Terpilih();
            if (a == null || CmbNode.SelectedItem == null) return;
            var pkg = CmbNode.SelectedItem.GetType().GetProperty("Pkg")
                        .GetValue(CmbNode.SelectedItem, null) as BinPackage;
            a.NodeId = pkg != null ? pkg.Id : "";
            NodeAppStore.SaveAll(_e.NodeAppsList);
        }

        // ------------------------------------------------------------------ Aksi

        bool _menjalankan;

        async void BtnJalan_Click(object sender, RoutedEventArgs e)
        {
            var a = Terpilih();
            if (a == null || _menjalankan) return;
            if (_e.Node.IsRunning(a.Path)) { _e.Node.Stop(a.Path); return; }

            if (!PackageJson.HasNodeModules(a.Path)
                && !AppState.Ask(Lang.T("Folder node_modules belum ada di proyek ini, jadi perintahnya kemungkinan besar gagal.")
                                 + "\n\n" + Lang.T("Jalankan juga?"))) return;

            // Ditunggu tanpa memblokir layar: perintahnya bisa mengantre di
            // belakang aksi lain di daemon (lihat Engine.JalankanNodeAsync).
            _menjalankan = true;
            var tombol = sender as UIElement;
            if (tombol != null) tombol.IsEnabled = false;
            string err;
            try { err = await _e.JalankanNodeAsync(a); }
            finally
            {
                _menjalankan = false;
                if (tombol != null) tombol.IsEnabled = true;
            }
            if (err != null) { AppState.Warn(err); return; }
            Isi();
        }

        bool _memindai;

        /// <summary>
        /// Folder yang dipilih boleh proyeknya sendiri ATAU folder induknya.
        /// Berisi package.json (dan bukan monorepo): langsung ditambahkan
        /// seperti dulu. Selain itu isinya dipindai dan pengguna mencentang
        /// proyek mana saja yang masuk - sekali jalan untuk banyak proyek.
        /// </summary>
        async void BtnTambah_Click(object sender, RoutedEventArgs e)
        {
            if (_memindai) return;
            string folder;
            using (var dlg = new Forms.FolderBrowserDialog())
            {
                dlg.Description = Lang.T("Pilih folder proyek Node, atau folder induknya untuk memindai semua proyek di dalamnya");
                // Mulai dari induk proyek yang terakhir didaftarkan: proyek
                // baru biasanya tinggal bersebelahan dengan yang lama.
                var akhir = _e.NodeAppsList.LastOrDefault(a => Directory.Exists(a.Path));
                if (akhir != null)
                {
                    var induk = Path.GetDirectoryName(akhir.Path.TrimEnd('\\'));
                    if (!string.IsNullOrEmpty(induk)) dlg.SelectedPath = induk;
                }
                if (dlg.ShowDialog() != Forms.DialogResult.OK) return;
                folder = dlg.SelectedPath.Length > 3 ? dlg.SelectedPath.TrimEnd('\\') : dlg.SelectedPath;
            }

            if (PackageJson.LooksLikeNodeProject(folder) && !PackageJson.PunyaWorkspaces(folder))
            {
                TambahSatu(folder);
                return;
            }

            // Pemindaian dibatasi (NodePindai.BatasFolder) tapi tetap menyentuh
            // disk ribuan kali bila folder yang dipilih besar - jangan di utas layar.
            HasilPindai hasil;
            _memindai = true;
            var tombol = sender as UIElement;
            if (tombol != null) tombol.IsEnabled = false;
            System.Windows.Input.Mouse.OverrideCursor = System.Windows.Input.Cursors.Wait;
            try { hasil = await System.Threading.Tasks.Task.Run(() => NodePindai.Cari(folder)); }
            finally
            {
                System.Windows.Input.Mouse.OverrideCursor = null;
                if (tombol != null) tombol.IsEnabled = true;
                _memindai = false;
            }

            if (hasil.Proyek.Count == 0)
            {
                if (AppState.Ask(Lang.T("Tidak ditemukan proyek Node (package.json) di folder itu maupun di subfoldernya sampai {0} tingkat.", NodePindai.KedalamanBaku)
                                 + "\n\n" + Lang.T("Tetap tambahkan folder itu sendiri?")))
                    TambahSatu(folder, tanpaTanya: true);
                return;
            }

            var d = new PilihProyekNodeDialog(Window.GetWindow(this), folder, hasil, _e.NodeAppsList);
            if (d.ShowDialog() != true) return;
            TerapkanPilihan(d);
        }

        /// <summary>
        /// Tanpa memilih folder: folder induk dikumpulkan dari proyek yang sudah
        /// terdaftar, folder proyek PHP, dan folder dev yang lazim
        /// (NodePindai.AkarDeteksi), lalu dipindai sekaligus. Hanya proyek yang
        /// belum terdaftar yang ditawarkan.
        /// </summary>
        async void BtnDeteksi_Click(object sender, RoutedEventArgs e)
        {
            if (_memindai) return;
            var akar = NodePindai.AkarDeteksi(_e.NodeAppsList, _e.Profiles);
            if (akar.Count == 0)
            {
                AppState.Info(Lang.T("Belum ada petunjuk tempat proyek Node berada. Tambahkan satu proyek atau folder induknya lewat Tambah proyek, lalu Deteksi otomatis akan memeriksa folder di sekitarnya."));
                return;
            }

            HasilPindai hasil;
            var terdaftar = _e.NodeAppsList.ToList();
            _memindai = true;
            var tombol = sender as UIElement;
            if (tombol != null) tombol.IsEnabled = false;
            System.Windows.Input.Mouse.OverrideCursor = System.Windows.Input.Cursors.Wait;
            try { hasil = await System.Threading.Tasks.Task.Run(() => NodePindai.CariBanyak(akar, terdaftar)); }
            finally
            {
                System.Windows.Input.Mouse.OverrideCursor = null;
                if (tombol != null) tombol.IsEnabled = true;
                _memindai = false;
            }

            var daftarAkar = string.Join(", ", akar.ToArray());
            if (hasil.Proyek.Count == 0)
            {
                AppState.Info(Lang.T("Tidak ada proyek Node baru di {0}.", daftarAkar));
                return;
            }
            var d = new PilihProyekNodeDialog(Window.GetWindow(this), "", hasil, _e.NodeAppsList,
                Lang.T("Ditemukan {0} proyek Node yang belum terdaftar di {1}. Centang yang mau ditambahkan.",
                       hasil.Proyek.Count, daftarAkar));
            if (d.ShowDialog() != true) return;
            TerapkanPilihan(d);
        }

        void TerapkanPilihan(PilihProyekNodeDialog d)
        {
            string pertama = null;
            foreach (var p in d.Terpilih)
            {
                if (p.Pindahkan != null)
                {
                    // Hanya jalurnya yang diganti: skrip, port, dan pilihan Node
                    // proyek itu tetap seperti yang sudah disetel pengguna.
                    p.Pindahkan.Path = p.Temuan.Folder;
                }
                else if (!NodePindai.SudahTerdaftar(_e.NodeAppsList, p.Temuan.Folder))
                {
                    _e.NodeAppsList.Add(NodeApp.DariFolder(p.Temuan.Folder));
                }
                if (pertama == null) pertama = p.Temuan.Folder;
            }
            if (pertama == null) return;
            NodeAppStore.SaveAll(_e.NodeAppsList);
            Isi();
            Daftar.SelectedItem = Daftar.Items.Cast<Baris>()
                .FirstOrDefault(b => string.Equals(b.App.Path, pertama, StringComparison.OrdinalIgnoreCase));
        }

        void TambahSatu(string folder, bool tanpaTanya = false)
        {
            if (NodePindai.SudahTerdaftar(_e.NodeAppsList, folder))
            { AppState.Info(Lang.T("Folder itu sudah terdaftar.")); return; }
            if (!tanpaTanya && !PackageJson.LooksLikeNodeProject(folder)
                && !AppState.Ask(Lang.T("Tidak ada package.json di folder itu. Tetap tambahkan?"))) return;

            var app = NodeApp.DariFolder(folder);
            _e.NodeAppsList.Add(app);
            NodeAppStore.SaveAll(_e.NodeAppsList);
            Isi();
            Daftar.SelectedItem = Daftar.Items.Cast<Baris>()
                .FirstOrDefault(b => b.App.Path == app.Path);
        }

        void BtnHapus_Click(object sender, RoutedEventArgs e)
        {
            var a = Terpilih();
            if (a == null) return;
            if (!AppState.Ask(Lang.T("Hapus \"{0}\" dari daftar Phoron?", a.DisplayName)
                              + "\n\n" + Lang.T("Folder dan isinya TIDAK dihapus."))) return;
            if (_e.Node.IsRunning(a.Path)) _e.Node.Stop(a.Path);
            _e.NodeAppsList.Remove(a);
            NodeAppStore.SaveAll(_e.NodeAppsList);
            Isi();
        }

        void BtnBuka_Click(object sender, RoutedEventArgs e)
        {
            var a = Terpilih();
            if (a == null) return;
            var url = _e.Node.UrlOf(a.Path);
            if (url == null)
            {
                AppState.Info(Lang.T("Alamatnya belum terlihat di keluaran. Jalankan proyeknya dulu, lalu tunggu server pengembangan mencetak alamatnya."));
                return;
            }
            Shell.Open(url);
        }

        void BtnFolder_Click(object sender, RoutedEventArgs e)
        {
            var a = Terpilih();
            if (a != null) Shell.Open(a.Path);
        }

        void BtnTerminal_Click(object sender, RoutedEventArgs e)
        {
            var a = Terpilih();
            if (a == null) return;
            var env = _e.ToolEnv();
            var node = string.IsNullOrEmpty(a.NodeId) ? null : _e.Find(BinKind.Node, a.NodeId);
            if (node != null) env["PATH"] = node.Path + ";" + env["PATH"];
            Shell.OpenTerminal(_e.Settings.Terminal, a.Path, env);
        }

        void BtnInstall_Click(object sender, RoutedEventArgs e)
        {
            var a = Terpilih();
            if (a == null) return;
            // Dibuka di terminal, bukan dijalankan diam-diam: install bisa
            // memakan menit, kadang bertanya, dan keluarannya perlu dilihat utuh.
            var env = _e.ToolEnv();
            var node = string.IsNullOrEmpty(a.NodeId) ? null : _e.Find(BinKind.Node, a.NodeId);
            if (node != null) env["PATH"] = node.Path + ";" + env["PATH"];
            Shell.OpenTerminalWithCommand(_e.Settings.Terminal, a.Path, env,
                (a.Manager ?? "npm") + " install");
        }
    }
}

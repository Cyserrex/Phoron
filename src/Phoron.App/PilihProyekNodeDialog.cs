using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using Phoron.Core;

namespace Phoron.App
{
    /// <summary>
    /// Hasil pindai folder induk di halaman Node: daftar proyek yang bisa
    /// dicentang, lalu ditambahkan sekaligus.
    ///
    /// Tiga macam baris:
    /// - proyek baru: tercentang bila punya skrip dev/start (aplikasi), tidak
    ///   tercentang bila tidak (kemungkinan pustaka);
    /// - pindahan: proyek terdaftar yang foldernya hilang dan ditemukan lagi
    ///   di sini dengan nama sama - mencentangnya MENGGANTI jalur proyek lama,
    ///   bukan menambah proyek baru;
    /// - sudah terdaftar: tampil abu-abu, tidak bisa dicentang, supaya
    ///   pengguna tahu pemindaiannya memang melihat folder itu.
    /// </summary>
    public class PilihProyekNodeDialog : Window
    {
        public sealed class Pilihan
        {
            public TemuanNode Temuan;
            /// <summary>Bukan null = pindahkan proyek ini ke Temuan.Folder.</summary>
            public NodeApp Pindahkan;
            internal CheckBox Cek;
        }

        readonly List<Pilihan> _baris = new List<Pilihan>();
        readonly Wpf.Ui.Controls.Button _ok;

        public List<Pilihan> Terpilih
        {
            get { return _baris.Where(b => b.Cek != null && b.Cek.IsChecked == true).ToList(); }
        }

        /// <param name="akar">Folder induk yang dipindai; jalur di daftar ditampilkan relatif terhadapnya. Kosong = jalur penuh (Deteksi otomatis, banyak akar).</param>
        /// <param name="kepalaTeks">Kalimat pembuka pengganti; null = "Ditemukan N proyek di akar".</param>
        public PilihProyekNodeDialog(Window induk, string akar, HasilPindai hasil, IList<NodeApp> terdaftar,
                                     string kepalaTeks = null)
        {
            Title = Lang.T("Tambah proyek Node");
            Width = 720;
            Height = 520;
            MinHeight = 300;
            WindowStartupLocation = WindowStartupLocation.CenterOwner;
            ShowInTaskbar = false;
            if (induk != null) Owner = induk;
            // Lihat InputDialog: warna dari tema, bukan latar Mica induknya.
            SetResourceReference(BackgroundProperty, "ApplicationBackgroundBrush");
            SetResourceReference(ForegroundProperty, "TextFillColorPrimaryBrush");
            MainWindow.IkutiTemaBilahJudul(this);

            var akarRapi = akar.TrimEnd('\\');
            var pindahan = NodePindai.CocokkanFolderHilang(terdaftar, hasil.Proyek)
                .ToDictionary(p => p.Value, p => p.Key);

            var tata = new DockPanel { Margin = new Thickness(18) };

            var kepala = new TextBlock
            {
                Text = kepalaTeks ?? Lang.T("Ditemukan {0} proyek di {1}. Centang yang mau ditambahkan.", hasil.Proyek.Count, akar),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 0, 0, 10),
            };
            DockPanel.SetDock(kepala, Dock.Top);
            tata.Children.Add(kepala);

            if (hasil.Terpotong)
            {
                var potong = new TextBlock
                {
                    Text = Lang.T("Pemindaian dihentikan setelah {0} folder, jadi mungkin masih ada proyek yang terlewat. Pilih folder yang lebih spesifik untuk hasil lengkap.", NodePindai.BatasFolder),
                    TextWrapping = TextWrapping.Wrap,
                    Opacity = 0.8,
                    FontSize = 12,
                    Margin = new Thickness(0, 0, 0, 10),
                };
                DockPanel.SetDock(potong, Dock.Top);
                tata.Children.Add(potong);
            }

            // Proyek yang terlalu dalam tidak muncul di daftar; tanpa baris ini
            // daftar yang tampil terkesan lengkap padahal belum tentu.
            if (hasil.AdaLebihDalam && !hasil.Terpotong)
            {
                var dalam = new TextBlock
                {
                    Text = Lang.T("Folder yang lebih dalam dari {0} tingkat tidak diperiksa. Kalau ada proyek yang tidak muncul, pilih folder induknya langsung.", NodePindai.KedalamanBaku),
                    TextWrapping = TextWrapping.Wrap,
                    Opacity = 0.7,
                    FontSize = 12,
                    Margin = new Thickness(0, 0, 0, 10),
                };
                DockPanel.SetDock(dalam, Dock.Top);
                tata.Children.Add(dalam);
            }

            var tombol = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                HorizontalAlignment = HorizontalAlignment.Right,
                Margin = new Thickness(0, 14, 0, 0),
            };
            DockPanel.SetDock(tombol, Dock.Bottom);
            tata.Children.Add(tombol);

            var daftar = new StackPanel();
            // Yang terakhir aktif paling atas: di folder penuh proyek lama, yang
            // masih dikerjakan langsung terlihat tanpa menggulir.
            foreach (var t in NodePindai.UrutAktif(hasil.Proyek))
            {
                NodeApp lama;
                pindahan.TryGetValue(t, out lama);
                var sudah = lama == null && NodePindai.SudahTerdaftar(terdaftar, t.Folder);
                var p = new Pilihan { Temuan = t, Pindahkan = lama };
                _baris.Add(p);
                daftar.Children.Add(BuatBaris(p, akarRapi, sudah));
            }
            var gulung = new ScrollViewer
            {
                Content = daftar,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            };
            tata.Children.Add(gulung);

            _ok = new Wpf.Ui.Controls.Button
            {
                Appearance = Wpf.Ui.Controls.ControlAppearance.Primary,
                Margin = new Thickness(0, 0, 8, 0),
                IsDefault = true,
            };
            _ok.Click += (s, e) => { DialogResult = true; };
            var batal = new Wpf.Ui.Controls.Button { Content = Lang.T("Batalkan"), IsCancel = true };
            batal.Click += (s, e) => { DialogResult = false; };
            tombol.Children.Add(_ok);
            tombol.Children.Add(batal);

            Content = tata;
            SegarkanTombol();
        }

        UIElement BuatBaris(Pilihan p, string akar, bool sudahTerdaftar)
        {
            var t = p.Temuan;
            var rel = t.Folder.Length > akar.Length + 1
                      && t.Folder.StartsWith(akar + "\\", StringComparison.OrdinalIgnoreCase)
                ? t.Folder.Substring(akar.Length + 1)
                : t.Folder;

            string ket;
            if (p.Pindahkan != null)
                ket = Lang.T("pindahkan \"{0}\" ke sini (folder lamanya hilang: {1})", p.Pindahkan.DisplayName, p.Pindahkan.Path);
            else if (sudahTerdaftar)
                ket = Lang.T("sudah terdaftar");
            else if (!t.BisaDijalankan)
                ket = t.Skrip.Count == 0 ? Lang.T("tanpa skrip") : Lang.T("tanpa skrip dev/start, mungkin pustaka");
            else
                ket = string.Join(", ", t.Skrip.Take(4).ToArray());
            // Waktu aktif menjelaskan urutan dan kenapa butir lama tidak dicentang.
            ket += "  ·  " + NodePindai.TeksAktif(t.TerakhirAktif, DateTime.UtcNow);

            // Isi CheckBox dibungkus TextBlock: garis bawah di nama folder
            // (izin_keluar_peg) akan dimakan sebagai penanda tombol akses.
            var isi = new StackPanel();
            var judul = new TextBlock { TextWrapping = TextWrapping.Wrap };
            judul.Inlines.Add(new System.Windows.Documents.Run(rel) { FontWeight = FontWeights.SemiBold });
            if (!string.IsNullOrEmpty(t.Kerangka))
                judul.Inlines.Add(new System.Windows.Documents.Run("   " + t.Kerangka) { FontSize = 12 });
            isi.Children.Add(judul);
            isi.Children.Add(new TextBlock
            {
                Text = ket,
                FontSize = 12,
                Opacity = 0.7,
                TextWrapping = TextWrapping.Wrap,
            });

            var cek = new CheckBox
            {
                Content = isi,
                Margin = new Thickness(0, 0, 0, 8),
                VerticalContentAlignment = VerticalAlignment.Top,
            };
            if (sudahTerdaftar)
            {
                cek.IsChecked = true;
                cek.IsEnabled = false;
                cek.Opacity = 0.55;
                return cek;   // p.Cek tetap null: tidak ikut Terpilih
            }
            // Proyek yang tidak disentuh lebih dari NodePindai.HariMasihAktif hari
            // tetap tampil, hanya tidak dicentang: menambahkannya satu klik saja,
            // sedangkan membersihkan puluhan proyek mati dari daftar jauh lebih repot.
            cek.IsChecked = p.Pindahkan != null
                            || (t.BisaDijalankan && NodePindai.MasihAktif(t, DateTime.UtcNow));
            cek.Checked += (s, e) => SegarkanTombol();
            cek.Unchecked += (s, e) => SegarkanTombol();
            p.Cek = cek;
            return cek;
        }

        void SegarkanTombol()
        {
            if (_ok == null) return;
            var n = Terpilih.Count;
            _ok.Content = Lang.T("Tambahkan ({0})", n);
            _ok.IsEnabled = n > 0;
        }
    }
}

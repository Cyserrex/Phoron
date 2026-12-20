using System;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using Phoron.Core;

namespace Phoron.App
{
    /// <summary>
    /// Laporan masalah, dilihat dulu sebelum dikirim.
    ///
    /// Isinya bisa disunting karena halaman tujuannya publik, dan catatan galat
    /// memuat jalur folder serta nama proyek. Tidak ada yang terkirim dari sini:
    /// laporannya disalin ke papan klip, lalu halaman GitHub dibuka dan orangnya
    /// yang menempel dan menekan kirim.
    /// </summary>
    public class LaporanDialog : Window
    {
        readonly Masalah _masalah;
        readonly TextBox _cerita, _isi;
        readonly TextBlock _kabar;

        /// <summary>Laporannya sempat disalin atau dibuka di GitHub.</summary>
        public bool Dilaporkan { get; private set; }

        public LaporanDialog(Window induk, Masalah masalah, string isi)
        {
            _masalah = masalah;
            Title = Lang.T("Laporkan masalah");
            Width = 660;
            Height = 560;
            MinWidth = 460;
            MinHeight = 400;
            ShowInTaskbar = false;
            if (induk != null) { Owner = induk; WindowStartupLocation = WindowStartupLocation.CenterOwner; }
            else WindowStartupLocation = WindowStartupLocation.CenterScreen;
            // Lihat InputDialog: warna dari tema, bukan latar Mica induknya.
            SetResourceReference(BackgroundProperty, "ApplicationBackgroundBrush");
            SetResourceReference(ForegroundProperty, "TextFillColorPrimaryBrush");
            MainWindow.IkutiTemaBilahJudul(this);

            var kisi = new Grid { Margin = new Thickness(18) };
            for (int i = 0; i < 7; i++)
                kisi.RowDefinitions.Add(new RowDefinition
                {
                    Height = i == 4 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto,
                });

            Taruh(kisi, 0, new TextBlock
            {
                Text = Lang.T("Laporan ini dikirim lewat halaman GitHub Phoron dan bisa dibaca siapa saja. Periksa isinya, lalu hapus bagian yang tidak ingin Anda bagikan, misalnya nama proyek."),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 0, 0, 14),
            });

            Taruh(kisi, 1, Label(Lang.T("Apa yang sedang Anda kerjakan saat itu? (boleh dikosongkan)")));
            _cerita = new TextBox
            {
                AcceptsReturn = true,
                TextWrapping = TextWrapping.Wrap,
                MinLines = 2,
                MaxLines = 4,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                Margin = new Thickness(0, 0, 0, 12),
            };
            Taruh(kisi, 2, _cerita);

            Taruh(kisi, 3, Label(Lang.T("Isi laporan (bisa disunting)")));
            _isi = new TextBox
            {
                Text = isi,
                AcceptsReturn = true,
                TextWrapping = TextWrapping.NoWrap,
                FontFamily = new FontFamily("Consolas"),
                FontSize = 12,
                VerticalContentAlignment = VerticalAlignment.Top,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            };
            // Dicari uji asap antarmuka (UjiAsapUi).
            AutomationProperties.SetAutomationId(_isi, "TxtIsiLaporan");
            Taruh(kisi, 4, _isi);

            _kabar = new TextBlock
            {
                TextWrapping = TextWrapping.Wrap,
                FontWeight = FontWeights.SemiBold,
                Margin = new Thickness(0, 12, 0, 0),
                Visibility = Visibility.Collapsed,
            };
            Taruh(kisi, 5, _kabar);

            var tombol = new WrapPanel
            {
                HorizontalAlignment = HorizontalAlignment.Right,
                Margin = new Thickness(0, 14, 0, 0),
            };
            var buka = new Wpf.Ui.Controls.Button
            {
                Content = Lang.T("Salin dan buka GitHub"),
                Appearance = Wpf.Ui.Controls.ControlAppearance.Primary,
                Margin = new Thickness(0, 0, 8, 0),
            };
            buka.Click += (s, e) =>
            {
                if (!Salin()) return;
                Shell.Open(LaporanMasalah.Alamat(LaporanMasalah.Judul(_masalah)));
                Kabarkan(Lang.T("Laporan sudah disalin. Di halaman GitHub yang terbuka, tempel dengan Ctrl+V lalu kirim (perlu akun GitHub)."));
            };
            var salin = new Wpf.Ui.Controls.Button { Content = Lang.T("Salin saja"), Margin = new Thickness(0, 0, 8, 0) };
            salin.Click += (s, e) => { if (Salin()) Kabarkan(Lang.T("Laporan sudah disalin ke papan klip.")); };
            var tutup = new Wpf.Ui.Controls.Button { Content = Lang.T("Tutup"), IsCancel = true };
            tutup.Click += (s, e) => Close();
            tombol.Children.Add(buka);
            tombol.Children.Add(salin);
            tombol.Children.Add(tutup);
            Taruh(kisi, 6, tombol);

            Content = kisi;
            Loaded += (s, e) => _cerita.Focus();
        }

        static void Taruh(Grid kisi, int baris, UIElement isi)
        {
            Grid.SetRow(isi, baris);
            kisi.Children.Add(isi);
        }

        static TextBlock Label(string teks)
        {
            return new TextBlock
            {
                Text = teks,
                FontWeight = FontWeights.SemiBold,
                FontSize = 12,
                Opacity = 0.8,
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 0, 0, 4),
            };
        }

        bool Salin()
        {
            var cerita = (_cerita.Text ?? "").Trim();
            var teks = (cerita.Length > 0
                           ? "### Yang sedang dikerjakan" + Environment.NewLine + cerita + Environment.NewLine + Environment.NewLine
                           : "") + _isi.Text;
            try { Clipboard.SetText(teks); }
            catch (Exception ex) { AppState.Warn(Lang.T("Gagal menyalin: {0}", ex.Message)); return false; }
            Dilaporkan = true;
            return true;
        }

        void Kabarkan(string teks)
        {
            _kabar.Text = teks;
            _kabar.Visibility = Visibility.Visible;
        }

        /// <summary>
        /// Susun laporan untuk <paramref name="masalah"/> (null = tanpa catatan
        /// galat) lalu tampilkan. True bila laporannya jadi disalin.
        /// </summary>
        public static bool Buka(Window induk, Engine e, Masalah masalah)
        {
            var d = new LaporanDialog(induk, masalah,
                LaporanMasalah.Susun(LaporanMasalah.InfoVersi(e), masalah, e.Riwayat()));
            d.ShowDialog();
            return d.Dilaporkan;
        }

        /// <summary>
        /// Jendela yang pantas menaungi dialog: yang sedang aktif, atau jendela
        /// utama. Null bila jendela utama dikecilkan - dialog milik jendela yang
        /// dikecilkan ikut tidak terlihat, dan galatnya tidak terbaca siapa pun.
        /// </summary>
        internal static Window IndukSekarang()
        {
            var app = Application.Current;
            if (app == null) return null;
            // Jendela yang dikecilkan masih bisa mengaku IsActive, jadi keduanya
            // disaring dengan syarat yang sama.
            Func<Window, bool> terlihat = w => w.IsVisible && w.WindowState != WindowState.Minimized;
            return app.Windows.OfType<Window>().FirstOrDefault(w => w.IsActive && terlihat(w))
                   ?? (app.MainWindow != null && terlihat(app.MainWindow) ? app.MainWindow : null);
        }
    }
}

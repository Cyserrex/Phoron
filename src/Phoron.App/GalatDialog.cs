using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using Phoron.Core;

namespace Phoron.App
{
    /// <summary>
    /// Kotak galat dengan jalan untuk melaporkannya: galat di utas layar
    /// (App.TanganiLayar) dan daemon yang berhenti (Pengendali.JelaskanPanik).
    ///
    /// Kotak pesan Windows tidak bisa memuat tombol sendiri, jadi ini jendela
    /// WPF. Ia bisa tampil justru ketika ada yang rusak di WPF: pemanggilnya
    /// wajib punya cadangan MessageBox bila jendela ini sendiri gagal dibuka.
    /// </summary>
    public class GalatDialog : Window
    {
        /// <summary>Pengguna memilih menutup Phoron.</summary>
        public bool TutupPhoron { get; private set; }

        /// <param name="akibat">Apa artinya bagi layanan dan jendela Phoron.</param>
        /// <param name="jalur">Berkas catatannya, atau null bila tidak ada.</param>
        /// <param name="bisaLanjut">False bila Phoron pasti ditutup sesudah kotak ini.</param>
        public GalatDialog(Window induk, string judul, string pesan, string akibat, string jalur, bool bisaLanjut)
        {
            Title = "Phoron";
            Width = 520;
            SizeToContent = SizeToContent.Height;
            ResizeMode = ResizeMode.NoResize;
            ShowInTaskbar = induk == null;
            if (induk != null) { Owner = induk; WindowStartupLocation = WindowStartupLocation.CenterOwner; }
            else WindowStartupLocation = WindowStartupLocation.CenterScreen;
            // Lihat InputDialog: warna dari tema, bukan latar Mica induknya.
            SetResourceReference(BackgroundProperty, "ApplicationBackgroundBrush");
            SetResourceReference(ForegroundProperty, "TextFillColorPrimaryBrush");
            MainWindow.IkutiTemaBilahJudul(this);

            var isi = new StackPanel { Margin = new Thickness(18) };
            isi.Children.Add(new TextBlock
            {
                Text = judul,
                FontSize = 16,
                FontWeight = FontWeights.SemiBold,
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 0, 0, 8),
            });
            // Pesan galat bisa sangat panjang (kueri SQL, keluaran proses);
            // tombolnya harus tetap terlihat.
            isi.Children.Add(new ScrollViewer
            {
                MaxHeight = 160,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                Content = new TextBlock { Text = pesan, TextWrapping = TextWrapping.Wrap },
            });
            isi.Children.Add(new TextBlock
            {
                Text = akibat,
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 12, 0, 0),
            });
            if (jalur != null)
                isi.Children.Add(new TextBlock
                {
                    Text = Lang.T("Rincian: {0}", jalur),
                    TextWrapping = TextWrapping.Wrap,
                    FontSize = 12,
                    Opacity = 0.7,
                    Margin = new Thickness(0, 4, 0, 0),
                });

            var tombol = new WrapPanel
            {
                HorizontalAlignment = HorizontalAlignment.Right,
                Margin = new Thickness(0, 16, 0, 0),
            };
            // Esc, Enter, dan tombol X jendela semuanya berarti lanjut: menutup
            // Phoron harus pilihan yang disengaja.
            if (bisaLanjut)
            {
                var lanjut = new Wpf.Ui.Controls.Button
                {
                    Content = Lang.T("Lanjutkan"),
                    Appearance = Wpf.Ui.Controls.ControlAppearance.Primary,
                    IsDefault = true,
                    IsCancel = true,
                    Margin = new Thickness(0, 0, 8, 0),
                };
                lanjut.Click += (s, e) => Close();
                tombol.Children.Add(lanjut);
            }

            var mesin = AppState.Engine;
            if (jalur != null && mesin != null)
            {
                var lapor = new Wpf.Ui.Controls.Button { Content = Lang.T("Laporkan masalah"), Margin = new Thickness(0, 0, 8, 0) };
                lapor.Click += (s, e) =>
                {
                    var masalah = LaporanMasalah.Semua(TimeSpan.FromDays(1)).FirstOrDefault(
                        m => string.Equals(m.Jalur, jalur, StringComparison.OrdinalIgnoreCase));
                    if (LaporanDialog.Buka(this, mesin, masalah)) LaporanMasalah.Tandai(jalur);
                };
                tombol.Children.Add(lapor);
            }

            var tutup = new Wpf.Ui.Controls.Button { Content = Lang.T("Tutup Phoron"), IsCancel = !bisaLanjut };
            tutup.Click += (s, e) => { TutupPhoron = true; Close(); };
            tombol.Children.Add(tutup);
            isi.Children.Add(tombol);

            Content = isi;
        }
    }
}

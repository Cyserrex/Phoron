using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using Phoron.Core;

namespace Phoron.App
{
    /// <summary>
    /// Daftar centang folder proyek hasil Deteksi.FolderProyekBelumTerdaftar.
    ///
    /// Semua tercentang sejak awal: tiap butir sudah disaring (ada di disk,
    /// belum terdaftar), jadi yang paling sering diinginkan memang semuanya.
    /// Tetap berupa daftar centang, bukan tombol "tambahkan semua", karena
    /// XAMPP dan Laragon yang sama-sama terpasang bisa berisi folder bernama
    /// sama - dan pengguna yang tahu mana yang masih dipakai.
    /// </summary>
    public class PilihFolderProyekDialog : Window
    {
        readonly List<KeyValuePair<Deteksi.FolderProyek, CheckBox>> _baris =
            new List<KeyValuePair<Deteksi.FolderProyek, CheckBox>>();
        readonly Wpf.Ui.Controls.Button _ok;

        public List<string> Terpilih
        {
            get { return _baris.Where(b => b.Value.IsChecked == true).Select(b => b.Key.Jalur).ToList(); }
        }

        public PilihFolderProyekDialog(Window induk, string namaProfil, IList<Deteksi.FolderProyek> temuan)
        {
            Title = Lang.T("Folder proyek ditemukan");
            Width = 560;
            SizeToContent = SizeToContent.Height;
            ResizeMode = ResizeMode.NoResize;
            WindowStartupLocation = WindowStartupLocation.CenterOwner;
            ShowInTaskbar = false;
            if (induk != null) Owner = induk;
            // Lihat InputDialog: warna dari tema, bukan latar Mica induknya.
            SetResourceReference(BackgroundProperty, "ApplicationBackgroundBrush");
            SetResourceReference(ForegroundProperty, "TextFillColorPrimaryBrush");
            MainWindow.IkutiTemaBilahJudul(this);

            var isi = new StackPanel { Margin = new Thickness(18) };
            isi.Children.Add(new TextBlock
            {
                Text = Lang.T("Centang folder yang mau ditambahkan ke profil \"{0}\". Folder tambahan diletakkan di bawah, jadi akar utama (http://localhost) tidak berubah.", namaProfil),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 0, 0, 12),
            });

            foreach (var t in temuan)
            {
                var teks = new StackPanel();
                teks.Children.Add(new TextBlock { Text = t.Jalur, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap });
                teks.Children.Add(new TextBlock { Text = t.Sumber, FontSize = 12, Opacity = 0.7 });
                // Isi dibungkus TextBlock: garis bawah di jalur dimakan sebagai
                // penanda tombol akses kalau dipasang langsung sebagai Content.
                var cek = new CheckBox
                {
                    Content = teks,
                    IsChecked = true,
                    Margin = new Thickness(0, 0, 0, 8),
                    VerticalContentAlignment = VerticalAlignment.Top,
                };
                cek.Checked += (s, e) => SegarkanTombol();
                cek.Unchecked += (s, e) => SegarkanTombol();
                _baris.Add(new KeyValuePair<Deteksi.FolderProyek, CheckBox>(t, cek));
                isi.Children.Add(cek);
            }

            var tombol = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                HorizontalAlignment = HorizontalAlignment.Right,
                Margin = new Thickness(0, 10, 0, 0),
            };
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
            isi.Children.Add(tombol);

            Content = isi;
            SegarkanTombol();
        }

        void SegarkanTombol()
        {
            var n = Terpilih.Count;
            _ok.Content = Lang.T("Tambahkan ({0})", n);
            _ok.IsEnabled = n > 0;
        }
    }
}

using System;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Threading;
using Phoron.App.Pages;
using Phoron.Core;

namespace Phoron.App
{
    /// <summary>
    /// Pemilik umur UI: sinyal antarproses, sambungan ke daemon, dan jalur
    /// keluar. Semuanya dulu menumpang di MainWindow.
    ///
    /// Sejak 1.43 UI hanya klien phorond: ikon baki, Apache, MySQL, dan proyek
    /// Node milik daemon. Menutup jendela MENYEMBUNYIKANNYA selama
    /// <see cref="BatasTersembunyi"/>, lalu UI keluar; layanannya tetap berjalan
    /// di daemon. Selama tersembunyi halaman sudah dilepas dan working set
    /// dipangkas, jadi RAM fisiknya kecil, sedangkan membuka lagi dari baki
    /// tidak perlu menunggu .NET, WPF, dan JIT dari nol (~1 detik). Ikon baki,
    /// pendengar akhir sesi Windows, dan sinyal Phoron.KeluarSekarang yang dulu
    /// dipegang di sini kini milik daemon - kalau UI ikut menunggu sinyal itu,
    /// sinyal dari pemasang bisa jatuh ke UI dan daemon tidak pernah berhenti.
    /// </summary>
    internal sealed class Pengendali
    {
        public static Pengendali Ini { get; private set; }

        readonly Engine _engine;
        MainWindow _jendela;

        /// <summary>Jalur keluar sudah dimulai; jendela yang tertutup sesudahnya tidak perlu ditangani lagi.</summary>
        bool _keluar;
        bool _sudahBeres;

        // Letak jendela terakhir, supaya jendela yang dibuat ulang muncul di
        // tempat dan ukuran yang sama.
        Rect? _letak;
        WindowState _keadaan = WindowState.Normal;
        string _tab;

        /// <summary>Ada jendela Phoron, terlihat maupun tersembunyi.</summary>
        bool AdaJendela { get { return _jendela != null; } }

        /// <summary>Ada jendela Phoron dan sedang terlihat.</summary>
        bool JendelaTerlihat { get { return _jendela != null && _jendela.IsVisible; } }

        /// <summary>
        /// Lama jendela yang ditutup tetap hidup tersembunyi sebelum UI keluar.
        /// Pola yang dilayani: tutup, lalu buka lagi tak lama kemudian. Yang
        /// lama tidak dibuka kembali ke keadaan 1.43: tanpa proses UI sama sekali.
        /// </summary>
        public static readonly TimeSpan BatasTersembunyi = TimeSpan.FromMinutes(10);

        /// <summary>
        /// Jeda sebelum working set dipangkas: halaman yang dilepas dan
        /// finalizer-nya sempat beres dulu, dan menutup-lalu-langsung-membuka
        /// tidak membayar pemangkasan yang sia-sia.
        /// </summary>
        static readonly TimeSpan JedaPangkas = TimeSpan.FromSeconds(3);

        DispatcherTimer _batasTersembunyi;
        DispatcherTimer _pangkas;
        readonly PenjagaMacet _penjaga;

        System.Threading.EventWaitHandle _sinyalTampil;
        System.Threading.RegisteredWaitHandle _daftarTampil;

        public Pengendali(Engine engine)
        {
            _engine = engine;
            _penjaga = new PenjagaMacet(engine, Application.Current.Dispatcher, SegarkanBeranda);
            Ini = this;
        }

        /// <summary>Jendela yang sedang terbuka, atau null.</summary>
        public MainWindow Jendela { get { return _jendela; } }

        public void Mulai()
        {
            AppState.Init(_engine);
            // Bahasa disetel SEBELUM halaman mana pun dibuat: penerjemahnya
            // bekerja saat XAML dimuat, jadi halaman yang terlanjur dibuat
            // dengan bahasa lama tidak akan berubah sendiri.
            Lang.Pakai(_engine.Settings.Bahasa);
            MainWindow.TerapkanTema(_engine.Settings.Tema);
            // Dilanggan di SINI, bukan di jendela: jendela yang melanggan
            // peristiwa Engine ikut dipegang Engine seumur hidup, dan tidak
            // pernah bisa dibuang.
            //
            // BeginInvoke, bukan Invoke: penyegaran hanya membaca keadaan lalu
            // menggambar ulang, jadi utas pembaca pipe tidak perlu menunggunya.
            _engine.Services.StateChanged += (kind, state) =>
                Application.Current.Dispatcher.BeginInvoke(new Action(SegarkanStatus));
            PasangKabarDaemon();
            _engine.Reload();

            PasangSinyalTampil();
            // Jalur keluar mana pun - termasuk Application.Shutdown() langsung -
            // tetap melepas sambungan ke daemon dan sinyal antarproses.
            Application.Current.Exit += (s, e) => { _keluar = true; Bereskan(); };
            // Log off/restart: WPF menutup semua jendela. Penanda ini membuat
            // Closing tidak mencoba menyembunyikan jendela di tengah jalan itu.
            Application.Current.SessionEnding += (s, e) => { if (!e.Cancel) _keluar = true; };

            Tampilkan();
            SegarkanStatus();

            // Sesudah jendela tampil: pengecekan rilis tidak boleh menahan
            // jendela muncul.
            Application.Current.Dispatcher.BeginInvoke(DispatcherPriority.Loaded,
                new Action(async () => await MulaiAsync()));
        }

        async Task MulaiAsync()
        {
            try { await MulaiIntiAsync(); }
            catch (Exception ex)
            {
                // Kait dispatcher juga menangkap ini, tapi kegagalan saat MEMULAI
                // pantas menyebut langkahnya sendiri.
                var jalur = Crash.Tulis(ex, "saat memulai Phoron", _engine.Riwayat());
                _engine.Say("Gagal memulai: " + ex.Message);
                AppState.Warn(Lang.T("Phoron gagal menyiapkan konfigurasinya.") + Environment.NewLine
                              + Environment.NewLine + ex.Message
                              + (jalur != null ? Environment.NewLine + Environment.NewLine
                                                 + Lang.T("Rincian: {0}", jalur) : ""));
            }
        }

        async Task MulaiIntiAsync()
        {
            // Config ditulis dan layanan dinyalakan daemon saat IA mulai, bukan
            // setiap kali jendela dibuka.
            SegarkanStatus();

            // Daemon atau UI yang mati tanpa sempat mencatat apa pun: Windows
            // mencatatnya. Hasilnya juga baris di panel Perhatian, bukan dialog.
            try
            {
                var mati = await Task.Run(() => KematianMendadak.Periksa(
                    Autostart.ExePath, Phoron.Core.Jarak.ModeDaemon.JalurDaemon));
                if (mati.Count > 0) SegarkanBeranda();
            }
            catch { /* catatan lama bukan alasan aplikasi gagal dibuka */ }

            // Pengecekan rilis tanpa kotak pesan. Hasilnya muncul sebagai baris
            // di panel Perhatian, bukan dialog yang menghadang pekerjaan orang
            // begitu jendela terbuka.
            try
            {
                var hasil = await _engine.CekPembaruanAsync(false);
                if (hasil != null) SegarkanBeranda();
            }
            catch { /* tidak ada internet bukan alasan aplikasi gagal dibuka */ }
        }

        /// <summary>Gambar ulang Beranda bila sedang terbuka.</summary>
        void SegarkanBeranda()
        {
            var dash = _jendela != null ? _jendela.Host.Content as DashboardPage : null;
            if (dash != null) dash.RefreshState();
        }

        // --------------------------------------------------------------- Jendela

        /// <summary>Munculkan jendela; dibuat baru bila sedang tidak ada.</summary>
        public void Tampilkan() { Tampilkan(null); }

        /// <summary>
        /// Munculkan jendela di tab tertentu (null = tab terakhir).
        ///
        /// Satu jendela utama saja. Panel ringkas terpisah sempat dicoba di
        /// 1.41.0 dan dibuang: untuk mengatur apa pun orang tetap harus membuka
        /// jendela lengkap, jadi panel itu menambah satu langkah, bukan
        /// mengurangi. Yang dijaga sekarang ukuran jendela ini - lihat UkuranAwal.
        /// </summary>
        public void Tampilkan(string tab)
        {
            if (_keluar) return;
            if (!string.IsNullOrEmpty(tab)) _tab = tab;

            if (_jendela == null)
            {
                var w = new MainWindow(_engine, _tab);
                if (_letak.HasValue)
                {
                    w.WindowStartupLocation = WindowStartupLocation.Manual;
                    w.Left = _letak.Value.Left;
                    w.Top = _letak.Value.Top;
                    w.Width = _letak.Value.Width;
                    w.Height = _letak.Value.Height;
                    // Disetel sebelum Show: jendela yang dimaksimalkan tetap
                    // ingat ukuran normalnya dari Left/Top/Width/Height di atas.
                    w.WindowState = _keadaan;
                }
                else UkuranAwal(w);
                w.Closing += (s, e) =>
                {
                    if (e.Cancel) return;
                    _letak = w.RestoreBounds.IsEmpty ? (Rect?)null : w.RestoreBounds;
                    // Jendela yang ditutup saat sedang dikecilkan dibuka lagi
                    // dalam ukuran normal - dibuka dalam keadaan kecil sama
                    // dengan tidak dibuka.
                    _keadaan = w.WindowState == WindowState.Maximized ? WindowState.Maximized : WindowState.Normal;
                    _tab = w.TagAktif;
                    SimpanUkuran(_letak);
                    // Bukan jalur keluar (tombol Keluar, daemon berpamitan, batas
                    // waktu, akhir sesi): jendela disembunyikan, bukan dibuang.
                    // Halamannya sudah dilepas MainWindow.OnClosing, jadi isian
                    // yang sedang diketik tetap tersimpan lewat LostFocus.
                    if (!_keluar)
                    {
                        e.Cancel = true;
                        Sembunyikan(w);
                    }
                };
                w.Closed += (s, e) => JendelaTertutup(w);
                _jendela = w;
                // WPF menjadikan jendela PERTAMA yang dibuat sebagai MainWindow
                // bila belum ada. Tanpa penetapan ini, sesudah jendela utama
                // dibuang, kotak dialog berikutnya - InputDialog, unduhan -
                // diam-diam menjadi "MainWindow" aplikasi.
                Application.Current.MainWindow = w;
                w.Show();
                _penjaga.Jalan();
                SegarkanStatus();
            }
            else if (!_jendela.IsVisible)
            {
                // Jendela yang tersembunyi dipakai lagi: halamannya dibuat ulang
                // (dilepas saat ditutup) dan statusnya disegarkan, karena
                // selama tersembunyi panel status tidak digambar ulang.
                HentikanTimerTersembunyi();
                _jendela.PulihkanHalaman(_tab);
                _jendela.Majukan();
                _penjaga.Jalan();
                SegarkanStatus();
                return;
            }
            else if (!string.IsNullOrEmpty(tab)) _jendela.GoTo(tab);
            _jendela.Majukan();
        }

        /// <summary>
        /// Sembunyikan jendela yang ditutup. UI keluar sendiri sesudah
        /// <see cref="BatasTersembunyi"/> bila tidak dibuka lagi.
        /// </summary>
        void Sembunyikan(MainWindow w)
        {
            w.Hide();
            _penjaga.Jeda();
            HentikanTimerTersembunyi();
            _batasTersembunyi = new DispatcherTimer { Interval = BatasTersembunyi };
            _batasTersembunyi.Tick += (s, e) =>
            {
                if (JendelaTerlihat) { HentikanTimerTersembunyi(); return; }
                // Kotak dialog yang masih terbuka (unduhan, pembaruan) menahan
                // UI: keluar di tengahnya memutus pekerjaan yang sedang dilihat
                // orang. Timer tetap berjalan dan memeriksa lagi nanti.
                if (Application.Current.Windows.OfType<Window>().Any(x => x != _jendela && x.IsVisible)) return;
                HentikanTimerTersembunyi();
                KeluarUi();
            };
            _batasTersembunyi.Start();

            _pangkas = new DispatcherTimer { Interval = JedaPangkas };
            _pangkas.Tick += (s, e) =>
            {
                _pangkas.Stop();
                if (!JendelaTerlihat && !_keluar) PangkasMemori();
            };
            _pangkas.Start();
        }

        void HentikanTimerTersembunyi()
        {
            if (_batasTersembunyi != null) { _batasTersembunyi.Stop(); _batasTersembunyi = null; }
            if (_pangkas != null) { _pangkas.Stop(); _pangkas = null; }
        }

        /// <summary>
        /// Kembalikan memori jendela yang tersembunyi ke Windows: sampah
        /// halaman yang dilepas dikumpulkan, lalu working set dikosongkan.
        /// Halaman memori yang keluar masuk ke daftar standby, jadi saat
        /// jendela dibuka lagi kebanyakan kembali tanpa membaca disk.
        /// </summary>
        static void PangkasMemori()
        {
            try
            {
                GC.Collect();
                GC.WaitForPendingFinalizers();
                GC.Collect();
                SetProcessWorkingSetSize(GetCurrentProcess(), new IntPtr(-1), new IntPtr(-1));
            }
            catch { /* penghematan, bukan kewajiban */ }
        }

        [DllImport("kernel32.dll")]
        static extern IntPtr GetCurrentProcess();

        [DllImport("kernel32.dll")]
        [return: MarshalAs(UnmanagedType.Bool)]
        static extern bool SetProcessWorkingSetSize(IntPtr proses, IntPtr minimum, IntPtr maksimum);

        /// <summary>
        /// Ukuran pertama jendela lengkap: yang terakhir dipakai orang (phoron.ini),
        /// atau 960x640 - tapi tidak pernah lebih dari 70% lebar dan 82% tinggi
        /// layar. Dulu 1120x740 tetap, yang di layar 1366x768 nyaris memenuhi layar.
        /// </summary>
        /// <summary>
        /// Ukuran bawaan untuk layar ini: 1040x660, tapi tidak lebih dari sekitar
        /// 80% x 88% area kerja - di layar 1366x768 itu 1040x640.
        /// </summary>
        static Size UkuranBawaan(Rect area)
        {
            return new Size(Math.Min(1040, area.Width * 0.80), Math.Min(660, area.Height * 0.88));
        }

        /// <summary>
        /// Ukuran bawaan versi 1.41 (960x640, paling besar 70% x 82%). Versi itu
        /// menyimpan ukuran setiap kali jendela ditutup, walau orangnya tidak
        /// pernah mengubahnya, sehingga ukuran lama ikut "terkunci". Nilai yang
        /// persis sama dengan bawaan lama dianggap tidak pernah diatur.
        /// </summary>
        static bool BawaanLama(int lebar, int tinggi, Rect area)
        {
            return Mirip(lebar, Math.Min(960, area.Width * 0.70)) && Mirip(tinggi, Math.Min(640, area.Height * 0.82));
        }

        static bool Mirip(double a, double b) { return Math.Abs(a - b) <= 2; }

        void UkuranAwal(MainWindow w)
        {
            var area = SystemParameters.WorkArea;
            var s = _engine.Settings;
            var bawaan = UkuranBawaan(area);
            bool tersimpan = s.JendelaLebar > 0 && s.JendelaTinggi > 0
                             && !BawaanLama(s.JendelaLebar, s.JendelaTinggi, area);
            double lebar = tersimpan ? s.JendelaLebar : bawaan.Width;
            double tinggi = tersimpan ? s.JendelaTinggi : bawaan.Height;
            w.Width = Math.Max(w.MinWidth, Math.Min(lebar, area.Width));
            w.Height = Math.Max(w.MinHeight, Math.Min(tinggi, area.Height));
        }

        void SimpanUkuran(Rect? letak)
        {
            if (!letak.HasValue || _engine.Settings == null) return;
            var lebar = (int)Math.Round(letak.Value.Width);
            var tinggi = (int)Math.Round(letak.Value.Height);
            // Hanya ukuran yang memang diubah orangnya yang disimpan. Ukuran
            // bawaan dicatat 0, jadi bawaan versi berikutnya tetap berlaku.
            var bawaan = UkuranBawaan(SystemParameters.WorkArea);
            if (Mirip(lebar, bawaan.Width) && Mirip(tinggi, bawaan.Height)) { lebar = 0; tinggi = 0; }
            if (lebar == _engine.Settings.JendelaLebar && tinggi == _engine.Settings.JendelaTinggi) return;
            _engine.Settings.JendelaLebar = lebar;
            _engine.Settings.JendelaTinggi = tinggi;
            try { _engine.Settings.Save(); } catch { /* ukuran jendela kenyamanan, bukan data */ }
        }

        void JendelaTertutup(Window w)
        {
            if (_jendela == w) _jendela = null;
            if (Application.Current != null && Application.Current.MainWindow == w)
                Application.Current.MainWindow = null;

            // Ditunda: Closed juga menyala saat Application.Shutdown menutup
            // semua jendela. Pekerjaan yang ditunda tidak pernah dijalankan
            // dispatcher yang sedang dimatikan, jadi jalur keluar tidak memicu
            // KeluarUi() kedua di tengah dirinya sendiri.
            Application.Current.Dispatcher.BeginInvoke(new Action(() =>
            {
                if (_keluar) return;
                if (AdaJendela) return;
                // Tidak ada baki milik UI. Jendela yang benar-benar tertutup
                // (bukan disembunyikan) = UI keluar; Apache, MySQL, dan ikon
                // baki tetap di phorond.
                KeluarUi();
            }));
        }

        // ---------------------------------------------------------------- Status

        /// <summary>Segarkan panel status jendela, bila ada.</summary>
        public void SegarkanStatus()
        {
            // Penjaga utas: kabar datang dari utas pembaca pipe, dan satu jalur
            // saja yang lupa pindah ke utas layar sudah cukup membuat Phoron
            // mati saat dibuka. Dipindahkan di sini, di titik masuk, bukan di
            // tiap pemanggil.
            if (!Application.Current.Dispatcher.CheckAccess()) { Application.Current.Dispatcher.BeginInvoke(new Action(SegarkanStatus)); return; }
            // Jendela tersembunyi tidak digambar ulang; Tampilkan menyegarkannya
            // saat jendela itu dibuka lagi.
            if (JendelaTerlihat) _jendela.RefreshStatus();
        }

        public async Task TogglePower()
        {
            bool anyRunning = _engine.Services.WebState == ServiceState.Jalan
                           || _engine.Services.DbState == ServiceState.Jalan;
            if (anyRunning) await _engine.StopAllAsync();
            else await _engine.StartAllAsync();
            SegarkanStatus();
        }

        // ------------------------------------------------------------- Sinyal

        /// <summary>
        /// Event bernama yang disetel salinan kedua Phoron - lazimnya karena
        /// pengguna menekan ikon Phoron di taskbar sementara Phoron hanya ada
        /// di baki sistem - untuk meminta jendelanya dimunculkan.
        /// </summary>
        void PasangSinyalTampil()
        {
            try
            {
                bool baru;
                _sinyalTampil = ObjekAntarProses.BuatEvent(
                    Program.NamaSinyalTampil,
                    System.Threading.EventResetMode.AutoReset, out baru);
                _daftarTampil = System.Threading.ThreadPool.RegisterWaitForSingleObject(
                    _sinyalTampil,
                    (keadaan, kehabisanWaktu) => Application.Current.Dispatcher.BeginInvoke(new Action(Tampilkan)),
                    null, System.Threading.Timeout.Infinite, false);
            }
            catch { /* tanpa sinyal, perilakunya kembali seperti sebelumnya */ }
        }

        // ---------------------------------------------------------------- Keluar

        /// <summary>
        /// Tombol Keluar: daemon diminta berhenti (layanan dimatikan dengan
        /// rapi), UI keluar saat daemon berpamitan - atau sesudah batas waktu,
        /// supaya daemon yang macet tidak menahan jendela.
        /// </summary>
        public void Keluar()
        {
            if (_keluar) return;
            _keluar = true;
            if (_jendela != null) { try { _jendela.Close(); } catch { } }
            _engine.Klien.KirimAsync("keluar", null, TimeSpan.FromSeconds(20))
                   .ContinueWith(t => { var _ = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted);
            _batasPamit = new DispatcherTimer { Interval = TimeSpan.FromSeconds(20) };
            _batasPamit.Tick += (s, e) => { _batasPamit.Stop(); KeluarUi(); };
            _batasPamit.Start();
        }

        /// <summary>Apakah masih ada layanan atau server Node yang hidup.</summary>
        public bool AdaYangJalan()
        {
            return _engine.Services.WebState == ServiceState.Jalan
                || _engine.Services.DbState == ServiceState.Jalan
                || _engine.Node.RunningFolders.Any();
        }

        void Bereskan()
        {
            if (_sudahBeres) return;
            _sudahBeres = true;
            _penjaga.Dispose();
            // Layanan milik daemon dan tetap hidup; UI cukup melepas pipe.
            try { _engine.Lepas(); _engine.Klien.Dispose(); } catch { }
            if (_batasPamit != null) _batasPamit.Stop();
            HentikanTimerTersembunyi();
            if (_daftarTampil != null) { try { _daftarTampil.Unregister(null); } catch { } }
            if (_sinyalTampil != null) { try { _sinyalTampil.Close(); } catch { } }
        }

        DispatcherTimer _batasPamit;

        /// <summary>Kabar daemon yang mengubah apa yang dilihat UI.</summary>
        void PasangKabarDaemon()
        {
            var d = Application.Current.Dispatcher;
            // Memuat ulang profil mengganti daftar yang sedang digambar layar,
            // jadi dikerjakan di utas layar.
            _engine.PenjadwalUi = kerja => d.BeginInvoke(kerja);
            _engine.BerubahDariLuar += () =>
            {
                AppState.RaiseChanged();
                SegarkanStatus();
            };
            _engine.Pamit += panik => d.BeginInvoke(new Action(() => DaemonPamit(panik)));
        }

        /// <summary>
        /// Daemon berhenti, jadi UI ikut keluar. Bila sebabnya galat, jendela
        /// yang lenyap begitu saja bersama Apache dan MySQL harus dijelaskan dulu.
        /// </summary>
        void DaemonPamit(bool panik)
        {
            // Keluar yang memang diminta (tombol Keluar, akhir sesi Windows) tidak
            // ditahan kotak pesan; catatannya ditawarkan saat Phoron dibuka lagi.
            if (panik && !_keluar) JelaskanPanik();
            KeluarUi();
        }

        void JelaskanPanik()
        {
            // Selama kotaknya terbuka, klik ikon Phoron tidak boleh memunculkan
            // jendela yang daemonnya sudah tidak ada.
            _keluar = true;
            var judul = Lang.T("Daemon Phoron (phorond.exe) berhenti karena galat.");
            var pesan = Lang.T("Apache, MySQL, dan proyek Node yang dijalankan Phoron ikut berhenti.");
            var akibat = Lang.T("Phoron akan ditutup. Buka lagi Phoron, lalu nyalakan layanannya seperti biasa.");
            GalatDialog kotak = null;
            try
            {
                // Seperempat jam: mematikan MySQL dengan rapi bisa memakan waktu
                // beberapa menit di antara paniknya dan kabar ini.
                var catatan = LaporanMasalah.Semua(TimeSpan.FromMinutes(15))
                                            .FirstOrDefault(m => m.Jenis == JenisMasalah.Daemon);
                kotak = new GalatDialog(LaporanDialog.IndukSekarang(), judul, pesan, akibat,
                                        catatan != null ? catatan.Jalur : null, false);
                kotak.ShowDialog();
            }
            catch
            {
                try { if (kotak != null) kotak.Close(); } catch { }
                AppState.Warn(judul + Environment.NewLine + Environment.NewLine + pesan + " " + akibat);
            }
        }

        /// <summary>UI keluar sepenuhnya; daemon dan layanannya tidak disentuh.</summary>
        public void KeluarUi()
        {
            if (_sudahBeres) return;
            _keluar = true;
            if (_batasPamit != null) _batasPamit.Stop();
            if (_jendela != null) { try { _jendela.Close(); } catch { } }
            Bereskan();
            Application.Current.Shutdown();
        }
    }
}
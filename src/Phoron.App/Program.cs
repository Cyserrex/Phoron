using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;

namespace Phoron.App
{
    public static class Program
    {
        /// <summary>
        /// Mutex instans tunggal. Dipegang di medan statis selama proses hidup:
        /// tanpa rujukan, pemulung memori boleh membuang objeknya dan menutup
        /// handle-nya, dan salinan kedua tidak lagi mengenali yang pertama.
        /// </summary>
        static Mutex _single;

        [STAThread]
        public static int Main(string[] args)
        {
            // BARIS PERTAMA, sebelum apa pun yang bisa gagal. Galat yang terjadi
            // sebelum kait ini terpasang tetap berujung pada kotak galat mentah
            // Windows tanpa meninggalkan jejak.
            App.PasangPenangkapGalat();
            EmbeddedAssemblies.Install();
            return Start(args);
        }

        /// <summary>
        /// Argumen phorond.exe untuk proses pembantu yang HANYA menulis berkas
        /// hosts lalu keluar (lihat DaftarHosts). Phoron.exe sendiri tidak lagi
        /// mengenalnya: penulis hosts hanya satu, yaitu daemon.
        /// </summary>
        public const string ArgumenSinkronHosts = "--sinkron-hosts";

        /// <summary>Kode keluar proses pembantu, dibaca pemanggilnya untuk melaporkan hasil.</summary>
        public const int KeluarBerhasil = 0;
        public const int KeluarTidakBerhak = 2;
        public const int KeluarGalat = 3;

        static int Start(string[] args)
        {
            // Satu jendela Phoron saja: dua jendela yang sama-sama menyunting
            // profil dan setelan saling menimpa. Instans kedua langsung keluar.
            bool baru;
            bool tertutup = false;
            try
            {
                _single = ObjekAntarProses.BuatMutex(NamaMutex, true, out baru);
            }
            catch (UnauthorizedAccessException)
            {
                // Mutexnya ADA, hanya tidak bisa dibuka proses ini - lazimnya
                // karena Phoron yang berjalan dinaikkan haknya oleh versi lama
                // yang belum memberi izin apa pun pada objek bernamanya.
                // Tanpa penjaga ini, menekan ikon taskbar berakhir di kotak
                // galat: sudah ada yang berjalan, tapi jalur sopannya tidak
                // pernah tercapai.
                baru = false;
                tertutup = true;
            }
            if (!baru)
            {
                // Tetapi menekan ikon Phoron di taskbar sementara Phoron sudah
                // menyusut ke baki sistem BUKAN kekeliruan yang perlu ditegur.
                // Yang dimaksud pengguna jelas: "tampilkan Phoron". Salinan
                // kedua membangunkan yang pertama lalu keluar tanpa sepatah kata.
                if (BangunkanYangSudahJalan()) return 0;
                // Catatan: bahasa belum diterapkan di titik ini (Engine dan
                // setelannya belum dimuat), jadi Lang.T masih jatuh ke teks
                // sumber berbahasa Indonesia.
                MessageBox.Show(
                    Phoron.Core.Lang.T("Phoron sudah berjalan. Lihat ikonnya di baki sistem (system tray).")
                    + (tertutup
                        ? Environment.NewLine + Environment.NewLine
                          + Phoron.Core.Lang.T("Phoron yang berjalan tampaknya dijalankan sebagai Administrator, jadi jendelanya hanya bisa dimunculkan lewat ikon itu.")
                        : ""),
                    "Phoron", MessageBoxButton.OK, MessageBoxImage.Information);
                return 0;
            }

            // --tray: entri autostart model lama (sampai 1.41) yang masih
            // dijalankan Windows saat boot. Jendelanya tidak dimunculkan - ikon
            // baki milik daemon (lihat cabang keTray di bawah).
            bool keTray = Array.Exists(args, a =>
                string.Equals(a, Phoron.Core.Autostart.ArgumenTray, StringComparison.OrdinalIgnoreCase));

            // Layanan dan ikon baki milik phorond (wajib sejak 1.43); UI hanya
            // klien yang hidup selama jendelanya terbuka.
            if (!Phoron.Core.Jarak.ModeDaemon.DaemonAda)
                return DaemonHilang();
            Phoron.Core.Jarak.KlienDaemon klien;
            // Sambung di utas latar, BERSAMAAN dengan WPF menyiapkan App dan
            // kamus Wpf.Ui di bawah: keduanya tidak saling membutuhkan, dan dulu
            // jendela menunggu jabat tangan pipe (sekitar 100 ms, termasuk JIT
            // klien dan serializer JSON) sebelum WPF sempat mulai. Kotak pesan
            // kegagalannya tetap ditampilkan di utas ini, lewat TungguDaemon.
            var sambung = System.Threading.Tasks.Task.Run(() => SambungDaemonLatar());
            if (keTray)
            {
                // Entri autostart lama (Phoron.exe --tray): cukup pastikan
                // daemonnya hidup - ikon baki memang miliknya.
                klien = TungguDaemon(sambung);
                if (klien == null) return KeluarGalat;
                klien.Dispose();
                // Entri itulah yang menjalankan proses ini: ganti dengan
                // phorond --baki supaya boot berikutnya tidak lewat .NET dulu.
                Phoron.Core.Autostart.MigrasiEntriLama();
                return 0;
            }

            var app = new App();
            // Konteks sinkronisasi WPF dipasang SEJAK SEKARANG, bukan menunggu
            // app.Run(). Jendela dan Beranda sudah dibuat sebelum loop pesan
            // berjalan, dan "await" yang dimulai di sana (ShowConflicts) tanpa
            // konteks ini melanjutkan di thread pool lalu menyentuh kontrol WPF -
            // Phoron mati tiga detik sesudah dibuka.
            System.Threading.SynchronizationContext.SetSynchronizationContext(
                new System.Windows.Threading.DispatcherSynchronizationContext(app.Dispatcher));
            app.InitializeComponent();
            // Penutupan jadi urusan Pengendali yang memanggil Shutdown(): ia
            // yang tahu kapan UI selesai (jendela ditutup, daemon berpamitan).
            app.ShutdownMode = ShutdownMode.OnExplicitShutdown;
            klien = TungguDaemon(sambung);
            if (klien == null) return KeluarGalat;
            // Log off/restart: daemon yang hilang saat itu tidak dijalankan
            // lagi (proses baru gagal start di sesi yang sedang dibongkar).
            var klienSesi = klien;
            app.SessionEnding += (s, e) => klienSesi.SesiBerakhir();
            Phoron.Core.Autostart.MigrasiEntriLama();
            // Engine dibuat DI SINI, bukan sebagai penginisialisasi medan di
            // MainWindow. Penginisialisasi medan jalan sebelum badan konstruktor
            // mana pun, jadi tidak ada satu pun tempat yang bisa menangkapnya:
            // phoron.ini yang terkunci - berkas di drive jaringan yang putus,
            // antivirus yang sedang memindainya - membuat Phoron mati saat start
            // tanpa sepatah pun keterangan.
            Phoron.Core.Engine engine;
            try
            {
                var d = app.Dispatcher;
                engine = new Phoron.Core.Engine(klien, kerja => d.BeginInvoke(kerja));
            }
            catch (Exception ex) { klien.Dispose(); return GagalMembuatEngine(ex); }

            // Pengendali, bukan jendela, yang memiliki umur UI: sinyal
            // antarproses dan sambungan ke daemon dibereskan di satu tempat.
            new Pengendali(engine).Mulai();
            return app.Run();
        }

        /// <summary>
        /// phorond.exe tidak ada di sebelah exe ini - lazimnya karena hanya
        /// Phoron.exe yang diganti (aset rilis terpisah, salinan portabel).
        /// Dulu (1.42) ini diam-diam berarti mode lama; sejak 1.43 tidak ada
        /// mesin cadangan, jadi katakan terus terang dan tunjukkan jalan pulangnya.
        /// </summary>
        static int DaemonHilang()
        {
            // Bahasa belum diterapkan di titik ini (setelan belum dimuat).
            var folder = System.IO.Path.GetDirectoryName(Phoron.Core.Jarak.ModeDaemon.JalurDaemon);
            var jawab = MessageBox.Show(
                Phoron.Core.Lang.T("Phoron membutuhkan phorond.exe di folder yang sama, tetapi berkas itu tidak ditemukan di {0}. Sejak versi 1.43 Phoron tidak lagi menjalankan layanan tanpa daemon. Pasang ulang Phoron dengan installer (Setup) terbaru.", folder)
                + "\n\n" + Phoron.Core.Lang.T("Buka halaman unduhan sekarang?"),
                "Phoron", MessageBoxButton.YesNo, MessageBoxImage.Error);
            if (jawab == MessageBoxResult.Yes) Phoron.Core.Shell.Open(Phoron.Core.Updater.HalamanRilis + "/latest");
            return KeluarGalat;
        }

        static int GagalMembuatEngine(Exception ex)
        {
            var jalur = Phoron.Core.Crash.Tulis(ex, "membuat Engine saat start");
            // Setelan (termasuk bahasanya) justru gagal dibaca di sini, jadi
            // pesan ini selalu tampil dalam bahasa sumber.
            MessageBox.Show(
                Phoron.Core.Lang.T("Phoron tidak bisa membaca setelannya, jadi tidak bisa dijalankan.")
                + "\n\n" + ex.Message
                + (jalur != null ? "\n\n" + Phoron.Core.Lang.T("Rincian tersimpan di:") + "\n" + jalur : ""),
                "Phoron", MessageBoxButton.OK, MessageBoxImage.Error);
            return KeluarGalat;
        }

        /// <summary>
        /// Sambung ke phorond, menjalankannya bila belum hidup. Dijalankan di
        /// utas latar; kegagalan dilempar ke <see cref="TungguDaemon"/>, yang
        /// menampilkannya di utas layar.
        /// </summary>
        static Phoron.Core.Jarak.KlienDaemon SambungDaemonLatar()
        {
            var klien = new Phoron.Core.Jarak.KlienDaemon(Phoron.Core.Jarak.ModeDaemon.NamaPipe)
            {
                JalurDaemon = Phoron.Core.Jarak.ModeDaemon.JalurDaemon,
                AkarHarapan = Phoron.Core.Paths.Root,
            };
            try
            {
                klien.Sambung();
                return klien;
            }
            catch
            {
                klien.Dispose();
                throw;
            }
        }

        /// <summary>
        /// Hasil <see cref="SambungDaemonLatar"/>. Null (sesudah kotak pesan) bila
        /// tidak bisa - UI tanpa daemon tidak punya apa pun untuk dikendalikan.
        /// </summary>
        static Phoron.Core.Jarak.KlienDaemon TungguDaemon(System.Threading.Tasks.Task<Phoron.Core.Jarak.KlienDaemon> sambung)
        {
            try { return sambung.GetAwaiter().GetResult(); }
            catch (Exception ex)
            {
                // Bahasa belum diterapkan di titik ini (setelan belum dimuat).
                MessageBox.Show(
                    Phoron.Core.Lang.T("Phoron tidak bisa tersambung ke daemonnya (phorond.exe).")
                    + "\n\n" + ex.Message,
                    "Phoron", MessageBoxButton.OK, MessageBoxImage.Error);
                return null;
            }
        }

        /// <summary>
        /// Nama event yang ditunggu instans yang sedang berjalan (lihat
        /// Pengendali.PasangSinyalTampil). Disetel salinan kedua untuk meminta
        /// jendelanya dimunculkan dari baki sistem.
        /// </summary>
        public static readonly string NamaSinyalTampil = "Phoron.Tampilkan" + Phoron.Core.Jarak.ModeDaemon.AkhiranObjek;

        /// <summary>
        /// Mutex instans tunggal UI. Akhiran dari PHORON_INSTANS hanya untuk uji:
        /// UI uji bisa berjalan di samping Phoron yang sedang dipakai.
        /// </summary>
        static readonly string NamaMutex = "Phoron.SingleInstance" + Phoron.Core.Jarak.ModeDaemon.AkhiranObjek;

        [DllImport("user32.dll")]
        [return: MarshalAs(UnmanagedType.Bool)]
        static extern bool AllowSetForegroundWindow(int dwProcessId);

        /// <summary>
        /// Minta Phoron yang sudah berjalan memunculkan jendelanya.
        /// Mengembalikan false bila permintaannya tidak sampai - misalnya
        /// salinan pertama masih dalam proses start dan belum memasang
        /// sinyalnya - sehingga pemanggil bisa kembali ke kotak pesan.
        /// </summary>
        static bool BangunkanYangSudahJalan()
        {
            // Mutex dibuat di awal start, sedangkan sinyalnya baru dipasang saat
            // Pengendali dimulai. Di antara keduanya ada celah beberapa ratus
            // milidetik: klik kedua yang jatuh tepat di situ harus menunggu
            // sebentar, bukan langsung menyerah.
            for (int coba = 0; coba < 20; coba++)
            {
                try
                {
                    EventWaitHandle sinyal;
                    if (EventWaitHandle.TryOpenExisting(NamaSinyalTampil, out sinyal))
                    {
                        // Tanpa izin ini Windows menolak permintaan proses lain
                        // untuk maju ke depan: jendelanya memang tampil, tapi
                        // hanya berkedip di taskbar dan tetap tertutup jendela
                        // yang sedang aktif.
                        IzinkanMajuKeDepan();
                        using (sinyal) sinyal.Set();
                        return true;
                    }
                }
                catch { return false; }
                Thread.Sleep(100);
            }
            return false;
        }

        static void IzinkanMajuKeDepan()
        {
            try
            {
                var aku = Process.GetCurrentProcess();
                foreach (var lain in Process.GetProcessesByName(aku.ProcessName))
                {
                    if (lain.Id == aku.Id) continue;
                    try { AllowSetForegroundWindow(lain.Id); } catch { }
                    lain.Dispose();
                }
            }
            catch { /* izin ini penyedap, bukan syarat */ }
        }

        /// <summary>
        /// Naikkan hak Administrator. Dibutuhkan untuk menyunting berkas hosts
        /// dan memasang sertifikat ke Trusted Root - dua hal yang tidak sering
        /// dilakukan, jadi tidak sepadan memaksa UAC di tiap start.
        ///
        /// Hosts dan sertifikat ditulis phorond, jadi DAEMON yang dijalankan
        /// ulang ber-Administrator (dialog UAC muncul dari daemon). UI ini tetap
        /// jalan apa adanya, sebagai pengguna biasa.
        /// </summary>
        public static void RestartAsAdmin(string reason)
        {
            var jawab = MessageBox.Show(
                reason + "\n\n" + Phoron.Core.Lang.T("Jalankan ulang Phoron sebagai Administrator sekarang?"),
                Phoron.Core.Lang.T("Perlu hak Administrator"), MessageBoxButton.YesNo, MessageBoxImage.Question);
            if (jawab != MessageBoxResult.Yes) return;
            var mesin = AppState.Engine;
            if (mesin != null) NaikkanDaemon(mesin);
        }

        /// <summary>
        /// Kirim mulai_ulang_admin, tunggu daemon barunya tersambung, lalu
        /// segarkan halaman. Tidak menahan utas layar: dialog UAC milik daemon
        /// bisa menunggu orangnya lama.
        /// </summary>
        static async void NaikkanDaemon(Phoron.Core.Engine mesin)
        {
            string galat;
            try { galat = await mesin.MulaiUlangAdminAsync(); }
            catch (Exception ex) { galat = ex.Message; }
            AppState.RaiseChanged();
            if (Pengendali.Ini != null) Pengendali.Ini.SegarkanStatus();
            // UAC yang dibatalkan juga sampai di sini sebagai galat dari
            // daemon; pesannya dari daemon, bukan tebakan UI.
            if (galat != null)
                MessageBox.Show(Phoron.Core.Lang.T("Gagal menaikkan hak akses: {0}", galat), "Phoron",
                    MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }
}

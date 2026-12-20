using System;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using Phoron.Core;

namespace Phoron.App
{
    /// <summary>
    /// Penangkap galat terakhir.
    ///
    /// Tanpa ini, satu galat di luar dugaan membuat Phoron mati dengan kotak
    /// galat mentah Windows dan tidak meninggalkan jejak apa pun. Yang
    /// mengalaminya tidak punya keterangan untuk diceritakan, dan yang
    /// memperbaikinya tidak punya petunjuk untuk ditelusuri.
    ///
    /// Ketiga kait di bawah sengaja berperilaku berbeda, sebab ketiganya
    /// menandakan keadaan yang berbeda pula.
    /// </summary>
    public partial class App : Application
    {
        /// <summary>Penjaga masuk-ulang: penangan yang memanggil dirinya sendiri tidak berujung.</summary>
        static int _didalam;

        static int _sudahDimaafkan;
        static DateTime _hitungSejak = DateTime.MinValue;

        /// <summary>Sebanyak ini galat layar dimaafkan sebelum Phoron memilih tutup dengan rapi.</summary>
        const int MaafMaks = 3;
        const int JendelaDetik = 60;

        /// <summary>
        /// Dipasang sebagai baris PERTAMA di Program.Main, sebelum apa pun yang
        /// bisa gagal - termasuk sebelum Engine dibuat.
        /// </summary>
        public static void PasangPenangkapGalat()
        {
            AppDomain.CurrentDomain.UnhandledException += (s, e) =>
                TanganiFatal(e.ExceptionObject as Exception);

            // Tugas yang galatnya tidak pernah ditunggu siapa pun. Bukan alasan
            // menutup aplikasi, tapi tetap harus tercatat - kalau tidak, ia
            // hilang tanpa bekas begitu pemulung memori lewat.
            TaskScheduler.UnobservedTaskException += (s, e) =>
            {
                e.SetObserved();
                // Dicatat, tapi tidak ditawarkan untuk dilaporkan: tidak ada yang
                // terlihat rusak, dan catatan kuning untuk hal yang tidak terasa
                // cuma melatih orang mengabaikan panelnya.
                try { LaporanMasalah.Tandai(Crash.Tulis(e.Exception, "tugas latar yang galatnya tidak ditunggu", Riwayat())); }
                catch { }
            };
        }

        protected override void OnStartup(StartupEventArgs e)
        {
            DispatcherUnhandledException += (s, a) => { a.Handled = TanganiLayar(a.Exception); };
            base.OnStartup(e);
        }

        /// <summary>
        /// Galat di utas layar. Phoron TETAP JALAN secara baku.
        ///
        /// Apache dan MySQL milik phorond, jadi UI yang mati tidak ikut
        /// mematikannya - tapi jendela yang lenyap di tengah pekerjaan, tanpa
        /// sempat menyimpan isian yang sedang diketik, tetap merugikan orang.
        /// </summary>
        static bool TanganiLayar(Exception ex)
        {
            // Penangan yang sedang berjalan tidak boleh dipanggil lagi dari
            // dalam dirinya sendiri.
            if (Interlocked.CompareExchange(ref _didalam, 1, 0) != 0) return false;
            try
            {
                var jalur = TulisAman(ex, "galat di antarmuka");
                Catat("Galat tidak terduga: " + Pesan(ex)
                      + (jalur != null ? " (rincian di " + jalur + ")" : ""));

                if (TerlaluSering())
                {
                    Tampilkan(Lang.T("Phoron berkali-kali menemui galat dan akan ditutup supaya tidak menimbulkan kerusakan lain.")
                              + Dua() + PesanLayar(ex) + BisaDilaporkan(jalur),
                              MessageBoxButton.OK);
                    TutupDenganRapi();
                    return true;
                }

                if (TanyaTutup(ex, jalur)) TutupDenganRapi();
                // Dilanjutkan = galatnya sudah dilihat, jadi Beranda tidak
                // menagihnya lagi. Yang memilih menutup Phoron ditawari melapor
                // saat Phoron dibuka kembali.
                else LaporanMasalah.Tandai(jalur);
                return true;
            }
            catch { return true; }   // ditangani seadanya; yang penting tidak mati
            finally { Interlocked.Exchange(ref _didalam, 0); }
        }

        /// <summary>
        /// Tampilkan galatnya dengan tombol untuk melaporkan. True bila pengguna
        /// memilih menutup Phoron.
        ///
        /// GalatDialog jendela WPF, dan yang baru saja galat bisa jadi WPF-nya
        /// sendiri (mis. di tengah tata letak, saat jendela baru ditolak). Kotak
        /// pesan Windows tidak bergantung pada WPF, jadi ialah cadangannya.
        /// </summary>
        static bool TanyaTutup(Exception ex, string jalur)
        {
            GalatDialog d = null;
            try
            {
                d = new GalatDialog(LaporanDialog.IndukSekarang(), Lang.T("Ada yang tidak beres di dalam Phoron."),
                                    PesanLayar(ex), Lang.T("Layanan yang sedang berjalan tidak terganggu."), jalur, true);
                d.ShowDialog();
                return d.TutupPhoron;
            }
            catch
            {
                try { if (d != null) d.Close(); } catch { }
                return Tampilkan(
                    Lang.T("Ada yang tidak beres di dalam Phoron.") + Dua() + PesanLayar(ex) + Dua()
                    + (jalur != null ? Lang.T("Rincian tersimpan di:") + Environment.NewLine + jalur + Dua() : "")
                    + Lang.T("Layanan yang sedang berjalan tidak terganggu. Lanjutkan memakai Phoron?"),
                    MessageBoxButton.YesNo) == MessageBoxResult.No;
            }
        }

        /// <summary>Letak rinciannya, dan di mana ia bisa dilaporkan nanti - untuk galat yang menutup Phoron.</summary>
        static string BisaDilaporkan(string jalur)
        {
            return jalur == null ? ""
                : Dua() + Lang.T("Rincian: {0}", jalur)
                  + Dua() + Lang.T("Saat Phoron dibuka lagi, masalah ini bisa dilaporkan dari Beranda.");
        }

        /// <summary>
        /// Galat di utas lain. CLR tetap mengakhiri proses apa pun yang kita
        /// lakukan, jadi yang bisa diperbuat hanya mencatat dan memberi tahu.
        /// Layanan milik phorond dan tetap hidup.
        /// </summary>
        static void TanganiFatal(Exception ex)
        {
            if (Interlocked.CompareExchange(ref _didalam, 1, 0) != 0) return;
            try
            {
                var jalur = TulisAman(ex, "galat fatal di luar utas layar");
                Tampilkan(Lang.T("Phoron harus ditutup karena galat yang tidak bisa dipulihkan.")
                          + Dua() + PesanLayar(ex) + BisaDilaporkan(jalur),
                          MessageBoxButton.OK);
            }
            catch { }
            finally { Interlocked.Exchange(ref _didalam, 0); }
        }

        /// <summary>
        /// Antarmuka yang gagal berulang kali sudah rusak, dan meneruskannya cuma
        /// memberondong pengguna dengan kotak pesan yang sama.
        /// </summary>
        static bool TerlaluSering()
        {
            var sekarang = DateTime.Now;
            if (_hitungSejak == DateTime.MinValue
                || (sekarang - _hitungSejak).TotalSeconds > JendelaDetik)
            {
                _hitungSejak = sekarang;
                _sudahDimaafkan = 0;
            }
            return ++_sudahDimaafkan > MaafMaks;
        }

        /// <summary>
        /// Tutup UI saja. Layanan milik phorond, dan justru itulah intinya -
        /// UI yang galat tidak ikut mematikan Apache dan MySQL.
        /// </summary>
        static void TutupDenganRapi()
        {
            // Bukan Application.Shutdown(): yang rusak bisa jadi justru
            // dispatcher-nya, dan permintaan tutup yang sopan tidak akan pernah
            // sampai.
            try { Environment.Exit(3); } catch { }
        }

        // ------------------------------------------------------------- Bantuan
        // Tiap langkah di dalam penangan dibungkus sendiri-sendiri. Penangan yang
        // ikut meledak adalah cara paling umum membuat lingkaran tak berujung.

        static string TulisAman(Exception ex, string konteks)
        {
            try { return Crash.Tulis(ex, konteks, Riwayat()); }
            catch { return null; }
        }

        static System.Collections.Generic.List<BarisLog> Riwayat()
        {
            try
            {
                var e = AppState.Engine;
                return e != null ? e.Riwayat() : null;
            }
            catch { return null; }
        }

        static void Catat(string teks)
        {
            try
            {
                var e = AppState.Engine;
                if (e != null) e.Say(teks);
            }
            catch { }
        }

        static MessageBoxResult Tampilkan(string teks, MessageBoxButton tombol)
        {
            try
            {
                return MessageBox.Show(teks, "Phoron", tombol,
                    tombol == MessageBoxButton.YesNo ? MessageBoxImage.Warning : MessageBoxImage.Error);
            }
            catch { return MessageBoxResult.None; }
        }

        static string Pesan(Exception ex)
        {
            if (ex == null) return "(galat tanpa keterangan)";
            var dalam = ex;
            while (dalam.InnerException != null) dalam = dalam.InnerException;
            return dalam.Message;
        }

        /// <summary>
        /// Sama dengan <see cref="Pesan"/>, tapi untuk kotak pesan: keterangan
        /// pengganti diterjemahkan. Yang ke log tetap memakai Pesan apa adanya.
        /// </summary>
        static string PesanLayar(Exception ex)
        {
            return ex == null ? Lang.T("(galat tanpa keterangan)") : Pesan(ex);
        }

        static string Dua() { return Environment.NewLine + Environment.NewLine; }
    }
}

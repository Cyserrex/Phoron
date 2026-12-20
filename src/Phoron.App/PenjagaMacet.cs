using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Threading;
using Phoron.Core;

namespace Phoron.App
{
    /// <summary>
    /// Mencatat jendela yang tidak merespons.
    ///
    /// Galat yang melempar exception selalu meninggalkan jejak; jendela yang
    /// membeku tidak - utas layarnya masih hidup, hanya tidak pernah kembali.
    /// Penjaga ini menitipkan satu pekerjaan kosong ke utas layar tiap dua detik
    /// dan mencatat bila titipan itu tidak dikerjakan selama sepuluh detik,
    /// lengkap dengan jejak tumpukan utas layarnya.
    ///
    /// Hanya berjalan selama jendelanya terlihat: jendela yang disembunyikan
    /// sudah dipangkas memorinya, dan membangunkannya tiap dua detik
    /// mengembalikan memori yang baru saja dilepas.
    /// </summary>
    internal sealed class PenjagaMacet : IDisposable
    {
        const int SelangMs = 2000;
        const int AmbangMs = 10000;

        readonly Engine _engine;
        readonly Dispatcher _layar;
        readonly Action _sesudahPulih;
        readonly HitungMacet _hitung = new HitungMacet(SelangMs, AmbangMs);
        readonly Stopwatch _jam = Stopwatch.StartNew();
        readonly Timer _timer;
        int _sibuk;
        volatile string _catatan;

        public PenjagaMacet(Engine engine, Dispatcher layar, Action sesudahPulih)
        {
            _engine = engine;
            _layar = layar;
            _sesudahPulih = sesudahPulih;
            _timer = new Timer(_ => Detak(), null, Timeout.Infinite, Timeout.Infinite);
        }

        public void Jalan() { Atur(SelangMs); }

        public void Jeda() { Atur(Timeout.Infinite); }

        void Atur(int selang)
        {
            try { _timer.Change(selang, selang); }
            catch (ObjectDisposedException) { /* Phoron sedang keluar */ }
        }

        public void Dispose() { _timer.Dispose(); }

        void Detak()
        {
            // Berhenti di titik henti debugger bukan macet.
            if (Debugger.IsAttached || _layar.HasShutdownStarted) return;
            // Menulis catatan bisa lebih lama daripada selangnya.
            if (Interlocked.Exchange(ref _sibuk, 1) == 1) return;
            try
            {
                switch (_hitung.Detak(_jam.ElapsedMilliseconds))
                {
                    case HitungMacet.Tindakan.Kirim:
                        _layar.BeginInvoke(DispatcherPriority.Normal, new Action(Dijawab));
                        break;
                    case HitungMacet.Tindakan.Catat:
                        _catatan = Crash.TulisMacet(AmbangMs / 1000, Tumpukan(_layar.Thread), RiwayatAman());
                        break;
                }
            }
            catch { /* penjaga yang ikut galat tidak boleh menjatuhkan yang dijaganya */ }
            finally { Interlocked.Exchange(ref _sibuk, 0); }
        }

        /// <summary>Jalan di utas layar: ia menjawab, jadi ia hidup.</summary>
        void Dijawab()
        {
            var lama = _hitung.Dijawab();
            if (lama == null) return;
            var jalur = _catatan;
            _catatan = null;
            // Terpisah dari kabarnya: berkasnya bisa sedang dipegang antivirus
            // atau penyunting teks, dan itu tidak boleh menelan kabar pulihnya.
            try
            {
                if (jalur != null)
                    File.AppendAllText(jalur, Environment.NewLine + "Pulih sesudah sekitar " + lama + " detik." + Environment.NewLine);
            }
            catch { }
            try
            {
                _engine.Say("Jendela Phoron sempat tidak merespons sekitar " + lama + " detik."
                            + (jalur != null ? " Rincian di " + jalur : ""));
                _sesudahPulih();
            }
            catch { }
        }

        /// <summary>
        /// Riwayat Aktivitas, dengan batas waktu: utas layar yang macet bisa saja
        /// macet SAMBIL memegang kunci riwayatnya, dan justru itu yang perlu tercatat.
        /// </summary>
        List<BarisLog> RiwayatAman()
        {
            var t = Task.Run(() => _engine.Riwayat());
            return t.Wait(500) ? t.Result : null;
        }

        /// <summary>
        /// Jejak tumpukan utas lain. .NET Framework hanya menyediakannya dengan
        /// menjeda utas itu (Suspend), yang usang karena bisa saling mengunci:
        /// bila utas yang dijeda memegang kunci yang dibutuhkan StackTrace,
        /// keduanya menunggu selamanya. Karena itu ada utas penyelamat yang
        /// melanjutkannya sesudah setengah detik apa pun yang terjadi - penjaga
        /// ini tidak boleh mengubah macet sementara menjadi macet selamanya.
        /// </summary>
#pragma warning disable 618
        static string Tumpukan(Thread utas)
        {
            StackTrace jejak = null;
            var siap = new ManualResetEventSlim();
            var selesai = new ManualResetEventSlim();
            new Thread(() =>
            {
                siap.Set();
                if (!selesai.Wait(500)) try { utas.Resume(); } catch { }
            }) { IsBackground = true, Name = "penyelamat-utas-layar" }.Start();
            siap.Wait();
            try
            {
                utas.Suspend();
                jejak = new StackTrace(utas, false);
            }
            catch { /* tanpa jejak, catatannya tetap berguna */ }
            finally
            {
                try { utas.Resume(); } catch { }
                selesai.Set();
            }
            return jejak != null ? jejak.ToString() : null;
        }
#pragma warning restore 618
    }
}

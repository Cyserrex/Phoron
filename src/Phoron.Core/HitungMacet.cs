using System;

namespace Phoron.Core
{
    /// <summary>
    /// Menghitung berapa lama utas layar tidak menjawab. Murni hitungan - tanpa
    /// timer, tanpa WPF - supaya bisa diuji tanpa menunggu sungguhan.
    ///
    /// Yang dijumlah jarak antar-detak, dan tiap jarak dibatasi dua kali
    /// selangnya. Tanpa batas itu, laptop yang ditidurkan semalaman bangun
    /// dengan satu detak berjarak delapan jam, dan jendela yang sehat dituduh
    /// macet delapan jam.
    /// </summary>
    public sealed class HitungMacet
    {
        public enum Tindakan { Tunggu, Kirim, Catat }

        readonly long _selang, _ambang;
        readonly object _kunci = new object();
        bool _menunggu, _dicatat;
        long _terakhir, _lama;

        public HitungMacet(int selangMs, int ambangMs)
        {
            _selang = selangMs;
            _ambang = ambangMs;
        }

        /// <summary>Satu detak pada waktu <paramref name="sekarang"/> (milidetik, naik terus).</summary>
        public Tindakan Detak(long sekarang)
        {
            lock (_kunci)
            {
                var jarak = sekarang - _terakhir;
                _terakhir = sekarang;
                if (!_menunggu) { _menunggu = true; _lama = 0; return Tindakan.Kirim; }
                _lama += Math.Max(0, Math.Min(jarak, _selang * 2));
                if (_lama < _ambang || _dicatat) return Tindakan.Tunggu;
                // Satu kejadian satu catatan, berapa pun lamanya.
                _dicatat = true;
                return Tindakan.Catat;
            }
        }

        /// <summary>Utas layar menjawab. Lama macetnya (detik) bila kejadiannya sempat dicatat, selain itu null.</summary>
        public int? Dijawab()
        {
            lock (_kunci)
            {
                _menunggu = false;
                if (!_dicatat) return null;
                _dicatat = false;
                return (int)(_lama / 1000);
            }
        }
    }
}

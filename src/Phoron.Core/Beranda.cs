namespace Phoron.Core
{
    /// <summary>
    /// Halaman beranda Phoron di etc\dashboard\index.php, dijangkau lewat Alias
    /// web server - bukan di folder proyek, yang milik pengguna dan bisa saja
    /// sudah punya index.php sendiri.
    ///
    /// Halamannya ditulis phorond bersama konfigurasi lainnya. UI hanya perlu
    /// tahu alamatnya, untuk tombol "Beranda" di jendela.
    /// </summary>
    public static class Beranda
    {
        /// <summary>Jalur URL tetap; sama dengan alias di konfigurasi Apache dan Nginx tulisan daemon.</summary>
        public const string Alias = "/phoron";
    }
}

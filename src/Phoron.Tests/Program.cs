using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Text.RegularExpressions;
using System.Threading;
using Phoron.Core;

namespace Phoron.Tests
{
    /// <summary>
    /// Harness uji tanpa kerangka kerja pihak ketiga, untuk UI dan bagian Core
    /// yang dipakainya. Penulis konfigurasi dan pengendali layanan sudah milik
    /// phorond, jadi uji yang menghakiminya dengan httpd.exe, php.exe, dan
    /// mysqld SUNGGUHAN kini ada di daemon/ (cargo test). Di sini yang diuji
    /// adalah apa yang dibaca dan ditampilkan UI, dan bagaimana ia berbicara
    /// dengan daemon (lihat UjiKlienDaemon dan DaemonPalsu).
    /// </summary>
    public static partial class Program
    {
        static int _lulus, _gagal, _dilewati;
        static readonly List<string> _kegagalan = new List<string>();

        public static int Main(string[] args)
        {
            if (args.Length > 0 && args[0].Equals("ui", StringComparison.OrdinalIgnoreCase))
                return UjiAsapUi.Jalankan();

            // Dipanggil oleh UjiEksporImpor: salinan harness ini bernama mysqldump.exe / mysql.exe.
            if (args.Length > 0 && args[0] == "--no-defaults")
                return DumpTiruan(args);

            // Dipanggil oleh UjiObjekAntarProses: harness ini menjalankan dirinya
            // sendiri dengan hak Low, dan anak itu melapor lewat kode keluar.
            if (args.Length > 0 && args[0] == ArgumenBukaEvent)
                return CobaBukaEvent(args);

            // Semua uji jalan di folder sementara supaya instalasi Phoron milik
            // pengguna tidak pernah tersentuh.
            var sandbox = Path.Combine(Path.GetTempPath(), "phoron-tests-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            Directory.CreateDirectory(sandbox);
            Paths.Root = sandbox;
            Console.WriteLine("Sandbox: " + sandbox);
            Console.WriteLine();

            try
            {
                UjiIni();
                UjiPenulisanAtomik();
                UjiIniRusak();
                UjiSetelanRusak();
                UjiLaporanGalat();
                UjiLaporanMasalah();
                UjiPemindai();
                UjiProfil();
                UjiVersiTidakDipakai();
                UjiLayananTidakDipakai();
                UjiVirtualHostMati();
                UjiSitus();
                UjiBanyakFolderProyek();
                UjiDeteksiFolderProyek();
                UjiDaftarEkstensiTersedia();
                UjiPortCheck();
                UjiJaringanLokal();
                UjiNodeApps();
                UjiNodePindai();
                UjiDeteksiNode();
                UjiUrutanNode();
                UjiPembaruan();
                UjiAutostart();
                UjiLabelVersi();
                UjiBahasa();
                UjiBahasaPemasang();
                UjiBahasaDariPemasang();
                UjiHostsTool();
                UjiTataLetakBin();
                UjiOracle();
                UjiRuntimeVc();
                UjiLogWarna();
                UjiKeluaranNode();
                UjiRiwayatLog();
                UjiUmpanAtom();
                UjiSalinanKedua();
                UjiObjekAntarProses();
                UjiPanelLog();
                UjiPhpPerSitus();
                UjiPaketKembar();
                UjiHalamanAman();
                UjiDropdown();
                UjiEksporImpor();
                UjiUnduhanUtuh();
                UjiUnduhPaket();
                UjiCatatanDitutup();
                UjiBantuan();
                UjiHsts();
                UjiJendelaDibuang();
                UjiSqlBerbaris();
                UjiSqlUrai();
                UjiSqlLepasLolos();
                UjiSqlKutip();
                UjiRahasia();
                UjiSetelanBasisData(sandbox);
                UjiSambunganBasisData(sandbox);
                UjiKamusBanjar();
                UjiArgumenHeidi();
                UjiPaketHeidi();
                UjiTanpaAksaraKendali();
                UjiLanggananHalamanBasisData();
                UjiLabelTidakBentrok();
                UjiGagalDiam(sandbox);
                UjiTerjemahanKode();
                UjiBatchTiga();
                UjiBerandaD(sandbox);
                UjiSatuJendela();
                UjiHostDanPort(sandbox);
                UjiKlienDaemon();
            }
            catch (Exception ex)
            {
                Console.WriteLine("Harness meledak: " + ex);
                _gagal++;
            }
            finally
            {
                try { Directory.Delete(sandbox, true); } catch { }
            }

            Console.WriteLine();
            Console.WriteLine("=== " + _lulus + " lulus, " + _gagal + " gagal, " + _dilewati + " bagian dilewati ===");
            foreach (var f in _kegagalan) Console.WriteLine("  GAGAL: " + f);
            return _gagal == 0 ? 0 : 1;
        }

        // ------------------------------------------------------------ Utilitas

        static void Ok(string nama, bool syarat, string keterangan = "")
        {
            if (syarat) { _lulus++; Console.WriteLine("  ok    " + nama); }
            else
            {
                _gagal++;
                _kegagalan.Add(nama + (keterangan.Length > 0 ? " - " + keterangan : ""));
                Console.WriteLine("  GAGAL " + nama + (keterangan.Length > 0 ? " - " + keterangan : ""));
            }
        }

        /// <summary>
        /// Mencatat bagian uji yang tidak bisa dijalankan di mesin ini.
        ///
        /// "bahan" = yang tidak ada adalah sesuatu yang HARUS disiapkan CI
        /// (Phoron.exe, PHP). Di sana PHORON_UJI_WAJIB=1 menjadikannya gagal:
        /// sampai 1.43.23 sembilan belas uji terlewat di setiap build tanpa
        /// ketahuan, karena exe dan paketnya baru ada sesudah langkah uji.
        /// </summary>
        static void Lewati(string alasan, bool bahan = false)
        {
            if (bahan && Environment.GetEnvironmentVariable("PHORON_UJI_WAJIB") == "1")
            {
                Ok("Bahan uji tersedia (PHORON_UJI_WAJIB=1)", false, alasan);
                return;
            }
            _dilewati++;
            Console.WriteLine("     dilewati: " + alasan);
        }

        static void Bagian(string judul)
        {
            Console.WriteLine();
            Console.WriteLine("-- " + judul);
        }

        /// <summary>Paket asli dari folder bin yang ada di mesin ini; uji yang butuh biner dilewati bila kosong.</summary>
        static List<BinPackage> Nyata()
        {
            return BinScanner.ScanAll(Settings.DefaultBinRoots()
                .Concat(new[] { @"C:\laragon\bin" }).Distinct());
        }

        // ---------------------------------------------------------------- Uji

        static void UjiPenulisanAtomik()
        {
            Bagian("Penulisan atomik");
            var dir = Path.Combine(Paths.Tmp, "atomik");
            Directory.CreateDirectory(dir);
            var p = Path.Combine(dir, "coba.txt");

            // Tujuan yang BELUM ada adalah jebakan File.Replace: ia melempar
            // FileNotFoundException kalau berkas tujuannya tidak ada. Cabang ini
            // terpakai terus - tiap profil baru, tiap vhost, dan phoron.ini pada
            // jalan pertama.
            AtomicFile.WriteAllText(p, "pertama");
            Ok("Tulis atomik membuat berkas yang belum ada",
               File.Exists(p) && File.ReadAllText(p) == "pertama");

            AtomicFile.WriteAllText(p, "kedua");
            Ok("Tulis kedua menimpa isi lama", File.ReadAllText(p) == "kedua");

            var sisa = Directory.GetFiles(dir, "*.ptmp*");
            Ok("Berkas sementara tidak tertinggal", sisa.Length == 0,
               string.Join(", ", sisa.Select(Path.GetFileName).ToArray()));

            // Berkas hosts Windows ber-atribut ReadOnly. Cara lama menolak
            // berkas seperti itu - dibuktikan di bawah, bukan diandaikan.
            var pRo = Path.Combine(dir, "readonly.txt");
            AtomicFile.WriteAllText(pRo, "awal");
            File.SetAttributes(pRo, FileAttributes.ReadOnly);
            var caraLamaMenolak = false;
            try { File.WriteAllText(pRo, "lewat cara lama"); }
            catch (UnauthorizedAccessException) { caraLamaMenolak = true; }
            Ok("File.WriteAllText memang menolak berkas ReadOnly", caraLamaMenolak);

            AtomicFile.WriteAllText(pRo, "sesudah");
            Ok("Tulis atomik tetap berhasil pada berkas ReadOnly",
               File.ReadAllText(pRo) == "sesudah");
            Ok("Atribut ReadOnly dikembalikan seperti semula",
               (File.GetAttributes(pRo) & FileAttributes.ReadOnly) != 0,
               File.GetAttributes(pRo).ToString());
            File.SetAttributes(pRo, FileAttributes.Normal);

            // Isi besar: memastikan penukarannya bukan cuma bekerja untuk berkas
            // mungil yang muat dalam satu blok.
            var besar = new string('x', 500 * 1024);
            AtomicFile.WriteAllText(p, besar);
            Ok("Isi besar tertulis utuh",
               new FileInfo(p).Length == besar.Length && File.ReadAllText(p) == besar,
               new FileInfo(p).Length.ToString());

            // Karantina: berkas cacat DIPINDAH, bukan dihapus - isinya harus
            // masih bisa dilihat pengguna sesudahnya.
            var pRusak = Path.Combine(dir, "rusak.ini");
            File.WriteAllText(pRusak, "isi yang mau diselamatkan");
            var karantina = AtomicFile.Karantina(pRusak, "rusak");
            Ok("Karantina memindahkan berkasnya",
               karantina != null && !File.Exists(pRusak) && File.Exists(karantina));
            Ok("Isi berkas yang dikarantina tidak hilang",
               karantina != null && File.ReadAllText(karantina) == "isi yang mau diselamatkan");
            Ok("Karantina berkas yang tidak ada mengembalikan null",
               AtomicFile.Karantina(Path.Combine(dir, "hantu.ini"), "rusak") == null);
        }

        static void UjiLaporanGalat()
        {
            Bagian("Laporan galat");
            var akarLama = Paths.Root;
            var akar = Path.Combine(Path.GetTempPath(),
                                    "phoron-crash-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                Directory.CreateDirectory(akar);
                Paths.Root = akar;

                var jalur = Crash.Tulis(new InvalidOperationException("contoh kegagalan"),
                                        "sedang menguji");
                Ok("Laporan galat tertulis", jalur != null && File.Exists(jalur), jalur ?? "(null)");

                var isi = jalur != null ? File.ReadAllText(jalur) : "";
                Ok("Laporan memuat pesan galatnya", isi.Contains("contoh kegagalan"));
                Ok("Laporan memuat konteksnya", isi.Contains("sedang menguji"));
                Ok("Laporan memuat versi Phoron", isi.Contains(AppInfo.Version));

                // Yang paling menjelaskan biasanya galat yang paling DALAM, jadi
                // seluruh rantainya harus ikut tercatat - bukan lapisan luarnya
                // saja, yang sering cuma berbunyi "operasi gagal".
                var berlapis = new Exception("lapisan luar",
                    new IOException("lapisan dalam yang sebenarnya menjelaskan"));
                var isiBerlapis = Crash.Susun(berlapis, "uji");
                Ok("Galat berlapis tercatat sampai ke dalam",
                   isiBerlapis.Contains("lapisan luar")
                   && isiBerlapis.Contains("lapisan dalam yang sebenarnya menjelaskan"));

                var kumpulan = new AggregateException(
                    new Exception("kembar satu"), new Exception("kembar dua"));
                var isiKumpulan = Crash.Susun(kumpulan, "uji");
                Ok("Galat berkumpul tidak menyembunyikan salah satunya",
                   isiKumpulan.Contains("kembar satu") && isiKumpulan.Contains("kembar dua"));

                // Pelapor ini dipanggil DARI penangan galat terakhir. Pelapor yang
                // ikut meledak adalah cara paling umum membuat lingkaran tak
                // berujung, jadi ia harus tahan terhadap masukan yang aneh.
                Ok("Exception null tidak membuat pelapor meledak",
                   Crash.Tulis(null, "uji") != null);
                Ok("Konteks null tidak membuat pelapor meledak",
                   Crash.Tulis(new Exception("x"), null) != null);

                // Bagian yang paling menolong saat menelusuri: apa yang sedang
                // dikerjakan Phoron tepat sebelum semuanya berantakan.
                var riwayat = new List<BarisLog>
                {
                    new BarisLog { Waktu = DateTime.Now, Teks = "Apache jalan di port 80." },
                    new BarisLog { Waktu = DateTime.Now, Teks = "Konfigurasi Nginx ditolak:" },
                };
                var isiRiwayat = Crash.Susun(new Exception("x"), "uji", riwayat);
                Ok("Riwayat Aktivitas ikut dilampirkan",
                   isiRiwayat.Contains("Apache jalan di port 80.")
                   && isiRiwayat.Contains("Konfigurasi Nginx ditolak:"));

                for (int i = 0; i < Crash.LaporanMaks + 6; i++)
                    Crash.Tulis(new Exception("ke-" + i), "banyak");
                var jumlah = Directory.GetFiles(Paths.Logs, "crash-*.log").Length;
                Ok("Laporan lama dibuang di atas batas",
                   jumlah <= Crash.LaporanMaks, jumlah.ToString());

                UjiPemasanganKait();
            }
            finally
            {
                Paths.Root = akarLama;
                try { Directory.Delete(akar, true); } catch { }
            }
        }

        /// <summary>
        /// Urutan pemasangan kait galat, diperiksa di SUMBERNYA.
        ///
        /// Harness ini tidak mereferensi WPF - dan sebaiknya tetap begitu - jadi
        /// kait dispatcher tidak bisa dibuktikan dari dalam sini. Yang bisa
        /// dijaga adalah hal yang paling gampang tergeser tanpa ketahuan:
        /// urutannya. Kait yang dipasang sesudah Engine dibuat tidak berguna
        /// untuk kegagalan yang paling mungkin terjadi saat start.
        /// </summary>
        static void UjiPemasanganKait()
        {
            var dirApp = CariFolderApp();
            if (dirApp == null)
            {
                Ok("Folder sumber Phoron.App ditemukan", false,
                   "tidak ketemu dari " + AppDomain.CurrentDomain.BaseDirectory);
                return;
            }

            var program = File.ReadAllText(Path.Combine(dirApp, "Program.cs"));
            var iKait = program.IndexOf("App.PasangPenangkapGalat()", StringComparison.Ordinal);
            var iRakit = program.IndexOf("EmbeddedAssemblies.Install()", StringComparison.Ordinal);
            var iEngine = program.IndexOf("new Phoron.Core.Engine(klien", StringComparison.Ordinal);

            Ok("Kait galat dipasang di Program.Main", iKait >= 0);
            Ok("Kait galat dipasang sebelum apa pun yang bisa gagal",
               iKait >= 0 && iRakit > iKait && iEngine > iKait,
               "kait=" + iKait + " rakit=" + iRakit + " engine=" + iEngine);
            Ok("Engine dibuat di dalam try saat start", iEngine >= 0
               && Regex.IsMatch(program, @"try\s*\{\s*var d = app\.Dispatcher;\s*engine = new Phoron\.Core\.Engine\(klien, "));

            // Penginisialisasi medan jalan sebelum badan konstruktor mana pun,
            // jadi tidak ada satu tempat pun yang bisa menangkapnya. Inilah yang
            // membuat phoron.ini terkunci berujung pada kematian saat start.
            var jendela = File.ReadAllText(Path.Combine(dirApp, "MainWindow.xaml.cs"));
            Ok("Engine tidak lagi dibuat sebagai penginisialisasi medan",
               !jendela.Contains("readonly Engine _engine = new Engine()"));
            Ok("MainWindow menerima Engine dari luar",
               jendela.Contains("public MainWindow(Engine engine"));
        }

        static void UjiIniRusak()
        {
            Bagian("INI yang cacat dilaporkan");
            var dir = Path.Combine(Paths.Tmp, "ini-rusak");
            Directory.CreateDirectory(dir);

            var bersih = Path.Combine(dir, "bersih.ini");
            File.WriteAllText(bersih, "[umum]" + Environment.NewLine + "nama=Phoron" + Environment.NewLine);
            var hBersih = Ini.Baca(bersih);
            Ok("Berkas bersih tidak dituduh rusak", !hBersih.Rusak && hBersih.Ada);
            Ok("Berkas bersih tetap terbaca isinya", hBersih.Isi.Get("umum", "nama") == "Phoron");

            // Bedanya "tidak ada" dengan "ada tapi cacat" adalah inti persoalan
            // di sini: yang pertama wajar, yang kedua tidak boleh ditimpa.
            var hilang = Ini.Baca(Path.Combine(dir, "tidak-ada.ini"));
            Ok("Berkas yang tidak ada bukan berkas rusak", !hilang.Ada && !hilang.Rusak);
            Ok("Ini.Load lama tetap mengembalikan kosong untuk berkas hilang",
               !Ini.Load(Path.Combine(dir, "tidak-ada.ini")).Sections.Any());

            var tanpaSama = Path.Combine(dir, "tanpa-sama.ini");
            File.WriteAllText(tanpaSama, "[umum]" + Environment.NewLine + "nama=Phoron"
                              + Environment.NewLine + "baris sampah tanpa apa pun" + Environment.NewLine);
            var h1 = Ini.Baca(tanpaSama);
            Ok("Baris tanpa tanda sama dengan dilaporkan", h1.Rusak, string.Join("; ", h1.Keluhan));
            Ok("Baris lain tetap terbaca walau ada yang cacat",
               h1.Isi.Get("umum", "nama") == "Phoron");

            var seksiTerbuka = Path.Combine(dir, "seksi.ini");
            File.WriteAllText(seksiTerbuka, "[umum" + Environment.NewLine + "nama=Phoron" + Environment.NewLine);
            Ok("Seksi tanpa kurung tutup dilaporkan", Ini.Baca(seksiTerbuka).Rusak);

            // Tanda khas berkas yang terpotong saat listrik mati.
            var terpotong = Path.Combine(dir, "terpotong.ini");
            File.WriteAllText(terpotong, "[umum]" + Environment.NewLine + "bahasa=bjn"
                              + Environment.NewLine + "nama=Pho" + new string('\0', 200));
            var h2 = Ini.Baca(terpotong);
            Ok("Byte NUL dikenali sebagai berkas terpotong",
               h2.Rusak && h2.Keluhan.Any(k => k.Contains("NUL")),
               string.Join("; ", h2.Keluhan));
            // Melaporkan saja tidak cukup: NUL terbaca sebagai bagian dari NILAI,
            // dan tanpa dibersihkan ia ikut tertulis ke berkas hasil penyelamatan
            // - yang lalu terbaca cacat lagi, selamanya.
            Ok("Byte NUL tidak ikut jadi bagian nilai",
               h2.Isi.Get("umum", "nama") == "Pho",
               "[" + h2.Isi.Get("umum", "nama") + "]");
            Ok("Nilai sebelum bagian yang terpotong tetap utuh",
               h2.Isi.Get("umum", "bahasa") == "bjn");
        }

        static void UjiSetelanRusak()
        {
            Bagian("Setelan yang cacat dikarantina");
            var akarLama = Paths.Root;
            var akar = Path.Combine(Path.GetTempPath(),
                                    "phoron-setelan-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                Directory.CreateDirectory(akar);
                Paths.Root = akar;
                Settings.KeluhanTerakhir = "";

                // phoron.ini yang terpotong, tapi bahasa=bjn MASIH terbaca di
                // dalamnya. Inilah yang dulu hilang selamanya: Load menghasilkan
                // Settings yang tampak sah, lalu Save() berikutnya - yang terjadi
                // sendiri saat mengecek pembaruan - menuliskan bawaan kembali ke
                // berkas, menimpa baris yang sebenarnya masih selamat.
                var berkas = Paths.SettingsFile;
                File.WriteAllText(berkas,
                    "[umum]" + Environment.NewLine +
                    "bahasa=bjn" + Environment.NewLine +
                    "terminal=powershell" + Environment.NewLine +
                    "tema=gel" + new string('\0', 120));

                var hasil = Settings.Muat();
                Ok("Setelan cacat dikenali sebagai cacat",
                   hasil.Asal == Settings.Sumber.Rusak, hasil.Asal.ToString());
                Ok("Nilai yang masih terbaca tetap terpakai",
                   hasil.Setelan.Bahasa == "bjn" && hasil.Setelan.Terminal == "powershell",
                   hasil.Setelan.Bahasa + " / " + hasil.Setelan.Terminal);

                hasil.Setelan.Save();

                var karantina = Directory.GetFiles(akar, "phoron.ini.rusak-*");
                Ok("Berkas cacat dikarantina sebelum ditimpa", karantina.Length == 1,
                   karantina.Length.ToString());
                Ok("Isi lama masih bisa dibaca dari karantina",
                   karantina.Length == 1 && File.ReadAllText(karantina[0]).Contains("bahasa=bjn"));
                Ok("Keluhannya disiapkan untuk ditampilkan",
                   Settings.KeluhanTerakhir.Contains("phoron.ini"), Settings.KeluhanTerakhir);
                Ok("Setelan baru tetap tertulis", File.Exists(berkas)
                   && File.ReadAllText(berkas).Contains("bahasa=bjn"));

                // Karantina sekali saja, bukan tiap kali menyimpan.
                hasil.Setelan.Save();
                Ok("Penyimpanan berikutnya tidak mengarantina lagi",
                   Directory.GetFiles(akar, "phoron.ini.rusak-*").Length == 1);

                // Berkas yang sehat tidak boleh ikut dikarantina.
                Settings.KeluhanTerakhir = "";
                var sehat = Settings.Muat();
                Ok("Berkas yang sehat dibaca sebagai sehat",
                   sehat.Asal == Settings.Sumber.Terbaca, sehat.Asal.ToString());
                sehat.Setelan.Save();
                Ok("Berkas yang sehat tidak dikarantina",
                   Directory.GetFiles(akar, "phoron.ini.rusak-*").Length == 1);

                // Profil yang rusak: dilewati, tapi dilaporkan dan tidak dihapus.
                Directory.CreateDirectory(Paths.Profiles);
                var pRusak = Path.Combine(Paths.Profiles, "rusak.ini");
                File.WriteAllText(pRusak, "[profil]" + Environment.NewLine
                                  + "nama=Rusak" + Environment.NewLine + "baris sampah");
                var keluhan = new List<string>();
                ProfileStore.LoadAll(keluhan);
                Ok("Profil cacat dilaporkan, bukan dilewati diam-diam",
                   keluhan.Count >= 1, string.Join(" | ", keluhan.ToArray()));
                Ok("Profil cacat tidak ikut hilang dari disk", File.Exists(pRusak));
            }
            finally
            {
                Paths.Root = akarLama;
                Settings.KeluhanTerakhir = "";
                try { Directory.Delete(akar, true); } catch { }
            }
        }

        /// <summary>
        /// Pemasang dan aplikasi harus sepakat soal bahasa.
        ///
        /// Kode bahasa di [Languages] dipakai apa adanya sebagai nilai "bahasa"
        /// di phoron.ini. Satu huruf beda - "jw" bukan "jv" - membuat Phoron
        /// menganggapnya tidak sah lalu diam-diam jatuh ke Indonesia, dan orang
        /// yang baru saja memilih Basa Jawa di pemasang tidak pernah tahu
        /// kenapa pilihannya diabaikan.
        ///
        /// Diperiksa di sumber .iss karena harness ini tidak merakit installer;
        /// Inno Setup pun hanya ada di CI.
        /// </summary>
        static void UjiBahasaPemasang()
        {
            Bagian("Bahasa pemasang");
            var iss = CariBerkasPemasang();
            if (iss == null)
            {
                Ok("Berkas installer\\setup.iss ditemukan", false,
                   "tidak ketemu dari " + AppDomain.CurrentDomain.BaseDirectory);
                return;
            }
            var teks = File.ReadAllText(iss);

            // Kerusakan yang pernah benar-benar terjadi: karakter TAB sungguhan
            // tertulis di tempat "\t" seharusnya berada, sehingga jalur
            // {sys}\taskkill.exe berubah jadi berkas yang tidak pernah ada -
            // dan jalur paksa penutupan Phoron diam-diam tidak berbuat apa-apa
            // selama beberapa rilis. Tidak ada TAB yang sah di berkas ini.
            Ok("Tidak ada karakter TAB di skrip pemasang",
               teks.IndexOf('\t') < 0,
               "TAB pertama di indeks " + teks.IndexOf('\t'));

            // MsgBox biasa tidak ikut ditekan /SUPPRESSMSGBOXES: upgrade senyap
            // ke 1.42.1 tertahan sepuluh menit di "Close Phoron now?". Di sisi
            // pemasangan hanya SuppressibleMsgBox yang boleh; satu-satunya MsgBox
            // ada di pencopotan, yang dijaga "if UninstallSilent then Exit".
            var kodePascal = teks.Substring(Math.Max(0, teks.IndexOf("[Code]", StringComparison.Ordinal)));
            int pencopotan = kodePascal.IndexOf("procedure CurUninstallStepChanged", StringComparison.Ordinal);
            var sisiPasang = pencopotan > 0 ? kodePascal.Substring(0, pencopotan) : kodePascal;
            int polos = Regex.Matches(sisiPasang, @"(?<!Suppressible)MsgBox\(").Count;
            Ok("Dialog pemasangan bisa ditekan /SUPPRESSMSGBOXES (SuppressibleMsgBox)",
               polos == 0 && Regex.Matches(sisiPasang, @"SuppressibleMsgBox\(").Count == 3,
               polos + " MsgBox biasa");
            // Pencopotan saat Phoron hidup meninggalkan phorond.exe terkunci dan
            // layanan yang jalan dari folder separuh terhapus.
            int awalCopot = kodePascal.IndexOf("function InitializeUninstall", StringComparison.Ordinal);
            Ok("Pencopot menutup Phoron yang masih berjalan lebih dulu",
               awalCopot > pencopotan && pencopotan > 0
               && kodePascal.Substring(awalCopot).Contains("CheckForMutexes('Phoron.SingleInstance,Phoron.Daemon')")
               && kodePascal.Substring(awalCopot).Contains("TutupPhoron()"));
            // phorond.exe 64-bit dan butuh Windows 10: di bawah itu pemasangan
            // "berhasil" lalu Phoron tidak bisa dibuka.
            var minimum = Regex.Match(teks, @"(?m)^MinVersion\s*=\s*(\d+)\.");
            Ok("Pemasang menolak Windows sebelum 10",
               minimum.Success && int.Parse(minimum.Groups[1].Value) >= 10, minimum.Value);
            Ok("Pemasang menolak Windows 32-bit",
               Regex.IsMatch(teks, @"(?m)^ArchitecturesAllowed\s*=\s*x64compatible\s*$"));
            Ok("AppMutex tidak dipakai (menghadang upgrade senyap)",
               !Regex.IsMatch(teks, @"(?m)^AppMutex\s*="));
            Ok("Dialog hapus data saat pencopotan tetap dijaga UninstallSilent",
               pencopotan > 0 && kodePascal.Substring(pencopotan).Contains("if UninstallSilent then Exit;"));

            var blokBahasa = Blok(teks, "[Languages]");
            var kode = new List<string>();
            foreach (Match m in Regex.Matches(blokBahasa, "Name:\\s*\"([^\"]+)\""))
                kode.Add(m.Groups[1].Value);

            Ok("Pemasang menawarkan empat bahasa", kode.Count == 4,
               string.Join(", ", kode.ToArray()));
            Ok("Tiap kode bahasa pemasang dikenal Phoron",
               kode.All(k => Lang.Sah(k)),
               string.Join(", ", kode.Where(k => !Lang.Sah(k)).ToArray()));
            Ok("Tidak ada bahasa Phoron yang terlewat di pemasang",
               Lang.Semua.All(k => kode.Contains(k)),
               string.Join(", ", Lang.Semua.Where(k => !kode.Contains(k)).ToArray()));
            Ok("Indonesia terdaftar pertama, jadi ia yang jadi bawaan",
               kode.Count > 0 && kode[0] == Lang.Indonesia,
               kode.Count > 0 ? kode[0] : "(kosong)");

            // Tanpa keduanya, Windows berbahasa Inggris akan memilih Inggris
            // sendiri - padahal bahasa asal aplikasi ini Indonesia.
            Ok("Dialog bahasa selalu ditampilkan",
               Regex.IsMatch(teks, @"(?m)^\s*ShowLanguageDialog\s*=\s*yes"));
            Ok("Bahasa tidak ditebak dari lokal Windows",
               Regex.IsMatch(teks, @"(?m)^\s*LanguageDetectionMethod\s*=\s*none"));

            // Pilihan bahasa harus benar-benar sampai ke phoron.ini.
            Ok("Bahasa pilihan ditulis ke phoron.ini",
               teks.Contains("SetIniString('umum', 'bahasa', sekarang, ini)"));
            Ok("Bahasa hanya ditulis ulang kalau pilihannya berubah",
               teks.Contains("bahasa_pemasang"));

            // CustomMessage yang tidak punya padanan gagal saat PEMASANGAN
            // berjalan, bukan saat dirakit - jadi kesalahannya baru ketahuan di
            // komputer orang lain.
            var didefinisikan = new Dictionary<string, HashSet<string>>();
            foreach (Match m in Regex.Matches(Blok(teks, "[CustomMessages]"),
                                              @"(?m)^\s*(\w+)\.(\w+)\s*="))
            {
                var nama = m.Groups[2].Value;
                if (!didefinisikan.ContainsKey(nama))
                    didefinisikan[nama] = new HashSet<string>();
                didefinisikan[nama].Add(m.Groups[1].Value);
            }

            var dipakai = new HashSet<string>();
            foreach (Match m in Regex.Matches(teks, @"\{cm:(\w+)\}"))
                dipakai.Add(m.Groups[1].Value);
            foreach (Match m in Regex.Matches(teks, @"CustomMessage\('(\w+)'\)"))
                dipakai.Add(m.Groups[1].Value);

            Ok("Pesan khusus memang dipakai di skrip", dipakai.Count >= 10,
               dipakai.Count.ToString());
            // Kalau pencari bloknya rusak, daftar di bawah jadi kosong dan
            // seluruh pemeriksaan berikutnya lulus tanpa memeriksa apa pun.
            Ok("Daftar pesan khusus terbaca dari berkasnya",
               didefinisikan.Count >= 10, didefinisikan.Count.ToString());

            var kurang = new List<string>();
            foreach (var nama in dipakai.OrderBy(x => x))
            {
                HashSet<string> punya;
                if (!didefinisikan.TryGetValue(nama, out punya)) { kurang.Add(nama + " (tidak ada sama sekali)"); continue; }
                foreach (var k in Lang.Semua)
                    if (!punya.Contains(k)) kurang.Add(nama + "/" + k);
            }
            Ok("Tiap pesan khusus punya padanan di keempat bahasa",
               kurang.Count == 0, string.Join(", ", kurang.ToArray()));

            // Entri [Messages] tanpa awalan bahasa berlaku untuk SEMUA bahasa.
            // Itulah keadaan sebelum pemasang punya lebih dari satu bahasa, dan
            // akibatnya teks Indonesia ikut muncul saat memilih English.
            var tanpaAwalan = new List<string>();
            foreach (var baris in Blok(teks, "[Messages]")
                     .Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries))
            {
                var t = baris.Trim();
                if (t.Length == 0 || t[0] == ';') continue;
                var sama = t.IndexOf('=');
                if (sama <= 0) continue;
                var kunci = t.Substring(0, sama).Trim();
                if (kunci.IndexOf('.') < 0) tanpaAwalan.Add(kunci);
            }
            Ok("Tiap pesan bawaan diberi awalan bahasa",
               tanpaAwalan.Count == 0, string.Join(", ", tanpaAwalan.ToArray()));
        }

        /// <summary>
        /// Isi satu bagian berkas .iss, dari judulnya sampai judul berikutnya.
        ///
        /// Judulnya dicari HARUS di awal baris. Versi pertama fungsi ini memakai
        /// IndexOf biasa, dan ia menemukan "[CustomMessages]" yang kebetulan
        /// disebut di dalam komentar di atas bagiannya - sehingga bloknya
        /// terbaca kosong dan dua uji di bawah lulus tanpa memeriksa apa pun.
        /// </summary>
        static string Blok(string teks, string judul)
        {
            var awal = Regex.Match(teks, @"(?m)^" + Regex.Escape(judul) + @"\s*$");
            if (!awal.Success) return "";
            var i = awal.Index + awal.Length;
            var j = Regex.Match(teks.Substring(i), @"(?m)^\[[A-Za-z]+\]\s*$");
            return j.Success ? teks.Substring(i, j.Index) : teks.Substring(i);
        }

        static string CariBerkasPemasang()
        {
            var d = new DirectoryInfo(AppDomain.CurrentDomain.BaseDirectory);
            while (d != null)
            {
                var calon = Path.Combine(d.FullName, Path.Combine("installer", "setup.iss"));
                if (File.Exists(calon)) return calon;
                d = d.Parent;
            }
            return null;
        }

        /// <summary>
        /// Sisi aplikasi dari perpindahan bahasa pemasang ke Phoron.
        ///
        /// Pemasang menulis dua kunci ke phoron.ini: "bahasa" yang dikenal
        /// Phoron, dan "bahasa_pemasang" yang TIDAK dikenalnya. Yang kedua
        /// dipakai untuk membedakan "pengguna mengubah bahasa di dalam Phoron"
        /// dari "pengguna memilih bahasa lain di pemasang", supaya pemasangan
        /// ulang tidak mengembalikan pilihan orang tanpa sebab.
        ///
        /// Itu hanya bekerja kalau kunci asing benar-benar selamat melewati
        /// Settings.Save(), yang memuat ulang berkasnya lalu menulis ulang
        /// seluruhnya. Di situlah uji ini berdiri.
        /// </summary>
        static void UjiBahasaDariPemasang()
        {
            Bagian("Bahasa dari pemasang");
            var akarLama = Paths.Root;
            var akar = Path.Combine(Path.GetTempPath(),
                                    "phoron-bhs-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                Directory.CreateDirectory(akar);
                Paths.Root = akar;

                // Persis bentuk yang ditinggalkan pemasang sesudah memilih Jawa.
                File.WriteAllText(Paths.SettingsFile,
                    "[umum]" + Environment.NewLine +
                    "bahasa=jv" + Environment.NewLine +
                    "bahasa_pemasang=jv" + Environment.NewLine);

                var setelan = Settings.Load();
                Ok("Bahasa pilihan pemasang terbaca Phoron", setelan.Bahasa == "jv", setelan.Bahasa);

                setelan.Save();
                var isi = File.ReadAllText(Paths.SettingsFile);
                Ok("Bahasa tetap tersimpan sesudah menyimpan setelan",
                   isi.Contains("bahasa=jv"));
                Ok("Kunci milik pemasang tidak ikut terhapus",
                   isi.Contains("bahasa_pemasang=jv"), isi.Replace(Environment.NewLine, " | "));

                // Pengguna lalu mengganti bahasa dari dalam Phoron.
                setelan.Bahasa = Lang.Banjar;
                setelan.Save();
                var isi2 = File.ReadAllText(Paths.SettingsFile);
                Ok("Perubahan bahasa dari dalam Phoron tersimpan",
                   isi2.Contains("bahasa=bjn"));
                Ok("Catatan pilihan pemasang tetap utuh sesudahnya",
                   isi2.Contains("bahasa_pemasang=jv"));

                // Kode yang tidak dikenal tidak boleh membuat layar jadi aneh.
                File.WriteAllText(Paths.SettingsFile,
                    "[umum]" + Environment.NewLine + "bahasa=zz" + Environment.NewLine);
                Ok("Kode bahasa yang tidak dikenal jatuh ke Indonesia",
                   Settings.Load().Bahasa == Lang.Indonesia);
            }
            finally
            {
                Paths.Root = akarLama;
                try { Directory.Delete(akar, true); } catch { }
            }
        }

        /// <summary>
        /// "(tidak dipakai)" harus benar-benar berarti tidak dipakai.
        ///
        /// Gejalanya di mesin pengguna: profil yang MySQL-nya dikosongkan tetap
        /// menyalakan MySQL - dan yang dinyalakan adalah versi TERTINGGI di
        /// seluruh folder bin yang dipindai, yaitu MariaDB 10.1.38 milik XAMPP
        /// di D:\xampp. Phoron menyalakan basis data milik pemasangan lain, di
        /// port 3306, tanpa diminta, dan panel Perhatian tidak berkata apa-apa.
        ///
        /// Sebabnya Pakai() memperlakukan id kosong sama dengan id yang disebut
        /// profil tapi tidak ada di komputer ini, lalu memakai penggantian
        /// antar-perangkat. Uji ini menjaga keduanya tetap berbeda: yang kedua
        /// HARUS tetap bekerja, sebab itulah yang membuat profil tetap jalan
        /// saat dibawa ke laptop lain.
        /// </summary>
        static void UjiVersiTidakDipakai()
        {
            Bagian("Versi yang tidak dipakai");
            var akarLama = Paths.Root;
            EngineUji u = null;
            var akar = Path.Combine(Path.GetTempPath(),
                                    "phoron-pakai-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                Directory.CreateDirectory(akar);
                Paths.Root = akar;

                // Folder bin tiruan. Nama foldernya sudah menyebut versi, jadi
                // pemindai tidak perlu menjalankan binernya sama sekali.
                var bin = Path.Combine(akar, "binpalsu");
                BuatPaket(bin, Path.Combine("php", "php-8.3.12-Win32-vs16-x64"), "php.exe");
                BuatPaket(bin, Path.Combine("apache", "httpd-2.4.57-win64-VS16"),
                          Path.Combine("bin", "httpd.exe"));
                BuatPaket(bin, Path.Combine("mysql", "mysql-5.7.38-winx64"),
                          Path.Combine("bin", "mysqld.exe"));
                // Yang paling tinggi versinya - inilah yang dulu terpilih
                // diam-diam, meniru MariaDB 10.1.38 milik XAMPP.
                BuatPaket(bin, Path.Combine("mysql", "mariadb-10.1.38-winx64"),
                          Path.Combine("bin", "mysqld.exe"));

                File.WriteAllText(Paths.SettingsFile,
                    "[umum]" + Environment.NewLine +
                    "bin_roots=" + bin + Environment.NewLine +
                    "profil_aktif=tanpa-db" + Environment.NewLine +
                    "kelola_hosts=0" + Environment.NewLine +
                    "vhost_otomatis=0" + Environment.NewLine);

                Directory.CreateDirectory(Paths.Profiles);
                File.WriteAllText(Path.Combine(Paths.Profiles, "tanpa-db.ini"),
                    "[profil]" + Environment.NewLine +
                    "nama=Tanpa MySQL" + Environment.NewLine +
                    "php=php-8.3.12-Win32-vs16-x64" + Environment.NewLine +
                    "apache=httpd-2.4.57-win64-VS16" + Environment.NewLine +
                    "mysql=" + Environment.NewLine);

                u = new EngineUji();
                var e = u.E;
                e.Reload();
                Ok("Folder bin tiruan terbaca",
                   e.Of(BinKind.MySql).Count() == 2, e.Of(BinKind.MySql).Count().ToString());

                // Profil aktif dipilih lewat phoron.ini, sama seperti di
                // aplikasinya - Active memang tidak boleh disetel dari luar.
                Ok("Profil tanpa MySQL jadi profil aktif",
                   e.Active != null && e.Active.FileName == "tanpa-db",
                   e.Active != null ? e.Active.FileName : "(null)");

                // Inilah yang membuktikan kerusakannya.
                Ok("Profil tanpa MySQL tidak memakai MySQL mana pun",
                   e.MySql == null, e.MySql != null ? e.MySql.Id : "(null)");
                Ok("PHP dan Apache yang disebut profil tetap terpakai",
                   e.Php != null && e.Apache != null);
                Ok("Tidak ada penyesuaian yang dilaporkan untuk profil ini",
                   e.Penyesuaian().Count == 0,
                   string.Join(" | ", e.Penyesuaian().ToArray()));

                // Sisi sebaliknya: versi yang DISEBUT profil tapi tidak ada di
                // komputer ini harus tetap diganti - itulah penyesuaian antar
                // perangkat, dan ia tidak boleh ikut mati oleh perbaikan ini.
                e.Active.MySqlId = "mysql-9.9.9-winx64";
                Ok("Versi yang disebut tapi tidak ada tetap diganti",
                   e.MySql != null, "(null)");
                Ok("Penggantinya dilaporkan, tidak diam-diam",
                   e.Penyesuaian().Any(x => x.Contains("mysql-9.9.9-winx64")),
                   string.Join(" | ", e.Penyesuaian().ToArray()));

                e.Active.MySqlId = "";
                Ok("Dikosongkan lagi, MySQL kembali tidak dipakai", e.MySql == null);

                e.Active.ApacheId = "";
                Ok("Profil tanpa web server tidak memakai web", !e.Active.PakaiWeb);
            }
            finally
            {
                if (u != null) u.Dispose();
                Paths.Root = akarLama;
                try { Directory.Delete(akar, true); } catch { }
            }
        }

        /// <summary>Folder paket tiruan: cukup ada exe-nya, isinya tidak dibaca.</summary>
        static void BuatPaket(string akarBin, string relatif, string exe)
        {
            var folder = Path.Combine(akarBin, relatif);
            var berkas = Path.Combine(folder, exe);
            Directory.CreateDirectory(Path.GetDirectoryName(berkas));
            File.WriteAllText(berkas, "");
        }

        /// <summary>
        /// Layanan yang tidak dipakai profil tidak boleh diperlakukan sebagai
        /// kegagalan, dan portnya tidak boleh diperiksa sama sekali.
        ///
        /// Dua gejalanya sama-sama bikin bingung. Profil yang hanya menjalankan
        /// MySQL menyalakan titik MERAH di sisi web setiap kali tombol Nyalakan
        /// ditekan, lengkap dengan baris "Profil belum menunjuk web server" -
        /// padahal memang tidak diminta. Dan profil tanpa MySQL mengeluh port
        /// 3306 dipegang orang lain, padahal yang memegangnya sering justru
        /// Laragon atau XAMPP milik orang itu sendiri yang sedang dipakai.
        /// </summary>
        static void UjiLayananTidakDipakai()
        {
            Bagian("Layanan yang tidak dipakai");

            var pWeb = new Profile { ApacheId = "httpd-2.4.57-win64-VS16", WebServer = "apache" };
            Ok("Profil dengan Apache dianggap memakai web", pWeb.PakaiWeb);
            Ok("Profil dengan Apache tapi tanpa MySQL", !pWeb.PakaiMySql);

            // Yang dilihat adalah web server YANG DIPILIH, bukan sembarang yang
            // terisi: profil bernginx dengan Apache terisi tetap tidak punya web.
            var pNginx = new Profile { ApacheId = "httpd-2.4.57-win64-VS16", NginxId = "", WebServer = "nginx" };
            Ok("Nginx dipilih tapi kosong berarti tidak memakai web", !pNginx.PakaiWeb);
            pNginx.NginxId = "nginx-1.27.1";
            Ok("Nginx terisi berarti memakai web", pNginx.PakaiWeb);
            Ok("Yang dibaca id web server yang dipilih", pNginx.WebId == "nginx-1.27.1", pNginx.WebId);

            // ---- port layanan yang tidak dipakai tidak diperiksa ----
            var port = PortBebas();
            var pendengar = new System.Net.Sockets.TcpListener(
                System.Net.IPAddress.Loopback, port);
            pendengar.Start();
            try
            {
                Ok("Port percobaan benar-benar terpakai", !PortCheck.IsFree(port), port.ToString());

                var tanpaDb = new Profile
                {
                    ApacheId = "httpd-2.4.57-win64-VS16",
                    WebServer = "apache",
                    MySqlId = "",
                    HttpPort = PortBebas(),
                    MySqlPort = port,
                };
                Ok("Port MySQL tidak diperiksa saat MySQL tidak dipakai",
                   PortCheck.Conflicts(tanpaDb, false).Count == 0,
                   string.Join(" | ", PortCheck.Conflicts(tanpaDb, false)
                       .Select(x => x.Describe()).ToArray()));

                tanpaDb.MySqlId = "mysql-5.7.38-winx64";
                Ok("Port MySQL diperiksa lagi begitu MySQL dipakai",
                   PortCheck.Conflicts(tanpaDb, false).Any(x => x.Port == port));

                var tanpaWeb = new Profile
                {
                    ApacheId = "",
                    WebServer = "apache",
                    MySqlId = "",
                    HttpPort = port,
                    MySqlPort = PortBebas(),
                };
                Ok("Port web tidak diperiksa saat web tidak dipakai",
                   PortCheck.Conflicts(tanpaWeb, false).Count == 0);
            }
            finally { try { pendengar.Stop(); } catch { } }
        }

        /// <summary>Port tinggi yang sedang bebas, untuk dipakai percobaan.</summary>
        static int PortBebas()
        {
            for (var p = 34100; p < 34200; p++)
                if (PortCheck.IsFree(p)) return p;
            return 34199;
        }

        /// <summary>
        /// Panel keluaran Node memakai penggolong warna yang sama dengan panel
        /// Aktivitas di Beranda, jadi penggolongnya harus mengenal dua hal yang
        /// tidak pernah muncul di Beranda: keluaran perkakas Node yang selalu
        /// berbahasa Inggris, dan penanda Phoron sendiri yang IKUT berganti
        /// bahasa.
        ///
        /// Yang kedua itu gampang terlewat. Menerjemahkan "-- dihentikan --"
        /// tanpa menambahkan padanannya ke daftar kata membuat baris yang sama
        /// kehilangan warnanya begitu bahasanya diganti.
        /// </summary>
        static void UjiKeluaranNode()
        {
            Bagian("Keluaran Node");

            Ok("npm ERR! dianggap galat",
               LogWarna.Golongkan("npm ERR! code ELIFECYCLE") == JenisPesan.Galat);
            Ok("Port terpakai dianggap galat",
               LogWarna.Golongkan("Error: listen EADDRINUSE: address already in use :::3000")
               == JenisPesan.Galat);
            Ok("Modul hilang dianggap galat",
               LogWarna.Golongkan("Cannot find module 'next'") == JenisPesan.Galat);
            Ok("npm WARN dianggap peringatan",
               LogWarna.Golongkan("npm WARN deprecated") == JenisPesan.Peringatan);
            Ok("Server siap dianggap berhasil",
               LogWarna.Golongkan("  - Ready in 1.2s") == JenisPesan.Berhasil);

            // Penanda milik Phoron, di keempat bahasa.
            Ok("Penanda dihentikan berwarna sama di tiap bahasa",
               LogWarna.Golongkan("-- dihentikan --") == JenisPesan.Berhasil
               && LogWarna.Golongkan("-- stopped --") == JenisPesan.Berhasil
               && LogWarna.Golongkan("-- dipateni --") == JenisPesan.Berhasil
               && LogWarna.Golongkan("-- dipajahakan --") == JenisPesan.Berhasil);

            Ok("Proses yang berakhir dengan galat berwarna merah",
               LogWarna.Golongkan("-- proses berakhir dengan galat (kode 1) --") == JenisPesan.Galat
               && LogWarna.Golongkan("-- process ended with an error (code 1) --") == JenisPesan.Galat
               && LogWarna.Golongkan("-- proses rampung kanthi galat (kode 1) --") == JenisPesan.Galat
               && LogWarna.Golongkan("-- proses baranti lawan kasalahan (kode 1) --") == JenisPesan.Galat);

            // Berakhir dengan kode 0 BUKAN kegagalan, jadi tidak boleh merah.
            Ok("Proses yang berakhir normal tidak diwarnai galat",
               LogWarna.Golongkan("-- proses berakhir (kode 0) --") != JenisPesan.Galat
               && LogWarna.Golongkan("-- process ended (code 0) --") != JenisPesan.Galat);

            // Teks halaman Node benar-benar berganti saat bahasanya diganti -
            // inilah keluhan yang memulai perbaikan ini.
            try
            {
                Lang.Pakai(Lang.Inggris);
                Ok("Status proyek ikut berganti bahasa",
                   Lang.T("jalan") == "running" && Lang.T("berhenti") == "stopped"
                   && Lang.T("folder hilang") == "folder missing",
                   Lang.T("jalan") + " / " + Lang.T("berhenti") + " / " + Lang.T("folder hilang"));
                Ok("Penanda keluaran ikut berganti bahasa",
                   Lang.T("-- dihentikan --") == "-- stopped --");
                Ok("Pesan berparameter tetap menyisipkan nilainya",
                   Lang.T("Proyek {0} siap di {1}", "kalsel", "http://localhost:3000")
                   == "Project kalsel is ready at http://localhost:3000",
                   Lang.T("Proyek {0} siap di {1}", "kalsel", "http://localhost:3000"));
            }
            finally { Lang.Pakai(Lang.Indonesia); }
        }

        /// <summary>
        /// Mematikan Virtual Host harus benar-benar terlihat di UI.
        ///
        /// Tanpa Virtual Host, nama .test tidak dilayani vhost mana pun - dan
        /// kalau masih tertinggal di berkas hosts, ia dijawab vhost bawaan: satu
        /// alamat membalas galat 500, yang lain isi proyek yang sama sekali
        /// berbeda. Mengosongkan blok hosts urusan daemon (diuji di daemon/);
        /// yang dijaga di sini adalah alamat yang DITAMPILKAN, catatan nama, dan
        /// tawaran mendaftarkan nama.
        /// </summary>
        static void UjiVirtualHostMati()
        {
            Bagian("Virtual Host dimatikan");
            var akarLama = Paths.Root;
            var hostsLama = Paths.HostsFile;
            EngineUji u = null;
            var akar = Path.Combine(Path.GetTempPath(),
                                    "phoron-vh-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                Directory.CreateDirectory(akar);
                Paths.Root = akar;
                var hosts = Path.Combine(akar, "hosts");
                Paths.HostsFile = hosts;
                File.WriteAllText(hosts, "127.0.0.1 localhost" + Environment.NewLine
                                         + "10.0.0.1 kantor.internal" + Environment.NewLine);

                // Dua folder proyek: yang kedua hanya terjangkau lewat Virtual
                // Host, sebab akar yang dilayani Apache cuma yang pertama.
                var utama = Path.Combine(akar, "proyek");
                var kedua = Path.Combine(akar, "proyek-lain");
                Directory.CreateDirectory(Path.Combine(utama, "toko"));
                Directory.CreateDirectory(Path.Combine(kedua, "gudang"));
                // Nama yang bentrok: dua folder "kembar" di akar berbeda akan
                // memperebutkan host kembar.test, dan pemindai mencatatnya.
                Directory.CreateDirectory(Path.Combine(utama, "kembar"));
                Directory.CreateDirectory(Path.Combine(kedua, "kembar"));

                Directory.CreateDirectory(Paths.Profiles);
                File.WriteAllText(Path.Combine(Paths.Profiles, "uji.ini"),
                    "[profil]" + Environment.NewLine +
                    "nama=Uji" + Environment.NewLine +
                    "folder_proyek=" + utama + ";" + kedua + Environment.NewLine +
                    "akhiran_situs=test" + Environment.NewLine);

                File.WriteAllText(Paths.SettingsFile,
                    "[umum]" + Environment.NewLine +
                    "profil_aktif=uji" + Environment.NewLine +
                    "auto_vhost=1" + Environment.NewLine +
                    "kelola_hosts=1" + Environment.NewLine);

                u = new EngineUji();
                var e = u.E;
                e.Reload();
                Ok("Keempat situs terbaca", e.Sites.Count == 4, e.Sites.Count.ToString());
                Ok("Nama yang bentrok dicatat saat Virtual Host menyala",
                   e.SiteWarnings.Any(w => w.Contains("kembar.test")),
                   string.Join(" | ", e.SiteWarnings.ToArray()));

                var toko = e.Sites.FirstOrDefault(x => x.Folder == "toko");
                var gudang = e.Sites.FirstOrDefault(x => x.Folder == "gudang");
                Ok("Situs dari kedua folder proyek ditemukan", toko != null && gudang != null);

                // --- Virtual Host menyala ---
                Ok("Alamat memakai nama .test saat Virtual Host menyala",
                   e.SiteUrl(toko) == "http://toko.test/", e.SiteUrl(toko));
                Ok("Nama .test ditawarkan untuk didaftarkan saat Virtual Host menyala",
                   HostsTool.SemuaNamaSitus().Contains("toko.test"),
                   string.Join(", ", HostsTool.SemuaNamaSitus().ToArray()));
                Ok("Nama yang belum ada di hosts terbaca belum terdaftar",
                   HostsTool.BelumTerdaftar().Contains("toko.test"));

                // --- Virtual Host dimatikan ---
                // Settings.Save hanya mengirim ubah_setelan ke daemon; phoron.ini
                // ditulis daemon, jadi di sini berkasnya ditulis sendiri - seperti
                // yang akan dilakukan daemon - supaya HostsTool membacanya.
                e.Settings.AutoVhost = false;
                e.Settings.Save();
                File.WriteAllText(Paths.SettingsFile,
                    "[umum]" + Environment.NewLine +
                    "profil_aktif=uji" + Environment.NewLine +
                    "auto_vhost=0" + Environment.NewLine +
                    "kelola_hosts=1" + Environment.NewLine);
                e.RefreshSites();

                // Alamat yang ditampilkan harus yang BENAR-BENAR bekerja.
                Ok("Alamat berubah jadi jalur localhost",
                   e.SiteUrl(toko) == "http://localhost/toko/", e.SiteUrl(toko));
                Ok("Situs di folder proyek kedua dinyatakan tidak terjangkau",
                   e.SiteUrl(gudang) == "", "[" + e.SiteUrl(gudang) + "]");

                // Dan tidak ada lagi yang ditawarkan untuk didaftarkan.
                Ok("Tidak ada nama yang perlu didaftarkan lagi",
                   HostsTool.SemuaNamaSitus().Count == 0,
                   string.Join(", ", HostsTool.SemuaNamaSitus().ToArray()));

                // Seluruh catatan pemindai situs bicara soal NAMA host. Tanpa
                // Virtual Host nama itu tidak dipakai siapa pun, jadi keberatan
                // tentang nama yang bentrok tidak berlaku lagi - dan panel
                // catatan yang bicara soal hal yang tidak berlaku cuma melatih
                // orang mengabaikannya.
                Ok("Catatan nama host hilang saat Virtual Host mati",
                   e.SiteWarnings.Count == 0,
                   string.Join(" | ", e.SiteWarnings.ToArray()));

                // --- dinyalakan lagi: harus pulih seutuhnya ---
                e.Settings.AutoVhost = true;
                e.Settings.Save();
                e.RefreshSites();
                Ok("Dinyalakan lagi, alamatnya kembali memakai .test",
                   e.SiteUrl(toko) == "http://toko.test/", e.SiteUrl(toko));
                Ok("Dinyalakan lagi, catatan nama host kembali muncul",
                   e.SiteWarnings.Any(w => w.Contains("kembar.test")));
            }
            finally
            {
                if (u != null) u.Dispose();
                Paths.Root = akarLama;
                Paths.HostsFile = hostsLama;
                try { Directory.Delete(akar, true); } catch { }
            }
        }

        static void UjiIni()
        {
            Bagian("Ini");
            var path = Path.Combine(Paths.Tmp, "coba.ini");
            var ini = new Ini();
            ini.Set("umum", "nama", "Phoron");
            ini.Set("umum", "angka", "42");
            ini.Set("lain", "kosong", "");
            ini.Save(path);

            var lagi = Ini.Load(path);
            Ok("Ini bolak-balik teks", lagi.Get("umum", "nama") == "Phoron");
            Ok("Ini baca angka", lagi.GetInt("umum", "angka", 0) == 42);
            Ok("Ini nilai bawaan", lagi.GetInt("umum", "tidakada", 7) == 7);
            Ok("Ini seksi kedua", lagi.Get("lain", "kosong") == "");

            lagi.Set("umum", "nama", "Baru");
            Ok("Ini menimpa bukan menggandakan",
                lagi.Items("umum").Count(kv => kv.Key == "nama") == 1);
        }

        static void UjiPemindai()
        {
            Bagian("BinScanner");
            var pkgs = Nyata();
            Console.WriteLine("     (" + pkgs.Count + " paket terdeteksi di mesin ini)");

            var php = pkgs.Where(p => p.Kind == BinKind.Php).ToList();
            if (php.Count == 0) { Lewati("tidak ada PHP terpasang", true); return; }

            Ok("PHP punya nomor versi", php.All(p => p.Parsed.Major > 0));
            Ok("PHP punya php.exe", php.All(p => File.Exists(p.MainExe)));
            Ok("PHP terurut versi menurun",
                php.Select(p => p.Parsed).SequenceEqual(php.Select(p => p.Parsed).OrderByDescending(v => v)));


            var apache = pkgs.Where(p => p.Kind == BinKind.Apache).ToList();
            if (apache.Count > 0)
            {
                Ok("Apache punya httpd.exe", apache.All(a => File.Exists(a.MainExe)));
                // Bukan "semua Apache punya toolset": XAMPP menamai foldernya
                // cuma "apache", jadi toolsetnya memang tidak tertulis di mana
                // pun. Yang diuji adalah PENGURAINYA - folder yang menyebut
                // toolset harus terbaca.
                var bertoolset = apache.Where(a => a.Id.IndexOf("-vc", StringComparison.OrdinalIgnoreCase) >= 0
                                               || a.Id.IndexOf("-vs", StringComparison.OrdinalIgnoreCase) >= 0).ToList();
                Ok("Toolset terurai dari nama folder yang menyebutnya",
                    bertoolset.All(a => a.Compiler.Length > 0),
                    string.Join(", ", bertoolset.Where(a => a.Compiler.Length == 0).Select(a => a.Id).ToArray()));
            }

            // Pasangan toolset adalah alasan utama Apache gagal start; ini inti
            // dari saran otomatis yang diberikan Phoron saat membuat profil.
            if (php.Count > 0 && apache.Count > 0)
            {
                var cocok = ProfileStore.PickApache(php[0], apache);
                Ok("Apache dipasangkan dengan toolset yang sama",
                    cocok != null && (apache.All(a => a.Compiler != php[0].Compiler)
                                      || cocok.Compiler == php[0].Compiler),
                    "PHP " + php[0].Compiler + " -> Apache " + (cocok != null ? cocok.Compiler : "null"));
            }

            Ok("Folder acak bukan paket", BinScanner.Identify(Paths.Tmp) == null);
        }

        static void UjiProfil()
        {
            Bagian("ProfileStore");
            var p = new Profile
            {
                Name = "Uji PHP 7",
                PhpId = "php-7.4.22-Win32-VC15-x64",
                ApacheId = "httpd-2.4.46-win64-VC15",
                MySqlId = "mysql-5.7.38-winx64",
                HttpPort = 8080,
                MySqlPort = 3307,
                SiteSuffix = "lokal",
                Notes = "catatan uji",
            };
            p.PhpExtensions.AddRange(new[] { "curl", "mbstring", "pdo_mysql" });
            p.PhpIniOverrides["memory_limit"] = "512M";
            p.FileName = ProfileStore.UniqueFileName(p.Name);
            ProfileStore.Save(p);

            var muat = ProfileStore.LoadAll().Single();
            Ok("Profil bolak-balik nama", muat.Name == p.Name);
            Ok("Profil bolak-balik port", muat.HttpPort == 8080 && muat.MySqlPort == 3307);
            Ok("Profil bolak-balik ekstensi",
                muat.PhpExtensions.SequenceEqual(new[] { "curl", "mbstring", "pdo_mysql" }));
            Ok("Profil bolak-balik php.ini", muat.PhpIniOverrides["memory_limit"] == "512M");
            Ok("Profil bolak-balik akhiran situs", muat.SiteSuffix == "lokal");

            var kedua = ProfileStore.UniqueFileName(p.Name);
            Ok("Nama berkas profil tidak menabrak yang ada", kedua != p.FileName);

            var salinan = muat.Clone();
            salinan.PhpExtensions.Add("gd");
            Ok("Clone tidak berbagi daftar ekstensi", muat.PhpExtensions.Count == 3);

            ProfileStore.Delete(muat);
            Ok("Hapus profil", ProfileStore.LoadAll().Count == 0);
        }

        static void UjiSitus()
        {
            Bagian("SiteScanner");
            var www = Paths.Www;
            Directory.CreateDirectory(Path.Combine(www, "Proyek Satu"));
            Directory.CreateDirectory(Path.Combine(www, "laravel-app", "public"));
            File.WriteAllText(Path.Combine(www, "laravel-app", "public", "index.php"), "<?php");
            Directory.CreateDirectory(Path.Combine(www, "punya-aset", "public"));  // tanpa index
            Directory.CreateDirectory(Path.Combine(www, ".git"));

            var profil = new Profile { SiteSuffix = "test" };
            var situs = SiteScanner.Scan(profil);

            Ok("Folder titik dilewati", situs.All(s => !s.Folder.StartsWith(".")));
            Ok("Spasi jadi tanda hubung di nama host",
                situs.Any(s => s.HostName == "proyek-satu.test"),
                string.Join(", ", situs.Select(s => s.HostName)));
            var laravel = situs.FirstOrDefault(s => s.Folder == "laravel-app");
            Ok("public/ berisi index.php jadi document root",
                laravel != null && laravel.DocRoot.EndsWith("public"));
            var aset = situs.FirstOrDefault(s => s.Folder == "punya-aset");
            Ok("public/ tanpa index.php TIDAK jadi document root",
                aset != null && !aset.DocRoot.EndsWith("public"));

            Ok("Tanpa folder proyek, www bawaan yang dipakai",
                SiteScanner.Roots(new Profile()).Single() == Paths.Www);
        }

        static void UjiBanyakFolderProyek()
        {
            Bagian("Banyak folder proyek");
            var kedua = Path.Combine(Paths.Root, "proyek-lain");
            Directory.CreateDirectory(Path.Combine(kedua, "toko"));
            Directory.CreateDirectory(Path.Combine(kedua, "gudang"));
            // Sengaja bernama sama dengan folder di www - inilah kasus yang
            // membuat dua vhost berebut ServerName yang sama.
            Directory.CreateDirectory(Path.Combine(kedua, "laravel-app"));

            var profil = new Profile { SiteSuffix = "test" };
            profil.ProjectRoots.Add(Paths.Www);
            profil.ProjectRoots.Add(kedua);

            var peringatan = new List<string>();
            var situs = SiteScanner.Scan(profil, peringatan);

            Ok("Situs dari folder kedua ikut terbaca",
                situs.Any(s => s.HostName == "toko.test" && s.Root == kedua),
                string.Join(", ", situs.Select(s => s.HostName)));
            Ok("Situs dari folder pertama tetap ada",
                situs.Any(s => s.HostName == "proyek-satu.test" && s.Root == Paths.Www));
            Ok("Akar utama tetap yang pertama", SiteScanner.DocumentRoot(profil) == Paths.Www);

            var bentrok = situs.Where(s => s.Folder == "laravel-app").ToList();
            Ok("Folder bernama sama tidak saling menghapus", bentrok.Count == 2);
            Ok("Folder pertama memegang nama aslinya",
                bentrok.Any(s => s.HostName == "laravel-app.test" && s.Root == Paths.Www));
            Ok("Folder kedua diberi nama berangka, bukan dibuang",
                bentrok.Any(s => s.HostName == "laravel-app-2.test" && s.Root == kedua),
                string.Join(", ", bentrok.Select(s => s.HostName)));
            Ok("Bentrok nama dilaporkan sebagai peringatan",
                peringatan.Any(w => w.Contains("laravel-app.test")),
                string.Join(" | ", peringatan));
            Ok("Nama host tetap unik seluruhnya",
                situs.Select(s => s.HostName).Distinct(StringComparer.OrdinalIgnoreCase).Count() == situs.Count);

            // Folder yang salah ketik harus berbunyi, bukan diam-diam kosong.
            var salah = new Profile { SiteSuffix = "test" };
            salah.ProjectRoots.Add(Path.Combine(Paths.Root, "tidak-ada-folder-ini"));
            var p2 = new List<string>();
            SiteScanner.Scan(salah, p2);
            Ok("Folder proyek yang tidak ada dilaporkan",
                p2.Any(w => w.Contains("tidak ada")), string.Join(" | ", p2));

            // Bolak-balik ke berkas profil: daftar folder harus utuh.
            profil.Name = "Uji banyak folder";
            profil.FileName = ProfileStore.UniqueFileName(profil.Name);
            ProfileStore.Save(profil);
            var muat = ProfileStore.Load(Path.Combine(Paths.Profiles, profil.FileName + ".ini"));
            Ok("Daftar folder proyek bolak-balik utuh",
                muat.ProjectRoots.SequenceEqual(new[] { Paths.Www, kedua }),
                string.Join(";", muat.ProjectRoots));
            ProfileStore.Delete(muat);

            // Profil lama memakai kunci document_root; membacanya harus tetap jalan.
            var lama = Path.Combine(Paths.Profiles, "profil-lama.ini");
            var ini = new Ini();
            ini.Set("profil", "nama", "Profil lama");
            ini.Set("profil", "document_root", kedua);
            ini.Save(lama);
            var dibaca = ProfileStore.Load(lama);
            Ok("Profil lama dengan document_root tetap terbaca",
                dibaca.ProjectRoots.SequenceEqual(new[] { kedua }),
                string.Join(";", dibaca.ProjectRoots));
            File.Delete(lama);

            Directory.Delete(kedua, true);
        }

        static void UjiDaftarEkstensiTersedia()
        {
            Bagian("Daftar ekstensi tersedia");
            var palsu = Path.Combine(Paths.Root, "php-ext-daftar");
            var ext = Path.Combine(palsu, "ext");
            Directory.CreateDirectory(ext);
            File.WriteAllText(Path.Combine(ext, "php_mbstring.dll"), "x");
            File.WriteAllText(Path.Combine(ext, "php_oci8_12c.dll"), "x");
            // Cara orang menonaktifkan ekstensi: ganti nama berkasnya. Pola
            // "*.dll" Windows masih menjaringnya lewat pencocokan nama 8.3.
            File.WriteAllText(Path.Combine(ext, "php_oci8_12c.dllaaa"), "x");
            File.WriteAllText(Path.Combine(ext, "php_curl.dll.mati"), "x");
            File.WriteAllText(Path.Combine(ext, "catatan.txt"), "x");
            var php = new BinPackage { Kind = BinKind.Php, Id = "php-ext", Path = palsu, Version = "5.6.40" };

            var daftar = PhpLokal.AvailableExtensions(php);
            Ok("Hanya berkas .dll sungguhan yang terdaftar",
                daftar.SequenceEqual(new[] { "mbstring", "oci8_12c" }),
                string.Join(",", daftar));
            Ok("Berkas yang dinonaktifkan (.dllaaa) tidak ikut",
                daftar.Count(x => x == "oci8_12c") == 1, string.Join(",", daftar));

            // --- daftar yang disarankan untuk profil baru ---
            // php.ini-development bawaan: semua ekstensi dikomentari, jadi
            // daftar baku yang harus dipakai - kalau tidak, profil baru lahir
            // tanpa satu pun ekstensi.
            File.WriteAllText(Path.Combine(palsu, "php.ini-development"),
                ";extension=php_mbstring.dll\n;extension=php_curl.dll\n");
            foreach (var e in new[] { "curl", "openssl", "gd2", "mysqli", "tidak_disarankan" })
                File.WriteAllText(Path.Combine(ext, "php_" + e + ".dll"), "x");

            var baku = PhpLokal.EkstensiDisarankan(php);
            Ok("PHP baru unduh dapat daftar baku, bukan kosong", baku.Count > 0,
                string.Join(",", baku));
            Ok("Daftar baku memuat mbstring", baku.Contains("mbstring"), string.Join(",", baku));
            Ok("Daftar baku disaring ke DLL yang ada",
                !baku.Contains("intl") && !baku.Contains("tidak_disarankan"),
                string.Join(",", baku));
            Ok("Urutan baku menjaga exif setelah mbstring",
                !baku.Contains("exif")
                || baku.IndexOf("mbstring") < baku.IndexOf("exif"),
                string.Join(",", baku));

            // php.ini yang SUDAH mengaktifkan sesuatu selalu menang atas daftar baku.
            File.WriteAllText(Path.Combine(palsu, "php.ini"), "extension=php_oci8_12c.dll\n");
            var dariIni = PhpLokal.EkstensiDisarankan(php);
            Ok("php.ini yang sudah ada mengalahkan daftar baku",
                dariIni.SequenceEqual(new[] { "oci8_12c" }), string.Join(",", dariIni));

            Directory.Delete(palsu, true);

            UjiEkstensiPhpIniDasar();
        }

        /// <summary>
        /// Tombol "Ambil dari php.ini asli" di halaman Ekstensi: yang dibaca
        /// adalah php.ini yang SELAMA INI dipakai folder PHP itu (Laragon yang
        /// menyetelnya bertahun-tahun), bukan bawaan vendor - dan bukan php.ini
        /// keluaran Phoron sendiri. Urutannya harus sama dengan milik daemon.
        /// </summary>
        static void UjiEkstensiPhpIniDasar()
        {
            Bagian("Ekstensi dari php.ini dasar");
            var palsu = Path.Combine(Paths.Root, "php-warisan");
            Directory.CreateDirectory(Path.Combine(palsu, "ext"));
            File.WriteAllText(Path.Combine(palsu, "php.ini-development"), ";extension=php_mbstring.dll\nextension=php_bawaan.dll\n");
            File.WriteAllText(Path.Combine(palsu, "php.ini"),
                "short_open_tag = On\n"
                + "extension=php_mbstring.dll\n"
                + "extension=php_exif.dll   ; harus setelah mbstring\n"
                + ";extension=php_tidak_dipakai.dll\n"
                + "zend_extension=\"php_xdebug.dll\"\n"
                + "extension=oci8_12c\n");
            var php = new BinPackage { Kind = BinKind.Php, Id = "php-warisan", Path = palsu, Version = "5.6.40" };

            var dasar = PhpLokal.EkstensiDariPhpIniDasar(php);
            Ok("php.ini yang dipakai didahulukan atas bawaan vendor, urutannya dipertahankan",
                dasar.SequenceEqual(new[] { "mbstring", "exif", "xdebug", "oci8_12c" }), string.Join(",", dasar));
            Ok("Ekstensi yang dikomentari tidak ikut", !dasar.Contains("tidak_dipakai"));

            // Keluaran Phoron sendiri bukan keadaan "sebelum Phoron": dilewati.
            File.WriteAllText(Path.Combine(palsu, "php.ini"),
                "; Berkas ini dibuat otomatis oleh Phoron\nextension=php_buatan.dll\n");
            dasar = PhpLokal.EkstensiDariPhpIniDasar(php);
            Ok("php.ini keluaran Phoron tidak dijadikan dasar",
                dasar.SequenceEqual(new[] { "bawaan" }), string.Join(",", dasar));

            // Salinan asli yang disimpan Phoron selalu paling dipercaya.
            File.WriteAllText(Path.Combine(palsu, "php.ini.sebelum-phoron"), "extension=php_asli.dll\n");
            dasar = PhpLokal.EkstensiDariPhpIniDasar(php);
            Ok("php.ini.sebelum-phoron paling didahulukan", dasar.SequenceEqual(new[] { "asli" }), string.Join(",", dasar));

            // Cadangan yang ternyata keluaran Phoron (daemon lama mencadangkan
            // php.ini buatannya sendiri) bukan "asli": dilewati.
            File.WriteAllText(Path.Combine(palsu, "php.ini.sebelum-phoron"),
                "; php.ini untuk profil \"Lama\" - dibuat otomatis oleh Phoron.\nextension=php_tercemar.dll\n");
            dasar = PhpLokal.EkstensiDariPhpIniDasar(php);
            Ok("Cadangan keluaran Phoron tidak dijadikan dasar",
                dasar.SequenceEqual(new[] { "bawaan" }), string.Join(",", dasar));
            Ok("PHP null tidak meledak", PhpLokal.EkstensiDariPhpIniDasar(null).Count == 0);

            Directory.Delete(palsu, true);
        }

        static void UjiUmpanAtom()
        {
            Bagian("Umpan Atom rilis");
            // Umpan ini dilayani github.com, bukan api.github.com, jadi TIDAK
            // tunduk pada batas 60 permintaan per jam - itulah sebabnya ia jadi
            // jalur utama dan token GitHub tidak dibutuhkan siapa pun.
            var contoh =
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n" +
                "<feed xmlns=\"http://www.w3.org/2005/Atom\">\n" +
                "  <title>Release notes from Phoron</title>\n" +
                "  <entry>\n" +
                "    <id>tag:github.com,2008:Repository/1365049606/v1.20.0</id>\n" +
                "    <link rel=\"alternate\" type=\"text/html\" " +
                "href=\"https://github.com/Cyserrex/Phoron/releases/tag/v1.20.0\"/>\n" +
                "    <title>Phoron 1.20.0</title>\n" +
                "    <content type=\"html\">&lt;p&gt;&lt;strong&gt;Full Changelog&lt;/strong&gt;: v1.19.0...v1.20.0&lt;/p&gt;</content>\n" +
                "  </entry>\n" +
                "  <entry>\n" +
                "    <link rel=\"alternate\" type=\"text/html\" " +
                "href=\"https://github.com/Cyserrex/Phoron/releases/tag/v1.19.0\"/>\n" +
                "    <title>Phoron 1.19.0</title>\n" +
                "  </entry>\n" +
                "</feed>";

            var h = Updater.UraiAtom(contoh);
            Ok("Tidak ada galat pada umpan yang sah", h.Galat == null, h.Galat);
            Ok("Versi diambil dari entri PERTAMA, bukan sembarang entri",
               h.Versi == "1.20.0", h.Versi);
            Ok("Awalan v dibuang dari nomor versi", !h.Versi.StartsWith("v"), h.Versi);
            Ok("Halaman rilis menunjuk tag yang benar",
               h.UrlHalaman.EndsWith("/releases/tag/v1.20.0"), h.UrlHalaman);
            // Umpan Atom tidak menyebut berkas aset, jadi alamatnya disusun dari
            // pola penamaan CI. Kalau pola itu berubah, uji ini yang berbunyi.
            Ok("Alamat installer disusun sesuai pola CI",
               h.UrlInstaller == "https://github.com/Cyserrex/Phoron/releases/download/"
                                 + "v1.20.0/Phoron-1.20.0-Setup.exe", h.UrlInstaller);
            Ok("Alamat installer memakai github.com, BUKAN api.github.com",
               h.UrlInstaller.IndexOf("api.github.com", StringComparison.OrdinalIgnoreCase) < 0);
            Ok("Catatan rilis dibersihkan dari tag HTML",
               h.Catatan.IndexOf('<') < 0 && h.Catatan.IndexOf("Full Changelog", StringComparison.Ordinal) >= 0,
               h.Catatan);

            // Rilis macOS (tag mac-v...) terbit di repo yang sama dengan versi
            // sendiri; kalau ia entri terbaru, Phoron Windows tetap harus
            // membaca rilis Windows di bawahnya.
            var denganMac = contoh.Replace("  <entry>\n    <id>tag:github.com,2008:Repository/1365049606/v1.20.0</id>",
                "  <entry>\n" +
                "    <link rel=\"alternate\" type=\"text/html\" " +
                "href=\"https://github.com/Cyserrex/Phoron/releases/tag/mac-v0.1.0\"/>\n" +
                "    <title>Phoron untuk macOS 0.1.0</title>\n" +
                "    <content type=\"html\">&lt;p&gt;dmg macOS&lt;/p&gt;</content>\n" +
                "  </entry>\n" +
                "  <entry>\n    <id>tag:github.com,2008:Repository/1365049606/v1.20.0</id>");
            var hm = Updater.UraiAtom(denganMac);
            Ok("Entri rilis macOS dilewati: versi Windows tetap 1.20.0", hm.Versi == "1.20.0", hm.Versi);
            Ok("Catatan rilis diambil dari entri Windows, bukan macOS",
               hm.Catatan.IndexOf("Full Changelog", StringComparison.Ordinal) >= 0, hm.Catatan);
            Ok("Installer dari tag Windows",
               hm.UrlInstaller.EndsWith("/v1.20.0/Phoron-1.20.0-Setup.exe"), hm.UrlInstaller);

            Ok("Umpan kosong dilaporkan sebagai galat", Updater.UraiAtom("").Galat != null);
            Ok("Teks sampah dilaporkan sebagai galat, bukan versi karangan",
               Updater.UraiAtom("bukan xml sama sekali").Galat != null);

            // Perbandingan versi tetap dipakai jalur ini.
            Ok("Versi umpan dibandingkan dengan yang terpasang",
               Updater.LebihBaru("1.20.1", "1.20.0") && !Updater.LebihBaru("1.20.0", "1.20.0"));
        }

        static void UjiRiwayatLog()
        {
            Bagian("Riwayat Aktivitas");
            // Gejala yang diuji: panel Aktivitas mendadak kosong sepulang dari
            // tab lain. Sebabnya halaman Beranda dibuat ulang tiap navigasi,
            // sementara antriannya dulu tinggal DI DALAM halaman itu.
            var akarLama = Paths.Root;
            var akar = Path.Combine(Path.GetTempPath(),
                                    "phoron-riwayat-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            EngineUji u = null;
            try
            {
                Directory.CreateDirectory(akar);
                Paths.Root = akar;
                u = new EngineUji();
                var e = u.E;
                // Tersambung, Say dikirim ke daemon dan baru masuk riwayat saat
                // kembali sebagai kabar log. Riwayat yang dipegang Engine sendiri
                // diuji lewat jalur saat daemon tidak tersambung - jalur yang
                // sama yang menampung kabar log.
                u.Daemon.Dispose();
                Ok("Daemon uji terputus", TungguSampai(() => !u.Klien.Aktif));

                Ok("Riwayat mula-mula kosong", e.Riwayat().Count == 0);

                e.Say("baris pertama");
                e.Say("baris kedua");
                var r = e.Riwayat();
                Ok("Baris tercatat berurutan",
                   r.Count == 2 && r[0].Teks == "baris pertama" && r[1].Teks == "baris kedua",
                   string.Join(" | ", r.Select(x => x.Teks).ToArray()));
                Ok("Waktunya ikut tercatat", r[0].Waktu > DateTime.Now.AddMinutes(-1));

                // Inilah inti perbaikannya: pembaca baru - halaman yang baru
                // dibuat - harus melihat seluruh riwayat, bukan layar kosong.
                var salinan = e.Riwayat();
                Ok("Pembaca baru melihat riwayat yang sudah ada", salinan.Count == 2);

                // Salinan, bukan antrian aslinya: mengubahnya tidak boleh
                // merusak riwayat yang dipegang Engine.
                salinan.Clear();
                Ok("Yang dikembalikan salinan, bukan antrian aslinya", e.Riwayat().Count == 2);

                // Batas 200 harus membuang yang TERTUA, bukan berhenti mencatat.
                for (int i = 0; i < 260; i++) e.Say("baris " + i);
                var penuh = e.Riwayat();
                Ok("Riwayat dibatasi 200 baris", penuh.Count == 200, penuh.Count.ToString());
                Ok("Yang dibuang adalah yang tertua",
                   penuh[penuh.Count - 1].Teks == "baris 259", penuh[penuh.Count - 1].Teks);
                Ok("Baris paling awal sudah tidak ada",
                   !penuh.Any(x => x.Teks == "baris pertama"));

                // phoron.log milik daemon: UI tidak ikut menulisnya, bahkan saat
                // daemon tidak tersambung.
                Ok("phoron.log tidak ditulis UI",
                   !File.Exists(Path.Combine(Paths.Logs, "phoron.log")));

                e.Say(null);
                Ok("Teks null tidak membuat pencatat meledak",
                   e.Riwayat()[e.Riwayat().Count - 1].Teks == "");
            }
            finally
            {
                if (u != null) u.Dispose();
                Paths.Root = akarLama;
                try { Directory.Delete(akar, true); } catch { }
            }
        }

        static void UjiLogWarna()
        {
            Bagian("Warna log");
            // Baris-baris di bawah ini disalin dari layar Aktivitas yang
            // sebenarnya, bukan dikarang. Aturan berbasis kata kunci mudah sekali
            // salah tangkap, dan salah warna pada baris galat lebih buruk
            // daripada tidak berwarna sama sekali.
            Action<string, JenisPesan, string> cek = (baris, harap, nama) =>
                Ok(nama, LogWarna.Golongkan(baris) == harap,
                   "dapat " + LogWarna.Golongkan(baris) + " untuk: " + baris);

            cek("Konfigurasi Nginx ditolak:", JenisPesan.Galat, "\"ditolak\" = galat");
            cek("nginx: [emerg] CreateFile() \"fastcgi_params\" failed (2: The system cannot find the file specified)",
                JenisPesan.Galat, "[emerg] nginx = galat");
            cek("Apache berhenti seketika (kode 1).", JenisPesan.Galat, "berhenti seketika = galat");
            cek("Cannot load php5apache2_4.dll into server: %1 is not a valid Win32 application.",
                JenisPesan.Galat, "gagal muat modul = galat");

            cek("Peringatan: Nama balas-api.test sudah dipakai C:\\laragon\\www\\balas_api",
                JenisPesan.Peringatan, "\"Peringatan:\" = peringatan");
            cek("[mysql] 2026-09-15T02:42:55 0 [Warning] TIMESTAMP with implicit DEFAULT value is deprecated.",
                JenisPesan.Peringatan, "[Warning] mysqld = peringatan");
            cek("Peringatan: Nama folder \"php-5.6.40-Win32-VC11-x64\" ada di lebih dari satu folder bin",
                JenisPesan.Peringatan, "folder kembar = peringatan");

            cek("Apache 2.4.38 jalan di port 80 (PID 23804).", JenisPesan.Berhasil, "jalan di port = berhasil");
            cek("Konfigurasi profil \"PHP 5.6.40 + Apache 2.4.38\" ditulis ulang.",
                JenisPesan.Berhasil, "ditulis ulang = berhasil");

            cek("MySQL dimatikan.", JenisPesan.Biasa, "baris netral tetap biasa");
            cek("", JenisPesan.Biasa, "baris kosong tidak meledak");

            // Satu baris bisa memuat kata dari dua golongan sekaligus; yang
            // menang harus galat, karena itulah yang dicari orang.
            cek("Peringatan: berkas hosts gagal ditulis", JenisPesan.Galat,
                "galat menang atas peringatan dalam satu baris");

            Ok("Tiap golongan punya warna, kecuali Biasa",
               LogWarna.Heks(JenisPesan.Galat).Length > 0
               && LogWarna.Heks(JenisPesan.Peringatan).Length > 0
               && LogWarna.Heks(JenisPesan.Berhasil).Length > 0
               && LogWarna.Heks(JenisPesan.Biasa).Length == 0);
            Ok("Warnanya berbeda satu sama lain",
               LogWarna.Heks(JenisPesan.Galat) != LogWarna.Heks(JenisPesan.Peringatan)
               && LogWarna.Heks(JenisPesan.Peringatan) != LogWarna.Heks(JenisPesan.Berhasil));
        }

        static void UjiLabelVersi()
        {
            Bagian("Label versi");
            // Penjaga kerusakan pengodean: set_version.ps1 pernah membaca berkas
            // sumber dengan codepage ANSI lalu menulisnya sebagai UTF-8, dan
            // titik tengah di label ini berubah jadi "Â·". Kerusakannya hanya
            // terlihat di layar aplikasi, jauh dari skrip penyebabnya.
            var pkg = new BinPackage
            {
                Kind = BinKind.Php,
                Version = "8.3.12",
                Compiler = "vs16",
                Arch = "x64",
                ThreadSafe = true,
            };
            var label = pkg.Label;
            Ok("Label memakai titik tengah yang benar", label == "8.3.12 · VS16 · x64 · TS", label);
            Ok("Label tidak mengandung sisa mojibake", !label.Contains("Â"), label);
        }

        static void UjiRuntimeVc()
        {
            Bagian("Runtime Visual C++");
            // Gejala yang diuji di sini: satu profil gagal sementara profil lain
            // di komputer yang sama jalan mulus, karena tiap toolset butuh
            // redistributable berbeda dan yang kurang tidak pernah disebut
            // namanya oleh Windows.
            var vc11 = new BinPackage
            {
                Kind = BinKind.Php, Id = "php-5.6.40-Win32-VC11-x64", Version = "5.6.40",
                Compiler = "VC11", Arch = "x64", Path = Paths.Tmp,
            };
            var vs16 = new BinPackage
            {
                Kind = BinKind.Php, Id = "php-8.3.12-Win32-vs16-x64", Version = "8.3.12",
                Compiler = "VS16", Arch = "x64", Path = Paths.Tmp,
            };
            var takKenal = new BinPackage
            {
                Kind = BinKind.MySql, Id = "mysql-8.0.30-winx64", Version = "8.0.30",
                Compiler = "", Arch = "x64", Path = Paths.Tmp,
            };

            Ok("VC11 dipetakan ke msvcr110.dll",
               RuntimeVc.Periksa(vc11).Dll == "msvcr110.dll", RuntimeVc.Periksa(vc11).Dll);
            Ok("VS16 dipetakan ke vcruntime140.dll",
               RuntimeVc.Periksa(vs16).Dll == "vcruntime140.dll", RuntimeVc.Periksa(vs16).Dll);
            vs16.Compiler = "VS18";
            Ok("VS18 dipetakan ke vcruntime140.dll",
               RuntimeVc.Periksa(vs16).Dll == "vcruntime140.dll", RuntimeVc.Periksa(vs16).Dll);
            vs16.Compiler = "VS16";
            Ok("Paket tanpa toolset tidak dituntut runtime apa pun",
               !RuntimeVc.Periksa(takKenal).Perlu);

            // Mesin pengembang lazimnya punya semua redistributable. Yang penting
            // dipastikan: kalau ADA, tidak boleh ada tuduhan palsu.
            var h11 = RuntimeVc.Periksa(vc11);
            var adaSungguhan = File.Exists(Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.Windows), "System32", "msvcr110.dll"));
            Ok("Runtime yang ADA tidak dilaporkan kurang",
               !adaSungguhan || h11.Ada, "ada=" + adaSungguhan + " lapor=" + h11.Ada);

            // Yang bisa dipastikan di mesin mana pun: DLL karangan pasti tidak ada,
            // dan pesannya harus menyebut nama paket yang dicari orang, bukan
            // sekadar nama DLL-nya.
            var palsu = new BinPackage
            {
                Kind = BinKind.Apache, Id = "httpd-2.4.38-win64-VC9", Version = "2.4.38",
                Compiler = "VC9", Arch = "x64", Path = Paths.Tmp,
            };
            var hp = RuntimeVc.Periksa(palsu);
            if (!File.Exists(Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.Windows), "System32", "msvcr90.dll")))
            {
                Ok("Runtime yang tidak ada dilaporkan kurang", !hp.Ada);
                Ok("Pesannya menyebut nama paket Microsoft, bukan cuma nama DLL",
                   hp.Pesan.IndexOf("Visual C++ 2008", StringComparison.OrdinalIgnoreCase) >= 0, hp.Pesan);
            }

            Ok("Redistributable yang sama tidak diadukan dua kali",
               RuntimeVc.PeriksaSemua(vs16, vs16).Count <= 1);
        }

        static void UjiOracle()
        {
            Bagian("Oracle Instant Client");
            // PE sungguhan berarsitektur pasti, tersedia di setiap Windows 64-bit:
            // System32 berisi x64, SysWOW64 berisi x86. Memakai berkas palsu tidak
            // membuktikan apa pun - pembaca header PE akan mengembalikan "" dan
            // "" selalu dianggap sepadan.
            var x64 = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),
                                   "System32", "kernel32.dll");
            var x86 = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),
                                   "SysWOW64", "kernel32.dll");
            if (!File.Exists(x64) || !File.Exists(x86))
            { Lewati("bukan Windows 64-bit"); return; }

            Ok("Pembaca PE membedakan x64 dan x86",
               BinProbe.Arsitektur(x64) == "x64" && BinProbe.Arsitektur(x86) == "x86",
               BinProbe.Arsitektur(x64) + " / " + BinProbe.Arsitektur(x86));

            var akar = Path.Combine(Path.GetTempPath(),
                                    "phoron-oracle-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                var d86 = Path.Combine(akar, "client86");
                var d64 = Path.Combine(akar, "client64");
                Directory.CreateDirectory(d86);
                Directory.CreateDirectory(d64);
                File.Copy(x86, Path.Combine(d86, "oci.dll"));
                File.Copy(x64, Path.Combine(d64, "oci.dll"));

                var phpX64 = new BinPackage
                {
                    Kind = BinKind.Php, Id = "php-uji", Version = "5.6.40",
                    Arch = "x64", Path = akar, MainExe = x64,
                };

                var hanya86 = Oracle.Periksa(phpX64, d86);
                Ok("Client x86 saja dengan PHP x64 dinyatakan TIDAK layak",
                   !hanya86.Layak && hanya86.Ada, hanya86.Pesan);
                Ok("Pesannya menyebut arsitektur yang harus dipasang",
                   hanya86.Pesan.IndexOf("x64", StringComparison.OrdinalIgnoreCase) >= 0);

                // Inti uji ini: Windows MELEWATI client yang tidak sepadan dan
                // meneruskan pencarian - dibuktikan dengan php.exe sungguhan.
                // Berhenti di yang pertama akan menuduh keadaan yang sehat.
                var duaduanya = Oracle.Periksa(phpX64, d86 + ";" + d64);
                Ok("x86 di depan tapi x64 ada di belakang tetap dinyatakan layak",
                   duaduanya.Layak, duaduanya.Pesan);
                Ok("Yang dilaporkan adalah client yang sepadan, bukan yang pertama",
                   duaduanya.JalurDll != null
                   && duaduanya.JalurDll.IndexOf("client64", StringComparison.OrdinalIgnoreCase) >= 0,
                   duaduanya.JalurDll);

                var kosong = Oracle.Periksa(phpX64, Path.Combine(akar, "tidak-ada"));
                Ok("Tanpa client mana pun dinyatakan tidak layak", !kosong.Layak && !kosong.Ada);
                Ok("Pesannya menyuruh memasang, bukan menyalahkan DLL ekstensi",
                   kosong.Pesan.IndexOf("Instant Client", StringComparison.OrdinalIgnoreCase) >= 0);
            }
            finally { try { Directory.Delete(akar, true); } catch { } }
        }

        static void UjiTataLetakBin()
        {
            Bagian("Tata letak folder bin");
            // Tiap pengelola menata foldernya sendiri-sendiri. Yang menentukan
            // sebuah folder itu paket atau bukan adalah ADA TIDAKNYA exe, bukan
            // namanya - jadi tata letak baru tidak perlu ditambahkan satu per satu.
            var akar = Path.Combine(Path.GetTempPath(),
                                    "phoron-binlayout-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                Action<string> buat = jalur =>
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(jalur));
                    File.WriteAllText(jalur, "");
                };

                // Gaya Laragon: <akar>\php\<folder berversi>
                buat(Path.Combine(akar, @"laragon\php\php-8.3.12-Win32-vs16-x64\php.exe"));
                // Folder versi langsung di akar
                buat(Path.Combine(akar, @"lepas\php-7.4.22-Win32-VC15-x64\php.exe"));
                // Gaya XAMPP: folder tanpa nomor versi sama sekali
                buat(Path.Combine(akar, @"xampp\php\php.exe"));
                buat(Path.Combine(akar, @"xampp\apache\bin\httpd.exe"));
                buat(Path.Combine(akar, @"xampp\mysql\bin\mysqld.exe"));
                // Gaya WAMP: satu tingkat lebih dalam, di bawah "bin"
                buat(Path.Combine(akar, @"wamp64\bin\php\php8.1.0\php.exe"));
                buat(Path.Combine(akar, @"wamp64\bin\apache\apache2.4.51\bin\httpd.exe"));
                // Jebakan: folder proyek pengguna tidak boleh ikut dirayapi.
                buat(Path.Combine(akar, @"wamp64\www\proyek-saya\php.exe"));

                Func<string, List<BinPackage>> pindai =
                    r => BinScanner.ScanAll(new[] { Path.Combine(akar, r) });

                var laragon = pindai("laragon");
                Ok("Gaya Laragon terbaca",
                   laragon.Any(x => x.Kind == BinKind.Php && x.Version == "8.3.12"),
                   laragon.Count + " paket");

                var lepas = pindai("lepas");
                Ok("Folder versi langsung di akar terbaca",
                   lepas.Any(x => x.Kind == BinKind.Php && x.Version == "7.4.22"),
                   lepas.Count + " paket");

                var xampp = pindai("xampp");
                Ok("Gaya XAMPP: PHP terbaca walau folder tak berversi",
                   xampp.Any(x => x.Kind == BinKind.Php), xampp.Count + " paket");
                Ok("Gaya XAMPP: Apache terbaca",
                   xampp.Any(x => x.Kind == BinKind.Apache), xampp.Count + " paket");
                Ok("Gaya XAMPP: MySQL terbaca",
                   xampp.Any(x => x.Kind == BinKind.MySql), xampp.Count + " paket");

                var wamp = pindai("wamp64");
                Ok("Gaya WAMP: PHP di bawah bin terbaca",
                   wamp.Any(x => x.Kind == BinKind.Php && x.Version == "8.1.0"),
                   string.Join(", ", wamp.Select(x => x.Kind + ":" + x.Id).ToArray()));
                Ok("Gaya WAMP: Apache di bawah bin terbaca",
                   wamp.Any(x => x.Kind == BinKind.Apache && x.Version == "2.4.51"),
                   string.Join(", ", wamp.Select(x => x.Kind + ":" + x.Id).ToArray()));
                Ok("Folder www pengguna TIDAK ikut dirayapi",
                   !wamp.Any(x => x.Path.IndexOf("proyek-saya", StringComparison.OrdinalIgnoreCase) >= 0),
                   string.Join(", ", wamp.Select(x => x.Path).ToArray()));

                // Penjaga arsitektur: header PE dibaca dari exe sungguhan, karena
                // salah arsitektur membuat Apache mati tanpa pesan apa pun.
                var php = Nyata().FirstOrDefault(x => x.Kind == BinKind.Php);
                if (php == null) Lewati("tidak ada PHP terpasang", true);
                else
                    Ok("Arsitektur terbaca dari header PE exe sungguhan",
                       BinProbe.Arsitektur(php.MainExe) == "x64"
                       || BinProbe.Arsitektur(php.MainExe) == "x86",
                       BinProbe.Arsitektur(php.MainExe));
                Ok("Berkas bukan PE tidak membuat penyelidik meledak",
                   BinProbe.Arsitektur(Path.Combine(akar, @"xampp\php\php.exe")) == "");
            }
            finally { try { Directory.Delete(akar, true); } catch { } }
        }

        static void UjiHostsTool()
        {
            Bagian("HostsTool");
            // Yang dijaga di sini: nama dikumpulkan dari SELURUH profil, bukan
            // cuma yang aktif. Kalau cuma yang aktif, berganti profil berarti
            // minta hak Administrator lagi - persis yang ingin dihindari.
            //
            // BelumTerdaftar() sengaja TIDAK diuji: ia membaca berkas hosts
            // mesin yang sedang dipakai, jadi hasilnya bergantung keadaan mesin.
            var akarLama = Paths.Root;
            var akar = Path.Combine(Path.GetTempPath(),
                                    "phoron-hoststool-" + Guid.NewGuid().ToString("N").Substring(0, 8));
            try
            {
                Directory.CreateDirectory(akar);
                Paths.Root = akar;
                // Pengumpul nama menghormati Virtual Host, dan bawaannya
                // sekarang MATI - tanpa baris ini tidak ada nama yang
                // dikumpulkan, dan yang diuji di bawah jadi tidak berarti.
                File.WriteAllText(Paths.SettingsFile,
                    "[umum]" + Environment.NewLine + "auto_vhost=1" + Environment.NewLine);

                var satu = Path.Combine(akar, "proyek-satu");
                var dua = Path.Combine(akar, "proyek-dua");
                Directory.CreateDirectory(Path.Combine(satu, "alfa"));
                Directory.CreateDirectory(Path.Combine(satu, "beta"));
                Directory.CreateDirectory(Path.Combine(dua, "gama"));

                var pA = new Profile { Name = "A", SiteSuffix = "test" };
                pA.ProjectRoots.Add(satu);
                ProfileStore.Save(pA);

                var pB = new Profile { Name = "B", SiteSuffix = "dev" };
                pB.ProjectRoots.Add(dua);
                ProfileStore.Save(pB);

                // Profil ketiga menunjuk folder yang sama dengan A: namanya
                // harus menyatu, bukan berlipat.
                var pC = new Profile { Name = "C", SiteSuffix = "test" };
                pC.ProjectRoots.Add(satu);
                ProfileStore.Save(pC);

                var nama = HostsTool.SemuaNamaSitus();
                var gabung = string.Join(", ", nama.ToArray());

                Ok("Nama dari profil pertama ikut", nama.Contains("alfa.test"), gabung);
                Ok("Nama dari profil KEDUA ikut juga", nama.Contains("gama.dev"), gabung);
                Ok("Akhiran tiap profil dihormati", nama.Contains("beta.test"), gabung);
                Ok("Nama yang sama tidak berlipat", nama.Count == 3, gabung);
                Ok("Terurut", nama.SequenceEqual(nama.OrderBy(n => n, StringComparer.OrdinalIgnoreCase)), gabung);
                Ok("localhost tidak ikut", !nama.Contains("localhost"), gabung);
            }
            finally
            {
                Paths.Root = akarLama;
                try { Directory.Delete(akar, true); } catch { }
            }
        }

        static void UjiBahasa()
        {
            Bagian("Bahasa");

            // Kamus dibangun di konstruktor statis. Satu kunci ganda saja membuat
            // SELURUH aplikasi mati begitu teks pertama diterjemahkan, dan
            // kompilasi tidak melihatnya sama sekali - sudah pernah terjadi.
            string ledak = null;
            try
            {
                foreach (var kode in Lang.Semua)
                {
                    Lang.Pakai(kode);
                    Lang.T("Beranda");
                }
            }
            catch (Exception ex)
            {
                var akar = ex;
                while (akar.InnerException != null) akar = akar.InnerException;
                ledak = akar.Message;
            }
            finally { Lang.Pakai(Lang.Indonesia); }
            Ok("Kamus tiap bahasa terbentuk (tidak ada kunci ganda)", ledak == null, ledak);

            Lang.Pakai(Lang.Inggris);
            Ok("Teks diterjemahkan", Lang.T("Beranda") == "Home", Lang.T("Beranda"));
            Ok("Teks tanpa padanan jatuh ke Indonesia",
               Lang.T("Kalimat yang tidak ada di kamus") == "Kalimat yang tidak ada di kamus");
            Lang.Pakai(Lang.Indonesia);
            Ok("Bahasa Indonesia mengembalikan kuncinya sendiri", Lang.T("Beranda") == "Beranda");

            // Parser markup extension WPF memakan "\" di dalam argumen, jadi
            // {loc:T 'etc\catalog.ini'} tampil sebagai "etccatalog.ini" tanpa
            // galat apa pun. Teks berbackslash harus memakai bentuk elemen
            // <loc:T Teks="..."/>.
            var dirApp = CariFolderApp();
            if (dirApp == null)
            {
                Ok("Folder sumber XAML ditemukan", false, "tidak ketemu dari " + AppDomain.CurrentDomain.BaseDirectory);
                return;
            }
            var nakal = new List<string>();
            foreach (var f in Directory.GetFiles(dirApp, "*.xaml", SearchOption.AllDirectories))
            {
                foreach (Match m in Regex.Matches(File.ReadAllText(f), @"\{loc:T\s+'([^']*)'\}"))
                    if (m.Groups[1].Value.IndexOf('\\') >= 0)
                        nakal.Add(Path.GetFileName(f) + ": " + m.Groups[1].Value);
            }
            Ok("Tidak ada loc:T berbentuk atribut yang memuat backslash",
               nakal.Count == 0, string.Join(" | ", nakal.ToArray()));

            UjiCakupanTerjemahan(dirApp);
            UjiBanjarTidakBercampur(dirApp);
        }

        /// <summary>
        /// Setiap KALIMAT di layar harus punya padanan di ketiga bahasa.
        ///
        /// Istilah teknis pendek - Port HTTP, vhost, Toolset, "php -m" - memang
        /// sengaja dibiarkan apa adanya; menerjemahkannya justru membuat layar
        /// lebih sulit dibaca, dan itu tertulis sebagai alasan di kepala Lang.cs.
        /// Yang tidak boleh dibiarkan adalah kalimat utuh: satu paragraf
        /// berbahasa Indonesia di tengah layar berbahasa Inggris terbaca sebagai
        /// kerusakan, bukan sebagai pilihan. Batas 25 karakter memisahkan
        /// keduanya - cukup panjang untuk melewatkan istilah, cukup pendek untuk
        /// menangkap kalimat terpendek yang ada.
        ///
        /// Uji ini lahir dari kejadian sungguhan: kalimat di Pengaturan ditulis
        /// ulang waktu kotak Token GitHub dibuang, kamusnya tidak ikut, dan
        /// kalimat itu tampil berbahasa Indonesia di KETIGA bahasa tanpa satu pun
        /// galat - tidak terlihat oleh kompilasi maupun oleh uji muat XAML.
        /// </summary>
        static void UjiCakupanTerjemahan(string dirApp)
        {
            const int ambang = 25;
            var teks = new List<string>();
            foreach (var f in Directory.GetFiles(dirApp, "*.xaml", SearchOption.AllDirectories))
            {
                var isi = File.ReadAllText(f);
                foreach (Match m in Regex.Matches(isi, @"\{loc:T\s+'([^']*)'\}"))
                    teks.Add(WebUtility.HtmlDecode(m.Groups[1].Value));
                foreach (Match m in Regex.Matches(isi, "<loc:T\\s+Teks=\"([^\"]*)\""))
                    teks.Add(WebUtility.HtmlDecode(m.Groups[1].Value));
            }
            var kalimat = teks.Where(t => t.Length >= ambang).Distinct().ToList();
            // Kalau pengumpulannya sendiri rusak - regexnya tidak cocok lagi -
            // daftar kalimatnya jadi kosong dan uji di bawah LULUS tanpa
            // memeriksa apa pun. Jumlahnya ikut diperiksa supaya itu ketahuan.
            Ok("Kalimat antarmuka terkumpul dari XAML", kalimat.Count >= 20, kalimat.Count.ToString());

            foreach (var kode in new[] { Lang.Inggris, Lang.Jawa, Lang.Banjar })
            {
                // Ditanya ADA tidaknya kunci di kamus, bukan berubah tidaknya
                // teksnya. Versi pertama uji ini membandingkan Lang.T(t) dengan
                // t, dan itu menuduh padanan yang justru sudah benar: sebagian
                // padanan Banjar memang sama persis dengan bahasa Indonesianya,
                // seperti "Buka www". Ketahuan begitu tombol "Buka folder
                // cadangan hosts" ditambahkan.
                var bocor = kalimat.Where(t => !Lang.Punya(kode, t)).ToList();
                Ok("Tiap kalimat punya padanan " + Lang.NamaBahasa(kode),
                   bocor.Count == 0,
                   string.Join(" | ", bocor.Select(
                       t => t.Substring(0, Math.Min(60, t.Length))).ToArray()));
            }
        }

        /// <summary>
        /// Kata Indonesia yang punya padanan Banjar dan karena itu tidak boleh
        /// muncul di kalimat Banjar (nang, wan, matan, gasan, kada, atawa, amun,
        /// samunyaan, barakas, daptar, surang, kawa, lawan, hanyar, rancak,
        /// suah, ngaran, laman, kulihan, janis, musti).
        ///
        /// Dijadikan medan bersama karena dipakai dua penjaga: yang memindai
        /// XAML, dan yang memindai seluruh kamus.
        /// </summary>
        static readonly string[] KataTugasIndonesia =
        {
            "yang", "dan", "dari", "untuk", "tidak", "atau", "kalau", "semua",
            "berkas", "daftar", "sendiri", "bisa", "dengan", "baru", "sering",
            "pernah", "nama", "halaman", "hasil", "jenis", "harus", "setiap",
        };

        static void UjiBanjarTidakBercampur(string dirApp)
        {
            // Keluhan yang menimbulkan uji ini: bahasa Banjarnya "bercampur".
            // Penyebabnya bukan kata yang salah, melainkan kata tugas Indonesia
            // yang lolos di tengah kalimat - satu "yang" atau "dan" saja sudah
            // membuat seluruh kalimat terasa bukan Banjar. Kata di bawah ini
            // punya padanan Banjar yang wajib dipakai (nang, wan, matan, gasan,
            // kada, atawa, amun, samunyaan, barakas, daptar, surang, kawa,
            // lawan, hanyar, rancak, suah, ngaran, laman, kulihan, janis).
            var terlarang = KataTugasIndonesia;

            Lang.Pakai(Lang.Banjar);
            var bocor = new List<string>();
            foreach (var f in Directory.GetFiles(dirApp, "*.xaml", SearchOption.AllDirectories))
            {
                var isi = File.ReadAllText(f);
                foreach (Match m in Regex.Matches(isi, @"\{loc:T\s+'([^']*)'\}"))
                    PeriksaBocor(m.Groups[1].Value, terlarang, bocor);
                foreach (Match m in Regex.Matches(isi, "<loc:T\\s+Teks=\"([^\"]*)\"\\s*/>"))
                    PeriksaBocor(WebUtility.HtmlDecode(m.Groups[1].Value), terlarang, bocor);
            }
            Lang.Pakai(Lang.Indonesia);

            Ok("Terjemahan Banjar tidak bercampur kata tugas Indonesia",
               bocor.Count == 0, string.Join(" | ", bocor.ToArray()));
        }

        static void PeriksaBocor(string kunci, string[] terlarang, List<string> bocor)
        {
            var hasil = Lang.T(kunci);
            if (hasil == kunci) return;   // memang belum/tidak perlu diterjemahkan
            foreach (var w in terlarang)
                if (Regex.IsMatch(hasil, "(?<![A-Za-z])" + w + "(?![A-Za-z])", RegexOptions.IgnoreCase))
                    bocor.Add("\"" + w + "\" di: " + hasil.Substring(0, Math.Min(50, hasil.Length)));
        }

        /// <summary>
        /// Menekan ikon Phoron di taskbar sementara Phoron sudah berjalan dan
        /// menyusut ke baki sistem harus MEMUNCULKAN jendelanya, bukan menegur
        /// pengguna dengan kotak "Phoron sudah berjalan".
        ///
        /// Uji ini memerankan instans pertama: ia memegang mutex instans tunggal
        /// dan memasang event yang ditunggu jendela sungguhan, lalu menjalankan
        /// Phoron.exe sebagai salinan kedua. Yang dibuktikan: salinan kedua
        /// mengirim sinyalnya lalu keluar sendiri, tanpa kotak pesan yang
        /// menggantung menunggu diklik.
        /// </summary>
        static void UjiSalinanKedua()
        {
            Bagian("Salinan kedua Phoron");

            var exe = CariPhoronExe();
            if (exe == null) { Lewati("Phoron.exe belum dibangun", true); return; }

            // Kalau Phoron milik pengguna sedang berjalan, uji ini akan
            // membangunkan JENDELANYA - jendela sungguhan yang melompat ke depan
            // di tengah pekerjaan orang. Lebih baik dilewati.
            Mutex milikOrang;
            if (Mutex.TryOpenExisting("Phoron.SingleInstance", out milikOrang))
            {
                milikOrang.Close();
                Lewati("Phoron sedang berjalan di mesin ini");
                return;
            }

            bool baru;
            using (var mutex = new Mutex(true, "Phoron.SingleInstance", out baru))
            using (var sinyal = new EventWaitHandle(false, EventResetMode.AutoReset, "Phoron.Tampilkan"))
            {
                if (!baru) { Lewati("mutex direbut proses lain"); return; }

                Process p = null;
                try
                {
                    p = Process.Start(new ProcessStartInfo(exe) { UseShellExecute = false });
                    bool diminta = sinyal.WaitOne(TimeSpan.FromSeconds(15));
                    Ok("Salinan kedua meminta jendela dimunculkan, bukan menampilkan kotak pesan", diminta);

                    bool keluar = p.WaitForExit(10000);
                    Ok("Salinan kedua keluar sendiri", keluar,
                       keluar ? "" : "masih hidup - kemungkinan besar tergantung di kotak pesan modal");
                    Ok("Salinan kedua keluar dengan kode 0", keluar && p.ExitCode == 0,
                       keluar ? "kode " + p.ExitCode : "belum keluar");
                }
                finally
                {
                    if (p != null)
                    {
                        try { if (!p.HasExited) p.Kill(); } catch { }
                        try { p.Dispose(); } catch { }
                    }
                    try { mutex.ReleaseMutex(); } catch { }
                }
            }
        }

        /// <summary>
        /// Peringatan HSTS dari server pengembangan Node.
        ///
        /// Pemeriksaannya milik phorond (dialah yang menjalankan proyek Node dan
        /// membaca headernya; aturannya diuji di daemon/). Keluhannya datang ke
        /// UI sebagai beberapa baris berkunci teks yang diterjemahkan Lang, lalu
        /// diwarnai LogWarna - dan baris pembukanya harus terlihat sebagai
        /// peringatan di keempat bahasa, sebab sebabnya di proyek Node sedangkan
        /// akibatnya di situs PHP.
        /// </summary>
        static void UjiHsts()
        {
            Bagian("Peringatan HSTS localhost");

            var semula = Lang.Kode;
            try
            {
                foreach (var kode in Lang.Semua)
                {
                    Lang.Pakai(kode);
                    // Kunci teks yang sama dengan baris pertama keluhan daemon
                    // (daemon/inti/src/hsts.rs).
                    var pesan = new Phoron.Core.Jarak.Pesan("PERINGATAN HSTS: {0} mengirim header Strict-Transport-Security lewat HTTPS di localhost.", "proyek").Teks();
                    Ok("Peringatan HSTS berwarna peringatan (" + kode + ")",
                       LogWarna.Golongkan(pesan) == JenisPesan.Peringatan,
                       "digolongkan " + LogWarna.Golongkan(pesan));
                }
            }
            finally { Lang.Pakai(semula); }
        }
        static string CariPhoronExe()
        {
            var app = CariFolderApp();
            if (app == null) return null;
            foreach (var rasa in new[] { "Release", "Debug" })
            {
                var calon = Path.Combine(app, Path.Combine("bin", Path.Combine(rasa, Path.Combine("net48", "Phoron.exe"))));
                if (File.Exists(calon)) return calon;
            }
            return null;
        }

        static string CariFolderApp()
        {
            var d = new DirectoryInfo(AppDomain.CurrentDomain.BaseDirectory);
            while (d != null)
            {
                var calon = Path.Combine(d.FullName, Path.Combine("src", "Phoron.App"));
                if (Directory.Exists(calon)) return calon;
                d = d.Parent;
            }
            return null;
        }

        static void UjiUrutanNode()
        {
            Bagian("Urutan kartu Node di Beranda");
            var berkas = Path.Combine(Paths.Root, "node_pakai.ini");
            if (File.Exists(berkas)) File.Delete(berkas);
            NodePemakaian.Lupakan();
            var a = new NodeApp { Path = @"D:\proyek\a" };
            var b = new NodeApp { Path = @"D:\proyek\b" };
            var c = new NodeApp { Path = @"D:\proyek\c" };
            var daftar = new List<NodeApp> { a, b, c };
            Func<string> urutan = () => string.Join(",", NodePemakaian.Urutkan(daftar).Select(x => x.DisplayName));

            Ok("Tanpa catatan, urutan apps.ini", urutan() == "a,b,c", urutan());

            // Sejak 1.43 node_pakai.ini ditulis phorond (node_pakai.rs); di sini
            // berkasnya ditulis langsung, persis bentuk yang dihasilkan daemon
            // (sama dengan tulisan C# 1.42 - uji Rust memeriksa byte-nya).
            const string kepala = "; Seberapa sering tiap proyek Node dijalankan dari Phoron.\r\n" +
                                  "; Hanya untuk urutan kartu di Beranda; boleh dihapus.\r\n";
            File.WriteAllText(berkas, kepala +
                "[D:\\proyek\\b]\r\nkali=1\r\nterakhir=2026-11-30 09:02:00\r\n\r\n" +
                "[D:\\PROYEK\\C\\]\r\nkali=2\r\nterakhir=2026-11-30 09:01:00\r\n\r\n");
            Ok("Paling sering dijalankan lebih dulu (besar-kecil huruf dan \\ akhir diabaikan)",
                urutan() == "c,b,a", urutan());

            // Tanpa Lupakan(): daemon menulis ulang berkasnya, Beranda harus
            // ikut membaca ulang (panjang/waktu tulis berubah).
            File.WriteAllText(berkas, kepala +
                "[D:\\proyek\\b]\r\nkali=2\r\nterakhir=2026-11-30 09:03:00\r\n\r\n" +
                "[D:\\proyek\\c]\r\nkali=2\r\nterakhir=2026-11-30 09:01:00\r\n\r\n");
            Ok("Sama sering: yang terakhir dipakai lebih dulu; tulisan daemon terbaca tanpa Lupakan()",
                urutan() == "b,c,a", urutan());

            File.WriteAllText(berkas, "[D:\\proyek\\a]\nkali=bukan-angka\nterakhir=kemarin\n");
            Ok("Berkas rusak tidak membuat galat, urutan kembali ke apps.ini", urutan() == "a,b,c", urutan());

            File.Delete(berkas);
            Ok("Berkas dihapus: urutan kembali ke apps.ini", urutan() == "a,b,c", urutan());

            var dirApp = CariFolderApp();
            if (dirApp != null)
            {
                var sumber = File.ReadAllText(Path.Combine(dirApp, "Pages", "DashboardPage.xaml.cs"));
                Ok("Beranda memakai urutan pemakaian, bukan 'yang jalan dulu'",
                    sumber.Contains("NodePemakaian.Urutkan(daftar)") && !sumber.Contains("OrderByDescending(x => _e.Node.IsRunning"));
                var halNode = File.ReadAllText(Path.Combine(dirApp, "Pages", "NodePage.xaml.cs"));
                Ok("Halaman Node memakai urutan yang sama dengan Beranda",
                    halNode.Contains("NodePemakaian.Urutkan(_e.NodeAppsList)"));
                // dirApp = <akar>\src\Phoron.App
                var akar = Directory.GetParent(Directory.GetParent(dirApp).FullName).FullName;
                var engineCs = File.ReadAllText(Path.Combine(akar, "src", "Phoron.Core", "Engine.cs"));
                Ok("UI tidak lagi mencatat pemakaian sendiri (daemon yang mencatat)",
                    !engineCs.Contains("NodePemakaian.Catat"));
                var engineRs = Path.Combine(akar, "daemon", "inti", "src", "engine.rs");
                if (File.Exists(engineRs))
                    Ok("phorond mencatat pemakaian saat proyek berhasil dijalankan",
                        File.ReadAllText(engineRs).Contains("node_pakai::catat(&app.path)"));
                var bakiRs = Path.Combine(akar, "daemon", "phorond", "src", "pelaksana_engine.rs");
                if (File.Exists(bakiRs))
                    Ok("Menu baki memakai urutan yang sama",
                        File.ReadAllText(bakiRs).Contains("node_pakai::urutkan(&self.engine.node_apps())"));
            }

            NodePemakaian.Lupakan();
        }

        static void UjiNodeApps()
        {
            Bagian("Proyek Node");
            var proyek = Path.Combine(Paths.Root, "proyek-node");
            Directory.CreateDirectory(proyek);
            // package.json sungguhan punya nilai yang memuat kurung kurawal dan
            // tanda kutip di dalamnya - pengurai sederhana gampang tersandung di
            // situ, jadi contoh ini sengaja dibuat menyerupai yang asli.
            File.WriteAllText(Path.Combine(proyek, "package.json"),
                "{\n" +
                "  \"name\": \"contoh\",\n" +
                "  \"scripts\": {\n" +
                "    \"dev\": \"next dev --experimental-https\",\n" +
                "    \"build\": \"astro check && astro build\",\n" +
                "    \"aneh\": \"node -e \\\"console.log({a:1})\\\"\",\n" +
                "    \"start\": \"node server.mjs\"\n" +
                "  },\n" +
                "  \"dependencies\": { \"next\": \"^15.0.0\" }\n" +
                "}\n");

            var skrip = PackageJson.Scripts(proyek);
            Ok("Nama skrip terbaca sesuai urutan",
                skrip.SequenceEqual(new[] { "dev", "build", "aneh", "start" }),
                string.Join(",", skrip));
            Ok("Kurung kurawal di dalam nilai tidak mengacaukan pembacaan",
                skrip.Count == 4, string.Join(",", skrip));
            Ok("Kerangka terdeteksi dari dependensi",
                PackageJson.DetectFramework(proyek) == "next",
                PackageJson.DetectFramework(proyek));
            Ok("Tanpa berkas kunci, pengelolanya npm",
                PackageJson.DetectManager(proyek) == "npm");

            File.WriteAllText(Path.Combine(proyek, "pnpm-lock.yaml"), "");
            Ok("pnpm-lock.yaml menentukan pnpm", PackageJson.DetectManager(proyek) == "pnpm");
            File.Delete(Path.Combine(proyek, "pnpm-lock.yaml"));

            Ok("Folder tanpa package.json bukan proyek Node",
                !PackageJson.LooksLikeNodeProject(Paths.Tmp));
            Ok("Daftar skrip folder bukan proyek itu kosong",
                PackageJson.Scripts(Paths.Tmp).Count == 0);

            // Bolak-balik ke apps.ini - jalur Windows memuat ":" dan "\",
            // keduanya harus selamat sebagai nama seksi.
            var apps = new List<NodeApp>
            {
                new NodeApp { Path = proyek, Name = "Contoh", Script = "build", Manager = "pnpm", NodeId = "node-v18" },
                new NodeApp { Path = @"D:\kerjaan\situs", Script = "dev", Manager = "npm" },
            };
            NodeAppStore.SaveAll(apps);
            var muat = NodeAppStore.LoadAll();
            Ok("Dua proyek tersimpan dan terbaca lagi", muat.Count == 2, muat.Count.ToString());
            var satu = muat.FirstOrDefault(x => x.Path == proyek);
            Ok("Jalur, skrip, pengelola, dan Node bolak-balik utuh",
                satu != null && satu.Name == "Contoh" && satu.Script == "build"
                && satu.Manager == "pnpm" && satu.NodeId == "node-v18",
                satu == null ? "null" : satu.Script + "/" + satu.Manager + "/" + satu.NodeId);
            var dua = muat.FirstOrDefault(x => x.Path == @"D:\kerjaan\situs");
            Ok("Jalur berhuruf drive lain tetap utuh", dua != null, "");
            Ok("Nama tampilan jatuh ke nama folder bila kosong",
                dua != null && dua.DisplayName == "situs",
                dua == null ? "null" : dua.DisplayName);

            File.Delete(Path.Combine(Paths.Root, "apps.ini"));
            Directory.Delete(proyek, true);
        }

        /// <summary>
        /// Tombol "Tambah proyek..." menerima folder induk lalu memindai
        /// isinya. Yang dijaga di sini aturan berhentinya: tanpa itu satu
        /// proyek memunculkan entri dari node_modules dan paket di dalamnya.
        /// </summary>
        static void UjiNodePindai()
        {
            Bagian("Pindai proyek Node");
            var akar = Path.Combine(Paths.Root, "pindai-node");
            if (Directory.Exists(akar)) Directory.Delete(akar, true);
            Action<string, string> pkg = (rel, isi) =>
            {
                var d = Path.Combine(akar, rel);
                Directory.CreateDirectory(d);
                File.WriteAllText(Path.Combine(d, "package.json"), isi);
            };
            const string next = "{ \"scripts\": { \"dev\": \"next dev\" }, \"dependencies\": { \"next\": \"15\" } }";
            const string pustaka = "{ \"name\": \"util\", \"scripts\": { \"test\": \"vitest\" } }";

            pkg("toko", next);
            pkg(@"toko\node_modules\react", "{ \"name\": \"react\" }");
            pkg(@"toko\packages\dalam", pustaka);               // di dalam proyek: tidak ditelusuri
            pkg(@"grup\blog", "{ \"scripts\": { \"start\": \"astro dev\" }, \"devDependencies\": { \"astro\": \"5\" } }");
            pkg(@"grup\util", pustaka);
            pkg(@".tersembunyi\x", next);
            pkg(@"dist\x", next);
            pkg(@"a\b\c\terlalu-dalam", next);                   // tingkat 4
            pkg("mono", "{ \"workspaces\": [\"apps/*\"], \"scripts\": { \"dev\": \"turbo dev\" } }");
            pkg(@"mono\apps\web", next);
            pkg(@"mono\node_modules\x", next);

            var h = NodePindai.Cari(akar);
            var rel2 = h.Proyek.Select(t => t.Folder.Substring(akar.Length + 1)).ToList();
            var harap = new[] { @"grup\blog", @"grup\util", "mono", @"mono\apps\web", "toko" };
            Ok("Proyek ditemukan sampai tiga tingkat, terurut",
                rel2.SequenceEqual(harap), string.Join(", ", rel2));
            Ok("node_modules, folder bertitik, dan dist dilewati",
                !rel2.Any(r => r.Contains("node_modules") || r.Contains(".tersembunyi") || r.StartsWith("dist")));
            Ok("Isi folder proyek tidak ditelusuri (kecuali monorepo)",
                !rel2.Contains(@"toko\packages\dalam"));
            Ok("Kedalaman dibatasi", !rel2.Any(r => r.Contains("terlalu-dalam")));
            Ok("Tidak terpotong untuk pohon kecil", !h.Terpotong);
            Ok("Folder di luar batas kedalaman dilaporkan, bukan dilewati diam-diam", h.AdaLebihDalam);
            Ok("Pohon yang habis ditelusuri tidak melaporkan apa-apa",
                !NodePindai.Cari(Path.Combine(akar, "grup")).AdaLebihDalam);

            var blog = h.Proyek.First(t => t.Nama == "blog");
            var util = h.Proyek.First(t => t.Nama == "util");
            Ok("Kerangka dan skrip ikut terbaca", blog.Kerangka == "astro" && blog.BisaDijalankan, blog.Kerangka);
            Ok("Tanpa skrip dev/start dianggap bukan aplikasi", !util.BisaDijalankan);

            var kecil = NodePindai.Cari(akar, NodePindai.KedalamanBaku, 3);
            Ok("Batas jumlah folder memotong pemindaian dan melaporkannya", kecil.Terpotong);

            Ok("Folder yang tidak ada menghasilkan daftar kosong",
                NodePindai.Cari(Path.Combine(akar, "tidak-ada")).Proyek.Count == 0);

            // Proyek yang dipindah dari C: ke D: dipasangkan lewat nama folder.
            var apps = new List<NodeApp>
            {
                new NodeApp { Path = @"Z:\lama\blog" },                       // hilang, satu calon
                new NodeApp { Path = @"Z:\lama\tidak-ada-padanan" },          // hilang, tanpa calon
                new NodeApp { Path = Path.Combine(akar, "toko") + "\\" },     // terdaftar (garis miring di ujung)
            };
            var pasang = NodePindai.CocokkanFolderHilang(apps, h.Proyek);
            Ok("Folder hilang dipasangkan dengan temuan bernama sama",
                pasang.Count == 1 && pasang[0].Key == apps[0] && pasang[0].Value == blog,
                pasang.Count.ToString());
            Ok("Temuan yang sudah terdaftar dikenali walau beda garis miring",
                NodePindai.SudahTerdaftar(apps, Path.Combine(akar, "TOKO")));

            var ganda = new List<NodeApp> { new NodeApp { Path = @"Z:\satu\blog" }, new NodeApp { Path = @"Y:\dua\blog" } };
            Ok("Dua proyek hilang bernama sama tidak dipasangkan",
                NodePindai.CocokkanFolderHilang(ganda, h.Proyek).Count == 0);

            var baru = NodeApp.DariFolder(blog.Folder + "\\");
            Ok("Proyek baru memakai skrip start bila dev tidak ada",
                baru.Script == "start" && baru.Path == blog.Folder, baru.Script + " " + baru.Path);

            Directory.Delete(akar, true);
        }

        static void UjiPembaruan()
        {
            Bagian("Cek pembaruan");
            // Perbandingan angka per bagian, bukan teks. Secara abjad "1.10.0"
            // lebih kecil daripada "1.9.0" - kalau dibandingkan sebagai teks,
            // pembaruan justru berhenti ditawarkan persis saat versi minor
            // menembus angka sepuluh.
            Ok("1.10.0 lebih baru daripada 1.9.0", Updater.LebihBaru("1.10.0", "1.9.0"));
            Ok("1.7.1 lebih baru daripada 1.7.0", Updater.LebihBaru("1.7.1", "1.7.0"));
            Ok("Versi sama bukan pembaruan", !Updater.LebihBaru("1.7.1", "1.7.1"));
            Ok("Versi lebih tua bukan pembaruan", !Updater.LebihBaru("1.6.0", "1.7.0"));
            Ok("Awalan v diabaikan", Updater.LebihBaru("v1.8.0", "1.7.1"));
            // Versi rakitan membawa ekor "+<sha>"; System.Version menolaknya
            // mentah-mentah, dan tanpa pembersihan ini pengecekan selalu diam.
            Ok("Ekor +sha tidak mengacaukan perbandingan",
                Updater.LebihBaru("1.8.0", "1.7.1+efdc376628af09d14093dd6a1113dcc0"));
            Ok("Teks sampah tidak dianggap pembaruan", !Updater.LebihBaru("entah", "1.0.0"));

            var json = "{\"tag_name\":\"v1.9.0\","
                     + "\"html_url\":\"https://github.com/Cyserrex/Phoron/releases/tag/v1.9.0\","
                     + "\"body\":\"Baris satu\r\nBaris \\\"dua\\\"\","
                     + "\"assets\":[{\"browser_download_url\":\"https://x/Phoron.exe\"},"
                     + "{\"browser_download_url\":\"https://x/Phoron-1.9.0-Setup.exe\"}]}";
            var h = Updater.Urai(json);
            Ok("Versi terurai dari tag_name", h.Versi == "1.9.0", h.Versi);
            Ok("Halaman rilis terurai", h.UrlHalaman.EndsWith("/releases/tag/v1.9.0"), h.UrlHalaman);
            // Rilis memuat beberapa aset; yang diambil harus installer-nya,
            // bukan aset pertama yang kebetulan Phoron.exe.
            Ok("Aset yang diambil adalah installer, bukan exe biasa",
                h.UrlInstaller.EndsWith("Phoron-1.9.0-Setup.exe"), h.UrlInstaller);
            Ok("Catatan rilis dibaca dan escape-nya dipulihkan",
                h.Catatan.Contains("Baris satu") && h.Catatan.Contains("\"dua\""), h.Catatan);
            Ok("Tidak ada galat pada jawaban yang sah", h.Galat == null, h.Galat ?? "");

            var rusak = Updater.Urai("{\"pesan\":\"apa pun\"}");
            Ok("Jawaban tanpa tag_name dilaporkan sebagai galat", rusak.Galat != null);
            Ok("Jawaban kosong dilaporkan sebagai galat", Updater.Urai("").Galat != null);
        }

        static void UjiAutostart()
        {
            Bagian("Autostart");
            // Registri mesin ini TIDAK disentuh - yang diuji adalah penguraian
            // nilai Run, bagian yang menentukan apakah sakelar di Pengaturan
            // tampil menyala atau padam.
            const string exe = @"C:\Phoron\Phoron.exe";
            Ok("Nilai berkutip dengan argumen dikenali",
                Autostart.MenunjukKe("\"" + exe + "\" --tray", exe));
            Ok("Nilai berkutip tanpa argumen dikenali",
                Autostart.MenunjukKe("\"" + exe + "\"", exe));
            Ok("Nilai tanpa kutip dikenali",
                Autostart.MenunjukKe(exe + " --tray", exe));
            Ok("Beda huruf besar-kecil tetap dikenali",
                Autostart.MenunjukKe("\"c:\\phoron\\PHORON.EXE\" --tray", exe));
            Ok("Salinan di folder lain TIDAK dianggap milik kita",
                !Autostart.MenunjukKe("\"D:\\Lain\\Phoron.exe\" --tray", exe));
            Ok("Nilai kosong tidak dianggap terdaftar", !Autostart.MenunjukKe("", exe));
            Ok("Nama nilai registri sama dengan yang ditulis installer",
                Autostart.NamaNilai == "Phoron");
        }

        static void UjiPortCheck()
        {
            Bagian("PortCheck");
            var l = new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback, 0);
            l.Start();
            int port = ((System.Net.IPEndPoint)l.LocalEndpoint).Port;
            try
            {
                var pakai = PortCheck.Check(port);
                Ok("Port yang sedang didengarkan terdeteksi terpakai", pakai.InUse);
                Ok("Pesan konflik menyebut nomor port", pakai.Describe().Contains(port.ToString()));
            }
            finally { l.Stop(); }

            // Port yang baru saja dilepas harus kembali terbaca bebas.
            Ok("Port yang sudah dilepas terbaca bebas", PortCheck.IsFree(port));
        }
    }
}

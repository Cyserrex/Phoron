using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Automation;
using Phoron.Core.Jarak;

namespace Phoron.Tests
{
    /// <summary>
    /// Uji asap antarmuka: Phoron.exe sungguhan, dikendalikan lewat UI Automation.
    ///
    /// Uji di harness utama sebagian besar membaca sumber ("kabelnya masih
    /// terpasang"), dan itu tidak menangkap tombol yang terpasang tapi tidak
    /// berbuat apa-apa - seperti menu "..." yang sempat tidak pernah terbuka.
    /// Yang ini menekan tombolnya betulan: jendela utama, tombol berteks,
    /// pindah tab lewat rail, menu "..." di Beranda, lalu keluar dengan rapi.
    ///
    /// Phoron.exe + phorond.exe sungguhan, TERPISAH dari Phoron yang sedang
    /// dipakai: pipe, mutex, dan sinyal keluar diberi akhiran uji
    /// (PHORON_PIPE / PHORON_INSTANS), akarnya folder sementara (PHORON_HOME,
    /// diwarisi daemon yang dijalankan klien). Jadi boleh jalan di mesin
    /// pengembang selagi Phoron terbuka, dan di CI - yang memang satu-satunya
    /// tempat phorond.exe dibangun (cargo tidak ada di mesin pengembang).
    ///
    /// Exe yang diuji: PHORON_ASAP_EXE (CI: dist\Phoron.exe), bawaan
    /// src\Phoron.App\bin\...\Phoron.exe. Daemon: PHORON_DAEMON_EXE, bawaan
    /// phorond.exe di sebelah exe itu; tanpa keduanya uji ini dilewati.
    /// Jalankan dengan: build.bat ui
    /// </summary>
    internal static class UjiAsapUi
    {
        static int _lulus, _gagal;
        static string _akhiran, _daemon;
        static DateTime _mulai;

        static void Ok(string nama, bool syarat, string ket = "")
        {
            if (syarat) { _lulus++; Console.WriteLine("  ok    " + nama); }
            else { _gagal++; Console.WriteLine("  GAGAL " + nama + (ket.Length > 0 ? " - " + ket : "")); }
        }

        public static int Jalankan()
        {
            Console.WriteLine("-- Uji asap antarmuka (UI Automation)");

            var exe = CariExe();
            if (exe == null) { Console.WriteLine("  GAGAL Phoron.exe belum dibangun"); return 1; }
            _daemon = (Environment.GetEnvironmentVariable("PHORON_DAEMON_EXE") ?? "").Trim();
            if (_daemon.Length == 0) _daemon = Path.Combine(Path.GetDirectoryName(exe), "phorond.exe");
            if (!File.Exists(_daemon))
            {
                // Sejak 1.43 Phoron.exe tanpa phorond hanya menampilkan pesan
                // "pasang ulang" - tidak ada jendela yang bisa diuji.
                Console.WriteLine("  dilewati: phorond.exe tidak ada (" + _daemon + "). Setel PHORON_DAEMON_EXE.");
                return 0;
            }

            SkenarioUtama(exe);
            SkenarioPanik(exe);
            SkenarioIsianProfil(exe);
            Console.WriteLine();
            Console.WriteLine("=== " + _lulus + " lulus, " + _gagal + " gagal ===");
            return _gagal == 0 ? 0 : 1;
        }

        /// <summary>Akar sementara dan akhiran nama yang baru untuk satu skenario.</summary>
        static string BuatAkar()
        {
            // Sandbox: bahasa Indonesia supaya nama tombol bisa dicari apa
            // adanya; folder bin yang dipindai dibiarkan bawaan.
            var acak = Guid.NewGuid().ToString("N").Substring(0, 8);
            _akhiran = "-asap" + acak;
            _mulai = DateTime.Now;
            var akar = Path.Combine(Path.GetTempPath(), "phoron-asap-" + acak);
            Directory.CreateDirectory(Path.Combine(akar, "logs"));
            File.WriteAllText(Path.Combine(akar, "phoron.ini"),
                "[umum]\r\nbahasa=id\r\nauto_start=0\r\nminimize_ke_tray=1\r\ncek_pembaruan=0\r\n");
            return akar;
        }

        static ProcessStartInfo Perintah(string exe, string akar)
        {
            var psi = new ProcessStartInfo(exe) { UseShellExecute = false };
            psi.EnvironmentVariables["PHORON_HOME"] = akar;
            // Pipe "phoron-asapXXXX": phorond menurunkan akhiran "-asapXXXX"
            // untuk mutex dan sinyal keluarnya (nama.rs, Nama::dari).
            psi.EnvironmentVariables["PHORON_PIPE"] = "phoron" + _akhiran;
            psi.EnvironmentVariables["PHORON_INSTANS"] = _akhiran.Substring(1);
            psi.EnvironmentVariables["PHORON_DAEMON_EXE"] = _daemon;
            return psi;
        }

        static void SkenarioUtama(string exe)
        {
            var akar = BuatAkar();
            // Sisa crash daemon dari "sesi sebelumnya": Beranda harus menawarkan
            // untuk melaporkannya.
            var logs = Path.Combine(akar, "logs");
            File.WriteAllText(Path.Combine(logs, "crash-phorond-" + _mulai.AddMinutes(-1).ToString("yyyyMMdd-HHmmss") + ".txt"),
                "phorond menemui galat tak terduga\r\npanik buatan uji asap\r\n");

            Process p = null;
            try
            {
                p = Process.Start(Perintah(exe, akar));

                var jendela = TungguJendela(p.Id, "Nav", 30);
                Ok("Phoron terbuka di jendela utama", jendela != null);
                if (jendela == null) { Selesai(p, akar); return; }

                Ok("Tombol daya berteks", CariNama(jendela, "Nyalakan semua") != null);
                Ok("Tombol keluar berteks", CariNama(jendela, "Keluar") != null);

                // Pindah tab lewat rail: Situs, lalu kembali ke Beranda.
                Ok("Rail membuka halaman Situs", PilihTab(jendela, 2, "TxtDocRoot"));
                Ok("Rail kembali ke Beranda", PilihTab(jendela, 0, "BtnPintasan"));

                // Menu "..." pernah tidak terbuka sama sekali; yang diperiksa di
                // sini menunya benar-benar muncul.
                Tekan(jendela, "BtnPintasan");
                var butir = Tunggu(() => AutomationElement.RootElement.FindFirst(TreeScope.Descendants, new AndCondition(
                    new PropertyCondition(AutomationElement.ProcessIdProperty, p.Id),
                    new PropertyCondition(AutomationElement.NameProperty, "Buka www"))), 5);
                Ok("Menu pintasan Beranda benar-benar terbuka", butir != null);

                UjiLapor(jendela, p.Id);
                UjiMacet(jendela, logs);
                Ok("Phoron tetap berjalan", !p.HasExited);
            }
            catch (Exception ex)
            {
                Ok("Uji asap selesai tanpa pengecualian", false, ex.Message);
            }
            Selesai(p, akar);
        }

        /// <summary>
        /// Utas utama daemon panik selagi jendelanya terbuka: dulu Phoron lenyap
        /// begitu saja, sekarang ia menjelaskan dulu. Paniknya dipicu kait uji
        /// daemon (pelaksana.rs, PelaksanaUji), yang hanya aktif pada nama uji.
        /// </summary>
        static void SkenarioPanik(string exe)
        {
            var akar = BuatAkar();
            Process p = null;
            try
            {
                var psi = Perintah(exe, akar);
                psi.EnvironmentVariables["PHORON_UJI_PELAKSANA"] = "1";
                p = Process.Start(psi);
                var jendela = TungguJendela(p.Id, "Nav", 30);
                Ok("Phoron terbuka untuk uji panik daemon", jendela != null);
                if (jendela == null) return;

                using (var klien = new KlienDaemon("phoron" + _akhiran))
                {
                    klien.Sambung();
                    klien.KirimAsync("catat", new System.Collections.Generic.Dictionary<string, object>
                    {
                        { "pesan", new Pesan("uji:panik-utama").KeJson() },
                    }).Wait(5000);
                }

                var judul = Tunggu(() => AutomationElement.RootElement.FindFirst(TreeScope.Descendants, new AndCondition(
                    new PropertyCondition(AutomationElement.ProcessIdProperty, p.Id),
                    new PropertyCondition(AutomationElement.NameProperty, "Daemon Phoron (phorond.exe) berhenti karena galat."))), 20);
                Ok("Daemon yang panik dijelaskan sebelum jendelanya tertutup", judul != null && !p.HasExited);
                if (judul == null) return;
                var kotak = TreeWalker.ControlViewWalker.GetParent(judul);
                Ok("Galat daemon bisa langsung dilaporkan", CariNama(kotak, "Laporkan masalah") != null);
                Ok("Tidak ditawari lanjut tanpa daemon", CariNama(kotak, "Lanjutkan") == null);
                Invoke(CariNama(kotak, "Tutup Phoron"));
                Ok("Sesudah dijelaskan, Phoron keluar", p.WaitForExit(10000));
            }
            catch (Exception ex)
            {
                Ok("Uji panik daemon selesai tanpa pengecualian", false, ex.Message);
            }
            finally { Selesai(p, akar); }
        }

        /// <summary>
        /// Apache pertama datang selagi halaman Profil terbuka. Daemon mengisinya
        /// ke profil yang menunggu, dan suntingan berikutnya di halaman itu tidak
        /// boleh menghapusnya. Di 1.43.25 isiannya hilang pada suntingan kedua:
        /// muat ulang sesudah simpan dianggap gema, jadi combo tetap
        /// "(tidak dipakai)" dan Simpan menulisnya kembali - untuk selamanya,
        /// karena jenisnya sudah tercatat di jenis_terlihat.
        ///
        /// Engine sungguhan (PHORON_UJI_ENGINE): daemon bernama uji memakai
        /// pelaksana sementara tanpa Engine. bin_roots hanya folder sandbox,
        /// supaya Laragon di mesin ini atau di CI tidak ikut terpindai. Paketnya
        /// berkas kosong: yang diuji alur profil, bukan menyalakan Apache.
        /// </summary>
        static void SkenarioIsianProfil(string exe)
        {
            var akar = BuatAkar();
            var bin = Path.Combine(akar, "bin");
            Func<string, string> pasang = jalur =>
            {
                var f = Path.Combine(bin, jalur);
                Directory.CreateDirectory(Path.GetDirectoryName(f));
                File.WriteAllText(f, "");
                return f;
            };
            pasang(@"php\php-8.3.38-Win32-vs16-x64\php.exe");
            // jenis_terlihat ada: instalasi baru yang sudah melihat PHP, belum Apache.
            File.WriteAllText(Path.Combine(akar, "phoron.ini"),
                "[umum]\r\nbahasa=id\r\nauto_start=0\r\nminimize_ke_tray=1\r\ncek_pembaruan=0\r\nkelola_hosts=0\r\n"
                + "bin_roots=" + bin + "\r\njenis_terlihat=php\r\nprofil_aktif=uji\r\n");
            var profil = Path.Combine(akar, "profiles", "uji.ini");
            Directory.CreateDirectory(Path.GetDirectoryName(profil));
            File.WriteAllText(profil,
                "[profil]\r\nnama=Uji\r\nweb_server=apache\r\nphp=php-8.3.38-Win32-vs16-x64\r\napache=\r\nnginx=\r\nmysql=\r\n"
                + "port_http=8780\r\nport_https=8743\r\nport_mysql=33906\r\nfolder_proyek=\r\nakhiran_situs=test\r\ncatatan=\r\n");
            Func<string, string> nilai = kunci =>
            {
                try
                {
                    var baris = BacaBersama(profil).Split('\n').Select(b => b.Trim())
                                                   .FirstOrDefault(b => b.StartsWith(kunci + "="));
                    return baris == null ? null : baris.Substring(kunci.Length + 1);
                }
                catch (IOException) { return null; }   // sedang diganti UI atau daemon
            };
            const string apache = "httpd-2.4.72-win64-VS18";

            Process p = null;
            try
            {
                var psi = Perintah(exe, akar);
                psi.EnvironmentVariables["PHORON_UJI_ENGINE"] = "1";
                p = Process.Start(psi);
                var jendela = TungguJendela(p.Id, "Nav", 30);
                Ok("Phoron terbuka untuk uji isian profil", jendela != null);
                if (jendela == null) return;
                Ok("Rail membuka halaman Profil", PilihTab(jendela, 4, "CmbApache"));
                Ok("Profil uji belum memakai Apache", TeksCombo(jendela, "CmbApache") == "(tidak dipakai)",
                   TeksCombo(jendela, "CmbApache"));

                // Apache pertama datang; halaman Profil tetap terbuka.
                pasang(@"apache\" + apache + @"\bin\httpd.exe");
                IsiTeks(jendela, "TxtPortHttp", "8781");
                Ok("Daemon mengisi Apache pertama ke profil",
                   Tunggu(() => nilai("apache") == apache ? "ya" : null, 10) != null, "apache=" + nilai("apache"));
                Ok("Combo Apache ikut menampilkan isian daemon",
                   Tunggu(() => TeksCombo(jendela, "CmbApache").StartsWith(apache) ? "ya" : null, 10) != null,
                   TeksCombo(jendela, "CmbApache"));

                IsiTeks(jendela, "TxtCatatan", "suntingan kedua");
                Ok("Suntingan kedua tersimpan", Tunggu(() => nilai("catatan") == "suntingan kedua" ? "ya" : null, 10) != null,
                   "catatan=" + nilai("catatan"));
                Thread.Sleep(1000);   // muat ulang yang dipicunya selesai dulu
                Ok("Suntingan berikutnya tidak menghapus isian daemon", nilai("apache") == apache, "apache=" + nilai("apache"));
            }
            catch (Exception ex)
            {
                Ok("Uji isian profil selesai tanpa pengecualian", false, ex.Message);
            }
            finally { Selesai(p, akar); }
        }

        /// <summary>Teks butir yang terpilih di sebuah combo.</summary>
        static string TeksCombo(AutomationElement akar, string id)
        {
            var c = akar.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.AutomationIdProperty, id));
            if (c == null) return "(combo " + id + " tidak ada)";
            var pilih = ((SelectionPattern)c.GetCurrentPattern(SelectionPattern.Pattern)).Current.GetSelection();
            return pilih.Length == 0 ? "(kosong)" : pilih[0].Current.Name;
        }

        /// <summary>Isi kotak teks, lalu pindah fokus: halaman Profil menyimpan saat fokus lepas.</summary>
        static void IsiTeks(AutomationElement akar, string id, string teks)
        {
            var t = akar.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.AutomationIdProperty, id));
            if (t == null) throw new InvalidOperationException("Kotak teks tidak ditemukan: " + id);
            t.SetFocus();
            ((ValuePattern)t.GetCurrentPattern(ValuePattern.Pattern)).SetValue(teks);
            akar.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.AutomationIdProperty, "TxtSuffix")).SetFocus();
        }

        /// <summary>Catatan crash sesi lalu di Beranda membuka laporan yang berisi catatannya.</summary>
        static void UjiLapor(AutomationElement jendela, int pid)
        {
            var tombol = Tunggu(() => CariNama(jendela, "Laporkan masalah"), 15);
            Ok("Crash sesi sebelumnya ditawarkan untuk dilaporkan di Beranda", tombol != null);
            if (tombol == null) return;
            Invoke(tombol);

            // Dialog milik jendela utama adalah anak jendela itu di pohon UIA.
            var isi = Tunggu(() => AutomationElement.RootElement.FindFirst(TreeScope.Descendants, new AndCondition(
                new PropertyCondition(AutomationElement.ProcessIdProperty, pid),
                new PropertyCondition(AutomationElement.AutomationIdProperty, "TxtIsiLaporan"))), 10);
            Ok("Laporan terbuka untuk diperiksa dulu", isi != null);
            if (isi == null) return;
            var teks = ((ValuePattern)isi.GetCurrentPattern(ValuePattern.Pattern)).Current.Value;
            Ok("Isi laporan memuat catatan crash dan versinya",
               teks.Contains("panik buatan uji asap") && teks.Contains("### Versi"), teks);
            // Tanpa manifest Windows 10, Environment.OSVersion selalu menjawab
            // 6.2.9200 - laporan dari semua orang tampak datang dari Windows 8.
            var build = Convert.ToString(Microsoft.Win32.Registry.GetValue(
                @"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber", ""));
            Ok("Laporan menyebut versi Windows yang sebenarnya", build.Length > 0 && teks.Contains("." + build), teks);
            // "Salin dan buka GitHub" tidak ditekan: ia membuka browser.
            var dialog = TreeWalker.ControlViewWalker.GetParent(isi);
            Invoke(CariNama(dialog, "Tutup"));
            Ok("Ditutup tanpa menyalin: tawarannya tetap ada", Tunggu(() => CariNama(jendela, "Laporkan masalah"), 5) != null);
        }

        [DllImport("user32.dll")]
        static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("kernel32.dll")]
        static extern IntPtr OpenThread(uint akses, bool warisi, uint id);
        [DllImport("kernel32.dll")]
        static extern uint SuspendThread(IntPtr utas);
        [DllImport("kernel32.dll")]
        static extern uint ResumeThread(IntPtr utas);
        [DllImport("kernel32.dll")]
        static extern bool CloseHandle(IntPtr h);

        /// <summary>
        /// Utas layar dibekukan dari luar 13 detik - Phoron tidak punya kait uji
        /// untuk ini, dan memang tidak perlu - lalu dilanjutkan.
        /// </summary>
        static void UjiMacet(AutomationElement jendela, string logs)
        {
            uint pid;
            var utas = OpenThread(0x0002 /* THREAD_SUSPEND_RESUME */, false,
                GetWindowThreadProcessId(new IntPtr(jendela.Current.NativeWindowHandle), out pid));
            Ok("Utas layar bisa dibekukan uji", utas != IntPtr.Zero);
            if (utas == IntPtr.Zero) return;
            Func<string> catatan = () => Directory.GetFiles(logs, "macet-*.log").FirstOrDefault();
            Ok("Jendela yang sehat tidak dicatat macet", catatan() == null);
            SuspendThread(utas);
            try { Tunggu(catatan, 16); }
            finally { ResumeThread(utas); CloseHandle(utas); }
            var jalur = catatan();
            Ok("Jendela yang tidak merespons dicatat", jalur != null);
            if (jalur == null) return;
            var pulih = Tunggu(() => { var t = BacaBersama(jalur); return t.Contains("Pulih sesudah") ? t : null; }, 10);
            var isi = BacaBersama(jalur);
            Ok("Jendela jalan lagi dan pulihnya dicatat", pulih != null, isi);
            Ok("Catatannya memuat jejak utas layar", isi.Contains("Dispatcher"), isi);
        }

        /// <summary>Baca tanpa menghalangi Phoron yang sedang menambahi berkasnya.</summary>
        static string BacaBersama(string jalur)
        {
            using (var fs = new FileStream(jalur, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            using (var r = new StreamReader(fs)) return r.ReadToEnd();
        }

        static void Selesai(Process p, string akar)
        {
            if (p != null && !p.HasExited)
            {
                // Jalur keluar yang sama dengan pemasang: sinyal bernama milik
                // daemon (berakhiran uji), bukan bunuh. Daemon keluar lalu
                // berpamitan ke UI, dan UI ikut keluar.
                EventWaitHandle h;
                if (EventWaitHandle.TryOpenExisting("Phoron.KeluarSekarang" + _akhiran, out h)) { h.Set(); h.Dispose(); }
                bool keluar = p.WaitForExit(20000);
                Ok("Phoron keluar dengan rapi lewat sinyal daemon", keluar);
                if (!keluar) try { p.Kill(); } catch { }
            }
            // Daemon uji yang masih tersisa: hanya yang exe-nya sama dan mulai
            // SESUDAH uji ini - daemon Phoron yang sedang dipakai (exe yang sama
            // di mesin pengembang) mulai lebih dulu dan tidak disentuh.
            Ok("Daemon uji ikut keluar", TungguDaemonUjiHabis(20));
            try { Directory.Delete(akar, true); } catch { }
        }

        static bool TungguDaemonUjiHabis(int detik)
        {
            if (string.IsNullOrEmpty(_daemon)) return true;
            var jalur = Path.GetFullPath(_daemon);
            Func<Process[]> sisa = () => Process.GetProcessesByName("phorond").Where(x =>
            {
                try
                {
                    return string.Equals(Path.GetFullPath(x.MainModule.FileName), jalur, StringComparison.OrdinalIgnoreCase)
                           && x.StartTime >= _mulai.AddSeconds(-1);
                }
                catch { return false; }
            }).ToArray();
            var batas = DateTime.UtcNow.AddSeconds(detik);
            while (DateTime.UtcNow < batas)
            {
                if (sisa().Length == 0) return true;
                Thread.Sleep(250);
            }
            foreach (var x in sisa()) try { x.Kill(); } catch { }
            return false;
        }

        static string CariExe()
        {
            var lain = (Environment.GetEnvironmentVariable("PHORON_ASAP_EXE") ?? "").Trim();
            if (lain.Length > 0) return File.Exists(lain) ? Path.GetFullPath(lain) : null;
            var dir = new DirectoryInfo(AppDomain.CurrentDomain.BaseDirectory);
            while (dir != null && !Directory.Exists(Path.Combine(dir.FullName, "src", "Phoron.App"))) dir = dir.Parent;
            if (dir == null) return null;
            foreach (var konf in new[] { "Debug", "Release" })
            {
                var f = Path.Combine(dir.FullName, "src", "Phoron.App", "bin", konf, "net48", "Phoron.exe");
                if (File.Exists(f)) return f;
            }
            return null;
        }

        static AutomationElement Jendela(int pid, string idDiDalam)
        {
            var semua = AutomationElement.RootElement.FindAll(TreeScope.Children,
                new PropertyCondition(AutomationElement.ProcessIdProperty, pid));
            foreach (AutomationElement w in semua)
                if (w.FindFirst(TreeScope.Descendants,
                        new PropertyCondition(AutomationElement.AutomationIdProperty, idDiDalam)) != null) return w;
            return null;
        }

        static AutomationElement CariId(int pid, string id) { return Jendela(pid, id); }

        static AutomationElement TungguJendela(int pid, string idDiDalam, int detik)
        {
            return Tunggu(() => Jendela(pid, idDiDalam), detik);
        }

        static AutomationElement CariNama(AutomationElement akar, string nama)
        {
            return akar.FindFirst(TreeScope.Descendants, new AndCondition(
                new PropertyCondition(AutomationElement.NameProperty, nama),
                new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Button)));
        }

        static T Tunggu<T>(Func<T> cari, int detik) where T : class
        {
            var batas = DateTime.UtcNow.AddSeconds(detik);
            while (DateTime.UtcNow < batas)
            {
                try { var h = cari(); if (h != null) return h; } catch (ElementNotAvailableException) { }
                Thread.Sleep(250);
            }
            return null;
        }

        /// <summary>Pilih butir rail ke-<paramref name="indeks"/> (pemisah tidak dihitung), tunggu elemen halamannya.</summary>
        static bool PilihTab(AutomationElement jendela, int indeks, string idDiHalaman)
        {
            var nav = jendela.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.AutomationIdProperty, "Nav"));
            var butir = nav.FindAll(TreeScope.Children, new AndCondition(
                new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.ListItem),
                new PropertyCondition(AutomationElement.IsEnabledProperty, true)));
            if (indeks >= butir.Count) return false;
            ((SelectionItemPattern)butir[indeks].GetCurrentPattern(SelectionItemPattern.Pattern)).Select();
            return Tunggu(() => jendela.FindFirst(TreeScope.Descendants,
                new PropertyCondition(AutomationElement.AutomationIdProperty, idDiHalaman)), 5) != null;
        }

        static void Tekan(AutomationElement akar, string id)
        {
            var b = akar.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.AutomationIdProperty, id));
            if (b == null) throw new InvalidOperationException("Tombol tidak ditemukan: " + id);
            Invoke(b);
        }

        static void Invoke(AutomationElement b)
        {
            ((InvokePattern)b.GetCurrentPattern(InvokePattern.Pattern)).Invoke();
        }
    }
}

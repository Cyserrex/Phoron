namespace Phoron.Core
{
    public static partial class Lang
    {
        /// <summary>Laporan masalah, kotak galat, dan catatannya di Beranda: { id, en, jv, bjn }.</summary>
        static string[][] BarisLaporan()
        {
            return new[]
            {
                // Catatan di panel Perhatian
                new[] { "Laporkan masalah", "Report a problem", "Laporake masalah", "Lapurakan masalah" },
                new[] { "Phoron menemui galat pada {0}.",
                        "Phoron hit an error on {0}.",
                        "Phoron nemu galat ing {0}.",
                        "Phoron tatamu kasalahan pas {0}." },
                new[] { "Daemon Phoron (phorond.exe) menemui galat pada {0}.",
                        "The Phoron daemon (phorond.exe) hit an error on {0}.",
                        "Daemon Phoron (phorond.exe) nemu galat ing {0}.",
                        "Daemon Phoron (phorond.exe) tatamu kasalahan pas {0}." },
                new[] { "Jendela Phoron sempat tidak merespons pada {0}.",
                        "The Phoron window stopped responding for a while on {0}.",
                        "Jendhela Phoron sempat ora nanggapi ing {0}.",
                        "Jandila Phoron sempat kada manyahut pas {0}." },
                new[] { "Phoron berhenti mendadak pada {0}.",
                        "Phoron stopped unexpectedly on {0}.",
                        "Phoron mandheg ndadak ing {0}.",
                        "Phoron baranti mandadak pas {0}." },
                new[] { "Tekan \"Laporkan masalah\" di bawah untuk melihat rinciannya dan melaporkannya.",
                        "Press \"Report a problem\" below to see the details and report it.",
                        "Pencet \"Laporake masalah\" ing ngisor kanggo ndeleng rinciane lan nglaporake.",
                        "Tikan \"Lapurakan masalah\" di bawah gasan malihat rinciannya wan malapurakannya." },

                // LaporanDialog
                new[] { "Laporan ini dikirim lewat halaman GitHub Phoron dan bisa dibaca siapa saja. Periksa isinya, lalu hapus bagian yang tidak ingin Anda bagikan, misalnya nama proyek.",
                        "This report is sent through Phoron's GitHub page and anyone can read it. Check the contents, then delete anything you don't want to share, such as project names.",
                        "Laporan iki dikirim liwat kaca GitHub Phoron lan bisa diwaca sapa wae. Priksanen isine, banjur busaken perangan sing ora pengin dibagekake, upamane jeneng proyek.",
                        "Lapuran ini dikirim lewat laman GitHub Phoron wan kawa dibaca siapa haja. Pariksa isinya, imbah itu hapus bagian nang kada handak Pian bagiakan, umpamanya ngaran proyek." },
                new[] { "Apa yang sedang Anda kerjakan saat itu? (boleh dikosongkan)",
                        "What were you doing at the time? (optional)",
                        "Apa sing lagi ditindakake nalika kuwi? (kena dikosongake)",
                        "Apa nang lagi Pian gawi waktu itu? (kawa dikosongakan)" },
                new[] { "Isi laporan (bisa disunting)",
                        "Report contents (editable)",
                        "Isi laporan (bisa disunting)",
                        "Isi lapuran (kawa disunting)" },
                new[] { "Salin dan buka GitHub", "Copy and open GitHub", "Salin lan bukak GitHub", "Salin wan buka GitHub" },
                new[] { "Salin saja", "Copy only", "Salin wae", "Salin haja" },
                new[] { "Laporan sudah disalin. Di halaman GitHub yang terbuka, tempel dengan Ctrl+V lalu kirim (perlu akun GitHub).",
                        "The report has been copied. On the GitHub page that opened, paste it with Ctrl+V and submit it (a GitHub account is required).",
                        "Laporan wis disalin. Ing kaca GitHub sing kabukak, tempelen nganggo Ctrl+V banjur kirimen (perlu akun GitHub).",
                        "Lapuran sudah disalin. Di laman GitHub nang tabuka, tampal lawan Ctrl+V imbah itu kirim (parlu akun GitHub)." },
                new[] { "Laporan sudah disalin ke papan klip.",
                        "The report has been copied to the clipboard.",
                        "Laporan wis disalin menyang papan klip.",
                        "Lapuran sudah disalin ka papan klip." },
                new[] { "Tempel laporannya di sini dengan Ctrl+V (Phoron sudah menyalinnya), lalu kirim.",
                        "Paste the report here with Ctrl+V (Phoron has already copied it), then submit.",
                        "Tempelen laporane ing kene nganggo Ctrl+V (Phoron wis nyalin), banjur kirimen.",
                        "Tampal lapurannya di sini lawan Ctrl+V (Phoron sudah manyalinnya), imbah itu kirim." },

                // Kotak galat (App, GalatDialog)
                new[] { "Layanan yang sedang berjalan tidak terganggu.",
                        "Running services are not affected.",
                        "Layanan sing lagi mlaku ora keganggu.",
                        "Layanan nang lagi bajalan kada taganggu." },
                new[] { "Daemon Phoron (phorond.exe) berhenti karena galat.",
                        "The Phoron daemon (phorond.exe) stopped because of an error.",
                        "Daemon Phoron (phorond.exe) mandheg amarga galat.",
                        "Daemon Phoron (phorond.exe) baranti gara-gara kasalahan." },
                new[] { "Apache, MySQL, dan proyek Node yang dijalankan Phoron ikut berhenti.",
                        "Apache, MySQL, and the Node projects started by Phoron have stopped with it.",
                        "Apache, MySQL, lan proyek Node sing dilakokake Phoron melu mandheg.",
                        "Apache, MySQL, wan proyek Node nang dijalanakan Phoron umpat baranti." },
                new[] { "Phoron akan ditutup. Buka lagi Phoron, lalu nyalakan layanannya seperti biasa.",
                        "Phoron will close. Open it again, then start the services as usual.",
                        "Phoron bakal ditutup. Bukaken maneh Phoron, banjur uripna layanane kaya biasane.",
                        "Phoron akan ditutup. Buka pulang Phoron, imbah itu hidupakan layanannya kaya biasa." },
                new[] { "Lanjutkan", "Continue", "Terusake", "Lanjutakan" },
                new[] { "Tutup Phoron", "Close Phoron", "Tutup Phoron", "Tutup Phoron" },
                new[] { "Saat Phoron dibuka lagi, masalah ini bisa dilaporkan dari Beranda.",
                        "The next time Phoron is opened, this problem can be reported from Home.",
                        "Nalika Phoron dibukak maneh, masalah iki bisa dilaporake saka Ngarep.",
                        "Pas Phoron dibuka pulang, masalah ini kawa dilapurakan matan Laman Muka." },
            };
        }
    }
}

# Rencana: Core Phoron di Rust (daemon)

Dikerjakan di branch `rust-daemon`, digabung ke `main` dan dirilis sejak
1.42.0 (gerbang rilis di bawah). Sejak 1.43 Core C# dalam-proses ("mode lama")
sudah pensiun: phorond.exe satu-satunya mesin, Phoron.exe hanya klien pipe
(lihat "Tahap pensiun"). Rilis 1.41.x adalah versi C# terakhir.

## Bentuk akhir

```
phorond.exe (Rust, selalu hidup)            Phoron.exe (WPF, hanya saat dibuka)
- ikon baki + menu baki                <--> - semua halaman
- seluruh Core: profil, setelan,            - klien pipe, tanpa logika layanan
  pemindai bin, ConfigWriter, hosts,        - keluar penuh saat jendela ditutup
  SSL, start/stop httpd/nginx/mysqld/
  php-cgi/Node, Job Object, log
        ^ named pipe \\.\pipe\phoron (JSON per baris)
```

UI yang crash tidak ikut mematikan Apache/MySQL. Di baki, yang hidup hanya
`phorond.exe`.

## Prinsip

- **Per fitur, bukan per baris.** Sejak tahap B, Rust ditulis mengikuti cara
  kerja dan fitur Phoron, bukan terjemahan baris demi baris kode C#. Kebiasaan
  .NET yang tidak terasa pengguna tidak ditiru, dan cara yang lebih baik di
  Rust dipakai (mis. port dan PID dari `GetExtendedTcpTable`, bukan `netstat`).
- **Yang tetap wajib sama:**
  1. Format berkas milik pengguna (`phoron.ini`, `profiles\*.ini`, `apps.ini`)
     identik byte demi byte - pengguna 1.41 (C#) naik ke versi Rust tanpa
     kehilangan apa pun. Sesudah C# pensiun, ini dijaga berkas emas.
  2. Hasil yang dilihat pengguna: daftar paket hasil pindai, daftar situs dan
     nama hostnya, config yang membuat Apache/PHP/MySQL jalan. Dibuktikan
     dengan membandingkan HASIL (uji setara, uji live), bukan kodenya.
  3. Pelajaran bug lama. Komentar "kenapa" di C# adalah kasus nyata; tiap
     kasus jadi butir daftar periksa fitur dan punya uji, walau kodenya ditulis
     ulang dengan cara lain.
- **Dependensi seminimal mungkin.** `serde`/`serde_json` untuk protokol,
  `windows-sys` untuk Win32, `unicode-normalization` untuk nama host. Tidak ada
  runtime async.
- **Satu fitur selesai = daftar periksa terpenuhi + uji Rust + hasil setara
  dengan Phoron C# pada data nyata.** (Berlaku selama port; sesudah pensiun,
  "setara" berarti sama dengan berkas emas, lihat "Uji setara".)

## Tata letak

```
daemon/
  Cargo.toml          workspace
  inti/               crate lib `phoron_inti` - port Phoron.Core
  phorond/            crate bin - pipe server, baki, siklus hidup (tahap D)
  inti/tests/setara*.rs uji setara: keluaran Rust vs berkas emas
  inti/tests/emas/    berkas emas (keluaran Core C# yang dibekukan), BEKU
  uji_setara*.ps1     usang: kini hanya menolak dan menjelaskan
```

## Urutan port

| Tahap | Modul C# | Isi | Status |
|---|---|---|---|
| A | `Ini`, `AtomicFile`, `Paths` | dasar baca/tulis berkas | selesai |
| A | `Settings`, `Rahasia` (DPAPI), `Deteksi` | setelan global | selesai |
| A | `Models` (`Profile`, `BinPackage`), `ProfileStore` | profil (tanpa `Seed`) | selesai |
| A | protokol pipe | tipe pesan JSON (v1) | selesai |
| B | `BinScanner`, `BinProbe`, `RuntimeVc` | pemindai versi (`bin.rs`) | selesai |
| B | `SiteScanner`, `NodeApps`, `PortCheck` | situs, proyek Node, port (`situs.rs`, `node_apps.rs`, `port.rs`) | selesai |
| C | `ConfigWriter` (1.473 baris) | httpd.conf, nginx, php.ini, my.ini, vhost (`config.rs`, `beranda.rs`, `oracle.rs`) | selesai |
| C | `HostsFile`, `HostsTool`, `SslTool`, `HstsPeriksa` | hosts, sertifikat (`hosts.rs`, `ssl.rs`, `hsts.rs`) | selesai |
| D | `ProcessJob`, `ServiceManager` (1.114) | start/stop, Job Object (`process_job.rs`, `services/`) | selesai |
| D | `NodeRunner`, `Engine` (1.062), `LogFile`, `Crash` | orkestrasi, log (`node_runner.rs`, `engine.rs`, `log_file.rs`; crash di phorond) | selesai |
| D | `phorond`: pipe server, baki, sinyal keluar, mutex | daemon (`phorond/`, Engine dipasang lewat `PelaksanaEngine`) | selesai |
| E | UI WPF jadi klien pipe | `Engine` mode jarak (`src/Phoron.Core/Jarak`) | selesai |
| E | `Updater`, `Downloader`, `MySqlKlien`, `MySqlSkema`, `KlienLuar`, `CatatanDitutup` | tetap C# di sisi UI (hanya dipakai saat jendela terbuka) | diputuskan |

`Lang*`/`Bantuan` (teks UI) tetap di C#: daemon hanya mengirim kunci pesan
dan argumennya, UI yang menerjemahkan.

## Uji setara

Selama port: untuk tiap modul yang menulis berkas, versi C# dan Rust
dijalankan pada sandbox yang sama (`PHORON_HOME`) dan berkas hasilnya
dibandingkan byte demi byte. Bahannya dibangkitkan dari data demo, bukan data
pengguna.

Sejak tahap pensiun 2: keluaran C# itu dibekukan sebagai berkas emas di
`inti/tests/emas/` (lihat README di sana), dan `cargo test` membandingkan
keluaran Rust dengan emas tanpa C#, juga di CI. Core C# sudah dihapus, jadi
emas tidak bisa dibuat ulang. Perubahan perilaku Rust yang disengaja =
sunting berkas emas yang bersangkutan dengan tangan, tinjau diff-nya, dan
tulis alasannya di pesan commit.

## Gerbang rilis

1. Semua uji Rust lulus, dan uji setara identik untuk semua profil demo.
2. Uji live (`build.bat live`) lulus dengan daemon Rust: Apache tiap kombinasi
   PHP, MySQL dari folder data kosong. (Target `live` dibuang di tahap
   pensiun 3; padanannya kini uji `nyata_*` di `cargo test`.)
3. Uji asap UI lulus dengan UI sebagai klien pipe.
4. Dipakai harian minimal satu minggu tanpa regresi.

## Menjalankan uji

```powershell
cd daemon
cargo test                     # semua uji Rust, termasuk uji setara vs emas
cargo test --test setara       # hanya uji setara (juga setara_config, setara_hosts, setara_proses)
```

Uji setara juga bisa dijalankan pada SALINAN data sungguhan: salin
`phoron.ini` dan `profiles\` ke folder sementara, setel
`PHORON_SETARA_NYATA` ke folder itu, lalu `cargo test --test setara`.

## Catatan perbedaan yang disengaja

- Urutan berkas profil meniru urutan budaya .NET secara perkiraan
  (`teks::urut_budaya`): tanda hubung diabaikan dulu, lalu tidak peka
  besar-kecil. Cukup untuk nama berkas buatan `Slug`.
- `char.IsLetterOrDigit` vs `is_alphabetic || is_numeric`: beda hanya untuk
  angka romawi/pecahan Unicode di nama profil.
- `cek_terakhir` berzona selain UTC ditulis ulang sebagai UTC (C# hanya
  pernah menulis UTC).

## Status (12 Desember 2026)

Semua tahap selesai, termasuk pensiun Core C# (1.43, lihat di bawah);
rilis terakhir 1.43.16. Crate yang sama juga dikompilasi untuk macOS
(`MAC.md`, rilis terpisah `mac-v<versi>`).

- 360 fungsi `#[test]` di `inti` dan `phorond`, 25 di antaranya uji
  `nyata_*` (Apache/Nginx/MySQL/Node sungguhan dari Laragon di sandbox) yang
  jadi gerbang rilis di CI; uji setara config/hosts/proses identik dengan
  berkas emas. CI macOS menjalankan uji Rust plus uji asap httpd + php
  Homebrew.

Diukur 27 November 2026 (rilis 1.42.0, saat itu 212 uji Rust dan 945 uji
C#):

- UI WPF sungguhan + phorond di sandbox: Nyalakan semua -> Apache + MySQL
  jalan, HTTP 200; Keluar -> MySQL "Shutdown complete", daemon dan UI
  berakhir, port lepas.
- Dengan data pemasangan sungguhan (PHORON_HOME=C:\Phoron): profil aktif dan
  situs terbaca sama, phoron.ini tidak berubah, Apache + PHP 5.6 melayani
  http://localhost/.
- phorond diam di baki: sekitar 11 MB working set, 2 MB private.

## Sisa sesudah 1.42.0

Selesai:
- Pemasang diuji sungguhan (upgrade 1.42.0 senyap, ber-Administrator, di atas
  daemon yang hidup). Temuan: daemon tidak dinyalakan lagi karena entri [Run]
  ber-`skipifsilent`; sekarang ada entri `phorond.exe --baki` sendiri bila
  Phoron hidup saat pemasangan dimulai.
- Hosts dan sertifikat (Pulihkan / Bersihkan / Daftarkan hosts, buat dan
  percayai sertifikat) lewat perintah protokol; galat hak akses = `perlu_admin`.
- Setelan "Bisa dibuka dari perangkat lain di jaringan" (`akses_jaringan`,
  bawaan mati): Apache/Nginx di 127.0.0.1 kecuali dinyalakan. MySQL selalu
  `bind-address=127.0.0.1` - dulu hanya di uji, jadi MySQL terbuka ke jaringan.

Tersisa:
1. Dipakai harian minimal satu minggu (gerbang rilis butir 4).

## Tahap pensiun Core C# (1.43) - selesai

Sampai 1.42.x Phoron.exe masih bisa menjalankan semua layanan sendiri bila
phorond.exe tidak ada ("mode lama", juga `PHORON_DAEMON=0`). Dua mesin berarti
setiap perbaikan ditulis dua kali dan uji C# yang menjaga mode lama ikut
membebani. Mode itu dipensiunkan dalam tiga tahap:

1. **Daemon wajib.** Tanpa phorond.exe, Program.cs menjawab `DaemonHilang`
   (pesan + tawaran halaman unduhan) alih-alih jatuh ke mode lama.
2. **Acuan setara tanpa C#.** Keluaran Core C# dibekukan sebagai berkas emas
   (`inti/tests/emas/`), uji setara Rust membacanya tanpa C#, dan uji C#
   dalam-proses diporting ke Rust (38 uji baru). CI hijau.
3. **Core C# dalam-proses dihapus.** ConfigWriter, ServiceManager, NodeRunner,
   ProcessJob, HstsPeriksa, LogFile, jalur `new Engine()` tanpa klien,
   `ModeDaemon.Aktif`/`Paksa`, baki milik jendela, target `build.bat live`,
   dan mode harness `live`/`setara`/`setara-modul`. Yang masih dipakai UI
   (php.ini lokal untuk daftar ekstensi, cadangan hosts, status sertifikat)
   dipindah ke `PhpLokal.cs` dkk. Uji C#: 656 lulus (dulu 1013, selisihnya
   uji mode lama yang kini ada di Rust atau tidak relevan lagi).

Yang sengaja dipertahankan: `BinScanner` di UI sebagai cadangan, karena
handshake hanya menyamakan versi protokol dan daemon 1.42.0-1.42.2 belum
mengenal perintah `paket` (menjawab `belum_ada`).

Akibatnya: berkas emas BEKU (tidak bisa dibuat ulang), dan
`buat_emas.ps1`/`uji_setara*.ps1` kini hanya menolak sambil menjelaskan.

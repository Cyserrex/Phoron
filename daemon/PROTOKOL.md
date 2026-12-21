# Protokol UI <-> daemon (v2)

Sumber kebenaran: `daemon/inti/src/protokol.rs`. Dokumen ini ringkasannya
untuk sisi C#.

## Sambungan

- Named pipe `\\.\pipe\phoron`, dua arah, mode byte. Deskriptor keamanannya
  eksplisit: akses penuh hanya untuk SID pengguna yang menjalankan daemon,
  SYSTEM, dan Administrators (tanpa Everyone/anonymous), label integritas
  Medium. Jadi UI tanpa hak admin tetap bisa menyambung ke daemon yang
  ber-Administrator. Mutex `Phoron.Daemon` sama; sinyal
  `Phoron.KeluarSekarang` berlabel Low (seperti UI WPF sebelum 1.42).
- Satu pesan = satu baris JSON UTF-8 diakhiri `\n`. Baris > 4 MiB ditolak.
- Satu daemon melayani banyak klien sekaligus (UI, menu baki tidak perlu pipe).
- Pesan pertama klien WAJIB `halo`. Daemon menjawab `protokol_beda` bila
  versinya lain; UI lalu menampilkan pesan "Phoron perlu dipasang ulang".
- Klien yang tersambung tapi belum mengirim `halo` dalam 10 detik diputus.
- Pesan pertama selain `halo` dijawab `gagal` lalu sambungan diputus. Baris
  rusak SESUDAH `halo` dijawab `tidak_terbaca` (dengan `id` bila terbaca,
  selain itu `id` 0) dan sambungan tetap hidup.
- Klien yang berhenti membaca (antrean kabar penuh, atau satu tulisan tidak
  selesai dalam 5 detik) diputus; UI menyambung ulang lalu meminta `keadaan`.
- Sisi C#: buka pipe dengan `PipeOptions.Asynchronous`. Pada pegangan
  sinkron Windows menjalankan baca dan tulis satu per satu, jadi baca yang
  menunggu kabar akan menahan pengiriman permintaan.
- Nama uji: env `PHORON_NAMA_UJI` atau `phorond --pipe-uji <akhiran>` memberi
  akhiran pada pipe, mutex, dan sinyal keluar. Env `PHORON_PIPE` (atau
  `--pipe <nama>`) mengganti nama pipe utuh (tanpa `\\.\pipe\`); tanpa
  akhiran eksplisit, nama itu juga menurunkan akhiran mutex dan sinyal
  (`phoron-uji-x` -> `Phoron.Daemon-uji-x`), supaya daemon uji UI tidak
  bertabrakan dengan Phoron yang sedang dipakai.
- Perintah yang panik di dalam daemon dijawab `gagal` (kunci "Perintah {0}
  gagal karena galat tak terduga di Phoron. ..." dengan nama perintahnya);
  berkas `logs\crash-phorond-*.txt` ditulis (20 terbaru disimpan) dan daemon
  tetap hidup.

## UI -> daemon: Permintaan

```json
{"id":7,"perintah":"ganti_profil","data":{"file_name":"php-8-1-10-apache-2-4-54","restart":true}}
{"id":1,"perintah":"keadaan"}
```

`id` bilangan bulat buatan UI, naik terus. Perintah tanpa data tidak punya
kunci `data`.

| perintah | data | hasil (`hasil`) |
|---|---|---|
| `halo` | `{versi_ui, protokol: 2}` | `{versi_daemon, protokol, akar}`; UI menolak bila `akar` bukan folder akarnya sendiri (kosong = daemon 1.42.0, diterima) |
| `keadaan` | - | `Keadaan` |
| `muat_ulang` | - | - (membaca ulang profil dan apps.ini, memindai ulang paket dan situs; phoron.ini TIDAK dibaca ulang - setelan di memori daemon sumber kebenaran) |
| `paket` | - | `[BinPackage, ...]` hasil pindaian terakhir daemon (medan snake_case seperti `model.rs`; `kunci` kosong = sama dengan `id`). UI memakainya alih-alih memindai bin sendiri: memindai berarti menjalankan php/httpd/mysqld untuk folder tanpa versi di namanya (XAMPP), dan singgahan versinya hanya hidup selama proses. Untuk daftar segar sesudah isi bin berubah, kirim `muat_ulang` dulu pada sambungan yang sama. Aditif sejak 1.42.3: daemon lama menjawab `belum_ada` dan UI memindai sendiri |
| `simpan_setelan` | `{setelan: Settings}` | - (`active_profile` dan `situs_terakhir` di dalamnya diabaikan) |
| `ubah_setelan` | `{perubahan: {medan: nilai, ...}}` hanya medan yang diubah | - (dipakai UI; mencegah menimpa perubahan dari menu baki). Menyebut `active_profile` = `gagal` "Profil aktif diganti lewat Ganti profil, bukan lewat setelan."; `situs_terakhir` juga ditolak (pakai `catat_situs_dibuka`) |
| `mulai_ulang_admin` | - | - (daemon baru ber-Administrator; layanan hidup dinyalakan lagi; lihat Siklus hidup). UAC dibatalkan = `gagal` "Hak Administrator tidak diberikan." |
| `terapkan` | - | - (peringatan di `peringatan`) |
| `ganti_profil` | `{file_name, restart}` | - |
| `nyalakan_semua` / `matikan_semua` | - | - |
| `nyalakan_web` / `matikan_web` / `nyalakan_db` / `matikan_db` | - | - |
| `jalankan_node` | `{path, port_sekali}` (0 = biasa) | URL (string) atau null |
| `hentikan_node` | `{path}` | - |
| `hentikan_semua_node` | - | - |
| `riwayat_node` | `{path}` | `["baris", ...]` |
| `riwayat_log` | - | `[BarisLogJarak, ...]` |
| `sisa_proses` | - | `[Usage, ...]` |
| `hentikan_sisa` | - | - (yang gagal di `peringatan`) |
| `catat_situs_dibuka` | `{path}` | - |
| `catat` | `{pesan: Pesan}` | - |
| `pulihkan_hosts` | `{nama}` nama berkas cadangan di `data\hosts-backup` (bukan jalur) | - . Tidak ber-Administrator = `perlu_admin` |
| `bersihkan_hosts` | - | - (blok Phoron dibuang; baris lain tetap) |
| `daftarkan_hosts` | - | daftar nama situs semua profil yang ditulis |
| `buat_sertifikat` | - | - (etc\ssl untuk akhiran profil aktif; config ditulis lewat `terapkan` sesudahnya) |
| `percayai_sertifikat` | - | - (CA ke Trusted Root; tidak ber-Administrator = `perlu_admin`) |
| `keluar` | - | - lalu kabar `pamit` |

## daemon -> UI

Jawaban (punya `id`):

```json
{"id":7,"status":"ok","hasil":{...},"peringatan":[{"kunci":"...","args":["..."]}]}
{"id":7,"status":"galat","galat":{"jenis":"gagal","pesan":{"kunci":"...","args":[]}}}
```

`galat.jenis`: `belum_ada {perintah}`, `protokol_beda {daemon, ui}`,
`tidak_terbaca {sebab}`, `gagal {pesan}`, `perlu_admin {pesan}` (aksi hosts/
sertifikat butuh Administrator; UI menawarkan `mulai_ulang_admin`).

Kabar (tanpa `id`, dikirim ke semua klien):

```json
{"kabar":"status","data":{"web":"Jalan","db":"Berhenti"}}
{"kabar":"log","data":{"waktu":"2026-11-27T07:50:29.1234567Z","pesan":{"kunci":"..."}}}
{"kabar":"node","data":{"path":"D:\\web\\toko","berjalan":true,"url":"http://localhost:3000"}}
{"kabar":"node_keluaran","data":{"path":"D:\\web\\toko","baris":"ready on ..."}}
{"kabar":"perlu_muat_ulang"}
{"kabar":"profil_diubah"}
{"kabar":"pamit","data":null}
```

`profil_diubah` (aditif sejak 1.43.26): daemon sendiri menulis berkas profil,
yaitu paket pertama sebuah jenis diisikan ke profil yang masih kosong.
Kabar ini biasanya tiba SELAMA `muat_ulang` milik UI, dan `perlu_muat_ulang`
dari aksi itu dianggap gema, jadi tidak memuat ulang. Karena itu UI wajib
langsung membaca ulang profil begitu `profil_diubah` datang, tanpa ditahan
dan tanpa ditebus gema. Kalau tidak, salinan profil di memori UI akan
menimpa isian daemon pada simpan berikutnya. UI lama mengabaikannya.

`pamit` ber-`data` `"panik"` bila daemon berhenti karena galat yang tidak
tertangkap, bukan karena diminta: UI menjelaskannya dulu sebelum ikut keluar.
Selain itu `data` null atau tidak ada.

Bedakan jawaban dan kabar dari ada tidaknya kunci `id`.

`node_keluaran` punya `pesan` opsional untuk baris buatan Phoron sendiri
("-- dihentikan --", galat keluar, peringatan HSTS). Bila ada, tampilkan
`Lang.T(pesan.kunci, pesan.args)`; bila tidak, `baris` apa adanya.

## Bentuk data

- `Pesan`: `{kunci, args?}`. `kunci` = teks templat Indonesia persis seperti
  argumen `Lang.T` di C#; UI memanggil `Lang.T(kunci, args)`.
- `ServiceState`: `"Berhenti" | "Menyalakan" | "Jalan" | "Mematikan" | "Gagal"`.
- `StatusLayanan`: `{web, db, galat_web?: Pesan, galat_db?: Pesan}`.
- `StatusNode`: `{path, berjalan, url?, port_bentrok?}`.
- `Keadaan`: `{status, profil_aktif, node: [StatusNode], perlu_restart_web,
  perlu_restart_db, peringatan_terapkan?: [Pesan], masalah_muat?: [Pesan], admin}`.
- `Usage`: `{port, in_use, pid, process_name, jalur}`.
- `Settings` (nama kunci = nama medan Rust): `bin_roots, situs_terakhir,
  active_profile, auto_start_services, minimize_to_tray, auto_vhost, opcache,
  manage_hosts, php_ini_ke_folder_php, log_rinci, beranda_di_akar, tema,
  jendela_lebar, jendela_tinggi, bahasa, cek_pembaruan, cek_terakhir
  ({detik, tick} atau null), terminal, editor, db_pengguna, heidi_sql, db_sandi`.

## Siapa menulis berkas apa

| Berkas | Penulis |
|---|---|
| `phoron.ini` | daemon saja (UI mengirim `simpan_setelan`) |
| `profiles\*.ini` | UI, lalu `muat_ulang`. Daemon juga: membuat profil awal saat belum ada profil, dan mengisi versi yang masih kosong saat paket pertama sebuah jenis datang (lalu kabar `profil_diubah`) |
| `apps.ini` | UI, lalu `muat_ulang` |
| `etc\...` (config), hosts, sertifikat | daemon saja |
| `logs\...` | daemon |

## Siklus hidup

- `phorond.exe` memegang ikon baki dan layanan; hidup sepanjang hari. Mutex
  `Phoron.Daemon`; event bernama `Phoron.KeluarSekarang` (AUTO-reset, sama
  seperti UI WPF sebelum 1.42; dipakai pemasang) membuatnya keluar dengan rapi.
- UI TIDAK menunggu `Phoron.KeluarSekarang` (event
  auto-reset hanya membangunkan satu penunggu). Daemon yang menunggunya; UI
  ikut keluar karena menerima kabar `pamit`.
- Jalur keluar tunggal (perintah `keluar`, menu Keluar, sinyal pemasang,
  `taskkill` tanpa `/f` = WM_CLOSE, akhir sesi Windows, panik di utas utama):
  gerbang ditutup -> `sebelum_keluar` (`Engine::tutup`: start dan ganti
  profil baru ditolak, start yang berjalan dibatalkan dan ditunggu berbenah
  paling lama 60 detik, lalu layanan dimatikan - MySQL dengan rapi) -> kabar
  `pamit` -> antrean klien dikuras (maks 2 detik) -> ikon baki dihapus ->
  proses berakhir. Begitu gerbang ditutup, perintah baru (termasuk `halo`
  dari sambungan baru) dijawab `gagal` "Phoron sedang ditutup." dan butir
  menu baki diabaikan.
- Kode keluar phorond: 0 rapi, 2 pipe tidak bisa dibuat, 101 sesudah panik
  yang tidak tertangkap (tetap lewat jalur keluar rapi bila sempat).
- `mulai_ulang_admin`: daemon menanyakan layanan yang hidup ke Engine, lalu
  menjalankan phorond.exe yang sama lewat UAC (`runas`) dengan
  `--baki --tunggu-pid <pid lama> --nyalakan <a|b|..>` (plus `--akar`,
  `--pipe-uji`, `--pipe` bila dipakai; env tidak ikut ke proses yang
  dinaikkan haknya). Berhasil: jawab ok, lalu jalur keluar TANPA `pamit`;
  UI melihat sambungan putus biasa dan menyambung ulang. Daemon baru menunggu
  proses lama berakhir (maks 120 detik: `BATAS_TUTUP` Engine 60 detik plus
  waktu mematikan MySQL dengan rapi) sebelum mengambil mutex, lalu
  menyalakan lagi daftar itu sesudah pipenya siap.
- `phorond.exe --sinkron-hosts [<akar>]`: pembantu ber-Administrator (dulu
  `Phoron.exe --sinkron-hosts`; sejak 1.43 Phoron.exe tidak lagi menulis
  hosts sendiri, `DaftarHosts` menjalankan phorond). Menulis blok hosts semua situs lalu keluar
  dengan kode 0 (berhasil), 2 (tidak berhak), 3 (galat). Tanpa mutex, baki,
  maupun pipe.
- `Phoron.exe` (WPF) hanya hidup saat jendela terbuka. Saat mulai: sambung ke
  pipe; bila tidak ada daemon, jalankan `phorond.exe` dari folder yang sama dan
  tunggu pipe-nya (maks 10 detik). Bila `phorond.exe` sendiri tidak ada, UI
  menampilkan pesan pasang ulang lalu keluar: sejak 1.43 tidak ada lagi mode
  lama yang menjalankan layanan di dalam Phoron.exe. Menutup jendela = UI
  keluar; daemon tetap.
- Menu baki "Buka Phoron" menjalankan `Phoron.exe` (atau memajukan jendelanya).
- Autostart Windows menunjuk `phorond.exe --baki`.

## macOS

Protokol aplikasi (v2, framing JSON per baris, semua perintah dan kabar di
atas) TIDAK berubah. Yang berbeda hanya transport dan siklus hidup
(`phorond/src/soket_unix.rs`, `phorond/src/unix.rs`; rancangan di
`daemon/MAC.md`).

- Transport: Unix domain socket di `phoron_inti::protokol::alamat_daemon()`,
  bawaan `<akar>/tmp/phorond.sock` (akar bawaan `~/Phoron`). Env
  `PHORON_PIPE` atau `phorond --pipe <jalur>` mengganti jalur socket UTUH
  (bukan nama). Jalur harus < 104 byte (batas `sun_path`); karena itu akar
  sebaiknya pendek. Berbeda dengan Windows, socket lain TIDAK menjadikan
  daemon itu daemon uji; hanya `--pipe-uji <akhiran>`/`PHORON_NAMA_UJI` yang
  begitu (`<akar>/tmp/phorond<akhiran>.sock`).
- Keamanan: socket di-chmod 0600 tepat sesudah bind, dan setiap sambungan
  diperiksa `getpeereid`: hanya uid yang sama dengan daemon, atau root, yang
  dilayani; lainnya ditutup tanpa jawaban. Tanpa `umask` (berlaku untuk
  seluruh proses).
- Batas sama dengan Windows: `halo` wajib dalam 10 detik, satu tulisan yang
  tidak maju 5 detik (`SO_SNDTIMEO`) atau antrean kabar penuh = klien
  diputus, baris > 4 MiB ditolak. SIGPIPE diabaikan (runtime Rust +
  `SO_NOSIGPIPE`), jadi klien yang pergi tiba-tiba tidak mematikan daemon.
- Sisi klien: `UnixStream::connect(jalur)`. `ENOENT`/`ECONNREFUSED` = daemon
  tidak berjalan (UI lalu menjalankan `phorond --akar ~/Phoron` saudara di
  `Phoron.app/Contents/MacOS`, terlepas dengan `setsid`, dan menyambung
  ulang). Baca dan tulis boleh dari dua utas (`try_clone`); tidak ada
  padanan `PipeOptions.Asynchronous`.
- Instans tunggal: `flock(LOCK_EX|LOCK_NB)` pada berkas di samping socket
  (`phorond.sock` -> `phorond.lock`), berisi PID pemegang. Kunci diambil
  DULU, baru socket basi (sisa daemon yang mati paksa) dihapus lalu bind;
  daemon kedua tidak pernah menyentuh socket daemon yang hidup dan langsung
  keluar dengan kode 0. Kernel melepas kunci saat proses berakhir, juga bila
  mati paksa.
- Keluar rapi: perintah `keluar`, atau sinyal `SIGTERM` (launchd, `kill`,
  `kill -TERM $(cat <akar>/tmp/phorond.lock)`), `SIGINT` (Ctrl+C), dan
  `SIGHUP`. Semuanya menempuh jalur keluar tunggal yang sama dengan Windows:
  gerbang ditutup -> `sebelum_keluar` (`Engine::tutup`) -> grup proses
  layanan yang tersisa dimatikan (`process_job::tutup_job_daemon`; macOS
  tidak mematikan anak bersama induknya) -> kabar `pamit` -> antrean klien
  dikuras (maks 2 detik) -> berkas socket dihapus -> proses berakhir. Saat
  mulai, daemon mematikan sisa layanan daemon sebelumnya yang tercatat di
  `<akar>/tmp/proses/*.pid` (`process_job::bersihkan_sisa`). Bila daemon
  dijalankan sebagai LaunchAgent, setel `ExitTimeOut` lebih besar dari
  bawaan 20 detik: `Engine::tutup` bisa sampai 60+ detik.
- Tanpa baki: daemon macOS tidak punya GUI; menu bar milik `Phoron.app`.
  `--baki` diterima tapi tidak berpengaruh, dan menjalankan phorond kedua
  tidak membuka UI.
- Kode keluar sama: 0 rapi (juga daemon kedua), 2 kunci atau socket tidak
  bisa dibuat (pesan di stderr), 101 sesudah panik.
- `mulai_ulang_admin` selalu dijawab `gagal` (tidak ada daemon root di
  macOS; port 80/443 boleh di-bind pengguna biasa). `keadaan.admin` selalu
  false. Jawaban `perlu_admin` dari Engine diubah jadi `gagal` dengan pesan
  yang sama, KECUALI `daftarkan_hosts`: daemon menjalankan pembantu
  `phorond --sinkron-hosts <akar>` sebagai root lewat
  `osascript ... with administrator privileges` (dialog sandi macOS,
  `hosts::sinkron_lewat_admin`). Hasilnya daftar nama situs seperti di
  Windows; dialog dibatalkan = `gagal` "Sandi administrator tidak diberikan;
  berkas hosts tidak diubah."; kode pembantu lain = `gagal` "Pembantu hosts
  gagal (kode {0})."
- `phorond --sinkron-hosts [<akar>]` di macOS sama dengan Windows: menulis
  blok hosts (`/private/etc/hosts`, LF) lalu keluar dengan kode 0/2/3; tanpa
  kunci, sinyal, maupun socket. Tanpa root = kode 2.
- `--tunggu-pid <pid>` dan `--nyalakan <a|b|..>` tetap diterima (menunggu
  lewat `kill(pid, 0)`, zombie dianggap sudah berakhir), walau tidak ada
  `mulai_ulang_admin` yang memakainya.

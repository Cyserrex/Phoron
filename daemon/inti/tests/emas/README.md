# Berkas emas uji setara

Keluaran Core C# (`src/Phoron.Core`) yang dibekukan sebagai acuan uji setara
Core Rust. Uji `daemon/inti/tests/setara*.rs` membandingkan keluaran Rust
dengan berkas di sini, byte demi byte, tanpa menjalankan C#, juga di CI.
Dengan begitu Core C# dan uji-ujinya boleh dihapus tanpa kehilangan acuan.

- Dibuat: 2026-11-30, dari Phoron 1.42.6 (commit `7eb187f`), oleh
  `buat_emas.ps1` di folder ini.
- Asalnya: `Phoron.Tests.exe setara` / `setara-modul <nama>`
  (`src/Phoron.Tests/UjiSetara*.cs`), dijalankan pada folder sementara.

## Isi

| Folder | Uji Rust | Isi |
|---|---|---|
| `setara/` | `setara.rs` | profil dan `phoron.ini` (dimuat lalu disimpan ulang), daftar situs, `apps.ini`, `package.json`, hasil pindai bin atas kerangka |
| `config/` | `setara_config.rs` | 10 kasus ConfigWriter: `httpd.conf`, `mod_php.conf`, vhost, `ssl.conf`, `php.ini`, `my.ini`, `nginx.conf`, dashboard, peringatan |
| `hosts/` | `setara_hosts.rs` | 18 kasus sinkron berkas hosts (ANSI, BOM, penanda rusak, read-only, pulihkan), batasan nama CA, HSTS, CA dan sertifikat buatan C# |
| `proses/` | `setara_proses.rs` | log berputar (4 skenario), pengenalan port/URL dari keluaran Next.js/Vite/Astro, kerangka yang butuh argumen port |
| `kerangka/` | `setara.rs`, `setara_config.rs` | potret folder bin sungguhan (lihat di bawah) |

Tiap bagian: `masuk/` = bahan masukan, `csharp/` = keluaran C#, berkas `*.txt`
di akarnya = daftar kasus dan hasil per kasus.

## Penanda

Jalur sandbox tempat C# berjalan diganti penanda. Uji Rust mewujudkan emas
di folder kerjanya sendiri (`target/tmp/emas-<bagian>`) dengan penanda diganti
jalur folder itu, lalu menjalankan langkah yang sama di jalur yang sama
seperti C# dulu (`tests/bantu/mod.rs`).

| Penanda | Arti |
|---|---|
| `{AKAR}` | jalur folder kerja, garis miring terbalik |
| `{AKAR/}` | idem, garis miring biasa (`httpd.conf`, `php.ini`) |
| `{AKAR_GANDA}` | idem, garis miring terbalik ganda (`dashboard/index.php`) |
| `{AKAR_TANDA}` | `BinScanner.TandaAsal` dari jalur itu (kunci paket kembar, folder data MySQL); juga di nama berkas |
| `{VERSI}` | nomor versi Phoron (dashboard), supaya emas tidak usang tiap versi naik |

Lainnya:

- `_folder_kosong.txt` mencatat folder kosong yang termasuk bahan (git tidak
  menyimpan folder kosong).
- `<nama>.rle` = berkas besar yang disimpan ringkas (log 2 MB berisi huruf
  berulang). Baris pertama `rle1 <panjang>`, lalu `u <jumlah> <hh>` (byte hh
  diulang) atau `h <hex>` (byte apa adanya).
- `.gitattributes` mematikan konversi akhir baris: CRLF dan LF di sini
  memang bagian dari yang diuji.

## Kerangka folder bin

Pindai bin dan ConfigWriter dulu memakai Apache/PHP/MySQL/Nginx sungguhan
milik mesin pengembang (`C:\Phoron\bin`, Laragon, XAMPP), yang tidak ada di CI
dan berubah sewaktu-waktu. Penggantinya `kerangka/`, potret folder itu pada
2026-11-30:

- `akar.txt`: akar bin (sebagai tanda asal: `C-Phoron-bin`, `C-laragon-bin`,
  `C-xampp`, `D-xampp`), diwujudkan di `<kerja>\nyata\<tanda>`.
- `daftar.txt`: `D` folder (sampai kedalaman pemindai), `F` berkas kosong
  (nama berkas paket: `ext\php_*.dll`, `modules\mod_*.so`, `bin\*.exe`, ...),
  `T <jalur> <id>` berkas teks yang isinya di `isi/<id>` (`php.ini*` dan
  `conf\` Apache/Nginx; kunci dan sertifikat hanya namanya), `P <jalur>
  <mesin>` exe utama sebagai header PE minimal (arsitektur terbaca, tidak bisa
  dijalankan).
- `paket-asli.txt`: hasil pindai C# atas folder SUNGGUHAN. Bahan uji config
  memakai versi dari sini, karena versi paket XAMPP dibaca dari exe-nya.

Kerangka sudah diperiksa: ConfigWriter C# atas kerangka menghasilkan berkas
yang sama dengan ConfigWriter C# atas folder sungguhan (setelah jalur
disamakan).

## Yang dikeluarkan dari pembandingan

- **`httpd -t` / `nginx -t` atas konfigurasi buatan Rust** (dulu di
  `setara_config.rs`): butuh Apache/Nginx sungguhan. Tetap diuji di
  `daemon/inti/src/config/uji_nyata.rs` (melewati diri bila paket tidak ada).
- **Versi paket XAMPP dari pindai bin** (`setara/paket.txt`): versi itu dibaca
  dengan menjalankan `php.exe -v` dkk.; exe kerangka tidak bisa dijalankan,
  jadi C# dan Rust sama-sama melaporkan versi kosong. Pengenalan nama folder,
  toolset, arsitektur (header PE), TS/NTS, kembar, dan urutan tetap diuji.
- **Isi sandi DPAPI** (`setara/masuk/setelan-a/phoron.ini`): tersandi untuk
  akun Windows pembuatnya. Di akun lain Rust tidak bisa membukanya, jadi uji
  hanya menuntut berkasnya keluar utuh; nilai sandinya diperiksa hanya bila
  bisa dibuka.
- **Kunci privat sertifikat** (`hosts/`): tidak dibekukan. Yang dibekukan CA
  dan sertifikat publik buatan C# (berlaku sampai 2036-11-27) dan berkas
  `tmp/*.cnf`. Rust membaca batasan nama CA C# tanpa openssl (jalan di CI);
  membuat sertifikat sendiri dan membandingkan ekstensinya butuh `openssl.exe`
  dari paket Apache terpasang, dan dilewati bila tidak ada (CI).
- **Jalur Apache mesin ini** (`hosts/masuk/apache.txt`): dibuang; Rust mencari
  sendiri Apache yang membawa openssl.exe.

## Membuat ulang

Hanya selama `src/Phoron.Core` dan `src/Phoron.Tests` masih ada (butuh
.NET SDK, tidak butuh cargo):

```
powershell -ExecutionPolicy Bypass -File daemon\inti\tests\emas\buat_emas.ps1
powershell -ExecutionPolicy Bypass -File daemon\inti\tests\emas\buat_emas.ps1 -Bagian config,hosts
powershell -ExecutionPolicy Bypass -File daemon\inti\tests\emas\buat_emas.ps1 -KerangkaBaru
```

`daemon\uji_setara.ps1` dan `daemon\uji_setara_modul.ps1 <nama>` memanggil
skrip yang sama untuk satu bagian, lalu menjalankan uji Rust-nya bila cargo
ada. `-KerangkaBaru` memotret ulang folder bin mesin ini (hanya dibaca) dan
ikut membuat ulang `setara/` dan `config/`. Skrip menolak menyimpan bila jalur
sandbox atau nama pengguna lolos ke berkas emas.

Hasilnya deterministik kecuali blob DPAPI di `setara/*/setelan-a/` dan
sertifikat di `hosts/csharp/ssl-akar/` (kunci acak tiap pembuatan). Periksa
`git diff` sebelum commit: perbedaan lain berarti perilaku C# berubah.

Sesudah Core C# dihapus, emas ini tidak bisa dibuat ulang lagi. Perubahan
perilaku Rust yang disengaja harus disertai penyuntingan berkas emas yang
bersangkutan secara manual, dengan alasan di pesan commit.

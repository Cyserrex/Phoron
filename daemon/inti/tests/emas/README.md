# Berkas emas uji setara

Keluaran Core C# (`src/Phoron.Core`) yang dibekukan sebagai acuan uji setara
Core Rust. Uji `daemon/inti/tests/setara*.rs` membandingkan keluaran Rust
dengan berkas di sini, byte demi byte, tanpa menjalankan C#, juga di CI.
Core C# dalam-proses dan uji setara C#-nya sudah dihapus (Phoron 1.43), jadi
berkas di sini kini **BEKU**: tidak ada lagi yang bisa membuatnya ulang. Lihat
"Memperbarui emas" di bawah sebelum mengubah apa pun.

- Dibuat: 2026-11-30, dari Phoron 1.42.6 (commit `7eb187f`), oleh
  `buat_emas.ps1` di folder ini.
- Asalnya: `Phoron.Tests.exe setara` / `setara-modul <nama>`
  (`src/Phoron.Tests/UjiSetara*.cs`), dijalankan pada folder sementara. Kode
  itu masih bisa dibaca di riwayat git sebelum penghapusan Core C#.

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

## Membuat ulang: tidak bisa lagi

Emas dibuat oleh `buat_emas.ps1`, yang menjalankan mode `setara` /
`setara-modul` milik `Phoron.Tests.exe` di atas Core C#. Keduanya sudah
dihapus, jadi skrip itu (dan `daemon\uji_setara.ps1`,
`daemon\uji_setara_modul.ps1` yang dulu memanggilnya) kini langsung menolak
dengan penjelasan. Isi `buat_emas.ps1` sengaja disimpan sebagai catatan cara
emas dibuat: pasangan penanda (`Pasangan-Penanda`), format `.rle`, dan cara
kerangka dipotret (`Pasang-Kerangka`) dirujuk dari `tests/bantu/mod.rs`.

Jangan mencoba membangkitkan emas dari keluaran Rust: uji setara jadi
membandingkan Rust dengan dirinya sendiri dan tidak lagi menjaga apa pun.

## Memperbarui emas

Emas hanya boleh berubah karena **perubahan perilaku Rust yang disengaja**
(mis. baris baru di `httpd.conf`, format peringatan baru). Caranya:

1. Ubah kode Rust, jalankan uji setara yang bersangkutan
   (`cargo test --test setara_config`, dst.). Pesan gagalnya menyebut kasus
   dan berkas yang berbeda.
2. Sunting berkas emas yang bersangkutan **dengan tangan**, hanya bagian yang
   memang harus berubah. Jalur ditulis dengan penanda (`{AKAR}`, `{AKAR/}`,
   ...), bukan jalur mesinmu. Pertahankan akhir baris dan pengodean berkas
   (CRLF/LF, BOM, ANSI): `.gitattributes` di sini mematikan konversi justru
   karena itu bagian dari yang diuji. Berkas `.rle` diubah lewat format
   `rle1` di atas.
3. Ulangi uji sampai lulus, lalu tinjau `git diff -- daemon/inti/tests/emas`
   baris demi baris: tiap perbedaan harus bisa dijelaskan oleh perubahan di
   langkah 1. Perbedaan yang tidak terduga berarti regresi, bukan emas usang.
4. Tulis alasannya di pesan commit, dan bila menyangkut berkas milik pengguna
   (`phoron.ini`, `profiles\*.ini`, `apps.ini`), pastikan berkas lama tetap
   terbaca.

Kasus baru (profil, situs, paket) sebaiknya diuji di uji Rust biasa, bukan
dengan menambah emas: emas adalah bukti kesetaraan dengan C#, dan kasus yang
tidak pernah dijalankan C# tidak membuktikan apa-apa.

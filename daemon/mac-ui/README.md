# Phoron UI untuk macOS (`phoron_mac`)

Aplikasi menu bar + jendela Phoron untuk macOS, dalam Rust + Slint 1.19
(gaya `cupertino`). Biner `Phoron` ini masuk ke `Phoron.app/Contents/MacOS`
berdampingan dengan daemon `phorond`. Rancangan dan keputusan porting:
[`../MAC.md`](../MAC.md); perakitan bundel: [`../mac/README.md`](../mac/README.md).

Workspace sendiri (seperti `prototipe-ui`): `cargo test` di `daemon/` tidak
ikut mengompilasi Slint.

## Menjalankan

```sh
Phoron            # menu bar + jendela utama
Phoron --baki     # menu bar saja (dipakai LaunchAgent "Buka Phoron saat login")
```

Saat mulai, UI menyambung ke socket daemon
(`phoron_inti::protokol::alamat_daemon`: env `PHORON_PIPE` atau
`<akar>/tmp/phorond.sock`). Bila belum ada daemon, UI menjalankan `phorond`
dari folder exe yang sama (cadangan: PATH) dengan `--akar <akar>`, terlepas
dari UI (`setsid`), lalu menunggu socketnya sampai 10 detik. Akar = env
`PHORON_HOME`, bawaan `~/Phoron`.

Hanya satu UI per akar (`flock` pada `<akar>/tmp/phoron-ui.lock`). Salinan
kedua tanpa `--baki` meminta salinan pertama menampilkan jendelanya lalu
keluar.

## Isi

| Berkas | Isi |
|---|---|
| `src/aplikasi.rs` | Keadaan, muat data, aksi, gambar ulang jendela dan menu bar |
| `src/klien.rs` | Klien socket (protokol v2 JSON per baris) + melahirkan `phorond` |
| `src/baki.rs` | Menu bar (`tray-icon`): ikon bertitik status dan menunya |
| `src/login.rs` | LaunchAgent `~/Library/LaunchAgents/id.cyserrex.phoron.plist` |
| `src/sistem.rs` | `open` (browser, Finder, Terminal), pilih folder, prefix Homebrew, instans tunggal |
| `ui/app.slint` | Jendela utama (Beranda, Situs, Node / TS, Basis data, Profil, Versi, Log) dan Pengaturan |

Pembagian kerja sama dengan UI WPF: profil, apps.ini, phoron.ini, situs, dan
log dibaca langsung lewat `phoron_inti`; semua aksi lewat perintah protokol.
phoron.ini hanya ditulis daemon (`ubah_setelan`); profil dan apps.ini ditulis
UI lalu `muat_ulang`.

Pintasan: `Cmd+O` Buka Phoron dan `Cmd+,` Pengaturan (di menu bar);
`Cmd+Q` Keluar Phoron (mengirim `keluar` ke daemon, lalu UI keluar);
`Cmd+W` tutup jendela; `Cmd+1`..`Cmd+7` pindah halaman.

## Memeriksa dan membangun

Dari Windows hanya bisa diperiksa tipenya:

```
powershell -File tmp\mac\cek.ps1 ui
```

Di Mac:

```sh
cd daemon/mac-ui
cargo build --release --bin Phoron
```

## Catatan macOS

- Menu aplikasi bawaan Slint dimatikan (backend winit dipasang sendiri):
  Cmd+Q-nya memanggil `terminate:` yang melewati "keluar ke daemon".
  Karena itu tidak ada menu Edit native; salin/tempel di kolom teks
  ditangani Slint sendiri.
- `SLINT_NO_MUDA=1` dipasang saat mulai: menu konteks Slint digambar Slint,
  sehingga kanal `MenuEvent` milik menu bar tidak direbut Slint.
- Ikon menu bar bukan "template" (titik status berwarna); warna hurufnya
  mengikuti tampilan gelap/terang sistem (`defaults read -g
  AppleInterfaceStyle`, diperiksa tiap 20 detik).
- Dialog "Tambah folder..." memakai `osascript` (`choose folder`), jadi
  muncul sebagai dialog proses lain.
- Membuka ulang `Phoron.app` dari Finder saat sudah berjalan tidak
  memunculkan jendela (event "reopen" AppKit tidak diteruskan winit); pakai
  menu bar > Buka Phoron.

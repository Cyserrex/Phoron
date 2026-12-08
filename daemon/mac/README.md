# Phoron untuk macOS

Rancangan dan keputusan porting: [`daemon/MAC.md`](../MAC.md). Folder ini
berisi perakitan bundel dan uji asap yang dipakai
[`.github/workflows/macos.yml`](../../.github/workflows/macos.yml).

| Berkas | Guna |
|---|---|
| `bundel.sh` | Rakit `Phoron.app` (ikon, Info.plist, tanda tangan ad-hoc) lalu `Phoron-<versi>-mac.dmg` |
| `Info.plist` | Templat; `__VERSI__` diganti `VERSI` dari `daemon/inti/src/lib.rs` |
| `uji_asap.sh` | Jalankan `phorond` sungguhan dengan httpd + php Homebrew, periksa web menjawab dan tidak ada proses tersisa |
| `asap_klien.py` | Klien protokol v2 (socket Unix, JSON per baris) untuk `uji_asap.sh` |

## Prasyarat

- macOS 11 atau lebih baru (Apple Silicon atau Intel).
- [Homebrew](https://brew.sh), lalu paket yang dikelola Phoron:

  ```sh
  brew install httpd php mysql
  ```

  Phoron memakai paket Homebrew apa adanya (`$(brew --prefix)/opt/<formula>`)
  dan menjalankannya sendiri dengan konfigurasi di akar Phoron. Jangan
  nyalakan `brew services start httpd/php/mysql` bersamaan: port-nya
  bertabrakan.
- Untuk membangun: Rust lewat [rustup](https://rustup.rs) dan Xcode Command
  Line Tools (`xcode-select --install`).

## Memasang

1. Unduh `Phoron-<versi>-mac.dmg` dari halaman rilis GitHub (atau artifact
   `Phoron-mac` dari alur kerja macOS).
2. Buka dmg, seret **Phoron** ke **Applications**.
3. Phoron belum dinotarisasi Apple, jadi Gatekeeper menolak pembukaan
   pertama dengan klik ganda. Cukup sekali; selanjutnya Phoron terbuka
   seperti aplikasi biasa. Caranya tergantung versi macOS:
   - **macOS 15 (Sequoia) ke atas:** klik ganda **Phoron** sekali (dialognya
     hanya menawarkan **Done** / **Move to Trash**; pilih **Done**), lalu
     buka **System Settings > Privacy & Security**, gulir ke bagian
     Security, klik **Open Anyway** di baris Phoron, masukkan sandi, lalu
     **Open**. Klik kanan > Open tidak lagi melewati Gatekeeper di versi ini.
   - **macOS 14 ke bawah:** di Finder, klik kanan (Control-klik) **Phoron**
     > **Open**, lalu **Open** sekali lagi di dialognya.
   - Semua versi: hapus tanda karantina lewat Terminal:

     ```sh
     xattr -dr com.apple.quarantine /Applications/Phoron.app
     ```

Phoron hidup di menu bar (tanpa ikon Dock). Data, konfigurasi, dan log
disimpan di `~/Phoron` (bisa diganti dengan env `PHORON_HOME`).

## Membangun lokal

Dari akar repo, di Mac:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
export MACOSX_DEPLOYMENT_TARGET=11.0

# daemon (workspace daemon/)
(cd daemon && for t in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --release --target "$t" -p phorond; done)

# UI (workspace sendiri di daemon/mac-ui)
(cd daemon/mac-ui && for t in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --release --target "$t" -p phoron_mac --bin Phoron; done)

# biner universal
mkdir -p daemon/target/universal daemon/mac-ui/target/universal
lipo -create -output daemon/target/universal/phorond \
  daemon/target/{aarch64,x86_64}-apple-darwin/release/phorond
lipo -create -output daemon/mac-ui/target/universal/Phoron \
  daemon/mac-ui/target/{aarch64,x86_64}-apple-darwin/release/Phoron

# Phoron.app + dmg di dist-mac/
bash daemon/mac/bundel.sh
```

Untuk mencoba cepat di satu arsitektur saja, lewati `lipo` dan berikan jalur
binernya langsung:

```sh
(cd daemon && cargo build --release -p phorond)
(cd daemon/mac-ui && cargo build --release --bin Phoron)
bash daemon/mac/bundel.sh "" daemon/target/release/phorond \
  daemon/mac-ui/target/release/Phoron dist-mac
```

Argumen `bundel.sh`: `[<versi>] [<phorond>] [<Phoron>] [<folder-keluaran>]`;
versi kosong = `VERSI` dari `daemon/inti/src/lib.rs`.

## Uji

```sh
(cd daemon && cargo test --workspace)

# uji asap: butuh brew install httpd php; tanpa hak admin, port 18080
bash daemon/mac/uji_asap.sh daemon/target/release/phorond
```

Uji asap gagal sejak awal bila `httpd` atau `php-cgi` lain sedang berjalan
(misalnya lewat `brew services`): pemeriksaan "tidak ada proses tersisa" di
akhir tidak bermakna dalam keadaan itu.

Dari mesin Windows, kode macOS hanya bisa diperiksa tipenya:

```
cargo check --target aarch64-apple-darwin --workspace --tests
```

## Versi

Versi macOS terpisah dari Windows: naikkan `version` di `daemon/mac-ui/Cargo.toml`, push ke `main`, dan CI menerbitkan rilis `mac-v<versi>` (pre-release) berisi `Phoron-<versi>-mac.dmg`. Lihat `daemon/MAC.md`.

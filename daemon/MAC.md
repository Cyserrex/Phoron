# Phoron untuk macOS: rancangan porting

Dokumen ini adalah kontrak bersama porting daemon Rust (dan UI baru) ke
macOS. Versi Windows TIDAK BOLEH berubah perilaku: semua perubahan di crate
`inti` dan `phorond` bersifat tambahan di belakang `#[cfg(...)]`, dan uji
Windows (termasuk berkas emas `inti/tests/emas`) tetap jadi hakim.

## Prinsip

1. **Satu basis kode.** `inti` dan `phorond` dikompilasi untuk Windows dan
   macOS. Kode khusus OS dipisah dengan `#[cfg(windows)]` / `#[cfg(unix)]`
   (`unix` dipakai untuk macOS; Linux tidak ditargetkan, tapi jangan sengaja
   merusaknya). Untuk blok besar, pisahkan ke berkas saudara:
   `process_job.rs` + `process_job/unix.rs` dst. API publik dijaga identik
   supaya pemanggil tidak berubah.
2. **Windows tidak berubah.** Jalur kode Windows dibiarkan apa adanya.
   Mengubah fungsi bersama hanya boleh bila hasilnya di Windows sama persis
   (contoh: `paths::sub(r"etc\apache2")` dipecah per `\` lalu di-`join` - di
   Windows hasilnya identik).
3. **Uji khusus Windows** diberi `#[cfg(windows)]` (fungsi) atau
   `#![cfg(windows)]` (berkas: `tests/setara*.rs`, `phorond/tests/daemon.rs`).
   Uji yang setara untuk macOS ditulis baru bila perilakunya penting.
4. **Dependensi:** `windows-sys` pindah ke
   `[target.'cfg(windows)'.dependencies]`. Untuk unix boleh: `libc`,
   `security-framework` (Keychain), `sha1`, `sha2`, `rsa` (otentikasi MySQL
   8 di `mysql_klien`), `tray-icon`/`muda` (hanya UI). Jangan tambah yang lain
   tanpa alasan kuat.

## Keputusan

| Hal | Windows | macOS |
|---|---|---|
| Akar data | folder instalasi (`C:\Phoron`) | `$PHORON_HOME`, bawaan `~/Phoron` (tanpa spasi, jalur pendek) |
| Paket | `bin\` (gaya Laragon) | Homebrew: `$(brew --prefix)/opt/<formula>` -> `Cellar/<formula>/<versi>`; prefix `/opt/homebrew` (Apple Silicon) atau `/usr/local` (Intel) |
| Nama exe | `httpd.exe` dst. | tanpa akhiran; `httpd`, `php-cgi` (bin/), `nginx`, `mysqld`, `node` |
| PHP ke web server | kolam php-cgi FastCGI port 912x | SAMA: `php-cgi -b 127.0.0.1:<port>` dengan `PHP_FCGI_CHILDREN`; `PHP_INI_SCAN_DIR=""` supaya conf.d Homebrew tidak ikut |
| Apache | `httpd.exe` | `httpd -D FOREGROUND -f <etc/apache2/httpd.conf>`; conf pristine dari `$(brew --prefix)/etc/httpd/original/httpd.conf` (cadangan: `.../etc/httpd/httpd.conf`); modul di `<cellar>/lib/httpd/modules` |
| Nginx | `nginx.exe` | `nginx -g "daemon off;"` |
| MySQL | `mysqld --console`, stop lewat event/`mysql_klien` | `mysqld --defaults-file=<my.cnf>` (argumen PERTAMA), socket & pid-file di akar Phoron (jalur socket < 104 byte), stop = `SIGTERM` ke pid yang sudah dipastikan mysqld/mariadbd |
| Pohon proses | Job Object | `Command::process_group(0)`, `killpg` (TERM lalu KILL), pidfile `tmp/proses/*.pid` untuk membersihkan sisa saat daemon mulai |
| Perintah satu string (`shell::run`) | `raw_arg` | dipecah dengan pemecah kata-shell kecil (kutip `"`/`'`), lalu `args` |
| Daftar port | `GetExtendedTcpTable` | libproc (`proc_listallpids`, `proc_pidfdinfo`) via `libc`; cadangan `TcpListener::bind` |
| Transport UI-daemon | `\\.\pipe\phoron` | Unix domain socket `<akar>/tmp/phorond.sock` (izin 0600), atau jalur penuh dari env `PHORON_PIPE`; `getpeereid` menolak uid lain. Framing JSON per baris & protokol v2 TIDAK berubah. Fungsi bersama: `phoron_inti::protokol::alamat_daemon()` |
| Instans tunggal | mutex bernama | `flock` pada `<akar>/tmp/phorond.lock`, ambil DULU baru hapus socket basi |
| Sinyal keluar | event | perintah `keluar` lewat socket, dan `SIGTERM`/`SIGINT` -> keluar rapi |
| Baki | di daemon (`baki.rs`) | TIDAK di daemon. Menu bar milik UI (`Phoron.app`, `tray-icon`). Daemon macOS tanpa GUI |
| Admin/UAC | `MulaiUlangAdmin`, `--sinkron-hosts` naik hak | Tidak ada daemon root. `MulaiUlangAdmin` -> `Galat::Gagal` dengan pesan jelas. Hosts: `osascript -e 'do shell script "<phorond> --sinkron-hosts <akar>" with administrator privileges'`, kode keluar `KELUAR_*` dipakai apa adanya, lalu `dscacheutil -flushcache; killall -HUP mDNSResponder` |
| Berkas hosts | `%SystemRoot%\System32\drivers\etc\hosts`, CRLF | `/etc/hosts` (tulis ke `/private/etc/hosts`), LF, pertahankan root:wheel 0644 |
| Sertifikat | openssl dari paket Apache, CryptoAPI untuk percaya | openssl dari `$(brew --prefix)/opt/openssl@3/bin/openssl`, lalu PATH, lalu `/usr/bin/openssl`. Percaya: `security add-trusted-cert -r trustRoot -k ~/Library/Keychains/login.keychain-db <ca>` (dialog sandi pengguna, tanpa root). Cek: `security verify-cert` |
| Rahasia (sandi DB) | DPAPI | Keychain (layanan `Phoron`, akun `db`); uji pakai backend memori |
| HSTS | WinHttp | `/usr/bin/curl -sSIk --noproxy '*' --max-time 4` |
| Waktu lokal | `GetLocalTime` | `libc::localtime_r` |
| Akhir baris berkas tulis | CRLF | LF (berkas konfigurasi unix); logika "hanya tulis bila berubah" tetap |
| Autostart | HKCU Run | LaunchAgent `~/Library/LaunchAgents/id.cyserrex.phoron.plist` menjalankan `Phoron.app/Contents/MacOS/Phoron --baki` (ditulis UI) |
| Terminal / editor | `cmd` | `open -a Terminal <folder>` |
| HeidiSQL | dibundel | tidak ada; kunci setelan dibiarkan, diabaikan |
| Oracle oci8 | `oci.dll` di PATH | `libclntsh.dylib` lewat `DYLD_LIBRARY_PATH`; boleh minimal (deteksi saja) |

## Susunan aplikasi macOS

```
Phoron.app/
  Contents/Info.plist        LSUIElement=1 (tanpa ikon Dock), id.cyserrex.phoron
  Contents/MacOS/Phoron      UI Slint + menu bar (crate daemon/mac-ui)
  Contents/MacOS/phorond     daemon tanpa GUI
  Contents/Resources/phoron.icns
```

- UI mulai -> coba sambung ke socket; gagal -> lahirkan `phorond` saudara
  (`--akar ~/Phoron`), terlepas (`setsid`), lalu sambung ulang.
- "Keluar Phoron" di menu bar = kirim `keluar` ke daemon, lalu UI keluar.
- Biner universal (arm64 + x86_64) dirakit di runner macOS CI dengan `lipo`,
  ditandatangani ad-hoc (`codesign -s -`), dibungkus `.dmg` (`hdiutil`).
- Tidak dinotarisasi: penerima membuka lewat klik kanan > Open (macOS 14 ke
  bawah), atau buka sekali lalu System Settings > Privacy & Security > Open
  Anyway (macOS 15+, klik kanan > Open tidak lagi berlaku), atau
  `xattr -dr com.apple.quarantine /Applications/Phoron.app`.

## UI macOS (`daemon/mac-ui`)

Crate terpisah (workspace sendiri, seperti `prototipe-ui`), Slint gaya
`cupertino`, membaca berkas lewat `phoron_inti` dan bertindak lewat protokol.
Rancangan tampilan: mockup "Phoron untuk macOS" (menu bar, jendela bersidebar
Beranda/Situs/Node/Basis data/Profil/Versi/Log, Pengaturan `Cmd+,`). Teks UI
Bahasa Indonesia.

## Memeriksa dari Windows

```
cargo check --target aarch64-apple-darwin -p phoron_inti --tests
```

berjalan di mesin Windows (target `aarch64-apple-darwin` dan
`x86_64-apple-darwin` sudah dipasang lewat rustup). Ini hanya memeriksa tipe;
penautan dan uji macOS sungguhan berjalan di CI (`.github/workflows/macos.yml`).

## Versi dan rilis macOS

Phoron untuk macOS punya **nomor versi sendiri**, terpisah dari Windows:

| | Windows | macOS |
|---|---|---|
| Sumber versi | `set_version.bat` (enam berkas, `VERSI` di `inti/src/lib.rs`) | `version` di `daemon/mac-ui/Cargo.toml` |
| Tag rilis | `v<versi>` (dibuat `build.yml`) | `mac-v<versi>` (dibuat `macos.yml`) |
| Status rilis | latest | pre-release, BUKAN latest |

- Rilis macOS terbit saat `version` di `mac-ui/Cargo.toml` naik dan uji,
  bangun, serta uji asap lulus. Push tanpa naik versi hanya menguji.
- `phoron_inti::VERSI` tetap dipakai protokol (halo UI-daemon); keduanya
  dibundel bersama di `Phoron.app`, jadi selalu sepadan.
- Pemeriksa pembaruan Phoron Windows (`Updater.UraiAtom`) melewati entri
  `mac-v...` di umpan rilis; versi Windows lama yang belum punya aturan itu
  jatuh ke `/releases/latest`, yang tetap rilis Windows karena rilis macOS
  tidak pernah ditandai latest.
# USANG sejak Phoron 1.43 - skrip ini hanya menolak dan menjelaskan.
#
# Dulu skrip ini membuat ulang berkas emas uji setara satu fitur (config,
# hosts, proses) dari Core C# (src\Phoron.Tests\UjiSetara<Nama>.cs), lalu
# menjalankan uji Rust-nya (daemon\inti\tests\setara_<nama>.rs). Core C#
# dalam-proses dan mode `setara-modul` Phoron.Tests sudah dihapus, jadi emas
# di daemon\inti\tests\emas BEKU dan tidak bisa dibuat ulang.
#
# Berkas ini sengaja tidak dihapus: kebiasaan lama dan dokumen versi
# sebelumnya menunjuk ke sini, dan penolakan yang menjelaskan lebih berguna
# daripada "berkas tidak ditemukan". Argumennya (nama fitur, -KerangkaBaru) diabaikan;
# tanpa blok param supaya pemanggilan lama tidak tertahan di prompt
# parameter wajib sebelum pesan ini sempat tampil.
#
# Pengganti:
#   cd daemon; cargo test --test setara_config   (atau setara_hosts, setara_proses)
# Mengubah emas dengan sengaja: daemon\inti\tests\emas\README.md,
# bagian "Memperbarui emas".
Write-Host @"
uji_setara_modul.ps1 sudah usang: Core C# yang dulu membuat berkas emas sudah
dihapus (Phoron 1.43), jadi emas di daemon\inti\tests\emas tidak bisa dibuat
ulang lagi.

- Menjalankan uji setara satu fitur: cd daemon; cargo test --test setara_<nama>
  (setara_config, setara_hosts, setara_proses; juga di CI).
- Perilaku Rust sengaja diubah: sunting berkas emas dengan tangan dan tinjau
  diff-nya - lihat daemon\inti\tests\emas\README.md, "Memperbarui emas".
"@
exit 1

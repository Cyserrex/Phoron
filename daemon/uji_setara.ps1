# USANG sejak Phoron 1.43 - skrip ini hanya menolak dan menjelaskan.
#
# Dulu skrip ini membuat ulang berkas emas bagian "setara" (profil, setelan,
# pindai bin, situs, apps.ini) dari Core C#, lalu menjalankan uji Rust-nya.
# Core C# dalam-proses dan mode `setara` Phoron.Tests sudah dihapus, jadi emas
# di daemon\inti\tests\emas BEKU dan tidak bisa dibuat ulang.
#
# Berkas ini sengaja tidak dihapus: kebiasaan lama dan dokumen versi
# sebelumnya menunjuk ke sini, dan penolakan yang menjelaskan lebih berguna
# daripada "berkas tidak ditemukan".
#
# Pengganti:
#   cd daemon; cargo test --test setara      (juga jalan di CI)
# Mengubah emas dengan sengaja: daemon\inti\tests\emas\README.md,
# bagian "Memperbarui emas".
Write-Host @"
uji_setara.ps1 sudah usang: Core C# yang dulu membuat berkas emas sudah
dihapus (Phoron 1.43), jadi emas di daemon\inti\tests\emas tidak bisa dibuat
ulang lagi.

- Menjalankan uji setara: cd daemon; cargo test --test setara (juga di CI).
- Perilaku Rust sengaja diubah: sunting berkas emas dengan tangan dan tinjau
  diff-nya - lihat daemon\inti\tests\emas\README.md, "Memperbarui emas".
"@
exit 1

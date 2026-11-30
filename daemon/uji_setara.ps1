# Membuat ulang berkas emas uji setara bagian "setara" (profil, setelan,
# pindai bin, situs, apps.ini) dari Core C#, lalu - bila cargo ada - menjalankan
# uji Rust-nya.
#
# Sejak emas dibekukan (lihat daemon\inti\tests\emas\README.md) uji Rust
# daemon\inti\tests\setara.rs TIDAK lagi butuh skrip ini: ia membandingkan
# Core Rust dengan berkas emas di repo, juga di CI. Skrip ini hanya untuk
# memperbarui emas selama src\Phoron.Core dan src\Phoron.Tests masih ada;
# sesudah keduanya dihapus, skrip ini usang.
#
# Pakai:  powershell -ExecutionPolicy Bypass -File daemon\uji_setara.ps1
param([switch]$KerangkaBaru)
$ErrorActionPreference = 'Stop'
$buat = Join-Path $PSScriptRoot 'inti\tests\emas\buat_emas.ps1'
& $buat -Bagian setara -KerangkaBaru:$KerangkaBaru
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "cargo tidak ada - emas diperbarui, uji Rust tidak dijalankan."
    exit 0
}
Push-Location $PSScriptRoot
try { cargo test --test setara '--' --nocapture; $kode = $LASTEXITCODE }
finally { Pop-Location }
exit $kode

# Membuat ulang berkas emas uji setara satu fitur dari Core C#, lalu - bila
# cargo ada - menjalankan uji Rust-nya.
#
#   C#   : src\Phoron.Tests\UjiSetara<Nama>.cs, kelas UjiSetara_<nama>
#   emas : daemon\inti\tests\emas\<nama>\
#   Rust : daemon\inti\tests\setara_<nama>.rs
#
# Sejak emas dibekukan (lihat daemon\inti\tests\emas\README.md) uji Rust
# TIDAK lagi butuh skrip ini: ia membandingkan Core Rust dengan berkas emas di
# repo, juga di CI. Skrip ini hanya untuk memperbarui emas selama
# src\Phoron.Core dan src\Phoron.Tests masih ada; sesudah keduanya dihapus,
# skrip ini usang.
#
# Pakai:  powershell -ExecutionPolicy Bypass -File daemon\uji_setara_modul.ps1 config
param(
    [Parameter(Mandatory = $true)][ValidateSet('config', 'hosts', 'proses')][string]$Nama,
    [switch]$KerangkaBaru
)
$ErrorActionPreference = 'Stop'
$buat = Join-Path $PSScriptRoot 'inti\tests\emas\buat_emas.ps1'
& $buat -Bagian $Nama -KerangkaBaru:$KerangkaBaru
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "cargo tidak ada - emas diperbarui, uji Rust tidak dijalankan."
    exit 0
}
Push-Location $PSScriptRoot
try { cargo test --test "setara_$Nama" '--' --nocapture; $kode = $LASTEXITCODE }
finally { Pop-Location }
exit $kode

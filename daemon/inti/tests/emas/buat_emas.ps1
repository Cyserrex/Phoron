# Membuat ulang berkas emas uji setara (daemon\inti\tests\emas) dari Core C#.
#
# USANG sejak Phoron 1.43: Core C# dalam-proses dan mode `setara` /
# `setara-modul` Phoron.Tests sudah dihapus, jadi skrip ini langsung menolak
# (lihat penjaga di bawah blok param) dan emas BEKU. Isinya sengaja disimpan
# sebagai catatan cara emas dibuat: tests\bantu\mod.rs merujuk
# Pasangan-Penanda, format .rle, dan Pasang-Kerangka di sini, dan siapa pun
# yang menyunting emas dengan tangan perlu tahu aturan yang dulu dipakai.
# Memperbarui emas: README.md di folder ini, bagian "Memperbarui emas".
#
# Berkas emas adalah keluaran Core C# yang dibekukan. Uji Rust
# daemon\inti\tests\setara*.rs membandingkan keluaran Core Rust dengan berkas
# ini byte demi byte, sehingga tetap berjalan (juga di CI) sesudah Core C#
# dihapus.
#
# Pemakaian dulu (selama src\Phoron.Core masih berisi ConfigWriter dkk.):
#   powershell -ExecutionPolicy Bypass -File daemon\inti\tests\emas\buat_emas.ps1
#   powershell -ExecutionPolicy Bypass -File daemon\inti\tests\emas\buat_emas.ps1 -Bagian config,hosts
#   ... -KerangkaBaru   memotret ulang kerangka paket dari folder bin di mesin ini
#
# Folder bin sungguhan (C:\Phoron\bin, Laragon, XAMPP) hanya DIBACA, dan hanya
# dengan -KerangkaBaru. Tanpa itu kerangka yang tersimpan di repo yang dipakai.
param(
    [ValidateSet('setara', 'config', 'hosts', 'proses')]
    [string[]]$Bagian = @('setara', 'config', 'hosts', 'proses'),
    [switch]$KerangkaBaru,
    [switch]$TanpaBangun
)
$ErrorActionPreference = 'Stop'
$emas = $PSScriptRoot
$repo = (Resolve-Path (Join-Path $emas '..\..\..\..')).Path

# Penjaga: tanpa UjiSetara.cs harness tidak punya mode `setara`, dan
# meneruskan hanya akan berakhir dengan galat refleksi yang membingungkan -
# atau lebih buruk, emas tertimpa keluaran yang bukan dari C#. Menolak di
# sini juga melindungi emas yang BEKU dari pemanggilan tak sengaja.
if (-not (Test-Path (Join-Path $repo 'src\Phoron.Tests\UjiSetara.cs'))) {
    Write-Host @"
buat_emas.ps1 sudah usang: Core C# dalam-proses dan mode setara Phoron.Tests
sudah dihapus (Phoron 1.43), jadi berkas emas tidak bisa dibuat ulang lagi.

- Menjalankan uji setara: cd daemon; cargo test --test setara (dan
  setara_config, setara_hosts, setara_proses; juga di CI).
- Perilaku Rust sengaja diubah: sunting berkas emas dengan tangan dan tinjau
  diff-nya - lihat README.md di folder ini, "Memperbarui emas".
"@
    exit 1
}

$binUji = Join-Path $repo 'src\Phoron.Tests\bin\Debug\net48'
$exe = Join-Path $binUji 'Phoron.Tests.exe'
$kerangka = Join-Path $emas 'kerangka'

if (-not $TanpaBangun) {
    dotnet build (Join-Path $repo 'src\Phoron.Tests') -c Debug --nologo -v q
    if ($LASTEXITCODE -ne 0) { throw "build Phoron.Tests gagal ($LASTEXITCODE)" }
}
[void][Reflection.Assembly]::LoadFrom((Join-Path $binUji 'Phoron.Core.dll'))
$asmUji = [Reflection.Assembly]::LoadFrom($exe)
$utf8 = New-Object Text.UTF8Encoding($false)

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

public static class AlatEmas
{
    public static byte[] Ganti(byte[] isi, byte[] dari, byte[] ke)
    {
        if (dari.Length == 0) return isi;
        var o = new List<byte>(isi.Length);
        int i = 0;
        while (i < isi.Length)
        {
            if (i <= isi.Length - dari.Length && Sama(isi, i, dari)) { o.AddRange(ke); i += dari.Length; }
            else { o.Add(isi[i]); i++; }
        }
        return o.ToArray();
    }

    static bool Sama(byte[] a, int i, byte[] b)
    {
        for (int j = 0; j < b.Length; j++) if (a[i + j] != b[j]) return false;
        return true;
    }

    // Berkas besar yang isinya hampir seluruhnya huruf berulang (log berputar)
    // disimpan ringkas. Baris pertama "rle1 <panjang>", lalu
    //   u <jumlah> <hh>   byte hh diulang <jumlah> kali
    //   h <hex>           byte apa adanya
    public static string Rle(byte[] b)
    {
        var sb = new StringBuilder();
        sb.Append("rle1 ").Append(b.Length).Append('\n');
        var lit = new StringBuilder();
        int i = 0;
        while (i < b.Length)
        {
            int j = i;
            while (j < b.Length && b[j] == b[i]) j++;
            int n = j - i;
            if (n >= 16)
            {
                if (lit.Length > 0) { sb.Append("h ").Append(lit).Append('\n'); lit.Clear(); }
                sb.Append("u ").Append(n).Append(' ').Append(b[i].ToString("x2")).Append('\n');
            }
            else
            {
                for (int k = i; k < j; k++) lit.Append(b[k].ToString("x2"));
                if (lit.Length >= 128) { sb.Append("h ").Append(lit).Append('\n'); lit.Clear(); }
            }
            i = j;
        }
        if (lit.Length > 0) sb.Append("h ").Append(lit).Append('\n');
        return sb.ToString();
    }

    public static byte[] UraiRle(string t)
    {
        var o = new List<byte>();
        var baris = t.Split('\n');
        long panjang = long.Parse(baris[0].Substring(5));
        for (int x = 1; x < baris.Length; x++)
        {
            var l = baris[x];
            if (l.Length == 0) continue;
            if (l[0] == 'u')
            {
                var p = l.Split(' ');
                int n = int.Parse(p[1]);
                byte v = byte.Parse(p[2], NumberStyles.HexNumber);
                for (int k = 0; k < n; k++) o.Add(v);
            }
            else
            {
                var h = l.Substring(2);
                for (int k = 0; k < h.Length; k += 2) o.Add(byte.Parse(h.Substring(k, 2), NumberStyles.HexNumber));
            }
        }
        if (o.Count != panjang) throw new Exception("panjang rle tidak cocok");
        return o.ToArray();
    }
}
'@

# Berkas di atas ambang ini disimpan sebagai <nama>.rle.
$AMBANG_RLE = 262144

# ---------------------------------------------------------------- penanda

function Pasangan-Penanda([string]$akar) {
    # Pasangannya di Rust: bantu::penanda. Bentuk ber-escape (garis miring
    # terbalik ganda, di dashboard\index.php) diganti sebelum bentuk polos.
    # Nomor versi ikut diganti supaya emas tidak usang tiap versi naik.
    $tanda = [Phoron.Core.BinScanner]::TandaAsal($akar)
    return @(
        @($akar.Replace('\', '\\'), '{AKAR_GANDA}'),
        @($akar, '{AKAR}'),
        @($akar.Replace('\', '/'), '{AKAR/}'),
        @($tanda, '{AKAR_TANDA}'),
        @([Phoron.Core.AppInfo]::Version, '{VERSI}')
    )
}

function Normalkan-Folder([string]$dir, [string]$akar) {
    $pasangan = Pasangan-Penanda $akar
    foreach ($f in Get-ChildItem -LiteralPath $dir -Recurse -File -Force) {
        $b = [IO.File]::ReadAllBytes($f.FullName)
        $baru = $b
        foreach ($p in $pasangan) {
            $baru = [AlatEmas]::Ganti($baru, $utf8.GetBytes($p[0]), $utf8.GetBytes($p[1]))
        }
        if ($baru.Length -ne $b.Length -or [Convert]::ToBase64String($baru) -ne [Convert]::ToBase64String($b)) {
            $f.Attributes = 'Normal'
            [IO.File]::WriteAllBytes($f.FullName, $baru)
        }
    }
    # Nama berkas/folder yang memuat tanda asal akar (folder data MySQL).
    $tanda = $pasangan[3][0]
    $semua = Get-ChildItem -LiteralPath $dir -Recurse -Force | Sort-Object { $_.FullName.Length } -Descending
    foreach ($x in $semua) {
        if ($x.Name.Contains($tanda)) {
            Rename-Item -LiteralPath $x.FullName -NewName ($x.Name.Replace($tanda, '{AKAR_TANDA}'))
        }
    }
}

# Salin hasil C# ke folder emas: penanda menggantikan jalur sandbox, berkas
# besar diringkas, folder kosong dicatat (git tidak menyimpan folder kosong).
function Simpan-Emas([string]$sumber, [string]$tujuan, [string]$akar, [string[]]$kecuali) {
    if (Test-Path -LiteralPath $tujuan) { Remove-Item -LiteralPath $tujuan -Recurse -Force }
    New-Item -ItemType Directory -Path $tujuan | Out-Null
    foreach ($x in Get-ChildItem -LiteralPath $sumber -Force) {
        if ($kecuali -contains $x.Name) { continue }
        Copy-Item -LiteralPath $x.FullName -Destination $tujuan -Recurse -Force
    }
    foreach ($f in Get-ChildItem -LiteralPath $tujuan -Recurse -File -Force) { $f.Attributes = 'Normal' }
    Normalkan-Folder $tujuan $akar
    foreach ($f in Get-ChildItem -LiteralPath $tujuan -Recurse -File -Force) {
        if ($f.Length -gt $AMBANG_RLE) {
            $b = [IO.File]::ReadAllBytes($f.FullName)
            $rle = [AlatEmas]::Rle($b)
            $balik = [AlatEmas]::UraiRle($rle)
            if ([Convert]::ToBase64String($balik) -ne [Convert]::ToBase64String($b)) { throw "rle rusak: $($f.FullName)" }
            [IO.File]::WriteAllText($f.FullName + '.rle', $rle, $utf8)
            Remove-Item -LiteralPath $f.FullName -Force
        }
    }
    $kosong = @()
    foreach ($d in Get-ChildItem -LiteralPath $tujuan -Recurse -Directory -Force) {
        if (-not (Get-ChildItem -LiteralPath $d.FullName -Force)) {
            $kosong += $d.FullName.Substring($tujuan.Length + 1)
        }
    }
    if ($kosong.Count -gt 0) {
        $kosong = [string[]]$kosong
        [Array]::Sort($kosong, [StringComparer]::Ordinal)
        [IO.File]::WriteAllText((Join-Path $tujuan '_folder_kosong.txt'), (($kosong -join "`n") + "`n"), $utf8)
    }
}

# ---------------------------------------------------------------- kerangka

$LEWATI = @('ext', 'conf', 'logs', 'log', 'data', 'tmp', 'temp', 'cache', 'backup', 'www', 'htdocs',
    'public_html', 'cgi-bin', 'node_modules', '.git', '.svn', 'include', 'includes', 'lib', 'libs',
    'share', 'man', 'doc', 'docs', 'icons', 'error', 'modules', 'sbin', 'sessions', 'uploads', 'vendor')

function Mesin-Pe([string]$f) {
    try {
        $s = [IO.File]::OpenRead($f)
        try {
            $r = New-Object IO.BinaryReader($s)
            [void]$s.Seek(0x3C, 'Begin')
            $awal = $r.ReadInt32()
            if ($awal -le 0 -or $awal -ge $s.Length - 6) { return $null }
            [void]$s.Seek($awal, 'Begin')
            if ($r.ReadUInt32() -ne 0x00004550) { return $null }
            return $r.ReadUInt16().ToString('x4')
        }
        finally { $s.Dispose() }
    }
    catch { return $null }
}

function Jenis-Paket([string]$d) {
    if (Test-Path -LiteralPath (Join-Path $d 'php.exe') -PathType Leaf) { return 'php' }
    if (Test-Path -LiteralPath (Join-Path $d 'bin\httpd.exe') -PathType Leaf) { return 'apache' }
    if (Test-Path -LiteralPath (Join-Path $d 'nginx.exe') -PathType Leaf) { return 'nginx' }
    if (Test-Path -LiteralPath (Join-Path $d 'bin\mysqld.exe') -PathType Leaf) { return 'mysql' }
    if (Test-Path -LiteralPath (Join-Path $d 'node.exe') -PathType Leaf) { return 'node' }
    return $null
}

function Tambah-Berkas([IO.FileInfo]$f, [string]$rel, [bool]$teks, [bool]$exeUtama) {
    if ($teks) {
        $h = (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.Substring(0, 16).ToLower()
        $t = Join-Path $script:isiDir $h
        if (-not (Test-Path -LiteralPath $t)) { Copy-Item -LiteralPath $f.FullName -Destination $t }
        $script:daftar.Add("T $rel $h")
        return
    }
    if ($exeUtama) {
        $m = Mesin-Pe $f.FullName
        if ($m) { $script:daftar.Add("P $rel $m"); return }
    }
    $script:daftar.Add("F $rel")
}

function Berkas-Di([string]$d, [string]$rel, [scriptblock]$teks, [string]$utama) {
    if (-not (Test-Path -LiteralPath $d -PathType Container)) { return }
    foreach ($f in Get-ChildItem -LiteralPath $d -File -Force) {
        Tambah-Berkas $f "$rel\$($f.Name)" (& $teks $f) ($f.Name -eq $utama)
    }
}

# conf\ milik Apache/Nginx: isi teks disalin utuh, kunci dan sertifikat hanya namanya.
function Conf-Di([string]$d, [string]$rel) {
    if (-not (Test-Path -LiteralPath $d -PathType Container)) { return }
    $script:daftar.Add("D $rel")
    foreach ($f in Get-ChildItem -LiteralPath $d -File -Force) {
        $teks = $f.Length -lt 1048576 -and $f.Extension -notmatch '^\.(key|crt|pem|csr|der|p12|pfx|srl|cer)$'
        if ($teks) {
            $b = [IO.File]::ReadAllBytes($f.FullName)
            if ([Array]::IndexOf($b, [byte]0) -ge 0) { $teks = $false }
        }
        Tambah-Berkas $f "$rel\$($f.Name)" $teks $false
    }
    foreach ($s in Get-ChildItem -LiteralPath $d -Directory -Force) { Conf-Di $s.FullName "$rel\$($s.Name)" }
}

function Isi-Paket([string]$d, [string]$rel, [string]$jenis) {
    $tidak = { param($f) $false }
    switch ($jenis) {
        'php' {
            Berkas-Di $d $rel { param($f) $f.Name -match '^php\.ini' } 'php.exe'
            if (Test-Path -LiteralPath (Join-Path $d 'ext')) {
                $script:daftar.Add("D $rel\ext")
                Berkas-Di (Join-Path $d 'ext') "$rel\ext" $tidak ''
            }
        }
        'apache' {
            $script:daftar.Add("D $rel\bin")
            Berkas-Di (Join-Path $d 'bin') "$rel\bin" $tidak 'httpd.exe'
            if (Test-Path -LiteralPath (Join-Path $d 'modules')) {
                $script:daftar.Add("D $rel\modules")
                Berkas-Di (Join-Path $d 'modules') "$rel\modules" $tidak ''
            }
            Conf-Di (Join-Path $d 'conf') "$rel\conf"
        }
        'nginx' {
            Berkas-Di $d $rel $tidak 'nginx.exe'
            Conf-Di (Join-Path $d 'conf') "$rel\conf"
        }
        'mysql' {
            # Hanya exe/dll: folder bin MySQL kerap dipakai orang menaruh dump .sql.
            $script:daftar.Add("D $rel\bin")
            foreach ($f in Get-ChildItem -LiteralPath (Join-Path $d 'bin') -File -Force) {
                if ($f.Extension -match '^\.(exe|dll)$') {
                    Tambah-Berkas $f "$rel\bin\$($f.Name)" $false ($f.Name -eq 'mysqld.exe')
                }
            }
        }
        'node' { Berkas-Di $d $rel $tidak 'node.exe' }
    }
}

function Telusuri-Kerangka([string]$dir, [string]$rel, [int]$dalam) {
    foreach ($sub in [IO.Directory]::GetDirectories($dir)) {
        $nama = [IO.Path]::GetFileName($sub)
        $r = "$rel\$nama"
        $script:daftar.Add("D $r")
        if ($LEWATI -contains $nama) { continue }
        $jenis = Jenis-Paket $sub
        if ($jenis) { Isi-Paket $sub $r $jenis; continue }
        if ($dalam -lt 4) { Telusuri-Kerangka $sub $r ($dalam + 1) }
    }
}

function Baris-Paket($p, [bool]$denganKunci) {
    $f = @("$($p.Kind)", $p.Id, $p.Path, $p.Version, $p.Compiler, $p.Arch,
        $(if ($p.ThreadSafe) { 'TS' } else { 'NTS' }), "$($p.MainExe)", "$($p.ApacheModuleDll)", $p.SourceRoot)
    if ($denganKunci) { $f += @($p.Kunci, $(if ($p.Kembar) { 'kembar' } else { '' })) }
    return ($f -join '|')
}

# Potret folder bin sungguhan di mesin ini: susunan folder sampai kedalaman
# pemindai, nama berkas paket, isi berkas teks yang dibaca ConfigWriter
# (php.ini*, conf\), dan header PE exe utama. Tidak ada biner yang disalin.
function Kerangka-Baru {
    $roots = @()
    if (Test-Path 'C:\Phoron\bin') { $roots += 'C:\Phoron\bin' }
    $roots += [Phoron.Core.Deteksi]::FolderBinTerpasang()
    if (Test-Path $kerangka) { Remove-Item -LiteralPath $kerangka -Recurse -Force }
    $script:isiDir = Join-Path $kerangka 'isi'
    New-Item -ItemType Directory -Path $script:isiDir | Out-Null
    $script:daftar = New-Object 'Collections.Generic.List[string]'
    $tag = @()
    foreach ($r in $roots) {
        $t = [Phoron.Core.BinScanner]::TandaAsal($r)
        $tag += $t
        Telusuri-Kerangka $r $t 1
    }
    [IO.File]::WriteAllText((Join-Path $kerangka 'akar.txt'), (($tag -join "`n") + "`n"), $utf8)
    [IO.File]::WriteAllText((Join-Path $kerangka 'daftar.txt'), (($script:daftar -join "`n") + "`n"), $utf8)

    # Hasil pindai Core C# atas folder sungguhan: versi paket XAMPP dibaca dari
    # exe-nya dan tidak bisa diperoleh dari kerangka, jadi disimpan di sini
    # untuk bahan uji config.
    $baris = @()
    foreach ($p in [Phoron.Core.BinScanner]::ScanAll([string[]]$roots)) {
        $l = Baris-Paket $p $false
        for ($i = 0; $i -lt $roots.Count; $i++) {
            $l = ($l -split '\|' | ForEach-Object {
                    if ($_.StartsWith($roots[$i], [StringComparison]::OrdinalIgnoreCase)) {
                        '{NYATA}\' + $tag[$i] + $_.Substring($roots[$i].Length)
                    } else { $_ }
                }) -join '|'
        }
        $baris += $l
    }
    [IO.File]::WriteAllText((Join-Path $kerangka 'paket-asli.txt'), (($baris -join "`n") + "`n"), $utf8)
    Write-Host "kerangka: $($tag.Count) akar, $($script:daftar.Count) entri, $($baris.Count) paket"
}

# Wujudkan kerangka di <nyata>; mengembalikan akar bin sesuai urutan akar.txt.
# Pasangannya di Rust: bantu::pasang_kerangka.
function Pasang-Kerangka([string]$nyata) {
    New-Item -ItemType Directory -Path $nyata -Force | Out-Null
    $roots = @()
    foreach ($t in [IO.File]::ReadAllLines((Join-Path $kerangka 'akar.txt'), $utf8)) {
        if ($t) {
            $roots += (Join-Path $nyata $t)
            New-Item -ItemType Directory -Path (Join-Path $nyata $t) -Force | Out-Null
        }
    }
    foreach ($l in [IO.File]::ReadAllLines((Join-Path $kerangka 'daftar.txt'), $utf8)) {
        if (-not $l) { continue }
        $jenis = $l.Substring(0, 1)
        $sisa = $l.Substring(2)
        if ($jenis -eq 'D') { [void][IO.Directory]::CreateDirectory((Join-Path $nyata $sisa)); continue }
        $rel = $sisa
        $arg = ''
        if ($jenis -eq 'P' -or $jenis -eq 'T') {
            $i = $sisa.LastIndexOf(' ')
            $rel = $sisa.Substring(0, $i)
            $arg = $sisa.Substring($i + 1)
        }
        $f = Join-Path $nyata $rel
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($f))
        switch ($jenis) {
            'F' { [IO.File]::WriteAllBytes($f, (New-Object byte[] 0)) }
            'T' { [IO.File]::Copy((Join-Path $kerangka "isi\$arg"), $f, $true) }
            'P' {
                $b = New-Object byte[] 0x4A
                $b[0] = 0x4D; $b[1] = 0x5A
                $b[0x3C] = 0x40
                $b[0x40] = 0x50; $b[0x41] = 0x45
                $m = [Convert]::ToUInt16($arg, 16)
                $b[0x44] = [byte]($m -band 0xFF); $b[0x45] = [byte]($m -shr 8)
                [IO.File]::WriteAllBytes($f, $b)
            }
        }
    }
    return , $roots
}

# ---------------------------------------------------------------- bagian

function Buat-Setara([string]$A) {
    & $exe setara $A
    if ($LASTEXITCODE -ne 0) { throw "Phoron.Tests setara gagal ($LASTEXITCODE)" }
    # Pindai bin: kerangka, bukan folder bin sungguhan mesin ini.
    $roots = Pasang-Kerangka (Join-Path $A 'nyata')
    [IO.File]::WriteAllLines((Join-Path $A 'akar-bin.txt'), [string[]]$roots, $utf8)
    $baris = @()
    foreach ($p in [Phoron.Core.BinScanner]::ScanAll([string[]]$roots)) { $baris += (Baris-Paket $p $true) }
    [IO.File]::WriteAllLines((Join-Path $A 'paket.txt'), [string[]]$baris, $utf8)
    Simpan-Emas $A (Join-Path $emas 'setara') $A @('nyata', 'rust')
}

function Buat-Config([string]$A) {
    # UjiSetara_config.Jalankan(string) memindai folder bin sungguhan; di sini
    # langkahnya diulang lewat refleksi dengan paket dari kerangka.
    $t = $asmUji.GetType('Phoron.Tests.UjiSetara_config')
    $bf = [Reflection.BindingFlags]'NonPublic,Static'
    New-Item -ItemType Directory -Path $A | Out-Null
    $t.GetField('_akar', $bf).SetValue($null, $A)
    $nyata = Join-Path $A 'nyata'
    [void](Pasang-Kerangka $nyata)
    $duluRoot = [Phoron.Core.Paths]::Root
    $duluHosts = [Phoron.Core.Paths]::HostsFile
    try {
        $daftarPaket = New-Object 'Collections.Generic.List[Phoron.Core.BinPackage]'
        foreach ($l in [IO.File]::ReadAllLines((Join-Path $kerangka 'paket-asli.txt'), $utf8)) {
            if (-not $l) { continue }
            $x = $l.Replace('{NYATA}', $nyata).Split('|')
            $p = New-Object Phoron.Core.BinPackage
            $p.Kind = [Phoron.Core.BinKind]$x[0]
            $p.Id = $x[1]; $p.Path = $x[2]; $p.Version = $x[3]; $p.Compiler = $x[4]; $p.Arch = $x[5]
            $p.ThreadSafe = $x[6] -eq 'TS'
            $p.MainExe = $x[7]; $p.ApacheModuleDll = $x[8]; $p.SourceRoot = $x[9]
            $daftarPaket.Add($p)
        }
        [Phoron.Core.BinScanner]::TandaiKembar($daftarPaket)
        $tambah = $t.GetMethod('TambahPaket', $bf)
        foreach ($p in $daftarPaket) { [void]$tambah.Invoke($null, [object[]]@($p)) }

        $hosts = Join-Path $A 'hosts-kosong'
        [IO.File]::WriteAllText($hosts, "127.0.0.1 localhost`r`n")
        [Phoron.Core.Paths]::HostsFile = $hosts

        $kasus = $t.GetMethod('SusunKasus', $bf).Invoke($null, $null)
        $sb = New-Object Text.StringBuilder
        $jalan = $t.GetMethods($bf) | Where-Object { $_.Name -eq 'Jalankan' -and $_.GetParameters().Count -eq 2 }
        $n = 0
        foreach ($k in $kasus) { [void]$jalan.Invoke($null, [object[]]@($k, $sb.psobject.BaseObject)); $n++ }
        $barisPaket = $t.GetField('BarisPaket', $bf).GetValue($null)
        [IO.File]::WriteAllLines((Join-Path $A 'paket.txt'), [string[]]$barisPaket.ToArray(), $utf8)
        [IO.File]::WriteAllText((Join-Path $A 'kasus.txt'), $sb.ToString(), $utf8)
        Write-Host "config: $n kasus, $($barisPaket.Count) paket"
    }
    finally {
        [Phoron.Core.Paths]::Root = $duluRoot
        [Phoron.Core.Paths]::HostsFile = $duluHosts
    }
    Simpan-Emas $A (Join-Path $emas 'config') $A @('nyata', 'kerja', 'rust', 'hosts-kosong')
}

function Buat-Hosts([string]$A) {
    & $exe setara-modul hosts $A
    if ($LASTEXITCODE -ne 0) { throw "Phoron.Tests setara-modul hosts gagal ($LASTEXITCODE)" }
    # Jalur paket Apache milik mesin ini dan kunci privat sertifikat tidak
    # dibekukan; uji Rust hanya butuh sertifikat publik buatan C#.
    Remove-Item -LiteralPath (Join-Path $A 'masuk\apache.txt') -ErrorAction SilentlyContinue
    Get-ChildItem -LiteralPath (Join-Path $A 'csharp') -Recurse -File -Filter '*.key' | Remove-Item -Force
    Simpan-Emas $A (Join-Path $emas 'hosts') $A @()
}

function Buat-Proses([string]$A) {
    & $exe setara-modul proses $A
    if ($LASTEXITCODE -ne 0) { throw "Phoron.Tests setara-modul proses gagal ($LASTEXITCODE)" }
    Simpan-Emas $A (Join-Path $emas 'proses') $A @()
}

# ---------------------------------------------------------------- jalankan

if ($KerangkaBaru -or -not (Test-Path (Join-Path $kerangka 'daftar.txt'))) {
    Kerangka-Baru
    # Emas setara dan config bergantung pada kerangka: ikut dibuat ulang.
    $Bagian = @(@($Bagian) + @('setara', 'config') | Select-Object -Unique)
}

# Jalur panjang (bukan nama pendek 8.3) supaya jalur yang ditulis Core C#
# sama persis dengan yang diganti penanda.
$induk = Join-Path (Get-Item $env:TEMP).FullName ('phoron-emas-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Path $induk | Out-Null
try {
    foreach ($b in $Bagian) {
        Write-Host "== $b =="
        $A = Join-Path $induk $b
        switch ($b) {
            'setara' { Buat-Setara $A }
            'config' { Buat-Config $A }
            'hosts' { Buat-Hosts $A }
            'proses' { Buat-Proses $A }
        }
    }
    # Jalur sandbox atau nama pengguna yang lolos dari penanda = emas tidak portabel.
    $bocor = $Bagian | ForEach-Object { Get-ChildItem -LiteralPath (Join-Path $emas $_) -Recurse -File } |
        Select-String -SimpleMatch -Pattern 'phoron-emas-', $env:USERNAME -List
    if ($bocor) { $bocor | ForEach-Object { Write-Host "  $($_.Path):$($_.LineNumber)" }; throw 'jalur sandbox lolos ke berkas emas' }
    Write-Host "berkas emas diperbarui di $emas"
}
finally {
    Get-ChildItem -LiteralPath $induk -Recurse -File -Force -ErrorAction SilentlyContinue | ForEach-Object { $_.Attributes = 'Normal' }
    Remove-Item -LiteralPath $induk -Recurse -Force -ErrorAction SilentlyContinue
}

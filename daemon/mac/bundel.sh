#!/usr/bin/env bash
# Rakit Phoron.app dan Phoron-<versi>-mac.dmg dari biner yang sudah dibangun.
#
#   daemon/mac/bundel.sh [<versi>] [<phorond>] [<Phoron>] [<folder-keluaran>]
#
# Bawaan (dijalankan dari akar repo, seperti di .github/workflows/macos.yml):
#   versi            version di daemon/mac-ui/Cargo.toml (versi macOS, terpisah dari Windows)
#   phorond          daemon/target/universal/phorond
#   Phoron           daemon/mac-ui/target/universal/Phoron
#   folder-keluaran  dist-mac
#
# Biner boleh universal (lipo) atau satu arsitektur saja (bangun lokal).
# Hanya berjalan di macOS: memakai sips, iconutil, codesign, hdiutil.
set -euo pipefail

sini="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$sini/../.." && pwd)"

versi="${1:-}"
if [ -z "$versi" ]; then
    versi="$(sed -n 's/^version = "\([0-9][0-9.]*\)".*/\1/p' "$repo/daemon/mac-ui/Cargo.toml" | head -n 1)"
fi
if [ -z "$versi" ]; then
    echo "Versi tidak diketahui: berikan sebagai argumen pertama." >&2
    exit 1
fi
phorond="${2:-$repo/daemon/target/universal/phorond}"
ui="${3:-$repo/daemon/mac-ui/target/universal/Phoron}"
keluar="${4:-$repo/dist-mac}"
logo="$repo/assets/phoron-logo.png"
templat="$sini/Info.plist"

for f in "$phorond" "$ui" "$logo" "$templat"; do
    if [ ! -f "$f" ]; then
        echo "Berkas tidak ada: $f" >&2
        exit 1
    fi
done

mkdir -p "$keluar"
keluar="$(cd "$keluar" && pwd)"
app="$keluar/Phoron.app"
dmg="$keluar/Phoron-$versi-mac.dmg"
kerja="$(mktemp -d "${TMPDIR:-/tmp}/phoron-bundel.XXXXXX")"
trap 'rm -rf "$kerja"' EXIT

echo "Merakit Phoron.app $versi di $keluar"
rm -rf "$app" "$dmg"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

# --- biner
cp "$ui" "$app/Contents/MacOS/Phoron"
cp "$phorond" "$app/Contents/MacOS/phorond"
chmod 755 "$app/Contents/MacOS/Phoron" "$app/Contents/MacOS/phorond"

# --- Info.plist dan PkgInfo
sed "s/__VERSI__/$versi/g" "$templat" > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"

# --- ikon: iconset lengkap dari logo PNG (sips menskalakan, iconutil merakit).
# Nama berkas di dalam .iconset baku menurut iconutil(1); ukuran @2x adalah
# dua kali ukuran dasarnya.
iconset="$kerja/phoron.iconset"
mkdir -p "$iconset"
for n in 16 32 128 256 512; do
    sips -z "$n" "$n" "$logo" --out "$iconset/icon_${n}x${n}.png" >/dev/null
    d=$((n * 2))
    sips -z "$d" "$d" "$logo" --out "$iconset/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/phoron.icns"

# --- tanda tangan ad-hoc. phorond ditandatangani tersendiri lebih dulu: ia
# executable tambahan di Contents/MacOS, bukan bundel bersarang, jadi --deep
# saja tidak menjamin ia ikut tertandatangani sebelum segel bundel dibuat.
codesign --force -s - "$app/Contents/MacOS/phorond"
codesign --force --deep -s - "$app"
codesign --verify --deep --strict --verbose=2 "$app"
codesign -dv "$app" 2>&1 | sed 's/^/  /'

# --- dmg: Phoron.app + pintasan /Applications untuk diseret.
isi="$kerja/dmg"
mkdir -p "$isi"
ditto "$app" "$isi/Phoron.app"
ln -s /Applications "$isi/Applications"
# hdiutil di runner CI sesekali gagal "Resource busy"; dicoba ulang.
coba=1
until hdiutil create -volname "Phoron $versi" -srcfolder "$isi" -ov -format UDZO "$dmg"; do
    if [ "$coba" -ge 3 ]; then
        echo "hdiutil create gagal $coba kali." >&2
        exit 1
    fi
    coba=$((coba + 1))
    echo "hdiutil create gagal, mencoba lagi ($coba/3)..." >&2
    sleep 5
done
hdiutil verify "$dmg"

echo "Selesai:"
echo "  $app"
echo "  $dmg"
shasum -a 256 "$dmg"

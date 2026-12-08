#!/usr/bin/env bash
# Uji asap macOS: phorond sungguhan menyalakan httpd + php-cgi Homebrew.
#
#   daemon/mac/uji_asap.sh <phorond>
#
# Prasyarat: brew install httpd php, python3, curl. Tanpa hak khusus: akar
# sementara di /tmp, port 80 (bukti bind port istimewa tanpa root), hosts tidak disentuh.
#
# Langkah: akar sementara (PHORON_HOME) -> phorond --akar --pipe di latar ->
# lewat protokol (asap_klien.py): setelan, profil "asap" memakai PHP/Apache
# yang dipindai daemon, nyalakan_web -> curl "/" dan berkas .php berisi
# phpversion() -> keluar -> httpd/php-cgi tidak boleh tersisa.
set -euo pipefail

if [ "$#" -lt 1 ]; then
    echo "Pemakaian: $0 <phorond>" >&2
    exit 2
fi

sini="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$sini/../.." && pwd)"
phorond="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
port=80
penanda="phoron-asap-ok"

if [ ! -x "$phorond" ]; then
    echo "phorond tidak ada atau tidak bisa dijalankan: $phorond" >&2
    exit 2
fi
versi="$(sed -n 's/^pub const VERSI: &str = "\([0-9][0-9.]*\)";.*/\1/p' "$repo/daemon/inti/src/lib.rs")"

# Jalur fisik (/private/tmp/...), bukan /tmp yang symlink: daemon dan uji
# harus menyebut akar yang sama. /tmp juga menjaga jalur socket jauh di bawah
# batas 104 byte sockaddr_un.
akar="$(cd "$(mktemp -d /tmp/phoron-asap.XXXXXX)" && pwd -P)"
www="$akar/www"
sock="$akar/tmp/phorond.sock"
log_daemon="$akar/phorond-keluaran.log"
mkdir -p "$www" "$akar/tmp"

echo "akar:    $akar"
echo "phorond: $phorond ($(lipo -archs "$phorond" 2>/dev/null || echo '?'))"
echo "versi:   $versi"

# Runner bersih tidak menjalankan httpd/php-cgi. Bila ada, pemeriksaan
# "tidak tersisa" di akhir tidak bermakna, jadi gagal sejak awal.
for nama in httpd php-cgi; do
    if pgrep -x "$nama" >/dev/null; then
        echo "$nama sudah berjalan sebelum uji dimulai:" >&2
        pgrep -lx "$nama" >&2 || true
        exit 1
    fi
done

printf '%s\n' "$penanda" > "$www/index.html"
printf '%s\n' '<?php echo "PHP-ASAP:" . phpversion();' > "$www/versi.php"

pid=""
lulus=0

bersihkan() {
    if [ "$lulus" != 1 ]; then
        echo "=== uji asap GAGAL - keluaran phorond ===" >&2
        cat "$log_daemon" >&2 2>/dev/null || true
        for f in "$akar"/logs/*; do
            [ -f "$f" ] || continue
            echo "=== $f ===" >&2
            tail -n 200 "$f" >&2 || true
        done
        for f in "$akar"/etc/apache2/httpd.conf "$akar"/profiles/asap.ini; do
            [ -f "$f" ] || continue
            echo "=== $f ===" >&2
            cat "$f" >&2 || true
        done
    fi
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
        kill -TERM "$pid" 2>/dev/null || true
        sleep 5
        kill -KILL "$pid" 2>/dev/null || true
    fi
    # Upaya terakhir supaya runner tidak membawa sisa proses ke langkah lain;
    # hasil uji sudah ditentukan sebelum titik ini.
    if [ "$lulus" != 1 ]; then
        pkill -KILL -x httpd 2>/dev/null || true
        pkill -KILL -x php-cgi 2>/dev/null || true
    fi
}
trap bersihkan EXIT

# --- 1. Jalankan daemon di latar. --baki: mulai tanpa membuka UI (padanan
# autostart), sebab Phoron UI tidak ada di samping phorond uji ini.
# PHORON_RAHASIA=memori: ubah_setelan menyimpan phoron.ini lewat
# rahasia::tutup; Keychain runner CI (tanpa sesi GUI) tidak boleh disentuh.
PHORON_HOME="$akar" PHORON_PIPE="$sock" PHORON_RAHASIA=memori \
    "$phorond" --baki --akar "$akar" --pipe "$sock" >"$log_daemon" 2>&1 &
pid=$!
echo "phorond pid $pid"

for _ in $(seq 1 150); do
    [ -S "$sock" ] && break
    if ! kill -0 "$pid" 2>/dev/null; then
        echo "phorond berhenti sebelum socket siap." >&2
        exit 1
    fi
    sleep 0.2
done
if [ ! -S "$sock" ]; then
    echo "Socket $sock tidak muncul dalam 30 detik." >&2
    exit 1
fi
izin="$(stat -f '%Lp' "$sock")"
echo "socket siap: $sock (izin $izin)"
if [ "$izin" != 600 ]; then
    echo "Izin socket $izin, harusnya 600 (MAC.md)." >&2
    exit 1
fi

# --- 2. Profil + nyalakan web lewat protokol.
python3 "$sini/asap_klien.py" nyalakan "$sock" "$akar" "$www" "$versi" "$port"

# --- 3. Web server menjawab.
ambil() {
    # Dicoba beberapa kali: "Jalan" berarti proses hidup dan port terbuka,
    # kolam php-cgi bisa butuh sesaat lagi.
    local url="$1" i
    for i in $(seq 1 20); do
        if curl -fsS --max-time 5 "$url"; then
            return 0
        fi
        sleep 1
    done
    echo "Tidak ada jawaban dari $url" >&2
    return 1
}

isi="$(ambil "http://127.0.0.1:$port/")"
echo "GET / -> $isi"
if [ "$isi" != "$penanda" ]; then
    echo "Isi / bukan index.html uji." >&2
    exit 1
fi

isi_php="$(ambil "http://127.0.0.1:$port/versi.php")"
echo "GET /versi.php -> $isi_php"
case "$isi_php" in
    PHP-ASAP:*) ;;
    *)
        echo "versi.php tidak dijalankan PHP (kode PHP mentah atau kosong)." >&2
        exit 1
        ;;
esac
php_cli="$(php -r 'echo PHP_VERSION;' 2>/dev/null || true)"
if [ -n "$php_cli" ] && [ "${isi_php#PHP-ASAP:}" != "$php_cli" ]; then
    echo "Versi PHP lewat web (${isi_php#PHP-ASAP:}) berbeda dari php CLI Homebrew ($php_cli)." >&2
    exit 1
fi

# Port < 1024 di macOS: httpd mendengar di semua antarmuka (127.0.0.1:80
# ditolak kernel untuk pengguna biasa), jadi permintaan lewat IP non-lokal
# harus ditolak config (Require ip 127.0.0.1 ::1) selama akses jaringan mati.
if [ "$port" -lt 1024 ]; then
    ip_luar="$(ipconfig getifaddr en0 2>/dev/null || true)"
    if [ -n "$ip_luar" ]; then
        kode="$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 "http://$ip_luar:$port/" || true)"
        echo "GET http://$ip_luar:$port/ (bukan lokal) -> $kode"
        if [ "$kode" != 403 ]; then
            echo "Permintaan dari IP non-lokal harus 403 (akses jaringan mati)." >&2
            exit 1
        fi
    else
        echo "Tidak ada IP en0; cek akses non-lokal dilewati."
    fi
fi

echo "Proses selama layanan hidup:"
pgrep -lx httpd || true
pgrep -lx php-cgi || true

# --- 4. Keluar rapi: daemon berakhir, tidak ada httpd/php-cgi tersisa.
python3 "$sini/asap_klien.py" keluar "$sock" "$versi"

for _ in $(seq 1 60); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 1
done
if kill -0 "$pid" 2>/dev/null; then
    echo "phorond masih hidup 60 detik sesudah keluar." >&2
    exit 1
fi
kode=0
wait "$pid" || kode=$?
pid=""
echo "phorond keluar dengan kode $kode"
if [ "$kode" != 0 ]; then
    echo "Kode keluar phorond bukan 0." >&2
    exit 1
fi

# Anak yang baru dikirimi SIGTERM bisa butuh sesaat untuk benar-benar hilang.
sisa=""
for _ in $(seq 1 10); do
    sisa="$(pgrep -lx httpd || true)$(pgrep -lx php-cgi || true)"
    [ -z "$sisa" ] && break
    sleep 1
done
if [ -n "$sisa" ]; then
    echo "Proses tersisa sesudah phorond keluar:" >&2
    echo "$sisa" >&2
    exit 1
fi

lulus=1
rm -rf "$akar"
echo "Uji asap lulus."

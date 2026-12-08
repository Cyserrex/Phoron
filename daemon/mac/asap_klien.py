#!/usr/bin/env python3
"""Klien protokol Phoron (v2) untuk uji asap macOS (daemon/mac/uji_asap.sh).

Bicara ke phorond lewat Unix domain socket: satu pesan = satu baris JSON
UTF-8 diakhiri "\\n", pesan pertama wajib `halo` (lihat daemon/PROTOKOL.md dan
daemon/inti/src/protokol.rs). Kabar (pesan tanpa `id`) dicetak ke stderr
supaya log Aktivitas daemon ikut terlihat di log CI.

    asap_klien.py nyalakan <socket> <akar> <www> <versi> <port_http>
    asap_klien.py keluar   <socket> <versi>

Hanya pustaka standar Python 3.
"""

import json
import os
import socket
import sys
import time

PROTOKOL = 2
PORT_HTTPS = 18443
PORT_MYSQL = 13306


def gagal(pesan):
    print(f"GAGAL: {pesan}", file=sys.stderr)
    sys.exit(1)


def teks_pesan(p):
    """`Pesan` {kunci, args?} -> teks; kunci adalah templat "{0}" ala Lang.T."""
    if not isinstance(p, dict):
        return str(p)
    t = p.get("kunci", "")
    for i, a in enumerate(p.get("args") or []):
        t = t.replace("{%d}" % i, str(a))
    return t


class Klien:
    def __init__(self, jalur, batas_detik=180):
        self.s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.s.settimeout(batas_detik)
        self.s.connect(jalur)
        self.f = self.s.makefile("rb")
        self.id = 0
        self.pamit = False

    def tutup(self):
        try:
            self.f.close()
        finally:
            self.s.close()

    def baca(self):
        """Satu pesan dari daemon; None bila sambungan ditutup."""
        baris = self.f.readline()
        if not baris:
            return None
        pesan = json.loads(baris.decode("utf-8"))
        if "id" not in pesan:
            self.kabar(pesan)
        return pesan

    def kabar(self, k):
        jenis = k.get("kabar")
        data = k.get("data")
        if jenis == "log" and isinstance(data, dict):
            print(f"  [log] {teks_pesan(data.get('pesan'))}", file=sys.stderr)
        elif jenis == "status":
            print(f"  [status] {json.dumps(data, ensure_ascii=False)}", file=sys.stderr)
        elif jenis == "pamit":
            self.pamit = True
            print("  [pamit]", file=sys.stderr)
        else:
            print(f"  [kabar] {json.dumps(k, ensure_ascii=False)}", file=sys.stderr)

    def minta(self, perintah, data=None):
        """Kirim satu permintaan, tunggu jawabannya; kabar di sela dicetak."""
        self.id += 1
        msg = {"id": self.id, "perintah": perintah}
        # Perintah tanpa data tidak punya kunci `data` (PROTOKOL.md).
        if data is not None:
            msg["data"] = data
        self.s.sendall((json.dumps(msg, ensure_ascii=False) + "\n").encode("utf-8"))
        while True:
            p = self.baca()
            if p is None:
                gagal(f"sambungan ditutup daemon sebelum menjawab {perintah}")
            if p.get("id") != self.id:
                continue
            for w in p.get("peringatan") or []:
                print(f"  [peringatan {perintah}] {teks_pesan(w)}", file=sys.stderr)
            if p.get("status") == "ok":
                return p.get("hasil")
            gagal(f"{perintah} ditolak: {json.dumps(p.get('galat'), ensure_ascii=False)}")


def sambung(jalur, versi):
    k = Klien(jalur)
    h = k.minta("halo", {"versi_ui": versi, "protokol": PROTOKOL})
    print(f"halo: {json.dumps(h, ensure_ascii=False)}")
    return k, h


def versi_tuple(v):
    hasil = []
    for b in str(v).split("."):
        try:
            hasil.append(int(b))
        except ValueError:
            hasil.append(0)
    return tuple(hasil)


def pilih(paket, jenis):
    """Paket `jenis` dengan versi tertinggi; nilai simpan seperti
    `BinPackage::nilai_simpan` (jalur bila nama foldernya kembar)."""
    calon = [p for p in paket if p.get("kind") == jenis]
    if not calon:
        return None
    p = max(calon, key=lambda x: versi_tuple(x.get("version", "")))
    return p.get("path") if p.get("kembar") else p.get("id")


def nyalakan(jalur, akar, www, versi, port_http):
    k, h = sambung(jalur, versi)
    akar_daemon = h.get("akar") or ""
    if akar_daemon and os.path.realpath(akar_daemon) != os.path.realpath(akar):
        gagal(f"daemon memakai akar {akar_daemon}, bukan {akar}")

    # Beranda dimatikan supaya "/" melayani www (index.html uji), hosts tidak
    # disentuh (uji tanpa hak admin), situs otomatis tidak dibuat.
    k.minta("ubah_setelan", {"perubahan": {
        "beranda_di_akar": False,
        "manage_hosts": False,
        "auto_vhost": False,
    }})

    k.minta("muat_ulang")
    paket = k.minta("paket") or []
    for p in paket:
        print(f"paket: {p.get('kind')} {p.get('id')} {p.get('version')} -> {p.get('path')}")
    php = pilih(paket, "Php")
    apache = pilih(paket, "Apache")
    if not php or not apache:
        gagal("daemon tidak menemukan paket PHP dan/atau Apache Homebrew (lihat daftar paket di atas)")

    # Format profiles/*.ini: lihat profile_store::ke_ini. Ditulis sebagai
    # profil terpisah ("asap") supaya profil seed bawaan (port 80) tidak dipakai.
    profiles = os.path.join(akar, "profiles")
    os.makedirs(profiles, exist_ok=True)
    isi = "\n".join([
        "; Profil uji asap macOS (daemon/mac/uji_asap.sh)",
        "[profil]",
        "nama=Uji asap",
        "web_server=apache",
        f"php={php}",
        f"apache={apache}",
        "nginx=",
        "mysql=",
        f"port_http={port_http}",
        # HTTPS dan MySQL tidak dinyalakan uji ini; tetap port tinggi
        # supaya tidak ada yang butuh hak khusus.
        f"port_https={PORT_HTTPS}",
        f"port_mysql={PORT_MYSQL}",
        f"folder_proyek={www}",
        "akhiran_situs=test",
        "catatan=",
        "",
        "[php]",
        "ekstensi=",
        "",
    ])
    with open(os.path.join(profiles, "asap.ini"), "w", encoding="utf-8") as f:
        f.write(isi)
    print(f"profil asap: php={php} apache={apache} port_http={port_http}")

    k.minta("muat_ulang")
    k.minta("ganti_profil", {"file_name": "asap", "restart": False})
    k.minta("terapkan")
    k.minta("nyalakan_web")

    batas = time.monotonic() + 90
    while True:
        kd = k.minta("keadaan") or {}
        st = kd.get("status") or {}
        web = st.get("web")
        if kd.get("profil_aktif") not in (None, "", "asap"):
            gagal(f"profil aktif {kd.get('profil_aktif')}, bukan asap")
        if web == "Jalan":
            print(f"web Jalan (profil {kd.get('profil_aktif')})")
            break
        if web == "Gagal":
            gagal(f"web Gagal: {teks_pesan(st.get('galat_web'))}")
        if time.monotonic() > batas:
            gagal(f"web belum Jalan sesudah 90 detik (status {web})")
        time.sleep(1)
    k.tutup()


def keluar(jalur, versi):
    k, _ = sambung(jalur, versi)
    k.minta("keluar")
    # Sesudah jawaban `keluar`, daemon mematikan layanan lalu mengirim `pamit`
    # dan menutup sambungan.
    batas = time.monotonic() + 90
    while not k.pamit and time.monotonic() < batas:
        if k.baca() is None:
            break
    if not k.pamit:
        print("Catatan: kabar pamit tidak diterima sebelum sambungan ditutup.", file=sys.stderr)
    k.tutup()


def main(argv):
    if len(argv) >= 7 and argv[1] == "nyalakan":
        nyalakan(argv[2], argv[3], argv[4], argv[5], int(argv[6]))
    elif len(argv) >= 4 and argv[1] == "keluar":
        keluar(argv[2], argv[3])
    else:
        print(__doc__, file=sys.stderr)
        sys.exit(2)


if __name__ == "__main__":
    main(sys.argv)

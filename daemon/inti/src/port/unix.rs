//! Jalur macOS `port`: pemegang port lewat libproc, cadangan `bind`.
//!
//! libc menyediakan `proc_pidinfo`/`proc_pidfdinfo` tetapi belum struktur
//! `socket_fdinfo` dari `<sys/proc_info.h>`; strukturnya dideklarasikan di
//! sini, cukup sampai medan yang dibaca (`soi_kind`, `tcpsi_state`,
//! `insi_lport`). Bagian union `soi_proto` diberi cadangan lebih besar dari
//! anggota terbesarnya (`un_sockinfo`, 528 byte): kernel menolak buffer yang
//! lebih kecil dari `sizeof(struct socket_fdinfo)`, sedangkan buffer yang
//! lebih besar tidak apa-apa.

use std::net::SocketAddr;

/// Pemegang port: PID dari libproc bila terbaca, 0 bila hanya ketahuan
/// lewat `bind` yang ditolak, `None` bila bebas.
pub(super) fn pemegang(port: u16) -> Option<u32> {
    if let Some(pid) = cari_libproc(port) {
        return Some(pid);
    }
    terpakai_menurut_bind(port).then_some(0)
}

/// Coba bind di alamat loopback dan wildcard (IPv4 dan IPv6), dengan
/// SO_REUSEADDR seperti listener std: soket TIME_WAIT tidak membuatnya gagal,
/// hanya listener sungguhan di alamat yang sama. EACCES dan galat lain
/// bukan bukti terpakai.
fn terpakai_menurut_bind(port: u16) -> bool {
    let alamat: [SocketAddr; 4] = [
        ([127, 0, 0, 1], port).into(),
        ([0, 0, 0, 0], port).into(),
        (std::net::Ipv6Addr::LOCALHOST, port).into(),
        (std::net::Ipv6Addr::UNSPECIFIED, port).into(),
    ];
    alamat.iter().any(|a| bind_ditolak(a) == Some(libc::EADDRINUSE))
}

/// macOS: `bind` SAJA, tanpa `listen`. `TcpListener::bind` ikut memanggil
/// `listen`, dan pada mesin ber-Firewall Aplikasi menyala, listen di alamat
/// wildcard dari biner tanpa tanda tangan resmi bisa memunculkan dialog
/// "terima sambungan masuk?" - untuk pemeriksaan port yang sering ini.
/// Penolakan karena alamat terpakai datang dari `bind` itu sendiri
/// (in_pcbbind), jadi hasilnya sama. Kode errno bila ditolak, None bila
/// berhasil atau soket tak bisa dibuat.
#[cfg(target_os = "macos")]
fn bind_ditolak(a: &SocketAddr) -> Option<i32> {
    use std::mem::size_of;
    let (domain, ukuran) = match a {
        SocketAddr::V4(_) => (libc::AF_INET, size_of::<libc::sockaddr_in>()),
        SocketAddr::V6(_) => (libc::AF_INET6, size_of::<libc::sockaddr_in6>()),
    };
    // SAFETY: deskriptor milik kita dan selalu ditutup; struktur alamat
    // dinolkan lalu diisi sesuai <netinet/in.h> (sin_len ada di BSD).
    unsafe {
        let fd = libc::socket(domain, libc::SOCK_STREAM, 0);
        if fd < 0 {
            return None;
        }
        let satu: libc::c_int = 1;
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_REUSEADDR,
            (&satu as *const libc::c_int).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        );
        let r = match a {
            SocketAddr::V4(v4) => {
                let mut sin: libc::sockaddr_in = std::mem::zeroed();
                sin.sin_len = ukuran as u8;
                sin.sin_family = libc::AF_INET as libc::sa_family_t;
                sin.sin_port = v4.port().to_be();
                sin.sin_addr.s_addr = u32::from_ne_bytes(v4.ip().octets());
                libc::bind(fd, (&sin as *const libc::sockaddr_in).cast(), ukuran as libc::socklen_t)
            }
            SocketAddr::V6(v6) => {
                let mut sin6: libc::sockaddr_in6 = std::mem::zeroed();
                sin6.sin6_len = ukuran as u8;
                sin6.sin6_family = libc::AF_INET6 as libc::sa_family_t;
                sin6.sin6_port = v6.port().to_be();
                sin6.sin6_addr.s6_addr = v6.ip().octets();
                libc::bind(fd, (&sin6 as *const libc::sockaddr_in6).cast(), ukuran as libc::socklen_t)
            }
        };
        let galat = (r != 0).then(|| std::io::Error::last_os_error().raw_os_error()).flatten();
        libc::close(fd);
        galat
    }
}

/// Unix lain: listener std (bind + listen), cukup untuk mengenali AddrInUse.
#[cfg(not(target_os = "macos"))]
fn bind_ditolak(a: &SocketAddr) -> Option<i32> {
    match std::net::TcpListener::bind(a) {
        Ok(_) => None,
        Err(e) => e.raw_os_error(),
    }
}

#[cfg(target_os = "macos")]
mod ffi {
    #![allow(non_camel_case_types, dead_code)]

    pub const PROC_PIDFDSOCKETINFO: libc::c_int = 3;
    pub const SOCKINFO_TCP: libc::c_int = 2;
    pub const TSI_S_LISTEN: libc::c_int = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct proc_fileinfo {
        pub fi_openflags: u32,
        pub fi_status: u32,
        pub fi_offset: libc::off_t,
        pub fi_type: i32,
        pub fi_guardflags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct sockbuf_info {
        pub sbi_cc: u32,
        pub sbi_hiwat: u32,
        pub sbi_mbcnt: u32,
        pub sbi_mbmax: u32,
        pub sbi_lowat: u32,
        pub sbi_flags: libc::c_short,
        pub sbi_timeo: libc::c_short,
    }

    /// `union { struct in4in6_addr; struct in6_addr; }` - 16 byte, rata 4.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct alamat_46 {
        pub isi: [u32; 4],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct insi_v6 {
        pub in6_hlim: u8,
        pub in6_cksum: libc::c_int,
        pub in6_ifindex: libc::c_ushort,
        pub in6_hops: libc::c_short,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct in_sockinfo {
        pub insi_fport: libc::c_int,
        /// Port lokal, urutan byte jaringan.
        pub insi_lport: libc::c_int,
        pub insi_gencnt: u64,
        pub insi_flags: u32,
        pub insi_flow: u32,
        pub insi_vflag: u8,
        pub insi_ip_ttl: u8,
        pub rfu_1: u32,
        pub insi_faddr: alamat_46,
        pub insi_laddr: alamat_46,
        pub insi_v4_tos: u8,
        pub insi_v6: insi_v6,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct tcp_sockinfo {
        pub tcpsi_ini: in_sockinfo,
        pub tcpsi_state: libc::c_int,
        pub tcpsi_timer: [libc::c_int; 4],
        pub tcpsi_mss: libc::c_int,
        pub tcpsi_flags: u32,
        pub rfu_1: u32,
        pub tcpsi_tp: u64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub union soi_proto {
        pub pri_tcp: tcp_sockinfo,
        /// Cadangan: anggota terbesar union aslinya 528 byte.
        pub cadangan: [u64; 128],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct socket_info {
        pub soi_stat: libc::vinfo_stat,
        pub soi_so: u64,
        pub soi_pcb: u64,
        pub soi_type: libc::c_int,
        pub soi_protocol: libc::c_int,
        pub soi_family: libc::c_int,
        pub soi_options: libc::c_short,
        pub soi_linger: libc::c_short,
        pub soi_state: libc::c_short,
        pub soi_qlen: libc::c_short,
        pub soi_incqlen: libc::c_short,
        pub soi_qlimit: libc::c_short,
        pub soi_timeo: libc::c_short,
        pub soi_error: libc::c_ushort,
        pub soi_oobmark: u32,
        pub soi_rcv: sockbuf_info,
        pub soi_snd: sockbuf_info,
        pub soi_kind: libc::c_int,
        pub rfu_1: u32,
        pub soi_proto: soi_proto,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct socket_fdinfo {
        pub pfi: proc_fileinfo,
        pub psi: socket_info,
    }
}

/// Semua PID yang terbaca.
#[cfg(target_os = "macos")]
fn semua_pid() -> Vec<libc::pid_t> {
    // SAFETY: lihat process_job/unix.rs `potret` - pola yang sama.
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if n <= 0 {
        return Vec::new();
    }
    let mut pids: Vec<libc::pid_t> = vec![0; n as usize + 64];
    let ukuran = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), ukuran) };
    if n <= 0 {
        return Vec::new();
    }
    pids.truncate((n as usize).min(pids.len()));
    pids.retain(|p| *p > 0);
    pids
}

/// Deskriptor soket milik `pid`. Kosong untuk proses yang tak boleh dibaca.
#[cfg(target_os = "macos")]
fn fd_soket(pid: libc::pid_t) -> Vec<i32> {
    // Panggilan pertama tanpa buffer mengembalikan perkiraan ukuran (byte).
    let perlu = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if perlu <= 0 {
        return Vec::new();
    }
    let satu = std::mem::size_of::<libc::proc_fdinfo>();
    let mut buf: Vec<libc::proc_fdinfo> = vec![libc::proc_fdinfo { proc_fd: 0, proc_fdtype: 0 }; perlu as usize / satu + 16];
    let ukuran = (buf.len() * satu) as libc::c_int;
    // SAFETY: buffer milik kita, ukurannya dalam byte.
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, buf.as_mut_ptr().cast(), ukuran) };
    if n <= 0 {
        return Vec::new();
    }
    buf.truncate((n as usize / satu).min(buf.len()));
    buf.into_iter().filter(|f| f.proc_fdtype == libc::PROX_FDTYPE_SOCKET as u32).map(|f| f.proc_fd).collect()
}

/// Port TCP yang sedang didengar lewat deskriptor itu, bila memang listener.
#[cfg(target_os = "macos")]
fn port_dengar(pid: libc::pid_t, fd: i32) -> Option<u16> {
    let mut info: ffi::socket_fdinfo = unsafe { std::mem::zeroed() };
    let ukuran = std::mem::size_of::<ffi::socket_fdinfo>() as libc::c_int;
    // SAFETY: buffer milik kita, ukurannya >= sizeof(struct socket_fdinfo).
    let r = unsafe {
        libc::proc_pidfdinfo(pid, fd, ffi::PROC_PIDFDSOCKETINFO, (&mut info as *mut ffi::socket_fdinfo).cast(), ukuran)
    };
    if r <= 0 || info.psi.soi_kind != ffi::SOCKINFO_TCP {
        return None;
    }
    // SAFETY: soi_kind == SOCKINFO_TCP berarti anggota union yang terisi pri_tcp.
    let tcp = unsafe { info.psi.soi_proto.pri_tcp };
    if tcp.tcpsi_state != ffi::TSI_S_LISTEN {
        return None;
    }
    Some(u16::from_be(tcp.tcpsi_ini.insi_lport as u16))
}

/// Apakah `pid` memegang soket yang mendengarkan `port`.
#[cfg(target_os = "macos")]
fn memegang(pid: libc::pid_t, port: u16) -> bool {
    fd_soket(pid).into_iter().any(|fd| port_dengar(pid, fd) == Some(port))
}

/// PID induk (`PROC_PIDT_SHORTBSDINFO`, terbaca juga untuk proses pengguna
/// lain); `None` bila tak terbaca.
#[cfg(target_os = "macos")]
fn induk(pid: libc::pid_t) -> Option<libc::pid_t> {
    let mut i: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let ukuran = std::mem::size_of::<libc::proc_bsdshortinfo>() as libc::c_int;
    // SAFETY: buffer milik kita dengan ukuran tepat.
    let r = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDT_SHORTBSDINFO, 0, (&mut i as *mut libc::proc_bsdshortinfo).cast(), ukuran) };
    (r == ukuran).then_some(i.pbsi_ppid as libc::pid_t)
}

/// Pemegang port yang paling atas. httpd prefork, nginx (master + worker),
/// dan php-cgi dengan `PHP_FCGI_CHILDREN` mewariskan soket listen ke semua
/// anaknya, dan XNU menaruh proses terbaru di depan daftar
/// `proc_listallpids` - yang ketemu pertama hampir selalu worker. Membunuh
/// worker tidak membebaskan port (master melahirkan penggantinya), jadi
/// dari pemegang pertama kita naik ke induknya selama induk itu juga
/// memegang port yang sama: hasilnya master.
#[cfg(target_os = "macos")]
fn cari_libproc(port: u16) -> Option<u32> {
    // Proses sendiri dulu (paling murah dan paling sering dalam uji).
    let diri = std::process::id() as libc::pid_t;
    let mut pids = semua_pid();
    if let Some(i) = pids.iter().position(|p| *p == diri) {
        pids.swap(0, i);
    }
    let mut pid = pids.into_iter().find(|pid| memegang(*pid, port))?;
    // Batas langkah: jaring bila tabel proses berubah di tengah jalan.
    for _ in 0..16 {
        match induk(pid) {
            Some(i) if i > 1 && i != pid && memegang(i, port) => pid = i,
            _ => break,
        }
    }
    Some(pid as u32)
}

#[cfg(not(target_os = "macos"))]
fn cari_libproc(_port: u16) -> Option<u32> {
    None
}

/// Jalur exe sebuah proses (`proc_pidpath`); "" bila tak terbaca.
#[cfg(target_os = "macos")]
pub(crate) fn jalur_proses(pid: u32) -> String {
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: buffer milik kita sepanjang PROC_PIDPATHINFO_MAXSIZE.
    let n = unsafe { libc::proc_pidpath(pid as libc::c_int, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return String::new();
    }
    buf.truncate(n as usize);
    String::from_utf8_lossy(&buf).into_owned()
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn jalur_proses(_pid: u32) -> String {
    String::new()
}

/// Nama proses (`proc_name`, nama pendek seperti di Monitor Aktivitas);
/// cadangannya nama berkas dari jalur exe.
#[cfg(target_os = "macos")]
pub(super) fn nama_proses(pid: u32) -> String {
    let mut buf = [0u8; 256];
    // SAFETY: buffer milik kita.
    let n = unsafe { libc::proc_name(pid as libc::c_int, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n > 0 {
        return String::from_utf8_lossy(&buf[..n as usize]).into_owned();
    }
    let j = jalur_proses(pid);
    std::path::Path::new(&j).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

#[cfg(not(target_os = "macos"))]
pub(super) fn nama_proses(_pid: u32) -> String {
    String::new()
}

#[cfg(all(test, target_os = "macos"))]
mod uji {
    use super::*;
    use std::net::TcpListener;

    /// Ukuran yang diharapkan kernel; bila berubah, deklarasi di atas salah.
    #[test]
    fn ukuran_struktur_sesuai_header() {
        assert_eq!(std::mem::size_of::<ffi::proc_fileinfo>(), 24);
        assert_eq!(std::mem::size_of::<ffi::sockbuf_info>(), 24);
        assert_eq!(std::mem::size_of::<ffi::in_sockinfo>(), 80);
        assert_eq!(std::mem::size_of::<libc::vinfo_stat>(), 136);
        assert_eq!(std::mem::size_of::<ffi::tcp_sockinfo>(), 120);
        // Letak medan yang dibaca, menurut <sys/proc_info.h>.
        assert_eq!(std::mem::offset_of!(ffi::socket_info, soi_kind), 232);
        assert_eq!(std::mem::offset_of!(ffi::socket_info, soi_proto), 240);
        assert_eq!(std::mem::offset_of!(ffi::socket_fdinfo, psi), 24);
        assert_eq!(std::mem::offset_of!(ffi::in_sockinfo, insi_lport), 4);
        assert_eq!(std::mem::offset_of!(ffi::tcp_sockinfo, tcpsi_state), 80);
    }

    /// Cadangan bind: listener di alamat yang sama ditolak AddrInUse, port
    /// yang sudah dilepas bebas lagi, juga untuk IPv6.
    #[test]
    fn bind_saja_mengenali_alamat_terpakai() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        assert_eq!(bind_ditolak(&a), Some(libc::EADDRINUSE));
        drop(l);
        assert_eq!(bind_ditolak(&a), None);
        assert!(!terpakai_menurut_bind(a.port()));
        if let Ok(l6) = TcpListener::bind("[::1]:0") {
            let a6 = l6.local_addr().unwrap();
            assert!(terpakai_menurut_bind(a6.port()));
            assert_eq!(super::pemegang(a6.port()), Some(std::process::id()));
        }
    }

    #[test]
    fn listener_terbaca_lewat_libproc() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert_eq!(cari_libproc(port), Some(std::process::id()));
        assert!(terpakai_menurut_bind(port));
    }

    /// Soket listen yang diwariskan ke anak (pola master + worker): yang
    /// dilaporkan induknya, bukan worker yang lahir belakangan.
    #[test]
    fn pemegang_warisan_dilaporkan_induknya() {
        use std::process::{Command, Stdio};
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        // Soket jadi stdout sh; `sleep` mewarisinya. Salinan kita ikut
        // dilepas (dipindah ke Stdio), jadi hanya sh dan sleep pemegangnya.
        let keluar = Stdio::from(std::os::fd::OwnedFd::from(l));
        let mut anak = Command::new("/bin/sh")
            .args(["-c", "sleep 30 & wait"])
            .stdin(Stdio::null())
            .stdout(keluar)
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mulai = std::time::Instant::now();
        while crate::process_job::anak_dari(anak.id()).is_empty() && mulai.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let worker = crate::process_job::anak_dari(anak.id());
        assert!(!worker.is_empty(), "sleep tidak lahir");
        assert!(memegang(worker[0] as libc::pid_t, port), "worker tidak mewarisi soket");
        assert_eq!(cari_libproc(port), Some(anak.id()));
        crate::process_job::bunuh_pohon(anak.id());
        let _ = anak.wait();
    }
}

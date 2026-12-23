using System;
using System.Collections.Generic;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;

namespace Phoron.Core
{
    /// <summary>
    /// Alamat IPv4 komputer ini di jaringan, untuk membuka situs dari perangkat lain.
    ///
    /// Yang dicari alamat yang bisa dijangkau HP di jaringan yang sama. Mesin
    /// pengembang lazimnya punya beberapa: adaptor VirtualBox dan Hyper-V juga
    /// "Up" dan ber-IP, tapi hanya terlihat dari komputer ini. Pembedanya
    /// gateway - adaptor maya semacam itu tidak punya.
    /// </summary>
    public static class JaringanLokal
    {
        public class Adaptor
        {
            public bool Hidup;
            public NetworkInterfaceType Jenis;
            public List<string> Ip = new List<string>();
            public List<string> Gateway = new List<string>();
        }

        /// <summary>Kosong bila tidak tersambung. Bisa memakan puluhan milidetik: panggil di utas latar.</summary>
        public static List<string> Alamat()
        {
            try { return Pilih(Baca()); }
            catch (NetworkInformationException) { return new List<string>(); }
        }

        /// <summary>Kabel dan Wi-Fi didahulukan dari jenis lain (VPN, modem); selebihnya urutan Windows.</summary>
        public static List<string> Pilih(IEnumerable<Adaptor> semua)
        {
            return semua
                .Where(a => a.Hidup && a.Jenis != NetworkInterfaceType.Loopback && a.Gateway.Any(g => g != "0.0.0.0"))
                .OrderBy(a => a.Jenis == NetworkInterfaceType.Ethernet || a.Jenis == NetworkInterfaceType.GigabitEthernet
                              || a.Jenis == NetworkInterfaceType.Wireless80211 ? 0 : 1)
                // 169.254.x.x: alamat darurat Windows saat DHCP tidak menjawab.
                .SelectMany(a => a.Ip.Where(ip => !ip.StartsWith("169.254.", StringComparison.Ordinal)))
                .Distinct()
                .ToList();
        }

        /// <summary>Alamat untuk diketik di HP. Port 80 tidak ditulis.</summary>
        public static string Url(string ip, int portHttp)
        {
            return "http://" + ip + (portHttp == 80 ? "" : ":" + portHttp);
        }

        static List<Adaptor> Baca()
        {
            var hasil = new List<Adaptor>();
            foreach (var n in NetworkInterface.GetAllNetworkInterfaces())
            {
                try
                {
                    var p = n.GetIPProperties();
                    hasil.Add(new Adaptor
                    {
                        Hidup = n.OperationalStatus == OperationalStatus.Up,
                        Jenis = n.NetworkInterfaceType,
                        Ip = V4(p.UnicastAddresses.Select(u => u.Address)),
                        Gateway = V4(p.GatewayAddresses.Select(g => g.Address)),
                    });
                }
                catch (NetworkInformationException) { }   // adaptor dicabut selagi dibaca
            }
            return hasil;
        }

        static List<string> V4(IEnumerable<IPAddress> alamat)
        {
            return alamat.Where(a => a != null && a.AddressFamily == AddressFamily.InterNetwork)
                         .Select(a => a.ToString()).ToList();
        }
    }
}

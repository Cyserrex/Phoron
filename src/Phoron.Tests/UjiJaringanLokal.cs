using System.Collections.Generic;
using System.Linq;
using System.Net.NetworkInformation;
using Phoron.Core;

namespace Phoron.Tests
{
    public static partial class Program
    {
        /// <summary>
        /// Alamat yang ditawarkan ke HP harus alamat yang memang terjangkau dari
        /// sana, bukan milik adaptor VirtualBox atau Hyper-V.
        /// </summary>
        static void UjiJaringanLokal()
        {
            Bagian("Alamat IP di jaringan");

            var virtualBox = Adaptor(NetworkInterfaceType.Ethernet, "192.168.56.1", null);
            var hyperV = Adaptor(NetworkInterfaceType.Ethernet, "172.28.176.1", null);
            var kabel = Adaptor(NetworkInterfaceType.Ethernet, "10.21.2.51", "10.21.2.1");
            var wifi = Adaptor(NetworkInterfaceType.Wireless80211, "192.168.1.7", "192.168.1.1");
            var vpn = Adaptor(NetworkInterfaceType.Ppp, "10.8.0.2", "10.8.0.1");
            var mati = Adaptor(NetworkInterfaceType.Wireless80211, "192.168.1.9", "192.168.1.1");
            mati.Hidup = false;
            var darurat = Adaptor(NetworkInterfaceType.Ethernet, "169.254.29.151", "10.0.0.1");
            var gatewayKosong = Adaptor(NetworkInterfaceType.Ethernet, "10.9.9.9", "0.0.0.0");

            SamaAlamat("Adaptor maya tanpa gateway tidak ditawarkan", "10.21.2.51", virtualBox, hyperV, kabel);
            SamaAlamat("Adaptor mati, 169.254, dan gateway kosong dilewati", "", mati, darurat, gatewayKosong);
            SamaAlamat("Kabel dan Wi-Fi didahulukan dari VPN", "192.168.1.7,10.8.0.2", vpn, wifi);
            SamaAlamat("Tanpa jaringan: kosong", "");

            Ok("Port 80 tidak ditulis di alamat", JaringanLokal.Url("10.21.2.51", 80) == "http://10.21.2.51");
            Ok("Port lain ditulis di alamat", JaringanLokal.Url("10.21.2.51", 8080) == "http://10.21.2.51:8080");
        }

        static JaringanLokal.Adaptor Adaptor(NetworkInterfaceType jenis, string ip, string gateway)
        {
            return new JaringanLokal.Adaptor
            {
                Hidup = true,
                Jenis = jenis,
                Ip = new List<string> { ip },
                Gateway = gateway == null ? new List<string>() : new List<string> { gateway },
            };
        }

        static void SamaAlamat(string nama, string harap, params JaringanLokal.Adaptor[] semua)
        {
            var dapat = string.Join(",", JaringanLokal.Pilih(semua).ToArray());
            Ok(nama, dapat == harap, dapat);
        }
    }
}

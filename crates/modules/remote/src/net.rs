//! The networks this computer is in right now. Nobody else is answered: neither other private networks that a router or a
//! VPN leads to, nor the internet.

use std::net::{IpAddr, SocketAddr};

/// An address this computer has in a network around it.
#[derive(Debug, Clone, PartialEq)]
pub struct Own {
    pub ip: IpAddr,
    /// How many of its first bits name the network.
    pub prefix: u32,
    /// Number of the interface. An address like fe80::1 exists once on each.
    pub on: u32,
}

impl Own {
    fn covers(&self, other: IpAddr) -> bool {
        let alike = match (self.ip, other) {
            (IpAddr::V4(a), IpAddr::V4(b)) => (a.to_bits() ^ b.to_bits()).leading_zeros(),
            (IpAddr::V6(a), IpAddr::V6(b)) => (a.to_bits() ^ b.to_bits()).leading_zeros(),
            _ => return false,
        };
        self.prefix > 0 && alike >= self.prefix
    }
}

/// Whether whoever has reached the address `here` is in that very network, or on this computer itself.
pub fn is_near(here: SocketAddr, there: SocketAddr, own: &[Own]) -> bool {
    // On one socket for both kinds an IPv4 address arrives in the clothes of an IPv6 one.
    let (at, from) = (here.ip().to_canonical(), there.ip().to_canonical());
    if from.is_loopback() || at.is_loopback() {
        return from.is_loopback() && at.is_loopback();
    }
    // At home every IPv4 address is a private one. Any other is the internet, whatever the mask says.
    if matches!(from, IpAddr::V4(v) if !v.is_private() && !v.is_link_local()) {
        return false;
    }
    let same_link = |ip: IpAddr, seen: SocketAddr, on: u32| match (ip, seen) {
        (IpAddr::V6(v), SocketAddr::V6(s)) if v.is_unicast_link_local() => s.scope_id() == on,
        _ => true,
    };
    let reached = own.iter().filter(|o| o.ip == at && same_link(at, here, o.on));
    reached.into_iter().any(|o| same_link(from, there, o.on) && own.iter().any(|n| n.on == o.on && n.covers(from)))
}

/// Interfaces of macOS that lead to a network around the computer. Those of a VPN are called otherwise, also where they
/// pretend to be Ethernet.
#[cfg(target_os = "macos")]
fn is_real(name: &str) -> bool {
    ["en", "bridge", "ap", "bond", "vlan"]
        .iter()
        .any(|kind| name.strip_prefix(kind).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
}
#[cfg(all(unix, not(target_os = "macos")))]
fn is_real(_: &str) -> bool {
    true
}

#[cfg(all(unix, not(any(target_os = "ios", target_os = "android"))))]
pub fn own() -> Vec<Own> {
    use libc::{AF_INET, AF_INET6, IFF_BROADCAST, IFF_LOOPBACK, IFF_POINTOPOINT, IFF_UP};
    use std::net::{Ipv4Addr, Ipv6Addr};
    /// # Safety
    /// Null, or a socket address as large as its family says.
    unsafe fn read(a: *const libc::sockaddr) -> Option<IpAddr> {
        // SAFETY: as promised above.
        unsafe {
            match i32::from(a.as_ref()?.sa_family) {
                AF_INET => Some(Ipv4Addr::from(u32::from_be((*a.cast::<libc::sockaddr_in>()).sin_addr.s_addr)).into()),
                AF_INET6 => {
                    let mut b = (*a.cast::<libc::sockaddr_in6>()).sin6_addr.s6_addr;
                    // BSD hides the number of the interface in here.
                    if b[0] == 0xfe && b[1] & 0xc0 == 0x80 {
                        (b[2], b[3]) = (0, 0);
                    }
                    Some(Ipv6Addr::from(b).into())
                }
                _ => None,
            }
        }
    }
    let mut out = Vec::new();
    let mut first: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: the list is walked while it is alive and freed once.
    unsafe {
        if libc::getifaddrs(&mut first) != 0 {
            return out;
        }
        let mut at = first;
        while let Some(i) = at.as_ref() {
            at = i.ifa_next;
            let is = |flag: i32| i.ifa_flags & flag.cast_unsigned() != 0;
            let name = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy();
            if !is(IFF_UP) || !is(IFF_BROADCAST) || is(IFF_POINTOPOINT) || is(IFF_LOOPBACK) || !is_real(&name) {
                continue;
            }
            let prefix = match read(i.ifa_netmask) {
                Some(IpAddr::V4(m)) => m.to_bits().leading_ones(),
                Some(IpAddr::V6(m)) => m.to_bits().leading_ones(),
                None => continue,
            };
            out.extend(read(i.ifa_addr).map(|ip| Own { ip, prefix, on: libc::if_nametoindex(i.ifa_name) }));
        }
        libc::freeifaddrs(first);
    }
    out
}

/// Ethernet and Wi-Fi. What most VPNs make is of another type; one that calls itself Ethernet cannot be told apart. IPv4
/// only, as there is nothing else to be reached by on Windows.
#[cfg(windows)]
pub fn own() -> Vec<Own> {
    use std::net::Ipv4Addr;
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
        IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut out = Vec::new();
    let mut size = 16 * 1024;
    for _ in 0..3 {
        // The records in it have to begin at a multiple of eight.
        let mut room = vec![0_u64; (size as usize).div_ceil(8)];
        let first = room.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: the room is as large as it says, and the list in it is walked while it is alive.
        unsafe {
            let said = GetAdaptersAddresses(u32::from(AF_INET.0), flags, None, Some(first), &mut size);
            if said == ERROR_BUFFER_OVERFLOW.0 {
                continue;
            }
            if said != NO_ERROR.0 {
                break;
            }
            let mut at = first.cast_const();
            while let Some(a) = at.as_ref() {
                at = a.Next;
                if a.OperStatus != IfOperStatusUp || ![IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211].contains(&a.IfType) {
                    continue;
                }
                let mut next = a.FirstUnicastAddress.cast_const();
                while let Some(u) = next.as_ref() {
                    next = u.Next;
                    if let Some(s) = u.Address.lpSockaddr.cast::<SOCKADDR_IN>().as_ref() {
                        let ip = Ipv4Addr::from(u32::from_be(s.sin_addr.S_un.S_addr)).into();
                        let on = a.Anonymous1.Anonymous.IfIndex;
                        out.push(Own { ip, prefix: u32::from(u.OnLinkPrefixLength), on });
                    }
                }
            }
        }
        break;
    }
    out
}

/// A phone never waits for anybody.
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn own() -> Vec<Own> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> SocketAddr {
        text.parse().unwrap()
    }
    fn net(ip: &str, prefix: u32, on: u32) -> Own {
        Own { ip: ip.parse().unwrap(), prefix, on }
    }

    #[test]
    fn only_the_network_it_is_in() {
        // Wi-Fi at home with both kinds of address, and a cable to something else.
        let own = [
            net("192.168.0.7", 24, 4),
            net("fe80::7", 64, 4),
            net("2001:db8:1:2::7", 64, 4),
            net("172.20.10.2", 28, 9),
            net("fe80::9", 64, 9),
        ];
        let near = |here: &str, there: &str| is_near(at(here), at(there), &own);
        for (here, there) in [
            ("192.168.0.7:1", "192.168.0.200:2"),
            ("172.20.10.2:1", "172.20.10.1:2"),
            // The way it looks on a socket for both.
            ("[::ffff:192.168.0.7]:1", "[::ffff:192.168.0.200]:2"),
            ("[fe80::7%4]:1", "[fe80::200%4]:2"),
            ("[2001:db8:1:2::7]:1", "[2001:db8:1:2::200]:2"),
            // This computer itself.
            ("127.0.0.1:1", "127.0.0.1:2"),
            ("[::1]:1", "[::1]:2"),
            ("[::ffff:127.0.0.1]:1", "[::ffff:127.0.0.1]:2"),
            ("192.168.0.7:1", "192.168.0.7:2"),
        ] {
            assert!(near(here, there), "{here} {there}");
        }
        for (here, there) in [
            // Private as well, but behind a router or a VPN.
            ("192.168.0.7:1", "192.168.1.200:2"),
            ("192.168.0.7:1", "10.1.2.3:2"),
            ("172.20.10.2:1", "172.20.10.20:2"),
            ("[::ffff:192.168.0.7]:1", "[::ffff:10.8.0.6]:2"),
            ("[fe80::7%4]:1", "[fd00::1]:2"),
            ("[2001:db8:1:2::7]:1", "[2001:db8:1:3::200]:2"),
            // Reached at an address that belongs to no network around, such as that of a VPN, by its neighbour there.
            ("10.8.0.5:1", "10.8.0.6:2"),
            ("100.101.102.103:1", "100.101.102.104:2"),
            ("[fd7a:115c::5]:1", "[fd7a:115c::6]:2"),
            // In the other of the two networks.
            ("192.168.0.7:1", "172.20.10.1:2"),
            ("[fe80::7%4]:1", "[fe80::200%9]:2"),
            ("[fe80::7%9]:1", "[fe80::200%9]:2"),
            ("192.168.0.7:1", "8.8.8.8:2"),
            ("[2001:db8:1:2::7]:1", "[2001:4860:4860::8888]:2"),
            ("192.168.0.7:1", "127.0.0.1:2"),
        ] {
            assert!(!near(here, there), "{here} {there}");
        }
        // A mask that covers the whole world, and a computer in no network at all.
        assert!(!is_near(at("192.168.0.7:1"), at("10.1.2.3:2"), &[net("192.168.0.7", 0, 4)]));
        assert!(!is_near(at("8.8.4.4:1"), at("8.8.8.8:2"), &[net("8.8.4.4", 8, 4)]));
        assert!(!is_near(at("192.168.0.7:1"), at("192.168.0.8:2"), &[]));
    }

    /// Looks at this computer only; nothing is sent.
    #[test]
    fn the_real_list_has_no_tunnels() {
        let own = own();
        for o in &own {
            assert!(!o.ip.is_loopback() && o.prefix > 0 && o.on > 0, "{o:?}");
            let me = match o.ip {
                IpAddr::V6(v) => std::net::SocketAddrV6::new(v, 1, 0, o.on).into(),
                ip => SocketAddr::new(ip, 1),
            };
            let private = !matches!(o.ip, IpAddr::V4(v) if !v.is_private() && !v.is_link_local());
            assert_eq!(is_near(me, me, &own), private, "{o:?}");
        }
        println!("networks: {}", own.len());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_vpn_is_known_by_its_name() {
        assert!(["en0", "en12", "bridge100", "ap1"].into_iter().all(is_real));
        for other in ["utun4", "ipsec0", "ppp0", "tap0", "feth1234", "awdl0", "llw0", "lo0", "en", "enx"] {
            assert!(!is_real(other), "{other}");
        }
    }
}

//! What a phone does in the network while nothing is seen of it. When somebody opens the list of its mirroring it asks
//! everybody for receivers: from that this app knows that the list is open, and presses nothing in it before that.

use socket2::{Domain, Protocol, Socket, Type};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};
use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::*;

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const PORT: u16 = 5353;

pub struct Ears(UdpSocket);
impl Ears {
    /// Others listen at the same place; nothing is taken from them, and nothing is said here.
    pub fn new() -> std::io::Result<Self> {
        let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        s.set_reuse_address(true)?;
        s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
        let s: UdpSocket = s.into();
        s.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED)?;
        // And in the network this computer makes itself, while it does.
        let _ = s.join_multicast_v4(&GROUP, &Ipv4Addr::new(192, 168, 137, 1));
        Ok(Self(s))
    }
    /// Whether that one asks for receivers within that time, or somebody in the network of this computer itself.
    pub fn wait(&self, of: IpAddr, time: Duration) -> Option<IpAddr> {
        let (began, mut b) = (Instant::now(), [0u8; 9000]);
        loop {
            let left = time.checked_sub(began.elapsed()).filter(|t| !t.is_zero())?;
            self.0.set_read_timeout(Some(left)).ok()?;
            let Ok((n, from)) = self.0.recv_from(&mut b) else { continue };
            if asks(&b[..n])
                && (from.ip() == of
                    || matches!(from.ip(), IpAddr::V4(v) if v.octets()[..3] == [192, 168, 137] && v.octets()[3] != 1))
            {
                return Some(from.ip());
            }
        }
    }
    /// What came until now does not count.
    pub fn forget(&self) {
        let _ = self.0.set_nonblocking(true);
        let mut b = [0u8; 9000];
        // One that is too long is an error and is gone as well.
        for _ in 0..500 {
            if self.0.recv_from(&mut b).is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock) {
                break;
            }
        }
        let _ = self.0.set_nonblocking(false);
    }
}
/// Tells for so long which questions about pairing others in the network ask: for whoever looks why a phone does not come.
pub fn overhear(time: Duration) {
    let Ok(e) = Ears::new() else { return eprintln!("near: cannot listen") };
    for i in crate::pad::own() {
        let _ = e.0.join_multicast_v4(&GROUP, &i);
    }
    let (began, mut b, mut told) = (Instant::now(), [0u8; 9000], std::collections::HashSet::new());
    while began.elapsed() < time {
        let _ = e.0.set_read_timeout(Some(Duration::from_millis(500)));
        let Ok((n, from)) = e.0.recv_from(&mut b) else { continue };
        let (d, has) = (&b[..n], |name: &[u8]| b[..n].windows(name.len()).any(|w| w == name));
        let IpAddr::V4(ip) = from.ip() else { continue };
        if crate::pad::own().contains(&ip) || d.len() < 12 {
            continue;
        }
        for name in [&b"pairable-host"[..], b"_remotepairing", b"_airplay", b"_companion-link", b"_apple-pairable"] {
            let ask = d[2] & 0x80 == 0;
            if has(name) && told.insert((ip, name, ask)) {
                let name = String::from_utf8_lossy(name);
                eprintln!("near: .{} {} {name}", ip.octets()[3], if ask { "asks for" } else { "tells of" });
            }
        }
    }
}
/// A question for receivers, and no answer of one.
fn asks(d: &[u8]) -> bool {
    let has = |name: &[u8]| d.windows(name.len()).any(|w| w == name);
    d.len() > 12 && d[2] & 0x80 == 0 && has(b"\x08_airplay") && has(b"\x05_raop")
}
/// The phone that shows itself at the receiver now.
pub fn shown() -> Option<IpAddr> {
    let pid = receiver()?;
    let mut size = 0u32;
    // SAFETY: the first call only tells the size; the second writes no more than it is told there is.
    unsafe {
        GetExtendedTcpTable(None, &mut size, false, 2, TCP_TABLE_OWNER_PID_ALL, 0);
        size += 2048;
        let mut b = vec![0u32; size as usize / 4 + 1];
        if GetExtendedTcpTable(Some(b.as_mut_ptr().cast()), &mut size, false, 2, TCP_TABLE_OWNER_PID_ALL, 0) != 0 {
            return None;
        }
        let many = (b[0] as usize).min((b.len() * 4 - 4) / size_of::<MIB_TCPROW_OWNER_PID>());
        let all = std::slice::from_raw_parts(b.as_ptr().add(1).cast::<MIB_TCPROW_OWNER_PID>(), many);
        // 5: the two are connected.
        all.iter()
            .filter(|r| r.dwOwningPid == pid && r.dwState == 5)
            .map(|r| Ipv4Addr::from(r.dwRemoteAddr.to_ne_bytes()))
            .find(|ip| !ip.is_loopback())
            .map(IpAddr::V4)
    }
}
fn receiver() -> Option<u32> {
    // SAFETY: a list that is ours and is closed again.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let (mut more, mut found) = (Process32FirstW(all, &mut p).is_ok(), None);
        while more && found.is_none() {
            let len = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&p.szExeFile[..len]).eq_ignore_ascii_case("uxplay-windows.exe") {
                found = Some(p.th32ProcessID);
            }
            more = Process32NextW(all, &mut p).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(all);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_for_receivers_is_told_from_an_answer_and_from_other_questions() {
        let mut d = vec![0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
        d.extend(b"\x08_airplay\x04_tcp\x05local\x00\x00\x0c\x00\x01\x05_raop\xc0\x15\x00\x0c\x00\x01");
        assert!(asks(&d));
        d[2] = 0x84;
        assert!(!asks(&d));
        let mut other = vec![0; 12];
        other.extend(b"\x0c_companion-l\x04_tcp\x05local\x00\x00\x0c\x00\x01");
        assert!(!asks(&other) && !asks(b""));
    }
}

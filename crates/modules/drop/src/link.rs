//! Who is there over a link of its own, such as the one Apple's devices make between each other. Much of what is said to all
//! gets lost there, so it is said again and again, and asked for again and again, which the usual ways do not do.

use crate::{at, Fault};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::net::{Ipv6Addr, SocketAddr, SocketAddrV6, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const KIND: &str = "_airdrop._tcp.local";
const ALL: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 0xfb);
const PORT: u16 = 5353;
const PTR: u16 = 12;
const TXT: u16 = 16;
const AAAA: u16 = 28;
const SRV: u16 = 33;
const NSEC: u16 = 47;

/// The link: its number in this computer, and the address this computer has there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Way {
    pub index: u32,
    pub own: Ipv6Addr,
}
fn socket(way: Way) -> Result<UdpSocket, Fault> {
    let s = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP)).map_err(at("network"))?;
    let set = || {
        // Windows listens there itself.
        s.set_reuse_address(true)?;
        s.set_only_v6(true)?;
        s.bind(&SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, PORT, 0, 0).into())?;
        s.join_multicast_v6(&ALL, way.index)?;
        s.set_multicast_if_v6(way.index)?;
        s.set_multicast_hops_v6(255)?;
        s.set_multicast_loop_v6(false)?;
        s.set_read_timeout(Some(Duration::from_millis(250)))
    };
    set().map_err(at("network"))?;
    Ok(s.into())
}
fn put_name(out: &mut Vec<u8>, name: &str) {
    for part in name.split('.').filter(|p| !p.is_empty()) {
        let part = &part.as_bytes()[..part.len().min(63)];
        out.push(part.len() as u8);
        out.extend_from_slice(part);
    }
    out.push(0);
}
fn put(out: &mut Vec<u8>, name: &str, kind: u16, long: u32, value: &[u8]) {
    put_name(out, name);
    out.extend_from_slice(&kind.to_be_bytes());
    // One that has only a single answer says so, and the old one is forgotten.
    out.extend_from_slice(&(if kind == PTR { 1u16 } else { 0x8001 }).to_be_bytes());
    out.extend_from_slice(&long.to_be_bytes());
    out.extend_from_slice(&(value.len() as u16).to_be_bytes());
    out.extend_from_slice(value);
}
/// All that is to be known of this computer, in one message. `long`: for how many seconds it counts, none to take it back.
fn about(id: &str, own: Ipv6Addr, port: u16, long: u32) -> Vec<u8> {
    let (name, host) = (format!("{id}.{KIND}"), format!("{id}.local"));
    let mut out = vec![0, 0, 0x84, 0, 0, 0, 0, 5, 0, 0, 0, 0];
    let named = |n: &str| {
        let mut b = Vec::new();
        put_name(&mut b, n);
        b
    };
    put(&mut out, KIND, PTR, long, &named(&name));
    let place = [&[0, 0, 0, 0][..], &port.to_be_bytes(), &named(&host)].concat();
    put(&mut out, &name, SRV, long.min(120), &place);
    put(&mut out, &name, TXT, long, b"\x0aflags=1019");
    put(&mut out, &host, AAAA, long.min(120), &own.octets());
    // That there is no address of the old kind, or they wait for one.
    put(&mut out, &host, NSEC, long.min(120), &[named(&host), vec![0, 6, 0, 0, 0, 8, 0, 1]].concat());
    out
}
fn question(all: &[(String, u16)]) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 0, 0, all.len() as u8, 0, 0, 0, 0, 0, 0];
    for (name, kind) in all {
        put_name(&mut out, name);
        out.extend_from_slice(&kind.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
    }
    out
}
fn two(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]))
}
/// The name that begins at `i`, in small letters, and where it ends.
fn name(b: &[u8], mut i: usize) -> Option<(String, usize)> {
    let (mut out, mut end) = (String::new(), None);
    for _ in 0..128 {
        let n = usize::from(*b.get(i)?);
        if n & 0xc0 == 0xc0 {
            end.get_or_insert(i + 2);
            i = (n & 0x3f) << 8 | usize::from(*b.get(i + 1)?);
        } else if n == 0 {
            return Some((out, end.unwrap_or(i + 1)));
        } else {
            if !out.is_empty() {
                out.push('.');
            }
            out.push_str(&String::from_utf8_lossy(b.get(i + 1..i + 1 + n)?).to_lowercase());
            i += 1 + n;
        }
    }
    None
}
/// What is asked for in a message, if it asks.
fn asked(b: &[u8]) -> Vec<String> {
    let mut all = Vec::new();
    if two(b, 2).is_none_or(|f| f & 0x8000 != 0) {
        return all;
    }
    let mut i = 12;
    for _ in 0..two(b, 4).unwrap_or(0) {
        let Some((n, end)) = name(b, i) else { break };
        all.push(n);
        i = end + 4;
    }
    all
}
#[derive(Debug, Default)]
struct Heard {
    /// By the name of the service: when it was said last.
    named: HashMap<String, Instant>,
    placed: HashMap<String, (String, u16, Ipv6Addr)>,
    hosts: HashMap<String, Ipv6Addr>,
}
impl Heard {
    fn take(&mut self, b: &[u8], from: Ipv6Addr) -> Option<()> {
        if two(b, 2)? & 0x8000 == 0 {
            return None;
        }
        let mut i = 12;
        for _ in 0..two(b, 4)? {
            i = name(b, i)?.1 + 4;
        }
        for _ in 0..u32::from(two(b, 6)?) + u32::from(two(b, 8)?) + u32::from(two(b, 10)?) {
            let (n, end) = name(b, i)?;
            let (kind, lives, long) = (two(b, end)?, b.get(end + 4..end + 8)? != [0; 4], usize::from(two(b, end + 8)?));
            let v = end + 10;
            let value = b.get(v..v + long)?;
            match kind {
                PTR if n == KIND => {
                    let who = name(b, v)?.0;
                    if lives {
                        self.named.insert(who, Instant::now());
                    } else {
                        self.named.remove(&who);
                    }
                }
                SRV if n.ends_with(KIND) && long > 6 => {
                    self.placed.insert(n, (name(b, v + 6)?.0, two(b, v + 4)?, from));
                }
                AAAA => {
                    let a = Ipv6Addr::from(<[u8; 16]>::try_from(value).ok()?);
                    if a.is_unicast_link_local() {
                        self.hosts.insert(n, a);
                    }
                }
                _ => {}
            }
            i = v + long;
        }
        Some(())
    }
    fn questions(&self) -> Vec<(String, u16)> {
        let open = self.named.keys().filter(|n| !self.placed.contains_key(*n)).take(8);
        std::iter::once((KIND.to_owned(), PTR)).chain(open.map(|n| (n.clone(), SRV))).collect()
    }
    fn there(&self, index: u32) -> Vec<SocketAddr> {
        // One that takes another name does not take back the old one: the last word counts.
        let mut last = HashMap::<Ipv6Addr, (Instant, u16)>::new();
        for (n, when) in self.named.iter().filter(|n| n.1.elapsed() < Duration::from_secs(20)) {
            let Some((host, port, from)) = self.placed.get(n) else { continue };
            let new = (*when, *port);
            last.entry(*self.hosts.get(host).unwrap_or(from)).and_modify(|o| *o = (*o).max(new)).or_insert(new);
        }
        last.into_iter().map(|(a, (_, port))| SocketAddr::V6(SocketAddrV6::new(a, port, 0, index))).collect()
    }
}
/// Says over this link that this computer is there, and hears who else is, for as long as it lives.
pub struct Near {
    ends: Arc<AtomicBool>,
    heard: Arc<Mutex<Heard>>,
    looks: Arc<AtomicBool>,
    pub way: Way,
    worker: std::thread::JoinHandle<()>,
    sent: Arc<AtomicBool>,
}
impl Near {
    /// `port`: where this computer takes files, if it does.
    pub fn new(way: Way, id: &str, port: Option<u16>) -> Result<Self, Fault> {
        let (s, id) = (socket(way)?, id.to_lowercase());
        let ends = Arc::new(AtomicBool::new(false));
        let looks = Arc::new(AtomicBool::new(false));
        let sent = Arc::new(AtomicBool::new(false));
        let heard = Arc::new(Mutex::new(Heard::default()));
        let worker = std::thread::spawn({
            let (ends, heard, looks, sent) = (ends.clone(), heard.clone(), looks.clone(), sent.clone());
            move || {
                let to = SocketAddrV6::new(ALL, PORT, 0, way.index);
                let own = [KIND.to_owned(), format!("{id}.{KIND}"), format!("{id}.local")];
                let say = |long| port.map(|p| s.send_to(&about(&id, way.own, p, long), to));
                let long_ago = Instant::now().checked_sub(Duration::from_secs(9)).unwrap_or_else(Instant::now);
                let (mut said, mut wanted, mut b) = (long_ago, long_ago, vec![0u8; 9000]);
                while !ends.load(Ordering::SeqCst) {
                    let queried = match s.recv_from(&mut b) {
                        Ok((n, SocketAddr::V6(from))) if from.scope_id() == way.index && *from.ip() != way.own => {
                            let _ = heard.lock().unwrap_or_else(PoisonError::into_inner).take(&b[..n], *from.ip());
                            asked(&b[..n]).iter().any(|a| own.contains(a))
                        }
                        Err(e)
                            if !matches!(
                                e.kind(),
                                std::io::ErrorKind::TimedOut
                                    | std::io::ErrorKind::WouldBlock
                                    | std::io::ErrorKind::Interrupted
                            ) =>
                        {
                            return
                        }
                        _ => false,
                    };
                    if queried || said.elapsed() >= Duration::from_millis(500) {
                        if let Some(Err(_)) = say(4500) {
                            return;
                        }
                        sent.store(true, Ordering::Release);
                        said = Instant::now();
                    }
                    if looks.load(Ordering::SeqCst) && wanted.elapsed() > Duration::from_millis(500) {
                        wanted = Instant::now();
                        let q = question(&heard.lock().unwrap_or_else(PoisonError::into_inner).questions());
                        if s.send_to(&q, to).is_err() {
                            return;
                        }
                    }
                }
                say(0);
            }
        });
        Ok(Self { ends, heard, looks, sent, worker, way })
    }
    pub fn ended(&self) -> bool {
        self.worker.is_finished()
    }
    pub fn announced(&self) -> bool {
        self.sent.load(Ordering::Acquire)
    }
    /// Whether others are asked for. It wakes them, so only while somebody wants to see them.
    pub fn look(&self, on: bool) {
        self.looks.store(on, Ordering::SeqCst);
    }
    pub fn there(&self) -> Vec<SocketAddr> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner).there(self.way.index)
    }
}
impl Drop for Near {
    fn drop(&mut self) {
        self.ends.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_one_says_the_other_one_finds() {
        let (own, mut h) = ("fe80::1234".parse().unwrap(), Heard::default());
        h.take(&about("abcdef012345", own, 8771, 4500), "fe80::9".parse().unwrap()).unwrap();
        assert_eq!(h.there(7), [SocketAddr::V6(SocketAddrV6::new(own, 8771, 0, 7))]);
        assert_eq!(h.questions(), [(KIND.to_owned(), PTR)]);
        h.take(&about("abcdef012345", own, 8771, 0), own).unwrap();
        assert!(h.there(7).is_empty());
        assert_eq!(asked(&question(&[("Ab.local".into(), AAAA), (KIND.into(), PTR)])), ["ab.local", KIND]);
    }
    #[test]
    fn nonsense_is_no_harm() {
        let whole = about("abc", "fe80::1".parse().unwrap(), 1, 9);
        for n in 0..whole.len() {
            let _ = Heard::default().take(&whole[..n], Ipv6Addr::LOCALHOST);
            let _ = asked(&whole[..n]);
        }
        // A name that leads to itself.
        assert!(name(&[0xc0, 0], 0).is_none());
    }
}

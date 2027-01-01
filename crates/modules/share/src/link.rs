//! Keeps one quiet connection to each of the user's computers that is there, and starts another for every transfer.
//! Between two things to do there is a small sign of life every half a minute and nothing else.

use crate::call::Call;
use crate::files::{self, Answer, Item, Moving, Offer, Transfer, Way};
use crate::meet::meet;
use crate::{Hand, Peer};
use ol_core::{now_rfc3339, AppError, AppResult, ErrorCode};
use ol_remote::net::{self, is_near, Own};
use ol_remote::wire::{self, Receiver, Sender, RAW};
use ol_remote::{short_id, Identity};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

const REACH: Duration = Duration::from_millis(1500);
const GREETING: Duration = Duration::from_secs(5);
const BEAT: Duration = Duration::from_secs(30);
const SILENCE: Duration = Duration::from_secs(75);
/// How long a computer can be connected with after the user has said so.
pub const VISIBLE: Duration = Duration::from_secs(180);
const ANSWER_WITHIN: Duration = Duration::from_secs(60);
/// The other side may have to ask its user.
const DECIDES: Duration = Duration::from_secs(130);
const CONNECTIONS: usize = 16;
pub const LARGEST_CLIP: usize = 32 * 1024 * 1024;
/// Copied files go by themselves only up to here; more is sent when somebody asks for it.
pub const LARGEST_COPY: u64 = 500 * 1024 * 1024;
const MOST_COPIED: usize = 5_000;
/// Hands that say nothing for so long are gone.
const STILL: Duration = Duration::from_secs(6);
const REMEMBERED: usize = 20;
/// Seconds between calls for computers that are not there: soon at first, then hardly ever.
const PATIENCE: [u64; 6] = [2, 5, 15, 60, 120, 300];

type Tx = Sender<TcpStream>;
type Rx = Receiver<TcpStream>;

#[derive(Debug, Clone, PartialEq)]
pub enum Clip {
    Text(String),
    /// As PNG.
    Picture(Vec<u8>),
}

/// What this needs from the app around it.
pub trait Home: Send + Sync {
    fn name(&self) -> String;
    fn system(&self) -> &'static str;
    fn peers(&self) -> Vec<Peer>;
    /// Puts it in, or in the place of the one with the same key.
    fn save(&self, p: Peer) -> AppResult<()>;
    fn inbox(&self) -> PathBuf;
    /// Bytes free where files go.
    fn free(&self) -> Option<u64>;
    /// Asks the user, for peers whose files wait for a yes. Takes as long as they need.
    fn accept(&self, peer: &Peer, offer: &Offer) -> bool;
    fn clip(&self, peer: &Peer, clip: Clip);
    /// An empty folder for files that were copied over there. `None` when they cannot be put on the clipboard here.
    fn clip_room(&self) -> Option<PathBuf> {
        None
    }
    fn clip_files(&self, _peer: &Peer, _paths: &[PathBuf]) {}
    /// Takes the hands of another computer. Whatever they hold has to be let go when what is given back here is dropped.
    fn routed(&self, peer: &Peer, _exit: Arc<AtomicU64>) -> AppResult<Box<dyn FnMut(Hand) + Send>> {
        self.hands(peer)
    }
    fn hands(&self, _peer: &Peer) -> AppResult<Box<dyn FnMut(Hand) + Send>> {
        Err(AppError::unsupported("이 컴퓨터는 아직 조작을 받을 수 없습니다."))
    }
    fn ended(&self, t: &Transfer);
    /// Something in the status is different.
    fn changed(&self);
    fn identify(&self, _peer: &Peer) {}
    fn desk(&self, _peer: &Peer, _offset: Option<(i32, i32)>) -> crate::desk::Desk {
        Default::default()
    }
    /// Tests stay on their own computer.
    fn may_call(&self) -> bool {
        true
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case", deny_unknown_fields)]
enum Word {
    Ping,
    Clip {
        picture: bool,
        size: usize,
    },
    /// Files are ready, but the way from here to there is closed. Come and get them.
    Come {
        id: u64,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fetch {
    id: u64,
}

fn keep_link(alive: bool, preferred: bool, incoming_preferred: bool) -> bool {
    alive && (preferred || !incoming_preferred)
}

#[test]
fn simultaneous_calls_converge_without_replacing_a_healthy_duplicate() {
    assert!(keep_link(true, true, true));
    assert!(keep_link(true, false, false));
    assert!(keep_link(true, true, false));
    assert!(!keep_link(true, false, true));
    assert!(!keep_link(false, true, true));
}

struct Link {
    peer: Vec<u8>,
    /// We have called.
    ours: bool,
    tx: Tx,
    stream: TcpStream,
    heard: Mutex<Instant>,
}

struct Pairing {
    name: String,
    system: String,
    code: String,
    answer: Option<bool>,
}
struct Moved {
    t: Transfer,
    m: Arc<Moving>,
    stream: Option<TcpStream>,
}

#[derive(Default)]
struct State {
    off: bool,
    links: HashMap<String, Arc<Link>>,
    dialing: HashSet<String>,
    /// Being greeted right now.
    greeting: usize,
    visible: Option<Instant>,
    found: HashMap<SocketAddr, (String, Instant)>,
    pairing: Option<Pairing>,
    trouble: Option<String>,
    transfers: Vec<Moved>,
    /// Another computer uses this one right now.
    hands: Option<TcpStream>,
    /// Files that the other side has been asked to come for.
    ready: HashMap<u64, (Vec<u8>, Offer, Vec<Item>)>,
    /// Every call failed: the system does not let this app into the network.
    blocked: bool,
    /// How often in a row nobody has answered, and when to call next.
    tries: usize,
    next_call: Option<Instant>,
    next_beat: Option<Instant>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Seconds for which it can still be connected with.
    pub visible: u64,
    pub found: Vec<Found>,
    pub pairing: Option<Number>,
    pub trouble: Option<String>,
    pub linked: Vec<String>,
    pub transfers: Vec<Transfer>,
    pub blocked: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub place: SocketAddr,
    pub name: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct Number {
    pub name: String,
    pub system: String,
    pub code: String,
    pub answered: bool,
}

pub struct Inner {
    me: Identity,
    home: Arc<dyn Home>,
    state: Mutex<State>,
    bell: Condvar,
    udp: UdpSocket,
    port: u16,
    next: AtomicU64,
}
pub struct Share(Arc<Inner>);

impl Share {
    pub fn start(me: Identity, home: Arc<dyn Home>, port: u16) -> AppResult<Self> {
        Self::start_for(me, home, port, false)
    }
    /// `here` keeps it to this computer: a demo shows itself to nobody, and the system asks the person nothing about it.
    pub fn start_for(me: Identity, home: Arc<dyn Home>, port: u16, here: bool) -> AppResult<Self> {
        let on = if here { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        let taken = |_| {
            AppError::new(
                ErrorCode::Conflict,
                "기기 연결을 시작하지 못했습니다. 다른 앱이 같은 포트를 사용하고 있을 수 있습니다.",
            )
        };
        let tcp = TcpListener::bind((on, port)).map_err(taken)?;
        let port = tcp.local_addr().map_err(wire::gone)?.port();
        let udp = UdpSocket::bind((on, port)).map_err(taken)?;
        udp.set_broadcast(true).map_err(wire::gone)?;
        let inner = Arc::new(Inner {
            me,
            home,
            state: Mutex::default(),
            bell: Condvar::new(),
            udp,
            port,
            next: AtomicU64::new(1),
        });
        files::sweep(&inner.home.inbox());
        let (a, b, c) = (inner.clone(), inner.clone(), Arc::downgrade(&inner));
        std::thread::spawn(move || a.listen(&tcp));
        std::thread::spawn(move || b.hear());
        std::thread::spawn(move || clock(&c));
        Ok(Self(inner))
    }
    pub fn port(&self) -> u16 {
        self.0.port
    }
    pub fn status(&self) -> Status {
        self.0.status()
    }

    /// Lets itself be found by its name for a while, and looks for others that do.
    pub fn look(&self, on: bool) {
        let mut s = self.0.state();
        s.visible = on.then(Instant::now);
        s.trouble = None;
        s.found.clear();
        s.next_call = None;
        drop(s);
        self.0.bell.notify_all();
        self.0.home.changed();
    }
    /// Connects with a computer that has been found.
    pub fn pair(&self, place: SocketAddr) -> AppResult<()> {
        if !self.0.state().found.contains_key(&place) {
            return Err(AppError::new(ErrorCode::NotFound, "기기를 다시 찾아 주세요."));
        }
        let me = self.0.clone();
        std::thread::spawn(move || {
            let done = reach(place).and_then(|s| {
                (&s).write_all(b"P").map_err(wire::gone)?;
                me.meet(&s, true)
            });
            me.paired(done);
        });
        Ok(())
    }
    pub fn answer(&self, code: &str, yes: bool) -> AppResult<()> {
        let mut s = self.0.state();
        let p = s.pairing.as_mut().filter(|p| p.code == code && p.answer.is_none());
        p.ok_or_else(|| AppError::new(ErrorCode::NotFound, "연결을 기다리는 기기가 없습니다."))?.answer = Some(yes);
        drop(s);
        self.0.home.changed();
        Ok(())
    }

    /// Gives what has just been copied to those who share the clipboard. Slow ones hold up nobody.
    pub fn copied(&self, clip: &Clip) {
        let with: HashSet<Vec<u8>> = self.0.home.peers().into_iter().filter(|p| p.clipboard).map(|p| p.key).collect();
        let links: Vec<_> = self.0.state().links.values().filter(|l| with.contains(&l.peer)).cloned().collect();
        let clip = Arc::new(clip.clone());
        for l in links {
            let clip = clip.clone();
            std::thread::spawn(move || {
                let _ = l.give(&clip);
            });
        }
    }
    /// The same for files. What was on its way from the copy before is no longer wanted.
    pub fn copied_files(&self, paths: &[PathBuf]) -> AppResult<()> {
        let old: Vec<u64> = {
            let s = self.0.state();
            let on = s.transfers.iter().filter(|x| x.t.clip && x.t.way == Way::Out);
            on.filter(|x| matches!(x.t.state, "waiting" | "moving")).map(|x| x.t.id).collect()
        };
        old.into_iter().for_each(|n| self.cancel(n));
        let linked: HashSet<Vec<u8>> = self.0.state().links.values().map(|l| l.peer.clone()).collect();
        for peer in self.0.home.peers().into_iter().filter(|p| p.clipboard && linked.contains(&p.key)) {
            let (offer, items) = files::collect_within(paths, MOST_COPIED, LARGEST_COPY)?;
            let offer = Offer { clip: true, ..offer };
            let n = self.0.begin(Way::Out, &peer, &offer)?;
            let me = self.0.clone();
            std::thread::spawn(move || me.carry(n, &peer, offer, items));
        }
        Ok(())
    }
    pub fn give(&self, id: &str, clip: &Clip) -> AppResult<()> {
        let l = self.0.state().links.get(id).cloned();
        l.ok_or_else(away)?.give(clip)
    }
    /// Whether there is anybody a copy could go to.
    pub fn receiving_input(&self) -> bool {
        self.0.state().hands.is_some()
    }
    pub fn has_company(&self) -> bool {
        let peers = self.0.home.peers();
        let s = self.0.state();
        s.links.values().any(|l| peers.iter().any(|p| p.clipboard && p.key == l.peer))
    }

    pub fn send(&self, id: &str, paths: &[PathBuf]) -> AppResult<u64> {
        let peer = self.0.home.peers().into_iter().find(|p| p.id == id).ok_or_else(away)?;
        let (offer, items) = files::collect(paths)?;
        let n = self.0.begin(Way::Out, &peer, &offer)?;
        let me = self.0.clone();
        std::thread::spawn(move || me.carry(n, &peer, offer, items));
        Ok(n)
    }
    /// The way for the mouse and the keyboard here to another computer, once that has agreed.
    pub fn identify(&self, id: &str) -> AppResult<()> {
        let peer = self.0.home.peers().into_iter().find(|p| p.id == id).ok_or_else(away)?;
        let at = self.0.place_of(&peer).ok_or_else(away)?;
        let (tx, mut rx, _stream) = self.0.greet(&peer, at, b'I')?;
        tx.send(&())?;
        rx.read()
    }
    pub fn desk(&self, id: &str, offset: Option<(i32, i32)>) -> AppResult<crate::desk::Desk> {
        let peer = self.0.home.peers().into_iter().find(|p| p.id == id).ok_or_else(away)?;
        let at = self.0.place_of(&peer).ok_or_else(away)?;
        let (tx, mut rx, _stream) = self.0.greet(&peer, at, b'D')?;
        tx.send(&offset)?;
        let desk: crate::desk::Desk = rx.read()?;
        if !desk.valid() {
            return Err(wire::refused(()));
        }
        Ok(desk)
    }
    pub fn reach(&self, id: &str) -> AppResult<Reach> {
        let peer = self.0.home.peers().into_iter().find(|p| p.id == id).ok_or_else(away)?;
        let at = self.0.place_of(&peer).ok_or_else(away)?;
        let (tx, mut rx, s) = self.0.greet(&peer, at, b'H')?;
        tx.send(&Hand::Media { m: 0 })?;
        let a: Answer = rx.read()?;
        if !a.ok {
            let why = a.message.unwrap_or_else(|| "상대 기기에서 받지 않았습니다.".into());
            return Err(AppError::new(ErrorCode::PermissionDenied, why));
        }
        // Older hosts discard the greeting and never advertise acknowledgements.
        let desk = matches!(a.message.as_deref(), Some("desk1" | "desk2"));
        let edges = desk || a.message.as_deref() == Some("edges1");
        let pulse = edges || a.message.as_deref() == Some("pulse1");
        if !pulse {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                "상대 기기가 연결 확인에 응답하지 않습니다. 양쪽 앱을 업데이트하세요.",
            ));
        }
        let limit = pulse.then_some(Duration::from_secs(1));
        rx.source().set_read_timeout(limit).map_err(wire::gone)?;
        s.set_write_timeout(limit.or(Some(STILL))).map_err(wire::gone)?;
        let tx = Arc::new(tx);
        let over = Arc::new(AtomicBool::new(false));
        if pulse {
            let disconnected = over.clone();
            let weak = Arc::downgrade(&tx);
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(250));
                let Some(sender) = weak.upgrade() else { break };
                if sender.send(&Hand::Pulse).is_err() {
                    disconnected.store(true, Ordering::SeqCst);
                    break;
                }
            });
        }
        let ended = over.clone();
        let exit = Arc::new(AtomicU64::new(0));
        let result = exit.clone();
        let routed = a.message.as_deref() == Some("desk2");
        std::thread::spawn(move || {
            while let Ok(reply) = rx.read::<Answer>() {
                if routed && reply.ok {
                    if let Some(v) = reply
                        .message
                        .as_deref()
                        .and_then(|s| s.strip_prefix("exit:"))
                        .and_then(|s| s.parse::<u64>().ok())
                    {
                        result.store(v, Ordering::SeqCst);
                        break;
                    }
                }
                if !pulse || !reply.ok {
                    break;
                }
            }
            ended.store(true, Ordering::SeqCst);
        });
        Ok(Reach { tx, stream: s, over, edges, desk, exit })
    }
    /// Nobody uses this computer from elsewhere any more.
    pub fn let_go(&self) {
        if let Some(s) = self.0.state().hands.take() {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
    pub fn cancel(&self, n: u64) {
        let mut s = self.0.state();
        s.ready.remove(&n);
        if let Some(t) = s.transfers.iter().find(|x| x.t.id == n) {
            t.m.stop.store(true, Ordering::Relaxed);
            if let Some(c) = &t.stream {
                let _ = c.shutdown(Shutdown::Both);
            }
        }
    }
    pub fn clear(&self) {
        self.0.state().transfers.retain(|x| matches!(x.t.state, "waiting" | "moving"));
        self.0.home.changed();
    }
    pub fn made(&self, n: u64) -> Vec<PathBuf> {
        self.0.state().transfers.iter().find(|x| x.t.id == n).map(|x| x.t.made.clone()).unwrap_or_default()
    }

    /// A peer has been removed or its rights have changed.
    pub fn drop_peer(&self, id: &str) {
        let l = self.0.state().links.remove(id);
        if let Some(l) = l {
            let _ = l.stream.shutdown(Shutdown::Both);
        }
    }
    /// Looks for those who are not there, now.
    pub fn nudge(&self) {
        self.0.nudge();
    }
    /// After sleep, or in another network, no old connection is worth waiting for.
    pub fn wake(&self) {
        self.let_go();
        let links: Vec<_> = self.0.state().links.drain().map(|(_, l)| l).collect();
        for l in links {
            let _ = l.stream.shutdown(Shutdown::Both);
        }
        self.0.nudge();
    }
    pub fn stop(&self) {
        {
            let mut s = self.0.state();
            if s.off {
                return;
            }
            s.off = true;
            for (_, l) in s.links.drain() {
                let _ = l.stream.shutdown(Shutdown::Both);
            }
            if let Some(h) = s.hands.take() {
                let _ = h.shutdown(Shutdown::Both);
            }
            for t in &s.transfers {
                t.m.stop.store(true, Ordering::Relaxed);
                if let Some(c) = &t.stream {
                    let _ = c.shutdown(Shutdown::Both);
                }
            }
        }
        self.0.bell.notify_all();
        // Both listeners wait for somebody; this is somebody.
        let here = SocketAddr::from((Ipv4Addr::LOCALHOST, self.0.port));
        let _ = self.0.udp.send_to(&[0], here);
        let _ = TcpStream::connect_timeout(&here, Duration::from_millis(300));
    }
    /// Calls somebody at a known place. For tests, where both are on one computer.
    pub fn hint(&self, place: SocketAddr) {
        self.0.call_to(place, true);
    }
}
impl Drop for Share {
    fn drop(&mut self) {
        self.stop();
    }
}

pub struct Reach {
    pub edges: bool,
    pub desk: bool,
    exit: Arc<AtomicU64>,
    tx: Arc<Tx>,
    stream: TcpStream,
    over: Arc<AtomicBool>,
}
impl Reach {
    pub fn exit(&self) -> Option<(usize, u8, u16)> {
        let v = self.exit.load(Ordering::SeqCst);
        if !(65536..1 << 32).contains(&v) {
            return None;
        }
        let side = ((v >> 16) & 255) as u8;
        (1..=4).contains(&side).then_some(((v >> 24) as usize, side, v as u16))
    }
    pub fn connected(&self) -> bool {
        !self.over.load(Ordering::SeqCst)
    }
    pub fn tell(&self, h: &Hand) -> bool {
        self.connected() && self.tx.send(h).is_ok()
    }
}
impl Drop for Reach {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Serializes admission of new transfers with the host's final status check.
pub static ADMISSION: std::sync::RwLock<()> = std::sync::RwLock::new(());

fn away() -> AppError {
    AppError::new(ErrorCode::NotFound, "기기를 찾지 못했습니다. 같은 Wi-Fi에 있고 앱이 켜져 있는지 확인하세요.")
}
fn reach(place: SocketAddr) -> AppResult<TcpStream> {
    let s = TcpStream::connect_timeout(&place, REACH).map_err(|_| away())?;
    ready(&s)?;
    Ok(s)
}
fn ready(s: &TcpStream) -> AppResult<()> {
    let _ = s.set_nodelay(true);
    s.set_read_timeout(Some(GREETING)).and_then(|()| s.set_write_timeout(Some(SILENCE))).map_err(wire::gone)
}
fn open(h: snow::HandshakeState, s: &TcpStream) -> AppResult<(Tx, Rx)> {
    let clone = || s.try_clone().map_err(wire::gone);
    wire::open(h, clone()?, clone()?)
}
/// Looks for those who are not there and tells those who are that this side still is.
fn clock(of: &Weak<Inner>) {
    loop {
        let Some(me) = of.upgrade() else { return };
        let mut s = me.state();
        if s.off {
            return;
        }
        let now = Instant::now();
        let visible = s.visible.is_some_and(|v| v.elapsed() < VISIBLE);
        if s.visible.is_some() && !visible {
            s.visible = None;
            s.found.clear();
            drop(s);
            me.home.changed();
            continue;
        }
        let missing = {
            let linked: HashSet<Vec<u8>> = s.links.values().map(|l| l.peer.clone()).collect();
            drop(s);
            me.home.peers().into_iter().filter(|p| !linked.contains(&p.key)).collect::<Vec<_>>()
        };
        s = me.state();
        let calls = (visible || !missing.is_empty()) && s.next_call.is_none_or(|t| t <= now);
        if calls {
            let wait = if visible { 2 } else { PATIENCE[s.tries.min(PATIENCE.len() - 1)] };
            s.tries += 1;
            s.next_call = Some(now + Duration::from_secs(wait));
        } else if missing.is_empty() && !visible {
            (s.next_call, s.tries) = (None, 0);
        }
        let beats: Vec<_> = if !s.links.is_empty() && s.next_beat.is_none_or(|t| t <= now) {
            s.next_beat = Some(now + BEAT);
            s.links.values().cloned().collect()
        } else {
            Vec::new()
        };
        let next = [s.next_call, s.next_beat.filter(|_| !s.links.is_empty())].into_iter().flatten().min();
        let next = next.map_or(Duration::from_secs(3600), |t| t.saturating_duration_since(Instant::now()));
        if !calls && beats.is_empty() {
            let _ = me.bell.wait_timeout(s, next.max(Duration::from_millis(20)));
            continue;
        }
        drop(s);
        if calls {
            me.call_all();
            // Networks that swallow calls still let two computers talk that know where the other was.
            for (p, at) in missing.into_iter().filter_map(|p| p.place.map(|at| (p, at))) {
                me.dial_later(p, at, Duration::ZERO);
            }
        }
        for l in beats {
            std::thread::spawn(move || {
                if l.tx.send(&Word::Ping).is_err() {
                    let _ = l.stream.shutdown(Shutdown::Both);
                }
            });
        }
    }
}

impl Link {
    fn give(&self, clip: &Clip) -> AppResult<()> {
        let (picture, bytes) = match clip {
            Clip::Text(t) => (false, t.as_bytes()),
            Clip::Picture(p) => (true, p.as_slice()),
        };
        if bytes.is_empty() || bytes.len() > LARGEST_CLIP {
            return Err(AppError::invalid("클립보드 내용이 너무 큽니다."));
        }
        self.tx.send_with(&Word::Clip { picture, size: bytes.len() }, bytes)
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn nudge(&self) {
        let mut s = self.state();
        (s.tries, s.next_call) = (0, None);
        drop(s);
        self.bell.notify_all();
    }
    fn status(&self) -> Status {
        let s = self.state();
        let mut found: Vec<_> = s
            .found
            .iter()
            .filter(|(_, (_, at))| at.elapsed() < Duration::from_secs(8))
            .map(|(p, (n, _))| Found { place: *p, name: n.clone() })
            .collect();
        found.sort_by(|a, b| (&a.name, a.place).cmp(&(&b.name, b.place)));
        let mut linked: Vec<_> = s.links.keys().cloned().collect();
        linked.sort();
        let transfers =
            s.transfers.iter().rev().map(|x| Transfer { done: x.m.done.load(Ordering::Relaxed), ..x.t.clone() });
        Status {
            visible: s.visible.and_then(|v| VISIBLE.checked_sub(v.elapsed())).map_or(0, |d| d.as_secs() + 1),
            found,
            pairing: s.pairing.as_ref().map(|p| Number {
                name: p.name.clone(),
                system: p.system.clone(),
                code: p.code.clone(),
                answered: p.answer.is_some(),
            }),
            trouble: s.trouble.clone(),
            linked,
            transfers: transfers.collect(),
            blocked: s.blocked,
        }
    }

    // Finding each other.

    fn call(&self, asks: bool) -> AppResult<Vec<u8>> {
        let visible = self.state().visible.is_some_and(|v| v.elapsed() < VISIBLE);
        Ok(Call::new(&self.me.public, self.port, asks, visible.then(|| self.home.name()))?.encode())
    }
    fn call_to(&self, place: SocketAddr, asks: bool) -> bool {
        self.call(asks).is_ok_and(|c| self.udp.send_to(&c, place).is_ok())
    }
    fn call_all(&self) {
        if !self.home.may_call() {
            return;
        }
        let all: Vec<Ipv4Addr> = net::own().iter().filter_map(everybody).collect();
        let sent = all.iter().filter(|ip| self.call_to(SocketAddr::from((**ip, self.port)), true)).count();
        let blocked = !all.is_empty() && sent == 0;
        let mut s = self.state();
        if s.blocked != blocked {
            s.blocked = blocked;
            drop(s);
            self.home.changed();
        }
    }
    fn hear(self: &Arc<Self>) {
        let mut b = [0; 600];
        let (mut left, mut at) = (40.0_f64, Instant::now());
        loop {
            let got = self.udp.recv_from(&mut b);
            if self.state().off {
                return;
            }
            let Ok((n, from)) = got else {
                // Windows reports here that somebody before was not reachable.
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            left = (left + at.elapsed().as_secs_f64() * 20.0).min(40.0);
            at = Instant::now();
            if left < 1.0 {
                continue;
            }
            left -= 1.0;
            if let Some(c) = Call::decode(&b[..n]).filter(|c| !c.is_from(&self.me.public) && around(from.ip())) {
                self.heard(&c, SocketAddr::new(from.ip(), c.port));
            }
        }
    }
    fn heard(self: &Arc<Self>, c: &Call, place: SocketAddr) {
        let visible = self.state().visible.is_some_and(|v| v.elapsed() < VISIBLE);
        if let Some(p) = self.home.peers().into_iter().find(|p| c.is_from(&p.key)) {
            if c.asks {
                self.call_to(place, false);
            }
            // One of the two calls the other. If that way is closed, the other one tries after a while.
            let wait = if self.me.public < p.key { Duration::ZERO } else { Duration::from_secs(2) };
            return self.dial_later(p, place, wait);
        }
        if !visible {
            return;
        }
        if c.asks {
            self.call_to(place, false);
        }
        if let Some(name) = &c.name {
            let mut s = self.state();
            if s.found.len() < 50 {
                let new = s.found.insert(place, (name.clone(), Instant::now())).is_none_or(|(n, _)| n != *name);
                drop(s);
                if new {
                    self.home.changed();
                }
            }
        }
    }
    fn dial_later(self: &Arc<Self>, p: Peer, place: SocketAddr, wait: Duration) {
        {
            let mut s = self.state();
            if s.off || s.links.contains_key(&p.id) || !s.dialing.insert(p.id.clone()) {
                return;
            }
        }
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            let there = me.state().links.contains_key(&p.id);
            let r = if there { Err(away()) } else { me.dial(&p, place) };
            me.state().dialing.remove(&p.id);
            if let Ok((tx, rx, s)) = r {
                let _ = me.stay(p, place, true, tx, rx, s);
            }
        });
    }
    fn dial(&self, p: &Peer, place: SocketAddr) -> AppResult<(Tx, Rx, TcpStream)> {
        let (tx, rx, s) = self.greet(p, place, b'C')?;
        // Only somebody with the key could have come this far now, and this shows the other side the same.
        tx.send(&Word::Ping)?;
        Ok((tx, rx, s))
    }
    fn greet(&self, p: &Peer, place: SocketAddr, kind: u8) -> AppResult<(Tx, Rx, TcpStream)> {
        let s = reach(place)?;
        let mut io = &s;
        io.write_all(&[kind]).map_err(wire::gone)?;
        let mut h = wire::builder(wire::SESSION)?
            .local_private_key(&self.me.private)
            .and_then(|b| b.remote_public_key(&p.key))
            .and_then(snow::Builder::build_initiator)
            .map_err(wire::refused)?;
        wire::say(&mut h, &mut io)?;
        wire::hear(&mut h, &mut io)?;
        let (tx, rx) = open(h, &s)?;
        Ok((tx, rx, s))
    }

    // Whoever comes in.

    fn listen(self: &Arc<Self>, tcp: &TcpListener) {
        for s in tcp.incoming() {
            let near = s.ok().filter(|s| {
                let ends = s.local_addr().ok().zip(s.peer_addr().ok());
                ends.is_some_and(|(here, there)| is_near(here, there, &net::own()))
            });
            {
                let mut st = self.state();
                if st.off {
                    return;
                }
                if near.is_none() || st.greeting >= CONNECTIONS {
                    continue;
                }
                st.greeting += 1;
            }
            let (me, Some(s)) = (self.clone(), near) else { continue };
            std::thread::spawn(move || {
                let _ = me.serve(&s);
                let _ = s.shutdown(Shutdown::Both);
            });
        }
    }
    fn serve(self: &Arc<Self>, s: &TcpStream) -> AppResult<()> {
        let greeted = (|| {
            ready(s)?;
            let mut kind = [0];
            (&mut &*s).read_exact(&mut kind).map_err(wire::gone)?;
            Ok(match kind[0] {
                b'P' if self.state().visible.is_some_and(|v| v.elapsed() < VISIBLE) => None,
                k @ (b'C' | b'F' | b'G' | b'H' | b'D' | b'I') => {
                    let mut h = wire::builder(wire::SESSION)?
                        .local_private_key(&self.me.private)
                        .and_then(snow::Builder::build_responder)
                        .map_err(wire::refused)?;
                    let mut io = s;
                    wire::hear(&mut h, &mut io)?;
                    let key = h.get_remote_static().ok_or_else(|| wire::refused(()))?.to_vec();
                    // Unknown and removed ones look the same: silence.
                    let peer = self.home.peers().into_iter().find(|p| p.key == key).ok_or_else(|| wire::refused(()))?;
                    wire::say(&mut h, &mut io)?;
                    let (tx, rx) = open(h, s)?;
                    Some((k, peer, tx, rx))
                }
                _ => return Err(wire::refused(())),
            })
        })();
        self.state().greeting -= 1;
        let Some((kind, peer, tx, mut rx)) = greeted? else {
            let done = self.meet(s, false);
            self.paired(done);
            return Ok(());
        };
        match kind {
            // Nothing happens before a first message shows that this is no recording of an earlier greeting.
            b'C' => {
                let _: Word = rx.read()?;
                let at = SocketAddr::new(
                    s.peer_addr().map_err(wire::gone)?.ip().to_canonical(),
                    peer.place.map_or(self.port, |p| p.port()),
                );
                self.stay(peer, at, false, tx, rx, s.try_clone().map_err(wire::gone)?)
            }
            b'F' => {
                let offer: Offer = rx.read()?;
                self.take_in(&peer, &offer, &tx, &mut rx, s)
            }
            b'I' => {
                rx.read::<()>()?;
                self.home.identify(&peer);
                tx.send(&())
            }
            b'D' => {
                let offset: Option<(i32, i32)> = rx.read()?;
                if offset.is_some_and(|(x, y)| x.unsigned_abs() > 500000 || y.unsigned_abs() > 500000) {
                    return Err(wire::refused(()));
                }
                tx.send(&self.home.desk(&peer, offset))
            }
            b'H' => self.held(&peer, &tx, &mut rx, s),
            _ => {
                let id = rx.read::<Fetch>()?.id;
                let mut st = self.state();
                let mine = st.ready.get(&id).is_some_and(|(k, ..)| *k == peer.key);
                let ready = if mine { st.ready.remove(&id) } else { None };
                drop(st);
                let (_, offer, items) = ready.ok_or_else(|| wire::refused(()))?;
                let r = self.push(id, &offer, &items, &tx, &mut rx, s);
                self.finish(id, r.map(|()| Vec::new()));
                Ok(())
            }
        }
    }

    /// Another computer uses this one, until it stops, is stopped or falls silent.
    fn held(&self, peer: &Peer, tx: &Tx, rx: &mut Rx, s: &TcpStream) -> AppResult<()> {
        // The first one only shows that this is no recording.
        let pulse = matches!(rx.read::<Hand>()?, Hand::Media { m: 0 });
        let no = |m: &str| tx.send(&Answer { ok: false, message: Some(m.to_owned()) });
        if !peer.hands {
            return no("그 컴퓨터의 ‘기기 함께 쓰기’ 설정에서 이 기기의 조작을 허용하세요.");
        }
        {
            let mut st = self.state();
            if st.off || st.hands.is_some() {
                return no("다른 기기가 조작하고 있습니다.");
            }
            st.hands = s.try_clone().ok();
        }
        let exit = Arc::new(AtomicU64::new(0));
        let r = match self.home.routed(peer, exit.clone()) {
            Err(e) => no(&e.message),
            Ok(mut hands) => (|| {
                let ack = Answer {
                    ok: true,
                    message: pulse.then(|| if self.home.desk(peer, None).pointer { "desk2" } else { "edges1" }.into()),
                };
                tx.send(&ack)?;
                let timeout = if pulse { Duration::from_secs(1) } else { STILL };
                rx.source().set_read_timeout(Some(timeout)).map_err(wire::gone)?;
                s.set_write_timeout(Some(timeout)).map_err(wire::gone)?;
                loop {
                    let hand = rx.read()?;
                    if !self.home.peers().iter().any(|p| p.key == peer.key && p.hands) {
                        break Err(away());
                    }
                    match hand {
                        Hand::Pulse if pulse => {
                            hands(Hand::Pulse);
                            let v = exit.load(Ordering::SeqCst);
                            if v != 0 {
                                tx.send(&Answer { ok: true, message: Some(format!("exit:{v}")) })?;
                                break Ok(());
                            }
                            tx.send(&ack)?;
                        }
                        hand => hands(hand),
                    }
                }
            })(),
        };
        self.state().hands = None;
        self.home.changed();
        r
    }

    // The first meeting.

    fn meet(&self, s: &TcpStream, calls: bool) -> AppResult<Option<Peer>> {
        let met = meet(s, &self.me, &self.home.name(), self.home.system(), calls)?;
        {
            let mut st = self.state();
            if st.off || st.pairing.is_some() {
                return Err(AppError::new(ErrorCode::Conflict, "다른 기기가 연결을 기다리고 있습니다."));
            }
            st.trouble = None;
            st.pairing = Some(Pairing {
                name: met.name.clone(),
                system: met.system.clone(),
                code: met.code.clone(),
                answer: None,
            });
        }
        self.home.changed();
        let began = Instant::now();
        let yes = loop {
            let st = self.state();
            if st.off || began.elapsed() > ANSWER_WITHIN {
                break false;
            }
            if let Some(a) = st.pairing.as_ref().and_then(|p| p.answer) {
                break a;
            }
            drop(st);
            std::thread::sleep(Duration::from_millis(80));
        };
        let _ = s.set_read_timeout(Some(ANSWER_WITHIN + GREETING));
        let place = s
            .peer_addr()
            .ok()
            .map(|a| SocketAddr::new(a.ip().to_canonical(), if calls { a.port() } else { self.port }));
        let peer = Peer {
            id: short_id(&met.key),
            key: met.key.clone(),
            name: met.name.clone(),
            system: met.system.clone(),
            paired_at: now_rfc3339(),
            clipboard: true,
            ask: false,
            hands: false,
            side: 0,
            pressure: 90,
            place,
        };
        let agreed = met.agree(yes);
        self.state().pairing = None;
        if !yes {
            return Ok(None);
        }
        agreed?;
        self.home.save(peer.clone())?;
        Ok(Some(peer))
    }
    fn paired(&self, done: AppResult<Option<Peer>>) {
        {
            let mut s = self.state();
            match &done {
                Ok(Some(_)) => {
                    s.visible = None;
                    s.found.clear();
                }
                Ok(None) => {}
                Err(e) => s.trouble = Some(e.message.clone()),
            }
        }
        if matches!(done, Ok(Some(_))) {
            self.nudge();
        }
        self.home.changed();
    }

    // The quiet connection.

    fn stay(
        self: &Arc<Self>,
        peer: Peer,
        place: SocketAddr,
        ours: bool,
        tx: Tx,
        mut rx: Rx,
        s: TcpStream,
    ) -> AppResult<()> {
        rx.source().set_read_timeout(Some(SILENCE)).map_err(wire::gone)?;
        let link = Arc::new(Link { peer: peer.key.clone(), ours, tx, stream: s, heard: Mutex::new(Instant::now()) });
        {
            let mut st = self.state();
            if st.off {
                return Err(away());
            }
            // Both may have called at once. Then the call of the one with the smaller key counts, for both.
            let counts = |l: &Link| l.ours == (self.me.public < peer.key);
            if let Some(old) = st.links.get(&peer.id) {
                let alive = old.heard.lock().unwrap_or_else(PoisonError::into_inner).elapsed() < BEAT + GREETING;
                if keep_link(alive, counts(old), counts(&link)) {
                    return Err(away());
                }
                let _ = old.stream.shutdown(Shutdown::Both);
            }
            st.links.insert(peer.id.clone(), link.clone());
            st.next_beat.get_or_insert(Instant::now() + BEAT);
        }
        // Removed while it said hello?
        if !self.home.peers().iter().any(|p| p.key == peer.key) {
            self.state().links.remove(&peer.id);
            return Err(wire::refused(()));
        }
        if peer.place != Some(place) && (ours || peer.place.is_none_or(|p| p.ip() != place.ip())) {
            if let Some(now) = self.home.peers().into_iter().find(|p| p.key == peer.key) {
                let _ = self.home.save(Peer { place: Some(place), ..now });
            }
        }
        self.bell.notify_all();
        self.home.changed();
        let end = self.attend(&peer, &link, &mut rx);
        let mut st = self.state();
        let still = st.links.get(&peer.id).is_some_and(|l| Arc::ptr_eq(l, &link));
        if still {
            st.links.remove(&peer.id);
            (st.tries, st.next_call) = (0, None);
        }
        let off = st.off;
        drop(st);
        let _ = link.stream.shutdown(Shutdown::Both);
        if still && !off {
            self.bell.notify_all();
            self.home.changed();
        }
        end
    }
    fn attend(self: &Arc<Self>, peer: &Peer, link: &Link, rx: &mut Rx) -> AppResult<()> {
        loop {
            let word: Word = rx.read()?;
            *link.heard.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
            match word {
                Word::Ping => {}
                Word::Clip { picture, size } => {
                    if size == 0 || size > LARGEST_CLIP {
                        return Err(wire::refused(()));
                    }
                    let mut all = Vec::with_capacity(size.min(RAW * 4));
                    while all.len() < size {
                        all.extend_from_slice(&rx.read_bytes()?);
                    }
                    let clip = if all.len() > size {
                        return Err(wire::refused(()));
                    } else if picture {
                        Clip::Picture(all)
                    } else {
                        Clip::Text(String::from_utf8(all).map_err(wire::refused)?)
                    };
                    // As it is allowed now, not as it was when they connected.
                    if let Some(p) = self.home.peers().into_iter().find(|p| p.key == peer.key && p.clipboard) {
                        self.home.clip(&p, clip);
                    }
                }
                Word::Come { id } => {
                    let place = self.place_of(peer);
                    let (me, peer) = (self.clone(), peer.clone());
                    std::thread::spawn(move || {
                        let r = place.ok_or_else(away).and_then(|at| {
                            let (tx, mut rx, s) = me.greet(&peer, at, b'G')?;
                            tx.send(&Fetch { id })?;
                            let offer: Offer = rx.read()?;
                            me.take_in(&peer, &offer, &tx, &mut rx, &s)
                        });
                        drop(r);
                    });
                }
            }
        }
    }
    fn place_of(&self, peer: &Peer) -> Option<SocketAddr> {
        let kept = self.home.peers().into_iter().find(|p| p.key == peer.key)?.place;
        let now = self.state().links.get(&peer.id).and_then(|l| l.stream.peer_addr().ok());
        match (now, kept) {
            (Some(n), Some(k)) => Some(SocketAddr::new(n.ip().to_canonical(), k.port())),
            (_, k) => k,
        }
    }

    // Files.

    fn begin(&self, way: Way, peer: &Peer, offer: &Offer) -> AppResult<u64> {
        let _admission = ADMISSION.try_read().map_err(|_| AppError::invalid("Chak 업데이트 중입니다."))?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let t = Transfer {
            id,
            way,
            peer: peer.id.clone(),
            peer_name: peer.name.clone(),
            name: offer.names.first().map(|n| files::safe_name(n)).unwrap_or_default(),
            count: offer.things,
            bytes: offer.bytes,
            done: 0,
            state: "waiting",
            message: None,
            clip: offer.clip,
            made: Vec::new(),
        };
        let mut s = self.state();
        s.transfers.push(Moved { t, m: Arc::default(), stream: None });
        while s.transfers.len() > REMEMBERED {
            let Some(i) = s.transfers.iter().position(|x| !matches!(x.t.state, "waiting" | "moving")) else { break };
            s.transfers.remove(i);
        }
        drop(s);
        self.home.changed();
        Ok(id)
    }
    fn on_way(self: &Arc<Self>, id: u64, state: &'static str, stream: Option<&TcpStream>) -> Arc<Moving> {
        let mut s = self.state();
        let mut m = Arc::default();
        if let Some(x) = s.transfers.iter_mut().find(|x| x.t.id == id) {
            x.t.state = state;
            x.stream = stream.and_then(|s| s.try_clone().ok());
            m = x.m.clone();
        }
        drop(s);
        self.home.changed();
        if state == "moving" {
            let me = self.clone();
            std::thread::spawn(move || {
                while me.state().transfers.iter().any(|x| x.t.id == id && x.t.state == "moving") {
                    std::thread::sleep(Duration::from_millis(200));
                    me.home.changed();
                }
            });
        }
        m
    }
    fn finish(&self, id: u64, r: AppResult<Vec<PathBuf>>) {
        let mut s = self.state();
        let Some(x) = s.transfers.iter_mut().find(|x| x.t.id == id && matches!(x.t.state, "waiting" | "moving")) else {
            return;
        };
        x.stream = None;
        match r {
            Ok(made) => (x.t.state, x.t.made) = ("done", made),
            Err(_) if x.m.stop.load(Ordering::Relaxed) => x.t.state = "stopped",
            Err(e) => (x.t.state, x.t.message) = ("failed", Some(e.message)),
        }
        x.t.done = x.m.done.load(Ordering::Relaxed);
        let t = x.t.clone();
        // Copying is no event: only what went wrong stays on the list.
        if t.clip && t.state != "failed" {
            s.transfers.retain(|x| x.t.id != id);
        }
        drop(s);
        self.home.ended(&t);
        self.home.changed();
    }
    fn carry(self: &Arc<Self>, id: u64, peer: &Peer, offer: Offer, items: Vec<Item>) {
        // Somebody who is just waking up gets a moment.
        let began = Instant::now();
        while !self.state().links.contains_key(&peer.id) && began.elapsed() < Duration::from_secs(8) {
            if began.elapsed() < Duration::from_millis(200) {
                self.nudge();
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let link = self.state().links.get(&peer.id).cloned();
        let Some(link) = link else { return self.finish(id, Err(away())) };
        let way = self.place_of(peer).ok_or_else(away).and_then(|at| self.greet(peer, at, b'F'));
        if let Ok((tx, mut rx, s)) = way {
            let r = self.push(id, &offer, &items, &tx, &mut rx, &s);
            let _ = s.shutdown(Shutdown::Both);
            return self.finish(id, r.map(|()| Vec::new()));
        }
        // A firewall there lets nobody in. It can still come here.
        self.state().ready.insert(id, (peer.key.clone(), offer, items));
        if link.tx.send(&Word::Come { id }).is_ok() {
            std::thread::sleep(Duration::from_secs(10));
        }
        if self.state().ready.remove(&id).is_some() {
            self.finish(id, Err(away()));
        }
    }
    fn push(
        self: &Arc<Self>,
        id: u64,
        offer: &Offer,
        items: &[Item],
        tx: &Tx,
        rx: &mut Rx,
        s: &TcpStream,
    ) -> AppResult<()> {
        self.on_way(id, "waiting", Some(s));
        rx.source().set_read_timeout(Some(DECIDES)).map_err(wire::gone)?;
        tx.send(offer)?;
        let a: Answer = rx.read()?;
        if !a.ok {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                a.message.unwrap_or_else(|| "상대 기기에서 받지 않았습니다.".into()),
            ));
        }
        let m = self.on_way(id, "moving", Some(s));
        files::send(tx, rx, items, &m)
    }
    fn take_in(self: &Arc<Self>, peer: &Peer, offer: &Offer, tx: &Tx, rx: &mut Rx, s: &TcpStream) -> AppResult<()> {
        let no = |m: &str| tx.send(&Answer { ok: false, message: Some(m.to_owned()) });
        if self.home.free().is_some_and(|f| f < offer.bytes.saturating_add(200_000_000)) {
            return no("상대 기기의 저장 공간이 부족합니다.");
        }
        let room = if offer.clip {
            // As it is allowed now, not as it was when they connected.
            let shares = self.home.peers().iter().any(|p| p.key == peer.key && p.clipboard);
            match self.home.clip_room().filter(|_| shares && offer.bytes <= LARGEST_COPY) {
                Some(r) => r,
                None => return no("상대 기기에서 복사한 파일을 받지 않습니다."),
            }
        } else {
            self.home.inbox()
        };
        let id = self.begin(Way::In, peer, offer)?;
        self.on_way(id, "waiting", Some(s));
        if peer.ask && !offer.clip && !self.home.accept(peer, offer) {
            self.cancel_quietly(id);
            return no("상대 기기에서 받지 않았습니다.");
        }
        let r = tx.send(&Answer { ok: true, message: None }).and_then(|()| {
            rx.source().set_read_timeout(Some(SILENCE)).map_err(wire::gone)?;
            let m = self.on_way(id, "moving", Some(s));
            files::receive(rx, offer, &room, &m)
        });
        if let (true, Ok(made)) = (offer.clip, &r) {
            self.home.clip_files(peer, made);
        }
        let _ = tx.send(&Answer { ok: r.is_ok(), message: r.as_ref().err().map(|e| e.message.clone()) });
        self.finish(id, r);
        Ok(())
    }
    fn cancel_quietly(&self, id: u64) {
        self.state().transfers.retain(|x| x.t.id != id);
        self.home.changed();
    }
}

/// The address with which one reaches everybody in that network.
fn everybody(o: &Own) -> Option<Ipv4Addr> {
    let IpAddr::V4(ip) = o.ip else { return None };
    let private = ip.is_private() || ip.is_link_local();
    (private && (8..31).contains(&o.prefix)).then(|| Ipv4Addr::from(ip.to_bits() | (u32::MAX >> o.prefix)))
}
fn around(ip: IpAddr) -> bool {
    let own = net::own();
    let there = SocketAddr::new(ip, 1);
    is_near(SocketAddr::from((Ipv4Addr::LOCALHOST, 1)), there, &own)
        || own.iter().any(|o| is_near(SocketAddr::new(o.ip, 1), there, &own))
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

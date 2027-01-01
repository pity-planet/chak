//! The computer's end. Listens only while the user has it switched on, only for addresses of the same network.

use crate::wire::{self, Sender};
use crate::{clean_name, net, short_id, Device, Identity, Scope};
use ol_core::{now_rfc3339, AppError, AppResult, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const GREETING: Duration = Duration::from_secs(5);
/// A phone says something at least every 15 seconds.
const SILENCE: Duration = Duration::from_secs(45);
pub const INVITE_LASTS: Duration = Duration::from_secs(120);
const ANSWER_WITHIN: Duration = Duration::from_secs(60);
const CONNECTIONS: usize = 12;
const FAILURES: u32 = 8;
const LOCKOUT: Duration = Duration::from_secs(60);
/// Commands per second one phone may send, with some room for a quick slider.
const RATE: f64 = 40.0;

/// What the server needs from the app around it.
pub trait Home: Send + Sync {
    fn name(&self) -> String;
    fn devices(&self) -> Vec<Device>;
    fn save(&self, d: Device) -> AppResult<()>;
    /// Runs one command for a phone and returns `{ok, value}` or `{ok, code, message}`.
    fn call(&self, d: &Device, id: &str, command: &str, args: Value) -> Value;
    /// Someone with the right QR code waits for the user's yes; or, with `None`, no longer waits.
    fn asked(&self, who: Option<&Asking>);
    fn connected(&self, ids: Vec<String>);
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asking {
    pub name: String,
    /// Shown on both screens.
    pub code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    id: String,
    command: String,
    #[serde(default)]
    args: Value,
}

struct Connection {
    device: Device,
    sender: Arc<Sender<TcpStream>>,
}

#[derive(Default)]
struct State {
    /// Switched off, for good. It has the same lock as those it ends, so that nobody slips in behind it.
    off: bool,
    invite: Option<([u8; 32], Instant)>,
    asking: Option<Asking>,
    answer: Option<Option<Vec<Scope>>>,
    /// Everybody who is being listened to, from the first byte on.
    open: HashMap<usize, TcpStream>,
    /// Those of them who have proved to be a phone of the user.
    connections: HashMap<usize, Connection>,
    failures: HashMap<IpAddr, (u32, Instant)>,
}

struct Inner {
    identity: Identity,
    home: Arc<dyn Home>,
    state: Mutex<State>,
    address: SocketAddr,
}

pub struct Host(Arc<Inner>);

/// Addresses of this computer in the networks around it, never that of a VPN. The one the system itself would use comes
/// first; it is only asked, nothing is sent.
pub fn own_addresses() -> Vec<String> {
    let used = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| {
        // An address set aside for documentation: it belongs to nobody.
        s.connect("192.0.2.1:9")?;
        s.local_addr()
    });
    let used = used.map(|a| a.ip()).ok();
    let mut all: Vec<IpAddr> = net::own().into_iter().map(|o| o.ip).filter(IpAddr::is_ipv4).collect();
    all.sort_by_key(|ip| Some(*ip) != used);
    all.iter().take(4).map(ToString::to_string).collect()
}

impl Host {
    pub fn start(identity: Identity, home: Arc<dyn Home>, port: u16) -> AppResult<Self> {
        Self::start_for(identity, home, port, false)
    }
    /// `here` keeps it to this computer: a demo shows itself to nobody, and the system asks the person nothing about it.
    pub fn start_for(identity: Identity, home: Arc<dyn Home>, port: u16, here: bool) -> AppResult<Self> {
        let open = || {
            if here {
                return TcpListener::bind(("127.0.0.1", port));
            }
            // On Windows the first form would leave out IPv4.
            if cfg!(windows) { Err(std::io::ErrorKind::Unsupported.into()) } else { TcpListener::bind(("::", port)) }
                .or_else(|_: std::io::Error| TcpListener::bind(("0.0.0.0", port)))
        };
        let listener = open().map_err(|_| {
            AppError::new(
                ErrorCode::Conflict,
                "휴대폰 연결을 시작하지 못했습니다. 다른 앱이 같은 포트를 사용하고 있을 수 있습니다.",
            )
        })?;
        let address = listener.local_addr().map_err(wire::gone)?;
        let inner = Arc::new(Inner { identity, home, state: Mutex::default(), address });
        let me = inner.clone();
        std::thread::spawn(move || me.listen(&listener));
        Ok(Self(inner))
    }

    pub fn port(&self) -> u16 {
        self.0.address.port()
    }

    /// A fresh secret for the QR code; the one before is worthless from now on.
    pub fn invite(&self) -> AppResult<[u8; 32]> {
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(|_| AppError::internal("연결 코드를 만들지 못했습니다."))?;
        self.0.state().invite = Some((secret, Instant::now()));
        Ok(secret)
    }
    pub fn withdraw_invite(&self) {
        self.0.state().invite = None;
    }

    /// The user's answer to the phone that asks. `None` is no.
    pub fn answer(&self, code: &str, scopes: Option<Vec<Scope>>) -> AppResult<()> {
        let mut s = self.0.state();
        // The answer is for the phone whose code was on the screen, not for one that came after it.
        if s.asking.as_ref().is_none_or(|a| a.code != code) {
            return Err(AppError::new(ErrorCode::NotFound, "연결을 기다리는 기기가 없습니다."));
        }
        s.answer = Some(scopes);
        Ok(())
    }
    pub fn asking(&self) -> Option<Asking> {
        self.0.state().asking.clone()
    }

    /// Ends every connection of a phone, for when it has been removed or its rights have changed.
    pub fn drop_device(&self, id: &str) {
        let s = self.0.state();
        for stream in s.connections.iter().filter(|(_, c)| c.device.id == id).filter_map(|(n, _)| s.open.get(n)) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    /// When this returns nobody is listened to and nobody gets an answer any more, however far they had come and whoever
    /// else still holds on to this.
    pub fn stop(&self) {
        {
            let mut s = self.0.state();
            s.off = true;
            s.invite = None;
            s.connections.clear();
            for (_, stream) in s.open.drain() {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
        // Wakes the listener so that it sees this and closes the port.
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from(([127, 0, 0, 1], self.0.address.port())),
            Duration::from_millis(300),
        );
    }

    pub fn connected(&self) -> Vec<String> {
        self.0.connected()
    }

    /// Tells the phones that may know about it.
    pub fn tell(&self, kind: &str, payload: &Value, scope: Scope) {
        let to: Vec<_> = {
            let s = self.0.state();
            s.connections.values().filter(|c| c.device.scopes.contains(&scope)).map(|c| c.sender.clone()).collect()
        };
        for s in to {
            // A dead connection is noticed and cleaned up by its reader.
            let _ = s.send(&json!({ "event": kind, "payload": payload }));
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if !self.0.state().off {
            self.stop();
        }
    }
}

impl State {
    fn is_locked_out(&mut self, ip: IpAddr) -> bool {
        self.failures.retain(|_, (_, at)| at.elapsed() < LOCKOUT);
        self.failures.get(&ip).is_some_and(|(n, _)| *n >= FAILURES)
    }
}

fn switched_off() -> AppError {
    AppError::new(ErrorCode::Cancelled, "컴퓨터에서 휴대폰 연결을 껐습니다.")
}

/// Bucket that refills with time.
struct Allowance {
    left: f64,
    at: Instant,
}
impl Allowance {
    fn take(&mut self) -> bool {
        self.left = (self.left + self.at.elapsed().as_secs_f64() * RATE).min(RATE * 1.5);
        self.at = Instant::now();
        self.left >= 1.0 && {
            self.left -= 1.0;
            true
        }
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn connected(&self) -> Vec<String> {
        let mut ids: Vec<_> = self.state().connections.values().map(|c| c.device.id.clone()).collect();
        ids.sort();
        ids.dedup();
        ids
    }

    fn listen(self: &Arc<Self>, listener: &TcpListener) {
        for (n, stream) in listener.incoming().enumerate() {
            // The networks as they are at this moment: the computer may have moved since the last phone called.
            let near = stream.ok().and_then(|s| {
                let (here, there) = (s.local_addr().ok()?, s.peer_addr().ok()?);
                net::is_near(here, there, &net::own()).then_some((s, there.ip()))
            });
            let mut s = self.state();
            if s.off {
                return;
            }
            let Some((stream, peer)) = near else { continue };
            if s.is_locked_out(peer) || s.open.len() >= CONNECTIONS {
                continue;
            }
            let Ok(own) = stream.try_clone() else { continue };
            s.open.insert(n, own);
            drop(s);
            let me = self.clone();
            std::thread::spawn(move || {
                if let Err(e) = me.serve(n, &stream) {
                    if e.code == ErrorCode::SecurityDenied {
                        me.failed(peer);
                    }
                }
                let _ = stream.shutdown(Shutdown::Both);
                me.state().open.remove(&n);
            });
        }
    }

    fn failed(&self, ip: IpAddr) {
        let mut s = self.state();
        let e = s.failures.entry(ip).or_insert((0, Instant::now()));
        *e = (e.0 + 1, Instant::now());
    }

    fn serve(&self, n: usize, stream: &TcpStream) -> AppResult<()> {
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(Some(GREETING)).map_err(wire::gone)?;
        stream.set_write_timeout(Some(GREETING)).map_err(wire::gone)?;
        let mut kind = [0];
        (&*stream).read_exact(&mut kind).map_err(wire::gone)?;
        match &kind {
            b"P" => self.pair(stream),
            b"S" => self.session(n, stream),
            _ => Err(wire::refused(())),
        }
    }

    fn pair(&self, stream: &TcpStream) -> AppResult<()> {
        let secret = self.state().invite.filter(|(_, at)| at.elapsed() < INVITE_LASTS).map(|(s, _)| s);
        let secret = secret.ok_or_else(|| wire::refused(()))?;
        let mut h = wire::builder(wire::PAIRING)?
            .local_private_key(&self.identity.private)
            .and_then(|b| b.psk(0, &secret))
            .and_then(snow::Builder::build_responder)
            .map_err(wire::refused)?;
        let mut io = stream;
        wire::hear(&mut h, &mut io)?;
        // Whoever knows the secret uses it up. Wrong guesses do not, or any neighbour could spoil the code.
        if self.state().invite.take().is_none_or(|(s, _)| s != secret) {
            return Err(wire::refused(()));
        }
        wire::say(&mut h, &mut io)?;
        wire::hear(&mut h, &mut io)?;
        let key = h.get_remote_static().ok_or_else(|| wire::refused(()))?.to_vec();
        let code = wire::code(&h);
        let (tx, mut rx) = wire::open(h, stream, stream)?;
        let hello: Hello = rx.read()?;
        let who = Asking { name: clean_name(&hello.name), code };
        {
            let mut s = self.state();
            if s.off {
                return Err(switched_off());
            }
            if s.asking.is_some() {
                return tx.send(&json!({ "ok": false, "message": "다른 기기가 연결을 기다리고 있습니다." }));
            }
            s.asking = Some(who.clone());
            s.answer = None;
        }
        self.home.asked(Some(&who));
        let started = Instant::now();
        let scopes = loop {
            let (off, answer) = {
                let mut s = self.state();
                (s.off, s.answer.take())
            };
            // A yes counts for nothing any more once it is switched off.
            if off || started.elapsed() > ANSWER_WITHIN {
                break None;
            }
            if let Some(a) = answer {
                break a;
            }
            std::thread::sleep(Duration::from_millis(80));
        };
        self.state().asking = None;
        self.home.asked(None);
        let Some(scopes) = scopes else {
            return tx.send(&json!({ "ok": false, "message": "컴퓨터에서 허용하지 않았습니다." }));
        };
        let id = short_id(&key);
        self.home.save(Device { id, key, name: who.name, scopes, paired_at: now_rfc3339() })?;
        tx.send(&json!({ "ok": true, "name": self.home.name() }))
    }

    fn session(&self, n: usize, stream: &TcpStream) -> AppResult<()> {
        let mut h = wire::builder(wire::SESSION)?
            .local_private_key(&self.identity.private)
            .and_then(snow::Builder::build_responder)
            .map_err(wire::refused)?;
        let mut io = stream;
        wire::hear(&mut h, &mut io)?;
        let key = h.get_remote_static().ok_or_else(|| wire::refused(()))?.to_vec();
        // Unknown and removed phones look the same: silence.
        let device = self.home.devices().into_iter().find(|d| d.key == key).ok_or_else(|| wire::refused(()))?;
        wire::say(&mut h, &mut io)?;
        let own = stream.try_clone().map_err(wire::gone)?;
        let (tx, mut rx) = wire::open(h, stream, own)?;
        let tx = Arc::new(tx);
        stream.set_read_timeout(Some(SILENCE)).map_err(wire::gone)?;
        // Nothing runs before the phone has proved, with a first message under the new keys, that it is there now
        // and not a recording of an earlier greeting.
        let mut first: Option<Ask> = Some(rx.read()?);
        {
            let mut s = self.state();
            if s.off {
                return Err(switched_off());
            }
            s.connections.insert(n, Connection { device: device.clone(), sender: tx.clone() });
        }
        // Removed, or given other rights, while it was saying hello? Whoever changes them drops what is on the list after
        // storing the change, so between that and this look nothing slips through.
        if self.home.devices().iter().find(|d| d.key == device.key).is_none_or(|d| d.scopes != device.scopes) {
            self.state().connections.remove(&n);
            return Err(wire::refused(()));
        }
        self.home.connected(self.connected());
        let mut allowance = Allowance { left: RATE, at: Instant::now() };
        let result = loop {
            let ask = match first.take().map_or_else(|| rx.read::<Ask>(), Ok) {
                Ok(a) => a,
                Err(e) => break Err(e),
            };
            if ask.id.len() > 64 || ask.command.len() > 64 {
                break Err(wire::refused(()));
            }
            // What was still on its way when it was switched off is not done.
            if self.state().off {
                break Err(switched_off());
            }
            let mut reply = if ask.command == "ping" {
                json!({ "ok": true, "value": { "name": self.home.name() } })
            } else if allowance.take() {
                self.home.call(&device, &ask.id, &ask.command, ask.args)
            } else {
                json!({ "ok": false, "code": "Conflict", "message": "요청이 너무 많습니다. 잠시 뒤 다시 시도하세요." })
            };
            reply["id"] = json!(ask.id);
            if let Err(e) = tx.send(&reply) {
                break Err(e);
            }
        };
        self.state().connections.remove(&n);
        self.home.connected(self.connected());
        result
    }
}

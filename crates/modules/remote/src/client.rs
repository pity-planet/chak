//! The phone's end.

use crate::invite::{text, Invite};
use crate::wire::{self, Sender};
use crate::Identity;
use ol_core::{AppError, AppResult, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender as Reply};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const REACH: Duration = Duration::from_millis(1500);
const REPLY: Duration = Duration::from_secs(8);

/// A computer this phone may talk to. Holds no secret; the phone's own key is kept apart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Computer {
    #[serde(with = "text")]
    pub key: Vec<u8>,
    pub name: String,
    pub places: Vec<String>,
    pub port: u16,
}

fn reach(places: &[String], port: u16) -> AppResult<(TcpStream, String)> {
    for place in places {
        let Ok(found) = (place.as_str(), port).to_socket_addrs() else { continue };
        for a in found {
            if let Ok(s) = TcpStream::connect_timeout(&a, REACH) {
                let _ = s.set_nodelay(true);
                return Ok((s, place.clone()));
            }
        }
    }
    Err(AppError::new(
        ErrorCode::NotFound,
        "컴퓨터를 찾지 못했습니다. 같은 Wi-Fi에 있는지, 컴퓨터에서 ‘휴대폰 연결 허용’을 켰는지 확인하세요.",
    ))
}

/// `show_code` gets the six digits to compare while the user confirms on the computer.
pub fn pair(invite: &Invite, me: &Identity, name: &str, show_code: impl FnOnce(&str)) -> AppResult<Computer> {
    let (stream, _) = reach(&invite.places, invite.port)?;
    stream.set_read_timeout(Some(REPLY)).map_err(wire::gone)?;
    let mut io = &stream;
    io.write_all(b"P").map_err(wire::gone)?;
    let mut h = wire::builder(wire::PAIRING)?
        .local_private_key(&me.private)
        .and_then(|b| b.psk(0, &invite.secret))
        .and_then(snow::Builder::build_initiator)
        .map_err(wire::refused)?;
    wire::say(&mut h, &mut io)?;
    wire::hear(&mut h, &mut io).map_err(|_| {
        AppError::new(
            ErrorCode::SecurityDenied,
            "연결 코드가 만료되었거나 이미 사용되었습니다. 컴퓨터에서 새 코드를 만드세요.",
        )
    })?;
    if h.get_remote_static() != Some(invite.host_key.as_slice()) {
        return Err(wire::refused(()));
    }
    wire::say(&mut h, &mut io)?;
    show_code(&wire::code(&h));
    let (tx, mut rx) = wire::open(h, &stream, &stream)?;
    tx.send(&json!({ "name": name }))?;
    // The user reads, compares and decides.
    stream.set_read_timeout(Some(Duration::from_secs(70))).map_err(wire::gone)?;
    let answer: Value = rx.read()?;
    if answer["ok"] != true {
        let why = answer["message"].as_str().unwrap_or("컴퓨터에서 허용하지 않았습니다.");
        return Err(AppError::new(ErrorCode::PermissionDenied, why.to_owned()));
    }
    Ok(Computer {
        key: invite.host_key.clone(),
        name: crate::clean_name(answer["name"].as_str().unwrap_or_default()),
        places: invite.places.clone(),
        port: invite.port,
    })
}

type Waiting = Arc<Mutex<Option<HashMap<String, Reply<Value>>>>>;

pub struct Session {
    sender: Sender<TcpStream>,
    stream: TcpStream,
    waiting: Waiting,
    prefix: String,
    next: AtomicU64,
}

pub enum News {
    Event {
        kind: String,
        payload: Value,
    },
    /// The connection has ended; nothing follows.
    Lost,
}

impl Session {
    /// Finishes only when the computer has proved that it holds the key from the QR code.
    pub fn connect(to: &Computer, me: &Identity, news: impl Fn(News) + Send + 'static) -> AppResult<Arc<Self>> {
        let (stream, _) = reach(&to.places, to.port)?;
        stream.set_read_timeout(Some(REPLY)).map_err(wire::gone)?;
        stream.set_write_timeout(Some(REPLY)).map_err(wire::gone)?;
        let mut io = &stream;
        io.write_all(b"S").map_err(wire::gone)?;
        let mut h = wire::builder(wire::SESSION)?
            .local_private_key(&me.private)
            .and_then(|b| b.remote_public_key(&to.key))
            .and_then(snow::Builder::build_initiator)
            .map_err(wire::refused)?;
        wire::say(&mut h, &mut io)?;
        wire::hear(&mut h, &mut io).map_err(|e| {
            if e.code == ErrorCode::Cancelled {
                AppError::new(
                    ErrorCode::SecurityDenied,
                    "컴퓨터에서 이 휴대폰의 연결이 해제되었습니다. QR 코드를 다시 찍으세요.",
                )
            } else {
                e
            }
        })?;
        let clone = || stream.try_clone().map_err(wire::gone);
        let (sender, mut rx) = wire::open(h, clone()?, clone()?)?;
        let mut random = [0; 8];
        getrandom::fill(&mut random).map_err(|_| AppError::internal("요청을 보내지 못했습니다. 다시 시도하세요."))?;
        let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
        let me = Arc::new(Self {
            sender,
            stream: clone()?,
            waiting: waiting.clone(),
            prefix: random.iter().map(|b| format!("{b:02x}")).collect(),
            next: AtomicU64::new(1),
        });
        stream.set_read_timeout(None).map_err(wire::gone)?;
        std::thread::spawn(move || {
            while let Ok(v) = rx.read::<Value>() {
                if let Some(kind) = v["event"].as_str() {
                    news(News::Event { kind: kind.to_owned(), payload: v["payload"].clone() });
                } else if let Some(id) = v["id"].as_str() {
                    let to = waiting.lock().unwrap_or_else(PoisonError::into_inner).as_mut().and_then(|w| w.remove(id));
                    if let Some(to) = to {
                        let _ = to.send(v);
                    }
                }
            }
            // Dropping the waiting senders wakes everybody who still hopes for an answer.
            *waiting.lock().unwrap_or_else(PoisonError::into_inner) = None;
            news(News::Lost);
        });
        // Proves this side is live, and starts the session.
        me.call("ping", json!({}))?;
        Ok(me)
    }

    pub fn call(&self, command: &str, args: Value) -> AppResult<Value> {
        let lost = || AppError::new(ErrorCode::Cancelled, "컴퓨터와 연결이 끊어졌습니다.");
        let id = format!("{}-{}", self.prefix, self.next.fetch_add(1, Ordering::SeqCst));
        let (tx, rx) = channel();
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner).as_mut().ok_or_else(lost)?.insert(id.clone(), tx);
        self.sender.send(&json!({ "id": id, "command": command, "args": args }))?;
        let answer = rx.recv_timeout(REPLY).map_err(|e| match e {
            std::sync::mpsc::RecvTimeoutError::Timeout => {
                AppError::new(ErrorCode::Timeout, "컴퓨터가 응답하지 않습니다.")
            }
            std::sync::mpsc::RecvTimeoutError::Disconnected => lost(),
        })?;
        if answer["ok"] == true {
            return Ok(answer["value"].clone());
        }
        let code = serde_json::from_value(answer["code"].clone()).unwrap_or(ErrorCode::Internal);
        Err(AppError::new(code, answer["message"].as_str().unwrap_or("실행하지 못했습니다.").to_owned()))
    }

    /// Round trip in milliseconds. Also what keeps the connection from being taken for dead.
    pub fn ping(&self) -> AppResult<f64> {
        let t = Instant::now();
        self.call("ping", json!({}))?;
        Ok(t.elapsed().as_secs_f64() * 1000.0)
    }
}

impl Session {
    pub fn close(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

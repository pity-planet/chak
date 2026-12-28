//! The first meeting of two computers. Anybody in the network could stand between them, so both show a number that is
//! made of what each side saw. The side that called has to commit itself before it learns what the other adds, which
//! leaves somebody in between one guess in a million, once.

use crate::{digest, random};
use ol_core::{AppError, AppResult};
use ol_remote::wire::{self, Receiver, Sender};
use ol_remote::{clean_name, Identity};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::TcpStream;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    name: String,
    system: String,
    /// What the caller has committed itself to, or what the other side adds.
    secret: [u8; 32],
}

/// Both have the other's key; whether it is the right one is for the user to say.
pub struct Met {
    pub key: Vec<u8>,
    pub name: String,
    pub system: String,
    pub code: String,
    tx: Sender<TcpStream>,
    rx: Receiver<TcpStream>,
}

fn code(hash: &[u8], theirs: &[u8; 32], mine: &[u8; 32]) -> String {
    let d = digest(&[b"chak number", hash, theirs, mine]);
    format!("{:06}", u32::from_be_bytes([d[0], d[1], d[2], d[3]]) % 1_000_000)
}

pub fn meet(stream: &TcpStream, me: &Identity, name: &str, system: &str, calls: bool) -> AppResult<Met> {
    let b = wire::builder(wire::MEETING)?.local_private_key(&me.private).map_err(wire::refused)?;
    let mut io = stream;
    let mut h = if calls { b.build_initiator() } else { b.build_responder() }.map_err(wire::refused)?;
    for turn in 0..3 {
        if (turn % 2 == 0) == calls {
            wire::say(&mut h, &mut io)?;
        } else {
            wire::hear(&mut h, &mut io)?;
        }
    }
    let key = h.get_remote_static().ok_or_else(|| wire::refused(()))?.to_vec();
    let hash = h.get_handshake_hash().to_vec();
    let clone = || stream.try_clone().map_err(wire::gone);
    let (tx, mut rx) = wire::open(h, clone()?, clone()?)?;
    let own: [u8; 32] = random()?;
    let say = |secret| tx.send(&Hello { name: name.to_owned(), system: system.to_owned(), secret });
    let (hello, code) = if calls {
        say(digest(&[&own]))?;
        let other: Hello = rx.read()?;
        tx.send(&own)?;
        let c = code(&hash, &other.secret, &own);
        (other, c)
    } else {
        let other: Hello = rx.read()?;
        say(own)?;
        let shown: [u8; 32] = rx.read()?;
        if digest(&[&shown]) != other.secret {
            return Err(wire::refused(()));
        }
        let c = code(&hash, &own, &shown);
        (other, c)
    };
    let system = if hello.system == "Windows" { "Windows" } else { "macOS" }.to_owned();
    Ok(Met { key, name: clean_name(&hello.name), system, code, tx, rx })
}

impl Met {
    /// Says what the user here has answered and waits for what the one there does. Yes only when both say so.
    pub fn agree(mut self, yes: bool) -> AppResult<()> {
        self.tx.send(&json!({ "same": yes }))?;
        if !yes {
            return Err(AppError::new(ol_core::ErrorCode::Cancelled, "연결하지 않았습니다."));
        }
        let other: serde_json::Value = self.rx.read()?;
        if other["same"] == true {
            Ok(())
        } else {
            Err(AppError::new(ol_core::ErrorCode::Cancelled, "상대 기기에서 연결하지 않았습니다."))
        }
    }
}

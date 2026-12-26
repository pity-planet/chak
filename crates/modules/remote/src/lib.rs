//! The connection between a computer and a phone the user has paired with it, for both ends.
//!
//! Noise (the protocol family behind WireGuard) gives encryption and proves both sides at once: a phone is its key, and
//! a phone that has been removed cannot even finish the greeting. There is no web server, so nothing a browser on the
//! same network could talk to.

pub mod client;
pub mod host;
pub mod invite;
pub mod net;
pub mod wire;

use ol_core::{AppError, AppResult};
use serde::{Deserialize, Serialize};

pub const PORT: u16 = 47_625;

/// Private and public half of an X25519 key.
#[derive(Clone)]
pub struct Identity {
    pub private: Vec<u8>,
    pub public: Vec<u8>,
}

impl Identity {
    pub fn new() -> AppResult<Self> {
        let k = wire::builder(wire::SESSION)?
            .generate_keypair()
            .map_err(|_| AppError::internal("보안 키를 만들지 못했습니다."))?;
        Ok(Self { private: k.private, public: k.public })
    }
    /// 64 bytes for a vault.
    pub fn to_bytes(&self) -> Vec<u8> {
        [self.private.as_slice(), &self.public].concat()
    }
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        (b.len() == 64).then(|| Self { private: b[..32].to_vec(), public: b[32..].to_vec() })
    }
}

/// What a phone may do. Nothing outside this list exists for it, whatever it asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// See the state: timer, music, agents, volume.
    Status,
    /// Volume, brightness, desktops, window places.
    Control,
    /// Open one of the apps the user put into the Dock list.
    Launch,
    Media,
    Timer,
}
impl Scope {
    pub const ALL: [Self; 5] = [Self::Status, Self::Control, Self::Launch, Self::Media, Self::Timer];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// Short name of the key, for lists and the activity log.
    pub id: String,
    #[serde(with = "invite::text")]
    pub key: Vec<u8>,
    pub name: String,
    pub scopes: Vec<Scope>,
    pub paired_at: String,
}

/// Eight characters a person can compare.
pub fn short_id(key: &[u8]) -> String {
    let h = key.iter().fold(0xcbf2_9ce4_8422_2325_u64, |a, b| (a ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    format!("{:08x}", (h >> 32) ^ (h & 0xffff_ffff))
}

/// Names come from the other side: no control characters, no novels.
pub fn clean_name(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).take(40).collect();
    let s = s.trim();
    if s.is_empty() {
        "이름 없는 기기".into()
    } else {
        s.into()
    }
}

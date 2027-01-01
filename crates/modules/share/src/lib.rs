//! Computers of the same person that use one clipboard and hand each other files. No server and no account: they find each
//! other in the network they are both in, and talk directly and encrypted. A computer is its key; keys are exchanged
//! once, while somebody compares a number on both screens.

pub mod call;
pub mod desk;
pub mod files;
pub mod link;
pub mod meet;

pub use files::{Transfer, Way};
pub use link::{Clip, Home, Reach, Share, Status};

use ol_remote::invite::text;
use serde::{Deserialize, Serialize};

pub const PORT: u16 = 47_627;

/// Another computer of the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: String,
    #[serde(with = "text")]
    pub key: Vec<u8>,
    pub name: String,
    /// "macOS", "Windows": only for the picture next to the name.
    pub system: String,
    pub paired_at: String,
    /// What is copied here can be pasted there, and the other way round.
    pub clipboard: bool,
    /// Files from it wait for a yes.
    pub ask: bool,
    /// Its mouse and keyboard may be used here.
    #[serde(default)]
    pub hands: bool,
    /// Clockwise from the left, 1..4. Zero keeps manual control.
    #[serde(default)]
    pub side: u8,
    #[serde(default)]
    pub pressure: u8,
    /// Where it was seen last.
    #[serde(default)]
    pub place: Option<std::net::SocketAddr>,
}

/// What the mouse and the keyboard of another computer do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case", deny_unknown_fields)]
pub enum Hand {
    Pulse,
    Land {
        screen: u16,
        side: u8,
        along: u16,
    },
    Enter {
        side: u8,
        along: u16,
    },
    /// The buttons that are down, how far it went in points, and the wheel, 120 for a notch.
    Mouse {
        b: u8,
        x: i32,
        y: i32,
        w: i32,
    },
    /// What is held, in the form of a USB keyboard: the eight that go with others, nothing, and six more.
    Keys {
        k: [u8; 8],
    },
    /// A key for sound or music by its USB number, or zero when it is let go.
    Media {
        m: u16,
    },
}

pub(crate) fn random<const N: usize>() -> ol_core::AppResult<[u8; N]> {
    let mut r = [0; N];
    getrandom::fill(&mut r).map_err(|_| ol_core::AppError::internal("연결을 준비하지 못했습니다."))?;
    Ok(r)
}
pub(crate) fn digest(parts: &[&[u8]]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    parts.iter().for_each(|p| h.update(p));
    h.finalize().into()
}

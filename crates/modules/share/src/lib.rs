//! Computers of the same person that use one clipboard and hand each other files. No server and no account: they find each
//! other in the network they are both in, and talk directly and encrypted. A computer is its key; keys are exchanged
//! once, while somebody compares a number on both screens.

pub mod call;
pub mod files;
pub mod link;
pub mod meet;

pub use files::{Transfer, Way};
pub use link::{Clip, Home, Share, Status};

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
    /// Where it was seen last.
    #[serde(default)]
    pub place: Option<std::net::SocketAddr>,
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

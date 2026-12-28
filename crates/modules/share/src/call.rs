//! How computers find each other: a short call to everybody in the network, and an answer to whoever called. The call
//! says who it is only to those who already have the caller's key: to everybody else it is noise that is different each
//! time. The name is only in it while the user is connecting a new computer.

use crate::{digest, random};
use ol_core::AppResult;
use ol_remote::clean_name;

const MARK: &[u8; 5] = b"chak1";
const WHO: &[u8] = b"chak share call";
const FIXED: usize = 5 + 1 + 2 + 16 + 16;

#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    /// Wants to be answered.
    pub asks: bool,
    pub port: u16,
    nonce: [u8; 16],
    tag: [u8; 16],
    /// Set while it can be connected with.
    pub name: Option<String>,
}

fn tag(key: &[u8], nonce: &[u8; 16]) -> [u8; 16] {
    let d = digest(&[WHO, key, nonce]);
    std::array::from_fn(|i| d[i])
}

impl Call {
    pub fn new(key: &[u8], port: u16, asks: bool, name: Option<String>) -> AppResult<Self> {
        let nonce = random()?;
        Ok(Self { asks, port, nonce, tag: tag(key, &nonce), name })
    }
    pub fn is_from(&self, key: &[u8]) -> bool {
        tag(key, &self.nonce) == self.tag
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut b = MARK.to_vec();
        b.push(u8::from(self.asks) | (u8::from(self.name.is_some()) << 1));
        b.extend_from_slice(&self.port.to_be_bytes());
        b.extend_from_slice(&self.nonce);
        b.extend_from_slice(&self.tag);
        b.extend_from_slice(self.name.as_deref().unwrap_or_default().as_bytes());
        b
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let rest = b.strip_prefix(MARK).filter(|_| (FIXED..=FIXED + 200).contains(&b.len()))?;
        let port = u16::from_be_bytes([rest[1], rest[2]]);
        let name = (rest[0] & 2 != 0).then(|| clean_name(&String::from_utf8_lossy(&rest[35..])));
        (port > 0).then_some(Self {
            asks: rest[0] & 1 != 0,
            port,
            nonce: rest[3..19].try_into().ok()?,
            tag: rest[19..35].try_into().ok()?,
            name,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn only_those_with_the_key_know_who_calls() {
        let (me, other) = ([7; 32], [8; 32]);
        let c = Call::new(&me, 47_627, true, None).unwrap();
        let b = c.encode();
        let heard = Call::decode(&b).unwrap();
        assert_eq!(heard, c);
        assert!(heard.is_from(&me) && !heard.is_from(&other));
        // The next one looks nothing like it.
        let next = Call::new(&me, 47_627, true, None).unwrap().encode();
        assert_ne!(b[8..], next[8..]);
        let named = Call::new(&me, 1, false, Some("거실 PC\n".into())).unwrap().encode();
        assert_eq!(Call::decode(&named).unwrap().name.as_deref(), Some("거실 PC"));
        for n in 0..b.len() {
            assert!(Call::decode(&b[..n]).is_none());
        }
        assert!(Call::decode(&[b.clone(), vec![b'a'; 300]].concat()).is_none());
    }
}

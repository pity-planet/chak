//! What the QR code says: where the computer is, which key it has, and a secret that is good once and briefly.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ol_core::{AppError, AppResult};

pub const SCHEME: &str = "operating-layer:";

#[derive(Debug, Clone, PartialEq)]
pub struct Invite {
    pub host_key: Vec<u8>,
    pub secret: [u8; 32],
    pub port: u16,
    /// Names and addresses to try, best first.
    pub places: Vec<String>,
}

impl Invite {
    pub fn encode(&self) -> String {
        format!(
            "{SCHEME}1.{}.{}.{}.{}",
            URL_SAFE_NO_PAD.encode(&self.host_key),
            URL_SAFE_NO_PAD.encode(self.secret),
            self.port,
            self.places.join(",")
        )
    }

    pub fn decode(s: &str) -> AppResult<Self> {
        let bad = || AppError::invalid("이 QR 코드는 Operating Layer의 연결 코드가 아닙니다.");
        let s = s.trim();
        if s.len() > 1000 {
            return Err(bad());
        }
        let mut parts = s.strip_prefix(SCHEME).ok_or_else(bad)?.splitn(5, '.');
        let mut next = || parts.next().ok_or_else(bad);
        if next()? != "1" {
            return Err(AppError::invalid("더 새로운 버전의 연결 코드입니다. 앱을 업데이트하세요."));
        }
        let host_key = URL_SAFE_NO_PAD.decode(next()?).map_err(|_| bad())?;
        let secret = URL_SAFE_NO_PAD.decode(next()?).map_err(|_| bad())?;
        let port = next()?.parse().ok().filter(|p| *p > 0).ok_or_else(bad)?;
        let places: Vec<String> = next()?.split(',').filter(|p| is_place(p)).take(8).map(str::to_owned).collect();
        if host_key.len() != 32 || places.is_empty() {
            return Err(bad());
        }
        Ok(Self { host_key, secret: secret.try_into().map_err(|_| bad())?, port, places })
    }
}

/// An address or a host name; nothing that could mean anything else.
fn is_place(p: &str) -> bool {
    !p.is_empty() && p.len() <= 120 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:%".contains(&b))
}

/// Keys as text in stored JSON.
pub mod text {
    use super::*;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&URL_SAFE_NO_PAD.encode(v))
    }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<Vec<u8>, D::Error> {
        URL_SAFE_NO_PAD.decode(String::deserialize(d)?).map_err(|_| serde::de::Error::custom("key"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_and_nonsense() {
        let i = Invite {
            host_key: vec![7; 32],
            secret: [9; 32],
            port: 47_625,
            places: vec!["Mac.local".into(), "192.168.0.7".into(), "fe80::1%en0".into()],
        };
        assert_eq!(Invite::decode(&i.encode()).unwrap(), i);
        let good = i.encode();
        for bad in ["", "https://example.com", "operating-layer:2.x", &good[..60], &good.replace("47625", "0")] {
            assert!(Invite::decode(bad).is_err(), "{bad}");
        }
        let odd = good.replace("Mac.local", "a b;rm");
        assert_eq!(Invite::decode(&odd).unwrap().places.len(), 2);
    }
}

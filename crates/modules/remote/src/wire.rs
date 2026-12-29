//! Encrypted messages over a byte stream.

use ol_core::{AppError, AppResult, ErrorCode};
use serde::de::DeserializeOwned;
use serde::Serialize;
use snow::{Builder, HandshakeState, StatelessTransportState};
use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// First meeting: both keys are new to each other, the secret from the QR code vouches for them.
pub const PAIRING: &str = "Noise_XXpsk0_25519_ChaChaPoly_BLAKE2s";
/// Every later one: the phone already knows the computer's key and shows its own, encrypted.
/// Two computers in front of the same person, who compares a number on both. Nothing is known beforehand.
pub const MEETING: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
pub const SESSION: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"operating-layer/1";

/// Plain bytes in one packet; the rest is the seal and a mark whether more follows.
const CHUNK: usize = 16_000;
/// Plain bytes in one packet of a file or a picture.
pub const RAW: usize = 64_000;
const BYTES: u8 = 2;
const LARGEST: usize = 512 * 1024;
const WHOLE_WITHIN: Duration = Duration::from_secs(30);

pub fn builder(pattern: &'static str) -> AppResult<Builder<'static>> {
    let params = pattern.parse().map_err(|_| AppError::internal("암호화 연결을 준비하지 못했습니다."))?;
    Builder::new(params).prologue(PROLOGUE).map_err(refused)
}

pub fn refused<E>(_: E) -> AppError {
    AppError::new(ErrorCode::SecurityDenied, "상대를 확인하지 못해 연결하지 않았습니다.")
}
pub fn gone(e: std::io::Error) -> AppError {
    match e.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => AppError::new(ErrorCode::Timeout, "응답이 없습니다."),
        _ => AppError::new(ErrorCode::Cancelled, "연결이 끊어졌습니다."),
    }
}

pub fn write_packet(w: &mut impl Write, data: &[u8]) -> AppResult<()> {
    let len = u16::try_from(data.len()).map_err(|_| AppError::internal("보낼 내용이 너무 큽니다."))?;
    let mut all = Vec::with_capacity(data.len() + 2);
    all.extend_from_slice(&len.to_be_bytes());
    all.extend_from_slice(data);
    w.write_all(&all).map_err(gone)
}
pub fn read_packet(r: &mut impl Read) -> AppResult<Vec<u8>> {
    let mut len = [0; 2];
    r.read_exact(&mut len).map_err(gone)?;
    let mut data = vec![0; usize::from(u16::from_be_bytes(len))];
    r.read_exact(&mut data).map_err(gone)?;
    Ok(data)
}

pub fn say(h: &mut HandshakeState, w: &mut impl Write) -> AppResult<()> {
    let mut out = [0; 1024];
    let n = h.write_message(&[], &mut out).map_err(refused)?;
    write_packet(w, &out[..n])
}
pub fn hear(h: &mut HandshakeState, r: &mut impl Read) -> AppResult<()> {
    let data = read_packet(r)?;
    if data.len() > 1024 {
        return Err(refused(()));
    }
    h.read_message(&data, &mut [0; 1024]).map(drop).map_err(refused)
}

/// Six digits both screens show, so the user can see that no third party sits in between.
pub fn code(h: &HandshakeState) -> String {
    let b = h.get_handshake_hash();
    format!("{:06}", u32::from_be_bytes([b[0], b[1], b[2], b[3]]) % 1_000_000)
}

pub struct Sender<W> {
    keys: Arc<StatelessTransportState>,
    out: Mutex<W>,
    count: AtomicU64,
}
pub struct Receiver<R> {
    keys: Arc<StatelessTransportState>,
    from: R,
    /// The number every next packet must carry. A repeated, dropped or reordered one ends the connection.
    count: u64,
}

pub fn open<R: Read, W: Write>(h: HandshakeState, r: R, w: W) -> AppResult<(Sender<W>, Receiver<R>)> {
    let keys = Arc::new(h.into_stateless_transport_mode().map_err(refused)?);
    Ok((
        Sender { keys: keys.clone(), out: Mutex::new(w), count: AtomicU64::new(0) },
        Receiver { keys, from: r, count: 0 },
    ))
}

impl<W: Write> Sender<W> {
    pub fn send(&self, message: &impl Serialize) -> AppResult<()> {
        self.send_with(message, &[])
    }
    /// A message and the bytes it is about. Held until all of it is out, so parts of two never mix.
    pub fn send_with(&self, message: &impl Serialize, bytes: &[u8]) -> AppResult<()> {
        let data = serde_json::to_vec(message).map_err(|_| AppError::internal("내용을 보내지 못했습니다."))?;
        if data.len() > LARGEST {
            return Err(AppError::internal("보낼 내용이 너무 큽니다."));
        }
        let mut out = self.out.lock().unwrap_or_else(PoisonError::into_inner);
        let mut parts = data.chunks(CHUNK).peekable();
        while let Some(p) = parts.next() {
            self.packet(&mut *out, u8::from(parts.peek().is_some()), p)?;
        }
        bytes.chunks(RAW).try_for_each(|p| self.packet(&mut *out, BYTES, p))
    }
    /// Up to `RAW` bytes of a file. Only for connections that one thread writes to.
    pub fn send_bytes(&self, bytes: &[u8]) -> AppResult<()> {
        self.packet(&mut *self.out.lock().unwrap_or_else(PoisonError::into_inner), BYTES, bytes)
    }
    fn packet(&self, out: &mut W, mark: u8, part: &[u8]) -> AppResult<()> {
        let mut plain = Vec::with_capacity(part.len() + 1);
        plain.push(mark);
        plain.extend_from_slice(part);
        let mut sealed = vec![0; plain.len() + 16];
        let n = self.count.fetch_add(1, Ordering::SeqCst);
        let len = self.keys.write_message(n, &plain, &mut sealed).map_err(refused)?;
        write_packet(out, &sealed[..len])
    }
}

impl<R: Read> Receiver<R> {
    /// What it reads from. A copy of a socket has a patience of its own on Windows, so it is set here and not on the
    /// socket the copy was made of.
    pub fn source(&self) -> &R {
        &self.from
    }
    /// The next piece of a file, never empty.
    pub fn read_bytes(&mut self) -> AppResult<Vec<u8>> {
        let sealed = read_packet(&mut self.from)?;
        let mut plain = vec![0; sealed.len()];
        let len = self.keys.read_message(self.count, &sealed, &mut plain).map_err(refused)?;
        self.count += 1;
        plain.truncate(len);
        if len < 2 || plain[0] != BYTES {
            return Err(refused(()));
        }
        plain.remove(0);
        Ok(plain)
    }
    pub fn read<T: DeserializeOwned>(&mut self) -> AppResult<T> {
        let mut all = Vec::new();
        let mut began = None;
        loop {
            let sealed = read_packet(&mut self.from)?;
            // A message that never ends, piece by piece, would hold the connection for ever.
            if began.get_or_insert_with(Instant::now).elapsed() > WHOLE_WITHIN {
                return Err(refused(()));
            }
            let mut plain = vec![0; sealed.len()];
            let len = self.keys.read_message(self.count, &sealed, &mut plain).map_err(refused)?;
            self.count += 1;
            let (more, part) = plain[..len].split_first().ok_or_else(|| refused(()))?;
            if all.len() + part.len() > LARGEST || *more > 1 || (*more != 0 && part.is_empty()) {
                return Err(refused(()));
            }
            all.extend_from_slice(part);
            if *more == 0 {
                break;
            }
        }
        serde_json::from_slice(&all).map_err(|_| AppError::invalid("받은 내용을 읽지 못했습니다."))
    }
}

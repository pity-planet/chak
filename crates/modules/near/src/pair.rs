//! The first time. This computer shows itself in the settings of the phone, under Developer, and the phone asks for six
//! digits that are shown here. What both keep of it stays on the two.

use idevice::remote_pairing::{PairableHost, PairableHostInfo, RpPairingFile, RpPairingSocket};
use mdns_sd::{ServiceDaemon, ServiceInfo};
use ol_core::{AppError, AppResult, ErrorCode};
use std::time::Duration;

/// Who this computer is for the phones, and the phones it knows. Whoever has this may use them.
#[derive(Clone)]
pub struct Keys {
    file: RpPairingFile,
    /// By this a phone knows this computer again in the network.
    own: [u8; 16],
}
impl Keys {
    pub fn new(name: &str) -> Self {
        let mut file = RpPairingFile::generate(name);
        // Made of the name otherwise, which is the same at every computer with this app.
        file.identifier = crate::link::number().to_string().to_uppercase();
        Self { file, own: PairableHostInfo::generate(name, "").alt_irk }
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        [self.own.as_slice(), &self.file.to_bytes()].concat()
    }
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        let (own, file) = b.split_first_chunk::<16>()?;
        Some(Self { file: RpPairingFile::from_bytes(file).ok()?, own: *own })
    }
    /// Whether a phone has been paired with them.
    pub fn paired(&self) -> bool {
        self.file.alt_irk().is_some()
    }
    pub(crate) fn file_mut(&mut self) -> &mut RpPairingFile {
        &mut self.file
    }
    pub fn file(&self) -> &RpPairingFile {
        &self.file
    }
}
/// What the settings of the phone are told of this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone {
    pub name: String,
    pub model: String,
}

fn failed(_what: &str) -> impl FnOnce(String) -> AppError + '_ {
    move |_| AppError::new(ErrorCode::Internal, "아이폰을 페어링하지 못했습니다. 다시 하세요.")
}
/// Waits so long for a phone whose person chooses this computer. `show` hears the six digits.
pub fn wait(keys: &mut Keys, name: &str, time: Duration, show: impl Fn(String) + Send + Sync) -> AppResult<Phone> {
    wait_until(keys, name, time, show, &std::sync::atomic::AtomicBool::new(false))
}
pub fn wait_until(
    keys: &mut Keys,
    name: &str,
    time: Duration,
    show: impl Fn(String) + Send + Sync,
    finished: &std::sync::atomic::AtomicBool,
) -> AppResult<Phone> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| failed("runtime")(e.to_string()))?;
    rt.block_on(async {
        let l = tokio::net::TcpListener::bind(("0.0.0.0", 0)).await.map_err(|e| failed("listen")(e.to_string()))?;
        let port = l.local_addr().map_err(|e| failed("listen")(e.to_string()))?.port();
        let info = PairableHostInfo {
            name: name.to_owned(),
            // The phone only lists computers, and only knows the names of these.
            model: "Mac17,7".into(),
            identifier: keys.file.identifier().to_owned(),
            alt_irk: keys.own,
            ..PairableHostInfo::default()
        };
        let mdns = ServiceDaemon::new().map_err(|e| failed("mdns")(e.to_string()))?;
        // Longer than the names of others may be, and refused without a word otherwise.
        mdns.set_service_name_len_max(30).map_err(|e| failed("mdns")(e.to_string()))?;
        let id = keys.file.identifier().to_owned();
        let txt = info.mdns_txt_records(&id);
        let host = format!("{}.local.", id.split('.').next().unwrap_or("chak"));
        let service = ServiceInfo::new("_remotepairing-pairable-host._tcp.local.", &id, &host, "", port, &txt[..])
            .map_err(|e| failed("mdns")(e.to_string()))?
            .enable_addr_auto();
        mdns.register(service).map_err(|e| failed("mdns")(e.to_string()))?;
        eprintln!("near: waits for a phone at port {port}");
        let one = async {
            loop {
                let (c, _) = l.accept().await.map_err(|e| failed("accept")(e.to_string()))?;
                eprintln!("near: a phone has come");
                let _ = c.set_nodelay(true);
                let mut host = PairableHost::new(RpPairingSocket::new_device(c), info.clone());
                if let Ok(p) = host
                    .accept(&mut keys.file, |pin| {
                        show(pin);
                        std::future::ready(())
                    })
                    .await
                {
                    return Ok(Phone { name: p.name, model: p.model });
                }
                // A failed attempt can be retried within the same waiting period.
            }
        };
        let r = tokio::select! {
            result = tokio::time::timeout(time, one) => result.unwrap_or_else(|_| {
                Err(AppError::new(ErrorCode::NotFound, "아이폰에서 이 PC를 선택하세요."))
            }),
            _ = cancelled(finished) => Err(AppError::internal("케이블 페어링이 끝났습니다.")),
        };
        let _ = mdns.shutdown();
        r
    })
}

pub(crate) async fn cancelled(finished: &std::sync::atomic::AtomicBool) {
    while !finished.load(std::sync::atomic::Ordering::Acquire) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_kept_whole() {
        let k = Keys::new("a");
        let again = Keys::from_bytes(&k.to_bytes()).unwrap();
        assert_eq!((again.own, again.file.identifier()), (k.own, k.file.identifier()));
        assert_ne!(Keys::new("a").file.identifier(), k.file.identifier());
        assert!(!again.paired() && Keys::from_bytes(b"short").is_none());
    }
}

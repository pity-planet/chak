//! The way to a paired phone: found in the network by what only the two know, then one line under a key of its own that
//! everything goes through. The screen comes as it is made, and touches go as touches.

use crate::pair::Keys;
use idevice::remote_pairing::{connect_tls_psk_tunnel_native, PeerDevice, RemotePairingClient, RpPairingSocket};
use idevice::rsd::RsdHandshake;
use idevice::services::core_device::display_stream as show;
use idevice::tcp::{adapter::Adapter, handle::AdapterHandle, handle::UdpSocketHandle};
use idevice::IdeviceError;
use mdns_sd::{ServiceDaemon, ServiceEvent};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;

const SCREEN: &str = "com.apple.coredevice.displayservice";
/// What went wrong, for the log only.
type Fault = String;
fn at<E: std::fmt::Debug>(what: &'static str) -> impl FnOnce(E) -> Fault {
    move |e| format!("{what}: {e:?}")
}

pub(crate) fn device_fault(e: IdeviceError) -> Fault {
    match e {
        IdeviceError::DeviceLocked | IdeviceError::PasswordProtected => "locked".into(),
        IdeviceError::DeveloperModeNotEnabled => "developer-off".into(),
        _ => "service interrupted".into(),
    }
}

#[test]
fn observed_errors_only() {
    assert_eq!(device_fault(IdeviceError::DeviceLocked), "locked");
    assert_eq!(device_fault(IdeviceError::PasswordProtected), "locked");
    assert_eq!(device_fault(IdeviceError::DeveloperModeNotEnabled), "developer-off");
    assert_eq!(device_fault(IdeviceError::PairingDialogResponsePending), "service interrupted");
}

/// Where the phone is, if it shows itself within that time. It has another name each time; the key tells which it is.
pub async fn find(keys: &Keys, time: Duration) -> Option<SocketAddr> {
    let irk = keys.file().alt_irk()?.to_vec();
    let mdns = ServiceDaemon::new().ok()?;
    let found = mdns.browse("_remotepairing._tcp.local.").ok()?;
    let one = async {
        while let Ok(e) = found.recv_async().await {
            let ServiceEvent::ServiceResolved(s) = e else { continue };
            let (Some(id), Some(tag)) = (s.get_property_val_str("identifier"), s.get_property_val_str("authTag"))
            else {
                continue;
            };
            if !PeerDevice::validate_auth_tag(&irk, id, tag) {
                continue;
            }
            let ips = s.get_addresses_v4();
            // The network of this computer itself is the shortest way.
            let own = |ip: &std::net::Ipv4Addr| ip.octets()[..3] == [192, 168, 137];
            if let Some(ip) = ips.iter().find(|ip| own(ip)).or_else(|| ips.iter().next()) {
                return Some(SocketAddr::new(IpAddr::V4(*ip), s.get_port()));
            }
        }
        None
    };
    let r = tokio::time::timeout(time, one).await.ok().flatten();
    let _ = mdns.shutdown();
    r
}

/// The open way: whatever is offered at the other end is reached through it.
pub struct Way {
    line: AdapterHandle,
    offers: RsdHandshake,
}
impl Way {
    pub async fn open(keys: &Keys, to: SocketAddr) -> Result<Self, Fault> {
        let c = TcpStream::connect(to).await.map_err(at("reach"))?;
        let _ = c.set_nodelay(true);
        let mut file = keys.file().clone();
        let mut pair = RemotePairingClient::new(RpPairingSocket::new(c), "chak");
        pair.attempt_pair_verify().await.map_err(device_fault)?;
        pair.validate_pairing(&mut file).await.map_err(|e| match e {
            IdeviceError::RemotePairing(idevice::remote_pairing::errors::RemotePairingError::PairVerifyFailed) => {
                "pair-refused".to_string()
            }
            other => device_fault(other),
        })?;
        let port = pair.create_tcp_listener().await.map_err(device_fault)?;
        let c = TcpStream::connect(SocketAddr::new(to.ip(), port)).await.map_err(at("line"))?;
        let _ = c.set_nodelay(true);
        let tunnel = connect_tls_psk_tunnel_native(c, pair.encryption_key()).await.map_err(at("key"))?;
        let info = tunnel.info.clone();
        let ip = |s: &str| s.parse::<IpAddr>().map_err(at("address"));
        let line = Adapter::new(Box::new(tunnel.into_inner()), ip(&info.client_address)?, ip(&info.server_address)?);
        let mut line = line.to_async_handle();
        let c = line.connect(info.server_rsd_port).await.map_err(at("list"))?;
        let offers = RsdHandshake::new(c).await.map_err(at("offers"))?;
        Ok(Self { line, offers })
    }
    pub(crate) fn parts(&mut self) -> (&mut AdapterHandle, &mut RsdHandshake) {
        (&mut self.line, &mut self.offers)
    }
    /// Opens it, and sees to it that the phone also serves its screen.
    pub async fn ready(keys: &Keys, to: SocketAddr, dir: &std::path::Path) -> Result<Self, Fault> {
        let mut way = Self::open(keys, to).await?;
        if way.has(SCREEN) {
            return Ok(way);
        }
        crate::image::put(&mut way, dir).await.map_err(|e| match e.as_str() {
            "locked" | "developer-off" => e,
            _ => "developer-image: failed".to_owned(),
        })?;
        // It takes a moment until all of it is offered.
        for _ in 0..20 {
            drop(way);
            tokio::time::sleep(Duration::from_millis(500)).await;
            way = Self::open(keys, to).await?;
            if way.has(SCREEN) {
                return Ok(way);
            }
        }
        Err("the image is on, and still no screen".into())
    }
    /// One of the services it offers.
    pub async fn service<S: idevice::RsdService>(&mut self) -> Result<S, Fault> {
        S::connect_rsd(&mut self.line, &mut self.offers).await.map_err(device_fault)
    }
    /// All it says it can do, each with the service it belongs to.
    pub fn features(&self) -> Vec<String> {
        let of = |(name, s): (&String, &idevice::rsd::RsdService)| {
            let all = s.features.clone().unwrap_or_default();
            all.into_iter().map(|f| format!("{name}: {f}")).collect::<Vec<_>>()
        };
        let mut all: Vec<_> = self.offers.services.iter().flat_map(of).collect();
        all.sort();
        all
    }
    /// Which one it is, as Apple counts them.
    pub fn model(&self) -> String {
        let v = self.offers.properties.get("ProductType").and_then(|v| v.as_string());
        v.unwrap_or_default().to_owned()
    }
    pub fn has(&self, service: &str) -> bool {
        self.offers.services.contains_key(service)
    }
    pub fn version(&self) -> String {
        let v = self.offers.properties.get("OSVersion").and_then(|v| v.as_string());
        v.unwrap_or_default().to_owned()
    }
    pub fn offers(&self) -> Vec<&str> {
        self.offers.services.keys().map(String::as_str).collect()
    }
    /// Asks the service of the screen without beginning it.
    pub(crate) async fn display(&mut self) -> Result<show::DisplayServiceClient<Box<dyn idevice::ReadWrite>>, Fault> {
        self.offers.connect(&mut self.line).await.map_err(device_fault)
    }
    /// Begins the screen. The pictures come at the place that is returned.
    pub async fn screen(&mut self) -> Result<Screen, Fault> {
        self.screen_of(1).await
    }
    /// The same of another display, where the phone has one.
    pub async fn screen_of(&mut self, display: i64) -> Result<Screen, Fault> {
        let at_here = self.line.bind_udp(0).await.map_err(at("place"))?;
        let mut client: show::DisplayServiceClient<Box<dyn idevice::ReadWrite>> =
            self.offers.connect(&mut self.line).await.map_err(device_fault)?;
        let ssrc = rand();
        let session = number();
        let info = show::CallInfoBlob {
            call_id: rand(),
            client_version: 1,
            device_type: "Mac17,7".into(),
            framework_version: "2205.3.1".into(),
            os_version: "26A5279m".into(),
            ..Default::default()
        };
        let offer =
            show::build_screen_video_offer(&session.to_string().to_uppercase(), &info, ssrc).map_err(at("offer"))?;
        let (host, peer) = (self.line.host_ip().to_string(), self.line.peer_ip().to_string());
        let ask =
            show::build_start_video_parameters(&host, at_here.local_port(), &peer, 0, offer, 140, display, session);
        let answer = client.start_media_stream(ask).await.map_err(device_fault)?;
        let port = port_of(&answer);
        Ok(Screen {
            line: at_here,
            peer: port,
            ssrc,
            hevc: show::HevcDepacketizer::new(),
            client,
            from: None,
            high: 0,
            lost: 0,
            heard: Instant::now(),
            told: Instant::now(),
            paced: Instant::now(),
            begun: Instant::now(),
            base: 0,
            fir: 0,
            count: Count::default(),
        })
    }
}
pub(crate) async fn stop_display(client: &mut show::DisplayServiceClient<Box<dyn idevice::ReadWrite>>) -> bool {
    match tokio::time::timeout(Duration::from_millis(1500), client.stop_media_stream()).await {
        Ok(Ok(_)) => return true,
        Ok(Err(_)) => eprintln!("near: screen stop failed"),
        Err(_) => eprintln!("near: screen stop timed out"),
    }
    false
}
fn rand() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish() as u32
}
/// One that nobody else has.
pub(crate) fn number() -> uuid::Uuid {
    let n = (0..4).fold(0u128, |a, _| (a << 32) | u128::from(rand()));
    uuid::Builder::from_random_bytes(n.to_be_bytes()).into_uuid()
}
/// From where it sends, somewhere in its answer.
fn port_of(v: &plist::Value) -> Option<u16> {
    match v {
        plist::Value::Dictionary(d) => {
            let own = ["senderPort", "port"].iter().find_map(|k| d.get(k)).and_then(plist::Value::as_unsigned_integer);
            own.map(|n| n as u16).filter(|n| *n > 0).or_else(|| d.values().find_map(port_of))
        }
        plist::Value::Array(a) => a.iter().find_map(port_of),
        _ => None,
    }
}
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Count {
    pub packets: u32,
    pub pictures: u32,
    pub lost: u32,
    pub bytes: u64,
}
pub struct Screen {
    line: UdpSocketHandle,
    peer: Option<u16>,
    ssrc: u32,
    hevc: show::HevcDepacketizer,
    client: show::DisplayServiceClient<Box<dyn idevice::ReadWrite>>,
    from: Option<u32>,
    high: u32,
    lost: u32,
    /// When anything came last, a picture or only a word that it is still there.
    heard: Instant,
    told: Instant,
    paced: Instant,
    begun: Instant,
    base: u32,
    fir: u8,
    pub count: Count,
}
impl Screen {
    /// Keep the control stream and tunnel alive until the reply.
    pub(crate) async fn stop(&mut self) -> bool {
        stop_display(&mut self.client).await
    }
    /// The next picture, whole, as HEVC with its marks. Nothing when none has come for a moment.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, Fault> {
        self.receive(false).await
    }
    pub(crate) async fn receive(&mut self, ready_only: bool) -> Result<Option<Vec<u8>>, Fault> {
        use futures_util::FutureExt;
        loop {
            self.tell().await;
            // Same cancellation point as the idle timeout. Never wait to fill a batch.
            let got = if ready_only {
                let Some(packet) = self.line.recv().now_or_never() else { return Ok(None) };
                Ok(packet)
            } else {
                tokio::time::timeout(Duration::from_millis(50), self.line.recv()).await
            };
            let d = match got {
                Err(_) => {
                    if self.heard.elapsed() > Duration::from_secs(6) {
                        return Err("the phone is silent".into());
                    }
                    return Ok(None);
                }
                Ok(d) => d.map_err(at("receive"))?,
            };
            self.peer = Some(d.source_port);
            self.heard = Instant::now();
            if show::is_rtcp(&d.data) {
                continue;
            }
            let Some(p) = show::RtpPacket::parse(&d.data) else { continue };
            crate::latency::packet();
            self.count.packets += 1;
            self.count.bytes += d.data.len() as u64;
            let seq = u32::from(p.sequence_number);
            if self.from.is_some() {
                let gap = (seq.wrapping_sub(self.high) & 0xFFFF).saturating_sub(1);
                if gap > 0 && gap < 3000 {
                    self.lost += gap;
                    self.count.lost += gap;
                    // What follows would be drawn over a hole.
                    self.whole().await;
                }
            }
            if self.from.is_none() {
                self.base = seq;
            }
            self.from = Some(p.ssrc);
            self.high = seq;
            self.hevc.push(p.sequence_number, p.timestamp, p.payload);
            if p.marker {
                let (ts, out) = (p.timestamp, self.hevc.take_output());
                if !out.is_empty() {
                    crate::latency::assembled();
                    self.count.pictures += 1;
                    if let Some(to) = self.peer {
                        let _ = self.line.send_to(to, show::build_frame_ack(self.ssrc, ts)).await;
                    }
                    return Ok(Some(out));
                }
            }
        }
    }
    fn blocks(&self) -> Vec<show::ReportBlock> {
        self.from
            .map(|s| show::ReportBlock {
                source_ssrc: s,
                fraction_lost: 0,
                cumulative_lost: self.lost,
                highest_seq: self.high,
                jitter: 0,
                lsr: 0,
                dlsr: 0,
            })
            .into_iter()
            .collect()
    }
    /// The phone stops when nobody tells it that somebody looks.
    async fn tell(&mut self) {
        let Some(to) = self.peer else { return };
        // By this its encoder knows how the pictures arrive; without it they fall apart when much moves.
        if self.from.is_some() && self.paced.elapsed() > Duration::from_millis(50) {
            self.paced = Instant::now();
            let (ms, n) = (self.begun.elapsed().as_millis() as u16, self.count.pictures as u16);
            let _ = self
                .line
                .send_to(to, show::build_rctl(self.ssrc, ms, n, self.high.wrapping_sub(self.base) as u16))
                .await;
        }
        if self.told.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.told = Instant::now();
        let _ = self.line.send_to(to, show::build_liveness(self.ssrc, "chak", &self.blocks())).await;
    }
    /// Asks for a picture that stands for itself.
    pub async fn whole(&mut self) {
        if let (Some(to), Some(from)) = (self.peer, self.from) {
            self.fir = self.fir.wrapping_add(1);
            let ask = show::build_keyframe_request(self.ssrc, "chak", from, &self.blocks(), self.fir);
            let _ = self.line.send_to(to, ask).await;
        }
    }
}
/// How the phone can be reached, what it offers, and how its screen comes: for whoever looks what goes wrong.
pub fn probe(keys: &Keys, to: Option<SocketAddr>, dir: &std::path::Path) -> Result<(), IdeviceError> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async {
        let began = Instant::now();
        let to = match to {
            Some(a) => a,
            None => match find(keys, Duration::from_secs(15)).await {
                Some(a) => a,
                None => {
                    eprintln!("near: the phone does not show itself");
                    return;
                }
            },
        };
        eprintln!("near: found after {} ms", began.elapsed().as_millis());
        let mut way = match Way::ready(keys, to, dir).await {
            Ok(w) => w,
            Err(e) => {
                eprintln!("near: {e}");
                return;
            }
        };
        eprintln!("near: open after {} ms, version {}", began.elapsed().as_millis(), way.version());
        let mut all: Vec<_> = way
            .offers()
            .into_iter()
            .filter(|s| s.contains("coredevice") || s.contains("cryptex") || s.contains("image"))
            .collect();
        all.sort_unstable();
        eprintln!("near: offers {all:?}");
        match way.screen().await {
            Err(e) => eprintln!("near: no screen: {e}"),
            Ok(mut s) => {
                let begun = Instant::now();
                let mut first = None;
                while begun.elapsed() < Duration::from_secs(8) {
                    match tokio::time::timeout(Duration::from_secs(4), s.next()).await {
                        Ok(Ok(Some(_))) => first = first.or(Some(begun.elapsed().as_millis())),
                        Ok(Ok(None)) => {}
                        Ok(Err(e)) => {
                            eprintln!("near: ended: {e}");
                            break;
                        }
                        Err(_) => eprintln!("near: nothing comes, {:?}", s.count),
                    }
                }
                s.stop().await;
                eprintln!("near: first after {first:?} ms, in 8 s {:?}", s.count);
            }
        }
    });
    Ok(())
}

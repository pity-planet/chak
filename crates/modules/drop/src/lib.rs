//! AirDrop as Apple's devices speak it: who is there (`_airdrop._tcp`), whether it is welcome (`/Ask`), and the files as one
//! packed stream (`/Upload`). Written after what is publicly known of it. How the two reach each other is no matter of
//! this: over an own radio link as between Apple's devices, or over a network both are in, as a Mac can be told to.

mod http;
pub mod idle;
pub mod link;
mod pack;

use http::{read_head, Body, Head};
use plist::{Dictionary, Value};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, ServerConfig, ServerConnection, StreamOwned};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock, RwLockReadGuard};

/// Held exclusively while the Windows host is handing off to the installer.
pub static TRANSFERS: RwLock<()> = RwLock::new(());
use std::time::Duration;

pub type Fault = String;
fn at<E: std::fmt::Debug>(what: &'static str) -> impl FnOnce(E) -> Fault {
    move |e| format!("{what}: {e:?}")
}
/// What somebody wants to give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub from: String,
    pub files: Vec<String>,
    /// Pages come with the question already: there is nothing to follow.
    pub links: Vec<String>,
}
/// Asked once for each offer. Waits for the person, so it may take its time.
pub type Ask = Arc<dyn Fn(&Offer) -> bool + Send + Sync>;
pub type Came = Arc<dyn Fn(Result<Vec<PathBuf>, Fault>) + Send + Sync>;

/// Nothing else than a name of theirs is taken by all of them. It only chooses the picture.
const MODEL: &str = "MacBookPro18,3";
fn bytes(d: Dictionary) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = plist::to_writer_binary(&mut out, &Value::Dictionary(d));
    out
}
fn who(name: &str) -> Dictionary {
    let able = br#"{"Version":1}"#.to_vec();
    Dictionary::from_iter([
        ("ReceiverComputerName", Value::from(name)),
        ("ReceiverModelName", Value::from(MODEL)),
        ("ReceiverMediaCapabilities", Value::Data(able)),
    ])
}
/// The one that is here already. That it does not guard against computers of the future is no loss: neither side knows who
/// the other one is, as is usual with AirDrop.
#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}
fn own() -> Result<(CertificateDer<'static>, PrivateKeyDer<'static>), Fault> {
    let own = rcgen::generate_simple_self_signed(vec!["chak.local".to_owned()]).map_err(at("certificate"))?;
    let key = PrivateKeyDer::try_from(own.signing_key.serialize_der()).map_err(at("key"))?;
    Ok((own.cert.der().clone(), key))
}
fn server() -> Result<Arc<ServerConfig>, Fault> {
    let (cert, key) = own()?;
    let c = ServerConfig::builder_with_provider(provider()).with_safe_default_protocol_versions().map_err(at("tls"))?;
    let c = c.with_no_client_auth().with_single_cert(vec![cert], key).map_err(at("tls"))?;
    Ok(Arc::new(c))
}

/// Answers everybody who comes to `l`, until that is closed. Files come into `into`, never over another one.
pub fn serve(l: TcpListener, name: &str, into: &Path, ask: Ask, came: Came) -> Result<(), Fault> {
    serve_with_activity(l, name, into, ask, came, || ())
}

/// Keep the radio awake through TLS, the question and the whole upload.
pub fn serve_with_activity<G: 'static>(
    l: TcpListener,
    name: &str,
    into: &Path,
    ask: Ask,
    came: Came,
    active: fn() -> G,
) -> Result<(), Fault> {
    let (tls, name, into) = (server()?, name.to_owned(), into.to_owned());
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (tls, name, into, ask, came) = (tls.clone(), name.clone(), into.clone(), ask.clone(), came.clone());
            std::thread::spawn(move || {
                let _ = c.set_read_timeout(Some(Duration::from_secs(60)));
                let _ = c.set_write_timeout(Some(Duration::from_secs(60)));
                let Ok(s) = ServerConnection::new(tls) else { return };
                let mut line = BufReader::new(StreamOwned::new(s, c));
                // What was welcome counts for this line only.
                let mut welcome = None;
                while let Some(head) = read_head(&mut line) {
                    let _activity = active();
                    if one(&mut line, &head, &name, &into, &ask, &came, &mut welcome).is_none() || head.close {
                        line.get_mut().conn.send_close_notify();
                        let _ = line.get_mut().flush();
                        return;
                    }
                }
            });
        }
    });
    Ok(())
}
type Line = BufReader<StreamOwned<ServerConnection, TcpStream>>;
fn reply(line: &mut Line, close: bool, code: &str, body: &[u8]) -> Option<()> {
    let out = line.get_mut();
    let head = format!(
        "HTTP/1.1 {code}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n",
        body.len(),
        if close { "close" } else { "keep-alive" }
    );
    out.write_all(head.as_bytes()).and_then(|()| out.write_all(body)).and_then(|()| out.flush()).ok()
}
fn one(
    line: &mut Line,
    h: &Head,
    name: &str,
    into: &Path,
    ask: &Ask,
    came: &Came,
    welcome: &mut Option<RwLockReadGuard<'static, ()>>,
) -> Option<()> {
    if h.waits {
        line.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n").ok()?;
        line.get_mut().flush().ok()?;
    }
    // Questions are small; only what is welcome may be large.
    let small = |line: &mut Line| {
        let mut b = Vec::new();
        Body::new(line, h).take(8 << 20).read_to_end(&mut b).ok()?;
        Some(b)
    };
    match (h.how.as_str(), h.path.as_str()) {
        ("POST", "/Discover") => {
            small(line)?;
            reply(line, h.close, "200 OK", &bytes(who(name)))
        }
        ("POST", "/Ask") => {
            let asked = Value::from_reader(std::io::Cursor::new(small(line)?)).ok()?.into_dictionary()?;
            let text = |k: &str| asked.get(k).and_then(Value::as_string).unwrap_or_default().to_owned();
            let files = asked.get("Files").and_then(Value::as_array).into_iter().flatten();
            let files = files.filter_map(|f| f.as_dictionary()?.get("FileName")?.as_string().map(pack::plain));
            let links = asked.get("Items").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_string);
            let web = |l: &&str| l.starts_with("https://") || l.starts_with("http://");
            let links = links.filter(web).map(|l| l.chars().filter(|c| !c.is_control()).take(4000).collect());
            let from = text("SenderComputerName");
            let offer = Offer { from, files: files.take(500).collect(), links: links.take(20).collect() };
            let permit = TRANSFERS.try_read().ok();
            let yes = permit.is_some() && !(offer.files.is_empty() && offer.links.is_empty()) && ask(&offer);
            *welcome = permit.filter(|_| yes && !offer.files.is_empty());
            if yes {
                reply(line, h.close, "200 OK", &bytes(who(name)))
            } else {
                reply(line, h.close, "401 Unauthorized", &[])
            }
        }
        ("POST", "/Upload") if welcome.is_some() => {
            let _permit = welcome.take();
            let mut body = Body::new(line, h);
            let done = pack::unpack(&mut body, into);
            let fine = done.is_ok();
            // An iPhone may wait for our reply before ending the HTTP body.
            let sent =
                reply(body.inner(), h.close || !fine, if fine { "200 OK" } else { "500 Internal Server Error" }, &[]);
            came(done);
            sent.filter(|_| fine)?;
            if !h.close {
                std::io::copy(&mut body, &mut std::io::sink()).ok()?;
            }
            Some(())
        }
        _ => {
            reply(line, true, "404 Not Found", &[]);
            None
        }
    }
}

/// Says in the network that this computer takes files, for as long as what is returned lives.
pub struct Shown(mdns_sd::ServiceDaemon);
impl Drop for Shown {
    fn drop(&mut self) {
        let _ = self.0.shutdown();
    }
}
const KIND: &str = "_airdrop._tcp.local.";
pub fn show(id: &str, port: u16) -> Result<Shown, Fault> {
    let d = mdns_sd::ServiceDaemon::new().map_err(at("network"))?;
    let host = format!("{id}.local.");
    // Takes links, folders, several files, and asks before it does.
    let s = mdns_sd::ServiceInfo::new(KIND, id, &host, "", port, &[("flags", "1019")][..]).map_err(at("network"))?;
    d.register(s.enable_addr_auto()).map_err(at("network"))?;
    Ok(Shown(d))
}
/// Somebody who takes files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub name: String,
    pub at: SocketAddr,
}
/// Who is there right now, looked for so long.
pub fn peers(own: &str, time: Duration) -> Vec<Peer> {
    let Ok(d) = mdns_sd::ServiceDaemon::new() else { return Vec::new() };
    let Ok(found) = d.browse(KIND) else { return Vec::new() };
    let (end, mut all) = (std::time::Instant::now() + time, Vec::<Peer>::new());
    while let Ok(e) = found.recv_timeout(end.saturating_duration_since(std::time::Instant::now())) {
        let mdns_sd::ServiceEvent::ServiceResolved(s) = e else { continue };
        if s.get_fullname().starts_with(own) {
            continue;
        }
        let Some(ip) = s.get_addresses_v4().into_iter().next() else { continue };
        let at = SocketAddr::from((ip, s.get_port()));
        if let Some(name) = hello(at).ok().filter(|_| all.iter().all(|p| p.at != at)) {
            all.push(Peer { name, at });
        }
    }
    let _ = d.shutdown();
    all
}

#[derive(Debug)]
struct Anyone;
impl rustls::client::danger::ServerCertVerifier for Anyone {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        // As between Apple's devices that do not know each other: the person sees the name and chooses.
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, s, &provider().signature_verification_algorithms)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, s, &provider().signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        provider().signature_verification_algorithms.supported_schemes()
    }
}
type Out = BufReader<StreamOwned<ClientConnection, TcpStream>>;
fn call(to: SocketAddr) -> Result<Out, Fault> {
    let c = ClientConfig::builder_with_provider(provider()).with_safe_default_protocol_versions().map_err(at("tls"))?;
    let (cert, key) = own()?;
    let c = c.dangerous().with_custom_certificate_verifier(Arc::new(Anyone));
    let c = c.with_client_auth_cert(vec![cert], key).map_err(at("tls"))?;
    let s = TcpStream::connect_timeout(&to, Duration::from_secs(5)).map_err(at("connect"))?;
    // The other person may take a while to answer.
    let _ = s.set_read_timeout(Some(Duration::from_secs(70)));
    let name = ServerName::IpAddress(to.ip().into());
    let c = ClientConnection::new(Arc::new(c), name).map_err(at("tls"))?;
    Ok(BufReader::new(StreamOwned::new(c, s)))
}
fn answer(line: &mut Out) -> Result<(u16, Vec<u8>), Fault> {
    let mut first = String::new();
    line.read_line(&mut first).map_err(at("answer"))?;
    let code = first.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or("no answer")?;
    let h = http::fields(line).ok_or("no answer")?;
    let mut b = Vec::new();
    Body::new(line, &h).take(8 << 20).read_to_end(&mut b).map_err(at("answer"))?;
    Ok((code, b))
}
fn post(line: &mut Out, to: SocketAddr, path: &str, body: Dictionary) -> Result<(u16, Vec<u8>), Fault> {
    let b = bytes(body);
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {to}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
        b.len()
    );
    let out = line.get_mut();
    out.write_all(head.as_bytes()).and_then(|()| out.write_all(&b)).and_then(|()| out.flush()).map_err(at("send"))?;
    answer(line)
}
pub fn hello(to: SocketAddr) -> Result<String, Fault> {
    let (code, b) = post(&mut call(to)?, to, "/Discover", Dictionary::new())?;
    let v = Value::from_reader(std::io::Cursor::new(b)).map_err(at("name"))?;
    let name = v.as_dictionary().and_then(|d| d.get("ReceiverComputerName")).and_then(Value::as_string);
    name.filter(|n| code == 200 && !n.is_empty()).map(str::to_owned).ok_or_else(|| "it has no name for us".into())
}
fn size(p: &PathBuf) -> u64 {
    std::fs::metadata(p).map_or(0, |m| m.len())
}
/// What the other side opens it with.
fn kind(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|e| e.1.to_ascii_lowercase()).as_deref() {
        Some("jpg" | "jpeg") => "public.jpeg",
        Some("png") => "public.png",
        Some("heic") => "public.heic",
        Some("gif") => "com.compuserve.gif",
        Some("mov") => "com.apple.quicktime-movie",
        Some("mp4") => "public.mpeg-4",
        Some("m4v") => "com.apple.m4v-video",
        Some("mp3") => "public.mp3",
        Some("pdf") => "com.adobe.pdf",
        Some("txt") => "public.plain-text",
        Some("zip") => "public.zip-archive",
        _ => "public.data",
    }
}
/// A name for this turn, by which the files are known to belong to the question.
fn turn() -> String {
    use std::hash::{BuildHasher, Hasher};
    let n = || std::hash::RandomState::new().build_hasher().finish();
    let (a, b) = (n(), n());
    let (one, two, three) = (a >> 32, a >> 16 & 0xffff, a & 0xfff);
    format!("{one:08X}-{two:04X}-4{three:03X}-{:04X}-{:012X}", b >> 48 & 0x3fff | 0x8000, b & 0xffff_ffff_ffff)
}
/// Gives files to somebody. Says whether they were welcome.
pub fn send(to: SocketAddr, name: &str, files: &[PathBuf]) -> Result<bool, Fault> {
    let _permit = TRANSFERS.try_read().map_err(|_| "Chak 업데이트 중입니다.".to_owned())?;
    transfer(&mut call(to)?, to, name, files)
}
fn transfer(line: &mut Out, to: SocketAddr, name: &str, files: &[PathBuf]) -> Result<bool, Fault> {
    let one = |p: &PathBuf| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Value::from(Dictionary::from_iter([
            ("FileBomPath", Value::from(format!("./{n}"))),
            ("FileType", Value::from(kind(&n))),
            ("FileName", Value::from(n)),
            ("FileIsDirectory", Value::from(false)),
            ("ShouldConvertMediaFormats", Value::from(false)),
            ("FileSize", Value::from(size(p))),
        ]))
    };
    let turn = turn();
    let offer = Dictionary::from_iter([
        ("SenderComputerName", Value::from(name)),
        ("SenderModelName", Value::from(MODEL)),
        ("SenderID", Value::from("5a5a5a5a5a5a")),
        ("TransferID", Value::from(Dictionary::from_iter([("id", Value::from(turn.clone()))]))),
        ("TransferType", Value::from(Dictionary::from_iter([("files", Value::from(Dictionary::new()))]))),
        ("Items", Value::from(Vec::<Value>::new())),
        ("BundleID", Value::from("com.apple.finder")),
        ("ConvertMediaFormats", Value::from(false)),
        ("Files", Value::from(files.iter().map(one).collect::<Vec<_>>())),
    ]);
    match post(line, to, "/Ask", offer)?.0 {
        200 => {}
        401 | 406 => return Ok(false),
        n => return Err(format!("asked: {n}")),
    }
    let head = format!(
        "POST /Upload HTTP/1.1\r\nHost: {to}\r\nContent-Type: application/x-dvzip\r\nTransferID: {turn}\r\n\
         TotalBytes: {}\r\nTransfer-Encoding: chunked\r\n\r\n",
        files.iter().map(size).sum::<u64>()
    );
    line.get_mut().write_all(head.as_bytes()).map_err(at("send"))?;
    let out = pack::pack(http::Chunks(line.get_mut()), files)?;
    out.end().map_err(at("send"))?;
    match answer(line)?.0 {
        200 => Ok(true),
        n => Err(format!("sent: {n}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    fn folder(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ol-drop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    #[test]
    fn another_upload_after_refusal_and_disconnect() {
        let into = folder("again");
        let files = [folder("sent").join("a.txt")];
        std::fs::write(&files[0], b"hello").unwrap();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap();
        let (tell, heard) = channel();
        serve(l, "pc", &into, Arc::new(|o| o.from == "yes"), Arc::new(move |r| drop(tell.send(r)))).unwrap();
        let received = || heard.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut line = call(to).unwrap();
        for fresh in [false, true] {
            assert!(transfer(&mut line, to, "yes", &files).unwrap());
            assert_eq!(std::fs::read(&received().unwrap()[0]).unwrap(), b"hello");
            assert!(!transfer(&mut line, to, "no", &files).unwrap());
            if fresh {
                line = call(to).unwrap();
            }
            assert!(transfer(&mut line, to, "yes", &files).unwrap());
            assert!(received().is_ok());
        }
        let offer = Dictionary::from_iter([
            ("SenderComputerName", Value::from("yes")),
            ("Files", Value::from(vec![Value::from(Dictionary::from_iter([("FileName", Value::from("a"))]))])),
        ]);
        assert_eq!(post(&mut line, to, "/Ask", offer.clone()).unwrap().0, 200);
        let packed = pack::pack(Vec::new(), &files).unwrap();
        write!(line.get_mut(), "POST /Upload HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n", packed.len())
            .unwrap();
        line.get_mut().write_all(&packed).unwrap();
        line.get_mut().flush().unwrap();
        assert_eq!(answer(&mut line).unwrap().0, 200);
        assert!(received().is_ok());
        line.get_mut().write_all(b"\r\n0\r\n\r\n").unwrap();
        assert_eq!(post(&mut line, to, "/Ask", offer).unwrap().0, 200);
        line.get_mut().write_all(b"POST /Upload HTTP/1.1\r\nContent-Length: 100\r\n\r\n0707").unwrap();
        line.get_mut().flush().unwrap();
        drop(line);
        assert!(received().is_err());
        let mut last = call(to).unwrap();
        last.get_mut().write_all(b"POST /Discover HTTP/1.1\r\nConnection: Close\r\nContent-Length: 0\r\n\r\n").unwrap();
        last.get_mut().flush().unwrap();
        assert_eq!(answer(&mut last).unwrap().0, 200);
        assert_eq!(last.read(&mut [0]).unwrap(), 0);
        assert!(send(to, "yes", &files).unwrap());
        assert!(received().is_ok());
    }
    #[test]
    fn files_go_over_whole_when_they_are_welcome_and_not_at_all_otherwise() {
        let (from, into) = (folder("from"), folder("into"));
        let long: Vec<u8> = (0..3_000_000u32).map(|i| (i * 31 % 251) as u8).collect();
        let files = [from.join("사진 1.jpg"), from.join("b.txt")];
        std::fs::write(&files[0], &long).unwrap();
        std::fs::write(&files[1], b"").unwrap();
        // One of that name is there already.
        std::fs::write(into.join("b.txt"), b"mine").unwrap();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap();
        let (tell, heard) = channel();
        let ask: Ask = Arc::new(|o: &Offer| o.from == "friend" && o.files == ["사진 1.jpg", "b.txt"]);
        serve(l, "my computer", &into, ask, Arc::new(move |r| drop(tell.send(r)))).unwrap();
        assert_eq!(hello(to).unwrap(), "my computer");
        assert_eq!(send(to, "stranger", &files), Ok(false));
        assert!(heard.try_recv().is_err());
        assert_eq!(send(to, "friend", &files), Ok(true));
        let came = heard.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(std::fs::read(&came[0]).unwrap(), long);
        assert_eq!(std::fs::read(into.join("b.txt")).unwrap(), b"mine");
        assert_eq!(came[1].file_name().unwrap(), "b 2.txt");
        for p in [from, into] {
            let _ = std::fs::remove_dir_all(p);
        }
    }
    #[test]
    fn nothing_comes_without_being_asked_for() {
        let into = folder("unasked");
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap();
        serve(l, "x", &into, Arc::new(|_| true), Arc::new(|_| ())).unwrap();
        assert_eq!(post(&mut call(to).unwrap(), to, "/Upload", Dictionary::new()).unwrap().0, 404);
        assert_eq!(std::fs::read_dir(&into).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(into);
    }
}

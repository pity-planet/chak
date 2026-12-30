#![allow(clippy::unwrap_used)]
use super::*;
use std::fs;

struct Room {
    name: &'static str,
    dir: tempfile::TempDir,
    peers: Mutex<Vec<Peer>>,
    clips: Mutex<Vec<Clip>>,
    says: Mutex<bool>,
    copied: Mutex<Vec<PathBuf>>,
    hands: Arc<Mutex<(Vec<Hand>, bool)>>,
}
impl Room {
    fn new(name: &'static str) -> Arc<Self> {
        Arc::new(Self {
            name,
            dir: tempfile::tempdir().unwrap(),
            peers: Mutex::default(),
            clips: Mutex::default(),
            says: Mutex::new(true),
            copied: Mutex::default(),
            hands: Arc::default(),
        })
    }
    fn set(&self, f: impl Fn(&mut Peer)) {
        self.peers.lock().unwrap().iter_mut().for_each(f);
    }
}
impl Home for Room {
    fn desk(&self, peer: &Peer, _offset: Option<(i32, i32)>) -> crate::desk::Desk {
        crate::desk::Desk {
            screens: vec![crate::desk::Screen {
                w: 4000,
                h: 2500,
                width: 1600,
                height: 1000,
                dpi: 96,
                ..Default::default()
            }],
            pointer: peer.hands,
            keyboard: peer.hands,
            clipboard: peer.clipboard,
            files: true,
        }
    }
    fn name(&self) -> String {
        self.name.into()
    }
    fn system(&self) -> &'static str {
        "macOS"
    }
    fn peers(&self) -> Vec<Peer> {
        self.peers.lock().unwrap().clone()
    }
    fn save(&self, p: Peer) -> AppResult<()> {
        let mut all = self.peers.lock().unwrap();
        all.retain(|x| x.key != p.key);
        all.push(p);
        Ok(())
    }
    fn inbox(&self) -> PathBuf {
        self.dir.path().join("받은 파일")
    }
    fn free(&self) -> Option<u64> {
        None
    }
    fn accept(&self, _: &Peer, _: &Offer) -> bool {
        *self.says.lock().unwrap()
    }
    fn clip(&self, _: &Peer, c: Clip) {
        self.clips.lock().unwrap().push(c);
    }
    fn clip_room(&self) -> Option<PathBuf> {
        Some(self.dir.path().join("복사"))
    }
    fn clip_files(&self, _: &Peer, paths: &[PathBuf]) {
        *self.copied.lock().unwrap() = paths.to_vec();
    }
    fn hands(&self, _: &Peer) -> AppResult<Box<dyn FnMut(Hand) + Send>> {
        struct End(Arc<Mutex<(Vec<Hand>, bool)>>);
        impl Drop for End {
            fn drop(&mut self) {
                self.0.lock().unwrap().1 = true;
            }
        }
        let end = End(self.hands.clone());
        Ok(Box::new(move |h| end.0.lock().unwrap().0.push(h)))
    }
    fn ended(&self, _: &Transfer) {}
    fn changed(&self) {}
    fn may_call(&self) -> bool {
        false
    }
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(12), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn at(s: &Share) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, s.port()))
}
/// Two computers that have met.
fn two() -> (Arc<Room>, Share, Arc<Room>, Share) {
    let (ra, rb) = (Room::new("거실"), Room::new("서재"));
    let a = Share::start_for(Identity::new().unwrap(), ra.clone(), 0, true).unwrap();
    let b = Share::start_for(Identity::new().unwrap(), rb.clone(), 0, true).unwrap();
    a.look(true);
    b.look(true);
    b.hint(at(&a));
    until("found", || b.status().found.iter().any(|f| f.place == at(&a)));
    b.pair(at(&a)).unwrap();
    until("numbers", || a.status().pairing.is_some() && b.status().pairing.is_some());
    let (na, nb) = (a.status().pairing.unwrap(), b.status().pairing.unwrap());
    assert_eq!((na.code.clone(), na.name.as_str(), nb.name.as_str()), (nb.code.clone(), "서재", "거실"));
    a.answer(&na.code, true).unwrap();
    // One yes is not enough.
    std::thread::sleep(Duration::from_millis(200));
    assert!(ra.peers().is_empty() && rb.peers().is_empty());
    b.answer(&nb.code, true).unwrap();
    until("paired", || ra.peers().len() == 1 && rb.peers().len() == 1);
    // Ports differ only because both run on one computer here.
    let port = at(&b);
    ra.set(|p| p.place = Some(port));
    a.nudge();
    b.nudge();
    until("linked", || a.status().linked.len() == 1 && b.status().linked.len() == 1);
    // Both may have called at once; what is left then is one connection.
    std::thread::sleep(Duration::from_millis(400));
    until("linked still", || a.status().linked.len() == 1 && b.status().linked.len() == 1);
    (ra, a, rb, b)
}

#[test]
fn meets_copies_and_sends() {
    let (ra, a, rb, b) = two();
    let to_b = ra.peers()[0].id.clone();

    a.copied(&Clip::Text("안녕 — 붙여넣기".into()));
    until("text", || rb.clips.lock().unwrap().last() == Some(&Clip::Text("안녕 — 붙여넣기".into())));
    let picture: Vec<u8> = (0..3_000_000_u32).map(|i| (i * 7) as u8).collect();
    b.copied(&Clip::Picture(picture.clone()));
    until("picture", || ra.clips.lock().unwrap().last() == Some(&Clip::Picture(picture.clone())));

    // Files and a folder, one of them with a name that is there already.
    let from = ra.dir.path().join("보낼 것");
    fs::create_dir_all(from.join("폴더/안쪽/빈 폴더")).unwrap();
    let large: Vec<u8> = (0..5_000_003_u32).map(|i| (i ^ (i >> 9)) as u8).collect();
    fs::write(from.join("큰 파일.bin"), &large).unwrap();
    fs::write(from.join("폴더/안쪽/글.txt"), "속").unwrap();
    fs::write(from.join("빈 파일"), "").unwrap();
    fs::create_dir_all(rb.inbox()).unwrap();
    fs::write(rb.inbox().join("큰 파일.bin"), "원래 있던 것").unwrap();
    let paths = ["큰 파일.bin", "폴더", "빈 파일"].map(|n| from.join(n));
    let n = a.send(&to_b, &paths).unwrap();
    until("sent", || a.status().transfers.iter().any(|t| t.id == n && t.state == "done"));
    assert_eq!(fs::read(rb.inbox().join("큰 파일 2.bin")).unwrap(), large);
    assert_eq!(fs::read_to_string(rb.inbox().join("큰 파일.bin")).unwrap(), "원래 있던 것");
    assert_eq!(fs::read_to_string(rb.inbox().join("폴더/안쪽/글.txt")).unwrap(), "속");
    assert!(rb.inbox().join("폴더/안쪽/빈 폴더").is_dir() && rb.inbox().join("빈 파일").is_file());
    let got = b.status().transfers[0].clone();
    assert_eq!((got.state, got.count, got.done, got.way), ("done", 3, large.len() as u64 + 3, Way::In));
    assert_eq!(b.made(got.id).len(), 3);
    // Nothing unfinished stays behind.
    assert!(rb
        .inbox()
        .read_dir()
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().starts_with(files::UNFINISHED)));

    // No clipboard for those who do not share it, no files without a yes.
    rb.set(|p| (p.clipboard, p.ask) = (false, true));
    *rb.says.lock().unwrap() = false;
    let before = rb.clips.lock().unwrap().len();
    a.copied(&Clip::Text("비밀".into()));
    let n = a.send(&to_b, &paths[1..2]).unwrap();
    until("refused", || a.status().transfers.iter().any(|t| t.id == n && t.state == "failed"));
    assert_eq!(rb.clips.lock().unwrap().len(), before);
    assert!(!rb.inbox().join("폴더 2").exists());
}

/// Longer than a greeting may take. On Windows the patience of a greeting once stayed with the side that reads.
#[test]
fn a_connection_in_which_nothing_is_said_stays() {
    let (_ra, a, _rb, b) = two();
    let began = std::time::Instant::now();
    while began.elapsed() < Duration::from_millis(6500) {
        assert!(a.status().linked.len() == 1 && b.status().linked.len() == 1, "gone after {:?}", began.elapsed());
        std::thread::sleep(Duration::from_millis(2));
    }
}
#[test]
fn comes_for_files_when_the_way_is_closed() {
    let (ra, a, rb, _b) = two();
    // Nobody listens at that port, as behind a firewall.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    ra.set(|p| p.place = Some(closed));
    fs::write(ra.dir.path().join("a.txt"), "hello").unwrap();
    let n = a.send(&ra.peers()[0].id, &[ra.dir.path().join("a.txt")]).unwrap();
    until("fetched", || a.status().transfers.iter().any(|t| t.id == n && t.state == "done"));
    assert_eq!(fs::read_to_string(rb.inbox().join("a.txt")).unwrap(), "hello");
}

#[test]
fn a_removed_one_is_a_stranger() {
    let (ra, a, rb, b) = two();
    let id = ra.peers()[0].id.clone();
    ra.peers.lock().unwrap().clear();
    a.drop_peer(&id);
    until("dropped", || b.status().linked.is_empty());
    b.nudge();
    std::thread::sleep(Duration::from_millis(600));
    assert!(a.status().linked.is_empty() && b.status().linked.is_empty());
    fs::write(rb.dir.path().join("a.txt"), "x").unwrap();
    assert!(a.send(&id, &[rb.dir.path().join("a.txt")]).is_err());
}

#[test]
fn comes_back_by_itself_and_stops_for_good() {
    let (_ra, a, _rb, b) = two();
    a.wake();
    until("back", || a.status().linked.len() == 1 && b.status().linked.len() == 1);
    b.stop();
    until("gone", || a.status().linked.is_empty());
    assert!(TcpStream::connect(at(&b))
        .and_then(|s| {
            s.set_read_timeout(Some(Duration::from_millis(500)))?;
            let mut x = [0];
            (&s).write_all(b"C")?;
            (&s).read_exact(&mut x)
        })
        .is_err());
}

#[test]
fn no_one_is_met_unasked_and_a_no_counts() {
    let (ra, rb) = (Room::new("거실"), Room::new("서재"));
    let a = Share::start_for(Identity::new().unwrap(), ra.clone(), 0, true).unwrap();
    let b = Share::start_for(Identity::new().unwrap(), rb.clone(), 0, true).unwrap();
    // Not visible: it does not answer, and refuses to meet.
    b.look(true);
    b.hint(at(&a));
    std::thread::sleep(Duration::from_millis(300));
    assert!(b.status().found.iter().all(|f| f.place != at(&a)));
    let s = reach(at(&a)).unwrap();
    (&s).write_all(b"P").unwrap();
    assert!(meet(&s, &Identity::new().unwrap(), "x", "macOS", true).is_err());
    a.look(true);
    b.hint(at(&a));
    until("found", || b.status().found.iter().any(|f| f.place == at(&a)));
    b.pair(at(&a)).unwrap();
    until("numbers", || a.status().pairing.is_some() && b.status().pairing.is_some());
    let code = a.status().pairing.unwrap().code;
    assert!(a.answer("000000x", true).is_err());
    b.answer(&code, true).unwrap();
    a.answer(&code, false).unwrap();
    until("said no", || b.status().trouble.is_some());
    assert!(ra.peers().is_empty() && rb.peers().is_empty());
}

#[test]
fn everybody_is_the_last_address() {
    let o = |ip: &str, prefix| Own { ip: ip.parse().unwrap(), prefix, on: 1 };
    assert_eq!(everybody(&o("192.168.0.7", 24)), Some(Ipv4Addr::new(192, 168, 0, 255)));
    assert_eq!(everybody(&o("172.20.10.2", 28)), Some(Ipv4Addr::new(172, 20, 10, 15)));
    assert!(
        everybody(&o("8.8.8.8", 24)).is_none()
            && everybody(&o("fe80::1", 64)).is_none()
            && everybody(&o("10.0.0.1", 0)).is_none()
    );
}

#[test]
fn copied_files_come_to_the_clipboard_and_not_to_the_folder() {
    let (ra, a, rb, b) = two();
    let from = ra.dir.path().join("복사할 것");
    fs::create_dir_all(from.join("폴더")).unwrap();
    fs::write(from.join("폴더/글.txt"), "속").unwrap();
    fs::write(from.join("표.csv"), "1,2").unwrap();
    // Asking before files is about those that are sent.
    rb.set(|p| p.ask = true);
    *rb.says.lock().unwrap() = false;
    a.copied_files(&[from.join("표.csv"), from.join("폴더")]).unwrap();
    until("copied", || rb.copied.lock().unwrap().len() == 2);
    let got = rb.copied.lock().unwrap().clone();
    assert_eq!(fs::read_to_string(&got[0]).unwrap(), "1,2");
    assert_eq!(fs::read_to_string(got[1].join("글.txt")).unwrap(), "속");
    assert!(!rb.inbox().exists());
    until("quiet", || a.status().transfers.is_empty() && b.status().transfers.is_empty());

    rb.set(|p| p.clipboard = false);
    rb.copied.lock().unwrap().clear();
    a.copied_files(&[from.join("표.csv")]).unwrap();
    until("refused", || a.status().transfers.iter().any(|t| t.clip && t.state == "failed"));
    assert!(rb.copied.lock().unwrap().is_empty());
}

#[test]
fn a_version_from_before_understands_an_offer_that_is_not_for_the_clipboard() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("a"), "abc").unwrap();
    let (offer, _) = files::collect(&[d.path().join("a")]).unwrap();
    assert!(!serde_json::to_string(&offer).unwrap().contains("clip"));
    assert!(serde_json::to_string(&Offer { clip: true, ..offer }).unwrap().contains("\"clip\":true"));
    assert!(files::collect_within(&[d.path().join("a")], 10, 2).is_err());
}

#[test]
fn hands_reach_only_who_allows_them_and_let_go_at_the_end() {
    let (ra, a, rb, b) = two();
    let to_b = ra.peers()[0].id.clone();
    let e = a.reach(&to_b).err().unwrap();
    assert!(e.code == ErrorCode::PermissionDenied && e.message.contains("허용"));

    rb.set(|p| p.hands = true);
    let r = a.reach(&to_b).unwrap();
    // One at a time.
    assert!(a.reach(&to_b).is_err());
    let said =
        [Hand::Mouse { b: 1, x: 5, y: -3, w: 0 }, Hand::Keys { k: [1, 0, 6, 0, 0, 0, 0, 0] }, Hand::Media { m: 0xE9 }];
    assert!(said.iter().all(|h| r.tell(h)));
    until("hands", || rb.hands.lock().unwrap().0 == said);
    assert!(!rb.hands.lock().unwrap().1);
    drop(r);
    until("let go", || rb.hands.lock().unwrap().1);

    // The one that is used can end it as well.
    let r = a.reach(&to_b).unwrap();
    b.let_go();
    until("stopped without local input", || !r.connected());
    assert!(!r.tell(&said[0]));
}

#[test]
fn permission_revocation_releases_idle_input() {
    let (ra, a, rb, b) = two();
    let id = &ra.peers()[0].id;
    assert!(!a.desk(id, None).unwrap().pointer);
    rb.set(|p| p.hands = true);
    assert!(a.desk(id, None).unwrap().pointer);
    let line = a.reach(id).unwrap();
    assert!(line.desk);
    rb.set(|p| p.hands = false);
    until("revoked", || !line.connected());
    until("released", || !b.receiving_input());
}
#[test]
fn remote_shutdown_breaks_idle_control() {
    let (ra, a, rb, b) = two();
    rb.set(|p| p.hands = true);
    let line = a.reach(&ra.peers()[0].id).unwrap();
    b.stop();
    until("quit", || !line.connected());
}
#[test]
fn silent_controller_releases_keys() {
    let (ra, a, rb, b) = two();
    rb.set(|p| p.hands = true);
    let peer = &ra.peers()[0];
    let (tx, mut rx, _s) = a.0.greet(peer, a.0.place_of(peer).unwrap(), b'H').unwrap();
    tx.send(&Hand::Media { m: 0 }).unwrap();
    assert!(rx.read::<Answer>().unwrap().ok);
    tx.send(&Hand::Keys { k: [8, 0, 4, 0, 0, 0, 0, 0] }).unwrap();
    let start = Instant::now();
    until("no pulse", || !b.receiving_input());
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(rb.hands.lock().unwrap().1);
}
#[test]
fn broken_stream_releases_receiver() {
    let (ra, a, rb, b) = two();
    rb.set(|p| p.hands = true);
    let line = a.reach(&ra.peers()[0].id).unwrap();
    line.stream.shutdown(Shutdown::Both).unwrap();
    until("disconnect", || !b.receiving_input() && !line.connected());
}

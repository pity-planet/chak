//! Both ends over real sockets on this computer, including the ways an attacker on the same network would try.

#![allow(clippy::unwrap_used)]
use ol_core::{AppResult, ErrorCode};
use ol_remote::client::{pair, Computer, News, Session};
use ol_remote::host::{Asking, Home, Host};
use ol_remote::invite::Invite;
use ol_remote::{wire, Device, Identity, Scope};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct House {
    devices: Mutex<Vec<Device>>,
    asked: Mutex<Vec<Asking>>,
    calls: Mutex<Vec<String>>,
    /// Held by a test for as long as a slow command is to take.
    slow: Mutex<()>,
}
impl Home for House {
    fn name(&self) -> String {
        "시험 컴퓨터".into()
    }
    fn devices(&self) -> Vec<Device> {
        self.devices.lock().unwrap().clone()
    }
    fn save(&self, d: Device) -> AppResult<()> {
        self.devices.lock().unwrap().push(d);
        Ok(())
    }
    fn call(&self, d: &Device, id: &str, command: &str, args: Value) -> Value {
        self.calls.lock().unwrap().push(id.to_owned());
        match command {
            "echo" => json!({ "ok": true, "value": { "from": d.name, "args": args } }),
            "slow" => {
                drop(self.slow.lock());
                json!({ "ok": true, "value": null })
            }
            _ => json!({ "ok": false, "code": "SecurityDenied", "message": "허용되지 않은 명령입니다." }),
        }
    }
    fn asked(&self, who: Option<&Asking>) {
        self.asked.lock().unwrap().extend(who.cloned());
    }
    fn connected(&self, _: Vec<String>) {}
}

struct Room {
    house: Arc<House>,
    host: Arc<Host>,
    key: Vec<u8>,
}
fn room() -> Room {
    let id = Identity::new().unwrap();
    let house = Arc::new(House::default());
    let key = id.public.clone();
    Room { host: Arc::new(Host::start_for(id, house.clone(), 0, true).unwrap()), house, key }
}
impl Room {
    fn invite(&self) -> Invite {
        let secret = self.host.invite().unwrap();
        Invite { host_key: self.key.clone(), secret, port: self.host.port(), places: vec!["127.0.0.1".into()] }
    }
    /// Pairs while the "user" answers after a moment.
    fn pair_with(&self, invite: &Invite, me: &Identity, answer: Option<Vec<Scope>>) -> (AppResult<Computer>, String) {
        let host = self.host.clone();
        let user = std::thread::spawn(move || {
            let t = Instant::now();
            while host.asking().is_none_or(|a| {
                host.answer("000000x", answer.clone()).is_ok() || host.answer(&a.code, answer.clone()).is_err()
            }) && t.elapsed() < Duration::from_secs(3)
            {
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let mut code = String::new();
        let r = pair(invite, me, "내\u{7} 폰", |c| code = c.to_owned());
        user.join().unwrap();
        (r, code)
    }
    fn paired(&self) -> (Computer, Identity) {
        let me = Identity::new().unwrap();
        let (r, _) = self.pair_with(&self.invite(), &me, Some(Scope::ALL.to_vec()));
        (r.unwrap(), me)
    }
}
fn quiet(_: News) {}

#[test]
fn pair_then_use() {
    let r = room();
    let me = Identity::new().unwrap();
    let (computer, code) = r.pair_with(&r.invite(), &me, Some(vec![Scope::Status]));
    let computer = computer.unwrap();
    assert_eq!(computer.name, "시험 컴퓨터");
    let asked = r.house.asked.lock().unwrap()[0].clone();
    assert_eq!((asked.name.as_str(), &asked.code), ("내 폰", &code));
    let d = r.house.devices()[0].clone();
    assert_eq!((d.key, d.scopes), (me.public.clone(), vec![Scope::Status]));

    let (tx, rx) = channel();
    let s = Session::connect(&computer, &me, move |n| {
        let _ = tx.send(n);
    })
    .unwrap();
    let big = "가".repeat(60_000);
    assert_eq!(s.call("echo", json!({ "x": big })).unwrap()["args"]["x"], json!(big));
    assert_eq!(s.call("files.delete", json!({})).unwrap_err().code, ErrorCode::SecurityDenied);
    assert!(s.ping().unwrap() < 200.0);
    r.host.tell("timer.changed", &json!({ "n": 1 }), Scope::Status);
    r.host.tell("secret", &json!(1), Scope::Media);
    r.host.tell("timer.changed", &json!({ "n": 2 }), Scope::Status);
    for n in 1..=2 {
        match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
            News::Event { kind, payload } => {
                assert_eq!((kind.as_str(), payload["n"].as_i64()), ("timer.changed", Some(n)))
            }
            News::Lost => panic!("lost"),
        }
    }
    assert_eq!(r.host.connected().len(), 1);
    r.host.drop_device(&d.id);
    assert!(matches!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), News::Lost));
    assert_eq!(s.call("echo", json!({})).unwrap_err().code, ErrorCode::Cancelled);
}

#[test]
fn the_user_has_the_last_word() {
    let r = room();
    let me = Identity::new().unwrap();
    let (denied, _) = r.pair_with(&r.invite(), &me, None);
    assert_eq!(denied.unwrap_err().code, ErrorCode::PermissionDenied);
    assert!(r.house.devices().is_empty() && r.host.asking().is_none());
}

#[test]
fn codes_work_once_and_only_when_right() {
    let r = room();
    let me = Identity::new().unwrap();
    let good = r.invite();
    let wrong = Invite { secret: [1; 32], ..good.clone() };
    assert!(pair(&wrong, &me, "x", |_| panic!("no code for strangers")).is_err());
    // A wrong guess must not spoil the code for the right phone.
    assert!(r.pair_with(&good, &me, Some(vec![])).0.is_ok());
    assert!(pair(&good, &me, "x", |_| panic!("used")).is_err());
    let withdrawn = r.invite();
    r.host.withdraw_invite();
    assert!(pair(&withdrawn, &me, "x", |_| panic!("withdrawn")).is_err());
}

#[test]
fn strangers_and_removed_phones_get_silence() {
    let r = room();
    let (computer, me) = r.paired();
    let stranger = Identity::new().unwrap();
    assert_eq!(Session::connect(&computer, &stranger, quiet).err().unwrap().code, ErrorCode::SecurityDenied);
    assert!(Session::connect(&computer, &me, quiet).is_ok());
    r.house.devices.lock().unwrap().clear();
    assert_eq!(Session::connect(&computer, &me, quiet).err().unwrap().code, ErrorCode::SecurityDenied);
}

#[test]
fn an_impostor_computer_is_noticed() {
    let r = room();
    let (computer, me) = r.paired();
    // Another computer took over the address: it has its own key, even if it accepts every phone.
    let other = room();
    other.house.devices.lock().unwrap().extend(r.house.devices());
    let fake = Computer { port: other.host.port(), ..computer };
    assert!(Session::connect(&fake, &me, quiet).is_err());
    let invite = Invite { host_key: r.key.clone(), ..other.invite() };
    assert!(pair(&invite, &me, "x", |_| panic!("wrong computer")).is_err());
}

/// Passes everything on and keeps what the phone said.
fn recorder(to: u16) -> (u16, Arc<Mutex<Vec<u8>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let said = Arc::new(Mutex::new(Vec::new()));
    let tape = said.clone();
    std::thread::spawn(move || {
        let (mut phone, _) = l.accept().unwrap();
        let mut host = TcpStream::connect(("127.0.0.1", to)).unwrap();
        let (mut a, mut b) = (host.try_clone().unwrap(), phone.try_clone().unwrap());
        std::thread::spawn(move || std::io::copy(&mut a, &mut b));
        let mut buf = [0; 4096];
        while let Ok(n @ 1..) = phone.read(&mut buf) {
            tape.lock().unwrap().extend_from_slice(&buf[..n]);
            if host.write_all(&buf[..n]).is_err() {
                break;
            }
        }
    });
    (port, said)
}

#[test]
fn a_recorded_conversation_cannot_be_played_again() {
    let r = room();
    let (computer, me) = r.paired();
    let (port, tape) = recorder(r.host.port());
    let s = Session::connect(&Computer { port, ..computer }, &me, quiet).unwrap();
    s.call("echo", json!({ "secret": "비밀 내용" })).unwrap();
    s.close();
    let tape = tape.lock().unwrap().clone();
    assert!(!String::from_utf8_lossy(&tape).contains("비밀") && !String::from_utf8_lossy(&tape).contains("echo"));
    let before = r.house.calls.lock().unwrap().len();
    let mut again = TcpStream::connect(("127.0.0.1", r.host.port())).unwrap();
    again.write_all(&tape).unwrap();
    again.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let _ = again.read_to_end(&mut Vec::new());
    assert_eq!(r.house.calls.lock().unwrap().len(), before);
}

#[test]
fn guessing_locks_out_and_noise_does_no_harm() {
    let r = room();
    let (computer, me) = r.paired();
    for i in 0..8u8 {
        let mut s = TcpStream::connect(("127.0.0.1", r.host.port())).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        // A browser's request, among other things.
        let _ = s.write_all(if i % 2 == 0 {
            b"GET / HTTP/1.1\r\nHost: x\r\n\r\n"
        } else {
            b"S\x00\x20aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        });
        let mut answer = Vec::new();
        let _ = s.read_to_end(&mut answer);
        assert!(answer.is_empty());
    }
    assert!(Session::connect(&computer, &me, quiet).is_err());
}

#[test]
fn switched_off_means_closed() {
    let r = room();
    let (computer, me) = r.paired();
    let port = r.host.port();
    let s = Session::connect(&computer, &me, quiet).unwrap();
    let Room { host, .. } = r;
    drop(host);
    std::thread::sleep(Duration::from_millis(200));
    assert!(s.call("echo", json!({})).is_err());
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

/// A phone that does by hand what the client does, up to the end of the greeting. It has not said anything yet.
type Line = (wire::Sender<TcpStream>, wire::Receiver<TcpStream>);
fn greeted(to: &Computer, me: &Identity) -> Line {
    let stream = TcpStream::connect(("127.0.0.1", to.port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut io = &stream;
    io.write_all(b"S").unwrap();
    let b = wire::builder(wire::SESSION).unwrap().local_private_key(&me.private).unwrap();
    let mut h = b.remote_public_key(&to.key).unwrap().build_initiator().unwrap();
    wire::say(&mut h, &mut io).unwrap();
    wire::hear(&mut h, &mut io).unwrap();
    wire::open(h, stream.try_clone().unwrap(), stream).unwrap()
}
fn ask(line: &Line, id: &str, command: &str) {
    let _ = line.0.send(&json!({ "id": id, "command": command, "args": {} }));
}

#[test]
fn a_phone_that_is_just_saying_hello_is_switched_off_as_well() {
    let r = room();
    let (computer, me) = r.paired();
    let mut line = greeted(&computer, &me);
    let Room { host, house, .. } = r;
    // Not on the list of connections yet, so nothing there could be ended.
    assert!(host.connected().is_empty());
    drop(host);
    ask(&line, "late", "echo");
    assert!(line.1.read::<Value>().is_err());
    assert!(house.calls.lock().unwrap().is_empty());
}

#[test]
fn nothing_answers_once_it_is_switched_off_whoever_still_holds_on_to_it() {
    let r = room();
    let (computer, me) = r.paired();
    let mut line = greeted(&computer, &me);
    let held = r.house.slow.lock().unwrap();
    // One command takes its time, another waits behind it.
    ask(&line, "slow", "slow");
    ask(&line, "next", "echo");
    let calls = || r.house.calls.lock().unwrap().clone();
    let t = Instant::now();
    while calls().is_empty() && t.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(calls(), ["slow"]);
    // As while news is on its way to a slow phone.
    let other = r.host.clone();
    r.host.stop();
    assert!(other.connected().is_empty());
    drop(held);
    assert!(line.1.read::<Value>().is_err());
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(calls(), ["slow"]);
    other.tell("timer.changed", &json!({}), Scope::Status);
    assert!(TcpStream::connect(("127.0.0.1", computer.port)).is_err());
}

#[test]
fn a_yes_after_switching_off_pairs_nobody() {
    let r = room();
    let (invite, me) = (r.invite(), Identity::new().unwrap());
    let phone = std::thread::spawn(move || pair(&invite, &me, "x", |_| {}));
    let t = Instant::now();
    while r.host.asking().is_none() && t.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let code = r.host.asking().unwrap().code;
    r.host.stop();
    let _ = r.host.answer(&code, Some(Scope::ALL.to_vec()));
    assert!(phone.join().unwrap().is_err());
    std::thread::sleep(Duration::from_millis(200));
    assert!(r.house.devices().is_empty() && r.host.asking().is_none());
}

#[test]
fn a_flood_is_slowed_down() {
    let r = room();
    let (computer, me) = r.paired();
    let s = Session::connect(&computer, &me, quiet).unwrap();
    let refused = (0..300).filter(|_| s.call("echo", json!({})).is_err()).count();
    assert!(refused > 100, "{refused}");
    std::thread::sleep(Duration::from_millis(300));
    assert!(s.call("echo", json!({})).is_ok());
}

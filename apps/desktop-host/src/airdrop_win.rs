//! AirDrop. With devices that are in the same network, such as a Mac that was told to look there, and with phones and tablets
//! over a radio link of their own, for which the Wi-Fi card is lent for a while: see docs/windows/AIRDROP.md.

use crate::alarm::{self, About, Note};
use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, Router};
use ol_drop::link::{Near, Way};
use ol_drop::{Offer, Shown};
use ol_platform_windows::air as helper;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{Ipv6Addr, SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const KEY: &str = "airdrop";
static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);
static ANSWER: Mutex<Option<Sender<bool>>> = Mutex::new(None);
/// Whether anybody may still knock: the door itself stays where it was once it has been opened.
static OPEN: AtomicBool = AtomicBool::new(false);
static PORT: Mutex<Option<u16>> = Mutex::new(None);
fn held<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
fn is_on(a: &App) -> bool {
    a.store().setting(KEY).ok().flatten().as_deref() == Some("1")
}
/// The same for this computer each time, and nothing that says who it is.
fn id() -> String {
    static ID: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        use std::hash::{BuildHasher, Hasher};
        format!("{:012x}", std::hash::RandomState::new().build_hasher().finish() & 0xffff_ffff_ffff)
    });
    ID.clone()
}
fn say(app: &AppHandle, title: String, text: String, buttons: Vec<(&'static str, &'static str, Value)>, hold: f64) {
    let note = Note { about: About::Phone, title, text, buttons, hold: Some(hold), page: "today", open: None };
    alarm::say(app, note);
}
fn named(files: &[String]) -> String {
    match files {
        [] => String::new(),
        [one] => one.clone(),
        [one, more @ ..] => format!("{one} 외 {}개", more.len()),
    }
}
fn ask(app: &AppHandle, o: &Offer) -> bool {
    touch();
    if !(OPEN.load(Ordering::SeqCst) || air_is_on()) || app.state::<Arc<App>>().platform.is_locked() {
        return false;
    }
    let (to, from) = channel();
    // One at a time: a second one would take the place of the first.
    if held(&ANSWER).is_some() {
        return false;
    }
    *held(&ANSWER) = Some(to);
    let who = if o.from.is_empty() { "누군가" } else { &o.from };
    let act = |yes: bool| json!({ "yes": yes });
    let buttons = vec![("받기", "airdrop.answer", act(true)), ("거절", "airdrop.answer", act(false))];
    let what = if o.files.is_empty() { named(&o.links) } else { named(&o.files) };
    say(app, format!("{who}의 에어드롭"), what, buttons, 40.0);
    let yes = from.recv_timeout(Duration::from_secs(42)).unwrap_or(false);
    held(&ANSWER).take();
    touch();
    if let Some(l) = o.links.first().filter(|_| yes) {
        // The person has seen where it leads and said yes to it. Wait for the card only if the router is unavailable.
        let mut air = held(&AIR);
        if let Some(a) = air.as_mut().filter(|a| !a.net) {
            (a.ends, a.link) = (true, Some(l.clone()));
        } else {
            let _ = app.state::<Arc<App>>().platform.open_url(l);
        }
    }
    yes
}
fn start(app: &AppHandle) -> AppResult<()> {
    let failed = |e: String| {
        eprintln!("airdrop: {e}");
        AppError::new(ErrorCode::Internal, "에어드롭을 켜지 못했습니다.")
    };
    let mut port = held(&PORT);
    if port.is_none() {
        let l = TcpListener::bind(("0.0.0.0", 0)).map_err(|e| failed(format!("{:?}", e.kind())))?;
        let own = l.local_addr().map_err(|e| failed(format!("{:?}", e.kind())))?.port();
        let name = app.state::<Arc<App>>().platform.host_name();
        take(app, l, &name).map_err(failed)?;
        *port = Some(own);
    }
    let mut shown = held(&SHOWN);
    if let (None, Some(port)) = (shown.as_ref(), *port) {
        *shown = Some(ol_drop::show(&id(), port).map_err(failed)?);
    }
    OPEN.store(true, Ordering::SeqCst);
    Ok(())
}
/// Takes what is given to `l`, once the person has said yes.
fn take(app: &AppHandle, l: TcpListener, name: &str) -> Result<(), String> {
    let (h, g) = (app.clone(), app.clone());
    let came = Arc::new(move |r: Result<Vec<std::path::PathBuf>, String>| match r {
        Ok(all) => {
            if let Some(first) = all.first() {
                let _ = g.state::<Arc<App>>().platform.reveal(first);
            }
            let names: Vec<_> =
                all.iter().map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
            say(&g, "에어드롭으로 받았습니다".into(), named(&names), Vec::new(), 5.0);
        }
        Err(e) => {
            eprintln!("airdrop: {e}");
            say(&g, "에어드롭을 받지 못했습니다".into(), "다시 보내 달라고 하세요".into(), Vec::new(), 6.0);
        }
    });
    let into = ol_platform_windows::mirror::downloads();
    ol_drop::serve(l, name, &into, Arc::new(move |o| ask(&h, o)), came)
}
// ---- over the air

impl Air {
    fn idle(&self) -> Duration {
        Duration::from_secs(if self.net { 30 * 60 } else { 5 * 60 })
    }
}
struct Air {
    /// `starting`, `on` or `ending`.
    now: &'static str,
    net: bool,
    touched: Instant,
    ends: bool,
    /// To be opened once the network is back.
    link: Option<String>,
    around: Vec<(String, SocketAddr)>,
}
static AIR: Mutex<Option<Air>> = Mutex::new(None);
fn air_is_on() -> bool {
    held(&AIR).as_ref().is_some_and(|a| a.now == "on")
}
fn touch() {
    if let Some(a) = held(&AIR).as_mut() {
        a.touched = Instant::now();
    }
}
fn view(a: &App) -> Value {
    let air = held(&AIR);
    let left = air.as_ref().map(|a| a.idle().saturating_sub(a.touched.elapsed()).as_secs());
    let around = air.iter().flat_map(|a| &a.around).map(|(n, at)| json!({ "name": n, "at": at.to_string() }));
    json!({
        "on": is_on(a), "ready": helper::ready(), "can": helper::ready() || helper::parts().is_some(),
        "air": air.as_ref().map_or("off", |a| a.now), "net": air.as_ref().is_some_and(|a| a.net), "left": left, "around": around.collect::<Vec<_>>(),
    })
}
fn told(app: &AppHandle) {
    let a = app.state::<Arc<App>>();
    a.bus.publish("airdrop.changed", None, view(&a));
}
fn set(app: &AppHandle, now: &'static str) {
    if let Some(a) = held(&AIR).as_mut() {
        a.now = now;
        a.net = now == "on" && helper::state() == "on net";
    }
    told(app);
}
/// Lends the card to it and stays with it until it is over.
fn fly(app: &AppHandle) -> AppResult<()> {
    if !helper::ready() {
        return Err(AppError::new(ErrorCode::Unsupported, "설정의 아이폰 화면에서 에어드롭을 먼저 준비하세요."));
    }
    {
        let mut air = held(&AIR);
        if air.is_some() {
            return Ok(());
        }
        helper::begin()?;
        *air = Some(Air {
            now: "starting",
            net: false,
            touched: Instant::now(),
            ends: false,
            link: None,
            around: Vec::new(),
        });
    }
    told(app);
    let app = app.clone();
    std::thread::spawn(move || {
        let went = stay(&app);
        set(&app, "ending");
        helper::end();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(45) && !matches!(helper::state().as_str(), "off" | "") {
            if helper::state().starts_with("failed") {
                eprintln!("airdrop helper: {}", helper::state());
                if went.is_ok() {
                    let _ = helper::rescue();
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        let link = held(&AIR).take().and_then(|a| a.link);
        if let Some(l) = link {
            let _ = app.state::<Arc<App>>().platform.open_url(&l);
        }
        told(&app);
        if let Err(e) = went {
            eprintln!("airdrop: {e}");
            say(&app, "에어드롭을 켜지 못했습니다".into(), "인터넷은 곧 돌아옵니다".into(), Vec::new(), 6.0);
        }
    });
    Ok(())
}
fn stay(app: &AppHandle) -> Result<(), String> {
    let t = Instant::now();
    let mut began = false;
    let (index, own) = loop {
        helper::keep();
        let s = helper::state();
        began |= s == "taking" || s.starts_with("on");
        if held(&AIR).as_ref().is_none_or(|a| a.ends) {
            return Ok(());
        }
        if began && s.starts_with("failed") || t.elapsed() > Duration::from_secs(60) {
            return Err(format!("no link: {s}"));
        }
        if let Some(l) = helper::link().filter(|_| s.starts_with("on")) {
            break l;
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    // The door is opened once; who may come in is asked each time.
    static DOOR: AtomicBool = AtomicBool::new(false);
    if !DOOR.load(Ordering::SeqCst) {
        let l = TcpListener::bind((Ipv6Addr::UNSPECIFIED, 8771)).map_err(|e| format!("door: {:?}", e.kind()))?;
        take(app, l, NAME)?;
        DOOR.store(true, Ordering::SeqCst);
    }
    let near = Near::new(Way { index, own }, &id(), Some(8771))?;
    near.look(true);
    let _beacon = helper::Beacon::new();
    touch();
    set(app, "on");
    say(app, "에어드롭을 켰습니다".into(), format!("아이폰의 공유 › AirDrop에서 {NAME}을 고르세요"), Vec::new(), 6.0);
    // Who does not want to talk to everybody is left alone for a while.
    let mut missing = false;
    let asked = Arc::new(Mutex::new(HashMap::<SocketAddr, Instant>::new()));
    loop {
        helper::keep();
        std::thread::sleep(Duration::from_millis(400));
        if held(&AIR).as_ref().is_none_or(|a| a.ends || a.touched.elapsed() > a.idle()) {
            return Ok(());
        }
        let state = helper::state();
        if state == "on net" && held(&AIR).as_ref().is_some_and(|a| !a.net) {
            set(app, "on");
        } else if (missing || !state.is_empty()) && !state.starts_with("on") {
            return Err(state);
        }
        missing = state.is_empty();
        let there = near.there();
        let gone = held(&AIR).as_mut().is_some_and(|a| {
            let n = a.around.len();
            a.around.retain(|p| there.contains(&p.1));
            a.around.len() != n
        });
        if gone {
            told(app);
        }
        for to in there {
            let known = held(&AIR).as_ref().is_some_and(|a| a.around.iter().any(|p| p.1 == to));
            let mut all = asked.lock().unwrap_or_else(PoisonError::into_inner);
            if known || all.get(&to).is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
                continue;
            }
            all.insert(to, Instant::now());
            let app = app.clone();
            std::thread::spawn(move || {
                let Ok(name) = ol_drop::hello(to) else { return };
                if let Some(a) = held(&AIR).as_mut().filter(|a| a.around.iter().all(|p| p.1 != to)) {
                    a.around.push((name, to));
                }
                told(&app);
            });
        }
    }
}
/// What the others see. The name of the computer is often nothing anybody would know again.
const NAME: &str = "Chak";
/// As it was when the app ended.
pub fn begin(app: &AppHandle) {
    let a = app.state::<Arc<App>>().inner().clone();
    if !a.demo && is_on(&a) {
        let _ = start(app);
    }
}
pub fn register(r: &mut Router, handle: &AppHandle) {
    let h = handle.clone();
    r.register(read("airdrop.get"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(view(&h.state::<Arc<App>>()))
    });
    let h = handle.clone();
    r.register(write("airdrop.set"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        let on = parse_args::<Args>(args)?.on;
        let a = h.state::<Arc<App>>().inner().clone();
        if a.demo {
            return Err(AppError::new(ErrorCode::Unsupported, "데모에서는 다른 기기와 연결하지 않습니다."));
        }
        if on {
            start(&h)?;
        } else {
            OPEN.store(false, Ordering::SeqCst);
            held(&SHOWN).take();
        }
        a.store().set_setting(KEY, if on { "1" } else { "0" })?;
        Ok(view(&a))
    });
    let h = handle.clone();
    r.register(write("airdrop.setup"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let a = h.state::<Arc<App>>().inner().clone();
        let exe = helper::parts().filter(|_| !a.demo);
        helper::setup(
            &exe.ok_or_else(|| AppError::new(ErrorCode::Unsupported, "이 앱에는 에어드롭 부품이 없습니다."))?,
        )?;
        Ok(view(&a))
    });
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_HOTKEY, ..write("airdrop.air") }, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            /// The other way round when it is left out.
            on: Option<bool>,
        }
        let a = h.state::<Arc<App>>().inner().clone();
        if a.demo {
            return Err(AppError::new(ErrorCode::Unsupported, "데모에서는 다른 기기와 연결하지 않습니다."));
        }
        let is = held(&AIR).is_some();
        if parse_args::<Args>(args)?.on.unwrap_or(!is) {
            fly(&h)?;
        } else if let Some(a) = held(&AIR).as_mut() {
            a.ends = true;
        }
        Ok(view(&a))
    });
    // Who is there. Takes some seconds, for they answer when they like.
    r.register(read("airdrop.look"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let all = ol_drop::peers(&id(), Duration::from_secs(4));
        Ok(json!(all.iter().map(|p| json!({ "name": p.name, "at": p.at.to_string() })).collect::<Vec<_>>()))
    });
    let h = handle.clone();
    r.register(write("airdrop.send"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            at: String,
        }
        let to: SocketAddr =
            parse_args::<Args>(args)?.at.parse().map_err(|_| AppError::invalid("받을 기기를 다시 고르세요."))?;
        let files = rfd::FileDialog::new().set_title("에어드롭으로 보낼 파일").pick_files().unwrap_or_default();
        if files.is_empty() {
            return Ok(json!({ "sent": null }));
        }
        let name = if to.is_ipv6() { NAME.to_owned() } else { h.state::<Arc<App>>().platform.host_name() };
        touch();
        let went = ol_drop::send(to, &name, &files);
        touch();
        match went {
            Ok(true) => Ok(json!({ "sent": true })),
            Ok(false) => Err(AppError::new(ErrorCode::PermissionDenied, "상대가 받지 않았습니다.")),
            Err(e) => {
                eprintln!("airdrop: {e}");
                Err(AppError::new(ErrorCode::Internal, "보내지 못했습니다. 기기가 가까이 있는지 보세요."))
            }
        }
    });
    r.register(CommandSpec { sources: UI_AND_HOTKEY, ..write("airdrop.answer") }, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            yes: bool,
        }
        let yes = parse_args::<Args>(args)?.yes;
        if let Some(to) = held(&ANSWER).as_ref() {
            let _ = to.send(yes);
        }
        Ok(Value::Null)
    });
}

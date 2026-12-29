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
fn ask(app: &AppHandle, o: &Offer, radio: bool) -> bool {
    let visible = || if radio { air_is_on() } else { OPEN.load(Ordering::SeqCst) };
    if !visible() || app.state::<Arc<App>>().platform.is_locked() {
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
    let yes = yes && visible();
    if let Some(l) = o.links.first().filter(|_| yes) {
        let _ = app.state::<Arc<App>>().platform.open_url(l);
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
        take(app, l, &name, false).map_err(failed)?;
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
fn take(app: &AppHandle, l: TcpListener, name: &str, radio: bool) -> Result<(), String> {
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
    ol_drop::serve(l, name, &into, Arc::new(move |o| ask(&h, o, radio)), came)
}
// ---- over the air

struct Air {
    now: &'static str,
    visible: bool,
    ends: bool,
    around: Vec<(String, SocketAddr)>,
}
static AIR: Mutex<Option<Air>> = Mutex::new(None);
fn air_is_on() -> bool {
    held(&AIR).as_ref().is_some_and(|a| a.now == "on" && a.visible && !a.ends)
}
pub fn release() {
    if let Some(a) = held(&AIR).as_mut() {
        a.ends = true;
        a.now = "ending";
    }
}
fn view(a: &App) -> Value {
    let air = held(&AIR);
    let around = air.iter().flat_map(|a| &a.around).map(|(n, at)| json!({ "name": n, "at": at.to_string() }));
    json!({
        "on": is_on(a), "ready": helper::ready(), "can": helper::ready() || helper::parts().is_some(),
        "air": air.as_ref().map_or("off", |a| a.now), "net": air.as_ref().is_some_and(|a| matches!(a.now, "on" | "standby")), "left": null, "around": around.collect::<Vec<_>>(),
    })
}
fn told(app: &AppHandle) {
    let a = app.state::<Arc<App>>();
    a.bus.publish("airdrop.changed", None, view(&a));
}
fn set(app: &AppHandle, now: &'static str) {
    if let Some(a) = held(&AIR).as_mut() {
        if !a.ends {
            a.now = now;
        }
        if now != "on" {
            a.around.clear();
        }
    }
    told(app);
}
/// Lends the card to it and stays with it until it is over.
fn fly(app: &AppHandle) -> AppResult<()> {
    if !helper::ready() {
        return Err(AppError::new(ErrorCode::Unsupported, "설정의 아이폰 화면에서 에어드롭을 먼저 준비하세요."));
    }
    let previous;
    {
        let mut air = held(&AIR);
        if let Some(a) = air.as_mut() {
            a.visible = true;
            return Ok(());
        }
        previous = helper::changed();
        helper::begin()?;
        *air = Some(Air { now: "starting", visible: true, ends: false, around: Vec::new() });
    }
    told(app);
    let app = app.clone();
    std::thread::spawn(move || {
        let went = stay(&app, previous);
        set(&app, "ending");
        let t = Instant::now();
        let state = loop {
            let s = helper::state();
            if s == "off" || s.starts_with("failed") || t.elapsed() >= Duration::from_secs(75) {
                break s;
            }
            if !helper::end() && t.elapsed() > Duration::from_secs(2) {
                break s;
            }
            std::thread::sleep(Duration::from_millis(300));
        };
        if state != "off" && state != "failed: net" {
            let _ = helper::rescue();
        }
        held(&AIR).take();
        told(&app);
        if state == "failed: net" {
            say(
                &app,
                "이 Wi-Fi 연결을 유지할 수 없었습니다".into(),
                "인터넷이 다시 연결됐습니다".into(),
                Vec::new(),
                6.0,
            );
        } else if state != "off" {
            say(&app, "Wi-Fi를 복원하는 중입니다".into(), "잠시 후 연결을 확인하세요".into(), Vec::new(), 6.0);
        } else if went.is_err() {
            say(&app, "에어드롭을 켜지 못했습니다".into(), "원래 Wi-Fi로 돌아왔습니다".into(), Vec::new(), 6.0);
        }
    });
    Ok(())
}
fn stay(app: &AppHandle, previous: Option<std::time::SystemTime>) -> Result<(), String> {
    let t = Instant::now();
    let mut began = false;
    loop {
        helper::keep();
        began |= helper::changed() != previous;
        let s = helper::state();
        began |= s == "taking" || s == "returning";
        if began && held(&AIR).as_ref().is_none_or(|a| a.ends) {
            return Ok(());
        }
        if s == "on net" {
            break;
        }
        if began && (s.starts_with("failed") || matches!(s.as_str(), "returning" | "off"))
            || t.elapsed() > Duration::from_secs(100)
        {
            return Err("no station".into());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    let mut discovery = None;
    let mut asked = HashMap::<SocketAddr, Instant>::new();
    let mut since = Instant::now();
    loop {
        if !helper::keep() {
            return Err("helper ended".into());
        }
        std::thread::sleep(Duration::from_millis(200));
        let visible = {
            let air = held(&AIR);
            let Some(a) = air.as_ref().filter(|a| !a.ends) else { return Ok(()) };
            a.visible
        };
        let state = helper::state();
        if !state.is_empty() && state != "on net" {
            return Err("station ended".into());
        }
        if !visible {
            discovery = None;
            asked.clear();
            since = Instant::now();
            if held(&AIR).as_ref().is_some_and(|a| a.now != "standby") {
                set(app, "standby");
            }
            continue;
        }
        if discovery.is_none() {
            let Ok(near) = discover(app) else {
                if since.elapsed() > Duration::from_secs(10) {
                    if let Some(a) = held(&AIR).as_mut() {
                        a.visible = false;
                    }
                    say(app, "에어드롭을 켜지 못했습니다".into(), "인터넷 연결은 유지됩니다".into(), Vec::new(), 6.0);
                }
                continue;
            };
            discovery = Some((near, helper::Beacon::new()));
            set(app, "on");
            say(
                app,
                "에어드롭을 켰습니다".into(),
                format!("아이폰의 공유 › AirDrop에서 {NAME}을 고르세요"),
                Vec::new(),
                6.0,
            );
        }
        let Some((near, _)) = &discovery else { continue };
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
            if known || asked.get(&to).is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
                continue;
            }
            asked.insert(to, Instant::now());
            let app = app.clone();
            std::thread::spawn(move || {
                let Ok(name) = ol_drop::hello(to) else { return };
                if let Some(a) =
                    held(&AIR).as_mut().filter(|a| a.visible && a.now == "on" && a.around.iter().all(|p| p.1 != to))
                {
                    a.around.push((name, to));
                }
                told(&app);
            });
        }
    }
}
fn discover(app: &AppHandle) -> Result<Near, String> {
    let (index, own) = helper::link().ok_or("no link")?;
    // The door is opened once; who may come in is asked each time.
    static DOOR: AtomicBool = AtomicBool::new(false);
    if !DOOR.load(Ordering::SeqCst) {
        let l = TcpListener::bind((Ipv6Addr::UNSPECIFIED, 8771)).map_err(|e| format!("door: {:?}", e.kind()))?;
        take(app, l, NAME, true)?;
        DOOR.store(true, Ordering::SeqCst);
    }
    let near = Near::new(Way { index, own }, &id(), Some(8771))?;
    near.look(true);
    Ok(near)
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
        told(&h);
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
        let is = held(&AIR).as_ref().is_some_and(|a| a.visible);
        if parse_args::<Args>(args)?.on.unwrap_or(!is) {
            fly(&h)?;
        } else if let Some(a) = held(&AIR).as_mut() {
            a.visible = false;
        }
        Ok(view(&a))
    });
    let h = handle.clone();
    r.register(write("airdrop.release"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        release();
        Ok(view(&h.state::<Arc<App>>()))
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
        let went = ol_drop::send(to, &name, &files);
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

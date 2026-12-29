//! AirDrop with devices that are in the same network, such as a Mac that was told to look there. Off until it is wanted.
//! Apple's phones only speak it over a radio link of their own, which is not made yet: see docs/windows/AIRDROP.md.

use crate::alarm::{self, About, Note};
use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, Router};
use ol_drop::{Offer, Shown};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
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
    if !OPEN.load(Ordering::SeqCst) || app.state::<Arc<App>>().platform.is_locked() {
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
        let (h, g) = (app.clone(), app.clone());
        let name = app.state::<Arc<App>>().platform.host_name();
        let came = Arc::new(move |r: Result<Vec<std::path::PathBuf>, String>| match r {
            Ok(all) => {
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
        ol_drop::serve(l, &name, &into, Arc::new(move |o| ask(&h, o)), came).map_err(failed)?;
        *port = Some(own);
    }
    let mut shown = held(&SHOWN);
    if let (None, Some(port)) = (shown.as_ref(), *port) {
        *shown = Some(ol_drop::show(&id(), port).map_err(failed)?);
    }
    OPEN.store(true, Ordering::SeqCst);
    Ok(())
}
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
        Ok(json!({ "on": is_on(&h.state::<Arc<App>>()) }))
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
        Ok(json!({ "on": on }))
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
        let name = h.state::<Arc<App>>().platform.host_name();
        match ol_drop::send(to, &name, &files) {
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

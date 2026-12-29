//! The iPhone, spoken to directly: paired once by six digits in its settings, and from then on found by itself.

use crate::alarm::{self, About, Note};
use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, vault::SecretVault, AppError, AppResult, ErrorCode, Router};
use ol_near::cable::{self, Step};
use ol_near::pair::{self, Keys};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Where the keys lie in the store of Windows for secrets.
const KEYS: &str = "near";
/// As the phone lists this computer.
const NAME: &str = ".wildchak";
const WAITS: Duration = Duration::from_secs(1800);

#[derive(Default)]
struct Now {
    waits: bool,
    pin: Option<String>,
}
static NOW: Mutex<Now> = Mutex::new(Now { waits: false, pin: None });
fn now() -> MutexGuard<'static, Now> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}
fn vault() -> impl SecretVault {
    ol_platform_windows::CredentialVault::new("Operating Layer")
}
/// Where the image of Apple lies that the phone needs for its screen.
fn image() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("local.operatinglayer.desktop").join("iphone-image")
}
fn keys() -> AppResult<Option<Keys>> {
    Ok(vault().get(KEYS)?.and_then(|b| Keys::from_bytes(&b)))
}
/// Only looks how a paired phone can be reached, and says so where the log goes. Never becomes an app.
pub fn probe() -> bool {
    let args: Vec<String> = std::env::args().skip(1).take(2).collect();
    if args.first().is_some_and(|a| a == "--near-cable") {
        let mut k = keys().ok().flatten().unwrap_or_else(|| Keys::new(NAME));
        if cable::try_now(&mut k, NAME) {
            eprintln!("near: kept: {}", vault().set(KEYS, &k.to_bytes()).is_ok());
        }
        return true;
    }
    if args.first().is_none_or(|a| a != "--near-probe") {
        return false;
    }
    match keys() {
        Ok(Some(k)) if k.paired() => drop(ol_near::link::probe(&k, args.get(1).and_then(|a| a.parse().ok()), &image())),
        _ => eprintln!("near: no phone is paired"),
    }
    true
}
fn view() -> Value {
    let paired = keys().ok().flatten().is_some_and(|k| k.paired());
    let n = now();
    json!({ "paired": paired, "waits": n.waits, "pin": n.pin })
}
fn changed(app: &AppHandle) {
    app.state::<Arc<App>>().bus.publish("near.changed", None, view());
}
fn say(app: &AppHandle, title: &str, text: &str, hold: f64) {
    let (title, text) = (title.to_owned(), text.to_owned());
    alarm::say(
        app,
        Note { about: About::Phone, title, text, buttons: Vec::new(), hold: Some(hold), page: "today", open: None },
    );
}
fn begin(app: &AppHandle) -> AppResult<()> {
    {
        let mut n = now();
        if n.waits {
            return Ok(());
        }
        (n.waits, n.pin) = (true, None);
    }
    let k = match keys() {
        Ok(k) => k.unwrap_or_else(|| Keys::new(NAME)),
        Err(e) => {
            now().waits = false;
            return Err(e);
        }
    };
    let (to, from) = std::sync::mpsc::channel();
    // Some phones look for this computer by themselves, others have to be at the cable once. Whichever comes first.
    let (h, mut own, tell) = (app.clone(), k.clone(), to.clone());
    std::thread::spawn(move || {
        let r = pair::wait(&mut own, NAME, WAITS, |pin| {
            say(&h, &format!("아이폰에 {pin} 입력"), "아이폰에 나온 칸에 이 숫자를 넣으세요", 90.0);
            now().pin = Some(pin);
            changed(&h);
        });
        let _ = tell.send(r.map(|p| (p, own)));
    });
    let (h, mut own) = (app.clone(), k);
    std::thread::spawn(move || {
        let r = cable::once(&mut own, NAME, WAITS, |s| {
            let (title, text) = match s {
                Step::Trust => ("아이폰에서 ‘신뢰’를 누르세요", "아이폰 암호를 넣으면 끝납니다"),
                Step::Unlock => ("아이폰의 잠금을 푸세요", "케이블은 그대로 두세요"),
                Step::Keys => ("거의 다 됐습니다", "케이블을 아직 빼지 마세요"),
            };
            say(&h, title, text, 40.0);
        });
        let _ = to.send(r.map(|p| (p, own)));
    });
    let app = app.clone();
    std::thread::spawn(move || {
        // Both have to fail before it has failed.
        let done = from.recv().ok().and_then(|r| if r.is_ok() { Some(r) } else { from.recv().ok() });
        let done = done.unwrap_or_else(|| Err(AppError::internal("아이폰과 짝을 짓지 못했습니다.")));
        let done = done.and_then(|(p, k)| vault().set(KEYS, &k.to_bytes()).map(|()| p));
        {
            let mut n = now();
            (n.waits, n.pin) = (false, None);
        }
        match done {
            Ok(p) => {
                eprintln!("near: paired with {}", p.model);
                say(&app, "아이폰과 짝을 지었습니다", "케이블을 빼세요. 이제부터 무선입니다", 8.0);
            }
            Err(e) => say(&app, "아이폰과 짝을 짓지 못했습니다", &e.message, 8.0),
        }
        changed(&app);
    });
    Ok(())
}
pub fn register(r: &mut Router, handle: &AppHandle) {
    r.register(read("near.get"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(view())
    });
    let h = handle.clone();
    r.register(write("near.pair"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if h.state::<Arc<App>>().demo {
            return Err(AppError::new(ErrorCode::Unsupported, "데모에서는 실제 아이폰과 연결하지 않습니다."));
        }
        begin(&h)?;
        changed(&h);
        Ok(view())
    });
}

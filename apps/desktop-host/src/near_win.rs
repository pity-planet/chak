//! The iPhone, spoken to directly: paired once by six digits in its settings, and from then on found by itself.

use crate::alarm::{self, About, Note};
use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, AppError, AppResult, ErrorCode, Router};
use ol_near::cable::{self, Step};
use ol_near::pair::{self, Keys};
use ol_platform_windows::mirror::{self, image, keep, keys, setup};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// As the phone lists this computer.
const NAME: &str = ".wildchak";
fn pairing_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|n| !n.trim().is_empty())
        .map_or_else(|| NAME.to_owned(), |n| format!("{NAME} ({n})"))
}
const WAITS: Duration = Duration::from_secs(1800);

#[derive(Default)]
struct Now {
    waits: bool,
    pin: Option<String>,
    issue: Option<String>,
}
static NOW: Mutex<Now> = Mutex::new(Now { waits: false, pin: None, issue: None });
fn now() -> MutexGuard<'static, Now> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}
/// Only looks how a paired phone can be reached, and says so where the log goes. Never becomes an app.
pub fn probe() -> bool {
    let args: Vec<String> = std::env::args().skip(1).take(2).collect();
    if args.first().is_some_and(|a| a == "--near-cable") {
        let mut k = Keys::new(NAME);
        if cable::try_now(&mut k, &pairing_name()) {
            eprintln!("near: kept: {}", keep(&k).is_ok());
        }
        return true;
    }
    if args.first().is_some_and(|a| a == "--near-try") {
        let steps: Vec<String> = std::env::args().skip(2).collect();
        if let Ok(Some(k)) = keys() {
            ol_near::trial::run(&k, &image(), &steps);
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
    let phones = mirror::phones().unwrap_or_default();
    let n = now();
    json!({ "phones": phones, "paired": paired, "waits": n.waits, "pin": n.pin, "issue": n.issue })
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
/// Consume one new attachment per attempt. The next pass can handle a second cable.
fn newly_attached(previous: &mut Vec<String>, ids: Vec<String>, known: impl Fn(&str) -> bool) -> Option<String> {
    previous.retain(|id| ids.contains(id));
    for id in ids {
        if previous.contains(&id) {
            continue;
        }
        previous.push(id.clone());
        if id.is_empty() || !known(&id) {
            return Some(id);
        }
    }
    None
}
#[test]
fn one_attempt_per_attachment() {
    let mut prev = Vec::new();
    let mut scan =
        |ids: &[&str]| newly_attached(&mut prev, ids.iter().map(|s| s.to_string()).collect(), |s| s == "old");
    assert_eq!(scan(&["old"]), None);
    assert_eq!(scan(&["old", "a", "b"]).as_deref(), Some("a"));
    assert_eq!(scan(&["old", "a", "b"]).as_deref(), Some("b"));
    assert_eq!(scan(&["b", "a"]), None);
    assert_eq!(scan(&[]), None);
    assert_eq!(scan(&["a"]).as_deref(), Some("a"));
}

pub fn watch_cable(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let a = app.state::<Arc<App>>();
        if a.demo {
            return;
        }
        let mut previous = Vec::new();
        loop {
            if !a.is_paused() && !a.platform.is_locked() && !now().waits {
                let devices = mirror::cable::phones();
                let ids = if devices.is_empty() {
                    Vec::new()
                } else {
                    cable::attached().unwrap_or_else(|| vec![String::new(); devices.len()])
                };
                if newly_attached(&mut previous, ids, mirror::known).is_some_and(|id| begin(&app, Some(id)).is_ok()) {
                    changed(&app);
                }
            }
            std::thread::sleep(Duration::from_secs(4));
        }
    });
}
fn begin(app: &AppHandle, target: Option<String>) -> AppResult<()> {
    let automatic = target.is_some();
    {
        let mut n = now();
        if n.waits {
            return Ok(());
        }
        (n.waits, n.pin) = (true, None);
        n.issue = None;
    }
    let k = Keys::new(NAME);
    let (to, from) = std::sync::mpsc::channel();
    // Cancel the other listener as soon as a pairing succeeds.
    let announced = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    if !automatic {
        let cancelled = finished.clone();
        // Some phones look for this computer by themselves, others have to be at the cable once. Whichever comes first.
        let (h, mut own, tell) = (app.clone(), k.clone(), to.clone());
        std::thread::spawn(move || {
            let r = pair::wait_until(
                &mut own,
                &pairing_name(),
                WAITS,
                |pin| {
                    if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                        return;
                    }
                    say(&h, &format!("아이폰에 {pin}을 입력하세요."), "", 90.0);
                    now().pin = Some(pin);
                    changed(&h);
                },
                &cancelled,
            );
            let _ = tell.send(r.map(|p| (p, own, String::new())));
        });
    }
    let cancelled = finished.clone();
    let notified = announced.clone();
    let (h, mut own) = (app.clone(), k);
    std::thread::spawn(move || {
        let usb = Mutex::new(String::new());

        let r = cable::matching(
            &mut own,
            &pairing_name(),
            &cancelled,
            if automatic { Duration::from_secs(90) } else { WAITS },
            |s| {
                if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                    return;
                }
                let issue = match s {
                    Step::Unlock => Some("아이폰의 잠금을 푸세요.".into()),
                    Step::Trust => Some("아이폰에서 ‘신뢰’를 누르세요.".into()),
                    Step::Keys => None,
                };
                {
                    let mut n = now();
                    if n.issue == issue && s != Step::Keys {
                        return;
                    }
                    n.issue = issue;
                }
                changed(&h);
                if automatic && (s == Step::Keys || notified.swap(true, std::sync::atomic::Ordering::Relaxed)) {
                    return;
                }
                let (title, text) = match s {
                    Step::Trust => ("아이폰에서 ‘신뢰’를 누르세요.", "케이블은 그대로 두세요."),
                    Step::Unlock => ("아이폰의 잠금을 푸세요.", "케이블은 그대로 두세요."),
                    Step::Keys => ("거의 다 됐습니다.", "케이블을 아직 빼지 마세요."),
                };
                say(&h, title, text, 40.0);
            },
            |id| {
                if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                    return false;
                }
                if target.as_ref().is_some_and(|t| !t.is_empty() && t != id) {
                    return false;
                }
                if automatic
                    && (h.state::<Arc<App>>().is_paused()
                        || h.state::<Arc<App>>().platform.is_locked()
                        || mirror::known(id))
                {
                    return false;
                }
                *usb.lock().unwrap_or_else(PoisonError::into_inner) = id.to_owned();
                true
            },
        );
        let _ = to.send(r.map(|p| (p, own, usb.into_inner().unwrap_or_else(PoisonError::into_inner))));
    });
    let app = app.clone();
    std::thread::spawn(move || {
        // Both have to fail before it has failed.
        let done = from.recv().ok().and_then(|r| if r.is_ok() { Some(r) } else { from.recv().ok() });
        finished.store(true, std::sync::atomic::Ordering::Release);
        let done = done.unwrap_or_else(|| Err(AppError::internal("아이폰을 페어링하지 못했습니다.")));
        let done = done.and_then(|(p, k, id)| {
            mirror::remember(&k, if p.name.is_empty() { &p.model } else { &p.name }, &id).map(|()| p)
        });
        {
            let mut n = now();
            (n.waits, n.pin) = (false, None);
            n.issue = done.as_ref().err().map(|e| e.message.to_string());
        }
        if automatic {
            if done.is_ok() {
                crate::iphone::refresh(&app);
            }
            if !announced.load(std::sync::atomic::Ordering::Relaxed) {
                match &done {
                    Ok(_) => say(&app, "아이폰을 페어링했습니다.", "설정 › 아이폰에서 열 수 있습니다.", 6.0),
                    Err(e) => say(&app, "아이폰을 페어링하지 못했습니다.", &e.message, 8.0),
                }
            }
            changed(&app);
            return;
        }
        match done {
            Ok(p) => {
                eprintln!("near: paired with {}", p.model);
                crate::iphone::refresh(&app);
                say(&app, "아이폰을 페어링했습니다.", "설정 › 아이폰에서 열기를 누르세요.", 8.0);
            }
            Err(e) => say(&app, "아이폰을 페어링하지 못했습니다.", &e.message, 8.0),
        }
        changed(&app);
    });
    Ok(())
}
fn available(h: &AppHandle) -> AppResult<()> {
    if h.state::<Arc<App>>().demo {
        return Err(AppError::new(ErrorCode::Unsupported, "데모에서는 아이폰 연결 준비를 실행하지 않습니다."));
    }
    Ok(())
}

fn launch() -> AppResult<()> {
    if !setup::start_apple() {
        return Err(AppError::internal(
            "Apple 기기 앱을 열지 못했습니다. 시작 메뉴에서 열고 약관이나 업데이트를 확인하세요.",
        ));
    }
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(600));
        if setup::apple() == "running" {
            return Ok(());
        }
    }
    Err(AppError::internal(
        "Apple 기기 앱이나 USB 연결 서비스가 준비되지 않았습니다. 실행을 취소했으면 다시 열고, 앱의 약관과 연결 상태를 확인하세요.",
    ))
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let h = handle.clone();
    r.register(read("near.check"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        available(&h)?;
        let video = std::thread::Builder::new().spawn(mirror::video_status);
        let apple = setup::apple();
        Ok(json!({
            "apple": apple,
            "videoOffered":mirror::video_offered(),
            "video": video.ok().and_then(|worker| worker.join().ok()).unwrap_or("unknown"),
            "receiver": mirror::receiver_there(),
            "winget": setup::has_winget(),
            "cached": ol_near::image::cached(&image())
        }))
    });
    let h = handle.clone();
    r.register(write("near.setup"), move |_, args| {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            action: Action,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "lowercase")]
        enum Action {
            Apple,
            Receiver,
            Image,
            Installer,
            Features,
            Video,
            Select(String),
            Launch,
        }
        let action = parse_args::<Args>(args)?.action;
        available(&h)?;
        let product = match action {
            Action::Apple => setup::Product::Apple,
            Action::Installer => setup::Product::Installer,
            Action::Features => setup::Product::Features,
            Action::Select(slot) => {
                let n = now();
                if n.waits || mirror::window().is_some() {
                    return Err(AppError::internal("아이폰 창을 닫은 뒤 선택하세요."));
                }
                mirror::choose_phone(&slot)?;
                drop(n);
                changed(&h);
                crate::iphone::refresh(&h);
                return Ok(Value::Null);
            }
            Action::Video => {
                std::thread::Builder::new()
                    .spawn(mirror::install_video)
                    .ok()
                    .and_then(|w| w.join().ok())
                    .unwrap_or(Err("재생 부품을 확인하지 못했습니다."))
                    .map_err(AppError::internal)?;
                return Ok(Value::Null);
            }
            Action::Receiver => match setup::install_receiver() {
                Ok(true) => return Ok(Value::Null),
                Ok(false) => {
                    return Err(AppError::internal(
                        "UxPlay 설치가 취소됐거나 실패했습니다. 설치 창의 오류를 확인하고 다시 시도하세요.",
                    ))
                }
                Err(_) => {
                    return Err(AppError::internal("WinGet을 열지 못했습니다. Windows 앱 설치 관리자를 확인하세요."))
                }
            },
            Action::Image => {
                let result = std::thread::Builder::new()
                    .spawn(|| ol_near::image::prepare(&image()))
                    .ok()
                    .and_then(|worker| worker.join().ok());
                if !matches!(result, Some(Ok(()))) {
                    return Err(AppError::internal(
                        "개발용 이미지를 받지 못했습니다. 인터넷 연결과 PC 저장 공간을 확인한 뒤 다시 시도하세요.",
                    ));
                }
                return Ok(Value::Null);
            }
            Action::Launch => {
                launch()?;
                return Ok(Value::Null);
            }
        };
        if !setup::open(product) {
            return Err(AppError::internal("설치 페이지를 열지 못했습니다. 스토어 또는 기본 브라우저를 확인하세요."));
        }
        Ok(Value::Null)
    });
    r.register(read("near.get"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(view())
    });
    let h = handle.clone();
    r.register(write("near.pair"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        available(&h)?;
        match setup::apple() {
            "closed" | "starting" => launch()?,
            "broken" => return Err(AppError::internal("Apple 기기 앱을 복구한 뒤 페어링을 다시 시작하세요.")),
            // Preserve PIN pairing and the direct USB fallback when the app is unavailable.
            _ => {}
        }
        begin(&h, None)?;
        changed(&h);
        Ok(view())
    });
}

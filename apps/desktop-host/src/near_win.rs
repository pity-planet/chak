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
        let mut k = keys().ok().flatten().unwrap_or_else(|| Keys::new(NAME));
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
    let n = now();
    json!({ "paired": paired, "waits": n.waits, "pin": n.pin, "issue": n.issue })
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
pub fn watch_cable(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let a = app.state::<Arc<App>>();
        loop {
            if a.store().setting("tour.cable").ok().flatten().is_some()
                || keys().map_or(true, |k| k.is_some_and(|k| k.paired()))
            {
                break;
            }
            if !a.is_paused()
                && !a.platform.is_locked()
                && !mirror::cable::phones().is_empty()
                && !view()["paired"].as_bool().unwrap_or(true)
                && !now().waits
            {
                if a.store().set_setting("tour.cable", "yes").is_ok() {
                    alarm::say(
                        &app,
                        Note {
                            about: About::Phone,
                            title: "아이폰을 연결할까요?".into(),
                            text: "아이폰 화면을 켜고 가까이 두세요".into(),
                            buttons: vec![("시작", "near.pair", json!({}))],
                            hold: Some(20.0),
                            page: "today",
                            open: None,
                        },
                    );
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(12));
        }
    });
}
fn begin(app: &AppHandle) -> AppResult<()> {
    {
        let mut n = now();
        if n.waits {
            return Ok(());
        }
        (n.waits, n.pin) = (true, None);
        n.issue = None;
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
        let r = pair::wait(&mut own, &pairing_name(), WAITS, |pin| {
            say(&h, &format!("아이폰에 {pin} 입력"), "아이폰에 나온 칸에 이 숫자를 넣으세요", 90.0);
            now().pin = Some(pin);
            changed(&h);
        });
        let _ = tell.send(r.map(|p| (p, own)));
    });
    let (h, mut own) = (app.clone(), k);
    std::thread::spawn(move || {
        let r = cable::once(&mut own, &pairing_name(), WAITS, |s| {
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
        let done = done.unwrap_or_else(|| Err(AppError::internal("아이폰을 페어링하지 못했습니다.")));
        let done = done.and_then(|(p, k)| keep(&k).map(|()| p));
        {
            let mut n = now();
            (n.waits, n.pin) = (false, None);
            n.issue = done.as_ref().err().map(|e| e.message.to_string());
        }
        match done {
            Ok(p) => {
                eprintln!("near: paired with {}", p.model);
                crate::iphone::refresh(&app);
                say(
                    &app,
                    "아이폰을 페어링했습니다",
                    "같은 네트워크에서 아이폰 열기를 누르세요. USB 테더링 중이면 케이블을 그대로 두세요.",
                    8.0,
                );
            }
            Err(e) => say(&app, "아이폰을 페어링하지 못했습니다", &e.message, 8.0),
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
            Launch,
        }
        let action = parse_args::<Args>(args)?.action;
        available(&h)?;
        let product = match action {
            Action::Apple => setup::Product::Apple,
            Action::Installer => setup::Product::Installer,
            Action::Features => setup::Product::Features,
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
        begin(&h)?;
        changed(&h);
        Ok(view())
    });
}

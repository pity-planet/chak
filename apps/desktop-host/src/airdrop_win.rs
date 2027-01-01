//! AirDrop. With devices that are in the same network, such as a Mac that was told to look there, and with phones and tablets
//! over a radio link of their own, for which the Wi-Fi card is lent for a while: see docs/windows/AIRDROP.md.

use crate::alarm::{self, About, Note};
use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, Router};
use ol_drop::idle::{self, Health, Mode, Recovery};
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
    {
        let mut answer = held(&ANSWER);
        if answer.is_some() {
            return false;
        }
        *answer = Some(to);
    }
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
            say(&g, "에어드롭으로 받았습니다.".into(), named(&names), Vec::new(), 5.0);
        }
        Err(e) => {
            eprintln!("airdrop: {e}");
            say(&g, "에어드롭을 받지 못했습니다.".into(), "다시 보내 달라고 하세요.".into(), Vec::new(), 6.0);
        }
    });
    let into = ol_platform_windows::mirror::downloads();
    let ask: ol_drop::Ask = Arc::new(move |o| ask(&h, o, radio));
    if radio {
        ol_drop::serve_with_activity(l, name, &into, ask, came, Activity::start)
    } else {
        ol_drop::serve(l, name, &into, ask, came)
    }
}
// ---- over the air

struct Air {
    now: &'static str,
    visible: bool,
    ends: bool,
    around: Vec<(String, SocketAddr)>,
}
const ALWAYS: &str = "airdrop.always";
static REASON: Mutex<&str> = Mutex::new("");
static RETRIES: std::sync::LazyLock<Mutex<Recovery>> = std::sync::LazyLock::new(Mutex::default);
static ORIGIN: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
static TRANSFERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct Activity;
impl Activity {
    fn start() -> Self {
        TRANSFERS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}
impl Drop for Activity {
    fn drop(&mut self) {
        *held(&LAST) = Some(Instant::now());
        TRANSFERS.fetch_sub(1, Ordering::SeqCst);
    }
}

fn reason(app: &AppHandle, text: &'static str) {
    if *held(&REASON) != text {
        *held(&REASON) = text;
        told(app);
    }
}
fn failure(app: &AppHandle, why: &'static str, count: usize) {
    if held(&RETRIES).fail_many(ORIGIN.elapsed(), count) {
        AUTO.store(false, Ordering::SeqCst);
        let _ = app.state::<Arc<App>>().store().set_setting(ALWAYS, "0");
        reason(
            app,
            network_reason(&helper::state()).unwrap_or("자동 연결을 중지했습니다. Wi-Fi 연결을 확인해 주세요."),
        );
        say(
            app,
            "에어드롭 자동 연결 중지".into(),
            "10분 동안 세 번 실패했습니다. 원래 Wi-Fi 연결을 확인하세요.".into(),
            Vec::new(),
            6.0,
        );
    } else {
        reason(app, why);
    }
}
static AUTO: AtomicBool = AtomicBool::new(false);
static VISIBLE: AtomicBool = AtomicBool::new(true);
pub static RADIO: std::sync::RwLock<()> = std::sync::RwLock::new(());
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
fn network_reason(state: &str) -> Option<&'static str> {
    Some(match state {
        "failed: net-save-offline" => "Wi-Fi 연결을 확인할 수 없습니다. 이 PC를 Wi-Fi에 연결해 주세요.",
        "failed: net-save-profile" => "연결한 Wi-Fi를 저장 목록에서 찾지 못했습니다. 저장된 Wi-Fi에 연결해 주세요.",
        "failed: net-save-scope" => {
            "사용자별 또는 정책으로 관리하는 Wi-Fi 설정을 안전하게 복원할 수 없어 중단했습니다."
        }
        "failed: net-save-station" => "Wi-Fi 채널이나 보안 설정을 읽지 못했습니다. 다른 Wi-Fi에 연결해 주세요.",
        "failed: net-save" => "Wi-Fi 설정을 저장하지 못했습니다. 저장 공간과 권한을 확인해 주세요.",
        "failed: net-wait" => "시간 안에 Wi-Fi에 다시 연결하지 못했습니다. 공유기 가까이에서 다시 시도해 주세요.",
        "failed: net" => "Wi-Fi 연결을 준비하지 못했습니다. 연결을 확인하고 다시 시도해 주세요.",
        _ => return None,
    })
}
fn returned(state: &str) -> bool {
    network_reason(state).is_some()
        || matches!(
            state,
            "off" | "failed: radio" | "failed: link" | "failed: missing firmware" | "failed: unsupported card"
        )
}

pub fn restore_for_update() -> AppResult<()> {
    let borrowed = held(&AIR).is_some();
    if borrowed {
        release();
    } else if !helper::keep() {
        let state = helper::state();
        if helper::ready() && !state.is_empty() && !returned(&state) {
            return Err(AppError::invalid("에어드롭 도우미가 Wi-Fi를 돌려줬는지 먼저 확인하세요."));
        }
        return Ok(());
    } else {
        helper::end();
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(90) {
        if held(&AIR).is_none() && returned(&helper::state()) && helper::wifi_connected() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Err(AppError::invalid("Wi-Fi 복원을 확인하지 못했습니다. 인터넷 연결을 확인한 뒤 다시 업데이트하세요."))
}

fn view(a: &App) -> Value {
    let ready = helper::ready();
    let air = held(&AIR);
    let around = air.iter().flat_map(|a| &a.around).map(|(n, at)| json!({ "name": n, "at": at.to_string() }));
    json!({
        "on": is_on(a), "always": AUTO.load(Ordering::SeqCst), "ready": ready || air.is_some(), "old": helper::is_old(), "can": ready || air.is_some() || helper::parts().is_some(),
        "air": air.as_ref().map_or("off", |a| a.now), "net": air.as_ref().is_some_and(|a| matches!(a.now, "on" | "standby")), "left": null, "reason": *held(&REASON), "around": around.collect::<Vec<_>>(),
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
fn resume(air: Option<&mut Air>, automatic: bool) -> AppResult<bool> {
    if let Some(a) = air {
        if a.ends || a.now == "ending" {
            return Err(AppError::invalid("Wi-Fi가 복원된 뒤 다시 켜세요."));
        }
        if !automatic {
            a.visible = true;
            helper::wake();
            *held(&LAST) = Some(Instant::now());
        }
        return Ok(true);
    }
    Ok(false)
}
/// Lends the card to it and stays with it until it is over.
fn fly(app: &AppHandle, automatic: bool) -> AppResult<()> {
    let previous;
    {
        let _permit = RADIO.try_read().map_err(|_| AppError::invalid("Chak 업데이트 중입니다."))?;
        let mut air = held(&AIR);
        if resume(air.as_mut(), automatic)? {
            return Ok(());
        }
        if !automatic && held(&RETRIES).stopped {
            *held(&RETRIES) = Recovery::default();
        }
        previous = helper::changed();
        if automatic && !AUTO.load(Ordering::SeqCst) {
            return Ok(());
        }
        let state = helper::state();
        if helper::keep() {
            if !matches!(state.as_str(), "on net" | "rejoining") {
                return Err(AppError::invalid("에어드롭 도우미가 사용 중입니다. 잠시 뒤 다시 시도하세요."));
            }
        } else {
            if !helper::ready() {
                return Err(AppError::new(
                    ErrorCode::Unsupported,
                    "설정의 아이폰 화면에서 에어드롭을 먼저 준비하세요.",
                ));
            }
            if !helper::wifi_connected() {
                return Err(AppError::invalid("인터넷에 연결된 Wi-Fi를 먼저 선택하세요."));
            }
            if !state.is_empty() && !returned(&state) {
                return Err(AppError::invalid("Wi-Fi 복원 상태를 먼저 확인하세요."));
            }
            helper::begin()?;
        }
        *air = Some(Air { now: "starting", visible: VISIBLE.load(Ordering::SeqCst), ends: false, around: Vec::new() });
    }
    *held(&REASON) = "시작 중 · 공유기 연결 확인";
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
        // A running helper is still the station. Never start the forced recovery beside it.
        if !returned(&state) && !helper::keep() {
            let _ = helper::rescue();
        }
        let intentional = held(&AIR).as_ref().is_some_and(|a| a.ends);
        if !intentional && (went.is_err() || state.starts_with("failed") || !returned(&state)) {
            let why = network_reason(&state).unwrap_or_else(|| match state.as_str() {
                _ if went.as_ref().is_err_and(|e| e == "internet") => "인터넷 없음 · Wi-Fi 복원 후 재시도 대기",
                "failed: radio" => "라디오 종료 · Wi-Fi 복원 후 재시도 대기",
                "failed: link" => "AWDL 반복 종료 · 원래 Wi-Fi 복원 요청",
                _ => "도우미 연결 실패 · Wi-Fi 복원 확인 중",
            });
            failure(&app, why, if state == "failed: link" { 3 } else { 1 });
        } else {
            reason(&app, "");
        }
        held(&AIR).take();
        changed_demand();
        told(&app);
        if intentional || held(&RETRIES).stopped {
            return;
        }
        if state == "failed: missing firmware" || state == "failed: unsupported card" {
            let why = if state.ends_with("firmware") {
                "카드 펌웨어가 없습니다."
            } else {
                "지원하지 않는 Wi-Fi 카드입니다."
            };
            say(&app, why.into(), "기기 함께 쓰기나 케이블로 보내세요".into(), Vec::new(), 6.0);
        } else if let Some(why) = network_reason(&state) {
            say(&app, "에어드롭을 켜지 못했습니다.".into(), why.into(), Vec::new(), 6.0);
        } else if state != "off" {
            say(&app, "Wi-Fi를 복원하는 중입니다.".into(), "잠시 후 연결을 확인하세요.".into(), Vec::new(), 6.0);
        } else if went.is_err() {
            say(&app, "에어드롭을 켜지 못했습니다.".into(), "원래 Wi-Fi로 돌아왔습니다.".into(), Vec::new(), 6.0);
        }
    });
    Ok(())
}
fn stay(app: &AppHandle, previous: Option<std::time::SystemTime>) -> Result<(), String> {
    let t = Instant::now();
    let mut began = false;
    loop {
        let alive = helper::keep();
        began |= helper::changed() != previous;
        let s = helper::state();
        began |= s == "taking" || s == "returning";
        if (began || alive) && held(&AIR).as_ref().is_none_or(|a| a.ends) {
            return Ok(());
        }
        if alive && matches!(s.as_str(), "on net" | "rejoining") {
            break;
        }
        if began && (s.starts_with("failed") || matches!(s.as_str(), "returning" | "off"))
            || t.elapsed() > Duration::from_secs(100)
        {
            return Err("no station".into());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    let mut scanner = helper::Sharing::listen();
    let mut uncertain = false;
    let mut scan_retry = Instant::now() + Duration::from_secs(if scanner.is_some() { 3 } else { 90 });
    let mut last = Instant::now();
    let mut wall = std::time::SystemTime::now();
    let mut last_net = last;
    let mut down = None;
    let mut sleeping = false;
    let mut interval = 250;
    let mut bt_retry = 1;

    let mut saving = helper::saving();
    let mut last_power = last;
    *held(&LAST) = Some(last);
    let mut discovery: Option<Near> = None;
    let mut beacon: Option<helper::Beacon> = None;
    let mut retry = Instant::now();
    let mut checked = Instant::now();
    let mut warned = false;
    let mut asked = HashMap::<SocketAddr, Instant>::new();
    let mut since = Instant::now();
    loop {
        if !helper::keep() {
            return Err("helper ended".into());
        }
        std::thread::park_timeout(Duration::from_millis(interval));
        let visible = {
            let air = held(&AIR);
            let Some(a) = air.as_ref().filter(|a| !a.ends) else { return Ok(()) };
            a.visible
        };
        let state = helper::state();
        if !state.is_empty() && !matches!(state.as_str(), "on net" | "rejoining") {
            return Err("station ended".into());
        }
        let tick = Instant::now();
        // Windows' monotonic clock can exclude time spent suspended.
        let current = std::time::SystemTime::now();
        let gap = (tick - last).max(current.duration_since(wall).unwrap_or_default());
        wall = current;
        last = tick;
        if gap >= Duration::from_secs(15) {
            scanner = None;
            scan_retry = tick;
            last_net = tick;
            last_power = tick;
            saving = helper::saving();
            discovery = None;
            beacon = None;
            retry = tick;
            bt_retry = 1;
            asked.clear();
            since = tick;
            down = None;
            *held(&LAST) = Some(tick);
            uncertain = false;
        }
        if last_power.elapsed().as_secs() >= 20 {
            saving = helper::saving();
            last_power = tick;
        }
        if last_net.elapsed().as_secs() >= 4 {
            last_net = tick;
            match helper::internet() {
                Some(false) => {
                    helper::offline();
                    down.get_or_insert(tick);
                }
                Some(true) | None => down = None,
            }
        }
        let outage = down.map_or(Duration::ZERO, |t| tick - t);
        let health = idle::health(gap, state == "rejoining", outage);
        if health == Health::Restore {
            return Err("internet".into());
        }
        if visible && !uncertain && scanner.is_none() && tick >= scan_retry {
            scanner = helper::Sharing::listen();
            scan_retry = tick + Duration::from_secs(if scanner.is_none() { 90 } else { 3 });
        }
        if !visible {
            scanner = None;
            scan_retry = tick;
        }
        if scanner.as_ref().is_some_and(|w| !w.reliable()) {
            uncertain = true;
            scanner = None;
        }
        let scan = scanner.as_ref().and_then(helper::Sharing::sharing);
        if scanner.is_some() && scan.is_none() && tick >= scan_retry {
            scanner = None;
            scan_retry = tick + Duration::from_secs(60);
        }
        if scan.is_some() {
            scan_retry = tick;
        }
        if scan == Some(true) {
            *held(&LAST) = Some(tick);
        }
        let quiet = held(&LAST).map_or(Duration::ZERO, |at| tick.saturating_duration_since(at));
        let busy = TRANSFERS.load(Ordering::SeqCst) > 0;
        let mode = idle::mode(visible, scan.is_some(), busy, quiet, saving);
        let rest = matches!(mode, Mode::Listen | Mode::Hidden) && !busy && helper::rest();
        if sleeping && !rest {
            helper::wake();
            since = tick;
            bt_retry = 1;
            retry = tick;
        }
        sleeping = rest;
        interval = if rest {
            if saving {
                3000
            } else {
                1500
            }
        } else if saving {
            900
        } else {
            500
        };
        let why = match health {
            Health::Changing => "Wi-Fi 변경 또는 재연결 중 · 공유기 우선",
            Health::Offline => "인터넷 없음 · 연결 회복 대기",
            Health::Resume => "절전 복귀 · 연결 확인 중",
            _ => match mode {
                Mode::Hidden => "숨김 · 인터넷 연결 유지",
                Mode::NoScanner if uncertain => "계속 켜짐 · 공유 신호 형식을 확인할 수 없음",
                Mode::NoScanner => "계속 켜짐 · Bluetooth 수신을 확인할 수 없음",
                Mode::Listen if !rest => "계속 켜짐 · 도우미 대기 신호 사용 불가",
                Mode::Listen if saving => "공유 신호 대기 · 배터리 절약",
                Mode::Listen => "공유 신호 대기 · 인터넷 우선",
                _ if busy => "전송 중 · 완료까지 연결 유지",
                _ if beacon.is_none() && discovery.is_some() => "수신 대기 · Bluetooth 광고 재시도 중",
                _ if saving => "켜짐 · 배터리 사용 중, 30초 뒤 대기",
                _ => "켜짐 · 1분간 사용하지 않으면 대기",
            },
        };
        reason(app, why);
        if !visible || rest {
            discovery = None;
            beacon = None;
            warned = false;
            asked.clear();
            since = Instant::now();
            if held(&AIR).as_ref().is_some_and(|a| a.now != "standby") {
                set(app, "standby");
            }
            continue;
        }
        if checked.elapsed() >= Duration::from_secs(3) {
            checked = Instant::now();
            if discovery.as_ref().is_some_and(|n| helper::link() != Some((n.way.index, n.way.own))) {
                eprintln!("airdrop: link changed, restarting mDNS");
                discovery = None;
            }
        }
        if discovery.as_ref().is_some_and(Near::ended) {
            eprintln!("airdrop: mDNS stopped, restarting");
            discovery = None;
        }
        if beacon.as_ref().is_some_and(|b| match b.started() {
            Some(true) => false,
            Some(false) => since.elapsed() > Duration::from_secs(10),
            None => true,
        }) {
            eprintln!("airdrop: Bluetooth advertising stopped, restarting");
            beacon = None;
            since = Instant::now();
        }
        if (discovery.is_none() || beacon.is_none()) && Instant::now() >= retry {
            retry = Instant::now() + Duration::from_secs(bt_retry);
            bt_retry = (bt_retry * 2).min(60);
            if discovery.is_none() {
                discovery = discover(app).ok();
            }
            if beacon.is_none() {
                beacon = helper::Beacon::new();
            }
        }
        if beacon.as_ref().and_then(helper::Beacon::started) == Some(true) && discovery.is_some() {
            bt_retry = 1;
        }
        let Some(near) = discovery.as_ref().filter(|n| n.announced()) else {
            if held(&AIR).as_ref().is_some_and(|a| a.now != "starting") {
                set(app, "starting");
                since = Instant::now();
            }
            if !warned && since.elapsed() > Duration::from_secs(8) {
                warned = true;
                say(
                    app,
                    "에어드롭에서 이 PC를 찾을 수 없습니다.".into(),
                    "Bluetooth와 무선 연결을 확인하세요. 다시 시도합니다.".into(),
                    Vec::new(),
                    6.0,
                );
            }
            continue;
        };
        if !air_is_on() {
            set(app, "on");
            warned = false;
            asked.clear();
        }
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
static MAINTAINER: std::sync::OnceLock<std::thread::Thread> = std::sync::OnceLock::new();
fn changed_demand() {
    if let Some(worker) = MAINTAINER.get() {
        worker.unpark();
    }
}

fn maintain(app: &AppHandle) {
    let _ = MAINTAINER.set(std::thread::current());
    let mut last = std::time::SystemTime::now();
    let mut connected = false;
    loop {
        if !AUTO.load(Ordering::SeqCst) || held(&AIR).is_some() {
            connected = false;
            std::thread::park();
            last = std::time::SystemTime::now();
            continue;
        }
        std::thread::sleep(Duration::from_secs(if helper::saving() { 10 } else { 5 }));
        let resumed = last.elapsed().unwrap_or_default().as_secs() >= 18;
        last = std::time::SystemTime::now();
        if !AUTO.load(Ordering::SeqCst) || RADIO.try_read().is_err() || held(&AIR).is_some() {
            connected = false;
            continue;
        }
        if !held(&RETRIES).due(ORIGIN.elapsed()) {
            connected = false;
            continue;
        }
        let wifi = helper::wifi_connected();
        let settling = resumed || !connected;
        connected = wifi;
        if !wifi {
            reason(app, "일반 Wi-Fi 대기 · 인터넷에 연결된 Wi-Fi 필요");
        } else if !held(&RETRIES).ready(ORIGIN.elapsed(), wifi, settling) {
            reason(
                app,
                if resumed {
                    "절전 복귀 · Wi-Fi 확인 중"
                } else {
                    "시작 또는 Wi-Fi 변경 · 연결 확인 중"
                },
            );
        } else if !returned_or_new() {
            reason(app, "Wi-Fi 복원 확인 대기 · 카드를 다시 빌리지 않음");
        } else if helper::ready() {
            failure(app, "시작 실패 · 다음 시도 대기", 1);
        }
    }
}
fn returned_or_new() -> bool {
    let state = helper::state();
    state.is_empty() || returned(&state) || state == "on net"
}
/// As it was when the app ended.
pub fn begin(app: &AppHandle) {
    let a = app.state::<Arc<App>>().inner().clone();
    if a.demo {
        return;
    }
    AUTO.store(helper::ready() && a.store().setting(ALWAYS).ok().flatten().as_deref() == Some("1"), Ordering::SeqCst);
    if matches!(helper::state().as_str(), "on net" | "rejoining") && helper::keep() {
        let _ = fly(app, false);
    }
    let handle = app.clone();
    std::thread::spawn(move || maintain(&handle));
    if is_on(&a) {
        let _ = start(app);
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hit {
    turn: u32,
    at: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Give {
    at: String,
    found: Option<Hit>,
}

fn check(files: &[std::path::PathBuf]) -> AppResult<()> {
    if files.iter().any(|p| p.is_dir()) {
        return Err(AppError::invalid("폴더는 아직 보낼 수 없습니다. ZIP으로 압축해 주세요."));
    }
    if files.is_empty() || !files.iter().all(|p| p.is_file()) {
        return Err(AppError::invalid("보낼 파일을 찾을 수 없습니다."));
    }
    Ok(())
}

pub fn give(h: &AppHandle, at: &str, files: &[std::path::PathBuf]) -> AppResult<()> {
    check(files)?;
    let to = held(&AIR)
        .as_ref()
        .filter(|a| a.visible && a.now == "on" && !a.ends)
        .and_then(|a| a.around.iter().find(|(_, addr)| addr.to_string() == at))
        .map(|p| p.1)
        .ok_or_else(|| AppError::invalid("받을 기기를 다시 고르세요."))?;
    send(h, to, files).map(drop)
}

fn send(h: &AppHandle, to: SocketAddr, files: &[std::path::PathBuf]) -> AppResult<Value> {
    let name = if to.is_ipv6() { NAME.to_owned() } else { h.state::<Arc<App>>().platform.host_name() };
    let _active = to.is_ipv6().then(Activity::start);
    let went = ol_drop::send(to, &name, files);
    match went {
        Ok(true) => Ok(json!({ "sent": true })),
        Ok(false) => Err(AppError::new(ErrorCode::PermissionDenied, "상대가 받지 않았습니다.")),
        Err(e) => {
            eprintln!("airdrop: {e}");
            Err(AppError::new(ErrorCode::Internal, "보내지 못했습니다. 기기가 가까이 있는지 보세요."))
        }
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
        let _permit = RADIO.try_read().map_err(|_| AppError::invalid("Chak 업데이트 중입니다."))?;
        let exe = helper::parts().filter(|_| !a.demo);
        if held(&AIR).is_some() || helper::keep() {
            return Err(AppError::invalid("원래 Wi-Fi로 되돌린 뒤 도우미를 업데이트하세요."));
        }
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
        let on = parse_args::<Args>(args)?.on.unwrap_or(!is);
        if on && is {
            *held(&LAST) = Some(Instant::now());
            helper::wake();
        }
        if on == is {
            return Ok(view(&a));
        }
        VISIBLE.store(on, Ordering::SeqCst);
        if on {
            fly(&h, false)?;
        } else if let Some(a) = held(&AIR).as_mut() {
            a.visible = false;
        }
        Ok(view(&a))
    });
    let h = handle.clone();
    r.register(write(ALWAYS), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        let on = parse_args::<Args>(args)?.on;
        let a = h.state::<Arc<App>>();
        if a.demo {
            return Err(AppError::invalid("먼저 에어드롭을 준비하세요."));
        }
        if on {
            VISIBLE.store(true, Ordering::SeqCst);
            if held(&AIR).is_some() || helper::wifi_connected() {
                fly(&h, false)?;
            } else if !helper::ready() {
                return Err(AppError::invalid("먼저 에어드롭을 준비하세요."));
            } else {
                if held(&RETRIES).stopped {
                    *held(&RETRIES) = Recovery::default();
                }
                reason(&h, "일반 Wi-Fi 대기 · 인터넷에 연결된 Wi-Fi 필요");
            }
        }
        a.store()
            .set_setting(ALWAYS, if on { "1" } else { "0" })
            .map_err(|_| AppError::internal("항상 켜 두기 설정을 저장하지 못했습니다."))?;

        AUTO.store(on, Ordering::SeqCst);
        changed_demand();
        if !on && held(&AIR).is_none() {
            reason(&h, "");
        }
        told(&h);
        Ok(view(&a))
    });
    let h = handle.clone();
    r.register(write("airdrop.release"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        h.state::<Arc<App>>().store().set_setting(ALWAYS, "0")?;
        AUTO.store(false, Ordering::SeqCst);
        release();
        reason(&h, "");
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
        send(&h, to, &files)
    });
    let h = handle.clone();
    let give_files =
        CommandSpec { module: Some(ol_core::ModuleId::System), allowed_when_paused: false, ..write("airdrop.give") };
    r.register(give_files, move |_, args| {
        let Give { at, found } = parse_args(args)?;
        if found.is_some() && !crate::slide::shows(&h, "palette") {
            return Err(AppError::invalid("보낼 파일을 다시 선택하세요."));
        }
        if let Some(hit) = found {
            let path = h.state::<Arc<crate::find::Find>>().told(hit.turn, hit.at)?;
            give(&h, &at, &[path])?;
        } else {
            crate::ring::give(&h, &at)?;
        }
        Ok(Value::Null)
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_waits_for_the_card() {
        for state in ["", "on net", "taking", "returning", "failed: restore"] {
            assert!(!returned(state));
        }
        assert!(returned("off"));
        assert!(returned("failed: net"));
        assert!(returned("failed: net-save"));
        assert!(returned("failed: net-wait"));
        assert_ne!(network_reason("failed: net-save"), network_reason("failed: net-wait"));
        assert!(!returned("failed: net-unknown"));
    }

    #[test]
    fn reuse_the_card_even_in_standby() {
        assert!(!resume(None, false).unwrap());
        for now in ["starting", "standby", "on"] {
            let mut air = Air { now, visible: now == "on", ends: false, around: Vec::new() };
            assert!(resume(Some(&mut air), false).unwrap());
            assert!(air.visible && !air.ends);
            assert_eq!(air.now, now);
            air.ends = true;
            assert!(resume(Some(&mut air), false).is_err());
        }
    }
    #[test]
    fn only_held_files() {
        assert!(parse_args::<Give>(json!({"at":"x","paths":["file"]})).is_err());
        assert!(parse_args::<Give>(json!({"at":"x","found":{"turn":1,"at":0}})).is_ok());
        let here = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let file = here.join("Cargo.toml");
        assert!(check(&[file.clone(), here.clone()]).is_err());
        assert!(check(&[here.join("missing-file")]).is_err());
        assert!(check(&[file, here.join("src/main.rs")]).is_ok());
    }
}

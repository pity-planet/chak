//! Windows: the notices of an iPhone that is paired with this computer. A drop at the upper edge says them as they come,
//! and the page of the phone lists them. They are only kept in memory and gone when the app ends.
//!
//! And its screen: the phone sends it to this computer, where it takes its place in Slide Over.

use crate::alarm::{self, About, Note};
use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, Router};
use ol_platform_windows::drive::{To, Told};
use ol_platform_windows::iphone::{self, News, Notice, Status};
use ol_platform_windows::mirror;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Manager};

const PREFS: &str = "iphone";
/// So many seconds out of sight, and the phone is let go. Before that it is there again at once.
const PUT_ASIDE: u32 = 600;
const MOST: usize = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Prefs {
    on: bool,
    /// Whether this computer waits for the screen of the phone.
    screen: bool,
    /// How large it is here for how large it is in the hand.
    sizes: Option<BTreeMap<String, f64>>,
    size: f64,
    /// Which one it is and how far its pointer goes, as it was last.
    model: String,
    #[serde(rename = "speed")]
    pace: f64,
    /// The way to its mirroring, once it was found, and whether the person was asked for that.
    reach: Option<String>,
    asked: bool,
    /// Whether the drop shows the words, or only the app they are from.
    words: bool,
    /// The device that was chosen, where there are several.
    device: Option<String>,
    /// Whether this computer makes a network of its own for them.
    direct: bool,
    /// What is known of the others that were chosen before, by their identifiers.
    known: BTreeMap<String, Known>,
    /// Identifier and name of apps that say nothing.
    quiet: BTreeMap<String, String>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            on: true,
            screen: true,
            sizes: None,
            size: 1.0,
            model: String::new(),
            pace: 1.0,
            reach: None,
            asked: false,
            words: true,
            device: None,
            direct: false,
            known: BTreeMap::new(),
            quiet: BTreeMap::new(),
        }
    }
}
/// What belongs to one phone or tablet and to no other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    model: String,
    speed: f64,
    sizes: Option<BTreeMap<String, f64>>,
    size: f64,
    reach: Option<String>,
    asked: bool,
}
impl Default for Known {
    fn default() -> Self {
        Self { model: String::new(), speed: 1.0, sizes: None, size: 1.0, reach: None, asked: false }
    }
}
impl Prefs {
    fn migrate(&mut self, primary: &str) {
        if self.sizes.is_none() {
            self.sizes = Some(BTreeMap::from([(primary.to_owned(), self.size)]));
        }
    }
    fn size_for(&self, id: &str) -> f64 {
        self.sizes.as_ref().and_then(|m| m.get(id)).copied().unwrap_or(1.0)
    }
    /// Puts away what is known of the one before, and takes out what is known of this one.
    fn turn_to(&mut self, id: &str, model: &str) {
        // The first choice may only give its name to the one that was used all along.
        let same = self.device.as_deref() == Some(id)
            || self.device.is_none() && (self.model.is_empty() || self.model == model);
        if !same {
            let old = Known {
                model: std::mem::take(&mut self.model),
                speed: self.pace,
                sizes: self.sizes.take(),
                size: self.size,
                reach: self.reach.take(),
                asked: self.asked,
            };
            self.known.insert(self.device.clone().unwrap_or_default(), old);
            // One that was used before it had a name.
            let nameless = self.known.get("").is_some_and(|k| k.model == model);
            let new = self.known.remove(id).or_else(|| if nameless { self.known.remove("") } else { None });
            let new = new.unwrap_or_default();
            self.sizes = new.sizes;
            (self.model, self.pace, self.size) = (model.to_owned(), new.speed, new.size);
            (self.reach, self.asked) = (new.reach, new.asked);
        }
        self.device = Some(id.to_owned());
    }
    fn is_tablet(&self) -> bool {
        self.model.starts_with("iPad")
    }
}
#[derive(Default)]
struct State {
    disconnected: bool,
    status: Option<Status>,
    name: String,
    battery: Option<u8>,
    /// The newest first.
    notices: Vec<Notice>,
    /// The one the drop says right now, as far as is known.
    said: Option<u32>,
    /// What its window is called, while its screen is here.
    window: Option<String>,
    /// Whether it has taken the mouse and the keyboard.
    hands: bool,
}
#[derive(Default)]
pub struct Phone(Mutex<State>);
impl Phone {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn prefs(app: &App) -> Prefs {
    app.store().setting(PREFS).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn selected(app: &AppHandle) -> AppResult<String> {
    if let Some(id) = mirror::monitor_id() {
        return Ok(id);
    }
    Ok(crate::slide::display_in_use(app)?.id)
}
pub fn on_display(app: &AppHandle, id: &str) -> AppResult<f64> {
    let a = app.state::<Arc<App>>();
    let mut p = prefs(&a);
    if p.sizes.is_none() {
        let screens = a.platform.list_displays()?;
        let primary =
            screens.iter().find(|d| d.primary).ok_or_else(|| AppError::invalid("주 모니터를 찾지 못했습니다."))?;
        p.migrate(&primary.id);
        a.store().set_setting(PREFS, &json!(p).to_string())?;
    }
    Ok(p.size_for(id))
}
fn view(app: &AppHandle) -> Value {
    let p = prefs(app.state::<Arc<App>>().inner());
    let phone = app.state::<Phone>();
    let s = phone.state();
    json!({ "missingPair": p.on && (s.status==Some(Status::Missing) || p.device.is_none() && !matches!(s.status,Some(Status::On | Status::Refused))), "on": p.on, "screen": p.screen, "receiver": mirror::near() || mirror::receiver_there(), "seen": s.window.is_some(),
            "hands": s.hands, "reach": p.reach.is_some(), "words": p.words, "quiet": p.quiet, "status": s.status.unwrap_or(Status::Off),
            "name": s.name, "battery": s.battery, "notices": s.notices })
}
fn changed(app: &AppHandle) {
    app.state::<Arc<App>>().bus.publish("iphone.changed", None, view(app));
}

#[derive(Debug, PartialEq)]
enum Screen {
    Direct,
    Receiver,
    Wait,
    Pair,
}

fn screen_for(p: &Prefs, paired: bool, receiver: bool) -> Screen {
    if paired {
        Screen::Direct
    } else if receiver {
        Screen::Receiver
    } else if p.model.starts_with("iPhone") || p.known.values().any(|k| k.model.starts_with("iPhone")) {
        Screen::Wait
    } else {
        Screen::Pair
    }
}

#[test]
fn screen_with_tablet_selected() {
    let mut p = Prefs { model: "iPhone14,7".to_owned(), device: Some("phone".to_owned()), ..Default::default() };
    p.turn_to("tablet", "iPad13,4");
    assert_eq!(screen_for(&p, true, false), Screen::Direct);
    assert_eq!(screen_for(&p, true, true), Screen::Direct);
    assert_eq!(screen_for(&p, false, true), Screen::Receiver);
    assert_eq!(screen_for(&p, false, false), Screen::Wait);
    assert_eq!(p.device.as_deref(), Some("tablet"));
    assert_eq!(screen_for(&Prefs::default(), false, false), Screen::Pair);
}
/// For which device the helper runs now.
static RUNS: Mutex<Option<(Option<String>, bool)>> = Mutex::new(None);

// The helper reports "hands 0" after live() returns. WM_CLOSE hides the window sooner.
static ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// The helper quits immediately on EOF. Send WM_CLOSE while it can still answer.
fn release_screen(a: &App) {
    if let Some(id) = mirror::id() {
        let _ = a.platform.close_window(&id);
    }
    for _ in 0..50 {
        if !ACTIVE.load(std::sync::atomic::Ordering::SeqCst) && mirror::window().is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn direct_screen() -> bool {
    let runs = RUNS.lock().unwrap_or_else(PoisonError::into_inner);
    runs.as_ref().is_some_and(|(d, _)| d.as_deref() == Some(mirror::NEAR))
}
/// Waits for the screen of the phone as long as it is wanted. A demo has one that is made up, and only when it is given.
fn refresh_screen(app: &AppHandle, a: &App) {
    let p = prefs(a);
    let (p_size, model, pace) =
        (selected(app).and_then(|id| on_display(app, &id)).unwrap_or(1.0), p.model.clone(), p.pace);
    let caps = a.store().setting("caps_hangul").ok().flatten().as_deref() == Some("1");
    let real = !a.demo || std::env::var_os("OL_PHONE_STAND_IN").is_some();
    // A phone that has agreed is spoken to directly; a demo never does that.
    let route = screen_for(&p, !a.demo && mirror::near(), mirror::receiver_there());
    let near = route == Screen::Direct;
    let device = if near { Some(mirror::NEAR.to_owned()) } else { p.device };
    let wanted = (p.screen && real && !a.is_paused() && matches!(route, Screen::Direct | Screen::Receiver))
        .then_some((device, caps));
    let mut runs = RUNS.lock().unwrap_or_else(PoisonError::into_inner);
    if *runs == wanted {
        return;
    }
    if runs.as_ref().is_some_and(|(d, _)| d.as_deref() == Some(mirror::NEAR)) {
        release_screen(a);
    }
    mirror::stop();
    ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    came(app, mirror::Said::Gone);
    if let Some((device, caps)) = &wanted {
        mirror::set_size(p_size);
        let h = app.clone();
        mirror::start(device.as_deref(), if near { "" } else { &model }, pace, *caps, Arc::new(move |s| came(&h, s)));
    }
    *runs = wanted;
}
static FADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Debug, PartialEq)]
enum Distance {
    Wait,
    Warn,
    Release,
}

fn distance(weak: u8, losses: bool, visible: Option<bool>) -> Distance {
    if weak < 4 && !losses {
        return Distance::Wait;
    }
    match visible {
        Some(false) => Distance::Release,
        Some(true) => Distance::Warn,
        None => Distance::Wait,
    }
}
fn weak_run(previous: u8, signal: Option<i32>) -> u8 {
    if signal.is_some_and(|db| db <= -85) {
        previous.saturating_add(1)
    } else {
        0
    }
}
#[test]
fn weak_signal_must_persist_and_visible_phone_is_never_closed() {
    let mut run = 0;
    for db in [-86, -87, -88, -74, -90, -82, -87] {
        run = weak_run(run, Some(db));
        assert_eq!(distance(run, false, Some(false)), Distance::Wait);
    }
    assert_eq!(weak_run(3, None), 0);
    assert_eq!(distance(4, false, Some(true)), Distance::Warn);
    assert_eq!(distance(4, false, Some(false)), Distance::Release);
    assert_eq!(distance(0, true, Some(true)), Distance::Warn);
    assert_eq!(distance(0, true, None), Distance::Wait);
    assert_eq!(distance(0, true, Some(false)), Distance::Release);
}
fn came(app: &AppHandle, said: mirror::Said) {
    match said {
        mirror::Said::Fading => {
            FADING.store(true, std::sync::atomic::Ordering::Release);
            return;
        }
        mirror::Said::Shown(_) => {
            FADING.store(false, std::sync::atomic::Ordering::Release);
            app.state::<Phone>().state().window = mirror::id();
            if direct_screen() {
                let a = app.state::<Arc<App>>().inner().clone();
                let id = mirror::id();
                let h = app.clone();
                std::thread::spawn(move || {
                    let (mut run, mut warned) = (0, false);
                    let mut hidden = 0;
                    while let Some(id) = id.as_deref() {
                        std::thread::sleep(std::time::Duration::from_secs(1));
                        if !mirror::is(id) {
                            break;
                        }
                        // The Bluetooth signal may belong to the selected tablet.
                        run = weak_run(run, if prefs(&a).is_tablet() { None } else { iphone::strength() });
                        if !mirror::is(id) {
                            break;
                        }
                        let visible =
                            crate::over::phone_visible(&h).or_else(|| a.platform.window(id).ok().map(|w| !w.minimized));
                        let loss = FADING.swap(false, std::sync::atomic::Ordering::AcqRel);
                        hidden = if visible == Some(false) { hidden + 1 } else { 0 };
                        match distance(run, loss, visible) {
                            Distance::Warn if !warned => {
                                warned = true;
                                say(&h, About::Phone, "아이폰 연결이 약합니다.", "아이폰을 가까이 두세요.", 4.);
                            }
                            Distance::Release => {
                                let _ = a.platform.close_window(id);
                                break;
                            }
                            Distance::Wait if run == 0 && !loss => warned = false,
                            _ => {}
                        }
                        if hidden >= PUT_ASIDE {
                            let _ = a.platform.close_window(id);
                            break;
                        }
                    }
                });
            }
            if let Err(e) = crate::over::phone_came(app) {
                // It still can be used where it is.
                eprintln!("phone: {}", e.message);
                mirror::ask(mirror::Ask::Free);
            }
        }
        mirror::Said::Narrow(n) => {
            let app = app.clone();
            // Asking for all of them takes a moment.
            std::thread::spawn(move || meant(&app, n));
            return;
        }
        mirror::Said::Turned => return crate::over::phone_turned(app),
        mirror::Said::Model(m) => {
            if !direct_screen() || !prefs(&app.state::<Arc<App>>()).is_tablet() {
                keep(app, |p| p.model = m);
            }
            return;
        }
        mirror::Said::Pace(n) => return keep(app, |p| p.pace = n),
        mirror::Said::Moved => {
            if let Ok(size) = selected(app).and_then(|id| on_display(app, &id)) {
                mirror::set_size(size);
            }
            return;
        }
        mirror::Said::Sized(size) => {
            if let Err(e) = keep_size(app, size) {
                eprintln!("phone: {}", e.message);
            }
            return;
        }
        mirror::Said::Carried(load) => {
            use mirror::Load;
            let (title, text) = match &load {
                Load::Text => ("아이폰에서 복사한 글을 가져왔습니다.", "Ctrl+V로 붙여넣으세요."),
                Load::Picture => ("아이폰에서 복사한 사진을 가져왔습니다.", "Ctrl+V로 붙여넣으세요."),
                Load::File(name) => ("아이폰에서 파일을 받아 다운로드 폴더에 두었습니다.", name.as_str()),
                Load::Copied => ("아이폰에 사진을 붙였습니다.", "붙일 곳을 누르고 Ctrl+V를 누르세요."),
                Load::Gone => ("아이폰으로 보냈습니다.", "아이폰의 파일 앱 › 다운로드에 있습니다."),
                Load::Nothing => ("옮기지 못했습니다.", "아이폰의 잠금을 풀고 다시 하세요."),
            };
            return say(app, About::Phone, title, text, 4.0);
        }
        mirror::Said::Locked => {
            return say(app, About::Phone, "아이폰이 잠겨 있습니다.", "아이폰의 잠금을 푸세요.", 12.0)
        }
        mirror::Said::DeveloperOff => {
            return say(
                app,
                About::Phone,
                "개발자 모드가 꺼져 있습니다.",
                "아이폰 설정 › 개인정보 보호 및 보안에서 개발자 모드를 켜세요.",
                12.0,
            )
        }
        mirror::Said::NotFound => {
            return say(
                app,
                About::Phone,
                "아이폰을 찾지 못했습니다.",
                "아이폰과 PC가 같은 Wi-Fi에 연결됐는지 확인하세요.",
                12.0,
            )
        }
        mirror::Said::VideoFailed => {
            return say(
                app,
                About::Phone,
                "아이폰 영상을 재생하지 못했습니다.",
                "설정 › 아이폰에서 아이폰 화면 재생 부품과 그래픽 장치를 다시 검사하세요.",
                12.0,
            );
        }
        mirror::Said::ImageFailed => {
            return say(
                app,
                About::Phone,
                "아이폰 개발용 이미지를 설치하지 못했습니다.",
                "설정 › 아이폰에서 개발용 이미지를 다시 받으세요.",
                12.0,
            );
        }
        mirror::Said::PairFailed => return pair_prompt(app, "아이폰이 페어링 확인을 거절했습니다."),
        mirror::Said::Reached(there) => {
            if !there {
                let note = Note {
                    about: About::Phone,
                    title: "연결하지 못했습니다.".into(),
                    text: "아이폰 화면을 켜세요.".into(),
                    buttons: vec![("다시", "iphone.open", json!({}))],
                    hold: Some(12.0),
                    page: "today",
                    open: None,
                };
                return alarm::say(app, note);
            }
        }
        mirror::Said::Learnt(way) => {
            let found = way.is_some();
            keep(app, |p| (p.reach, p.asked) = (way.or(p.reach.take()), true));
            let (title, text) = match found {
                true => ("다음부터 저절로 연결합니다.", "검색이나 알림에서 아이폰을 열면 됩니다."),
                false => ("화면 미러링 단추를 찾지 못했습니다.", "아이폰에서 직접 눌러 연결할 수 있습니다."),
            };
            return say(app, About::Phone, title, text, 6.0);
        }
        mirror::Said::Hands(on) => {
            ACTIVE.store(on, std::sync::atomic::Ordering::SeqCst);
            app.state::<Phone>().state().hands = on;
            let p = prefs(&app.state::<Arc<App>>());
            if on && p.reach.is_none() && !p.asked && !direct_screen() {
                offer(app);
            }
        }
        mirror::Said::Gone => {
            let was = {
                let phone = app.state::<Phone>();
                let mut s = phone.state();
                s.hands = false;
                s.window.take()
            };
            let Some(id) = was else { return };
            crate::over::phone_went(app, &id);
        }
    }
    changed(app);
}
/// Another one shows itself than the one that was chosen last: a tablet, where it was a phone. The mouse goes to that one,
/// and nobody has to choose anything.
fn meant(app: &AppHandle, narrow: f64) {
    let a = app.state::<Arc<App>>().inner().clone();
    let mut p = prefs(&a);
    if a.demo || mirror::is_of(narrow, &p.model) || direct_screen() {
        return;
    }
    let all = iphone::devices();
    let Some(d) = all.iter().filter(|d| mirror::is_of(narrow, &d.model)).max_by_key(|d| d.near) else { return };
    p.turn_to(&d.id, &d.model);
    if let Err(e) = a.store().set_setting(PREFS, &json!(p).to_string()) {
        eprintln!("phone: {}", e.message);
    }
    if let Some(r) = RUNS.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        r.0 = Some(d.id.clone());
    }
    mirror::change(&d.id, &d.model);
    changed(app);
}
fn keep(app: &AppHandle, f: impl FnOnce(&mut Prefs)) {
    let a = app.state::<Arc<App>>().inner().clone();
    let was = prefs(&a);
    let mut p = was.clone();
    f(&mut p);
    if p == was {
        return;
    }
    let saved = a.store().set_setting(PREFS, &json!(p).to_string());
    if let Err(e) = saved {
        eprintln!("phone: {}", e.message);
    }
}
fn keep_size(app: &AppHandle, size: f64) -> AppResult<()> {
    let size = size.clamp(mirror::SIZES.0, mirror::SIZES.1);
    let id = selected(app)?;
    on_display(app, &id)?;
    let state = app.state::<Arc<App>>();
    let mut p = prefs(&state);
    p.sizes.get_or_insert_with(BTreeMap::new).insert(id, size);
    state.store().set_setting(PREFS, &json!(p).to_string())?;
    mirror::set_size(size);
    Ok(())
}
/// One step smaller or larger. Its own size is always one of them.
pub fn resize(app: &AppHandle, larger: bool) -> AppResult<()> {
    const STEPS: [f64; 8] = [0.6, 0.7, 0.85, 1.0, 1.15, 1.3, 1.5, 1.75];
    let now = on_display(app, &selected(app)?)?;
    let next = if larger {
        STEPS.iter().copied().find(|s| *s > now + 0.02)
    } else {
        STEPS.iter().rev().copied().find(|s| *s < now - 0.02)
    };
    if let Some(size) = next {
        keep_size(app, size)?;
        crate::over::phone_turned(app);
    }
    Ok(())
}
/// What the person does at the phone when this app cannot.
fn by_hand(app: &AppHandle) {
    let tablet = prefs(&app.state::<Arc<App>>()).is_tablet();
    let title = if tablet {
        "아이패드에서 화면 미러링을 누르세요."
    } else {
        "아이폰에서 화면 미러링을 누르세요."
    };
    say(app, About::Phone, title, "제어 센터에서 화면 미러링을 열고 기기를 선택하세요.", 9.0);
}
/// The network of this computer for phones and tablets, with the code their camera reads to join it.
fn direct() -> AppResult<Value> {
    let d = ol_platform_windows::direct::now()?;
    let svg = if d.on { crate::remote::qr(&d.code())? } else { String::new() };
    Ok(json!({ "on": d.on, "guests": d.guests, "name": d.name, "svg": svg }))
}
/// As it was when the app ended.
pub fn begin_direct(app: &AppHandle) {
    let a = app.state::<Arc<App>>().inner().clone();
    if a.demo {
        return;
    }
    std::thread::spawn(move || {
        // Where the radio does not want to, asking again and again would only disturb it.
        let mut wait = 10;
        loop {
            if prefs(&a).direct && !a.is_paused() && ol_platform_windows::direct::now().is_ok_and(|d| !d.on) {
                wait = match ol_platform_windows::direct::set(true) {
                    Ok(()) => 10,
                    Err(e) => {
                        if wait == 10 {
                            eprintln!("direct: {}", e.message);
                        }
                        (wait * 3).min(600)
                    }
                };
            }
            std::thread::sleep(std::time::Duration::from_secs(wait));
        }
    });
}
/// Asked once: finding the way moves the phone by itself for some seconds.
fn offer(app: &AppHandle) {
    let note = Note {
        about: About::Phone,
        title: "다음부터 저절로 연결할까요?".into(),
        text: "화면이 5초쯤 스스로 움직입니다.".into(),
        buttons: vec![("좋아요", "iphone.learn", json!({})), ("나중에", "iphone.later", json!({}))],
        hold: Some(20.0),
        page: "today",
        open: None,
    };
    alarm::say(app, note);
}
/// Brings the screen of the phone. While there is none, it says what is to be done at the phone, which alone can begin.
fn pair_prompt(app: &AppHandle, title: &str) {
    alarm::say(
        app,
        Note {
            about: About::Phone,
            title: title.into(),
            text: "케이블로 아이폰을 연결하세요.".into(),
            buttons: vec![("시작", "near.pair", json!({}))],
            hold: Some(20.0),
            page: "today",
            open: None,
        },
    );
}

fn open(app: &AppHandle) -> AppResult<()> {
    let a = app.state::<Arc<App>>().inner().clone();
    if app.state::<Phone>().state().window.is_some() {
        return crate::over::phone_show(app);
    }
    if a.is_paused() {
        say(app, About::Phone, "Chak이 일시 정지 상태입니다.", "일시 정지를 풀고 다시 열어 주세요.", 9.0);
        return Ok(());
    }
    let p = prefs(&a);
    let near = match screen_for(&p, !a.demo && mirror::near(), mirror::receiver_there()) {
        Screen::Direct => true,
        Screen::Receiver => false,
        Screen::Wait => {
            say(app, About::Phone, "아이폰을 기다리고 있습니다.", "아이폰 화면을 켜고 가까이 두세요.", 12.0);
            return Ok(());
        }
        Screen::Pair => {
            pair_prompt(app, "화면 수신기가 없고 아이폰 페어링을 확인할 수 없습니다.");
            return Ok(());
        }
    };
    if !prefs(&a).screen {
        let p = Prefs { screen: true, ..prefs(&a) };
        a.store().set_setting(PREFS, &json!(p).to_string())?;
        changed(app);
    }
    refresh_screen(app, &a);
    if near {
        say(app, About::Phone, "아이폰을 기다리고 있습니다.", "아이폰 화면을 켜고 가까이 두세요.", 6.0);
        mirror::open();
        return Ok(());
    }
    let Some(way) = prefs(&a).reach else {
        by_hand(app);
        return Ok(());
    };
    say(app, About::Phone, "아이폰", "아이폰 화면을 켜고 가까이 두세요.", 12.0);
    mirror::reach(&way);
    Ok(())
}
pub fn bring(app: &AppHandle) -> AppResult<()> {
    open(app)
}
fn drive_phone(app: &AppHandle) -> AppResult<()> {
    let a = app.state::<Arc<App>>();
    let goal = if a.demo { To::Paper } else { To::Phone(prefs(&a).device) };
    drive(app, goal, None)
}

/// Begins or ends as the person has chosen.
pub fn refresh(app: &AppHandle) {
    let a = app.state::<Arc<App>>().inner().clone();
    refresh_screen(app, &a);
    if prefs(&a).on && !a.is_paused() {
        let h = app.clone();
        let say = Arc::new(move |n| heard(&h, n));
        // A demo never comes near the person's own phone.
        if !a.demo {
            let device = prefs(&a).device;
            if device.is_none() && app.state::<Phone>().state().status.is_none() {
                heard(app, News::Status(Status::Missing));
            }
            iphone::watch(device, say);
        } else {
            #[cfg(feature = "selftest")]
            fake::play(say);
        }
    } else {
        ol_platform_windows::drive::stop();
        iphone::stop();
        let phone = app.state::<Phone>();
        let said = {
            let mut s = phone.state();
            let keep = State { window: s.window.take(), hands: s.hands, ..State::default() };
            std::mem::replace(&mut *s, keep).said
        };
        if said.is_some() {
            alarm::quiet(app);
        }
        changed(app);
    }
}

/// The number somebody sends to make sure who one is. Nothing where the words do not say that it is one.
fn code(n: &Notice) -> Option<String> {
    let all = format!("{} {}", n.title, n.text);
    let small = all.to_lowercase();
    if !["인증", "확인 코드", "확인코드", "일회용", "보안 코드", "verification", "passcode", "code", "otp"]
        .iter()
        .any(|w| small.contains(w))
    {
        return None;
    }
    let c: Vec<char> = all.chars().collect();
    let mut at = 0;
    while at < c.len() {
        let len = c[at..].iter().take_while(|x| x.is_ascii_digit()).count();
        if len == 0 {
            at += 1;
            continue;
        }
        // Not a part of a telephone number, a sum or a time.
        let joins = |x: Option<&char>| x.is_some_and(|x| ['-', '.', ',', ':', '/', '*'].contains(x));
        let alone = !(at > 1 && joins(c.get(at - 1)) && c[at - 2].is_ascii_digit())
            && !(joins(c.get(at + len)) && c.get(at + len + 1).is_some_and(char::is_ascii_digit));
        let unit = c.get(at + len).is_some_and(|x| ['원', '년', '월', '일', '시', '분', '초'].contains(x));
        if (4..=8).contains(&len) && alone && !unit {
            return Some(c[at..at + len].iter().collect());
        }
        at += len;
    }
    None
}

/// What the drop says of a notice, in one line.
fn words(n: &Notice, open: bool) -> (String, String) {
    let app = if n.name.is_empty() { "아이폰" } else { &n.name };
    if !open {
        return (app.to_owned(), if n.rings { "전화가 왔습니다." } else { "알림이 도착했습니다." }.to_owned());
    }
    let text = n.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.title.is_empty() || n.title == app {
        return (app.to_owned(), text);
    }
    (n.title.clone(), if text.is_empty() { app.to_owned() } else { format!("{app} · {text}") })
}

fn heard(app: &AppHandle, news: News) {
    let a = app.state::<Arc<App>>().inner().clone();
    let p = prefs(&a);
    if !p.on {
        return;
    }
    let phone = app.state::<Phone>();
    match news {
        News::Status(now) => {
            if now == Status::On && direct_screen() && !a.demo && !a.is_paused() && mirror::window().is_none() {
                std::thread::spawn(|| {
                    if let Ok(Some(keys)) = mirror::keys() {
                        if keys.paired() && mirror::window().is_none() {
                            ol_near::live::settle(&keys, &mirror::image(), 1);
                        }
                    }
                });
            }
            let mut s = phone.state();
            let lost = now == Status::Missing;
            if matches!(now, Status::On | Status::Refused) {
                s.disconnected = false;
            }
            if lost && !s.disconnected {
                s.disconnected = true;
                drop(s);
                alarm::say(
                    app,
                    Note {
                        about: About::Phone,
                        title: "아이폰 알림이 연결되어 있지 않습니다.".into(),
                        text: "아이폰에서 설정을 열고 Bluetooth를 선택하세요.".into(),
                        buttons: vec![("다시 연결", "permissions.open", json!({"id":"bluetooth"}))],
                        hold: Some(10.),
                        page: "today",
                        open: None,
                    },
                );
                s = phone.state();
            }
            s.status = Some(now);
            if now != Status::On {
                // The numbers of the notices are only good for one connection.
                s.notices.clear();
                s.battery = None;
                if s.said.take().is_some() {
                    drop(s);
                    alarm::quiet(app);
                }
            }
        }
        News::Battery(n) => phone.state().battery = Some(n),
        News::Device(name) => phone.state().name = name,
        News::Gone(uid) => {
            let ours = {
                let mut s = phone.state();
                s.notices.retain(|n| n.uid != uid);
                s.said.take_if(|u| *u == uid).is_some()
            };
            if ours {
                alarm::quiet(app);
            }
        }
        News::Notice(n) => {
            {
                let mut s = phone.state();
                let at = s.notices.iter().position(|o| o.uid == n.uid);
                match at {
                    Some(i) => s.notices[i] = (*n).clone(),
                    None => s.notices.insert(0, (*n).clone()),
                }
                s.notices.sort_by(|a, b| b.date.cmp(&a.date));
                s.notices.truncate(MOST);
            }
            let hushed = p.quiet.contains_key(&n.app) || a.platform.is_locked() || ol_platform_windows::dock::full();
            if !n.old && !n.silent && !hushed {
                phone.state().said = Some(n.uid);
                let act = |yes: bool| json!({ "uid": n.uid, "yes": yes });
                let mut buttons: Vec<(&'static str, &'static str, Value)> = Vec::new();
                if n.rings {
                    if n.yes.is_some() {
                        buttons.push(("받기", "iphone.act", act(true)));
                    }
                    if n.no.is_some() {
                        buttons.push(("거절", "iphone.act", act(false)));
                    }
                } else {
                    if code(&n).is_some() {
                        buttons.push(("복사", "iphone.copy", json!({ "uid": n.uid })));
                    }
                    if n.no.is_some() {
                        buttons.push(("지우기", "iphone.act", act(false)));
                    }
                }
                let (title, text) = words(&n, p.words);
                // A call stays until it is taken or over.
                let hold = (!n.rings || buttons.is_empty()).then_some(if code(&n).is_some() { 12.0 } else { 5.0 });
                let about = if n.rings { About::Call } else { About::Phone };
                alarm::say(app, Note { about, title, text, buttons, hold, page: "today", open: Some("iphone.open") });
            }
        }
    }
    changed(app);
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let a = handle.state::<Arc<App>>().inner().clone();
    let weak = Arc::downgrade(&a);
    a.bus.subscribe(move |event| {
        if event.kind == "update.progress" && direct_screen() {
            if let Some(a) = weak.upgrade() {
                release_screen(&a);
            }
        }
    });
    let phone = tauri::plugin::Builder::<tauri::Wry>::new("phone-screen")
        .on_event(move |_, event| {
            if matches!(event, tauri::RunEvent::ExitRequested { code: Some(_), .. }) && direct_screen() {
                release_screen(&a);
            }
        })
        .build();
    if handle.plugin(phone).is_err() {
        eprintln!("phone: could not register exit handler");
    }
    let h = handle.clone();
    r.register(read("iphone.get"), move |_, args| parse_args::<NoArgs>(args).map(|_| view(&h)));
    let h = handle.clone();
    r.register(write("iphone.set"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: Option<bool>,
            screen: Option<bool>,
            words: Option<bool>,
            actual: Option<bool>,
        }
        let Args { on, screen, words, actual } = parse_args(args)?;
        if actual == Some(true) {
            keep_size(&h, 1.0)?;
            crate::over::phone_turned(&h);
        }
        let a = h.state::<Arc<App>>().inner().clone();
        let was = prefs(&a);
        let now = Prefs {
            on: on.unwrap_or(was.on),
            screen: screen.unwrap_or(was.screen),
            words: words.unwrap_or(was.words),
            ..was.clone()
        };
        a.store().set_setting(PREFS, &json!(now).to_string())?;
        if now.on != was.on {
            refresh(&h);
        } else {
            refresh_screen(&h, &a);
        }
        changed(&h);
        Ok(view(&h))
    });
    let h = handle.clone();
    r.register(read("iphone.devices"), move |_, args| -> AppResult<Value> {
        parse_args::<NoArgs>(args)?;
        #[cfg(feature = "selftest")]
        if h.state::<Arc<App>>().demo {
            return Ok(
                json!([{ "id": "a", "name": "지민의 iPhone", "model": "iPhone14,7", "phone": true, "near": true },
                             { "id": "b", "name": "iPad", "model": "iPad13,4", "phone": false, "near": false }]),
            );
        }
        let _ = &h;
        Ok(json!(iphone::devices()))
    });
    let h = handle.clone();
    r.register(write("iphone.choose"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
        }
        let id = parse_args::<Args>(args)?.id;
        if id.len() > 200 {
            return Err(AppError::invalid("기기를 다시 고르세요."));
        }
        let a = h.state::<Arc<App>>().inner().clone();
        let model = iphone::devices().into_iter().find(|d| d.id == id).map(|d| d.model).unwrap_or_default();
        let mut p = prefs(&a);
        p.turn_to(&id, &model);
        a.store().set_setting(PREFS, &json!(p).to_string())?;
        // Begins anew with the other one.
        iphone::stop();
        {
            let phone = h.state::<Phone>();
            let mut s = phone.state();
            let keep = State { window: s.window.take(), hands: s.hands, ..State::default() };
            *s = keep;
        }
        refresh(&h);
        changed(&h);
        Ok(view(&h))
    });
    // An app whose notices only go into the list.
    let h = handle.clone();
    r.register(write("iphone.hush"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            app: String,
            name: String,
            quiet: bool,
        }
        let Args { app, name, quiet } = parse_args(args)?;
        let a = h.state::<Arc<App>>().inner().clone();
        let mut p = prefs(&a);
        if quiet && app.len() <= 200 && name.chars().count() <= 100 && p.quiet.len() < 200 {
            p.quiet.insert(app, name);
        } else {
            p.quiet.remove(&app);
        }
        a.store().set_setting(PREFS, &json!(p).to_string())?;
        changed(&h);
        Ok(view(&h))
    });
    let h = handle.clone();
    r.register(write("iphone.disconnect"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if let Some(id) = mirror::id() {
            h.state::<Arc<App>>().platform.close_window(&id)?;
        }
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_HOTKEY, ..write("iphone.open") }, move |_, args| {
        parse_args::<NoArgs>(args)?;
        open(&h).map(|()| Value::Null)
    });
    r.register(read("iphone.direct"), move |_, args| -> AppResult<Value> {
        parse_args::<NoArgs>(args)?;
        direct()
    });
    let h = handle.clone();
    r.register(write("iphone.set_direct"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        let on = parse_args::<Args>(args)?.on;
        if !h.state::<Arc<App>>().demo {
            ol_platform_windows::direct::set(on)?;
        }
        keep(&h, |p| p.direct = on);
        direct()
    });
    let h = handle.clone();
    r.register(write("iphone.learn"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        keep(&h, |p| p.asked = true);
        say(&h, About::Phone, "아이폰을 만지지 마세요.", "화면 미러링 단추를 찾고 있습니다.", 7.0);
        mirror::learn();
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(write("iphone.later"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        keep(&h, |p| p.asked = true);
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(write("iphone.drive"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        if parse_args::<Args>(args)?.on {
            drive_phone(&h)?;
        } else {
            ol_platform_windows::drive::stop();
        }
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(write("iphone.copy"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            uid: u32,
        }
        let uid = parse_args::<Args>(args)?.uid;
        let found = h.state::<Phone>().state().notices.iter().find(|n| n.uid == uid).and_then(code);
        let found = found.ok_or_else(|| AppError::new(ErrorCode::NotFound, "복사할 인증번호가 없습니다."))?;
        crate::system_commands::copy(found)?;
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(write("iphone.act"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            uid: u32,
            yes: bool,
        }
        let Args { uid, yes } = parse_args(args)?;
        #[cfg(feature = "selftest")]
        if h.state::<Arc<App>>().demo {
            heard(&h, News::Gone(uid));
            return Ok(Value::Null);
        }
        let _ = &h;
        iphone::act(uid, yes)?;
        Ok(Value::Null)
    });
}

// ---- the mouse and the keyboard at the phone

/// Gives them to the phone, or to the computer of that name.
pub fn drive(app: &AppHandle, goal: To, computer: Option<&str>) -> AppResult<()> {
    let a = app.state::<Arc<App>>().inner().clone();
    if a.is_paused() {
        return Err(AppError::new(ErrorCode::Conflict, "모든 기능이 일시 정지되어 있습니다."));
    }
    let scale = crate::slide::display_in_use(app).map_or(1.0, |d| d.scale.max(1.0));
    let caps = a.store().setting("caps_hangul")?.as_deref() == Some("1");
    let (h, computer) = (app.clone(), computer.map(ToOwned::to_owned));
    let who = computer.as_ref().map_or("아이폰".to_owned(), |n| format!("“{n}”"));
    let near = if computer.is_some() {
        "상대 기기에서 조작을 끝냈거나 연결이 끊겼습니다."
    } else {
        "아이폰에서 Bluetooth를 켜고 이 PC 가까이에 두세요."
    };
    if computer.is_none() {
        say(app, About::Phone, "아이폰에 연결하고 있습니다.", "잠시만 기다려 주세요.", 12.0);
    }
    let back = "Ctrl+Alt+마침표(숫자판 점 포함)를 누르면 이 PC로 돌아옵니다.";
    let told = Arc::new(move |t: Told| {
        let (title, text, hold) = match t {
            Told::Began => (format!("{who} 기기를 조작하고 있습니다."), back, 5.0),
            Told::Ended => ("이 PC로 돌아왔습니다.".into(), "이 PC에서 마우스와 키보드를 사용할 수 있습니다.", 2.0),
            Told::Lost => ("연결이 끊겼습니다.".into(), "이 PC에서 마우스와 키보드를 사용할 수 있습니다.", 4.0),
            Told::Refused => (format!("{who} 기기를 조작할 수 없습니다."), near, 5.0),
        };
        say(&h, if matches!(t, Told::Began | Told::Ended) { About::Phone } else { About::Trouble }, &title, text, hold);
        h.state::<Arc<App>>().bus.publish("iphone.drive", None, json!({ "on": t == Told::Began }));
    });
    ol_platform_windows::drive::start(goal, 1.0 / scale, caps, told)
}
fn say(app: &AppHandle, about: About, title: &str, text: &str, hold: f64) {
    let (title, text) = (title.to_owned(), text.to_owned());
    alarm::say(app, Note { about, title, text, buttons: Vec::new(), hold: Some(hold), page: "today", open: None });
}

/// A phone that exists only here, for tests.
#[cfg(feature = "selftest")]
mod fake {
    use super::*;
    use std::time::Duration;

    pub fn play(say: Arc<dyn Fn(News) + Send + Sync>) {
        let n = |uid: u32, name: &str, title: &str, text: &str| Notice {
            uid,
            app: format!("com.example.{uid}"),
            name: name.into(),
            title: title.into(),
            text: text.into(),
            date: format!("20261228T2315{uid:02}"),
            rings: false,
            silent: false,
            old: false,
            yes: None,
            no: Some("지우기".into()),
        };
        std::thread::spawn(move || {
            say(News::Device("지민의 iPhone".into()));
            say(News::Status(Status::On));
            say(News::Battery(78));
            say(News::Notice(Box::new(Notice {
                old: true, ..n(1, "메일", "주간 소식", "이번 주에 새로 나온 것들")
            })));
            std::thread::sleep(Duration::from_secs(4));
            say(News::Notice(Box::new(n(2, "메시지", "지민", "내일 세 시에 도서관 앞에서 봐요"))));
            std::thread::sleep(Duration::from_secs(1));
            say(News::Notice(Box::new(Notice {
                silent: true,
                ..n(4, "메시지", "가상은행", "[가상은행] 인증번호 482913 을 입력하세요.")
            })));
            std::thread::sleep(Duration::from_secs(9));
            let call = Notice {
                rings: true,
                yes: Some("응답".into()),
                no: Some("거절".into()),
                ..n(3, "전화", "지민", "수신 전화")
            };
            say(News::Notice(Box::new(call)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes_follow_phone_and_monitor() {
        let mut p: Prefs = serde_json::from_str(r#"{"size":1.3}"#).unwrap();
        p.migrate("primary");
        p.migrate("other");
        assert_eq!(p.size_for("other"), 1.0);
        assert_eq!(p.size_for("primary"), 1.3);
        p.turn_to("a", "iPhone");
        p.turn_to("b", "iPad");
        assert_eq!(p.size_for("primary"), 1.0);
        p.turn_to("a", "iPhone");
        assert_eq!(p.size_for("primary"), 1.3);
    }

    #[test]
    fn only_a_number_that_is_a_code_is_offered() {
        let n = |text: &str| Notice {
            uid: 1,
            app: "a".into(),
            name: String::new(),
            title: String::new(),
            text: text.into(),
            date: String::new(),
            rings: false,
            silent: false,
            old: false,
            yes: None,
            no: None,
        };
        for (text, want) in [
            ("[은행] 인증번호 482913 을 입력하세요.", Some("482913")),
            ("인증번호[0072] 유효시간 3분", Some("0072")),
            ("Your verification code is 55021.", Some("55021")),
            ("인증 문의 02-1234-5678, 번호 991204", Some("991204")),
            ("12000원이 결제되었습니다.", None),
            ("인증이 끝났습니다. 2026년 12월 29일 1,200,000원", None),
            ("내일 1530에 봐", None),
        ] {
            assert_eq!(code(&n(text)).as_deref(), want, "{text}");
        }
    }
    #[test]
    fn a_drop_says_who_and_what_or_only_the_app() {
        let n = Notice {
            uid: 1,
            app: "a".into(),
            name: "메시지".into(),
            title: "지민".into(),
            text: "안녕\n내일 봐".into(),
            date: String::new(),
            rings: false,
            silent: false,
            old: false,
            yes: None,
            no: None,
        };
        assert_eq!(words(&n, true), ("지민".into(), "메시지 · 안녕 내일 봐".into()));
        assert_eq!(words(&n, false), ("메시지".into(), "알림이 도착했습니다.".into()));
        assert_eq!(words(&Notice { title: "메시지".into(), ..n }, true), ("메시지".into(), "안녕 내일 봐".into()));
    }
}

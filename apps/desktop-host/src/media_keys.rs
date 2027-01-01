//! The volume and brightness keys do what they say, and what they did is shown by this app instead of the system. On as
//! long as the app runs, unless the user turns it off.

use crate::app::App;
use crate::native::hud;
use crate::native::keys_media::{self, Key, Press};
use crate::native::{brightness, on_main};
use crate::slide::{self, Slide};
use ol_core::platform::Audio;
use ol_core::window::{Display, Edge};
use ol_core::{AppError, AppResult, ErrorCode, ModuleId};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Manager};

/// A key press moves this much, as the system's own keys do; with Shift and Option a quarter of it.
const STEP: f64 = 1.0 / 16.0;

/// The next level, on the marks of the scale, and whether the key can do no more.
fn next(level: f64, up: bool, fine: bool, lowest: f64) -> (f64, bool) {
    let step = if fine { STEP / 4.0 } else { STEP };
    // From between two marks to the next mark, not past it.
    let mark = level / step;
    let to = if up { (mark + 0.25).floor() + 1.0 } else { (mark - 0.25).ceil() - 1.0 } * step;
    let to = to.clamp(if up { lowest } else { lowest.min(level) }, 1.0);
    (to, (to - level).abs() < 1e-6)
}

static LOUD: AtomicBool = AtomicBool::new(cfg!(windows));
static SILENT: AtomicBool = AtomicBool::new(cfg!(windows));
static BRIGHT: AtomicBool = AtomicBool::new(false);
static WORK: Mutex<Option<Sender<Press>>> = Mutex::new(None);

/// What can be served now: an output with a level, one that can be silenced, a display that can be told its brightness.
fn look(state: &App) {
    // One that does not answer right now, as after the start or after a sleep, is asked when a key is pressed.
    if let Ok(a) = state.platform.audio() {
        LOUD.store(a.level.is_some(), Ordering::Relaxed);
        SILENT.store(a.muted.is_some(), Ordering::Relaxed);
        #[cfg(windows)]
        heard(&a);
    }
    // Windows tells nobody of those keys, and asking a display takes it a while.
    let light = if cfg!(windows) { Vec::new() } else { state.platform.brightness().unwrap_or_default() };
    BRIGHT.store(light.iter().any(|b| b.level.is_some() && brightness::is_direct(&b.display_id)), Ordering::Relaxed);
}

fn screen(all: Vec<Display>, id: &str) -> Option<Display> {
    all.into_iter().find(|d| d.id == id)
}

/// The sound comes out at the right side of the screen, the light at the left, wherever the panel is.
fn show(app: &AppHandle, id: Option<&str>, edge: Edge, level: f64, end: bool) {
    let display = match id {
        Some(id) => app.state::<Arc<App>>().platform.list_displays().ok().and_then(|all| screen(all, id)),
        None => slide::display_in_use(app).ok(),
    };
    let Some(d) = display else { return };
    let reduce = slide::reduce_motion(app);
    let _ = on_main(move |m| hud::show(m, d.frame, edge, level, end, reduce));
}

/// Something was switched that is seen nowhere else.
pub fn sign(app: &AppHandle, icon: &'static str, number: Option<u32>) {
    let Ok(d) = slide::display_in_use(app) else { return };
    let reduce = slide::reduce_motion(app);
    let _ = on_main(move |m| hud::sign(m, d.frame, icon, number, reduce));
}
/// The same as the key, asked for by something else.
pub fn press_once(app: &AppHandle, key: Key) -> AppResult<()> {
    press(app, Press { key, fine: false }, &mut None)
}

/// A finger along a side of the trackpad: up to there since it began, in tenths of a millimetre, or it has left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Along {
    To { right: bool, up: i32 },
    End,
}
/// So many millimetres are the whole way from nothing to full.
const WHOLE: f64 = 60.0;
/// A level that goes with the finger. At its ends it waits there, and turns around as soon as the finger does.
#[derive(Debug, PartialEq)]
struct Follow {
    level: f64,
    lowest: f64,
    at: i32,
}
impl Follow {
    fn go(&mut self, up: i32) -> f64 {
        let way = f64::from(up - std::mem::replace(&mut self.at, up)) / 10.0 / WHOLE;
        self.level = (self.level + way).clamp(self.lowest, 1.0);
        self.level
    }
}
/// What a finger moves, from its beginning to its end.
struct Moved {
    right: bool,
    display: Display,
    follow: Follow,
}
impl Moved {
    fn begin(app: &AppHandle, right: bool, at: i32) -> AppResult<Self> {
        let state = app.state::<Arc<App>>();
        if state.platform.is_locked() {
            return Err(AppError::new(ErrorCode::Conflict, "화면이 잠겨 있습니다."));
        }
        let here = slide::display_in_use(app)?;
        if right {
            let now = state.platform.audio()?;
            let level =
                now.level.ok_or_else(|| AppError::unsupported("이 출력 장치는 앱에서 음량을 조절할 수 없습니다."))?;
            return Ok(Self { right, display: here, follow: Follow { level, lowest: 0.0, at } });
        }
        let all = state.platform.brightness()?;
        let can = |b: &&ol_core::platform::Brightness| b.level.is_some() && brightness::is_direct(&b.display_id);
        let b = all.iter().filter(can).find(|b| b.display_id == here.id).or_else(|| all.iter().find(can));
        let b = b.ok_or_else(|| AppError::unsupported("화면 밝기를 조절할 수 없습니다."))?;
        let level = b.level.unwrap_or(0.5);
        let display = screen(state.platform.list_displays()?, &b.display_id).unwrap_or(here);
        let lowest = app.state::<Slide>().prefs().darkest.min(level);
        Ok(Self { right, display, follow: Follow { level, lowest, at } })
    }
    fn go(&mut self, app: &AppHandle, up: i32) -> AppResult<()> {
        let was = self.follow.level;
        let to = self.follow.go(up);
        let edge = if self.right { Edge::Right } else { Edge::Left };
        // First what is seen, then what is done.
        let (frame, reduce) = (self.display.frame, slide::reduce_motion(app));
        on_main(move |m| hud::show(m, frame, edge, to, false, reduce))?;
        if to != was && self.right {
            let platform = &app.state::<Arc<App>>().platform;
            if platform.set_volume(to)?.muted == Some(true) && to > was {
                platform.set_muted(false)?;
            }
        } else if to != was {
            brightness::set_direct(&self.display.id, to)?;
            #[cfg(windows)]
            crate::dark::level(app, &self.display.id, to);
        }
        Ok(())
    }
    fn end(self, app: &AppHandle) {
        let state = app.state::<Arc<App>>();
        let news = if self.right {
            json!({ "audio": state.platform.audio().ok() })
        } else {
            json!({ "displayId": self.display.id, "level": self.follow.level })
        };
        state.bus.publish("control.changed", None, news);
    }
}
/// Follows fingers along the sides, until nobody holds the sender any more. Whatever came while a step was being made is
/// one step.
pub fn along(app: &AppHandle) -> Sender<Along> {
    let (send, hear) = channel::<Along>();
    let app = app.clone();
    std::thread::spawn(move || {
        let mut moved: Option<AppResult<Moved>> = None;
        while let Ok(first) = hear.recv() {
            let mut last = None;
            let go = |moved: &mut Option<AppResult<Moved>>, last: Option<(bool, i32)>| {
                let Some((right, up)) = last else { return };
                let m = moved.get_or_insert_with(|| {
                    let begun = Moved::begin(&app, right, 0);
                    if let Err(e) = &begun {
                        eprintln!("side failed: {}: {}", e.code.as_str(), e.message);
                    }
                    begun
                });
                if let Ok(Err(e)) = m.as_mut().map(|m| m.go(&app, up)) {
                    *m = Err(e);
                }
            };
            for a in std::iter::once(first).chain(hear.try_iter()) {
                match a {
                    Along::To { right, up } => last = Some((right, up)),
                    Along::End => {
                        go(&mut moved, last.take());
                        if let Some(Ok(m)) = moved.take() {
                            m.end(&app);
                        }
                    }
                }
            }
            go(&mut moved, last);
        }
    });
    send
}

// An output may round several fine steps back to the same level.
fn volume(
    pending: &mut Option<(Audio, f64)>,
    now: &Audio,
    up: bool,
    fine: bool,
    mut set: impl FnMut(f64) -> AppResult<Audio>,
) -> AppResult<(Audio, f64, bool)> {
    let level = now.level.unwrap_or(0.0);
    let from = pending.take().filter(|(a, to)| a == now && (*to > level) == up).map_or(level, |(_, to)| to);
    let (mut to, end) = next(from, up, fine, 0.0);
    loop {
        let after = set(to)?;
        if after.level != Some(level) || end || to == 0.0 || to == 1.0 {
            return Ok((after, to, end));
        }
        // For coarser outputs carry the rest to the next press.
        if (to - from).abs() >= STEP {
            *pending = Some((after.clone(), to));
            return Ok((after, to, false));
        }
        to = next(to, up, fine, 0.0).0;
    }
}

/// What is seen follows the key at once; the sound follows behind, for all keys that came meanwhile together. After a while
/// without sound its device takes a fifth of a second to answer. Says no where it is not known how loud it is.
#[cfg(windows)]
fn louder(app: &AppHandle, p: Press) -> bool {
    static STEPS: Mutex<Option<Sender<Press>>> = Mutex::new(None);
    let up = p.key == Key::VolumeUp;
    let (to, end) = {
        let mut sound = SOUND.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((level, false)) = *sound else { return false };
        let (to, end) = next(f64::from(level) / 100.0, up, p.fine, 0.0);
        *sound = Some(((to * 100.0).round() as i32, false));
        (to, end)
    };
    show(app, None, Edge::Right, to, end);
    let mut steps = STEPS.lock().unwrap_or_else(PoisonError::into_inner);
    let send = steps.get_or_insert_with(|| {
        let (send, all) = channel::<Press>();
        let h = app.clone();
        std::thread::spawn(move || {
            while let Ok(first) = all.recv() {
                let state = h.state::<Arc<App>>().inner().clone();
                let go = || -> AppResult<()> {
                    let now = state.platform.audio()?;
                    let begun = now.level.ok_or_else(|| AppError::unsupported("음량을 조절할 수 없습니다."))?;
                    let step = |level, p: Press| next(level, p.key == Key::VolumeUp, p.fine, 0.0).0;
                    let mut to = step(begun, first);
                    for p in all.try_iter() {
                        to = step(to, p);
                    }
                    let after = state.platform.set_volume(to)?;
                    // Somebody else had changed it since: then what is seen was wrong.
                    let is = (after.level.unwrap_or(to), after.muted == Some(true));
                    let known = *SOUND.lock().unwrap_or_else(PoisonError::into_inner);
                    if known.is_some_and(|k| (f64::from(k.0) / 100.0 - is.0).abs() > 0.02) {
                        let mut late = all.try_iter().peekable();
                        if late.peek().is_none() {
                            heard(&after);
                            show(&h, None, Edge::Right, if is.1 { 0.0 } else { is.0 }, false);
                        } else {
                            let to = late.fold(is.0, step);
                            heard(&state.platform.set_volume(to)?);
                            show(&h, None, Edge::Right, to, false);
                        }
                    }
                    state.bus.publish("control.changed", None, json!({ "audio": after }));
                    Ok(())
                };
                if let Err(e) = go() {
                    // The next key asks before it shows anything.
                    *SOUND.lock().unwrap_or_else(PoisonError::into_inner) = None;
                    eprintln!("sound failed: {}: {}", e.code.as_str(), e.message);
                    keys_media::pass_on(first.key);
                }
            }
        });
        send
    });
    send.send(p).is_ok()
}

/// The same for the light, which glides after its bar. Says no where it cannot be led on the short way.
#[cfg(windows)]
fn lighter(app: &AppHandle, p: Press) -> bool {
    // Where the last key wanted it: the light may still be on its way.
    static WANTED: Mutex<Option<(f64, std::time::Instant)>> = Mutex::new(None);
    let (Some(id), Some(now)) = (brightness::inner(), crate::native::panel::level()) else { return false };
    let mut wanted = WANTED.lock().unwrap_or_else(PoisonError::into_inner);
    let from = wanted.filter(|w| w.1.elapsed().as_millis() < 400).map_or(f64::from(now) / 100.0, |w| w.0);
    let (to, end) = next(from, p.key == Key::BrightnessUp, p.fine, app.state::<Slide>().prefs().darkest);
    *wanted = Some((to, std::time::Instant::now()));
    brightness::aim((to * 100.0).round() as u32);
    show(app, Some(&id), Edge::Left, to, end);
    crate::dark::level(app, &id, to);
    true
}

fn press(app: &AppHandle, p: Press, pending: &mut Option<(Audio, f64)>) -> AppResult<()> {
    let state = app.state::<Arc<App>>().inner().clone();
    match p.key {
        #[cfg(windows)]
        Key::VolumeUp | Key::VolumeDown if louder(app, p) => {}
        Key::VolumeUp | Key::VolumeDown => {
            let up = p.key == Key::VolumeUp;
            let now = state.platform.audio()?;

            // Louder means audible again; softer leaves the silence alone.
            if up && now.muted == Some(true) {
                state.platform.set_muted(false)?;
            }
            let (after, to, end) = volume(pending, &now, up, p.fine, |to| state.platform.set_volume(to))?;
            #[cfg(windows)]
            heard(&after);
            // Without sound the bar is empty.
            show(app, None, Edge::Right, if after.muted == Some(true) { 0.0 } else { after.level.unwrap_or(to) }, end);
            state.bus.publish("control.changed", None, json!({ "audio": after }));
        }
        Key::Mute => {
            let now = state.platform.audio()?;
            let after = state.platform.set_muted(now.muted != Some(true))?;
            show(
                app,
                None,
                Edge::Right,
                if after.muted == Some(true) { 0.0 } else { after.level.unwrap_or(0.0) },
                false,
            );
            state.bus.publish("control.changed", None, json!({ "audio": after }));
        }
        #[cfg(windows)]
        Key::BrightnessUp | Key::BrightnessDown if lighter(app, p) => {}
        Key::BrightnessUp | Key::BrightnessDown => {
            let here = slide::display_in_use(app).map(|d| d.id).unwrap_or_default();
            let all = state.platform.brightness()?;
            let can = |b: &&ol_core::platform::Brightness| b.level.is_some() && brightness::is_direct(&b.display_id);
            // The display in front of the user, or the one that can be dimmed.
            let Some(b) = all.iter().filter(can).find(|b| b.display_id == here).or_else(|| all.iter().find(can)) else {
                return brightness::system_key(p.key == Key::BrightnessUp, p.fine);
            };
            let lowest = app.state::<Slide>().prefs().darkest;
            let (to, end) = next(b.level.unwrap_or(0.5), p.key == Key::BrightnessUp, p.fine, lowest);
            // Even writing the same level would raise it to the system minimum.
            let after = if end { to } else { brightness::set_direct(&b.display_id, to)? };
            show(app, Some(&b.display_id), Edge::Left, after, end);
            state.bus.publish("control.changed", None, json!({ "displayId": b.display_id, "level": after }));
        }
    }
    Ok(())
}

/// The sound as this app last knew it, in hundredths and whether it is off.
#[cfg(windows)]
static SOUND: Mutex<Option<(i32, bool)>> = Mutex::new(None);
#[cfg(windows)]
fn heard(a: &Audio) -> bool {
    let now = ((a.level.unwrap_or(0.0) * 100.0).round() as i32, a.muted == Some(true));
    SOUND.lock().unwrap_or_else(PoisonError::into_inner).replace(now).is_some_and(|b| b != now)
}
/// Windows has shown a sign that nobody here knows of. A headset may have changed the sound; a key for the brightness may
/// have been at its end. Of anything else this app has no sign.
#[cfg(windows)]
fn explain(app: &AppHandle) -> bool {
    let state = app.state::<Arc<App>>();
    if let Ok(a) = state.platform.audio() {
        if heard(&a) {
            show(app, None, Edge::Right, if a.muted == Some(true) { 0.0 } else { a.level.unwrap_or(0.0) }, false);
            state.bus.publish("control.changed", None, json!({ "audio": a }));
            return true;
        }
    }
    let Some(level) = crate::native::panel::level().filter(|l| !(1..=99).contains(l)) else { return false };
    let id = state.platform.brightness().ok().and_then(|l| {
        l.into_iter()
            .find(|b| b.level.is_some_and(|v| (v * 100.0 - f64::from(level)).abs() < 1.0))
            .map(|b| b.display_id)
    });
    show(app, id.as_deref(), Edge::Left, f64::from(level) / 100.0, true);
    true
}
/// Shows what the keys for the brightness did. Windows keeps those keys to itself, and only tells the outcome.
#[cfg(windows)]
fn follow_light(app: &AppHandle, wanted: bool) {
    static WATCH: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
    let mut watch = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    if watch.is_some() == wanted {
        return;
    }
    if let Some(on) = watch.take() {
        on.store(false, Ordering::SeqCst);
    }
    // Its own sign goes away for ours.
    let h = app.clone();
    crate::native::flyout::watch(wanted, wanted.then(|| Box::new(move || explain(&h)) as Box<_>));
    if wanted {
        let h = app.clone();
        *watch = Some(brightness::watch(move |id, level, key| {
            // The slider of Windows shows itself what it does.
            if let Some(end) = key {
                crate::native::flyout::light();
                show(&h, Some(id), Edge::Left, level, end);
            }
            crate::dark::level(&h, id, level);
            // The pages hear of it later; the light does not wait for them.
            let (h, id) = (h.clone(), id.to_owned());
            std::thread::spawn(move || {
                let state = h.state::<Arc<App>>();
                state.bus.publish("control.changed", None, json!({ "displayId": id, "level": level }));
            });
        }));
    }
}

/// Takes the keys as long as the module is on, the app is not paused and the user wants it.
pub fn refresh(app: &AppHandle) -> AppResult<()> {
    static ON: Mutex<bool> = Mutex::new(false);
    let state = app.state::<Arc<App>>().inner().clone();
    #[cfg(feature = "selftest")]
    if crate::selftest::hands_off() && !std::env::args().any(|a| a == "--keys-test") {
        return Ok(());
    }
    let wanted = app.state::<Slide>().prefs().key_display && state.is_enabled(ModuleId::System) && !state.is_paused();
    #[cfg(windows)]
    follow_light(app, wanted);
    let mut on = ON.lock().unwrap_or_else(PoisonError::into_inner);
    if wanted == *on && (!wanted || keys_media::is_running()) {
        return Ok(());
    }
    if !wanted {
        *on = false;
        keys_media::stop();
        *WORK.lock().unwrap_or_else(PoisonError::into_inner) = None;
        return Ok(());
    }
    look(&state);
    // One after the other on a thread of their own: the tap has to answer at once.
    let (send, presses) = channel::<Press>();
    let h = app.clone();
    let mut pending = None;
    std::thread::spawn(move || {
        #[cfg(windows)]
        crate::native::level::urgent();
        loop {
            use std::sync::mpsc::RecvTimeoutError;
            let p = match presses.recv_timeout(std::time::Duration::from_secs(30)) {
                Ok(p) => p,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    pending = None;
                    look(&h.state::<Arc<App>>());
                    continue;
                }
            };
            if let Err(e) = press(&h, p, &mut pending) {
                if matches!(p.key, Key::BrightnessUp | Key::BrightnessDown) {
                    let _ = brightness::system_key(p.key == Key::BrightnessUp, p.fine);
                } else {
                    #[cfg(windows)]
                    keys_media::pass_on(p.key);
                }
                eprintln!("key failed: {}: {}", e.code.as_str(), e.message);
            }
            // On Windows whoever changes the sound tells it by itself.
            if !cfg!(windows) || matches!(p.key, Key::Mute) {
                look(&h.state::<Arc<App>>());
            }
        }
    });
    *WORK.lock().unwrap_or_else(PoisonError::into_inner) = Some(send);
    keys_media::watch(
        Arc::new(|key| match key {
            #[cfg(windows)]
            Key::BrightnessUp | Key::BrightnessDown => brightness::inner().is_some(),
            #[cfg(not(windows))]
            Key::BrightnessUp | Key::BrightnessDown => BRIGHT.load(Ordering::Relaxed),
            Key::VolumeUp | Key::VolumeDown => LOUD.load(Ordering::Relaxed),
            Key::Mute => SILENT.load(Ordering::Relaxed),
        }),
        Arc::new(|p| {
            if let Some(w) = WORK.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
                let _ = w.send(p);
            }
        }),
    )?;
    *on = true;
    Ok(())
}
/// Another output may be able to do more or less than the last one, so it is looked at again when one takes over.
pub fn listen(app: &AppHandle) {
    let h = app.clone();
    brightness::on_failure(move |id| {
        let state = h.state::<Arc<App>>();
        look(&state);
        let level = brightness::actual(&id);
        if let Some(v) = level {
            show(&h, Some(&id), Edge::Left, v, false);
        }
        state.bus.publish("control.changed", None, json!({"displayId":id,"level":level}));
    });
    let h = app.clone();
    app.state::<Arc<App>>().bus.subscribe(move |e| {
        if e.kind == "control.changed" {
            let h = h.clone();
            std::thread::spawn(move || look(&h.state::<Arc<App>>()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_level_goes_with_the_finger_and_turns_with_it_at_the_ends() {
        let mut f = Follow { level: 0.5, lowest: 0.05, at: 0 };
        // Three millimetres are a twentieth, however many reports they come in.
        let mut last = 0.5;
        for up in 1..=30 {
            let now = f.go(up);
            assert!(now > last && now - last < 0.002);
            last = now;
        }
        assert!((last - 0.55).abs() < 1e-9);
        assert_eq!(f.go(900), 1.0);
        assert!((f.go(870) - 0.95).abs() < 1e-9);
        assert_eq!(f.go(-900), 0.05);
    }
    #[test]
    fn light_follows_the_changed_screen() {
        let frame = ol_core::window::Rect::new(0., 0., 800., 600.);
        let display =
            |id: &str| Display { id: id.into(), name: id.into(), frame, work_area: frame, scale: 1., primary: false };
        assert_eq!(screen(vec![display("pointer"), display("light")], "light").unwrap().id, "light");
        assert!(screen(vec![display("pointer")], "gone").is_none());
    }
    #[test]
    fn rounded_outputs_keep_moving() {
        for steps in [3., 16., 100., 127., 255.] {
            for up in [true, false] {
                for fine in [true, false] {
                    let mut level = if up { 0. } else { 1. };
                    let mut pending = None;
                    for _ in 0..128 {
                        let now = Audio { device: String::new(), level: Some(level), muted: None };
                        let (v, _, end) = volume(&mut pending, &now, up, fine, |to| {
                            let v = (to * steps).round() / steps;
                            Ok(Audio { device: String::new(), level: Some(v), muted: None })
                        })
                        .unwrap();
                        let v = v.level.unwrap();
                        if end {
                            break;
                        }
                        assert!(if up { v >= level } else { v <= level });
                        if steps >= 16. {
                            assert_ne!(v, level);
                        }
                        level = v;
                    }
                    assert_eq!(level, if up { 1. } else { 0. });
                }
            }
        }
    }
    #[test]
    fn a_press_goes_to_the_next_mark() {
        assert_eq!(next(0.02, false, false, 0.05), (0.02, true));
        assert_eq!(next(0.5 - STEP / 4., true, false, 0.).0, 0.5625);
        assert_eq!(next(0.5 + STEP / 4., false, false, 0.).0, 0.4375);
    }
    #[test]
    fn regular_and_fine_steps() {
        assert_eq!(next(0.5, true, false, 0.0), (0.5625, false));
        assert_eq!(next(0.5, false, false, 0.0), (0.4375, false));
        // From between two marks only to the next one.
        assert_eq!(next(0.52, true, false, 0.0).0, 0.5625);
        assert_eq!(next(0.52, false, false, 0.0).0, 0.5);
        assert_eq!(next(0.5, true, true, 0.0).0, 0.515625);
        // Nothing more at the ends.
        assert_eq!(next(1.0, true, false, 0.0), (1.0, true));
        assert_eq!(next(0.0, false, false, 0.0), (0.0, true));
        assert_eq!(next(0.06, false, false, 0.05), (0.05, false));
        assert_eq!(next(0.05, false, false, 0.05), (0.05, true));
    }
}

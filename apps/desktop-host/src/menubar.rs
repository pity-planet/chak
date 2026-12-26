//! The menu bar with a ground and a colour of the person's choosing, and a folder for icons. Everything is off at first,
//! and nothing of it outlives this app: see the adapter.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, AppError, AppResult, CapabilityState, CommandSpec, ModuleId, Router};
use ol_platform_macos::menubar::{self as native, Fill, Folding, Look, Opens};
use ol_platform_macos::on_main;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const KEY: &str = "menubar";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Color,
    Gradient,
    Blur,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Place {
    Sheet,
    Bar,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct Prefs {
    /// A ground of its own.
    ground: bool,
    kind: Kind,
    /// 0 shows only the fill, 1 only the wallpaper.
    clear: f64,
    /// `#rrggbb`
    color: String,
    /// The right end of a gradient.
    end: String,
    /// Words and icons in one colour.
    tint: bool,
    ink: String,
    folder: bool,
    opens: Place,
    /// Until the icons are put away again.
    seconds: f64,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            ground: false,
            kind: Kind::Blur,
            clear: 1.0,
            color: "#14161c".into(),
            end: "#3a2a5c".into(),
            tint: false,
            ink: "#ffb14a".into(),
            folder: false,
            opens: Place::Sheet,
            seconds: 5.0,
        }
    }
}

fn rgb(s: &str) -> AppResult<[u8; 3]> {
    let bad = || AppError::invalid("색은 #rrggbb 형식이어야 합니다.");
    let hex =
        s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(bad)?;
    let n = u32::from_str_radix(hex, 16).map_err(|_| bad())?;
    Ok([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

impl Prefs {
    /// What the bar shall look like. Fails on values nobody could have chosen on the page.
    fn look(&self) -> AppResult<Look> {
        let (color, end, ink) = (rgb(&self.color)?, rgb(&self.end)?, rgb(&self.ink)?);
        if !(0.0..=1.0).contains(&self.clear) || !(2.0..=60.0).contains(&self.seconds) {
            return Err(AppError::invalid("값이 범위를 벗어났습니다."));
        }
        let fill = match self.kind {
            Kind::Color => Fill::Color(color),
            Kind::Gradient => Fill::Gradient(color, end),
            Kind::Blur => Fill::Blur,
        };
        Ok(Look { fill: self.ground.then_some((fill, 1.0 - self.clear)), ink: self.tint.then_some(ink) })
    }
}

#[derive(Default)]
pub struct Menubar {
    /// One change at a time.
    changing: Mutex<()>,
    /// Raised by everything that may have changed the bar, so that only the last of several is answered.
    turn: AtomicU64,
}

fn load(app: &App) -> Prefs {
    app.store().setting(KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
/// The look and the icons need to be seen; without that right there is only the folder that opens in the bar.
fn may_look(app: &App) -> bool {
    app.platform.capabilities().iter().any(|c| c.id == "screen_recording" && c.state == CapabilityState::Available)
}
/// What of the wish counts right now.
fn active(p: Prefs, on: bool, looks: bool) -> Prefs {
    let see = on && looks;
    Prefs {
        ground: p.ground && see,
        tint: p.tint && see,
        folder: p.folder && on,
        opens: if see { p.opens } else { Place::Bar },
        ..p
    }
}
fn now(app: &App) -> Prefs {
    active(load(app), app.is_enabled(ModuleId::Window) && !app.is_paused(), may_look(app))
}

/// Brings the bar in line with the settings, the module switch and pause.
pub fn refresh(h: &AppHandle) -> AppResult<()> {
    let app = h.state::<Arc<App>>();
    let state = h.state::<Menubar>();
    let _one = state.changing.lock().unwrap_or_else(PoisonError::into_inner);
    let p = now(&app);
    let folding = p.folder.then(|| Folding {
        opens: if p.opens == Place::Sheet { Opens::Sheet } else { Opens::Bar },
        seconds: p.seconds,
        reduce: crate::slide::reduce_motion(h),
        lit: crate::slide::coloured(h),
    });
    let folded = on_main(move |m| native::fold(m, folding))?;
    native::paint(&p.look()?)?;
    folded
}

/// The system fades its own bar over when it changes, so it is looked at again once that is over.
fn changed(h: &AppHandle) {
    let turn = h.state::<Menubar>().turn.fetch_add(1, Ordering::SeqCst) + 1;
    let h = h.clone();
    std::thread::spawn(move || {
        for wait in [250, 1200] {
            std::thread::sleep(Duration::from_millis(wait));
            if h.state::<Menubar>().turn.load(Ordering::SeqCst) != turn {
                return;
            }
            repaint(&h);
        }
    });
}
fn repaint(h: &AppHandle) {
    let state = h.state::<Menubar>();
    let _one = state.changing.lock().unwrap_or_else(PoisonError::into_inner);
    let p = now(&h.state::<Arc<App>>());
    if !p.ground && !p.tint {
        return;
    }
    if let Err(e) = p.look().and_then(|l| native::paint(&l)) {
        eprintln!("menu bar failed: {}", e.message);
    }
}

pub fn listen(h: &AppHandle) {
    let app = h.clone();
    if let Err(e) = native::watch(move || changed(&app)) {
        eprintln!("menu bar failed: {}", e.message);
    }
    // Some wallpapers follow the time of day and tell nobody.
    let app = h.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(900));
        repaint(&app);
    });
}

/// Without waiting for a change that is still under way.
pub fn stop() {
    let _ = on_main(|m| native::fold(m, None));
    let _ = native::paint(&Look::default());
}

fn answer(app: &App, p: &Prefs) -> Value {
    let plain = native::plain().map(|([r, g, b], bright)| (format!("#{r:02x}{g:02x}{b:02x}"), bright));
    let (color, bright) = plain.unwrap_or_else(|| ("#3a3a3c".into(), true));
    json!({
        "prefs": p,
        "supported": native::supported(),
        "access": may_look(app),
        "plain": { "color": color, "bright": bright },
    })
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |s: CommandSpec| CommandSpec { module: Some(ModuleId::Window), ..s };
    let h = handle.clone();
    r.register(on(read("menubar.get")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let app = h.state::<Arc<App>>();
        Ok(answer(&app, &load(&app)))
    });
    let h = handle.clone();
    r.register(CommandSpec { allowed_when_paused: false, ..on(write("menubar.set")) }, move |ctx, args| {
        let p: Prefs = parse_args(args)?;
        p.look()?;
        let app = h.state::<Arc<App>>();
        if (p.ground || p.tint) && !native::supported() {
            return Err(AppError::unsupported("이 macOS에서는 메뉴 막대를 바꿀 수 없습니다."));
        }
        let before = load(&app);
        let put = |p: &Prefs| {
            let text = serde_json::to_string(p).map_err(|_| AppError::internal("설정을 적지 못했습니다."))?;
            app.store().set_setting(KEY, &text)
        };
        put(&p)?;
        if let Err(e) = refresh(&h) {
            put(&before)?;
            let _ = refresh(&h);
            return Err(e);
        }
        let value = answer(&app, &p);
        app.bus.publish("menubar.changed", Some(ctx.request_id), value.clone());
        Ok(value)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_off_at_first() {
        let p = Prefs::default();
        assert!(!p.ground && !p.tint && !p.folder);
        assert_eq!(p.look().unwrap(), Look::default());
    }
    #[test]
    fn pause_and_a_missing_right_take_away_what_needs_them() {
        let all = Prefs { ground: true, tint: true, folder: true, ..Prefs::default() };
        let off = active(all.clone(), false, true);
        assert!(!off.ground && !off.tint && !off.folder);
        let blind = active(all.clone(), true, false);
        assert!(!blind.ground && !blind.tint && blind.folder && blind.opens == Place::Bar);
        assert_eq!(active(all.clone(), true, true), all);
    }
    #[test]
    fn transparency_is_the_other_end_of_strength() {
        let p = Prefs { ground: true, kind: Kind::Color, clear: 0.25, color: "#0a141e".into(), ..Prefs::default() };
        assert_eq!(p.look().unwrap().fill, Some((Fill::Color([10, 20, 30]), 0.75)));
        assert!(Prefs { clear: 1.2, ..p.clone() }.look().is_err());
        assert!(Prefs { ink: "red".into(), ..p.clone() }.look().is_err());
        assert!(Prefs { seconds: 0.0, ..p }.look().is_err());
    }
    #[test]
    fn settings_of_another_version_do_not_stop_the_app() {
        let p: Prefs = serde_json::from_str(r#"{"folder":true}"#).unwrap();
        assert!(p.folder && p.kind == Kind::Blur);
    }
}

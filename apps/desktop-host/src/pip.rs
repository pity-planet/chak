//! One card of the dashboard on its own: small, on top of everything, where the user put it.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::window::{display_for, Display, Rect};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ModuleId, Router};
use ol_platform_macos::light::Hue;
use ol_platform_macos::shelf::{self, Glass};
use ol_platform_macos::{on_main, panel};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "pip";
const KEY: &str = "pip";
/// Cards that say something at a glance. Forms stay in the panel.
const CARDS: &[&str] =
    &["clock", "alarm", "weather", "schedule", "timer", "checks", "habits", "days", "battery", "usage", "agent"];
const SIZES: [(f64, f64); 3] = [(132.0, 132.0), (196.0, 188.0), (300.0, 280.0)];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    card: Option<String>,
    size: usize,
    /// Upper left corner; `None` is the usual place.
    at: Option<(f64, f64)>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self { card: None, size: 1, at: None }
    }
}

/// The hue of a card, as in cards.ts.
fn hue(card: &str) -> Option<Hue> {
    Hue::named(match card {
        "clock" => "ink",
        "alarm" => "coral",
        "schedule" => "rose",
        "timer" => "ember",
        "checks" => "teal",
        "habits" => "dusk",
        "days" => "lilac",
        "battery" => "lime",
        "usage" => "violet",
        // Black, and lit only while an agent waits.
        "agent" => return None,
        _ => "sky",
    })
}

fn load(app: &App) -> Prefs {
    app.store().setting(KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn save(app: &App, p: &Prefs) -> AppResult<()> {
    let text = serde_json::to_string(p).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
    app.store().set_setting(KEY, &text)
}

/// Shows or hides the card as the settings, the module and pause want it.
pub fn refresh(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<Arc<App>>().inner().clone();
    let p = load(&state);
    let enabled = state.is_enabled(ModuleId::Window) && state.is_enabled(ModuleId::Focus);
    if p.card.is_none() || !enabled || state.is_paused() {
        if !enabled {
            on_main(|m| shelf::remove(m, Glass::Card))?;
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.destroy();
            }
        } else {
            let reduce = crate::slide::reduce_motion(app);
            on_main(move |m| shelf::hide(m, Glass::Card, reduce, false))?;
        }
        state.bus.publish("pip.changed", None, json!({ "card": null, "size": p.size }));
        return Ok(());
    }
    if app.get_webview_window(LABEL).is_none() {
        let ui = |_| AppError::internal("카드를 띄우지 못했습니다.");
        let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#pip".into()))
            .title("Card")
            .decorations(false)
            .skip_taskbar(true)
            .accept_first_mouse(true)
            .visible(false)
            .on_navigation(crate::shell::own_page)
            .build()
            .map_err(ui)?;
        w.with_webview(|view| {
            if let Some(m) = panel::main_thread() {
                // SAFETY: Tauri hands out its live WKWebView for the duration of this call.
                unsafe { shelf::install(m, view.inner(), Glass::Card) };
            }
        })
        .map_err(ui)?;
    }
    let displays = state.platform.list_displays()?;
    let main =
        displays.iter().find(|d| d.primary).ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
    let (w, h) = SIZES[p.size.min(SIZES.len() - 1)];
    // Out of the right side of the screen, unless the person has put it somewhere else.
    let (x, y) = p.at.unwrap_or((main.frame.x + main.frame.w - w, main.work_area.y + 56.0));
    let mut at = Rect::new(x, y, w, h);
    // A place on a screen that is gone comes back to one that exists.
    if let Some(d) = display_for(&at, &displays) {
        at = settled(at, d);
    }
    let reduce = crate::slide::reduce_motion(app);
    // A card is lit on paper as well, but not in the plain looks.
    let hue = p.card.as_deref().and_then(hue).filter(|_| crate::slide::coloured(app));
    on_main(move |m| {
        shelf::tint(m, hue);
        shelf::show(m, Glass::Card, at, reduce);
    })?;
    state.bus.publish("pip.changed", None, json!({ "card": p.card, "size": p.size, "side": side(&at, &displays) }));
    Ok(())
}
/// Close to a side of the screen the card hangs on it, without a gap. Elsewhere it stays where it was put.
fn settled(at: Rect, d: &Display) -> Rect {
    const NEAR: f64 = 30.0;
    let (w, f) = (&d.work_area, &d.frame);
    // Up and down it leaves room for its hollows, the menu bar and the Dock.
    let y = at.y.clamp(w.y + 34.0, (w.y + w.h - at.h - 34.0).max(w.y + 34.0));
    let x = at.x.clamp(f.x, (f.x + f.w - at.w).max(f.x));
    let x = if x - f.x < NEAR {
        f.x
    } else if f.x + f.w - x - at.w < NEAR {
        f.x + f.w - at.w
    } else {
        x
    };
    Rect::new(x, y, at.w, at.h)
}
fn side(at: &Rect, displays: &[Display]) -> Option<&'static str> {
    let f = display_for(at, displays)?.frame;
    if (at.x - f.x).abs() < 1.0 {
        Some("left")
    } else if (at.x + at.w - f.x - f.w).abs() < 1.0 {
        Some("right")
    } else {
        None
    }
}

fn released(last: Option<Rect>, now: Option<Rect>, down: bool) -> bool {
    !down && now.is_some() && last == now
}
pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |s: CommandSpec| CommandSpec { module: Some(ModuleId::Focus), ..s };
    let h = handle.clone();
    r.register(on(read("pip.get")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let state = h.state::<Arc<App>>();
        let p = load(&state);
        let at = on_main(|m| shelf::frame(m, Glass::Card)).ok().flatten();
        let side = at.and_then(|at| side(&at, &state.platform.list_displays().ok()?));
        Ok(json!({ "card": p.card, "size": p.size, "side": side }))
    });
    let h = handle.clone();
    r.register(on(write("pip.set")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            /// An empty name puts the card away.
            card: Option<String>,
            size: Option<usize>,
        }
        let a: Args = parse_args(args)?;
        if a.card.as_deref().is_some_and(|c| !c.is_empty() && !CARDS.contains(&c)) {
            return Err(AppError::invalid("이 카드는 화면에 띄울 수 없습니다."));
        }
        if a.size.is_some_and(|s| s >= SIZES.len()) {
            return Err(AppError::invalid("사용할 수 없는 크기입니다."));
        }
        let state = h.state::<Arc<App>>();
        let mut p = load(&state);
        if let Some(c) = a.card {
            p.card = Some(c).filter(|c| !c.is_empty());
        }
        p.size = a.size.unwrap_or(p.size);
        save(&state, &p)?;
        refresh(&h)?;
        Ok(json!({ "card": p.card, "size": p.size }))
    });
    let h = handle.clone();
    r.register(on(write("pip.drag")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        on_main(|m| shelf::drag(m, Glass::Card))?;
        // The drag has begun; where it ends is looked at once the button is up again.
        let h = h.clone();
        std::thread::spawn(move || {
            let place = || on_main(|m| shelf::frame(m, Glass::Card)).ok().flatten();
            let mut last = place();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(250));
                let now = place();
                if now.is_none() {
                    return;
                }
                if released(last, now, panel::button_down()) {
                    break;
                }
                last = now;
            }
            if let Some(at) = last {
                let state = h.state::<Arc<App>>();
                let _ = save(&state, &Prefs { at: Some((at.x, at.y)), ..load(&state) });
                // Let go near the side it hangs on it again.
                let _ = refresh(&h);
            }
        });
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resting_is_not_letting_go() {
        let a = Some(Rect::new(20., 40., 300., 200.));
        assert!(!released(a, a, true));
        assert!(!released(None, a, false));
        assert!(released(a, a, false));
    }
    #[test]
    fn hues_are_those_of_the_cards() {
        let text = include_str!("../../desktop-ui/src/look/cards.ts");
        // The one of the agents is only in Pip.svelte.
        for card in CARDS.iter().filter(|c| **c != "agent") {
            let from = text.find(&format!("case \"{card}\":")).unwrap_or_else(|| panic!("no {card}"));
            let name = text[from..].split("base(").nth(1).unwrap().trim_start_matches("v.resting ? \"lime\" : ");
            assert_eq!(hue(card), Hue::named(name.split('"').nth(1).unwrap()), "{card}");
        }
    }
    #[test]
    fn near_a_side_the_card_hangs_on_it_without_a_gap() {
        let frame = Rect::new(0.0, 0.0, 1280.0, 800.0);
        let work_area = Rect::new(0.0, 25.0, 1280.0, 775.0);
        let d = Display { id: "d".into(), name: "d".into(), frame, work_area, scale: 2.0, primary: true };
        let card = |x: f64, y: f64| Rect::new(x, y, 196.0, 188.0);
        assert_eq!(settled(card(1064.0, 45.0), &d), card(1084.0, 59.0));
        assert_eq!(settled(card(12.0, 300.0), &d), card(0.0, 300.0));
        assert_eq!(settled(card(500.0, 300.0), &d), card(500.0, 300.0));
        assert_eq!(settled(card(1200.0, 900.0), &d), card(1084.0, 578.0));
        let all = [d];
        assert_eq!(side(&card(1084.0, 59.0), &all), Some("right"));
        assert_eq!((side(&card(0.0, 300.0), &all), side(&card(500.0, 300.0), &all)), (Some("left"), None));
    }
    #[test]
    fn nothing_floats_until_asked() {
        let p: Prefs = serde_json::from_str("{}").unwrap();
        assert!(p.card.is_none() && p.size == 1 && p.at.is_none());
        assert!(SIZES.windows(2).all(|s| s[0].0 < s[1].0 && s[0].1 < s[1].1));
    }
}

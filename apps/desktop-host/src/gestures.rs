//! What fingers on the trackpad do: in from beyond its left or right side brings an app in as Slide Over from there,
//! three down open Notification Center, one along the left or right side changes brightness or volume.
//! On from the start, and off with a switch.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use crate::media_keys::{self, Along};
use crate::native::swipe::{self, Swipe, Wanted};
use crate::slide::{self, Slide};
use ol_core::window::Edge;
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
#[cfg(target_os = "macos")]
use ol_platform_macos::notices;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Manager};

const KEY: &str = "gestures";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Prefs {
    /// The trackpad as a whole. The panel, the edges and Slide Over go on without it.
    on: bool,
    /// In from outside: Slide Over.
    #[serde(alias = "across")]
    outside: bool,
    /// Down: Notification Center.
    down: bool,
    /// Along the left side brightness, along the right one volume.
    sides: bool,
    /// Three to a side: the next or the last app of Slide Over. Only on Windows, where that can be free.
    aside: bool,
}

/// Both on: with fingers from the right taken for Slide Over, Notification Center needs another way in.
impl Default for Prefs {
    fn default() -> Self {
        // Windows has three fingers down for itself: they put all windows away.
        Self { on: true, outside: true, down: !cfg!(windows), sides: false, aside: cfg!(windows) }
    }
}

fn load(app: &App) -> Prefs {
    app.store().setting(KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// What a swipe from outside means for something that lives at one edge of the screen.
#[derive(Debug, PartialEq, Eq)]
enum Move {
    /// Called from its own side, the way it comes in.
    In,
    /// Pushed back where it came from.
    Out,
    /// Pulled further in: the next one of the stack.
    Next,
}
fn moved(from: Edge, home: Edge, out: bool) -> Option<Move> {
    match (from == home, out) {
        (true, false) => Some(Move::In),
        (true, true) => Some(Move::Next),
        (false, true) => Some(Move::Out),
        // The other side has nothing to bring in: that swipe is the system's.
        (false, false) => None,
    }
}
fn is_out(app: &AppHandle) -> bool {
    if crate::over::has_apps(app) {
        crate::over::is_out(app)
    } else {
        slide::side_is_out(app)
    }
}

fn outside(app: &AppHandle, from: Edge) -> AppResult<()> {
    let Some(what) = moved(from, app.state::<Slide>().prefs().edge, is_out(app)) else { return Ok(()) };
    #[cfg(target_os = "macos")]
    if from == Edge::Right {
        // macOS has the same stroke for Notification Center. When it was quicker, it goes again.
        std::thread::spawn(|| {
            for _ in 0..24 {
                std::thread::sleep(std::time::Duration::from_millis(60));
                if notices::is_open() {
                    let _ = notices::toggle();
                    return;
                }
            }
        });
    }
    // With apps in Slide Over the cards come, without any the app's own panel.
    let apps = crate::over::has_apps(app);
    match what {
        Move::In | Move::Out if apps => crate::over::toggle(app).map(drop),
        Move::In => slide::show(app, None, false),
        Move::Out => slide::hide(app),
        Move::Next if apps => crate::over::step(app),
        Move::Next => Ok(()),
    }
}

fn act(app: &AppHandle, s: Swipe) {
    // Nothing of ours comes over a locked screen.
    if app.state::<Arc<App>>().platform.is_locked() {
        return;
    }
    let result = match s {
        Swipe::FromLeft => outside(app, Edge::Left),
        Swipe::FromRight => outside(app, Edge::Right),
        Swipe::Corner(i) => crate::corners::hit(app, i, false),
        Swipe::Rest(i) => crate::corners::hit(app, i, true),
        // These go another way, in their order.
        Swipe::Slide { .. } | Swipe::SlideEnd => Ok(()),
        #[cfg(target_os = "macos")]
        Swipe::Down => notices::toggle(),
        #[cfg(windows)]
        Swipe::Down => ol_platform_windows::actions::notices(),
    };
    if let Err(e) = result {
        if matches!(s, Swipe::Corner(_) | Swipe::Rest(_)) {
            crate::alarm::trouble(app, "트랙패드 모서리", &e.message);
        }
        eprintln!("gesture failed: {}: {}", e.code.as_str(), e.message);
    }
}

/// What is listened for at the moment.
static NOW: Mutex<Option<(Wanted, bool)>> = Mutex::new(None);

/// Listens as long as something is wanted, the module is on and the app is not paused.
pub fn refresh(app: &AppHandle) -> AppResult<()> {
    crate::ring::refresh(app);
    let state = app.state::<Arc<App>>();
    let p = load(&state);
    let on = state.is_enabled(ModuleId::Window) && !state.is_paused();
    #[cfg(feature = "selftest")]
    let on = on && !crate::selftest::hands_off();
    let wanted = if on && p.on {
        let (corners, rests) = crate::corners::enabled(&state);
        Wanted { outside: p.outside, down: p.down, corners, rests, sides: p.sides, ..Wanted::default() }
    } else {
        Wanted::default()
    };
    if !on {
        // Paused or switched off, nothing of ours goes on in secret.
        let _ = crate::native::actions::keep_awake(false);
    }
    let on = on && p.on;
    let mut now = NOW.lock().unwrap_or_else(PoisonError::into_inner);
    let aside = on && p.aside && cfg!(windows);
    if *now == Some((wanted, aside)) {
        return Ok(());
    }
    *now = None;
    #[cfg(windows)]
    {
        let h = app.clone();
        swipe::aside(aside.then(|| -> swipe::Aside {
            Arc::new(move |right| {
                if let Err(e) = crate::over::pass(&h, right) {
                    eprintln!("gesture failed: {}: {}", e.code.as_str(), e.message);
                }
            })
        }));
    }
    let h = app.clone();
    let along = Mutex::new(wanted.sides.then(|| media_keys::along(app)));
    let asked = app.clone();
    swipe::watch(
        wanted,
        Arc::new(move || {
            let (home, out) = (asked.state::<Slide>().prefs().edge, is_out(&asked));
            [Edge::Left, Edge::Right].map(|from| moved(from, home, out).is_none())
        }),
        Arc::new(move |s| {
            let step = match s {
                Swipe::Slide { right, up } => Some(Along::To { right, up }),
                Swipe::SlideEnd => Some(Along::End),
                _ => None,
            };
            if let Some(step) = step {
                if let Some(a) = along.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
                    let _ = a.send(step);
                }
                return;
            }
            let mine = match s {
                Swipe::FromLeft | Swipe::FromRight => wanted.outside,
                Swipe::Down => wanted.down,
                Swipe::Corner(i) => wanted.corners[i],
                Swipe::Rest(i) => wanted.rests[i],
                Swipe::Slide { .. } | Swipe::SlideEnd => false,
            };
            if mine {
                // The tap must answer at once; moving windows takes its time.
                let h = h.clone();
                std::thread::spawn(move || act(&h, s));
            }
        }),
        || {
            // The right was taken away: it has to begin anew when it is given back. Not on the thread that ends here,
            // because whoever restarts it waits for that one.
            std::thread::spawn(|| *NOW.lock().unwrap_or_else(PoisonError::into_inner) = None);
        },
    )?;
    *now = Some((wanted, aside));
    Ok(())
}

pub fn stop() {
    crate::native::hold::stop();
    swipe::stop();
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    crate::corners::register(r, handle);
    crate::ring::register(r, handle);
    let on = |s: CommandSpec| CommandSpec { module: Some(ModuleId::Window), ..s };
    let h = handle.clone();
    r.register(on(read("gestures.get")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(load(&h.state::<Arc<App>>())))
    });
    // Whether the system has another use for three fingers to a side.
    r.register(on(read("gestures.taken")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        #[cfg(windows)]
        return Ok(json!(swipe::is_taken()));
        #[cfg(not(windows))]
        Ok(json!(false))
    });
    let h = handle.clone();
    r.register(on(write("gestures.set")), move |_, args| {
        let p: Prefs = parse_args(args)?;
        let state = h.state::<Arc<App>>();
        let before = load(&state);
        let put = |p: &Prefs| {
            let text = serde_json::to_string(p).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
            state.store().set_setting(KEY, &text)
        };
        put(&p)?;
        match refresh(&h) {
            // It begins by itself when the right is given; the page says that this is missing.
            Err(e) if e.code != ErrorCode::PermissionDenied => {
                put(&before)?;
                return Err(e);
            }
            _ => {}
        }
        Ok(json!(p))
    });
}

/// For the tests: the same as a swipe.
#[cfg(feature = "selftest")]
pub fn pretend(app: &AppHandle, s: Swipe) {
    act(app, s);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_is_called_from_its_own_side_and_pushed_back_the_other_way() {
        for (home, other) in [(Edge::Right, Edge::Left), (Edge::Left, Edge::Right)] {
            assert_eq!((moved(home, home, false), moved(other, home, false)), (Some(Move::In), None));
            assert_eq!((moved(home, home, true), moved(other, home, true)), (Some(Move::Next), Some(Move::Out)));
        }
    }
    #[test]
    fn both_are_on_until_switched_off() {
        assert_eq!(
            serde_json::from_str::<Prefs>("{}").unwrap(),
            Prefs { on: true, outside: true, down: !cfg!(windows), sides: false, aside: cfg!(windows) }
        );
        let off: Prefs = serde_json::from_str(r#"{"outside":false}"#).unwrap();
        assert_eq!(off, Prefs { outside: false, ..Prefs::default() });
        // The whole of it goes off without losing what was chosen.
        let off: Prefs = serde_json::from_str(r#"{"on":false}"#).unwrap();
        assert_eq!(off, Prefs { on: false, ..Prefs::default() });
    }
}

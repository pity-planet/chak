//! Windows: at the lowest brightness the screen goes dark altogether, while the computer goes on.

use crate::alarm::{self, About, Note};
use crate::app::App;
use ol_core::ModuleId;
use ol_platform_windows::dark;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Whoever goes on to a brighter level at once does not want it dark.
const RESTS: Duration = Duration::from_millis(1500);
/// What it comes back to at least, to be read at all.
const READABLE: f64 = 0.1;

static TURN: AtomicU64 = AtomicU64::new(0);
/// The last level that was not nothing.
static BEFORE: Mutex<f64> = Mutex::new(READABLE);

/// A screen was given this brightness by the person here, in whatever way.
pub fn level(app: &AppHandle, display: &str, level: f64) {
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    if level > 0.004 {
        *BEFORE.lock().unwrap_or_else(PoisonError::into_inner) = level;
        dark::end();
        return;
    }
    let state = app.state::<Arc<App>>().inner().clone();
    if dark::is_on() || !state.is_enabled(ModuleId::System) || state.is_paused() {
        return;
    }
    let (app, display) = (app.clone(), display.to_owned());
    std::thread::spawn(move || {
        let note = Note {
            about: About::Rest,
            title: "화면을 끕니다".into(),
            text: "키를 누르거나 클릭하면 켜집니다".into(),
            buttons: Vec::new(),
            hold: Some(0.9),
            page: "dial",
            open: None,
        };
        std::thread::sleep(RESTS / 3);
        if TURN.load(Ordering::SeqCst) != turn {
            return;
        }
        alarm::say(&app, note);
        std::thread::sleep(RESTS);
        let all = state.platform.list_displays().unwrap_or_default();
        let Some(d) = all.iter().find(|d| d.id == display).or_else(|| all.first()) else { return };
        if TURN.load(Ordering::SeqCst) != turn || state.platform.is_locked() {
            return;
        }
        let only = all.len() == 1;
        dark::begin(d.frame, only, move |by_hand| {
            if by_hand {
                let to = BEFORE.lock().unwrap_or_else(PoisonError::into_inner).max(READABLE);
                if let Err(e) = state.platform.set_brightness(&display, to) {
                    eprintln!("light: {}", e.code.as_str());
                }
            }
        });
    });
}

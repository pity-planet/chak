//! Snapping by hand: a window dragged to an edge or corner of the screen shows where it would go and stays there when
//! let go. Off until the user turns it on, because macOS has a similar habit of its own.

use crate::app::App;
use ol_core::window::{Display, Preset, Rect};
use ol_core::{AppResult, PlatformAdapter};
use ol_platform_macos::drag::{self, Drag};
use ol_window::WindowService;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// How near the pointer has to come to the edge, and how far from a corner still counts as the corner.
const NEAR: f64 = 6.0;
const CORNER: f64 = 90.0;

/// Where the pointer asks the window to go. The middle of the top edge means the whole screen, as people expect.
fn zone(x: f64, y: f64, displays: &[Display]) -> Option<Preset> {
    let d = displays.iter().find(|d| {
        let f = d.frame;
        (f.x..=f.x + f.w).contains(&x) && (f.y..=f.y + f.h).contains(&y)
    })?;
    let f = d.frame;
    let (left, right) = (x <= f.x + NEAR, x >= f.x + f.w - 1.0 - NEAR);
    // The menu bar belongs to the top edge: a title bar cannot be pulled above it.
    let top = y <= d.work_area.y + NEAR;
    let (high, low) = (y <= d.work_area.y + CORNER, y >= f.y + f.h - CORNER);
    match (left, right, top) {
        (true, _, _) if high => Some(Preset::TopLeft),
        (true, _, _) if low => Some(Preset::BottomLeft),
        (_, true, _) if high => Some(Preset::TopRight),
        (_, true, _) if low => Some(Preset::BottomRight),
        (true, _, _) => Some(Preset::LeftHalf),
        (_, true, _) => Some(Preset::RightHalf),
        (_, _, true) if x > f.x + CORNER && x < f.x + f.w - CORNER => Some(Preset::Maximize),
        _ => None,
    }
}

pub fn refresh(_app: &AppHandle, on: bool) -> AppResult<()> {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(on, Ordering::SeqCst) == on {
        return Ok(());
    }
    if !on {
        return drag::watch(None);
    }
    let (tx, rx) = channel();
    let app = _app.clone();
    // Other apps answer in their own time, so all questions are asked away from the main thread. The thread ends when
    // the monitor, and with it the sender, is gone.
    std::thread::spawn(move || follow(&app, &rx));
    drag::watch(Some(Arc::new(move |d| {
        let _ = tx.send(d);
    })))
}

/// Whether the window has gone somewhere since. One that only grows is being resized, not moved.
fn moved(os: &Arc<dyn PlatformAdapter>, id: &str, from: &Rect) -> bool {
    os.window(id).is_ok_and(|w| {
        let same = (w.bounds.w - from.w).abs() < 2.0 && (w.bounds.h - from.h).abs() < 2.0;
        same && ((w.bounds.x - from.x).abs() > 4.0 || (w.bounds.y - from.y).abs() > 4.0)
    })
}

fn follow(app: &AppHandle, events: &Receiver<Drag>) {
    let os = app.state::<Arc<App>>().platform.clone();
    let front = |os: &Arc<dyn PlatformAdapter>| os.foreground_window().ok().flatten().filter(|w| w.movable);
    let mut start: Option<(String, Rect)> = None;
    let mut moving = false;
    let mut shown: Option<Preset> = None;
    let mut displays = Vec::new();
    while let Ok(mut e) = events.recv() {
        // Only the latest place matters while a slow app is answering.
        while let Drag::Moved(..) = e {
            match events.try_recv() {
                Ok(next) => e = next,
                Err(_) => break,
            }
        }
        match e {
            Drag::Began => {
                (start, moving) = (None, false);
                displays = os.list_displays().unwrap_or_default();
            }
            Drag::Moved(x, y) => {
                if start.is_none() {
                    start = front(&os).map(|w| (w.id, w.bounds));
                }
                let Some((id, from)) = &start else { continue };
                let wish = zone(x, y, &displays);
                if !moving && wish.is_some() {
                    moving = moved(&os, id, from);
                }
                let wish = wish.filter(|_| moving);
                if wish != shown {
                    shown = wish;
                    let target = wish.and_then(|p| app.state::<WindowService>().target(Some(id), p).ok());
                    let _ = os.preview(target);
                }
            }
            Drag::Ended(x, y) => {
                // A quick throw ends before the outline had time to show.
                let shown = shown.take();
                let thrown = || {
                    let (id, from) = start.as_ref()?;
                    zone(x, y, &displays).filter(|_| moving || moved(&os, id, from))
                };
                if let (Some(p), Some((id, _))) = (shown.or_else(thrown), &start) {
                    let _ = os.preview(None);
                    // The app lets go of the window first.
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    let _ = app.state::<WindowService>().snap(Some(id), p);
                }
                (start, moving) = (None, false);
            }
        }
    }
    let _ = os.preview(None);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edges_and_corners_mean_places() {
        let d = Display {
            id: "a".into(),
            name: "a".into(),
            frame: Rect::new(0.0, 0.0, 1440.0, 900.0),
            work_area: Rect::new(0.0, 25.0, 1440.0, 800.0),
            scale: 2.0,
            primary: true,
        };
        let second = Display { frame: Rect::new(1440.0, 0.0, 1000.0, 900.0), primary: false, ..d.clone() };
        let at = |x, y| zone(x, y, &[d.clone(), second.clone()]);
        assert_eq!(at(0.0, 400.0), Some(Preset::LeftHalf));
        assert_eq!(at(1.0, 40.0), Some(Preset::TopLeft));
        assert_eq!(at(2.0, 890.0), Some(Preset::BottomLeft));
        assert_eq!(at(700.0, 20.0), Some(Preset::Maximize));
        assert_eq!(at(700.0, 400.0), None);
        assert_eq!(at(700.0, 899.0), None);
        assert_eq!(at(2439.0, 450.0), Some(Preset::RightHalf));
        assert_eq!(at(5000.0, 5000.0), None);
    }
}

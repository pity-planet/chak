//! How much the coding assistants have used, at the edge of the screen. The words and figures are those of `meter.rs` on the
//! Mac; here a page of the app draws the shape, and this hands everything on to it.

use crate::Main;

/// Only interrupt a user when the shell explicitly permits it.
pub fn can_notify() -> bool {
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_ACCEPTS_NOTIFICATIONS};
    // SAFETY: queries the current session without modifying it.
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_ACCEPTS_NOTIFICATIONS)
}
use ol_core::window::{Edge, Rect};
use serde::Serialize;
use std::sync::{Arc, OnceLock};

/// One window of a plan: "5시간", 0.47, "47%", "2시간 10분 뒤 초기화".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bar {
    pub name: &'static str,
    pub share: f64,
    pub value: String,
    pub reset: String,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plan {
    pub name: String,
    pub bars: Vec<Bar>,
    /// How old the figures are, or without any how to get them.
    pub note: String,
    pub probe: bool,
    pub color: [f64; 3],
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Says {
    /// Two figures, each with its caption.
    Figures([(String, String); 2]),
    Plan(Plan),
}
/// One ring and what its arm says.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ring {
    pub name: String,
    pub share: f64,
    pub label: String,
    /// A second, thinner ring around it, and the line for it.
    pub second: Option<(f64, String)>,
    pub says: Says,
    pub color: [f64; 3],
    /// The app whose mark stands in the ring.
    pub app: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Sheet {
    pub plans: Vec<Plan>,
    pub period: usize,
    pub show: usize,
    pub rows: Vec<[String; 3]>,
    pub total: [String; 2],
    pub budget: String,
    pub note: String,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MeterEvent {
    /// Fresh numbers are wanted.
    Opened,
    Period(usize),
    Show(usize),
    /// One step less or more.
    Budget(i32),
    Moved(Edge),
    /// Let go there by hand: the edge, and the height as a share of the usable one. It is already there.
    Placed(Edge, f64),
}
pub type Listener = Arc<dyn Fn(MeterEvent) + Send + Sync>;

pub enum Do {
    /// In the usable part of a screen, at an edge and so much of the way down.
    Show {
        area: Rect,
        at: (Edge, f64),
        reduce: bool,
        listener: Listener,
    },
    Style {
        reduce: bool,
    },
    Hide,
    Update(Vec<Ring>, Sheet),
}
type Draws = Box<dyn Fn(Do) + Send + Sync>;
static DRAWS: OnceLock<Draws> = OnceLock::new();
pub fn draw_with(f: Draws) {
    let _ = DRAWS.set(f);
}
fn tell(what: Do) {
    if let Some(f) = DRAWS.get() {
        f(what);
    }
}
/// The page knows by itself whether it may have a light.
pub fn show(_: Main, area: Rect, at: (Edge, f64), reduce: bool, _lit: bool, listener: Listener) {
    tell(Do::Show { area, at, reduce, listener });
}
pub fn style(_: Main, reduce: bool, _lit: bool) {
    tell(Do::Style { reduce });
}
pub fn hide(_: Main) {
    tell(Do::Hide);
}
pub fn update(_: Main, rings: Vec<Ring>, sheet: Sheet) {
    tell(Do::Update(rings, sheet));
}

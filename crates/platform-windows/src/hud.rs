//! The sign for the volume keys and for what is switched elsewhere. A page of the app draws it here; this only hands it on.

use ol_core::window::{Edge, Rect};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, PartialEq)]
pub enum Sign {
    /// How far it is up, and whether it can go no further.
    Level(f64, bool),
    Picture(&'static str, Option<u32>),
}
pub type Listener = Arc<dyn Fn(Rect, Edge, Sign, bool) + Send + Sync>;
static TELL: OnceLock<Listener> = OnceLock::new();

pub fn listen(f: Listener) {
    let _ = TELL.set(f);
}
fn say(screen: Rect, edge: Edge, sign: Sign, reduce: bool) {
    if let Some(f) = TELL.get() {
        f(screen, edge, sign, reduce);
    }
}
pub fn show(_: crate::Main, screen: Rect, edge: Edge, level: f64, end: bool, reduce: bool) {
    say(screen, edge, Sign::Level(level, end), reduce);
}
pub fn sign(_: crate::Main, screen: Rect, icon: &'static str, number: Option<u32>, reduce: bool) {
    say(screen, Edge::Right, Sign::Picture(icon, number), reduce);
}

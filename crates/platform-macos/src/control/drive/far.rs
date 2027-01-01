use super::{
    check,
    keys::{Action, Held},
    lock,
    session::Session,
};
use crate::control::push::{frames, nearest, pointer};
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::*;
use ol_core::{window::Rect, AppError, AppResult};
use std::{
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

struct Input {
    held: Held,
    at: CGPoint,
    all: Vec<Rect>,
    start: Instant,
    caps: bool,
    interval: u128,
}
type Slot = Mutex<Session<Input>>;
static ACTIVE: Mutex<Weak<Slot>> = Mutex::new(Weak::new());
pub struct Hands(Arc<Slot>);
pub(super) fn interrupt() {
    if let Some(slot) = lock(&ACTIVE).upgrade() {
        lock(&slot).close();
    }
}
impl Drop for Hands {
    fn drop(&mut self) {
        lock(&self.0).close();
    }
}
impl Hands {
    pub fn open() -> AppResult<Self> {
        check()?;
        let at = pointer().ok_or_else(|| AppError::internal("포인터 위치를 확인할 수 없습니다."))?;
        let caps =
            CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState).contains(CGEventFlags::MaskAlphaShift);
        let interval = (objc2_app_kit::NSEvent::doubleClickInterval() * 1000.) as u128;
        let slot = Arc::new(Mutex::new(Session::new(
            Input { held: Held::default(), at, all: frames(), start: Instant::now(), caps, interval },
            Instant::now(),
        )));
        let weak = Arc::downgrade(&slot);
        *lock(&ACTIVE) = weak.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(40));
            let Some(slot) = weak.upgrade() else { break };
            let mut input = lock(&slot);
            if input.get(Instant::now(), check().is_ok(), false).is_none() {
                break;
            }
        });
        Ok(Self(slot))
    }
    pub fn live(&mut self, pulse: bool) -> bool {
        lock(&self.0).get(Instant::now(), check().is_ok(), pulse).is_some()
    }
    pub fn landed(&mut self) {
        if let Some(i) = lock(&self.0).get(Instant::now(), true, false) {
            i.at = pointer().unwrap_or(i.at);
        }
    }
    pub fn mouse(&mut self, b: u8, x: i32, y: i32, w: i32) {
        if let Some(i) = lock(&self.0).get(Instant::now(), true, false) {
            i.mouse(b, x, y, w)
        }
    }
    pub fn keys(&mut self, k: [u8; 8]) {
        if let Some(i) = lock(&self.0).get(Instant::now(), true, false) {
            let v = i.held.keys(k);
            i.apply(v);
        }
    }
    pub fn media(&mut self, m: u16) {
        if let Some(i) = lock(&self.0).get(Instant::now(), true, false) {
            let v = i.held.media(m);
            i.apply(v);
        }
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        let v = self.held.release();
        self.apply(v);
    }
}
fn post(e: &CGEvent, flags: u64) {
    CGEvent::set_flags(Some(e), CGEventFlags(flags));
    CGEvent::set_integer_value_field(Some(e), CGEventField::EventSourceUserData, crate::keys_media::OURS);
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(e));
}
fn key(k: u16, d: bool, flags: u64) {
    if let Some(e) = CGEvent::new_keyboard_event(None, k, d) {
        if (54..=62).contains(&k) {
            CGEvent::set_type(Some(&e), CGEventType::FlagsChanged);
        }
        post(&e, flags);
    }
}
impl Input {
    fn flags(&self) -> u64 {
        self.held.flags() | u64::from(self.caps) << 16
    }
    fn apply(&mut self, v: Vec<Action>) {
        for action in v {
            match action {
                Action::Key(k, d, f) => {
                    if k == 57 && d {
                        self.caps = !self.caps;
                    }
                    key(k, d, f | u64::from(self.caps) << 16)
                }
                Action::Source => {
                    // macOS default shortcut for the previous input source.
                    for d in [true, false] {
                        key(49, d, 1 << 18)
                    }
                }
                Action::Media(k, d) => {
                    let _ = crate::actions::media_key(k, d);
                }
                Action::Button(i, d, count) => {
                    let t = [1, 3, 25][i as usize] + u32::from(!d);
                    if let Some(e) = CGEvent::new_mouse_event(None, CGEventType(t), self.at, CGMouseButton(i.into())) {
                        CGEvent::set_integer_value_field(Some(&e), CGEventField::MouseEventClickState, count);
                        post(&e, self.flags());
                    }
                }
            }
        }
    }
    fn mouse(&mut self, b: u8, x: i32, y: i32, w: i32) {
        // Integrate deltas here. WindowServer can still be processing the previous move.
        if x != 0 || y != 0 {
            let dest = CGPoint::new(self.at.x + f64::from(x), self.at.y + f64::from(y));
            self.at = nearest(&self.all, dest).unwrap_or(self.at);
            let (kind, button) = match self.held.buttons.trailing_zeros() {
                0 => (6, 0),
                1 => (7, 1),
                2 => (27, 2),
                _ => (5, 0),
            };
            if let Some(e) = CGEvent::new_mouse_event(None, CGEventType(kind), self.at, CGMouseButton(button)) {
                CGEvent::set_integer_value_field(Some(&e), CGEventField::MouseEventDeltaX, x.into());
                CGEvent::set_integer_value_field(Some(&e), CGEventField::MouseEventDeltaY, y.into());
                post(&e, self.flags());
            }
        }
        let v = self.held.buttons(b, self.at.x, self.at.y, self.start.elapsed().as_millis(), self.interval);
        self.apply(v);
        if w != 0 {
            if let Some(e) =
                CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 1, w.clamp(-2400, 2400) / 3, 0, 0)
            {
                post(&e, self.flags())
            }
        }
    }
}

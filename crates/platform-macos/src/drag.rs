//! Notices when the user drags a window by its title bar. Sees only the left mouse button while the feature is on, and
//! reads one window's place through Accessibility while the button is down.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
use ol_core::AppResult;
use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drag {
    Began,
    /// The pointer, from the top left of the main screen.
    Moved(f64, f64),
    Ended(f64, f64),
}
pub type DragListener = Arc<dyn Fn(Drag) + Send + Sync>;

thread_local! {
    static MONITOR: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// `None` stops listening.
pub fn watch(listener: Option<DragListener>) -> AppResult<()> {
    crate::displays::on_main(move |m| {
        if let Some(old) = MONITOR.with_borrow_mut(Option::take) {
            // SAFETY: the object came from the call below.
            unsafe { NSEvent::removeMonitor(&old) };
        }
        let Some(listener) = listener else { return };
        let mask = NSEventMask::LeftMouseDown | NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp;
        let block = RcBlock::new(move |e: NonNull<NSEvent>| {
            // SAFETY: valid for the duration of the block.
            let kind = unsafe { e.as_ref() }.r#type();
            let p = NSEvent::mouseLocation();
            let at = crate::displays::from_appkit(
                objc2_foundation::NSRect::new(p, objc2_foundation::NSSize::new(0.0, 0.0)),
                m,
            );
            listener(match kind {
                NSEventType::LeftMouseDown => Drag::Began,
                NSEventType::LeftMouseUp => Drag::Ended(at.x, at.y),
                _ => Drag::Moved(at.x, at.y),
            });
        });
        let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &block);
        MONITOR.with_borrow_mut(|s| *s = monitor);
    })
}

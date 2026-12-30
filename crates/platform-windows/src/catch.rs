//! Files that are dragged over a window of this app. The page of a window lives in windows of another process, and files
//! let go over the Dock never reached us there. So a clear window of our own lies above a window for as long as something
//! is being dragged over it, and takes it.

use crate::displays::rect;
use ol_core::window::Rect;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use windows::core::{implement, w, Ref, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, POINTL, RECT};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, CF_HDROP, DROPEFFECT,
    DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Enter(Vec<PathBuf>),
    Over,
    Drop(Vec<PathBuf>),
    Leave,
}
/// The window it is about, what happened, and where in that window, in pixels.
pub type Listener = Arc<dyn Fn(isize, Event, f64, f64) + Send + Sync>;

/// Something is carried out of a window of ours, which otherwise is none of this one's business.
pub static CARRIES: AtomicBool = AtomicBool::new(false);
/// The window it lies on.
static ON: AtomicIsize = AtomicIsize::new(0);

pub type FileDrop = Arc<dyn Fn(Vec<PathBuf>) + Send + Sync>;
type Destination = (crate::push::Seam, String, FileDrop);
static EDGES: Mutex<Vec<Destination>> = Mutex::new(Vec::new());
pub fn file_edges(edges: Vec<Destination>) {
    *EDGES.lock().unwrap_or_else(PoisonError::into_inner) = edges;
}
thread_local! {static OFFER:std::cell::RefCell<Option<(String,std::time::Instant)>>=const{std::cell::RefCell::new(None)};}
fn edge(p: POINT) -> Option<(String, FileDrop)> {
    let edges = EDGES.lock().unwrap_or_else(PoisonError::into_inner);
    if edges.is_empty() || crate::adapter::locked() || crate::drive::is_on() || crate::shot::busy() {
        return None;
    }
    let mut matches = edges.iter().filter(|(s, ..)| s.drop_here(p));
    let (_, id, send) = matches.next()?;
    matches.next().is_none().then(|| (id.clone(), send.clone()))
}
#[implement(IDropTarget)]
struct Target {
    tell: Listener,
    files: Mutex<Vec<PathBuf>>,
}
impl Target {
    fn held(&self) -> MutexGuard<'_, Vec<PathBuf>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn say(&self, e: Event, at: &POINTL) -> DROPEFFECT {
        let on = ON.load(Ordering::SeqCst);
        let mut p = POINT { x: at.x, y: at.y };
        if on == 0 {
            if e == Event::Leave {
                OFFER.set(None);
                return DROPEFFECT_NONE;
            }
            let Some((id, send)) = edge(p) else {
                OFFER.set(None);
                return DROPEFFECT_NONE;
            };
            if matches!(e, Event::Enter(_)) {
                OFFER.set(Some((id, std::time::Instant::now())));
                return DROPEFFECT_NONE;
            }
            let valid = OFFER.with_borrow(|o| {
                o.as_ref().is_some_and(|(key, start)| key == &id && start.elapsed() >= Duration::from_millis(330))
            });
            if let Event::Drop(paths) = e {
                OFFER.set(None);
                if valid {
                    send(paths)
                }
            }
            return if valid { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        }
        // SAFETY: a live point; it stays as it is when the window is gone.
        let _ = unsafe { ScreenToClient(HWND(on as _), &mut p) };
        (self.tell)(on, e, f64::from(p.x), f64::from(p.y));
        DROPEFFECT_COPY
    }
}
#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let files = data.as_ref().map(files).unwrap_or_default();
        let e = if files.is_empty() { DROPEFFECT_NONE } else { self.say(Event::Enter(files.clone()), at) };
        *self.held() = files;
        // SAFETY: an output of the caller, valid for this call.
        unsafe { *effect = e };
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let e = if self.held().is_empty() { DROPEFFECT_NONE } else { self.say(Event::Over, at) };
        // SAFETY: as above.
        unsafe { *effect = e };
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        if !std::mem::take(&mut *self.held()).is_empty() {
            self.say(Event::Leave, &POINTL::default());
        }
        Ok(())
    }
    fn Drop(
        &self,
        _: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let files = std::mem::take(&mut *self.held());
        let e = if files.is_empty() { DROPEFFECT_NONE } else { self.say(Event::Drop(files), at) };
        // SAFETY: as above.
        unsafe { *effect = e };
        Ok(())
    }
}
fn files(data: &IDataObject) -> Vec<PathBuf> {
    let f = FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    };
    // SAFETY: the data belongs to us until it is released here; every name is asked for with the room it needs.
    unsafe {
        let Ok(mut m) = data.GetData(&f) else { return Vec::new() };
        let drop = HDROP(m.u.hGlobal.0);
        let all = (0..DragQueryFileW(drop, u32::MAX, None).min(1000))
            .map(|i| {
                let mut name = vec![0; DragQueryFileW(drop, i, None) as usize + 1];
                let n = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                PathBuf::from(String::from_utf16_lossy(&name[..n]))
            })
            .collect();
        ReleaseStgMedium(&mut m);
        all
    }
}
fn frame(h: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    // SAFETY: a live output; a window that is gone fails.
    unsafe { GetWindowRect(h, &mut r) }.is_ok().then(|| rect(r))
}
/// The window under the pointer, and whether it is one of ours.
fn under() -> Option<(HWND, POINT, bool)> {
    let (mut p, mut pid) = (POINT::default(), 0);
    // SAFETY: live outputs; handles are only asked about.
    unsafe {
        GetCursorPos(&mut p).ok()?;
        let h = GetAncestor(WindowFromPoint(p), GA_ROOT);
        GetWindowThreadProcessId(h, Some(&mut pid));
        Some((h, p, pid == std::process::id()))
    }
}

/// Listens for the rest of the app's life. While no button is held its thread only asks for that, ten times a second.
pub fn watch(tell: Listener) {
    let _ = std::thread::Builder::new().name("catch".into()).spawn(move || {
        // SAFETY: the window and its target belong to this thread, which never ends.
        let Some(own) = (unsafe {
            OleInitialize(None).ok().and_then(|()| {
                let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
                let h = CreateWindowExW(ex, w!("STATIC"), PCWSTR::null(), WS_POPUP, 0, 0, 1, 1, None, None, None, None);
                let h = h.ok()?;
                // Not quite clear, or the pointer would go through.
                SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA).ok()?;
                let target: IDropTarget = Target { tell, files: Mutex::default() }.into();
                RegisterDragDrop(h, &target).ok()?;
                Some(h)
            })
        }) else {
            return;
        };
        loop {
            std::thread::sleep(Duration::from_millis(100));
            if !crate::overlay::pressed() {
                crate::overlay::pump();
                continue;
            }
            // Pressed in a window of ours it is a click, a slider or a selection.
            let foreign = under().is_some_and(|(.., ours)| !ours);
            carry(own, foreign);
        }
    });
}
fn carry(own: HWND, foreign: bool) {
    let mut lies = false;
    while crate::overlay::pressed() {
        crate::overlay::pump();
        if !foreign && !CARRIES.load(Ordering::SeqCst) {
            continue;
        }
        let Some((h, p, ours)) = under() else { continue };
        if h == own && ON.load(Ordering::SeqCst) == 0 {
            if edge(p).is_some() {
                continue;
            }
            hide(own);
            lies = false;
        } else if foreign && !ours && edge(p).is_some() {
            ON.store(0, Ordering::SeqCst);
            // SAFETY: one physical pixel at the current outside seam, no activation.
            let _ = unsafe { SetWindowPos(own, Some(HWND_TOPMOST), p.x, p.y, 1, 1, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
            lies = true;
        } else if h == own {
            // Still over the window it lies on?
            let on = HWND(ON.load(Ordering::SeqCst) as _);
            let (x, y) = (f64::from(p.x), f64::from(p.y));
            if frame(on).is_some_and(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h) {
                continue;
            }
            hide(own);
            lies = false;
        } else if ours {
            let Some(r) = frame(h) else { continue };
            ON.store(h.0 as isize, Ordering::SeqCst);
            let [x, y, w, t] = [r.x, r.y, r.w, r.h].map(|v| v as i32);
            // SAFETY: our own window; neither the focus nor any other window changes.
            let _ = unsafe { SetWindowPos(own, Some(HWND_TOPMOST), x, y, w, t, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
            lies = true;
        } else if lies {
            hide(own);
            lies = false;
        }
    }
    // What was let go arrives now.
    for _ in 0..12 {
        crate::overlay::pump();
    }
    hide(own);
}
fn hide(own: HWND) {
    // SAFETY: our own window.
    let _ = unsafe { ShowWindow(own, SW_HIDE) };
}

//! Which window of which app lies on top. macOS ties that to the app that has the keyboard; the window server itself does
//! not, and it takes the same requests the Dock and the window switcher send. They are looked for by name, so that a
//! system without them only loses this.

use crate::windows::{number_of, numbers_of, on_screen};
use objc2_core_foundation::{CFArray, CFNumber, CFRetained};
use ol_core::window::Rect;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock, PoisonError};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Psn {
    high: u32,
    low: u32,
}
type PsnOf = unsafe extern "C" fn(i32, *mut Psn) -> i32;
type SetFront = unsafe extern "C" fn(*mut Psn, u32, u32) -> i32;
type Connection = unsafe extern "C" fn() -> i32;
type SpacesOf = unsafe extern "C" fn(i32, i32, &CFArray<CFNumber>) -> *mut CFArray<CFNumber>;
type ToAll = unsafe extern "C" fn(i32, i32) -> i32;
type ToOne = unsafe extern "C" fn(i32, i32, u64) -> i32;
/// What the Dock calls for "Assign To: All Desktops" in the menu of an app.
struct Desktops {
    me: Connection,
    of: SpacesOf,
    all: ToAll,
    one: ToOne,
}
struct Api {
    psn: PsnOf,
    front: SetFront,
}
unsafe extern "C" {
    fn dlopen(path: *const c_char, how: c_int) -> *mut c_void;
    fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
}
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: plain look-ups; the types are those every window manager uses since macOS 10.12.
        unsafe {
            let sky = dlopen(c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight".as_ptr(), 2);
            let psn = dlsym(-2isize as *mut c_void, c"GetProcessForPID".as_ptr());
            let front = dlsym(sky, c"_SLPSSetFrontProcessWithOptions".as_ptr());
            if sky.is_null() || psn.is_null() || front.is_null() {
                return None;
            }
            Some(Api {
                psn: std::mem::transmute::<*mut c_void, PsnOf>(psn),
                front: std::mem::transmute::<*mut c_void, SetFront>(front),
            })
        }
    })
    .as_ref()
}

fn desktops() -> Option<&'static Desktops> {
    static API: OnceLock<Option<Desktops>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: plain look-ups; where one is missing nothing is called.
        unsafe {
            let sky = dlopen(c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight".as_ptr(), 2);
            if sky.is_null() {
                return None;
            }
            let find = |name: &std::ffi::CStr| Some(dlsym(sky, name.as_ptr())).filter(|p| !p.is_null());
            Some(Desktops {
                me: std::mem::transmute::<*mut c_void, Connection>(find(c"SLSMainConnectionID")?),
                of: std::mem::transmute::<*mut c_void, SpacesOf>(find(c"SLSCopySpacesForWindows")?),
                all: std::mem::transmute::<*mut c_void, ToAll>(find(c"SLSProcessAssignToAllSpaces")?),
                one: std::mem::transmute::<*mut c_void, ToOne>(find(c"SLSProcessAssignToSpace")?),
            })
        }
    })
    .as_ref()
}
fn spaces_of(d: &Desktops, number: u32) -> Vec<u64> {
    let list = CFArray::from_retained_objects(&[CFNumber::new_i64(i64::from(number))]);
    // SAFETY: a copy of an array of numbers, or null. 7 asks for desktops of every kind.
    let found = unsafe { NonNull::new((d.of)((d.me)(), 7, &list)).map(|p| CFRetained::from_raw(p)) };
    let all = found.map(|l| l.iter().filter_map(|n| n.as_i64()).collect::<Vec<_>>()).unwrap_or_default();
    all.into_iter().filter_map(|n| u64::try_from(n).ok()).collect()
}

/// Whether a window lies on any desktop. What an app only keeps ready, or has closed without letting go of it, lies on none.
/// Where macOS cannot be asked, it counts as if it did.
pub(crate) fn on_a_desktop(number: u32) -> bool {
    desktops().is_none_or(|d| !spaces_of(d, number).is_empty())
}
/// For tests: the desktop that is seen now, and the desktops an app has windows on.
#[cfg(feature = "probe")]
pub fn desktop_now() -> u64 {
    type Active = unsafe extern "C" fn(i32) -> u64;
    let Some(d) = desktops() else { return 0 };
    // SAFETY: a plain look-up in a library that is loaded, and a question with a number for its answer.
    unsafe {
        let sky = dlopen(c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight".as_ptr(), 2);
        let f = dlsym(sky, c"SLSGetActiveSpace".as_ptr());
        if f.is_null() {
            return 0;
        }
        std::mem::transmute::<*mut c_void, Active>(f)((d.me)())
    }
}
#[cfg(feature = "probe")]
pub fn desktops_of(pid: i32) -> Vec<Vec<u64>> {
    let Some(d) = desktops() else { return Vec::new() };
    numbers_of(pid).into_iter().map(|n| spaces_of(d, n)).filter(|s| !s.is_empty()).collect()
}
/// Apps that are on all desktops because of us, with the desktop they came from.
static GUESTS: Mutex<Option<HashMap<i32, u64>>> = Mutex::new(None);

/// Puts the windows of an app on every desktop, so that its card is there wherever the person goes. macOS knows this only
/// for a whole app, and afterwards all its windows are on one desktop again: an app whose windows lie on several is left
/// alone. Full screen of another app takes no foreign windows, whatever is asked for.
pub fn join(pid: i32) -> bool {
    let Some(d) = desktops() else { return false };
    let mut guests = GUESTS.lock().unwrap_or_else(PoisonError::into_inner);
    let guests = guests.get_or_insert_default();
    if guests.contains_key(&pid) {
        return true;
    }
    let mut on: Vec<Vec<u64>> = numbers_of(pid).into_iter().map(|n| spaces_of(d, n)).collect();
    on.retain(|s| !s.is_empty());
    let home = match on.first().map(Vec::as_slice) {
        Some([one]) if on.iter().all(|s| s.as_slice() == [*one]) => *one,
        // The person has it on all desktops anyway.
        Some([_, _, ..]) if on.iter().all(|s| s.len() > 1) => return true,
        _ => return false,
    };
    // SAFETY: numbers only.
    let done = unsafe { (d.all)((d.me)(), pid) } == 0;
    if done {
        guests.insert(pid, home);
    }
    done
}
/// Back to the desktop it came from, and free to be put on any other.
pub fn leave(pid: i32) {
    let home = GUESTS.lock().unwrap_or_else(PoisonError::into_inner).as_mut().and_then(|g| g.remove(&pid));
    let Some(d) = desktops() else { return };
    // SAFETY: numbers only. Nought takes the binding away and leaves the windows where they are.
    unsafe {
        match home {
            Some(home) => {
                (d.one)((d.me)(), pid, home);
                (d.one)((d.me)(), pid, 0);
            }
            // Left over from a run that ended with the card out.
            None if numbers_of(pid).into_iter().any(|n| spaces_of(d, n).len() > 1) && !is_bound(pid) => {
                (d.one)((d.me)(), pid, 0);
            }
            None => {}
        }
    }
}
/// Whether the person has given the app a desktop, or all of them, in the menu of the Dock.
fn is_bound(pid: i32) -> bool {
    use objc2::AnyThread;
    let Some(id) = objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
        .and_then(|a| a.bundleIdentifier())
    else {
        return true;
    };
    let spaces = objc2_foundation::NSUserDefaults::initWithSuiteName(
        objc2_foundation::NSUserDefaults::alloc(),
        Some(&objc2_foundation::NSString::from_str("com.apple.spaces")),
    );
    let all = spaces.and_then(|d| d.dictionaryForKey(&objc2_foundation::NSString::from_str("app-bindings")));
    all.is_some_and(|b| b.allKeys().iter().any(|k| k.to_string().eq_ignore_ascii_case(&id.to_string())))
}

/// Gives an app the front with one of its windows. Its other windows stay where they are, and so does this one: only what
/// is raised as well comes before the others.
fn front(pid: i32, number: u32) -> Option<()> {
    let api = api()?;
    let mut psn = Psn::default();
    // SAFETY: a live process number.
    unsafe { ((api.psn)(pid, &mut psn) == 0 && (api.front)(&mut psn, number, 0x200) == 0).then_some(()) }
}

/// Before an app is hidden: whoever has a window on the desktop that is seen comes to the front, and on an empty one the
/// Finder, without any of its windows. When macOS chooses by itself it takes the app that was used before, wherever that is,
/// and the person along with it.
pub fn make_way(pid: i32) {
    use objc2_app_kit::NSWorkspace;
    let is_front =
        || NSWorkspace::sharedWorkspace().frontmostApplication().is_some_and(|a| a.processIdentifier() == pid);
    if !is_front() {
        return;
    }
    let own = i32::try_from(std::process::id()).unwrap_or(-1);
    let next = on_screen(true).into_iter().find(|(p, r)| *p != own && *p != pid && r.w > 60.0 && r.h > 60.0);
    let done = match next {
        Some((p, r)) => front(p, number_of(p, &r).unwrap_or(0)),
        None => crate::finder::pid().and_then(|p| front_alone(p)),
    };
    let start = std::time::Instant::now();
    while done.is_some() && is_front() && start.elapsed().as_millis() < 300 {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
/// The app gets the keyboard, and its windows stay where they are.
fn front_alone(pid: i32) -> Option<()> {
    const NO_WINDOWS: u32 = 0x400;
    let api = api()?;
    let mut psn = Psn::default();
    // SAFETY: a live process number.
    unsafe { ((api.psn)(pid, &mut psn) == 0 && (api.front)(&mut psn, 0, NO_WINDOWS) == 0).then_some(()) }
}

/// Some apps, and macOS on every desktop but the first, hang small windows of their own into the title bar of a window.
/// They belong to it.
pub(crate) fn is_part(r: &Rect, of: &Rect) -> bool {
    let inside = r.x >= of.x && r.y >= of.y && r.x + r.w <= of.x + of.w && r.y + r.h <= of.y + of.h;
    inside && r.w * r.h < of.w * of.h * 0.05
}
/// Whether nothing lies over a window.
pub fn on_top(pid: i32, at: &Rect) -> bool {
    let over = |r: &Rect| r.x < at.x + at.w && at.x < r.x + r.w && r.y < at.y + at.h && at.y < r.y + r.h;
    let all = on_screen(true);
    let first = all.iter().find(|(p, r)| over(r) && !(*p == pid && is_part(r, at)));
    first.is_some_and(|(p, r)| *p == pid && r.distance(at) <= 3.0)
}
/// Puts a window over all others while the app that has the keyboard keeps it. `raise` asks the app of the window.
pub fn lift(pid: i32, at: &Rect, keeper: i32, raise: impl Fn()) -> bool {
    #[cfg(feature = "probe")]
    let told = |what: &str| {
        let top: Vec<_> = on_screen(true).into_iter().take(4).map(|(p, r)| (p, r.x, r.y, r.w, r.h)).collect();
        eprintln!("lift {pid} keeper {keeper}: {what}; {top:?}");
    };
    #[cfg(not(feature = "probe"))]
    let told = |_: &str| {};
    let Some(ours) = number_of(pid, at) else {
        told("no number");
        return false;
    };
    let own = on_screen(true).into_iter().find(|(p, _)| *p == keeper);
    // On an empty desktop the app in front has no window; it gets the keyboard back as an app.
    let theirs = own.and_then(|(p, r)| number_of(p, &r)).unwrap_or(0);
    raise();
    if on_top(pid, at) {
        return true;
    }
    let up = front(pid, ours).is_some();
    raise();
    // It takes a moment until the window is there; the keyboard may only go back then.
    let start = std::time::Instant::now();
    while !on_top(pid, at) && start.elapsed().as_millis() < 250 {
        std::thread::sleep(std::time::Duration::from_millis(4));
        raise();
    }
    told("before the keyboard goes back");
    let _ = front(keeper, theirs);
    told("after");
    up && on_top(pid, at)
}

/// The app that has the keyboard. That may be this program, with one of its ordinary windows; its panels take the keyboard
/// while the app of the person keeps its place.
pub fn keeper() -> Option<i32> {
    let own = i32::try_from(std::process::id()).unwrap_or(-1);
    // Which of our windows has the keys does not tell: that may be the handle of the card.
    let active = crate::displays::on_main(|m| objc2_app_kit::NSApplication::sharedApplication(m).isActive());
    let ours = active.unwrap_or(false) && on_screen(true).first().is_some_and(|(p, _)| *p == own);
    if ours {
        return Some(own);
    }
    crate::windows::front_pid(own)
}

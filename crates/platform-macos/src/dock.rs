//! A Dock without a background and with icons in one colour.
//!
//! macOS offers no way to recolour its own Dock. This one shows the same items, read through Accessibility from the
//! system Dock, and passes every click back to it, so order, badges and running marks are always the real ones.

use crate::ax::Element;
use crate::displays::{on_main, to_appkit};
use crate::panel::{animate, reduced};
use crate::tint::{apply, Look};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSEvent, NSFont, NSGraphicsContext, NSImage,
    NSMenu, NSMenuItem, NSPanel, NSResponder, NSRunningApplication, NSScreen, NSTrackingArea, NSTrackingAreaOptions,
    NSView, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString, NSURL};
use objc2_quartz_core::{CALayer, CATextLayer, CATransaction};
use ol_core::window::Rect;
use ol_core::{AppError, AppResult, ErrorCode};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Bottom,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub bottom: bool,
    pub look: Look,
    /// Slides away when the pointer leaves, and never takes room from windows.
    pub auto_hide: bool,
    pub reduce_motion: bool,
}

/// The user picked "Slide Over" for this app identifier.
pub type FloatListener = Arc<dyn Fn(String) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    App,
    /// A folder or file next to the trash.
    Place,
    Trash,
    Window,
    Separator,
}

#[derive(Clone)]
struct Item {
    source: Element,
    kind: Kind,
    name: String,
    path: Option<String>,
    app_id: Option<String>,
    running: bool,
    badge: Option<String>,
    icon: Option<Picture>,
}

#[derive(Clone)]
struct Picture(CFRetained<CGImage>);
// SAFETY: a CGImage is immutable once made.
unsafe impl Send for Picture {}

fn system_dock() -> AppResult<Element> {
    let id = NSString::from_str("com.apple.dock");
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).firstObject();
    let app = running.ok_or_else(|| AppError::new(ErrorCode::NotFound, "macOS Dock을 찾을 수 없습니다."))?;
    let root = Element::app(app.processIdentifier());
    let lists = root.elements("AXChildren")?;
    lists
        .into_iter()
        .find(|e| e.string("AXRole").as_deref() == Some("AXList"))
        .ok_or_else(|| AppError::internal("Dock 항목을 읽지 못했습니다."))
}

fn path_of(url: &str) -> Option<String> {
    NSURL::URLWithString(&NSString::from_str(url))?.path().map(|p| p.to_string())
}

fn read_items() -> AppResult<Vec<Item>> {
    let mut out: Vec<Item> = Vec::new();
    for e in system_dock()?.elements("AXChildren")? {
        let kind = match e.string("AXSubrole").unwrap_or_default().as_str() {
            "AXApplicationDockItem" | "AXProcessSwitcherDockItem" => Kind::App,
            "AXTrashDockItem" => Kind::Trash,
            "AXMinimizedWindowDockItem" => Kind::Window,
            "AXSeparatorDockItem" => Kind::Separator,
            "AXFolderDockItem" | "AXFileDockItem" | "AXURLDockItem" => Kind::Place,
            _ => continue,
        };
        // Two lines in a row, or one at the start, would only be a gap.
        if kind == Kind::Separator && out.last().is_none_or(|l| l.kind == Kind::Separator) {
            continue;
        }
        let path = e.url("AXURL").as_deref().and_then(path_of);
        let app_id = path.as_deref().filter(|_| kind == Kind::App).and_then(|p| {
            objc2_foundation::NSBundle::bundleWithPath(&NSString::from_str(p))?
                .bundleIdentifier()
                .map(|s| s.to_string())
        });
        out.push(Item {
            kind,
            name: e.string("AXTitle").unwrap_or_default(),
            path,
            app_id,
            running: e.flag("AXIsApplicationRunning").unwrap_or(false),
            badge: e.string("AXStatusLabel").filter(|b| !b.is_empty()),
            icon: None,
            source: e,
        });
    }
    Ok(out)
}

type Cache = HashMap<(String, Look, u32), Picture>;
static ICONS: Mutex<Option<Cache>> = Mutex::new(None);

fn picture(item: &Item, look: Look, px: u32) -> Option<Picture> {
    let key = match item.kind {
        Kind::Separator => return None,
        Kind::Trash => "trash".to_owned(),
        Kind::Window => "window".to_owned(),
        _ => item.path.clone()?,
    };
    let full = item.kind == Kind::Trash && trash_has_items();
    let key = (if full { "trash-full".to_owned() } else { key }, look, px);
    let mut cache = ICONS.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = cache.get_or_insert_default();
    if let Some(p) = cache.get(&key) {
        return Some(p.clone());
    }
    let image = match item.kind {
        Kind::Trash => NSImage::imageNamed(&NSString::from_str(if full { "NSTrashFull" } else { "NSTrashEmpty" }))?,
        Kind::Window => NSImage::imageNamed(&NSString::from_str("NSMultipleDocuments"))?,
        _ => NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(item.path.as_deref()?)),
    };
    let made = render(&image, look, px)?;
    cache.insert(key, made.clone());
    Some(made)
}

/// The mark of an installed app without its tile, in white.
pub(crate) fn mark_of(app_id: &str, px: u32) -> Option<objc2::rc::Retained<NSImage>> {
    let space = NSWorkspace::sharedWorkspace();
    let url = space.URLForApplicationWithBundleIdentifier(&NSString::from_str(app_id))?;
    let path = url.path()?;
    let icon = space.iconForFile(&path);
    let made = render(&icon, Look::Marks([255, 255, 255]), px)?;
    let side = f64::from(px) / 2.0;
    Some(NSImage::initWithCGImage_size(NSImage::alloc(), &made.0, NSSize::new(side, side)))
}

/// Only whether there is anything, never what.
fn trash_has_items() -> bool {
    let Some(home) = std::env::var_os("HOME") else { return false };
    std::fs::read_dir(std::path::Path::new(&home).join(".Trash"))
        .is_ok_and(|d| d.flatten().any(|e| e.file_name() != ".DS_Store"))
}

fn render(image: &NSImage, look: Look, px: u32) -> Option<Picture> {
    let side = isize::try_from(px).ok()?;
    // SAFETY: null planes let the bitmap allocate its own storage for the stated 8-bit RGBA layout.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), side, side, 8, 4, true, false, NSDeviceRGBColorSpace, side * 4, 32,
        )
    }?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    image.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(f64::from(px), f64::from(px))));
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    let side = px as usize;
    let data = bitmap.bitmapData();
    if data.is_null() {
        return None;
    }
    // SAFETY: the bitmap owns exactly side * side * 4 bytes in the layout asked for above, and nobody else has it.
    apply(unsafe { std::slice::from_raw_parts_mut(data, side * side * 4) }, side, look);
    bitmap.CGImage().map(|i| Picture(i.into()))
}

// ---- the panel ------------------------------------------------------------------------------------------------------

/// Lengths along the Dock and across it, before they are turned to its side of the screen.
#[derive(Debug, Clone, PartialEq)]
struct Plan {
    size: f64,
    /// Start of every item along the Dock.
    starts: Vec<f64>,
    length: f64,
}

const PAD: f64 = 8.0;
/// Room beside the icons for the name of the one under the pointer.
const LABEL: f64 = 260.0;

/// Icons shrink together when they would not fit on the screen, as in the system Dock.
fn plan(gaps: &[bool], wanted: f64, room: f64) -> Plan {
    let count = gaps.iter().filter(|g| !**g).count() as f64;
    let lines = gaps.iter().filter(|g| **g).count() as f64;
    let size = wanted.min((room - 2.0 * PAD - lines * 14.0) / count.max(1.0)).max(16.0);
    let mut at = PAD;
    let starts = gaps
        .iter()
        .map(|gap| {
            let start = at;
            at += if *gap { 14.0 } else { size };
            start
        })
        .collect();
    Plan { size, starts, length: at + PAD }
}

struct Bar {
    panel: Retained<NSPanel>,
    view: Retained<BarView>,
    items: Vec<Item>,
    icons: Vec<Retained<CALayer>>,
    label: Retained<CALayer>,
    text: Retained<CATextLayer>,
    plan: Plan,
    side: Side,
    style: Style,
    home: NSRect,
    listener: FloatListener,
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
    static HOVER: Cell<Option<usize>> = const { Cell::new(None) };
    static OUT: Cell<bool> = const { Cell::new(false) };
    static MENU_OPEN: Cell<bool> = const { Cell::new(false) };
}
/// Raised with every show and hide, so a late timer of an older one does nothing.
static TURN: AtomicU64 = AtomicU64::new(0);

struct NoState;

define_class!(
    // SAFETY: NSView is meant to be subclassed; the class adds no Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = NoState]
    struct BarView;

    impl BarView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, e: &NSEvent) {
            hover(self.item_at(e));
        }
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, e: &NSEvent) {
            TURN.fetch_add(1, Ordering::Relaxed);
            hover(self.item_at(e));
        }
        #[unsafe(method(mouseExited:))]
        fn exited(&self, _e: &NSEvent) {
            hover(None);
            leave_soon();
        }
        #[unsafe(method(mouseUp:))]
        fn up(&self, e: &NSEvent) {
            if let Some(i) = self.item_at(e) {
                let aside = e.modifierFlags().contains(objc2_app_kit::NSEventModifierFlags::Option);
                choose(i, if aside { FLOAT } else { OPEN });
            }
        }
        #[unsafe(method(rightMouseDown:))]
        fn right(&self, e: &NSEvent) {
            if let Some(i) = self.item_at(e) {
                self.menu(i, e);
            }
        }
        #[unsafe(method(picked:))]
        fn picked(&self, m: &NSMenuItem) {
            // The tag holds the item and what to do with it.
            let tag = m.tag();
            choose((tag / 10) as usize, tag % 10);
        }
    }
);

const OPEN: isize = 0;
const FLOAT: isize = 1;
const HIDE: isize = 2;
const QUIT: isize = 3;
const REVEAL: isize = 4;

impl BarView {
    fn item_at(&self, e: &NSEvent) -> Option<usize> {
        let p = self.convertPoint_fromView(e.locationInWindow(), None);
        BAR.with_borrow(|b| {
            let b = b.as_ref()?;
            let h = self.bounds().size.height;
            let along = if b.side == Side::Bottom { p.x } else { h - p.y };
            let i = b.plan.starts.iter().rposition(|s| along >= *s)?;
            (b.items[i].kind != Kind::Separator && along < b.plan.starts[i] + b.plan.size).then_some(i)
        })
    }

    fn menu(&self, i: usize, e: &NSEvent) {
        let Some((kind, running, floats, has_path)) = BAR.with_borrow(|b| {
            let it = b.as_ref()?.items.get(i)?;
            Some((it.kind, it.running, it.app_id.is_some(), it.path.is_some()))
        }) else {
            return;
        };
        let menu = NSMenu::new(self.mtm());
        let add = |title: &str, what: isize| {
            // SAFETY: the action exists above and takes the sender.
            let m = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(self.mtm()),
                    &NSString::from_str(title),
                    Some(sel!(picked:)),
                    &NSString::from_str(""),
                )
            };
            // SAFETY: the view outlives its open menu.
            unsafe { m.setTarget(Some(self)) };
            m.setTag(i as isize * 10 + what);
            menu.addItem(&m);
        };
        add("열기", OPEN);
        if kind == Kind::App {
            if floats {
                add("Slide Over로 열기", FLOAT);
            }
            if has_path {
                add("Finder에서 보기", REVEAL);
            }
            if running {
                menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
                add("가리기", HIDE);
                add("종료", QUIT);
            }
        }
        MENU_OPEN.with(|m| m.set(true));
        NSMenu::popUpContextMenu_withEvent_forView(&menu, e, self);
        MENU_OPEN.with(|m| m.set(false));
        leave_soon();
    }
}

fn choose(i: usize, what: isize) {
    let Some((item, listener)) =
        BAR.with_borrow(|b| b.as_ref().and_then(|b| Some((b.items.get(i)?.clone(), b.listener.clone()))))
    else {
        return;
    };
    if let Some(l) = BAR.with_borrow(|b| b.as_ref().and_then(|b| b.icons.get(i).cloned())) {
        // A short dip says the click arrived, even when the app takes its time.
        l.setOpacity(0.45);
        after(140, move || l.setOpacity(1.0));
    }
    let done = item.clone();
    std::thread::spawn(move || act(&item, what, &listener));
    if what != HIDE && done.kind != Kind::Separator {
        after(180, leave_soon);
    }
}

fn act(item: &Item, what: isize, listener: &FloatListener) {
    let app = || {
        let id = NSString::from_str(item.app_id.as_deref()?);
        NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).firstObject()
    };
    match what {
        FLOAT => {
            if let Some(id) = &item.app_id {
                listener(id.clone());
            }
        }
        HIDE => {
            app().map(|a| a.hide());
        }
        QUIT => {
            // The app's own quit: it may still ask about unsaved work.
            app().map(|a| a.terminate());
        }
        REVEAL => {
            if let Some(p) = &item.path {
                let url = NSURL::fileURLWithPath(&NSString::from_str(p));
                NSWorkspace::sharedWorkspace()
                    .activateFileViewerSelectingURLs(&objc2_foundation::NSArray::from_retained_slice(&[url]));
            }
        }
        _ => open(item),
    }
}

// ---- the same items for the Dock with widgets -------------------------------------------------------------------

/// One entry of the system Dock, without its picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub kind: &'static str,
    pub name: String,
    pub app_id: Option<String>,
    pub running: bool,
    pub badge: Option<String>,
}
static LISTED: Mutex<Vec<Item>> = Mutex::new(Vec::new());

/// What the system Dock holds now, in its order. Not for the main thread.
pub fn list() -> AppResult<Vec<Entry>> {
    let items = read_items()?;
    let out = items
        .iter()
        .map(|i| Entry {
            kind: match i.kind {
                Kind::App => "app",
                Kind::Place => "place",
                Kind::Trash => "trash",
                Kind::Window => "window",
                Kind::Separator => "line",
            },
            name: i.name.clone(),
            app_id: i.app_id.clone(),
            running: i.running,
            badge: i.badge.clone(),
        })
        .collect();
    *LISTED.lock().unwrap_or_else(PoisonError::into_inner) = items;
    Ok(out)
}

pub fn app_at(at: usize) -> Option<String> {
    LISTED.lock().unwrap_or_else(PoisonError::into_inner).get(at)?.app_id.clone()
}

/// PNG of an entry's picture in its own colours, by its place in the last list.
pub fn picture_of(at: usize, px: u32) -> Option<Vec<u8>> {
    let item = LISTED.lock().unwrap_or_else(PoisonError::into_inner).get(at).cloned()?;
    let p = picture(&item, Look::Original, px)?;
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &p.0);
    // SAFETY: no properties are passed.
    let data = unsafe {
        rep.representationUsingType_properties(
            objc2_app_kit::NSBitmapImageFileType::PNG,
            &objc2_foundation::NSDictionary::new(),
        )
    }?;
    Some(data.to_vec())
}

/// Does what the user picked for an entry. The name must still match, so a changed Dock never opens the wrong thing.
pub fn press(at: usize, name: &str, what: &str, listener: &FloatListener) -> AppResult<()> {
    let item = LISTED.lock().unwrap_or_else(PoisonError::into_inner).get(at).cloned();
    let item = item
        .filter(|i| i.name == name && i.kind != Kind::Separator)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "Dock이 바뀌었습니다. 다시 누르세요."))?;
    let what = match what {
        "open" => OPEN,
        "float" => FLOAT,
        "hide" => HIDE,
        "quit" => QUIT,
        "reveal" => REVEAL,
        _ => return Err(AppError::invalid("사용할 수 없는 기능입니다.")),
    };
    act(&item, what, listener);
    Ok(())
}

struct MenuState {
    at: usize,
    name: String,
    listener: FloatListener,
}
define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class adds no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = MenuState]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(picked:))]
        fn picked(&self, m: &NSMenuItem) {
            let s = self.ivars();
            let (at, name, listener) = (s.at, s.name.clone(), s.listener.clone());
            let what = ["open", "float", "hide", "quit", "reveal"].get(m.tag() as usize).copied().unwrap_or("open");
            std::thread::spawn(move || press(at, &name, what, &listener));
        }
    }
);

/// Whether something of the Dock is in use, so that it must not go away.
pub fn menu_open() -> bool {
    MENU_OPEN.get() || is_held(HELD.load(Ordering::Relaxed), NSEvent::pressedMouseButtons())
}
/// Something of the Dock is being dragged. It counts only while the button is down, so nothing can leave it held.
pub fn hold(on: bool) {
    HELD.store(on, Ordering::Relaxed);
}
static HELD: AtomicBool = AtomicBool::new(false);
fn is_held(held: bool, buttons: usize) -> bool {
    held && buttons & 1 == 1
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class adds no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<Option<usize>>]
    struct Choice;

    impl Choice {
        #[unsafe(method(chosen:))]
        fn chosen(&self, m: &NSMenuItem) {
            self.ivars().set(usize::try_from(m.tag()).ok());
        }
    }
);
/// A small menu at the pointer. Answers which line was picked, once it has closed.
pub fn choice(m: MainThreadMarker, titles: &[&str]) -> Option<usize> {
    let target = Choice::alloc(m).set_ivars(Cell::new(None));
    // SAFETY: NSObject's plain initialiser.
    let target: Retained<Choice> = unsafe { msg_send![super(target), init] };
    let menu = NSMenu::new(m);
    for (i, title) in titles.iter().enumerate() {
        // SAFETY: the action exists above and takes the sender.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(m),
                &NSString::from_str(title),
                Some(sel!(chosen:)),
                &NSString::from_str(""),
            )
        };
        // SAFETY: the target outlives the open menu, which is all the time the item is used.
        unsafe { item.setTarget(Some(&target)) };
        item.setTag(i as isize);
        menu.addItem(&item);
    }
    MENU_OPEN.set(true);
    menu.popUpMenuPositioningItem_atLocation_inView(None, NSEvent::mouseLocation(), None);
    MENU_OPEN.set(false);
    target.ivars().get()
}

/// The menu of an entry, at the pointer. Returns when it has closed again.
pub fn menu(m: MainThreadMarker, at: usize, listener: FloatListener) {
    let Some(item) = LISTED.lock().unwrap_or_else(PoisonError::into_inner).get(at).cloned() else { return };
    let target = MenuTarget::alloc(m).set_ivars(MenuState { at, name: item.name.clone(), listener });
    // SAFETY: NSObject's plain initialiser.
    let target: Retained<MenuTarget> = unsafe { msg_send![super(target), init] };
    let menu = NSMenu::new(m);
    let add = |title: &str, what: isize| {
        // SAFETY: the action exists above and takes the sender.
        let i = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(m),
                &NSString::from_str(title),
                Some(sel!(picked:)),
                &NSString::from_str(""),
            )
        };
        // SAFETY: the target outlives the open menu, which is all the time the item is used.
        unsafe { i.setTarget(Some(&target)) };
        i.setTag(what);
        menu.addItem(&i);
    };
    add("열기", OPEN);
    if item.kind == Kind::App {
        add("Slide Over로 열기", FLOAT);
        add("Finder에서 보기", REVEAL);
        if item.running {
            menu.addItem(&NSMenuItem::separatorItem(m));
            add("가리기", HIDE);
            add("종료", QUIT);
        }
    }
    MENU_OPEN.set(true);
    menu.popUpMenuPositioningItem_atLocation_inView(None, NSEvent::mouseLocation(), None);
    MENU_OPEN.set(false);
}

/// Called whenever apps come, go or change places.
pub fn on_change(f: Arc<dyn Fn() + Send + Sync>) {
    *CHANGED.lock().unwrap_or_else(PoisonError::into_inner) = Some(f);
    watch();
}
pub fn off_change() {
    *CHANGED.lock().unwrap_or_else(PoisonError::into_inner) = None;
}
static CHANGED: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);

fn open(item: &Item) {
    // A stack would unfold from the hidden system Dock, so folders open in Finder instead.
    if let (Kind::Place, Some(p)) = (item.kind, &item.path) {
        NSWorkspace::sharedWorkspace().openURL(&NSURL::fileURLWithPath(&NSString::from_str(p)));
        return;
    }
    if item.source.press("AXPress").is_err() {
        if let Some(id) = &item.app_id {
            let _ = crate::apps::launch(id, true);
        }
    }
}

fn after(ms: u64, work: impl FnOnce() + 'static) {
    struct Local<T>(T);
    // SAFETY: made and used on the main thread only: this is called there and the queue is the main one.
    unsafe impl<T> Send for Local<T> {}
    let work = Local(work);
    let when = DispatchTime::try_from(Duration::from_millis(ms)).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || {
        let work = work;
        (work.0)();
    });
}

/// The pointer has left; unless it comes back or a menu is open, the Dock goes too.
fn leave_soon() {
    let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
    after(260, move || {
        if TURN.load(Ordering::Relaxed) == turn && !MENU_OPEN.with(Cell::get) && !pointer_inside() {
            slide(false);
        }
    });
}

fn pointer_inside() -> bool {
    let p = NSEvent::mouseLocation();
    BAR.with_borrow(|b| {
        b.as_ref().is_some_and(|b| {
            let r = strip_of(b);
            p.x >= r.origin.x - 2.0
                && p.x <= r.origin.x + r.size.width + 2.0
                && p.y >= r.origin.y - 2.0
                && p.y <= r.origin.y + r.size.height + 2.0
        })
    })
}

/// The part with the icons, in screen coordinates.
fn strip_of(b: &Bar) -> NSRect {
    let (h, across) = (b.home, b.plan.size + PAD);
    match b.side {
        Side::Left => NSRect::new(h.origin, NSSize::new(across, h.size.height)),
        Side::Right => NSRect::new(
            NSPoint::new(h.origin.x + h.size.width - across, h.origin.y),
            NSSize::new(across, h.size.height),
        ),
        Side::Bottom => NSRect::new(h.origin, NSSize::new(h.size.width, across)),
    }
}

fn hover(i: Option<usize>) {
    let before = HOVER.with(|h| h.replace(i));
    if before == i {
        return;
    }
    BAR.with_borrow(|b| {
        let Some(b) = b else { return };
        CATransaction::begin();
        CATransaction::setAnimationDuration(0.12);
        for (at, big) in [(before, false), (i, true)] {
            if let Some(l) = at.and_then(|i| b.icons.get(i)) {
                let k = if big && !reduced(b.style.reduce_motion) { 1.12 } else { 1.0 };
                l.setAffineTransform(objc2_core_foundation::CGAffineTransform {
                    a: k,
                    b: 0.0,
                    c: 0.0,
                    d: k,
                    tx: 0.0,
                    ty: 0.0,
                });
            }
        }
        CATransaction::commit();
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        if let Some(i) = i {
            let name = b.items[i].name.as_str();
            // SAFETY: the layer takes any string object.
            unsafe { b.text.setString(Some(&NSString::from_str(name))) };
            let width = (text_width(name) + 22.0).min(LABEL - 16.0);
            let h = b.view.bounds().size.height;
            let middle = b.plan.starts[i] + b.plan.size / 2.0;
            let gap = b.plan.size + PAD + 6.0;
            let frame = match b.side {
                Side::Left => CGRect::new(CGPoint::new(gap, h - middle - 13.0), CGSize::new(width, 26.0)),
                Side::Right => CGRect::new(
                    CGPoint::new(b.view.bounds().size.width - gap - width, h - middle - 13.0),
                    CGSize::new(width, 26.0),
                ),
                Side::Bottom => CGRect::new(CGPoint::new(middle - width / 2.0, gap), CGSize::new(width, 26.0)),
            };
            b.label.setFrame(frame);
            b.text.setFrame(CGRect::new(CGPoint::new(11.0, 4.0), CGSize::new(width - 22.0, 18.0)));
        }
        b.label.setHidden(i.is_none());
        CATransaction::commit();
    });
}

fn text_width(s: &str) -> f64 {
    // Hangul and other wide letters take the full em, the rest a little over half.
    s.chars().map(|c| if c as u32 >= 0x1100 { 13.0 } else { 7.6 }).sum()
}

fn slide(out: bool) {
    TURN.fetch_add(1, Ordering::Relaxed);
    let Some((panel, home, side, style)) =
        BAR.with_borrow(|b| b.as_ref().map(|b| (b.panel.clone(), b.home, b.side, b.style)))
    else {
        return;
    };
    if !out && !style.auto_hide {
        return;
    }
    OUT.with(|o| o.set(out));
    let reduce = reduced(style.reduce_motion);
    let mut away = home;
    if !reduce {
        match side {
            Side::Left => away.origin.x -= home.size.width,
            Side::Right => away.origin.x += home.size.width,
            Side::Bottom => away.origin.y -= home.size.height,
        }
    }
    if out {
        if !panel.isVisible() {
            panel.setFrame_display(away, false);
            panel.setAlphaValue(if reduce { 0.0 } else { 1.0 });
        }
        panel.orderFrontRegardless();
        animate(&panel, home, 1.0, if reduce { 0.08 } else { 0.2 }, [0.2, 0.78, 0.2, 1.0], || {});
        // A pointer that only brushed the edge never enters the icons, so its leaving is not reported either.
        after(700, || {
            if OUT.with(Cell::get) && !pointer_inside() && !MENU_OPEN.with(Cell::get) {
                slide(false);
            }
        });
    } else if panel.isVisible() {
        let p = panel.clone();
        let alpha = if reduce { 0.0 } else { 1.0 };
        animate(&panel, away, alpha, if reduce { 0.06 } else { 0.16 }, [0.4, 0.0, 1.0, 1.0], move || {
            if !OUT.with(Cell::get) {
                p.orderOut(None);
            }
        });
    }
}

fn layer(frame: CGRect) -> Retained<CALayer> {
    let l = CALayer::new();
    l.setFrame(frame);
    l
}

/// Reads the system Dock again and lays the icons out. Takes some tens of milliseconds, so never on the main thread.
fn refresh(style: Style, listener: &FloatListener) -> AppResult<()> {
    let (side, tile) = crate::dock_system::place();
    let side = if style.bottom { Side::Bottom } else { side };
    let mut items = read_items()?;
    let gaps: Vec<bool> = items.iter().map(|i| i.kind == Kind::Separator).collect();
    let (screen, scale) = on_main(|m| {
        let s = NSScreen::screens(m).firstObject();
        (s.as_ref().map(|s| s.frame()), s.map_or(2.0, |s| s.backingScaleFactor()))
    })?;
    let screen = screen.ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
    let room = if side == Side::Bottom { screen.size.width } else { screen.size.height - 24.0 };
    let plan = plan(&gaps, tile + 6.0, room);
    let inner = plan.size * 0.86;
    let px = (inner * scale).round() as u32;
    for i in &mut items {
        i.icon = picture(i, style.look, px);
    }
    let listener = listener.clone();
    on_main(move |m| build(m, items, plan, side, style, screen, listener))
}

fn build(
    m: MainThreadMarker,
    items: Vec<Item>,
    plan: Plan,
    side: Side,
    style: Style,
    screen: NSRect,
    listener: FloatListener,
) {
    let across = plan.size + PAD + if side == Side::Bottom { 40.0 } else { LABEL };
    let (w, h) = if side == Side::Bottom { (plan.length, across) } else { (across, plan.length) };
    let x = match side {
        Side::Left => 0.0,
        Side::Right => screen.size.width - w,
        Side::Bottom => (screen.size.width - w) / 2.0,
    };
    let y = if side == Side::Bottom { screen.size.height - h } else { 24.0 + (screen.size.height - 24.0 - h) / 2.0 };
    let home = to_appkit(&Rect::new(x, y, w, h), m);
    let old = BAR.with_borrow_mut(Option::take);
    let (panel, view) = match old {
        Some(b) => (b.panel, b.view),
        None => make(m),
    };
    let out = OUT.with(Cell::get);
    if out || !panel.isVisible() {
        panel.setFrame_display(home, false);
    }
    view.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), home.size));
    for t in view.trackingAreas().iter() {
        view.removeTrackingArea(&t);
    }
    let strip = match side {
        Side::Left => NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(plan.size + PAD, h)),
        Side::Right => NSRect::new(NSPoint::new(w - plan.size - PAD, 0.0), NSSize::new(plan.size + PAD, h)),
        Side::Bottom => NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, plan.size + PAD)),
    };
    // SAFETY: the owner is the view itself, which removes the area before it goes.
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            strip,
            NSTrackingAreaOptions::MouseMoved
                | NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::ActiveAlways,
            Some(&view),
            None,
        )
    };
    view.addTrackingArea(&area);

    CATransaction::begin();
    CATransaction::setDisableActions(true);
    let root = CALayer::new();
    view.setLayer(Some(&root));
    // Barely there, so clicks between the icons do not fall through to the window behind.
    let floor = layer(strip);
    floor.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.5, 0.02).CGColor()));
    root.addSublayer(&floor);
    let inner = plan.size * 0.86;
    let icons: Vec<_> = items
        .iter()
        .zip(&plan.starts)
        .map(|(item, start)| {
            let gap = item.kind == Kind::Separator;
            let long = if gap { 14.0 } else { plan.size };
            let (cx, cy) = match side {
                Side::Left => (plan.size / 2.0 + 4.0, h - start - long / 2.0),
                Side::Right => (w - plan.size / 2.0 - 4.0, h - start - long / 2.0),
                Side::Bottom => (start + long / 2.0, plan.size / 2.0 + 4.0),
            };
            if gap {
                let (lw, lh) = if side == Side::Bottom { (1.0, inner * 0.7) } else { (inner * 0.7, 1.0) };
                let l = layer(CGRect::new(CGPoint::new(cx - lw / 2.0, cy - lh / 2.0), CGSize::new(lw, lh)));
                l.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.35).CGColor()));
                root.addSublayer(&l);
                return l;
            }
            let l = layer(CGRect::new(CGPoint::new(cx - inner / 2.0, cy - inner / 2.0), CGSize::new(inner, inner)));
            if let Some(p) = &item.icon {
                // SAFETY: a layer takes a CGImage as its contents and keeps its own reference.
                unsafe { l.setContents(Some(&*std::ptr::from_ref::<CGImage>(&p.0).cast::<AnyObject>())) };
            }
            root.addSublayer(&l);
            if item.running {
                let d = 4.0;
                let (dx, dy) = match side {
                    Side::Left => (1.5, cy - d / 2.0),
                    Side::Right => (w - d - 1.5, cy - d / 2.0),
                    Side::Bottom => (cx - d / 2.0, 1.5),
                };
                let dot = layer(CGRect::new(CGPoint::new(dx, dy), CGSize::new(d, d)));
                dot.setCornerRadius(d / 2.0);
                dot.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.85).CGColor()));
                root.addSublayer(&dot);
            }
            if let Some(b) = &item.badge {
                let s = (plan.size * 0.3).clamp(14.0, 22.0);
                let bw = s.max(text_width(b) * s / 20.0 + 8.0);
                let back = layer(CGRect::new(CGPoint::new(inner - bw * 0.72, inner - s * 0.8), CGSize::new(bw, s)));
                back.setCornerRadius(s / 2.0);
                back.setBackgroundColor(Some(&NSColor::whiteColor().CGColor()));
                let t = words(b, s * 0.66, &NSColor::blackColor());
                t.setFrame(CGRect::new(CGPoint::new(0.0, s * 0.08), CGSize::new(bw, s * 0.84)));
                // SAFETY: a framework constant.
                t.setAlignmentMode(unsafe { objc2_quartz_core::kCAAlignmentCenter });
                back.addSublayer(&t);
                l.addSublayer(&back);
            }
            l
        })
        .collect();
    let label = layer(CGRect::default());
    label.setCornerRadius(8.0);
    label.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.1, 0.88).CGColor()));
    label.setHidden(true);
    let text = words("", 13.0, &NSColor::whiteColor());
    label.addSublayer(&text);
    root.addSublayer(&label);
    CATransaction::commit();
    HOVER.with(|h| h.set(None));
    BAR.with_borrow_mut(|b| {
        *b = Some(Bar { panel, view, items, icons, label, text, plan, side, style, home, listener });
    });
    if out {
        // Items came or went while it was open; the pointer still rests on one of them.
        hover_under_pointer();
    }
}

fn hover_under_pointer() {
    if !pointer_inside() {
        return;
    }
    let p = NSEvent::mouseLocation();
    let i = BAR.with_borrow(|b| {
        let b = b.as_ref()?;
        let along =
            if b.side == Side::Bottom { p.x - b.home.origin.x } else { b.home.origin.y + b.home.size.height - p.y };
        let i = b.plan.starts.iter().rposition(|s| along >= *s)?;
        (b.items[i].kind != Kind::Separator && along < b.plan.starts[i] + b.plan.size).then_some(i)
    });
    hover(i);
}

fn words(s: &str, size: f64, color: &NSColor) -> Retained<CATextLayer> {
    let t = CATextLayer::new();
    // SAFETY: the layer takes any string object, and an NSFont as its font.
    unsafe {
        t.setString(Some(&NSString::from_str(s)));
        t.setFont(Some(
            std::ptr::from_ref::<NSFont>(&NSFont::systemFontOfSize_weight(size, 0.23))
                .cast::<objc2_core_foundation::CFType>()
                .as_ref()
                .unwrap_unchecked(),
        ));
        t.setTruncationMode(objc2_quartz_core::kCATruncationEnd);
    }
    t.setFontSize(size);
    t.setForegroundColor(Some(&color.CGColor()));
    t.setContentsScale(2.0);
    t
}

fn make(m: MainThreadMarker) -> (Retained<NSPanel>, Retained<BarView>) {
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(100.0, 100.0));
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(m),
        rect,
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        true,
    );
    // SAFETY: released by us, not by AppKit.
    unsafe { panel.setReleasedWhenClosed(false) };
    // Just above the level of the system Dock.
    panel.setLevel(21);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setHidesOnDeactivate(false);
    panel.setCanHide(false);
    panel.setOpaque(false);
    panel.setHasShadow(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    let view: Retained<BarView> = {
        let v = BarView::alloc(m).set_ivars(NoState);
        // SAFETY: NSView's designated initialiser.
        unsafe { msg_send![super(v), initWithFrame: rect] }
    };
    view.setLayer(Some(&CALayer::new()));
    view.setWantsLayer(true);
    panel.setContentView(Some(&view));
    (panel, view)
}

/// Shows the Dock, or applies another look to it. The strip at the edge calls it when it hides by itself.
pub fn start(style: Style, listener: FloatListener) -> AppResult<()> {
    refresh(style, &listener)?;
    let side = if style.bottom { Side::Bottom } else { crate::dock_system::place().0 };
    on_main(move |m| {
        let again = listener.clone();
        let call = move || {
            slide(true);
            // Shown at once with what is known; news follow a moment later.
            let listener = again.clone();
            std::thread::spawn(move || refresh(style, &listener));
        };
        crate::push::dock(m, style.auto_hide.then_some(side), false, call);
        if !style.auto_hide {
            slide(true);
        }
    })?;
    watch();
    Ok(())
}

pub fn stop() -> AppResult<()> {
    on_main(|m| {
        crate::push::dock(m, None, false, || {});
        OUT.with(|o| o.set(false));
        if let Some(b) = BAR.with_borrow_mut(Option::take) {
            b.panel.orderOut(None);
        }
    })?;
    *ICONS.lock().unwrap_or_else(PoisonError::into_inner) = None;
    Ok(())
}

/// Something changed that shows in the Dock: an app came, went or got the front.
pub fn changed() {
    let state = on_main(|_| BAR.with_borrow(|b| b.as_ref().map(|b| (b.style, b.listener.clone())))).ok().flatten();
    let open = on_main(|_| OUT.with(Cell::get)).unwrap_or(false);
    if let Some((style, listener)) = state.filter(|_| open) {
        let _ = refresh(style, &listener);
    }
}

/// After a restart of the system Dock every handle to its items is dead.
pub fn reload() -> AppResult<()> {
    match on_main(|_| BAR.with_borrow(|b| b.as_ref().map(|b| (b.style, b.listener.clone()))))? {
        Some((style, listener)) => refresh(style, &listener),
        None => Ok(()),
    }
}

/// Where it stands on the screen when it stays there.
pub fn stays(m: MainThreadMarker) -> Option<ol_core::window::Rect> {
    let there = |b: &&Bar| !b.style.auto_hide && OUT.with(Cell::get);
    BAR.with_borrow(|b| b.as_ref().filter(there).map(|b| crate::displays::from_appkit(strip_of(b), m)))
}

/// For tests: where on the screen an app's icon is, from the top left.
pub fn icon_of(app_id: &str) -> Option<(f64, f64)> {
    let id = app_id.to_owned();
    on_main(move |m| {
        BAR.with_borrow(|b| {
            let b = b.as_ref()?;
            let i = b.items.iter().position(|i| i.app_id.as_deref() == Some(id.as_str()))?;
            let r = crate::displays::from_appkit(strip_of(b), m);
            let along = b.plan.starts[i] + b.plan.size / 2.0;
            Some(if b.side == Side::Bottom { (r.x + along, r.y + r.h / 2.0) } else { (r.x + r.w / 2.0, r.y + along) })
        })
    })
    .ok()
    .flatten()
}

/// For tests: opens it as if the pointer had touched the edge.
pub fn show_now() -> AppResult<usize> {
    on_main(|_| {
        slide(true);
        BAR.with_borrow(|b| b.as_ref().map_or(0, |b| b.items.len()))
    })
}

pub fn is_out() -> bool {
    on_main(|_| OUT.with(Cell::get)).unwrap_or(false)
}

fn watch() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = crate::windows::watch_front(Arc::new(|_| {
            let f = CHANGED.lock().unwrap_or_else(PoisonError::into_inner).clone();
            if f.is_none() && !OUT.get() {
                return;
            }
            // The system Dock updates its own list first.
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(250));
                changed();
                if let Some(f) = f {
                    f();
                }
            });
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_shrink_together_to_fit() {
        let gaps = [false, false, true, false];
        let p = plan(&gaps, 90.0, 1000.0);
        assert_eq!((p.size, p.length), (90.0, 90.0 * 3.0 + 14.0 + 16.0));
        assert_eq!(p.starts, [8.0, 98.0, 188.0, 202.0]);
        let p = plan(&gaps, 90.0, 200.0);
        assert!(p.size < 60.0 && p.length <= 200.001);
    }
    #[test]
    fn a_drag_holds_the_dock_only_while_the_button_is_down() {
        assert!(is_held(true, 1) && is_held(true, 3));
        assert!(!is_held(true, 0) && !is_held(true, 2) && !is_held(false, 1));
    }
}

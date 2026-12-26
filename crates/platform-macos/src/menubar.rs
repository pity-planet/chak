//! The menu bar: its ground, the colour of what stands in it, and a folder for the icons there are too many of.
//!
//! The bar is a window of the window server. It is opaque, its words are part of it, and nothing of ours can be put
//! between it and the icons (tried out on macOS 15.7). So a window of ours lies over the whole bar, lets every click
//! through and says to the window server what to make of what is below: the ground is replaced by the wallpaper and a
//! colour, words and icons stay or take one colour. The window server does that by itself whenever something in the bar
//! changes; this app draws nothing and looks at nothing meanwhile. The two classes this needs are not documented. They
//! are looked up by name, and without them the whole thing is said to be impossible.
//!
//! The folder is two items of ours in the bar. The left one has no picture and becomes so wide that the system finds no
//! room for whatever stands left of it. Nothing of that is written down anywhere: with our items the change is gone.

use crate::ax::Element;
use crate::blob::{every, Arm, Body, Side, Stage, CALM, LIVELY};
use crate::displays::{from_appkit, on_main, to_appkit};
use crate::light::Hue;
use block2::RcBlock;
use objc2::encode::{Encode, Encoding};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObjectProtocol};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSColor, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSImage,
    NSPanel, NSResponder, NSScreen, NSStatusBar, NSStatusItem, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::{NSArray, NSNumber, NSObject, NSPoint, NSRect, NSSize, NSString, NSUserDefaults, NSValue};
use objc2_quartz_core::{CAGradientLayer, CALayer, CATransaction};
use ol_core::window::Rect;
use ol_core::{AppError, AppResult};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

// ---- what is in the bar ---------------------------------------------------------------------------------------------

/// The level of the bar itself, and of the icons in it.
const BAR: i64 = 24;
const ITEMS: i64 = 25;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Window {
    number: u32,
    pid: i32,
    layer: i64,
    at: Rect,
    seen: bool,
}

/// All windows, front to back.
fn windows(all: bool) -> Vec<Window> {
    let options = if all { CGWindowListOption::OptionAll } else { CGWindowListOption::OptionOnScreenOnly };
    let Some(list) = CGWindowListCopyWindowInfo(options, 0) else { return Vec::new() };
    // SAFETY: documented to be an array of dictionaries with CFString keys and CF values.
    let list: CFRetained<CFArray<CFDictionary<CFString, CFType>>> = unsafe { CFRetained::cast_unchecked(list) };
    let number = |d: &CFDictionary<CFString, CFType>, key: &str| {
        d.get(&CFString::from_str(key))?.downcast_ref::<CFNumber>()?.as_i64()
    };
    list.iter()
        .filter_map(|d| {
            let bounds = d.get(&CFString::from_str("kCGWindowBounds"))?;
            let mut r = CGRect::default();
            // SAFETY: the dictionary is the CGRect representation this function reads; `r` is a valid out-pointer.
            let read =
                unsafe { CGRectMakeWithDictionaryRepresentation(Some(bounds.downcast_ref::<CFDictionary>()?), &mut r) };
            read.then_some(())?;
            Some(Window {
                number: u32::try_from(number(&d, "kCGWindowNumber")?).ok()?,
                pid: i32::try_from(number(&d, "kCGWindowOwnerPID")?).ok()?,
                layer: number(&d, "kCGWindowLayer")?,
                at: Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height),
                // Only said of those that are on the screen.
                seen: d.get(&CFString::from_str("kCGWindowIsOnscreen")).is_some(),
            })
        })
        .collect()
}

fn own() -> i32 {
    i32::try_from(std::process::id()).unwrap_or(-1)
}

/// The bar that stands still at the top of a screen. One that hides, or that a full-screen app has taken away, is none.
fn bar_of(all: &[Window], screen: &Rect) -> Option<Window> {
    let near = |a: f64, b: f64| (a - b).abs() < 1.0;
    all.iter().copied().find(|w| {
        w.layer == BAR
            && w.pid != own()
            && near(w.at.x, screen.x)
            && near(w.at.y, screen.y)
            && near(w.at.w, screen.w)
            && (10.0..=60.0).contains(&w.at.h)
    })
}

/// A picture of windows, as they are, in a part of the screen; without one, of the whole window. Also of windows that
/// are out of sight.
fn picture(numbers: &[u32], part: Option<Rect>) -> Option<CFRetained<CGImage>> {
    type Make = unsafe extern "C" fn(CGRect, &CFArray, u32) -> *mut CGImage;
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
        fn CGPreflightScreenCaptureAccess() -> bool;
    }
    const ANYWHERE: *mut c_void = -2isize as *mut c_void;
    // Newer systems no longer promise this function, so it is asked for by name.
    // SAFETY: a status query and a plain look-up; the type is the documented one.
    let make = unsafe {
        // Without the right to see the screen the system would ask for it now, in the middle of anything.
        if !CGPreflightScreenCaptureAccess() || numbers.is_empty() {
            return None;
        }
        let f = dlsym(ANYWHERE, c"CGWindowListCreateImageFromArray".as_ptr());
        (!f.is_null()).then(|| std::mem::transmute::<*mut c_void, Make>(f))?
    };
    let mut ids: Vec<*const c_void> = numbers.iter().map(|n| *n as usize as *const c_void).collect();
    let part = part.map_or(CGRect::new(CGPoint::new(f64::INFINITY, f64::INFINITY), CGSize::ZERO), |r| {
        CGRect::new(CGPoint::new(r.x, r.y), CGSize::new(r.w, r.h))
    });
    // SAFETY: the array holds plain window numbers, as this function wants them, and no callbacks for them. What it
    // answers is ours to release.
    unsafe {
        let ids = CFArray::new(None, ids.as_mut_ptr(), isize::try_from(ids.len()).ok()?, std::ptr::null())?;
        NonNull::new(make(part, &ids, 0)).map(|i| CFRetained::from_raw(i))
    }
}

/// The picture as rows of red, green, blue and how opaque, from the top, in its own colours.
fn pixels(image: &CGImage) -> Option<(Vec<u8>, usize, usize)> {
    let (w, h) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    let space = CGImage::color_space(Some(image)).or_else(CGColorSpace::new_device_rgb)?;
    let mut out = vec![0u8; w * h * 4];
    // SAFETY: the buffer holds w * h pixels of four bytes and outlives the context.
    let context = unsafe {
        let how = CGImageAlphaInfo::PremultipliedLast.0;
        CGBitmapContextCreate(out.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), how)
    }?;
    let all = CGRect::new(CGPoint::ZERO, CGSize::new(w as f64, h as f64));
    CGContext::draw_image(Some(&context), all, Some(image));
    drop(context);
    Some((out, w, h))
}

// ---- the arithmetic -------------------------------------------------------------------------------------------------

/// Four rows for red, green, blue and how opaque, each with what it takes of the four and what it adds.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
struct Matrix([f32; 20]);
// SAFETY: twenty floats in a row, under the name the window server knows them by.
unsafe impl Encode for Matrix {
    const ENCODING: Encoding = Encoding::Struct("CAColorMatrix", &[const { Encoding::Float }; 20]);
}

const LIGHT: [f32; 3] = [0.2126, 0.7152, 0.0722];
fn luminance(c: [f32; 3]) -> f32 {
    c.iter().zip(LIGHT).map(|(a, b)| a * b).sum()
}

/// How the bar looks by itself: the end of its ground that is nearer to the words, and whether these are brighter.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Reading {
    ground: [f32; 3],
    bright: bool,
}
impl Reading {
    /// The rows above and below the words are bare ground. It differs from place to place, as the wallpaper does.
    fn of(px: &[u8], w: usize, h: usize) -> Option<Self> {
        if w < 40 || h < 12 || px.len() < w * h * 4 {
            return None;
        }
        let at = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            [0, 1, 2].map(|k| f32::from(px[i + k]) / 255.0)
        };
        let (mut low, mut high) = ([1.0f32; 3], [0.0f32; 3]);
        for y in [h / 16, h - 1 - h / 16] {
            for x in 0..w {
                let c = at(x, y);
                for k in 0..3 {
                    low[k] = low[k].min(c[k]);
                    high[k] = high[k].max(c[k]);
                }
            }
        }
        let (dark, light) = (luminance(low), luminance(high));
        let (mut over, mut under) = (0, 0);
        for y in h / 4..h * 3 / 4 {
            for x in 0..w {
                let l = luminance(at(x, y));
                over += usize::from(l > light + 0.2);
                under += usize::from(l < dark - 0.2);
            }
        }
        let bright = if over == under { (dark + light) / 2.0 < 0.5 } else { over > under };
        Some(Self { ground: if bright { high } else { low }, bright })
    }
    /// How far a colour is from the ground on the way to the words: 0 at the ground, 1 at pure white or black. What it
    /// takes of the three colours, and what it adds.
    fn way(&self, take: [f32; 3], strength: f32) -> ([f32; 3], f32) {
        /// Compression and the grain of a picture are not words.
        const GRAIN: f32 = 0.03;
        let ground: f32 = self.ground.iter().zip(take).map(|(a, b)| a * b).sum();
        if self.bright {
            let k = strength / (1.0 - ground - GRAIN).max(0.1);
            (take.map(|t| t * k), -(ground + GRAIN) * k)
        } else {
            let k = strength / (ground - GRAIN).max(0.1);
            (take.map(|t| -t * k), (ground - GRAIN) * k)
        }
    }
}

/// Nothing but how opaque: whole on the ground, clear on whatever stands out in one of the three colours.
fn hole(r: &Reading, channel: usize) -> Matrix {
    let mut take = [0.0; 3];
    take[channel] = 1.0;
    // Grey icons shall stay as well, so half way counts as nearly there.
    let (k, add) = r.way(take, 1.5);
    let mut m = [0.0; 20];
    m[15..18].copy_from_slice(&k.map(|v| -v));
    m[19] = 1.0 - add;
    Matrix(m)
}
/// One colour, as opaque as the words are clear of the ground.
fn ink(r: &Reading, color: [f32; 3]) -> Matrix {
    let (k, add) = r.way(LIGHT, 1.2);
    let mut m = [0.0; 20];
    for i in 0..3 {
        m[i * 5 + 4] = color[i];
    }
    m[15..18].copy_from_slice(&k);
    m[19] = add;
    Matrix(m)
}
/// The words in one colour on plain black, or on white where the colour itself is dark. Words that are not quite white
/// get the full colour as well; what goes beyond it is cut off afterwards.
fn print(r: &Reading, color: [f32; 3]) -> Matrix {
    let base = paper(color);
    let (k, add) = r.way(LIGHT, 1.35);
    let mut m = [0.0; 20];
    for i in 0..3 {
        let way = color[i] - base;
        for j in 0..3 {
            m[i * 5 + j] = way * k[j];
        }
        m[i * 5 + 4] = base + way * add;
    }
    m[19] = 1.0;
    Matrix(m)
}
fn paper(color: [f32; 3]) -> f32 {
    if luminance(color) < 0.5 {
        1.0
    } else {
        0.0
    }
}
/// The ground around what `print` has made.
fn around(color: [f32; 3]) -> Matrix {
    let base = paper(color);
    let k = 1.0 / (luminance(color) - base);
    let mut m = [0.0; 20];
    m[15..18].copy_from_slice(&LIGHT.map(|l| -l * k));
    m[19] = 1.0 + base * k;
    Matrix(m)
}

// ---- the look -------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    Color([u8; 3]),
    /// From the left to the right end.
    Gradient([u8; 3], [u8; 3]),
    /// The wallpaper out of focus.
    Blur,
}
/// What is made of the bar. Neither of the two leaves it as it is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Look {
    /// A new ground: with 0 there is only the wallpaper, with 1 only the fill.
    pub fill: Option<(Fill, f64)>,
    pub ink: Option<[u8; 3]>,
}
impl Look {
    fn is_none(&self) -> bool {
        self.fill.is_none() && self.ink.is_none()
    }
}

/// Whether this macOS has what it takes.
pub fn supported() -> bool {
    let has = |class: &std::ffi::CStr, all: &[objc2::runtime::Sel]| {
        AnyClass::get(class).is_some_and(|c| all.iter().all(|s| c.instance_method(*s).is_some()))
    };
    let filter = AnyClass::get(c"CAFilter").is_some_and(|c| c.class_method(sel!(filterWithType:)).is_some());
    filter && has(c"CABackdropLayer", &[sel!(setWindowServerAware:), sel!(setScale:)])
}

struct Sent<T>(T);
// SAFETY: pictures never change and may be used from any thread; they are only handed over.
unsafe impl<T> Send for Sent<T> {}

/// All that is needed for one screen, gathered away from the main thread.
struct Plan {
    screen: Rect,
    at: Rect,
    reading: Reading,
    wallpaper: Option<CFRetained<CGImage>>,
}
struct Pane {
    screen: Rect,
    window: Retained<NSPanel>,
}
thread_local! {
    static PANES: RefCell<Vec<Pane>> = const { RefCell::new(Vec::new()) };
}
/// The wallpaper reaches this far below the bar, so that its end out of focus is not seen.
const MORE: f64 = 40.0;

define_class!(
    // SAFETY: only one question about places is answered; the class adds no Drop.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Cover;

    impl Cover {
        // The system would push it out of the bar.
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, frame: NSRect, _screen: Option<&NSScreen>) -> NSRect {
            frame
        }
    }
);

fn cover(m: MainThreadMarker, full_screen: bool) -> Retained<NSPanel> {
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let rect = NSRect::new(NSPoint::ZERO, NSSize::new(100.0, 24.0));
    // SAFETY: the designated initialiser with plain values.
    let w: Retained<Cover> = unsafe {
        msg_send![Cover::alloc(m), initWithContentRect: rect, styleMask: style,
            backing: NSBackingStoreType::Buffered, defer: false]
    };
    let w: Retained<NSPanel> = Retained::into_super(w);
    // SAFETY: released by us, not by AppKit.
    unsafe { w.setReleasedWhenClosed(false) };
    // Over the icons, which always lie below other windows of their level, and below everything else of ours.
    w.setLevel(ITEMS as isize);
    let mut how = NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::Stationary
        | NSWindowCollectionBehavior::IgnoresCycle;
    how |= if full_screen {
        NSWindowCollectionBehavior::FullScreenAuxiliary
    } else {
        NSWindowCollectionBehavior::FullScreenNone
    };
    w.setCollectionBehavior(how);
    w.setIgnoresMouseEvents(true);
    w.setHidesOnDeactivate(false);
    w.setCanHide(false);
    w.setOpaque(false);
    w.setHasShadow(false);
    w.setBackgroundColor(Some(&NSColor::clearColor()));
    if let Some(v) = w.contentView() {
        v.setWantsLayer(true);
    }
    // The layers go to the window server as they are, instead of as one picture.
    // SAFETY: asked for before it is used, and it takes a Boolean.
    unsafe {
        if w.respondsToSelector(sel!(_setShouldAutoFlattenLayerTree:)) {
            let _: () = msg_send![&*w, _setShouldAutoFlattenLayerTree: false];
        }
    }
    w
}

fn put(object: &AnyObject, value: &AnyObject, key: &str) {
    // SAFETY: only called with keys that `supported` has seen, or that a layer and a filter take whatever they are.
    let _: () = unsafe { msg_send![object, setValue: value, forKey: &*NSString::from_str(key)] };
}
fn filter(kind: &str) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"CAFilter")?;
    // SAFETY: a class method that `supported` has seen; an unknown name gives nothing.
    unsafe { msg_send![class, filterWithType: &*NSString::from_str(kind)] }
}
fn set_filter(l: &CALayer, f: Retained<AnyObject>) {
    // SAFETY: filters of this kind are what the window server takes here.
    unsafe { l.setFilters(Some(&NSArray::from_retained_slice(&[f]))) };
}
/// What lies below, seen through a matrix.
fn below(at: NSRect, m: Matrix, scale: f64) -> Option<Retained<CALayer>> {
    let class = AnyClass::get(c"CABackdropLayer")?;
    // SAFETY: a subclass of CALayer, made with the plain initialiser.
    let l: Retained<CALayer> = unsafe { msg_send![msg_send![class, alloc], init] };
    l.setFrame(at);
    put(&l, &NSNumber::new_bool(true), "windowServerAware");
    put(&l, &NSNumber::new_f64(1.0), "scale");
    l.setContentsScale(scale);
    let f = filter("colorMatrix")?;
    put(&f, &NSValue::new(m), "inputColorMatrix");
    set_filter(&l, f);
    Some(l)
}
fn rgb(c: [u8; 3]) -> Retained<NSColor> {
    let [r, g, b] = c.map(|v| f64::from(v) / 255.0);
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

fn ground(p: &Plan, all: NSRect, fill: Fill, strength: f64) -> Retained<CALayer> {
    let g = CALayer::new();
    g.setFrame(all);
    g.setMasksToBounds(true);
    let wallpaper = |blurred: bool| {
        let image = p.wallpaper.as_ref()?;
        let l = CALayer::new();
        l.setFrame(NSRect::new(NSPoint::new(0.0, -MORE), NSSize::new(all.size.width, all.size.height + MORE)));
        // SAFETY: a layer accepts a CGImage as its contents and keeps its own reference.
        unsafe { l.setContents(Some(&*std::ptr::from_ref::<CGImage>(image).cast::<AnyObject>())) };
        if blurred {
            let f = filter("gaussianBlur")?;
            put(&f, &NSNumber::new_f64(14.0), "inputRadius");
            put(&f, &NSNumber::new_bool(true), "inputNormalizeEdges");
            set_filter(&l, f);
        }
        Some(l)
    };
    if strength < 1.0 {
        if let Some(l) = wallpaper(false) {
            g.addSublayer(&l);
        }
    }
    let over = match fill {
        Fill::Color(c) => {
            let l = CALayer::new();
            l.setBackgroundColor(Some(&rgb(c).CGColor()));
            Some(l)
        }
        Fill::Gradient(a, b) => {
            let l = CAGradientLayer::new();
            let colors = [a, b].map(|c| rgb(c).CGColor());
            // SAFETY: CGColors are what this takes; the array keeps them.
            unsafe {
                let colors = colors.each_ref().map(|c| &*std::ptr::from_ref(&**c).cast::<AnyObject>());
                l.setColors(Some(&NSArray::from_slice(&colors)));
            }
            l.setStartPoint(CGPoint::new(0.0, 0.5));
            l.setEndPoint(CGPoint::new(1.0, 0.5));
            Some(Retained::into_super(l))
        }
        Fill::Blur => wallpaper(true),
    };
    if let Some(l) = over {
        if fill != Fill::Blur {
            l.setFrame(all);
        }
        l.setOpacity(strength as f32);
        g.addSublayer(&l);
    }
    g
}

/// The layers of one bar, from below.
fn layers(p: &Plan, look: &Look, scale: f64) -> Option<Vec<Retained<CALayer>>> {
    let all = NSRect::new(NSPoint::ZERO, NSSize::new(p.at.w, p.at.h));
    let color = look.ink.map(|c| c.map(|v| f32::from(v) / 255.0));
    let mut out = Vec::new();
    let Some((fill, strength)) = look.fill else {
        out.extend(color.map(|c| below(all, ink(&p.reading, c), scale)));
        return out.into_iter().collect();
    };
    let mut new = ground(p, all, fill, strength);
    // Each of them lets the ground through only where it finds ground.
    let holes = match color {
        Some(c) => {
            out.push(below(all, print(&p.reading, c), scale));
            let end = CALayer::new();
            end.setFrame(all);
            end.setBackgroundColor(look.ink.map(|c| rgb(c).CGColor()).as_deref());
            let how = if paper(c) > 0.5 { "lightenBlendMode" } else { "darkenBlendMode" };
            // SAFETY: the name of a blend mode is what the window server takes here.
            unsafe { end.setCompositingFilter(Some(&NSString::from_str(how))) };
            out.push(Some(end));
            vec![around(c)]
        }
        None => (0..3).map(|k| hole(&p.reading, k)).collect(),
    };
    for h in holes {
        // SAFETY: the mask is a fresh layer that belongs to no other one.
        unsafe { new.setMask(Some(&*below(all, h, scale)?)) };
        let outer = CALayer::new();
        outer.setFrame(all);
        outer.addSublayer(&new);
        new = outer;
    }
    out.push(Some(new));
    out.into_iter().collect()
}

/// Whether the person wants the bar to stay in full screen. Then it stands still there as well.
fn stays_in_full_screen() -> bool {
    let key = NSString::from_str("AppleMenuBarVisibleInFullscreen");
    NSUserDefaults::standardUserDefaults().boolForKey(&key)
}

fn gather(look: &Look) -> AppResult<Vec<Plan>> {
    /// Below the icons on the desktop lies only what is wallpaper, also our own.
    const DESKTOP_ICONS: i64 = -2_147_483_603;
    let screens = crate::displays::list()?;
    let all = windows(false);
    Ok(screens
        .iter()
        .filter_map(|s| {
            let bar = bar_of(&all, &s.frame)?;
            let (px, w, h) = pixels(&*picture(&[bar.number], None)?)?;
            let reading = Reading::of(&px, w, h)?;
            let part = Rect::new(bar.at.x, bar.at.y, bar.at.w, bar.at.h + MORE);
            let lies_there = |w: &&Window| {
                w.layer < DESKTOP_ICONS && w.at.x <= part.x + 1.0 && w.at.x + w.at.w >= part.x + part.w - 1.0
            };
            let numbers: Vec<u32> = all.iter().filter(lies_there).map(|w| w.number).collect();
            let wallpaper = look.fill.and_then(|_| picture(&numbers, Some(part)));
            Some(Plan { screen: s.frame, at: bar.at, reading, wallpaper })
        })
        .collect())
}

/// Gives the bars this look, or their own back. Not on the main thread: the pictures take a moment. Says on how many
/// screens there is a bar with it now.
pub fn paint(look: &Look) -> AppResult<usize> {
    if look.is_none() {
        on_main(clear)?;
        return Ok(0);
    }
    if !supported() {
        return Err(AppError::unsupported("이 macOS에서는 메뉴 막대를 바꿀 수 없습니다."));
    }
    let plans = Sent(gather(look)?);
    let look = *look;
    on_main(move |m| {
        let plans = plans;
        let full = stays_in_full_screen();
        PANES.with_borrow_mut(|panes| {
            panes.retain(|p| {
                let stays = plans.0.iter().any(|n| n.screen == p.screen);
                if !stays {
                    p.window.orderOut(None);
                }
                stays
            });
            let mut shown = 0;
            for plan in &plans.0 {
                let old = panes.iter().find(|p| p.screen == plan.screen).map(|p| p.window.clone());
                let window = old.unwrap_or_else(|| {
                    let window = cover(m, full);
                    panes.push(Pane { screen: plan.screen, window: window.clone() });
                    window
                });
                let Some(root) = window.contentView().and_then(|v| v.layer()) else { continue };
                CATransaction::begin();
                CATransaction::setDisableActions(true);
                window.setFrame_display(to_appkit(&plan.at, m), false);
                let made = layers(plan, &look, window.backingScaleFactor());
                // SAFETY: only takes our own layers away.
                unsafe { root.setSublayers(None) };
                for l in made.iter().flatten() {
                    root.addSublayer(l);
                }
                CATransaction::commit();
                if made.is_none() {
                    window.orderOut(None);
                } else {
                    shown += 1;
                    if !window.isVisible() {
                        window.orderFrontRegardless();
                    }
                }
            }
            shown
        })
    })
}
fn clear(_: MainThreadMarker) {
    for p in PANES.take() {
        p.window.orderOut(None);
    }
}

/// What the bar looks like by itself, for a small picture of it: its colour, and whether the words are bright.
pub fn plain() -> Option<([u8; 3], bool)> {
    let screens = crate::displays::list().ok()?;
    let bar = bar_of(&windows(false), &screens.iter().find(|s| s.primary)?.frame)?;
    let (px, w, h) = pixels(&*picture(&[bar.number], None)?)?;
    let r = Reading::of(&px, w, h)?;
    Some((r.ground.map(|v| (v * 255.0) as u8), r.bright))
}

/// Tells whenever the bar may look different: another desktop, light or dark, another wallpaper, awake again. Lives as
/// long as this app does.
pub fn watch(listener: impl Fn() + Send + Sync + 'static) -> AppResult<()> {
    use objc2_app_kit::{NSWorkspace, NSWorkspaceActiveSpaceDidChangeNotification, NSWorkspaceDidWakeNotification};
    use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSNotificationCenter};
    let listener = Arc::new(listener);
    on_main(move |_| {
        let space = NSWorkspace::sharedWorkspace().notificationCenter();
        let all = NSDistributedNotificationCenter::defaultCenter();
        let everybody: &NSNotificationCenter = &all;
        // SAFETY: framework constants.
        let (desktop, wake) = unsafe { (NSWorkspaceActiveSpaceDidChangeNotification, NSWorkspaceDidWakeNotification) };
        for (center, name) in [
            (&*space, desktop),
            (&*space, wake),
            (everybody, &*NSString::from_str("AppleInterfaceThemeChangedNotification")),
            (everybody, &*NSString::from_str("com.apple.desktop")),
            (everybody, &*NSString::from_str("com.apple.screenIsUnlocked")),
        ] {
            let l = listener.clone();
            let block = RcBlock::new(move |_: NonNull<NSNotification>| l());
            // SAFETY: the observer is meant to stay for good.
            std::mem::forget(unsafe {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            });
        }
    })
}

// ---- the folder -----------------------------------------------------------------------------------------------------

/// Where a press on the folder leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opens {
    /// A sheet below the bar with pictures of the icons.
    Sheet,
    /// The icons themselves, where they belong.
    Bar,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Folding {
    pub opens: Opens,
    /// Until the icons are put away again.
    pub seconds: f64,
    pub reduce: bool,
    /// Whether there is light in the sheet.
    pub lit: bool,
}

const FOLDER: &str = "ol-folder";
const DIVIDER: &str = "ol-divider";
/// The system forgets the place of an item that is taken away, a little later. The person has chosen it, so it is kept
/// here, among the settings of this app.
const KEPT: &str = "ol-folder place";
/// The system cuts it to what it allows, which is more than any screen is wide.
const WIDE: f64 = 10_000.0;

struct Folder {
    folder: Retained<NSStatusItem>,
    divider: RefCell<Retained<NSStatusItem>>,
    target: Retained<Target>,
    how: Cell<Folding>,
    open: Cell<bool>,
    /// Raised by every change, so that what was waiting for the one before does nothing.
    turn: Cell<u64>,
    monitor: Option<Retained<AnyObject>>,
}
thread_local! {
    static FOLDED: RefCell<Option<Rc<Folder>>> = const { RefCell::new(None) };
    static SHEET: RefCell<Option<Rc<Sheet>>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class adds no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Target;

    impl Target {
        #[unsafe(method(pressed:))]
        fn pressed(&self, _s: Option<&AnyObject>) {
            let Some(f) = FOLDED.with_borrow(Clone::clone) else { return };
            let e = NSApplication::sharedApplication(self.mtm()).currentEvent();
            let other = e.is_some_and(|e| {
                e.r#type() == NSEventType::RightMouseUp || e.modifierFlags().contains(NSEventModifierFlags::Option)
            });
            f.press(self.mtm(), other);
        }
    }
);

/// Where the system keeps the place of an item of ours, counted from the right end of the bar.
fn place_key(name: &str) -> Retained<NSString> {
    NSString::from_str(&format!("NSStatusItem Preferred Position {name}"))
}
fn place_of(name: &str) -> Option<f64> {
    let d = NSUserDefaults::standardUserDefaults();
    let key = place_key(name);
    d.objectForKey(&key).map(|_| d.doubleForKey(&key))
}

fn new_divider() -> Retained<NSStatusItem> {
    // Just left of the folder. Two icons are never this close together.
    if let Some(x) = place_of(FOLDER) {
        NSUserDefaults::standardUserDefaults().setDouble_forKey(x + 1.0, &place_key(DIVIDER));
    }
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(0.0);
    item.setAutosaveName(Some(&NSString::from_str(DIVIDER)));
    item
}

impl Folder {
    fn new(m: MainThreadMarker, how: Folding) -> Option<Rc<Self>> {
        let d = NSUserDefaults::standardUserDefaults();
        let kept = NSString::from_str(KEPT);
        if place_of(FOLDER).is_none() && d.objectForKey(&kept).is_some() {
            d.setDouble_forKey(d.doubleForKey(&kept), &place_key(FOLDER));
        }
        let folder = NSStatusBar::systemStatusBar().statusItemWithLength(-2.0);
        folder.setAutosaveName(Some(&NSString::from_str(FOLDER)));
        // SAFETY: a plain object of ours.
        let target: Retained<Target> = unsafe { msg_send![Target::alloc(m), init] };
        let button = folder.button(m)?;
        let name = NSString::from_str("메뉴 막대 폴더");
        let image =
            NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("folder"), Some(&name));
        button.setImage(image.as_deref());
        button.setToolTip(Some(&name));
        // SAFETY: the target answers this and lives as long as the item.
        unsafe {
            button.setTarget(Some(&target));
            button.setAction(Some(sel!(pressed:)));
        }
        button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
        let divider = RefCell::new(new_divider());
        // Icons are moved with Command held down, and may have come to lie between the two.
        let block = RcBlock::new(|e: NonNull<NSEvent>| {
            // SAFETY: a live event for the duration of the call.
            if unsafe { e.as_ref() }.modifierFlags().contains(NSEventModifierFlags::Command) {
                every(0.6, || {
                    if let (Some(f), Some(m)) = (FOLDED.with_borrow(Clone::clone), MainThreadMarker::new()) {
                        f.tidy(m);
                    }
                    false
                });
            }
        });
        let monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseUp, &block);
        let (how, open, turn) = (Cell::new(how), Cell::new(true), Cell::new(0));
        Some(Rc::new(Self { folder, divider, target, how, open, turn, monitor }))
    }

    fn frame(&self, m: MainThreadMarker, item: &NSStatusItem) -> Option<Rect> {
        Some(from_appkit(item.button(m)?.window()?.frame(), m))
    }
    /// The divider belongs right beside the folder, wherever that has been moved to.
    fn tidy(&self, m: MainThreadMarker) {
        let (a, b) = (self.frame(m, &self.divider.borrow()), self.frame(m, &self.folder));
        let (Some(divider), Some(folder)) = (a, b) else { return };
        if beside(&divider, &folder) || place_of(FOLDER).is_none() {
            return;
        }
        NSStatusBar::systemStatusBar().removeStatusItem(&self.divider.borrow());
        let new = new_divider();
        if !self.open.get() {
            new.setLength(WIDE);
        }
        *self.divider.borrow_mut() = new;
    }
    fn set(&self, m: MainThreadMarker, open: bool) {
        self.turn.set(self.turn.get() + 1);
        self.open.set(open);
        self.tidy(m);
        self.divider.borrow().setLength(if open { 0.0 } else { WIDE });
    }
    /// Shows the icons where they belong and puts them away once nobody is at the bar any more.
    fn unfold(self: &Rc<Self>, m: MainThreadMarker) {
        self.set(m, true);
        let (turn, weak) = (self.turn.get(), Rc::downgrade(self));
        let since = Cell::new(Instant::now());
        every(0.5, move || {
            let (Some(f), Some(m)) = (weak.upgrade(), MainThreadMarker::new()) else { return false };
            if f.turn.get() != turn {
                return false;
            }
            if in_bar(m) || menu_open() {
                since.set(Instant::now());
            }
            if since.get().elapsed().as_secs_f64() < f.how.get().seconds {
                return true;
            }
            f.set(m, false);
            false
        });
    }
    fn press(self: &Rc<Self>, m: MainThreadMarker, in_bar: bool) {
        if let Some(s) = SHEET.with_borrow(Clone::clone).filter(|s| !s.gone.get()) {
            s.leave();
            return;
        }
        if self.open.get() {
            self.set(m, false);
            return;
        }
        let icons = if in_bar || self.how.get().opens == Opens::Bar { Vec::new() } else { self.icons(m) };
        match self.frame(m, &self.folder) {
            Some(at) if !icons.is_empty() => Sheet::show(m, self, at, icons),
            _ => self.unfold(m),
        }
    }

    /// The icons that are put away, from left to right, with pictures of how they look now.
    fn icons(&self, m: MainThreadMarker) -> Vec<Icon> {
        let Some(folder) = self.frame(m, &self.folder) else { return Vec::new() };
        hidden(&windows(true), &folder)
            .into_iter()
            .filter_map(|w| {
                let image = picture(&[w.number], None)?;
                Some(Icon { image: on_black(&image)?, pid: w.pid, number: w.number, size: (w.at.w, w.at.h) })
            })
            .collect()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        if let Some(m) = &self.monitor {
            // SAFETY: the monitor this object added.
            unsafe { NSEvent::removeMonitor(m) };
        }
        let _ = &self.target;
        let bar = NSStatusBar::systemStatusBar();
        if let Some(x) = place_of(FOLDER) {
            NSUserDefaults::standardUserDefaults().setDouble_forKey(x, &NSString::from_str(KEPT));
        }
        bar.removeStatusItem(&self.divider.borrow());
        bar.removeStatusItem(&self.folder);
    }
}

fn beside(divider: &Rect, folder: &Rect) -> bool {
    (divider.x + divider.w - folder.x).abs() < 1.5
}
/// Icons the wide divider has pushed off the left end. Those of which the system itself shows nothing stay at the very
/// left with no place of their own.
fn hidden(all: &[Window], folder: &Rect) -> Vec<Window> {
    let mut out: Vec<Window> = all
        .iter()
        .copied()
        .filter(|w| w.layer == ITEMS && !w.seen && w.pid != own())
        .filter(|w| (w.at.y - folder.y).abs() < 1.0 && (w.at.h - folder.h).abs() < 1.0)
        .filter(|w| w.at.x + w.at.w < folder.x - 1000.0 && w.at.w < 1000.0)
        .collect();
    out.sort_by(|a, b| a.at.x.total_cmp(&b.at.x));
    out
}
/// Menus of all apps lie on a level of their own.
fn menu_open() -> bool {
    const MENU: i64 = 101;
    windows(false).iter().any(|w| w.layer == MENU)
}
fn in_bar(m: MainThreadMarker) -> bool {
    let p = NSEvent::mouseLocation();
    NSScreen::screens(m).iter().any(|s| {
        let (f, v) = (s.frame(), s.visibleFrame());
        (f.origin.x..=f.origin.x + f.size.width).contains(&p.x)
            && p.y > v.origin.y + v.size.height
            && p.y <= f.origin.y + f.size.height + 1.0
    })
}

struct Icon {
    image: CFRetained<CGImage>,
    pid: i32,
    number: u32,
    size: (f64, f64),
}

/// Icons for a bright bar are black and would not be seen on the sheet. Their shades are turned over, unless they have
/// colours of their own.
fn turn_over(px: &mut [u8]) {
    let (mut dark, mut all, mut coloured) = (0u32, 0u32, 0u32);
    for p in px.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        let (low, high) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
        all += 1;
        dark += u32::from(high < 100);
        coloured += u32::from(high - low > 40);
    }
    if dark * 2 > all && coloured * 5 < all {
        for p in px.as_chunks_mut::<4>().0 {
            for k in 0..3 {
                p[k] = p[3].saturating_sub(p[k]);
            }
        }
    }
}
fn on_black(image: &CGImage) -> Option<CFRetained<CGImage>> {
    let (mut px, w, h) = pixels(image)?;
    turn_over(&mut px);
    let space = CGImage::color_space(Some(image)).or_else(CGColorSpace::new_device_rgb)?;
    // SAFETY: the buffer holds w * h pixels of four bytes and outlives the context, which only reads it for the copy.
    let context = unsafe {
        let how = CGImageAlphaInfo::PremultipliedLast.0;
        CGBitmapContextCreate(px.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), how)
    }?;
    CGBitmapContextCreateImage(Some(&context))
}

// ---- the sheet ------------------------------------------------------------------------------------------------------

const CELL: f64 = 40.0;
const PAD: f64 = 16.0;
const ACROSS: f64 = 320.0;
/// The stage: the widest sheet with its hollows, and more rows than anybody has.
const STAGE: (f64, f64) = (420.0, 420.0);

struct Sheet {
    stage: Stage,
    spots: Vec<(NSRect, usize)>,
    icons: Vec<Icon>,
    folder: Rc<Folder>,
    gone: Cell<bool>,
    left: Cell<Instant>,
}

/// Rows of cells as wide as their icons: where each begins, its row and its width, and how wide the widest row is.
fn rows(widths: &[f64]) -> (Vec<(f64, usize, f64)>, f64, usize) {
    let (mut out, mut x, mut row, mut widest) = (Vec::new(), 0.0, 0, 0.0f64);
    for w in widths {
        let w = w.clamp(CELL, ACROSS);
        if x > 0.0 && x + w > ACROSS {
            (x, row) = (0.0, row + 1);
        }
        out.push((x, row, w));
        x += w;
        widest = widest.max(x);
    }
    (out, widest, if widths.is_empty() { 0 } else { row + 1 })
}
fn body(half: f64, depth: f64) -> Body {
    let mid = STAGE.0 / 2.0;
    Body { from: mid - half, to: mid + half, depth, arm: Arm { at: mid, thick: 10.0, reach: 0.0 } }
}

impl Sheet {
    fn show(m: MainThreadMarker, folder: &Rc<Folder>, at: Rect, icons: Vec<Icon>) {
        let screens = NSScreen::screens(m);
        let mid = at.x + at.w / 2.0;
        let screen = screens.iter().map(|s| from_appkit(s.frame(), m)).find(|s| (s.x..s.x + s.w).contains(&mid));
        let Some(screen) = screen else { return };
        // One cell more, which shows the icons in the bar.
        let widths: Vec<f64> = icons.iter().map(|i| i.size.0).chain([CELL]).collect();
        let (cells, wide, count) = rows(&widths);
        let half = wide / 2.0 + PAD;
        let depth = (at.h + 6.0 + count as f64 * CELL + 10.0).min(STAGE.1 - 10.0);
        // Below the folder, but whole on the screen.
        let mid = mid.clamp(screen.x + half + crate::blob::END, screen.x + screen.w - half - crate::blob::END);
        let stage = Stage::new(m, Side::Top, STAGE, body(20.0, 0.0), Hue::Sky);
        stage.set_reduce(crate::panel::reduced(folder.how.get().reduce));
        stage.set_lit(folder.how.get().lit);
        stage.name(&format!("접어 둔 아이콘 {}개. 누르면 메뉴 막대에 펼칩니다.", icons.len()));
        stage.arrange(m, &screen, mid, (STAGE.0, depth + 20.0));
        let mut spots = Vec::new();
        let left = STAGE.0 / 2.0 - wide / 2.0;
        for (i, (x, row, w)) in cells.into_iter().enumerate() {
            let cell = NSRect::new(NSPoint::new(left + x, at.h + 6.0 + row as f64 * CELL), NSSize::new(w, CELL));
            let c = NSPoint::new(cell.origin.x + w / 2.0, cell.origin.y + CELL / 2.0);
            let l = match icons.get(i) {
                Some(icon) => {
                    let l = CALayer::new();
                    l.setFrame(crate::blob::centered(c, icon.size.0.min(ACROSS), icon.size.1));
                    let image = std::ptr::from_ref::<CGImage>(&icon.image).cast::<AnyObject>();
                    // SAFETY: a layer accepts a CGImage as its contents and keeps its own reference.
                    unsafe { l.setContents(Some(&*image)) };
                    l
                }
                None => stage.symbol("arrow.up.left.and.arrow.down.right", 12.0, c),
            };
            stage.content.addSublayer(&l);
            stage.arrive(&l, 0.1 + 0.018 * i as f64, 0.7);
            spots.push((cell, i));
        }
        stage.clip();
        let (gone, left) = (Cell::new(false), Cell::new(Instant::now()));
        let me = Rc::new(Self { stage, spots, icons, folder: folder.clone(), gone, left });
        let weak = Rc::downgrade(&me);
        me.stage.on_click(move |x, y| {
            if let (Some(s), Some(m)) = (weak.upgrade(), MainThreadMarker::new()) {
                s.click(m, x, y);
            }
        });
        let weak = Rc::downgrade(&me);
        me.stage.on_press(move || {
            if let (Some(s), Some(m)) = (weak.upgrade(), MainThreadMarker::new()) {
                s.leave();
                s.folder.unfold(m);
            }
        });
        me.stage.order(true);
        me.stage.bend(body(half, depth), LIVELY);
        me.stage.shine(STAGE.0 / 2.0 - half * 0.4, depth * 0.8, 0.5, (190.0, 80.0));
        let weak = Rc::downgrade(&me);
        every(0.1, move || {
            let Some(s) = weak.upgrade().filter(|s| !s.gone.get()) else { return false };
            // Longer at first, for the way from the folder to the sheet.
            if s.stage.touched() || MainThreadMarker::new().is_some_and(in_bar) {
                s.left.set(Instant::now());
            } else if s.left.get().elapsed().as_secs_f64() > 0.7 {
                s.leave();
                return false;
            }
            true
        });
        SHEET.set(Some(me));
    }
    fn leave(self: &Rc<Self>) {
        if self.gone.replace(true) {
            return;
        }
        self.stage.leave(&self.stage.content, 0.1, 1.0);
        self.stage.bend(body(20.0, 0.0), CALM);
        self.stage.shine(STAGE.0 / 2.0, -60.0, 0.0, (120.0, 80.0));
        let me = self.clone();
        every(0.6, move || {
            me.stage.order(false);
            SHEET.with_borrow_mut(|s| {
                if s.as_ref().is_some_and(|s| Rc::ptr_eq(s, &me)) {
                    *s = None;
                }
            });
            false
        });
    }
    fn click(self: &Rc<Self>, m: MainThreadMarker, x: f64, y: f64) {
        let (x, y) = self.stage.inside(x, y);
        let hit = self.spots.iter().find(|(r, _)| {
            (r.origin.x..r.origin.x + r.size.width).contains(&x)
                && (r.origin.y..r.origin.y + r.size.height).contains(&y)
        });
        self.leave();
        let Some((_, i)) = hit else { return };
        // The menu of an icon opens where the icon is, so it has to be there first.
        self.folder.unfold(m);
        if let Some(icon) = self.icons.get(*i) {
            let (pid, number) = (icon.pid, icon.number);
            std::thread::spawn(move || open(pid, number));
        }
    }
}

/// Presses an icon of another app once it is back in the bar. Where that is not possible the icons are in sight now, and
/// the person can press it there.
fn open(pid: i32, number: u32) {
    let end = Instant::now() + Duration::from_millis(1200);
    let at = loop {
        std::thread::sleep(Duration::from_millis(60));
        if let Some(w) = windows(false).into_iter().find(|w| w.number == number) {
            break w.at;
        }
        if Instant::now() > end {
            return;
        }
    };
    if pid == own() || crate::windows::require_access().is_err() {
        return;
    }
    let items = Element::app(pid).element("AXExtrasMenuBar").and_then(|b| b.elements("AXChildren")).unwrap_or_default();
    let there = |e: &&Element| e.bounds().is_ok_and(|b| (b.x + b.w / 2.0 - at.x - at.w / 2.0).abs() < 6.0);
    if let Some(item) = items.iter().find(there) {
        // The answer comes when the menu closes again, so not hearing one in time is a good sign.
        let _ = item.press("AXPress");
    }
}

/// Puts the folder into the bar with everything left of it put away, or takes it out again.
pub fn fold(m: MainThreadMarker, how: Option<Folding>) -> AppResult<()> {
    let Some(how) = how else {
        if let Some(s) = SHEET.take() {
            s.gone.set(true);
            s.stage.order(false);
        }
        drop(FOLDED.take());
        return Ok(());
    };
    if let Some(f) = FOLDED.with_borrow(Clone::clone) {
        f.how.set(how);
        return Ok(());
    }
    let f = Folder::new(m, how).ok_or_else(|| AppError::internal("메뉴 막대에 폴더를 넣지 못했습니다."))?;
    FOLDED.set(Some(f));
    // The system needs a moment to give both their places.
    every(0.5, || {
        if let (Some(f), Some(m)) = (FOLDED.with_borrow(Clone::clone), MainThreadMarker::new()) {
            if f.turn.get() == 0 {
                f.set(m, false);
            }
        }
        false
    });
    Ok(())
}

/// Whether the icons are put away, if there is a folder, and how many are.
pub fn folded(m: MainThreadMarker) -> Option<(bool, usize)> {
    let f = FOLDED.with_borrow(Clone::clone)?;
    let at = f.frame(m, &f.folder)?;
    Some((!f.open.get(), if f.open.get() { 0 } else { hidden(&windows(true), &at).len() }))
}
/// As a press on the folder.
pub fn press_folder(m: MainThreadMarker) {
    if let Some(f) = FOLDED.with_borrow(Clone::clone) {
        f.press(m, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(m: &Matrix, c: [f32; 3]) -> [f32; 4] {
        std::array::from_fn(|i| {
            let r = &m.0[i * 5..i * 5 + 5];
            (r[0] * c[0] + r[1] * c[1] + r[2] * c[2] + r[3] + r[4]).clamp(0.0, 1.0)
        })
    }
    /// A bar of one ground with a block of words in the middle.
    fn bar(ground: [u8; 3], words: [u8; 3]) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..48 {
            for x in 0..200 {
                let c = if (14..34).contains(&y) && (20..60).contains(&x) { words } else { ground };
                v.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        v
    }
    const DARK: Reading = Reading { ground: [0.3, 0.3, 0.26], bright: true };
    const PALE: Reading = Reading { ground: [0.8, 0.82, 0.85], bright: false };

    #[test]
    fn a_bar_is_read_from_its_bare_rows() {
        let r = Reading::of(&bar([70, 72, 60], [255; 3]), 200, 48).unwrap();
        assert!(r.bright && (r.ground[0] - 70.0 / 255.0).abs() < 0.01);
        assert!(!Reading::of(&bar([210, 214, 220], [20; 3]), 200, 48).unwrap().bright);
        // Without a word in it the ground decides.
        assert!(Reading::of(&bar([40; 3], [40; 3]), 200, 48).unwrap().bright);
        assert!(Reading::of(&[0; 40], 5, 2).is_none());
    }
    #[test]
    fn the_new_ground_covers_ground_and_nothing_else() {
        let left = |r: &Reading, c| (0..3).map(|k| apply(&hole(r, k), c)[3]).product::<f32>();
        for (r, word) in [(DARK, [1.0; 3]), (PALE, [0.0; 3])] {
            assert_eq!(left(&r, r.ground), 1.0);
            assert_eq!(left(&r, word), 0.0);
        }
        // A strong colour and a middling grey stay as well.
        assert!(left(&DARK, [0.1, 0.4, 1.0]) < 0.01 && left(&DARK, [0.62; 3]) < 0.1);
    }
    #[test]
    fn words_take_the_colour_and_the_ground_does_not() {
        for color in [[1.0, 0.6, 0.2], [0.05, 0.1, 0.3]] {
            for (r, word) in [(DARK, [1.0; 3]), (PALE, [0.0; 3])] {
                let near = |a: [f32; 4], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 0.02);
                assert!(near(apply(&ink(&r, color), word), color));
                assert!(apply(&ink(&r, color), word)[3] > 0.99 && apply(&ink(&r, color), r.ground)[3] < 0.01);
                let cut = |v: [f32; 4]| -> [f32; 4] {
                    std::array::from_fn(|k| match color.get(k) {
                        Some(c) if paper(color) > 0.5 => v[k].max(*c),
                        Some(c) => v[k].min(*c),
                        None => v[k],
                    })
                };
                let (on, off) = (cut(apply(&print(&r, color), word)), cut(apply(&print(&r, color), r.ground)));
                assert!(near(on, color) && near(off, [paper(color); 3]));
                let a = around(color);
                assert!(apply(&a, [on[0], on[1], on[2]])[3] < 0.02 && apply(&a, [off[0], off[1], off[2]])[3] > 0.98);
            }
        }
    }
    fn window(layer: i64, x: f64, w: f64, seen: bool) -> Window {
        Window { number: 1, pid: 1, layer, at: Rect::new(x, 0.0, w, 24.0), seen }
    }
    #[test]
    fn only_a_bar_that_stands_still_counts() {
        let screen = Rect::new(0.0, 0.0, 1280.0, 800.0);
        assert!(bar_of(&[window(BAR, 0.0, 1280.0, true)], &screen).is_some());
        let mut away = window(BAR, 0.0, 1280.0, true);
        away.at.y = -24.0;
        assert!(bar_of(&[away, window(BAR, 1280.0, 1280.0, true), window(BAR, 0.0, 400.0, true)], &screen).is_none());
    }
    #[test]
    fn what_was_pushed_away_is_found_in_its_order() {
        // As measured on macOS 15.7: the divider ends at the folder, and items without a place wait at the left end.
        let folder = Rect::new(713.0, 0.0, 40.0, 24.0);
        let all = [
            window(ITEMS, -4335.0, 32.0, false),
            window(ITEMS, -4532.0, 38.0, false),
            window(ITEMS, -4303.0, 5016.0, false),
            window(ITEMS, 0.0, 48.0, false),
            window(ITEMS, 753.0, 38.0, true),
        ];
        let x: Vec<f64> = hidden(&all, &folder).iter().map(|w| w.at.x).collect();
        assert_eq!(x, [-4532.0, -4335.0]);
        assert!(beside(&all[2].at, &folder) && !beside(&Rect::new(600.0, 0.0, 16.0, 24.0), &folder));
    }
    #[test]
    fn icons_stand_in_rows_that_fit() {
        let (cells, wide, count) = rows(&[38.0, 149.0, 47.0, 120.0, 900.0]);
        assert_eq!(cells[0], (0.0, 0, CELL));
        assert_eq!((cells[3].1, cells[4], count), (1, (0.0, 2, ACROSS), 3));
        assert!(wide <= ACROSS && cells.iter().all(|(x, _, w)| x + w <= ACROSS));
        assert_eq!(rows(&[]).2, 0);
    }
    #[test]
    fn black_icons_turn_white_and_coloured_ones_stay() {
        let mut black = [0, 0, 0, 255, 0, 0, 0, 0];
        turn_over(&mut black);
        assert_eq!(black, [255, 255, 255, 255, 0, 0, 0, 0]);
        let mut red = [90, 10, 10, 255];
        turn_over(&mut red);
        assert_eq!(red, [90, 10, 10, 255]);
    }
}

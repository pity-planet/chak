//! Fingers on the trackpad. What they mean is decided in `fingers.rs` of the Mac, which knows nothing of any system; this is
//! the way to and from Windows. A precision trackpad tells every app that asks where its fingers are, also one that is not
//! in front. Nothing is held back unless a movement is one of ours or may still become one: only then a hook looks at what
//! the system makes of the same fingers, a click, a scroll or a step of the pointer.

use ol_core::{AppError, AppResult};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[path = "../../platform-macos/src/swipe/fingers.rs"]
#[allow(dead_code)]
mod fingers;
use fingers::{Answer, Beside, Finger, Kind, Pad, Reader, Step};
pub use fingers::{Swipe, Wanted};

pub type Listener = Arc<dyn Fn(Swipe) + Send + Sync>;
/// Left and right: from which side a swipe means nothing now.
pub type Sides = Arc<dyn Fn() -> [bool; 2] + Send + Sync>;

/// Pages and usages of the standard for trackpads.
const DIGITIZER: u16 = 0x0d;
const TOUCHPAD: u16 = 0x05;
const TIP: u16 = 0x42;
const CONFIDENCE: u16 = 0x47;
const CONTACT: u16 = 0x51;
const COUNT: u16 = 0x54;
const DESKTOP: u16 = 0x01;
const X: u16 = 0x30;
const Y: u16 = 0x31;
const BUTTONS: u16 = 0x09;
/// Marks clicks that are sent again.
const OURS: usize = 0x4f4c_5357;
/// The click of a tap comes so soon after the finger has left.
const TAPPED: Duration = Duration::from_millis(450);

/// The places of one axis: the numbers a report has, and how many millimetres they are.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Axis {
    from: f64,
    to: f64,
    long: f64,
}
impl Axis {
    /// Out of the description of a device: its numbers, their length, and the unit with a power of ten.
    fn new(logical: (i32, i32), physical: (i32, i32), unit: u32, exponent: u32, usual: f64) -> Self {
        // Four bits with a sign.
        let e = if exponent & 0xf > 7 { (exponent & 0xf) as i32 - 16 } else { (exponent & 0xf) as i32 };
        let one = match unit {
            0x13 => 25.4,
            0x11 => 10.0,
            _ => 0.0,
        };
        let long = f64::from(physical.1 - physical.0) * 10f64.powi(e) * one;
        // One that does not say how large it is, or says nonsense, counts as a usual one.
        let long = if (30.0..=300.0).contains(&long) { long } else { usual };
        Self { from: f64::from(logical.0), to: f64::from(logical.1), long }
    }
    fn at(&self, v: u32) -> f64 {
        (f64::from(v) - self.from) / (self.to - self.from).max(1.0) * self.long
    }
}
struct Device {
    /// How to read its reports, as the system gives it. Aligned for the numbers in it.
    about: Vec<u64>,
    /// One collection for each finger a report has room for.
    links: Vec<u16>,
    x: Axis,
    y: Axis,
    sure: bool,
}
impl Device {
    fn data(&self) -> PHIDP_PREPARSED_DATA {
        PHIDP_PREPARSED_DATA(self.about.as_ptr() as isize)
    }
    fn new(h: HANDLE) -> Option<Self> {
        let mut n = 0;
        // SAFETY: asked for the size first, then for as much into a buffer of that size.
        let about = unsafe {
            GetRawInputDeviceInfoW(Some(h), RIDI_PREPARSEDDATA, None, &mut n);
            if n == 0 {
                return None;
            }
            let mut about = vec![0u64; n as usize / 8 + 1];
            let got = GetRawInputDeviceInfoW(Some(h), RIDI_PREPARSEDDATA, Some(about.as_mut_ptr().cast()), &mut n);
            (got != u32::MAX && got > 0).then_some(about)?
        };
        let mut me = Self {
            about,
            links: Vec::new(),
            x: Axis { from: 0.0, to: 1.0, long: 1.0 },
            y: Axis { from: 0.0, to: 1.0, long: 1.0 },
            sure: false,
        };
        // SAFETY: the description lives as long as it is read, and both lists are as long as the system said.
        unsafe {
            let mut caps = HIDP_CAPS::default();
            HidP_GetCaps(me.data(), &mut caps).ok().ok()?;
            let mut count = caps.NumberInputValueCaps;
            let mut all = vec![HIDP_VALUE_CAPS::default(); usize::from(count)];
            HidP_GetValueCaps(HidP_Input, all.as_mut_ptr(), &mut count, me.data()).ok().ok()?;
            all.truncate(usize::from(count));
            let usage = |c: &HIDP_VALUE_CAPS| {
                if c.IsRange != 0 {
                    c.Anonymous.Range.UsageMin
                } else {
                    c.Anonymous.NotRange.Usage
                }
            };
            for c in &all {
                match (c.UsagePage, usage(c)) {
                    (DESKTOP, u) if u == X || u == Y => {
                        let (logical, physical) = ((c.LogicalMin, c.LogicalMax), (c.PhysicalMin, c.PhysicalMax));
                        let axis = Axis::new(logical, physical, c.Units, c.UnitsExp, if u == X { 119.0 } else { 80.0 });
                        if u == X {
                            me.x = axis;
                        } else {
                            me.y = axis;
                        }
                    }
                    (DIGITIZER, CONTACT) => me.links.push(c.LinkCollection),
                    _ => {}
                }
            }
            let mut count = caps.NumberInputButtonCaps;
            let mut all = vec![HIDP_BUTTON_CAPS::default(); usize::from(count)];
            if HidP_GetButtonCaps(HidP_Input, all.as_mut_ptr(), &mut count, me.data()).is_ok() {
                me.sure = all.iter().take(usize::from(count)).any(|c| {
                    let one = if c.IsRange != 0 {
                        (c.Anonymous.Range.UsageMin..=c.Anonymous.Range.UsageMax).contains(&CONFIDENCE)
                    } else {
                        c.Anonymous.NotRange.Usage == CONFIDENCE
                    };
                    c.UsagePage == DIGITIZER && one
                });
            }
        }
        me.links.sort_unstable();
        me.links.dedup();
        (!me.links.is_empty()).then_some(me)
    }
    fn value(&self, report: &[u8], page: u16, link: u16, usage: u16) -> Option<u32> {
        let mut v = 0;
        // SAFETY: a whole report of this device, and a live output.
        unsafe { HidP_GetUsageValue(HidP_Input, page, Some(link), usage, &mut v, self.data(), report) }
            .is_ok()
            .then_some(v)
    }
    fn pressed(&self, report: &mut [u8], page: u16, link: u16) -> Vec<u16> {
        let mut all = [0u16; 16];
        let mut n = all.len() as u32;
        // SAFETY: as above; the list is as long as it says.
        let ok = unsafe { HidP_GetUsages(HidP_Input, page, Some(link), all.as_mut_ptr(), &mut n, self.data(), report) };
        if ok.is_ok() {
            all[..n as usize].to_vec()
        } else {
            Vec::new()
        }
    }
}
/// Fingers of one moment. A device may need several reports to tell all of them: the first says how many there are.
#[derive(Debug, Default)]
struct Frame {
    fingers: Vec<(usize, f64, f64)>,
    wanted: usize,
    seen: usize,
}
impl Frame {
    /// How many of the places in this report count.
    fn begin(&mut self, count: usize, room: usize) -> usize {
        if count > 0 {
            *self = Self { wanted: count, ..Self::default() };
        }
        let here = room.min(self.wanted - self.seen);
        self.seen += here;
        here
    }
    /// All fingers, once every report has come.
    fn done(&self) -> bool {
        self.seen >= self.wanted
    }
}

/// A click that waits: which button, and whether it goes down.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Click {
    button: usize,
    down: bool,
}
/// Where all fingers are at one moment, in millimetres from the upper left corner of the trackpad, each with a number.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Moment {
    pub fingers: Vec<(usize, f64, f64)>,
    pub pressed: bool,
    pub long: (f64, f64),
}
/// Makes moments of what trackpads report.
#[derive(Default)]
pub(crate) struct Reports {
    devices: HashMap<isize, Option<Device>>,
    frame: Frame,
}
impl Reports {
    pub fn read(&mut self, input: HRAWINPUT) -> Vec<Moment> {
        let head = size_of::<RAWINPUTHEADER>() as u32;
        let mut n = 0;
        // SAFETY: asked for the size first, then for as much into an aligned buffer of that size.
        let (buffer, raw) = unsafe {
            GetRawInputData(input, RID_INPUT, None, &mut n, head);
            let mut buffer = vec![0u64; n as usize / 8 + 1];
            if n == 0
                || GetRawInputData(input, RID_INPUT, Some(buffer.as_mut_ptr().cast::<c_void>()), &mut n, head) != n
            {
                return Vec::new();
            }
            let raw = buffer.as_ptr().cast::<RAWINPUT>();
            (buffer, raw)
        };
        // SAFETY: written by the system above; the reports lie behind the header and are as many and long as it says.
        let (device, size, count, first) = unsafe {
            if (*raw).header.dwType != RIM_TYPEHID.0 {
                return Vec::new();
            }
            let hid = &raw const (*raw).data.hid;
            let (size, count) = ((*hid).dwSizeHid as usize, (*hid).dwCount as usize);
            ((*raw).header.hDevice, size, count, (&raw const (*hid).bRawData).cast::<u8>())
        };
        let start = first as usize - buffer.as_ptr() as usize;
        if size == 0 || start + size * count > buffer.len() * 8 {
            return Vec::new();
        }
        let known = self.devices.entry(device.0 as isize).or_insert_with(|| Device::new(device));
        let Some(known) = known.as_ref() else { return Vec::new() };
        let mut out = Vec::new();
        for i in 0..count {
            // SAFETY: within the buffer, as checked above.
            let mut report = unsafe { std::slice::from_raw_parts(first.add(i * size), size) }.to_vec();
            let fingers = known.value(&report, DIGITIZER, 0, COUNT).unwrap_or(0) as usize;
            let here = self.frame.begin(fingers, known.links.len());
            for link in known.links.iter().take(here) {
                let on = known.pressed(&mut report, DIGITIZER, *link);
                // A palm says of itself that it is none, where the device knows.
                if !on.contains(&TIP) || known.sure && !on.contains(&CONFIDENCE) {
                    continue;
                }
                let v = |page, usage| known.value(&report, page, *link, usage);
                let (Some(id), Some(x), Some(y)) = (v(DIGITIZER, CONTACT), v(DESKTOP, X), v(DESKTOP, Y)) else {
                    continue;
                };
                self.frame.fingers.push((id as usize, known.x.at(x), known.y.at(y)));
            }
            let pressed = known.pressed(&mut report, BUTTONS, 0).contains(&1);
            if self.frame.done() {
                let fingers = std::mem::take(&mut self.frame.fingers);
                out.push(Moment { fingers, pressed, long: (known.x.long, known.y.long) });
            }
        }
        out
    }
}
/// The trackpads tell this window where their fingers are, also while another one is in front.
pub(crate) fn listen(h: HWND) -> bool {
    let d = RAWINPUTDEVICE { usUsagePage: DIGITIZER, usUsage: TOUCHPAD, dwFlags: RIDEV_INPUTSINK, hwndTarget: h };
    // SAFETY: one device of the size that is told.
    is_there() && unsafe { RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32) }.is_ok()
}
pub type Aside = Arc<dyn Fn(bool) + Send + Sync>;
static ASIDE: Mutex<Option<Aside>> = Mutex::new(None);
/// Who hears of three fingers that go to a side; true is to the right. Counts from the next `watch` on.
pub fn aside(tell: Option<Aside>) {
    *ASIDE.lock().unwrap_or_else(PoisonError::into_inner) = tell;
}
/// Three fingers to a side. That is no matter of the Mac, whose system has it for itself.
#[derive(Debug, Default)]
struct Three {
    from: Option<(f64, f64, Duration)>,
    over: bool,
}
impl Three {
    /// So far, in millimetres, so much more than up or down, and so soon.
    const FAR: f64 = 8.0;
    const CLEARLY: f64 = 1.4;
    const SOON: Duration = Duration::from_millis(1300);
    fn next(&mut self, at: Duration, f: &[(usize, f64, f64)]) -> Option<bool> {
        if f.is_empty() {
            *self = Self::default();
        }
        // A fourth one means something else, until all are off.
        self.over |= f.len() > 3 || self.from.is_some() && f.len() < 3;
        if f.len() != 3 || self.over {
            return None;
        }
        let (x, y) = (f.iter().map(|p| p.1).sum::<f64>() / 3.0, f.iter().map(|p| p.2).sum::<f64>() / 3.0);
        let (from, side, began) = *self.from.get_or_insert((x, y, at));
        let (dx, dy) = (x - from, (y - side).abs());
        self.over = at.saturating_sub(began) > Self::SOON;
        if self.over || dx.abs() < Self::FAR || dx.abs() < dy * Self::CLEARLY {
            return None;
        }
        self.over = true;
        Some(dx > 0.0)
    }
}
/// Whether Windows does something of its own with three fingers that go to a side.
pub fn is_taken() -> bool {
    use windows::Win32::System::Registry::*;
    let read = |name: PCWSTR| {
        let (mut v, mut n) = (0u32, 4u32);
        let at = w!("Software\\Microsoft\\Windows\\CurrentVersion\\PrecisionTouchPad");
        // SAFETY: a number of the size that is told.
        let r = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, at, name, RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n))
        };
        r.is_ok().then_some(v)
    };
    match read(w!("ThreeFingerSlideEnabled")) {
        Some(0) => false,
        // Chosen one by one.
        Some(0xffff) => [w!("ThreeFingerLeft"), w!("ThreeFingerRight")].into_iter().any(|n| read(n) != Some(0)),
        _ => true,
    }
}
struct State {
    three: Three,
    reader: Reader<Click>,
    tell: Listener,
    unmeant: Sides,
    began: Instant,
    reports: Reports,
    /// When fingers were last felt, whether the pad itself is pressed, and since when.
    touched: Option<Instant>,
    pressed: bool,
    clicked: Option<Instant>,
    hook: Option<HHOOK>,
    /// Where the pointer was when a finger landed at a side.
    pointer: Option<POINT>,
}
thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn typing() -> bool {
    // The keys people write with. Only whether one is down at this moment, and never which.
    // SAFETY: only reads the state of a key.
    (0x30..=0x5a).chain([0x08, 0x0d, 0x20]).any(|k| unsafe { GetAsyncKeyState(k) } < 0)
}
impl State {
    fn beside(&self) -> Beside {
        Beside { typed: typing(), pressed: self.pressed, clicked: self.clicked.map(|t| t.elapsed()) }
    }
    /// A report of a trackpad. What it says is told only after the borrow of the state has ended.
    fn report(&mut self, input: HRAWINPUT) -> Option<Swipe> {
        let mut out = None;
        for m in self.reports.read(input) {
            if let Some(right) = self.three.next(self.began.elapsed(), &m.fingers) {
                if let Some(tell) = ASIDE.lock().unwrap_or_else(PoisonError::into_inner).clone() {
                    crate::later::run(move || tell(right));
                }
            }
            if m.pressed && !self.pressed {
                self.clicked = Some(Instant::now());
            }
            self.pressed = m.pressed;
            let pad = Pad { w: m.long.0, h: m.long.1, clicks: true };
            if !m.fingers.is_empty() {
                self.touched = Some(Instant::now());
            }
            if self.reader.is_free() && !m.fingers.is_empty() {
                self.reader.pad = pad;
                self.reader.not_from((self.unmeant)());
            }
            let beside = Beside { typed: typing(), pressed: self.pressed, clicked: self.clicked.map(|t| t.elapsed()) };
            let now: Vec<Finger> = m.fingers.iter().map(|&(id, x, y)| Finger { id, x, y }).collect();
            out = self.reader.touches(self.began.elapsed(), &now, beside).or(out);
        }
        self.keep_pointer();
        out
    }
    /// The finger that goes along a side moves the pointer as well. It is put back to where it was at the landing.
    fn keep_pointer(&mut self) {
        match self.pointer {
            None if self.reader.may_slide() => {
                let mut p = POINT::default();
                // SAFETY: a live output.
                if unsafe { GetCursorPos(&mut p) }.is_ok() {
                    self.pointer = Some(p);
                }
            }
            // SAFETY: plain numbers.
            Some(p) if self.reader.slides() => drop(unsafe { SetCursorPos(p.x, p.y) }),
            Some(_) if !self.reader.may_slide() => self.pointer = None,
            _ => {}
        }
    }
    /// Lets clicks go that have waited long enough, and takes the hook or gives it back.
    fn settle(&mut self) -> Option<Swipe> {
        let at = self.began.elapsed();
        send_again(&self.reader.settle(at));
        let rested = self.reader.rested(at, self.beside());
        let hold = self.reader.holds(at);
        if hold && self.hook.is_none() {
            // SAFETY: a static function on this thread, which goes on taking its messages.
            self.hook = unsafe {
                let module = GetModuleHandleW(None).unwrap_or_default();
                SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(module.into()), 0).ok()
            };
        } else if !hold {
            self.release();
        }
        rested
    }
    fn release(&mut self) {
        if let Some(h) = self.hook.take() {
            // SAFETY: our own hook, and only once.
            let _ = unsafe { UnhookWindowsHookEx(h) };
        }
    }
}
/// Into the stream of input once more, from a thread that nobody waits for.
fn send_again(clicks: &[Click]) {
    if clicks.is_empty() {
        return;
    }
    let clicks = clicks.to_vec();
    crate::later::run(move || {
        let one = |c: &Click| {
            let flags = match (c.button, c.down) {
                (0, true) => MOUSEEVENTF_LEFTDOWN,
                (0, false) => MOUSEEVENTF_LEFTUP,
                (_, true) => MOUSEEVENTF_RIGHTDOWN,
                (_, false) => MOUSEEVENTF_RIGHTUP,
            };
            let mi = MOUSEINPUT { dwFlags: flags, dwExtraInfo: OURS, ..Default::default() };
            INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
        };
        let all: Vec<INPUT> = clicks.iter().map(one).collect();
        // SAFETY: a sized list of inputs.
        unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
    });
}
extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: handed on as it came.
    let pass = || unsafe { CallNextHookEx(None, code, w, l) };
    if code != HC_ACTION as i32 {
        return pass();
    }
    // SAFETY: valid for the length of the call, as the system promises for this hook.
    let e = unsafe { *(l.0 as *const MSLLHOOKSTRUCT) };
    let held = STATE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return false };
        let Some(s) = s.as_mut() else { return false };
        let at = s.began.elapsed();
        let button = match w.0 as u32 {
            WM_LBUTTONDOWN => Some((0, true)),
            WM_LBUTTONUP => Some((0, false)),
            WM_RBUTTONDOWN => Some((1, true)),
            WM_RBUTTONUP => Some((1, false)),
            WM_MOUSEMOVE => return s.reader.slides(),
            WM_MOUSEWHEEL => return s.reader.system(at, Kind::Scroll, Step::Go, Some(2)),
            WM_MOUSEHWHEEL => return s.reader.system(at, Kind::Scroll, Step::Go, Some(1)),
            _ => None,
        };
        let Some((button, down)) = button else { return false };
        if e.dwExtraInfo == OURS {
            s.reader.came_by();
            return false;
        }
        // A pad that is pressed says so itself. Everything else that comes just after a touch is a tap.
        let touch = !s.pressed && s.touched.is_some_and(|t| t.elapsed() < TAPPED);
        match s.reader.click(at, button, down, touch, || Click { button, down }) {
            Answer::Pass => false,
            Answer::Keep => true,
            Answer::After(mut first) => {
                // In their order: this one goes last, so it is sent again as well.
                first.push(Click { button, down });
                send_again(&first);
                true
            }
        }
    });
    if held {
        LRESULT(1)
    } else {
        pass()
    }
}

static RUNNING: Mutex<Option<(u32, JoinHandle<()>)>> = Mutex::new(None);
pub fn stop() {
    if let Some((id, thread)) = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).take() {
        // SAFETY: only asks that thread to leave its loop.
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = thread.join();
    }
}
/// The trackpads of this computer that tell where their fingers are.
fn pads() -> Vec<HANDLE> {
    let mut n = 0;
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    // SAFETY: asked for the number first, then for as many into a list of that length; each answer has its size in it.
    unsafe {
        GetRawInputDeviceList(None, &mut n, size);
        let mut all = vec![RAWINPUTDEVICELIST::default(); n as usize];
        let got = GetRawInputDeviceList(Some(all.as_mut_ptr()), &mut n, size);
        all.truncate(if got == u32::MAX { 0 } else { got as usize });
        let is_pad = |h: HANDLE| {
            let mut about = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
            let mut n = about.cbSize;
            GetRawInputDeviceInfoW(Some(h), RIDI_DEVICEINFO, Some((&raw mut about).cast()), &mut n) != u32::MAX
                && about.dwType == RIM_TYPEHID
                && (about.Anonymous.hid.usUsagePage, about.Anonymous.hid.usUsage) == (DIGITIZER, TOUCHPAD)
        };
        all.iter().map(|d| d.hDevice).filter(|h| is_pad(*h)).collect()
    }
}
pub fn is_there() -> bool {
    !pads().is_empty()
}
/// Starts listening, or stops when nothing is wanted. `unmeant` says, when a finger lands, from which side a swipe means
/// nothing now. Nobody takes this right away on Windows, so `lost` is never called.
pub fn watch(wanted: Wanted, unmeant: Sides, tell: Listener, _lost: impl FnOnce() + Send + 'static) -> AppResult<()> {
    stop();
    if wanted == Wanted::default() && ASIDE.lock().unwrap_or_else(PoisonError::into_inner).is_none() {
        return Ok(());
    }
    if !is_there() {
        return Err(AppError::unsupported("이 컴퓨터에는 손가락의 위치를 알려 주는 트랙패드가 없습니다."));
    }
    let (ready, started) = std::sync::mpsc::channel();
    let thread = std::thread::Builder::new().name("swipe".into()).spawn(move || {
        // SAFETY: a window that only takes messages, on the thread that owns it, and gone before that ends.
        unsafe {
            let parent = Some(HWND_MESSAGE);
            let made = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                parent,
                None,
                None,
                None,
            );
            let Ok(h) = made else {
                let _ = ready.send(None);
                return;
            };
            let ask = |flags, h| {
                let d = RAWINPUTDEVICE { usUsagePage: DIGITIZER, usUsage: TOUCHPAD, dwFlags: flags, hwndTarget: h };
                RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32)
            };
            if ask(RIDEV_INPUTSINK, h).is_err() {
                let _ = DestroyWindow(h);
                let _ = ready.send(None);
                return;
            }
            let pad = Pad { w: 119.0, h: 80.0, clicks: true };
            STATE.set(Some(State {
                three: Three::default(),
                reader: Reader::new(wanted, pad),
                tell: tell.clone(),
                unmeant,
                began: Instant::now(),
                reports: Reports::default(),
                touched: None,
                pressed: false,
                clicked: None,
                hook: None,
                pointer: None,
            }));
            let _ = ready.send(Some(GetCurrentThreadId()));
            follow();
            STATE.with_borrow_mut(|s| {
                if let Some(s) = s.as_mut() {
                    s.release();
                    // What still waits belongs to the app below.
                    send_again(&s.reader.let_go());
                }
            });
            STATE.set(None);
            let _ = ask(RIDEV_REMOVE, HWND::default());
            let _ = DestroyWindow(h);
        }
    });
    let failed = || AppError::internal("트랙패드의 손가락을 읽지 못했습니다.");
    let thread = thread.map_err(|_| failed())?;
    let id = started.recv_timeout(Duration::from_secs(3)).ok().flatten().ok_or_else(failed)?;
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some((id, thread));
    Ok(())
}
/// Takes the messages of the thread until it is told to end.
fn follow() {
    let with = |f: &mut dyn FnMut(&mut State) -> Option<Swipe>| {
        let said = STATE.with_borrow_mut(|s| s.as_mut().and_then(|s| f(s).map(|w| (s.tell.clone(), w))));
        // The fingers move the pointer of the phone right now.
        if let Some((tell, what)) = said.filter(|_| !crate::drive::is_on()) {
            tell(what);
        }
    };
    loop {
        let wait = STATE.with_borrow(|s| s.as_ref().map(|s| s.reader.patience(s.began.elapsed())));
        let Some(wait) = wait else { return };
        // SAFETY: waits for messages of this thread only, and a live record for each.
        unsafe {
            MsgWaitForMultipleObjectsEx(None, wait.as_millis() as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    return;
                }
                if m.message == WM_INPUT {
                    with(&mut |s| s.report(HRAWINPUT(m.lParam.0 as _)));
                    with(&mut State::settle);
                }
                DispatchMessageW(&m);
            }
        }
        with(&mut State::settle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_become_millimetres() {
        // As a trackpad of a Windows computer describes itself: hundredths of an inch.
        let x = Axis::new((0, 3751), (0, 469), 0x13, 14, 119.0);
        assert!((x.long - 119.126).abs() < 1e-6 && (x.at(3751) - x.long).abs() < 1e-9 && x.at(0) == 0.0);
        // In centimetres, and one that says nothing.
        assert!((Axis::new((0, 1000), (0, 1200), 0x11, 14, 119.0).long - 120.0).abs() < 1e-9);
        assert_eq!(Axis::new((0, 1000), (0, 0), 0, 0, 80.0).long, 80.0);
    }
    #[test]
    fn a_trackpad_of_this_computer_can_be_read() {
        for h in pads() {
            let d = Device::new(h).expect("describes itself");
            println!("room for {} fingers, {:.1} x {:.1} mm, palms {}", d.links.len(), d.x.long, d.y.long, d.sure);
            assert!(!d.links.is_empty() && d.x.long > d.y.long);
        }
    }
    #[test]
    fn fingers_of_several_reports_are_one_moment() {
        // Room for two in a report, and five of them: only the first report says how many.
        let mut f = Frame::default();
        assert_eq!((f.begin(5, 2), f.done()), (2, false));
        assert_eq!((f.begin(0, 2), f.done()), (2, false));
        assert_eq!((f.begin(0, 2), f.done()), (1, true));
        assert_eq!((f.begin(1, 5), f.done()), (1, true));
    }
    #[test]
    fn three_to_a_side_are_told_once() {
        let ms = Duration::from_millis;
        let at = |x: f64, y: f64, n: usize| (0..n).map(|i| (i, x + 18.0 * i as f64, y)).collect::<Vec<_>>();
        let go = |dx: f64, dy: f64, n: usize| {
            let mut t = Three::default();
            (0..20u32)
                .filter_map(|i| {
                    t.next(ms(8 * u64::from(i)), &at(40.0 + dx * f64::from(i), 40.0 + dy * f64::from(i), n))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!((go(1.0, 0.1, 3), go(-1.0, 0.0, 3)), (vec![true], vec![false]));
        assert!(go(0.2, 1.0, 3).is_empty() && go(1.0, 0.0, 2).is_empty() && go(1.0, 0.0, 4).is_empty());
    }
    #[test]
    fn two_from_the_right_side_are_a_swipe() {
        let pad = Pad { w: 119.1, h: 73.9, clicks: true };
        let mut r = Reader::<Click>::new(Wanted { outside: true, ..Wanted::default() }, pad);
        let mut said = None;
        for i in 0..20 {
            let x = 116.0 - f64::from(i) * 1.5;
            let now = [Finger { id: 0, x, y: 30.0 }, Finger { id: 1, x: x - 2.0, y: 48.0 }];
            said = said.or(r.touches(Duration::from_millis(8 * i as u64), &now, Beside::default()));
        }
        assert_eq!(said, Some(Swipe::FromRight));
    }
}

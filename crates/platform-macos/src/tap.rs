//! How loud a music player is, in four parts from low to high, and where its beats are. macOS hands the sound of one app
//! to a private device that only this process sees (Core Audio process tap, macOS 14.4). Every value is added to a few
//! running sums the moment it arrives and is gone: no sound is kept, written or passed on.

use objc2::msg_send;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_core_foundation::{CFRetained, CFString};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSOperatingSystemVersion, NSProcessInfo, NSString};
use ol_core::player::{LevelListener, Levels};
use ol_core::{AppError, AppResult, ErrorCode};
use std::cell::UnsafeCell;
use std::ffi::{c_void, CStr};
use std::ptr::{null, null_mut, NonNull};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

type ObjectId = u32;

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}
const fn global(s: &[u8; 4]) -> Address {
    Address { selector: u32::from_be_bytes(*s), scope: u32::from_be_bytes(*b"glob"), element: 0 }
}
const SYSTEM: ObjectId = 1;
const PROCESSES: Address = global(b"prs#");
const BUNDLE: Address = global(b"pbid");
const RATE: Address = global(b"nsrt");

#[repr(C)]
struct Buffer {
    channels: u32,
    bytes: u32,
    data: *const c_void,
}
#[repr(C)]
struct BufferList {
    count: u32,
    first: Buffer,
}
type IoProc = unsafe extern "C" fn(
    ObjectId,
    *const c_void,
    *const BufferList,
    *const c_void,
    *mut c_void,
    *const c_void,
    *mut c_void,
) -> i32;

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyDataSize(
        id: ObjectId,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
    ) -> i32;
    fn AudioObjectGetPropertyData(
        id: ObjectId,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn AudioHardwareCreateAggregateDevice(description: *const c_void, out: *mut ObjectId) -> i32;
    fn AudioHardwareDestroyAggregateDevice(id: ObjectId) -> i32;
    fn AudioDeviceCreateIOProcID(id: ObjectId, call: IoProc, client: *mut c_void, out: *mut *mut c_void) -> i32;
    fn AudioDeviceDestroyIOProcID(id: ObjectId, call: *mut c_void) -> i32;
    fn AudioDeviceStart(id: ObjectId, call: *mut c_void) -> i32;
    fn AudioDeviceStop(id: ObjectId, call: *mut c_void) -> i32;
}

/// The two calls older systems do not have, so they are looked up by name.
struct Calls {
    create: unsafe extern "C" fn(*const AnyObject, *mut ObjectId) -> i32,
    destroy: unsafe extern "C" fn(ObjectId) -> i32,
    description: &'static AnyClass,
}
fn calls() -> Option<Calls> {
    // The first systems with these calls did not ask the person properly.
    let since = NSOperatingSystemVersion { majorVersion: 14, minorVersion: 4, patchVersion: 0 };
    if !NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(since) {
        return None;
    }
    let find = |name: &CStr| {
        // SAFETY: a plain look-up among the libraries that are loaded anyway.
        NonNull::new(unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) })
    };
    let (create, destroy) = (find(c"AudioHardwareCreateProcessTap")?, find(c"AudioHardwareDestroyProcessTap")?);
    // SAFETY: the signatures are those of AudioHardwareTapping.h.
    unsafe {
        Some(Calls {
            create: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const AnyObject, *mut ObjectId) -> i32>(
                create.as_ptr(),
            ),
            destroy: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(ObjectId) -> i32>(destroy.as_ptr()),
            description: AnyClass::get(c"CATapDescription")?,
        })
    }
}
pub fn possible() -> bool {
    calls().is_some()
}

/// Some players let a helper of theirs make the sound.
fn belongs(process: &str, player: &str) -> bool {
    process.strip_prefix(player).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// What Core Audio calls the processes of a player that have to do with sound.
fn processes(player: &str) -> Vec<ObjectId> {
    let mut size = 0;
    // SAFETY: valid out-pointer; the property is a list of object numbers.
    if unsafe { AudioObjectGetPropertyDataSize(SYSTEM, &PROCESSES, 0, null(), &mut size) } != 0 {
        return Vec::new();
    }
    let mut all: Vec<ObjectId> = vec![0; size as usize / size_of::<ObjectId>()];
    // SAFETY: there is room for `size` bytes, and `size` comes back as what was written.
    if unsafe { AudioObjectGetPropertyData(SYSTEM, &PROCESSES, 0, null(), &mut size, all.as_mut_ptr().cast()) } != 0 {
        return Vec::new();
    }
    all.truncate(size as usize / size_of::<ObjectId>());
    all.retain(|id| {
        let (mut name, mut size): (*mut CFString, u32) = (null_mut(), size_of::<usize>() as u32);
        // SAFETY: the property is one CFString, which is ours afterwards.
        let name = unsafe {
            let failed = AudioObjectGetPropertyData(*id, &BUNDLE, 0, null(), &mut size, (&raw mut name).cast()) != 0;
            NonNull::new(name).filter(|_| !failed).map(|n| CFRetained::from_raw(n))
        };
        name.is_some_and(|n| belongs(&n.to_string(), player))
    });
    all
}

/// Where the four parts meet, in hertz.
const EDGES: [f32; 3] = [150.0, 800.0, 3500.0];

/// Parts the sound and keeps one running mean of the strength of each part. Runs on the thread of the sound, so it neither
/// waits nor allocates.
struct Filter {
    low: [[f32; 2]; 3],
    pull: [f32; 3],
    fade: f32,
    strength: [f32; 4],
}
impl Filter {
    fn new(rate: f32) -> Self {
        let pull = |hertz: f32| 1.0 - (-std::f32::consts::TAU * hertz / rate).exp();
        Self { low: [[0.0; 2]; 3], pull: EDGES.map(pull), fade: 1.0 - (-1.0 / (0.02 * rate)).exp(), strength: [0.0; 4] }
    }
    fn feed(&mut self, x: f32) {
        let mut below = [0.0; 3];
        for ((low, pull), out) in self.low.iter_mut().zip(self.pull).zip(&mut below) {
            low[0] += pull * (x - low[0]);
            low[1] += pull * (low[0] - low[1]);
            *out = low[1];
        }
        let parts = [below[0], below[1] - below[0], below[2] - below[1], x - below[2]];
        for (s, p) in self.strength.iter_mut().zip(parts) {
            *s += self.fade * (p * p - *s);
        }
    }
}

/// Turns strengths into levels from 0 to 1 that fill the range whether the music is quiet or loud, and finds the beats.
struct Gauge {
    top: [f32; 4],
    usual: f32,
    wait: f32,
    beat: f32,
}
/// Below this it is silence.
const FLOOR: f32 = 0.002;
impl Default for Gauge {
    fn default() -> Self {
        Self { top: [FLOOR; 4], usual: 0.0, wait: 0.0, beat: 0.0 }
    }
}
impl Gauge {
    fn step(&mut self, strength: [f32; 4], seconds: f32) -> Levels {
        let mut out = [0.0; 5];
        for ((s, top), out) in strength.iter().zip(&mut self.top).zip(&mut out) {
            let loud = s.max(0.0).sqrt();
            *top = loud.max(*top * (-seconds / 9.0).exp()).max(FLOOR);
            *out = if loud < FLOOR / 4.0 { 0.0 } else { (loud / *top).min(1.0) };
        }
        let low = strength[0].max(0.0).sqrt();
        self.wait -= seconds;
        self.beat *= (-seconds / 0.16).exp();
        if low > FLOOR && low > self.usual * 1.3 && self.wait <= 0.0 {
            (self.beat, self.wait) = (1.0, 0.2);
        }
        self.usual += (low - self.usual) * (1.0 - (-seconds / 0.35).exp());
        out[4] = if self.beat < 0.01 { 0.0 } else { self.beat };
        out
    }
}

struct Ear {
    /// Only the thread of the sound touches it.
    filter: UnsafeCell<Filter>,
    strength: [AtomicU32; 4],
}

unsafe extern "C" fn hear(
    _: ObjectId,
    _: *const c_void,
    input: *const BufferList,
    _: *const c_void,
    _: *mut c_void,
    _: *const c_void,
    client: *mut c_void,
) -> i32 {
    // SAFETY: Core Audio hands over a valid list for the duration of the call, the client is the `Ear` that outlives the
    // device, and the calls for one device never overlap. A tap delivers 32-bit floats, its channels interleaved.
    unsafe {
        let (Some(list), Some(ear)) = (input.as_ref(), client.cast::<Ear>().as_ref()) else { return 0 };
        let b = &list.first;
        if list.count == 0 || b.data.is_null() || b.channels == 0 {
            return 0;
        }
        let values = std::slice::from_raw_parts(b.data.cast::<f32>(), b.bytes as usize / size_of::<f32>());
        let filter = &mut *ear.filter.get();
        for frame in values.chunks_exact(b.channels as usize) {
            let x = frame.iter().sum::<f32>() / b.channels as f32;
            filter.feed(if x.is_finite() { x } else { 0.0 });
        }
        for (out, s) in ear.strength.iter().zip(filter.strength) {
            out.store(s.to_bits(), Ordering::Relaxed);
        }
    }
    0
}

/// Lives as long as somebody listens; dropping it takes the device and the tap away again.
pub struct Tap {
    calls: Calls,
    tap: ObjectId,
    device: ObjectId,
    call: *mut c_void,
    ear: Arc<Ear>,
    done: Arc<AtomicBool>,
    teller: Option<JoinHandle<()>>,
}
// SAFETY: numbers of Core Audio objects, which any thread may use; the filter belongs to the thread of the sound alone.
unsafe impl Send for Tap {}
// SAFETY: as above.
unsafe impl Sync for Ear {}
// SAFETY: as above.
unsafe impl Send for Ear {}

impl Tap {
    pub fn start(player: &str, listener: LevelListener) -> AppResult<Self> {
        let calls = calls().ok_or_else(|| AppError::unsupported("macOS 14.4부터 사용할 수 있습니다."))?;
        let of = processes(player);
        if of.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "음악 앱에서 나는 소리가 없습니다."));
        }
        let failed = |status: i32| AppError::internal(format!("음악 소리의 크기를 확인하지 못했습니다 ({status})."));
        let ear = Arc::new(Ear { filter: UnsafeCell::new(Filter::new(48_000.0)), strength: Default::default() });
        let mut me = Self { calls, tap: 0, device: 0, call: null_mut(), ear, done: Arc::default(), teller: None };
        let of: Vec<_> = of.into_iter().map(NSNumber::new_u32).collect();
        // SAFETY: the documented initialiser and properties of CATapDescription, with the types they are declared with.
        let uid: Retained<NSString> = unsafe {
            let new: Allocated<AnyObject> = msg_send![me.calls.description, alloc];
            let what: Retained<AnyObject> =
                msg_send![new, initStereoMixdownOfProcesses: &*NSArray::from_retained_slice(&of)];
            let _: () = msg_send![&*what, setPrivate: true];
            let status = (me.calls.create)(&*what, &mut me.tap);
            if status != 0 {
                return Err(failed(status));
            }
            let id: Retained<AnyObject> = msg_send![&*what, UUID];
            msg_send![&*id, UUIDString]
        };
        // Nothing but the tap is in the device: no microphone of an output device can come in with it.
        let text = |s: &str| Retained::into_super(Retained::into_super(NSString::from_str(s)));
        let yes = || Retained::into_super(Retained::into_super(Retained::into_super(NSNumber::new_bool(true))));
        let dict = |all: Vec<(&str, Retained<AnyObject>)>| {
            let (keys, values): (Vec<_>, Vec<_>) = all.into_iter().map(|(k, v)| (NSString::from_str(k), v)).unzip();
            let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
            NSDictionary::from_retained_objects(&keys, &values)
        };
        let part = dict(vec![("uid", text(&uid.to_string())), ("drift", yes())]);
        let parts = NSArray::from_retained_slice(&[part]);
        let about = dict(vec![
            ("name", text("Operating Layer")),
            ("uid", text(&format!("operating-layer-{uid}"))),
            ("private", yes()),
            ("tapautostart", yes()),
            ("taps", Retained::into_super(Retained::into_super(parts))),
        ]);
        // SAFETY: an NSDictionary is a CFDictionary; the out-pointers are valid, and what is made is undone in `drop`.
        unsafe {
            let status = AudioHardwareCreateAggregateDevice(Retained::as_ptr(&about).cast(), &mut me.device);
            if status != 0 {
                return Err(failed(status));
            }
            let (mut rate, mut size) = (0f64, size_of::<f64>() as u32);
            let known = AudioObjectGetPropertyData(me.device, &RATE, 0, null(), &mut size, (&raw mut rate).cast()) == 0;
            if known && rate >= 8000.0 {
                // Nothing runs yet, so nobody else is at the filter.
                *me.ear.filter.get() = Filter::new(rate as f32);
            }
            let client = Arc::as_ptr(&me.ear).cast_mut().cast();
            let mut status = AudioDeviceCreateIOProcID(me.device, hear, client, &mut me.call);
            if status == 0 {
                status = AudioDeviceStart(me.device, me.call);
            }
            if status != 0 {
                return Err(failed(status));
            }
        }
        let (ear, done) = (me.ear.clone(), me.done.clone());
        me.teller = Some(std::thread::spawn(move || {
            const TURN: Duration = Duration::from_millis(33);
            let mut gauge = Gauge::default();
            while !done.load(Ordering::Relaxed) {
                let strength = std::array::from_fn(|i| f32::from_bits(ear.strength[i].load(Ordering::Relaxed)));
                listener(gauge.step(strength, TURN.as_secs_f32()));
                std::thread::sleep(TURN);
            }
        }));
        Ok(me)
    }
}
impl Drop for Tap {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
        // SAFETY: exactly what was made above, in the opposite order. `AudioDeviceStop` returns after the last call.
        unsafe {
            if !self.call.is_null() {
                AudioDeviceStop(self.device, self.call);
                AudioDeviceDestroyIOProcID(self.device, self.call);
            }
            if self.device != 0 {
                AudioHardwareDestroyAggregateDevice(self.device);
            }
            if self.tap != 0 {
                (self.calls.destroy)(self.tap);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(hertz: f32) -> [f32; 4] {
        let mut f = Filter::new(48_000.0);
        for i in 0..24_000 {
            f.feed((std::f32::consts::TAU * hertz * i as f32 / 48_000.0).sin() * 0.5);
        }
        f.strength
    }

    #[test]
    fn every_part_hears_its_own_tones() {
        for (part, hertz) in [50.0, 350.0, 1700.0, 9000.0].into_iter().enumerate() {
            let s = heard(hertz);
            let most = (0..4).max_by(|a, b| s[*a].total_cmp(&s[*b])).unwrap();
            assert_eq!(most, part, "{hertz} Hz: {s:?}");
        }
    }

    #[test]
    fn beats_are_counted_once_and_silence_is_nothing() {
        let mut g = Gauge::default();
        let (mut beats, mut last) = (0, 0.0);
        // Two beats a second for four seconds, each a tenth of a second long, over a quiet hum.
        for turn in 0..120 {
            let low = if turn % 15 < 3 { 0.04 } else { 0.0004 };
            let l = g.step([low, 0.001, 0.001, 0.0], 1.0 / 30.0);
            assert!(l.iter().all(|v| (0.0..=1.0).contains(v)), "{l:?}");
            beats += i32::from(l[4] > last);
            last = l[4];
        }
        assert_eq!(beats, 8);
        for _ in 0..60 {
            g.step([0.0; 4], 1.0 / 30.0);
        }
        assert_eq!(g.step([0.0; 4], 1.0 / 30.0), [0.0; 5]);
    }

    #[test]
    fn quiet_music_moves_as_much_as_loud_music() {
        let run = |k: f32| {
            let mut g = Gauge::default();
            for _ in 0..30 {
                g.step([k, k, k, k], 1.0 / 30.0);
            }
            g.step([k / 4.0; 4], 1.0 / 30.0)
        };
        assert!((run(0.0016)[1] - run(0.16)[1]).abs() < 0.02);
    }

    #[test]
    fn helpers_belong_to_their_player_and_namesakes_do_not() {
        assert!(belongs("com.spotify.client", "com.spotify.client"));
        assert!(belongs("com.spotify.client.helper", "com.spotify.client"));
        assert!(!belongs("com.apple.MusicRecognition", "com.apple.Music"));
        assert!(!belongs("com.apple", "com.apple.Music"));
    }
}

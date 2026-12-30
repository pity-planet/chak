//! A phone in use: its pictures come out here, and fingers, keys and what was copied go in. Everything runs through one open
//! way, on the thread that asks for it, which also draws.

use crate::link::Way;
use crate::pair::Keys;
use idevice::services::core_device::hid::{
    ButtonState, IndigoHidClient, KeyboardUsage, MainKeyboardService, TouchscreenContact, UniversalHidServiceClient,
};
use idevice::services::core_device::{
    CoreDeviceServiceClient, DataInclusionPolicy, PasteboardPayload, PasteboardServiceClient, PasteboardSnapshot,
    GENERAL_PASTEBOARD, UTI_PNG,
};
use idevice::ReadWrite;
use std::net::IpAddr;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

type Stream = Box<dyn ReadWrite>;
type Fault = String;

/// A finger on the glass: which one, and where as a share of it. `down` is false once, when it leaves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Finger {
    pub id: u8,
    pub x: f64,
    pub y: f64,
    pub down: bool,
}
#[derive(Debug)]
pub enum Give {
    /// All fingers of one moment.
    Touch(Vec<Finger>),
    /// All keys that are held, as a keyboard tells them: the ones that go with others, nothing, and up to six.
    Keys([u8; 8]),
    /// A button of the phone itself, by the page and the number that the standard has for it.
    Button(u16, u16, bool),
    /// Becomes what was copied on the phone. Says whether it did.
    Put(Copied, Sender<bool>),
    /// What was copied there since this app has looked last.
    Take(Sender<Option<Copied>>),
    /// Brings an app of the phone, by its identifier, with an address to go to.
    Open(String, Option<String>),
}
#[derive(Debug, Clone, PartialEq)]
pub enum Copied {
    Text(String),
    /// Bytes, and what they are in the words of Apple.
    Thing(String, Vec<u8>),
}
// RTP sequence gaps can also be reordering. A single burst never ends a session.
fn loss_run(run: u8, received: u32, missing: u32) -> u8 {
    if missing >= 4 && missing.saturating_mul(20) >= received.saturating_add(missing) {
        run.saturating_add(1)
    } else {
        0
    }
}
#[test]
fn fading_requires_three_consecutive_bad_windows() {
    let mut run = 0;
    for (lost, expected) in [(7, 1), (0, 0), (6, 1), (3, 0), (8, 1), (9, 2), (10, 3)] {
        run = loss_run(run, 90, lost);
        assert_eq!(run, expected);
    }
    assert_eq!(loss_run(2, 1200, 5), 0);
    assert_eq!(loss_run(2, 76, 4), 3);
    assert_eq!(loss_run(2, 77, 4), 0);
}

const MAX_BATCH: usize = 4;
fn deliver(batch: &[Vec<u8>], got: &mut impl FnMut(Got<'_>) -> bool) -> bool {
    batch.iter().enumerate().all(|(i, data)| got(Got::Picture(data, i + 1 == batch.len())))
}

#[test]
fn synthetic_burst() {
    for limit in [1, MAX_BATCH] {
        let mut decoded = 0;
        let mut presents = 0;
        let mut delays = Vec::new();
        let input = vec![7u8; 256 * 256];
        let mut surface = vec![0u8; input.len()];
        let begin = Instant::now();
        for _ in 0..120 {
            let mut us = 0;
            let frames: Vec<_> = (0..4).map(|i| vec![i; 256]).collect();
            for batch in frames.chunks(limit) {
                assert!(deliver(batch, &mut |event| {
                    let Got::Picture(data, last) = event else { unreachable!() };
                    assert_eq!(usize::from(data[0]), decoded % 4);
                    decoded += 1;
                    us += 1000;
                    if last {
                        // Repeatable CPU upload proxy. No GPU, driver, timer or device access.
                        surface.copy_from_slice(std::hint::black_box(&input));
                        std::hint::black_box(&surface);
                        us += 4000;
                        presents += 1;
                    }
                    true
                }));
            }
            delays.push(us);
        }
        assert_eq!(decoded, 480);
        assert_eq!(presents, 480 / limit);
        assert_eq!(delays, vec![4000 + 16000 / limit; 120]);
        println!(
            "batch={limit} decoded={decoded} presents={presents} simulated_us={} copy_run_us={}",
            delays[0],
            begin.elapsed().as_micros()
        );
    }
}

pub enum Got<'a> {
    /// It can be used; which one it is, as Apple counts them, where, and how large its glass is, if it says so.
    Open(String, IpAddr, Option<Glass>),
    /// Whole, as HEVC with its marks.
    Picture(&'a [u8], bool),
    /// Nothing has changed for a moment.
    Quiet,
    Fading,
    /// Somebody has copied this on the phone.
    Copied(Copied),
}

/// The glass of a phone as it is held upright: its pixels, how many of them make a point, and how high it is in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    pub pixels: (f64, f64),
    pub by: f64,
    pub long: f64,
}
fn glass(v: &plist::Value) -> Option<Glass> {
    let number = |v: &plist::Value| v.as_real().or_else(|| v.as_signed_integer().map(|n| n as f64));
    let two = |d: &plist::Dictionary, k: &str| {
        let a = d.get(k)?.as_array()?;
        Some((number(a.first()?)?, number(a.get(1)?)?)).filter(|p| p.0 > 0.0 && p.1 > 0.0)
    };
    let all: Vec<_> =
        v.as_dictionary()?.get("displays")?.as_array()?.iter().filter_map(|d| d.as_dictionary()).collect();
    let own = |d: &&&plist::Dictionary| d.get("external").and_then(|e| e.as_boolean()) == Some(false);
    let lit = |d: &&&plist::Dictionary| d.get("backlightState").and_then(|b| b.as_string()).is_some_and(|b| b != "off");
    // One that folds has two, and only one of them is lit.
    let d = all.iter().filter(own).find(lit).or_else(|| all.iter().find(own))?;
    let (w, h) = two(d, "nativeSize")?;
    let inches = two(d, "physicalSize")?;
    let by = d.get("pointScale").and_then(number).filter(|b| (1.0..=4.0).contains(b)).unwrap_or(3.0);
    let long = inches.0.max(inches.1) * 25.4;
    (100.0..=400.0).contains(&long).then_some(Glass { pixels: (w.min(h), w.max(h)), by, long })
}
struct Info(CoreDeviceServiceClient<Stream>);
impl idevice::RsdService for Info {
    fn rsd_service_name() -> std::borrow::Cow<'static, str> {
        "com.apple.coredevice.deviceinfo".into()
    }
    async fn from_stream(stream: Stream) -> Result<Self, idevice::IdeviceError> {
        Ok(Self(CoreDeviceServiceClient::new(stream).await?))
    }
}
async fn look(way: &mut Way) -> Option<Glass> {
    let ask = async {
        let mut info: Info = way.service().await.ok()?;
        info.0.invoke("com.apple.coredevice.feature.getdisplayinfo", None).await.ok()
    };
    glass(&tokio::time::timeout(Duration::from_millis(700), ask).await.ok()??)
}

// Serialize a reconnect cleanup with the full foreground session. A stale
// marker must never stop a newly opened display.
static SCREEN_OWNER: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Lies there from the beginning of a screen until the phone has said that it sends no more.
fn mark(keys: &Keys, dir: &Path) -> Option<std::path::PathBuf> {
    uuid::Uuid::parse_str(&keys.file().identifier).ok().map(|id| dir.join(format!("{id}.stream")))
}
/// A phone that was never told to stop keeps its camera dark until it is started anew. So who left without its answer
/// goes there once more, by a way of its own, only to say so. Not while a screen is looked at: it stops them all.
pub fn settle(keys: &Keys, dir: &Path, tries: u32) -> bool {
    let Ok(_owner) = SCREEN_OWNER.try_lock() else { return false };
    let Some(pending) = mark(keys, dir).filter(|p| p.is_file()) else { return true };
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build() else {
        return false;
    };
    let done = rt.block_on(async {
        for n in 0..tries {
            if n > 0 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            let ask = async {
                let to = crate::link::find(keys, Duration::from_secs(5)).await?;
                let mut way = Way::ready(keys, to, dir).await.ok()?;
                let mut client = way.display().await.ok()?;
                crate::link::stop_display(&mut client).await.then_some(())
            };
            if matches!(tokio::time::timeout(Duration::from_secs(9), ask).await, Ok(Some(()))) {
                return true;
            }
        }
        false
    });
    rt.shutdown_timeout(Duration::from_millis(300));
    if done {
        let _ = std::fs::remove_file(pending);
    }
    eprintln!("near: settled: {done}");
    done
}

/// Until the phone goes away or `got` says that it is enough.
pub fn live(
    keys: &Keys,
    dir: &Path,
    mut from: UnboundedReceiver<Give>,
    mut got: impl FnMut(Got) -> bool,
) -> Result<(), Fault> {
    let _owner = SCREEN_OWNER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build();
    let rt = rt.map_err(|e| format!("begin: {e:?}"))?;
    let r = rt.block_on(async {
        let to = crate::link::find(keys, Duration::from_secs(10)).await.ok_or("not-discovered")?;
        let mut way = Way::ready(keys, to, dir).await?;
        let (touch, touches) = unbounded_channel();
        let (board, boards) = unbounded_channel();
        let (hid, pad) = (way.service().await?, way.service().await?);
        let copy: PasteboardServiceClient<Stream> = way.service().await?;
        let apps: AppServiceClient<Stream> = way.service().await?;
        let (open, opens) = unbounded_channel();
        let (found, news) = std::sync::mpsc::channel();
        let form = look(&mut way).await;
        if !got(Got::Open(way.model(), to.ip(), form)) {
            return Ok(());
        }
        let pending = mark(keys, dir).ok_or("invalid pairing identifier")?;
        // stopAll can affect other viewers. Only retry for an interrupted session of this pairing.
        // Use a separate control stream: a late reply must not be mistaken for the start reply.
        if pending.is_file() {
            if let Ok(Ok(mut client)) = tokio::time::timeout(Duration::from_millis(400), way.service()).await {
                if crate::link::stop_display(&mut client).await {
                    let _ = std::fs::remove_file(&pending);
                }
            }
        }
        if from.is_closed() {
            return Ok(());
        }
        let mut screen = way.screen().await?;
        if std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&pending, [])).is_err() {
            eprintln!("near: could not mark active screen");
        }
        // Closing the input channel must not detach the keyboard before the display stops.
        let keep = touch.clone();
        let mut hands = tokio::spawn(hands(hid, pad, touches));
        let copies = tokio::spawn(copies(copy, boards, found));
        let beside = tokio::spawn(launch(apps, opens));
        let mut sort = tokio::spawn(async move {
            while let Some(g) = from.recv().await {
                let to: &UnboundedSender<Give> = match g {
                    Give::Put(..) | Give::Take(_) => &board,
                    Give::Open(..) => &open,
                    _ => &touch,
                };
                if to.send(g).is_err() {
                    break;
                }
            }
        });
        crate::latency::reset();
        let mut interval = Instant::now();
        let mut before = (0, 0);
        let mut bad = 0;
        let end = 'stream: loop {
            let next = tokio::select! {
                _ = &mut sort => break Ok(()),
                p = screen.next() => p,
            };
            match next {
                Ok(p) => {
                    if interval.elapsed() >= Duration::from_secs(1) {
                        let count = (screen.count.packets, screen.count.lost);
                        let received = count.0.wrapping_sub(before.0);
                        let missing = count.1.wrapping_sub(before.1);
                        before = count;
                        interval = Instant::now();
                        bad = loss_run(bad, received, missing);
                        if bad >= 3 && bad.is_multiple_of(3) && !got(Got::Fading) {
                            break Ok(());
                        }
                    }
                    if let Some(first) = p {
                        let mut batch = vec![first];
                        while batch.len() < MAX_BATCH {
                            let frame = match screen.receive(true).await {
                                Ok(Some(frame)) => frame,
                                Ok(None) => break,
                                Err(e) => break 'stream Err(e),
                            };
                            batch.push(frame);
                        }
                        if !deliver(&batch, &mut got) {
                            break Ok(());
                        }
                    } else if !got(Got::Quiet) {
                        break Ok(());
                    }
                }
                Err(e) => break Err(e),
            }
            if let Ok(Some(c)) = news.try_recv() {
                if !got(Got::Copied(c)) {
                    break Ok(());
                }
            }
            if hands.is_finished() {
                break Err("the hands are gone".into());
            }
        };
        if !sort.is_finished() {
            sort.abort();
            let _ = sort.await;
        }
        if screen.stop().await {
            let _ = std::fs::remove_file(pending);
        }
        drop(screen);
        drop(keep);
        beside.abort();
        // The keyboard is taken away again, so that the phone shows its own.
        copies.abort();
        if tokio::time::timeout(Duration::from_millis(500), &mut hands).await.is_err() {
            hands.abort();
            let _ = hands.await;
        }
        let _ = beside.await;
        let _ = copies.await;
        drop(way);
        end
    });
    rt.shutdown_timeout(Duration::from_millis(300));
    r
}

/// What a keyboard says in eight bytes, as the keys that are held.
fn held(k: [u8; 8]) -> Vec<u16> {
    let with = (0..8u16).filter(|b| k[0] & (1 << b) != 0).map(|b| 0xE0 + b);
    with.chain(k[2..].iter().filter(|u| **u > 3).map(|u| u16::from(*u))).collect()
}
/// The way from what was held to what is held now, each step with how long the one before it lasts at least. The phone does
/// not see that a key goes with another one when both come at once: Control and Space would only be a space.
fn steps(was: [u8; 8], now: [u8; 8]) -> Vec<(u64, [u8; 8])> {
    const SHORT: u64 = 16;
    if was == now {
        return Vec::new();
    }
    let with = |with: u8, k: [u8; 8]| {
        let mut k = k;
        k[0] = with;
        k
    };
    let more = now[2..].iter().any(|k| *k != 0 && !was[2..].contains(k));
    let less = was[2..].iter().any(|k| *k != 0 && !now[2..].contains(k));
    let wait = if less || was[0] & !now[0] != 0 { SHORT } else { 0 };
    match was[0] == now[0] {
        false if more => vec![(wait, with(now[0], was)), (SHORT, now)],
        false if less => vec![(wait, with(was[0], now)), (SHORT, now)],
        _ => vec![(wait, now)],
    }
}
fn share(v: f64) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}
async fn hands(
    mut hid: UniversalHidServiceClient<Stream>,
    mut pad: IndigoHidClient<Stream>,
    mut from: UnboundedReceiver<Give>,
) {
    let mut fingers = Vec::new();
    let mut keyboard: Option<MainKeyboardService> = None;
    // What was held last, and since when.
    let (mut was, mut pressed) = ([0u8; 8], Instant::now());
    while let Some(g) = from.recv().await {
        GIVEN.store(clock(), Relaxed);
        let r = match g {
            Give::Touch(all) => {
                let all: Vec<_> = all
                    .iter()
                    .map(|f| TouchscreenContact { identity: f.id, touching: f.down, x: share(f.x), y: share(f.y) })
                    .collect();
                fingers = all
                    .iter()
                    .filter(|f| f.touching)
                    .map(|f| TouchscreenContact { identity: f.identity, touching: false, x: f.x, y: f.y })
                    .collect();
                let started = crate::latency::input();
                let sent = hid.send_multitouch(&all, None).await;
                if sent.is_ok() {
                    crate::latency::sent(started);
                }
                sent.map_err(|e| format!("touch: {e:?}"))
            }
            Give::Keys(k) => {
                if keyboard.is_none() {
                    match hid.create_main_keyboard().await {
                        Ok(k) => keyboard = Some(k),
                        Err(e) => eprintln!("near: keyboard: {e:?}"),
                    }
                }
                let Some(board) = keyboard.as_mut() else { continue };
                let mut r = Ok(());
                for (wait, now) in steps(was, k) {
                    // A key that is let go at once was down too short for the phone.
                    let rest = Duration::from_millis(wait).saturating_sub(pressed.elapsed());
                    tokio::time::sleep(rest).await;
                    let all: Vec<_> = held(now).into_iter().filter_map(|u| KeyboardUsage::new(u).ok()).collect();
                    r = hid.set_main_keyboard_usages(board, all).await.map_err(|e| format!("keys: {e:?}"));
                    pressed = Instant::now();
                }
                was = k;
                r
            }
            Give::Button(page, code, down) => {
                let state = if down { ButtonState::Down } else { ButtonState::Up };
                pad.send_button(page.into(), code.into(), state).await.map_err(|e| format!("button: {e:?}"))
            }
            Give::Put(..) | Give::Take(_) | Give::Open(..) => Ok(()),
        };
        if let Err(e) = r {
            eprintln!("near: {e}");
            break;
        }
    }
    if !fingers.is_empty() {
        let _ = hid.send_multitouch(&fingers, None).await;
    }
    if let Some(mut k) = keyboard {
        if was != [0; 8] {
            let _ = hid.set_main_keyboard_usages(&mut k, Vec::<KeyboardUsage>::new()).await;
        }
        let _ = hid.remove_main_keyboard(&mut k).await;
    }
}
async fn launch(mut apps: AppServiceClient<Stream>, mut from: UnboundedReceiver<Give>) {
    while let Some(Give::Open(app, address)) = from.recv().await {
        if let Err(e) = apps.launch_at(&app, address.as_deref()).await {
            eprintln!("near: open: {e}");
        }
    }
}
/// The service for apps, which can also be told where an app is to go.
struct AppServiceClient<R: ReadWrite>(CoreDeviceServiceClient<R>);
impl idevice::RsdService for AppServiceClient<Stream> {
    fn rsd_service_name() -> std::borrow::Cow<'static, str> {
        "com.apple.coredevice.appservice".into()
    }
    async fn from_stream(stream: Stream) -> Result<Self, idevice::IdeviceError> {
        Ok(Self(CoreDeviceServiceClient::new(stream).await?))
    }
}
impl AppServiceClient<Stream> {
    async fn launch_at(&mut self, app: &str, address: Option<&str>) -> Result<(), Fault> {
        let mut nothing = Vec::new();
        plist::to_writer_xml(&mut nothing, &plist::Dictionary::new()).map_err(|e| format!("{e:?}"))?;
        let mut how = plist::Dictionary::new();
        how.insert("arguments".into(), plist::Value::Array(Vec::new()));
        how.insert("environmentVariables".into(), plist::Dictionary::new().into());
        how.insert("standardIOUsesPseudoterminals".into(), true.into());
        how.insert("startStopped".into(), false.into());
        how.insert("terminateExisting".into(), false.into());
        how.insert("user".into(), plist::Dictionary::from_iter([("active", plist::Value::from(true))]).into());
        how.insert("platformSpecificOptions".into(), plist::Value::Data(nothing));
        if let Some(a) = address {
            how.insert("payloadURL".into(), plist::Dictionary::from_iter([("relative", plist::Value::from(a))]).into());
        }
        let id = plist::Dictionary::from_iter([("_0", plist::Value::from(app))]);
        let which = plist::Dictionary::from_iter([("bundleIdentifier", plist::Value::from(id))]);
        let all = plist::Dictionary::from_iter([
            ("applicationSpecifier", plist::Value::from(which)),
            ("options", how.into()),
            ("standardIOIdentifiers", plist::Dictionary::new().into()),
        ]);
        let done = self.0.invoke_with_plist("com.apple.coredevice.feature.launchapplication", all);
        let done = tokio::time::timeout(Duration::from_secs(8), done).await.map_err(|_| "no answer".to_owned())?;
        done.map(|_| ()).map_err(|e| format!("{e:?}"))
    }
}
/// What there is besides a text: the largest of what it was copied as, for all of those are the same thing.
fn thing(s: &PasteboardSnapshot) -> Option<Copied> {
    let all = s.items.iter().flat_map(|i| &i.data).filter_map(|e| match &e.payload {
        PasteboardPayload::Inline(b) if ending(&e.uti).is_some() && !b.is_empty() => Some((e.uti.clone(), b.clone())),
        _ => None,
    });
    all.max_by_key(|(u, b)| (u == UTI_PNG, b.len())).map(|(u, b)| Copied::Thing(u, b))
}
/// How the name of a file of that kind ends.
pub fn ending(uti: &str) -> Option<&'static str> {
    const ALL: [(&str, &str); 22] = [
        ("public.png", "png"),
        ("public.jpeg", "jpg"),
        ("public.heic", "heic"),
        ("public.heif", "heif"),
        ("public.tiff", "tiff"),
        ("com.compuserve.gif", "gif"),
        ("org.webmproject.webp", "webp"),
        ("com.adobe.pdf", "pdf"),
        ("public.mpeg-4", "mp4"),
        ("com.apple.quicktime-movie", "mov"),
        ("public.mp3", "mp3"),
        ("com.apple.m4a-audio", "m4a"),
        ("com.microsoft.waveform-audio", "wav"),
        ("public.zip-archive", "zip"),
        ("com.pkware.zip-archive", "zip"),
        ("org.openxmlformats.wordprocessingml.document", "docx"),
        ("org.openxmlformats.spreadsheetml.sheet", "xlsx"),
        ("org.openxmlformats.presentationml.presentation", "pptx"),
        ("com.microsoft.word.doc", "doc"),
        ("com.microsoft.excel.xls", "xls"),
        ("com.microsoft.powerpoint.ppt", "ppt"),
        ("public.comma-separated-values-text", "csv"),
    ];
    ALL.iter().find(|(u, _)| *u == uti).map(|(_, e)| *e)
}
/// When a finger or a key was given last, in milliseconds since this began.
static GIVEN: AtomicU64 = AtomicU64::new(0);
fn clock() -> u64 {
    static BEGAN: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    BEGAN.elapsed().as_millis() as u64
}
/// Only the general pasteboard. No display, HID, app service or image installation.
pub fn tablet_text(
    keys: &Keys,
    model: &str,
    mut running: impl FnMut() -> bool,
    mut local: impl FnMut() -> Option<String>,
    mut remote: impl FnMut(String),
) -> Result<(), Fault> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| "runtime")?;
    rt.block_on(async {
        let at = crate::link::find(keys, Duration::from_secs(6)).await.ok_or("offline")?;
        let mut way = Way::open(keys, at).await?;
        if !model.starts_with("iPad") || way.model() != model || way.version().split('.').next() != Some("27") {
            return Err("tablet version".into());
        }
        let mut board: PasteboardServiceClient<Stream> = way.service().await?;
        let count = |s: PasteboardSnapshot| s.change_count;
        let mut previous = board
            .get_with_policy(GENERAL_PASTEBOARD, DataInclusionPolicy::AllPromised)
            .await
            .map(count)
            .map_err(|_| "clipboard")?
            .ok_or("counter")?;
        while running() {
            tokio::time::sleep(Duration::from_millis(550)).await;
            if !running() {
                break;
            }
            if let Some(t) = local() {
                if !running() {
                    break;
                }
                board.set_text(&t, GENERAL_PASTEBOARD).await.map_err(|_| "write")?;
                previous = board
                    .get_with_policy(GENERAL_PASTEBOARD, DataInclusionPolicy::AllPromised)
                    .await
                    .map(count)
                    .map_err(|_| "clipboard")?
                    .ok_or("counter")?;
            } else {
                let snapshot = board
                    .get_with_policy(GENERAL_PASTEBOARD, DataInclusionPolicy::AllResolved)
                    .await
                    .map_err(|_| "read")?;
                if let Some(n) = snapshot.change_count {
                    if n != previous && running() {
                        if let Some(t) = snapshot.text().filter(|s| !s.is_empty() && s.len() <= 1024 * 1024) {
                            remote(t)
                        }
                    }
                    previous = n;
                }
            }
        }
        Ok(())
    })
}
async fn copies(
    mut board: PasteboardServiceClient<Stream>,
    mut from: UnboundedReceiver<Give>,
    found: Sender<Option<Copied>>,
) {
    async fn count(b: &mut PasteboardServiceClient<Stream>) -> Option<i64> {
        let look = b.get_with_policy(GENERAL_PASTEBOARD, DataInclusionPolicy::AllPromised);
        tokio::time::timeout(Duration::from_secs(4), look).await.ok()?.ok()?.change_count
    }
    // What was copied before this began stays there.
    let mut known = count(&mut board).await;
    loop {
        // The phone does not say when something is copied there. While somebody uses it, it is asked now and then.
        let g = match tokio::time::timeout(Duration::from_millis(500), from.recv()).await {
            Ok(Some(g)) => g,
            Ok(None) => return,
            Err(_) if clock().saturating_sub(GIVEN.load(Relaxed)) < 6000 => Give::Take(found.clone()),
            Err(_) => continue,
        };
        match g {
            Give::Put(what, done) => {
                let r = match &what {
                    Copied::Text(t) => board.set_text(t, GENERAL_PASTEBOARD).await,
                    Copied::Thing(kind, b) => board.set_image(b, kind, GENERAL_PASTEBOARD).await,
                };
                if let Err(e) = &r {
                    eprintln!("near: copy: {e:?}");
                }
                let _ = done.send(r.is_ok());
                known = count(&mut board).await;
            }
            Give::Take(to) => {
                let now = count(&mut board).await;
                if now.is_some() && now == known {
                    let _ = to.send(None);
                    continue;
                }
                let all = board.get_with_policy(GENERAL_PASTEBOARD, DataInclusionPolicy::AllResolved).await;
                let what = all.ok().and_then(|s| {
                    // Only the kinds, never what it is.
                    let kinds: Vec<_> = s.items.iter().flat_map(|i| &i.types).collect();
                    eprintln!("near: copied there: {} things, {kinds:?}", s.items.len());
                    thing(&s).or_else(|| s.text().filter(|t| !t.is_empty()).map(Copied::Text))
                });
                known = now;
                let _ = to.send(what);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_goes_with_a_key_comes_before_it_and_leaves_after_it() {
        let none = [0; 8];
        let (ctrl, both) = ([1, 0, 0, 0, 0, 0, 0, 0], [1, 0, 0x2C, 0, 0, 0, 0, 0]);
        let only = |w, n| steps(w, n).into_iter().map(|s| s.1).collect::<Vec<_>>();
        assert_eq!((only(none, both), only(both, none)), (vec![ctrl, both], vec![ctrl, none]));
        // Writing fast waits for nothing.
        let a = [0, 0, 4, 0, 0, 0, 0, 0];
        assert_eq!((steps(none, a), steps(a, a)), (vec![(0, a)], vec![]));
    }
    #[test]
    fn the_glass_that_is_lit_counts() {
        let one = |external: bool, lit: &str, w: f64| {
            let mut d = plist::Dictionary::new();
            d.insert("external".into(), external.into());
            d.insert("backlightState".into(), lit.into());
            d.insert("pointScale".into(), 3.into());
            d.insert("nativeSize".into(), plist::Value::Array(vec![w.into(), 2532.0.into()]));
            d.insert("physicalSize".into(), plist::Value::Array(vec![2.5.into(), 5.504.into()]));
            plist::Value::from(d)
        };
        let all = |v: Vec<plist::Value>| {
            plist::Value::from(plist::Dictionary::from_iter([("displays", plist::Value::Array(v))]))
        };
        let g =
            glass(&all(vec![one(true, "activeOn", 960.0), one(false, "off", 1080.0), one(false, "activeOn", 1170.0)]))
                .unwrap();
        assert_eq!((g.pixels, g.by, g.long.round()), ((1170.0, 2532.0), 3.0, 140.0));
        assert_eq!(glass(&all(vec![one(true, "off", 960.0)])), None);
    }
    #[test]
    fn a_report_becomes_the_keys_that_are_held() {
        // Command and V, and Shift at the right side alone.
        assert_eq!(held([8, 0, 0x19, 0, 0, 0, 0, 0]), [0xE3, 0x19]);
        assert_eq!(held([0x20, 0, 0, 0, 0, 0, 0, 0]), [0xE5]);
        assert!(held([0; 8]).is_empty());
        assert_eq!((share(-1.0), share(0.5), share(2.0)), (0, 32768, 65535));
    }
}

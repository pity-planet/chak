//! Screenshots: a part of the screen is chosen, taken, put on the clipboard and shown as a card at the edge. The page to
//! draw on it hangs from the upper edge. The picture lives in a folder of its own for as long as the card needs it;
//! the saved copy is separate from this temporary file.

#[cfg(windows)]
#[path = "shot_win.rs"]
pub(crate) mod native;
use crate::app::App;
use crate::commands::{read, write, UI_AND_HOTKEY};
use crate::slide;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
#[cfg(windows)]
use native::{self as shot, start, text};
use ol_core::window::Rect;
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
#[cfg(target_os = "macos")]
use ol_platform_macos::on_main;
#[cfg(target_os = "macos")]
use ol_platform_macos::shot::{self, Part, Wish};
use serde::Deserialize;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Manager};
use tempfile::TempDir;

/// An app that took the file may read it a little later.
#[cfg(target_os = "macos")]
const KEEP: Duration = Duration::from_secs(600);
/// What our folders in the temporary folder of the system begin with.
const ROOM: &str = "operating-layer-shot";

/// Where saved screenshots go now.
static HOME: Mutex<Option<PathBuf>> = Mutex::new(None);
fn home() -> Option<PathBuf> {
    HOME.lock().unwrap_or_else(PoisonError::into_inner).clone()
}
/// Where the result belongs of something made from this file: not into a folder of ours, which goes away.
pub fn results_of(file: &Path) -> Option<PathBuf> {
    let ours = file.parent()?.file_name()?.to_string_lossy().starts_with(ROOM);
    home().filter(|_| ours)
}

/// A folder of its own for one picture. What somebody else put in there or changed is not ours to delete: an app that
/// opened the file and saved it, or a result.
struct Room {
    dir: TempDir,
    /// The picture as we wrote it.
    ours: OnceLock<(PathBuf, u64, SystemTime)>,
}
impl Room {
    fn new() -> std::io::Result<Self> {
        Ok(Self { dir: tempfile::Builder::new().prefix(ROOM).tempdir()?, ours: OnceLock::new() })
    }
    fn path(&self) -> &Path {
        self.dir.path()
    }
    /// The picture is there. A change from now on comes from somebody else.
    fn seal(self, file: &Path) -> std::io::Result<Arc<Self>> {
        let m = std::fs::metadata(file)?;
        // Under the name it has on the disk: the system may have written its letters another way than we did.
        let mut there = std::fs::read_dir(self.path())?.flatten().map(|d| d.path());
        let there = there.find(|p| std::fs::metadata(p).is_ok_and(|n| n.len() == m.len()));
        let _ = self.ours.set((there.unwrap_or_else(|| file.to_owned()), m.len(), m.modified()?));
        Ok(Arc::new(self))
    }
    fn rescue(&self, to: &Path) {
        let Some((file, size, at)) = self.ours.get() else { return };
        let as_it_was = |p: &Path| {
            p == file && std::fs::metadata(p).is_ok_and(|m| m.len() == *size && m.modified().is_ok_and(|t| t == *at))
        };
        for d in std::fs::read_dir(self.path()).into_iter().flatten().flatten() {
            let hidden = d.file_name().to_string_lossy().starts_with('.');
            if !hidden && d.file_type().is_ok_and(|t| t.is_file()) && !as_it_was(&d.path()) {
                let _ = put(&d.path(), to);
            }
        }
    }
    /// Now, whoever still has it.
    fn empty(&self) {
        if let Some(to) = home() {
            self.rescue(&to);
        }
        let _ = std::fs::remove_dir_all(self.path());
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        // The folder itself goes right after this.
        if let Some(to) = home().filter(|_| self.path().exists()) {
            self.rescue(&to);
        }
    }
}

/// One picture. Drawing on it makes a new one with a folder of its own, so nobody's file changes while it is read.
#[derive(Clone)]
struct Shot {
    id: u64,
    /// Goes when nobody has the picture any more: neither the card, nor the page, nor an app that took the file.
    room: Arc<Room>,
    file: PathBuf,
    drawn: bool,
    automatic: Option<Result<PathBuf, String>>,
    /// Saved, taken by an app or thrown away on purpose.
    done: Arc<AtomicBool>,
    /// In pixels, and how many of them make a point.
    size: (u32, u32),
    scale: f64,
    screen: Rect,
}

#[derive(Default)]
struct Held {
    last: u64,
    /// Rises when everything is put away. What was still under way then comes to nothing.
    round: u64,
    card: Option<Shot>,
    /// What the page has open. More than one only while it changes from one to the next.
    page: Vec<Shot>,
    taken: Vec<Arc<Room>>,
}
#[derive(Default)]
pub struct Shots {
    held: Mutex<Held>,
}
impl Shots {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The picture with this number, or the one that was opened last.
    fn find(&self, id: Option<u64>) -> AppResult<Shot> {
        let h = self.held();
        let mut all = h.page.iter().rev().chain(&h.card);
        id.map_or_else(|| all.next(), |id| h.page.iter().chain(&h.card).find(|s| s.id == id)).cloned().ok_or_else(gone)
    }
    /// Keep the old file alive while writing. A close or clear during the write wins.
    fn apply(&self, id: u64, png: &[u8]) -> AppResult<(Shot, bool)> {
        let size = size_of(png).ok_or_else(|| AppError::invalid("편집한 스크린샷을 읽지 못했습니다."))?;
        let fail = || AppError::internal("편집한 스크린샷을 저장하지 못했습니다.");
        let old = self.find(Some(id))?;
        let room = Room::new().map_err(|_| fail())?;
        let file = room.path().join(old.file.file_name().ok_or_else(fail)?);
        std::fs::write(&file, with_scale(png, old.scale)).map_err(|_| fail())?;
        let room = room.seal(&file).map_err(|_| fail())?;
        let h = &mut *self.held();
        let place = h.page.iter_mut().find(|s| s.id == id).ok_or_else(gone)?;
        h.last += 1;
        // Everything that was on the one before is on this one too.
        old.done.store(true, Ordering::Relaxed);
        let new = Shot { id: h.last, room, file, size, drawn: true, done: Arc::default(), ..old };
        if let Some(Ok(path)) = &new.automatic {
            check_original(&old.file, path)?;
            replace_png(&new.file, path)?;
            new.done.store(true, Ordering::Relaxed);
        }
        *place = new.clone();
        // A newer picture that is out keeps its card.
        let out = cfg!(target_os = "macos") && h.card.as_ref().is_none_or(|c| c.id == id);
        if out {
            h.card = Some(new.clone());
        }
        Ok((new, out))
    }
}
fn shots(app: &AppHandle) -> Arc<Shots> {
    app.state::<Arc<Shots>>().inner().clone()
}

fn gone() -> AppError {
    AppError::new(ErrorCode::NotFound, "스크린샷을 찾을 수 없습니다.")
}

/// What an earlier run left behind because it was ended by force.
pub fn sweep() {
    let left = |d: &std::fs::DirEntry| {
        let age = d.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        d.file_name().to_string_lossy().starts_with(ROOM)
            && d.file_type().is_ok_and(|t| t.is_dir())
            && age.is_some_and(|a| a > Duration::from_secs(3600))
    };
    std::thread::spawn(move || {
        for d in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten().filter(left) {
            let _ = std::fs::remove_dir_all(d.path());
        }
    });
}

/// The checksum PNG wants.
fn crc(bytes: &[u8]) -> u32 {
    let bit = |c: u32| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
    !bytes.iter().fold(u32::MAX, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| bit(c)))
}
/// A page knows nothing of points. Without this the picture would be twice as large in other apps as before it was drawn
/// on.
fn with_scale(png: &[u8], scale: f64) -> Vec<u8> {
    // Behind the signature and the head.
    const HEAD: usize = 33;
    if png.len() < HEAD || png[..png.len().min(4096)].windows(4).any(|w| w == b"pHYs") {
        return png.to_vec();
    }
    let per_metre = (scale * if cfg!(windows) { 96.0 } else { 72.0 } / 0.0254).round() as u32;
    let mut piece = b"pHYs".to_vec();
    piece.extend([per_metre.to_be_bytes(), per_metre.to_be_bytes()].concat());
    piece.push(1);
    [&png[..HEAD], &9u32.to_be_bytes(), &piece, &crc(&piece).to_be_bytes(), &png[HEAD..]].concat()
}

/// Width and height of a PNG, read from its head.
fn size_of(png: &[u8]) -> Option<(u32, u32)> {
    let head = png.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let number = |at: usize| Some(u32::from_be_bytes(head.get(at..at + 4)?.try_into().ok()?));
    let (w, h) = (number(8)?, number(12)?);
    ((1..=32_768).contains(&w) && (1..=32_768).contains(&h)).then_some((w, h))
}

/// The day and the time in the name, as the system does it.
fn name(app: &App) -> String {
    let now = crate::focus::unix();
    let t = now + i64::from(app.platform.local_offset(now)) * 60;
    let (day, s) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    let (y, m, d) = date(day);
    format!("스크린샷 {y}-{m:02}-{d:02} {:02}.{:02}.{:02}.png", s / 3600, s / 60 % 60, s % 60)
}
/// Year, month and day of a day counted from 1970.
fn date(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let m = (5 * of_year + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (year + era * 400 + i64::from(month <= 2), month, of_year - (153 * m + 2) / 5 + 1)
}

#[cfg(target_os = "macos")]
pub fn start(app: &AppHandle, whole: bool) -> AppResult<()> {
    shot::allowed()?;
    if whole {
        let part = on_main(shot::screen_in_use)?.ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
        return take(app, part, false);
    }
    let h = app.clone();
    // An own panel would only be in the way of what is below it. What is being drawn goes back into its card.
    let _ = slide::hide(app);
    on_main(move |m| {
        shot::choose(m, move |part| {
            let Some(part) = part else { return };
            let h = h.clone();
            std::thread::spawn(move || {
                // The shade has to be gone from the screen first.
                std::thread::sleep(Duration::from_millis(50));
                if let Err(e) = take(&h, part, true) {
                    crate::alarm::trouble(&h, "스크린샷", &e.message);
                }
            });
        });
    })
}

#[cfg(target_os = "macos")]
fn take(app: &AppHandle, part: Part, flies: bool) -> AppResult<()> {
    let fail = || AppError::internal("화면을 찍지 못했습니다.");
    let (state, shots) = (app.state::<Arc<App>>().inner().clone(), shots(app));
    let round = shots.held().round;
    let room = Room::new().map_err(|_| fail())?;
    *HOME.lock().unwrap_or_else(PoisonError::into_inner) = shot::folder();
    let file = room.path().join(name(&state));
    // The card of the last one is not to be in this one.
    let aside = |away| on_main(move |m| shot::aside(m, away));
    if aside(true)? {
        std::thread::sleep(Duration::from_millis(60));
    }
    if let Err(e) = shot::take(part, &file) {
        let _ = aside(false);
        return Err(e);
    }
    let png = std::fs::read(&file).map_err(|_| fail())?;
    let room = room.seal(&file).map_err(|_| fail())?;
    let size = size_of(&png).ok_or_else(fail)?;
    let r = part.rect();
    let displays = state.platform.list_displays()?;
    let screen = ol_core::window::display_for(&r, &displays).ok_or_else(fail)?.frame;
    let scale = (f64::from(size.0) / r.w.max(1.0)).max(1.0);
    let (new, old) = {
        let mut h = shots.held();
        if h.round != round {
            return Ok(());
        }
        h.last += 1;
        let mut new =
            Shot { id: h.last, room, file, drawn: false, automatic: None, done: Arc::default(), size, scale, screen };
        if automatic(state.store().setting("shot_auto")?.as_deref()) {
            new.automatic = Some(save_path(app, &new).map_err(|e| e.message.to_string()));
        }
        let old = h.card.replace(new.clone());
        (new, old)
    };
    let_go(app, old);
    if let Some(Err(reason)) = &new.automatic {
        crate::alarm::trouble(app, "스크린샷", reason);
    }
    let copied = shot::copy(&png);
    show(app, &new, flies.then_some(r), png)?;
    copied
}

#[cfg(target_os = "macos")]
fn show(app: &AppHandle, s: &Shot, from: Option<Rect>, png: Vec<u8>) -> AppResult<()> {
    let (id, screen, path) = (s.id, s.screen, s.file.to_string_lossy().into_owned());
    let size = (f64::from(s.size.0) / s.scale, f64::from(s.size.1) / s.scale);
    let (h, reduce) = (app.clone(), slide::reduce_motion(app));
    let heard: shot::Listener = Arc::new(move |w| {
        let h = h.clone();
        std::thread::spawn(move || {
            if let Err(e) = answer(&h, id, w) {
                crate::alarm::trouble(&h, "스크린샷", &e.message);
            }
        });
    });
    on_main(move |m| shot::show(m, &png, path, size, from, screen, reduce, heard))
}

/// Nobody has this picture any more. What was drawn on it is not lost: it goes where saved screenshots go.
fn let_go(app: &AppHandle, s: impl IntoIterator<Item = Shot>) {
    for s in s.into_iter().filter(|s| s.drawn) {
        let shots = shots(app);
        let held = {
            let h = shots.held();
            h.card.iter().chain(&h.page).any(|o| o.id == s.id)
        };
        if !held && !s.done.load(Ordering::Relaxed) {
            if let Err(e) = save_path(app, &s) {
                crate::alarm::trouble(app, "스크린샷", &e.message);
            }
        }
    }
}

/// What was done with the card.
#[cfg(target_os = "macos")]
fn answer(app: &AppHandle, id: u64, wish: Wish) -> AppResult<()> {
    let shots = shots(app);
    let card = || shots.held().card.clone().filter(|s| s.id == id).ok_or_else(gone);
    let forget = || {
        let mut h = shots.held();
        if h.card.as_ref().is_some_and(|s| s.id == id) {
            h.card.take()
        } else {
            None
        }
    };
    // Another one may have come in the meantime. Then there is nothing to do and nothing to say.
    let Ok(s) = card() else { return Ok(()) };
    let say = |r: AppResult<()>| {
        let sign = if r.is_ok() { "ok" } else { "close" };
        if card().is_ok() {
            let _ = on_main(move |m| shot::say(m, sign));
        }
        r
    };
    match wish {
        Wish::Copy => say(copy(&s)),
        Wish::Save => {
            let result = save(app, &mut shots.held(), id);
            say(result.map(drop))
        }
        Wish::Text => say(text(&s).and_then(|t| match t.as_str() {
            "" => Err(AppError::new(ErrorCode::NotFound, "이미지에서 글자를 찾지 못했습니다.")),
            _ => Ok(()),
        })),
        Wish::Draw => {
            canvas(&s);
            {
                let mut h = shots.held();
                h.card = None;
                if h.page.iter().all(|o| o.id != id) {
                    h.page.push(s);
                }
            }
            app.state::<Arc<App>>().bus.publish("shot.changed", None, json!({ "id": id }));
            slide::show(app, Some("shot"), true)
        }
        Wish::Gone => {
            let_go(app, forget());
            Ok(())
        }
        Wish::Close => {
            s.done.store(true, Ordering::Relaxed);
            forget();
            Ok(())
        }
        Wish::Taken => {
            s.done.store(true, Ordering::Relaxed);
            shots.held().taken.push(s.room.clone());
            forget();
            std::thread::spawn(move || {
                std::thread::sleep(KEEP);
                shots.held().taken.retain(|r| !Arc::ptr_eq(r, &s.room));
            });
            Ok(())
        }
    }
}
/// The page is as large as the picture, as far as the screen allows.
fn canvas(s: &Shot) {
    let (w, h) = (f64::from(s.size.0) / s.scale, f64::from(s.size.1) / s.scale);
    let most = ((s.screen.w - 160.0).min(1040.0), (s.screen.h - 210.0).min(640.0));
    let k = (most.0 / w).min(most.1 / h).min(1.0);
    slide::set_canvas(((w * k + 28.0).max(640.0), (h * k + 136.0).max(380.0)));
}

fn copy(s: &Shot) -> AppResult<()> {
    shot::copy(&std::fs::read(&s.file).map_err(|_| gone())?)
}
#[cfg(target_os = "macos")]
fn text(s: &Shot) -> AppResult<String> {
    let os = crate::file_commands::native();
    let text = os.letters(&os.decode_image(&s.file)?)?;
    let text = text.trim();
    if !text.is_empty() {
        shot::copy_text(text)?;
    }
    Ok(text.to_owned())
}
/// A missing selection still has a parent the user can inspect.
pub(crate) fn reveal_item(app: &App, path: &Path) -> AppResult<serde_json::Value> {
    if path.exists() {
        app.platform.reveal(path)?;
        return Ok(json!({}));
    }
    app.platform.open_path(path.parent().ok_or_else(gone)?)?;
    Err(AppError::invalid("파일을 찾지 못했습니다"))
}

#[cfg(target_os = "macos")]
fn automatic(setting: Option<&str>) -> bool {
    setting != Some("0")
}
#[cfg(windows)]
use native::automatic;

/// A card and its editor can both hold the same picture. Remember one save for both.
fn save(app: &AppHandle, held: &mut Held, id: u64) -> AppResult<String> {
    let picture = held.page.iter().chain(&held.card).find(|s| s.id == id).ok_or_else(gone)?;
    let path = save_path(app, picture)?;
    let saved = if path.is_file() { Ok(path) } else { Err("파일을 찾지 못했습니다".to_owned()) };
    for s in held.page.iter_mut().chain(&mut held.card).filter(|s| s.id == id) {
        s.automatic = Some(saved.clone());
    }
    let path = saved.map_err(AppError::invalid)?;
    Ok(path.file_name().unwrap_or_default().to_string_lossy().into_owned())
}

fn check_original(original: &Path, path: &Path) -> AppResult<()> {
    let bytes = std::fs::read(original).map_err(|_| gone())?;
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
        && std::fs::read(path).is_ok_and(|saved| saved == bytes)
    {
        return Ok(());
    }
    Err(AppError::invalid("저장한 파일이 이동되었거나 변경되었습니다."))
}

fn replace_png(from: &Path, path: &Path) -> AppResult<()> {
    let fail = |e: std::io::Error| AppError::internal(format!("편집한 스크린샷을 저장하지 못했습니다. ({e})"));
    let bytes = std::fs::read(from).map_err(fail)?;
    image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|_| AppError::invalid("편집한 PNG를 읽지 못했습니다."))?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(gone)?).map_err(fail)?;
    std::io::Write::write_all(&mut temp, &bytes).map_err(fail)?;
    temp.as_file().sync_all().map_err(fail)?;
    if std::fs::read(temp.path()).map_err(fail)? != bytes {
        return Err(AppError::internal("편집한 스크린샷이 모두 기록되지 않았습니다."));
    }
    temp.persist(path).map_err(|e| fail(e.error))?;
    Ok(())
}

fn save_path(_app: &AppHandle, s: &Shot) -> AppResult<PathBuf> {
    if let Some(Ok(path)) = &s.automatic {
        return Ok(path.clone());
    }
    #[cfg(windows)]
    let to = shot::folder(_app)?;
    #[cfg(target_os = "macos")]
    let to = shot::folder().ok_or_else(|| AppError::internal("저장할 폴더를 찾지 못했습니다."))?;
    let path = put(&s.file, &to)?;
    s.done.store(true, Ordering::Relaxed);
    Ok(path)
}
#[cfg(test)]
fn save_to(s: &Shot, to: &Path) -> AppResult<String> {
    let saved = put(&s.file, to)?;
    s.done.store(true, Ordering::Relaxed);
    Ok(saved.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}
fn put(file: &Path, to: &Path) -> AppResult<PathBuf> {
    let fail = || AppError::internal("저장하지 못했습니다. 저장할 폴더를 확인하세요.");
    let reason = |step: &str, e: std::io::Error| {
        AppError::internal(format!("스크린샷을 저장하지 못했습니다. {step} 중 오류가 발생했습니다. ({e})"))
    };
    let stem = file.file_stem().ok_or_else(fail)?.to_string_lossy();
    let kind = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let bytes = std::fs::read(file).map_err(|e| reason("원본 읽기", e))?;
    for n in 1..100 {
        let name = if n == 1 { format!("{stem}{kind}") } else { format!("{stem} {n}{kind}") };
        let path = to.join(name);
        let mut new = tempfile::NamedTempFile::new_in(to).map_err(|e| reason("임시 파일 생성", e))?;
        std::io::Write::write_all(&mut new, &bytes)
            .and_then(|()| new.as_file().sync_all())
            .map_err(|e| reason("사진 쓰기", e))?;
        // A temporary file is for the person alone; a saved one is a file like any other.
        #[cfg(unix)]
        let _ = new.as_file().set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o644));
        match new.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(reason("파일 이름 확정", e.error)),
        }
    }
    Err(AppError::internal("같은 이름의 스크린샷이 너무 많습니다. 기존 파일의 이름을 바꿔 주세요."))
}

/// Puts everything away: the module was switched off or the app pauses.
pub fn refresh(app: &AppHandle) {
    let state = app.state::<Arc<App>>();
    if state.is_enabled(ModuleId::Shot) && !state.is_paused() {
        return;
    }
    if slide::shows(app, "shot") {
        let _ = slide::hide(app);
        // What was being drawn comes in while the page goes.
        std::thread::sleep(Duration::from_millis(600));
    }
    #[cfg(target_os = "macos")]
    let _ = on_main(|m| {
        shot::stop();
        shot::hide(m);
    });
    clear(app);
}
/// No picture of the screen stays behind.
pub fn clear(app: &AppHandle) {
    let Some(shots) = app.try_state::<Arc<Shots>>() else { return };
    let (pictures, taken): (Vec<_>, Vec<_>) = {
        let h = &mut *shots.held();
        h.round += 1;
        (h.card.take().into_iter().chain(h.page.drain(..)).collect(), std::mem::take(&mut h.taken))
    };
    let_go(app, pictures.clone());
    for r in pictures.into_iter().map(|s| s.room).chain(taken) {
        r.empty();
    }
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Which {
        id: Option<u64>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Required {
        id: u64,
    }
    let target = |args| -> AppResult<Option<u64>> {
        #[cfg(windows)]
        {
            Ok(Some(parse_args::<Required>(args)?.id))
        }
        #[cfg(target_os = "macos")]
        {
            Ok(parse_args::<Which>(args)?.id)
        }
    };
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Auto {
            enabled: Option<bool>,
        }
        let h = handle.clone();
        r.register(write("shot.auto"), move |_, args| {
            let app = h.state::<Arc<App>>();
            if let Some(enabled) = parse_args::<Auto>(args)?.enabled {
                app.store().set_setting("shot_auto", if enabled { "1" } else { "0" })?;
            }
            let enabled = automatic(app.store().setting("shot_auto")?.as_deref());
            Ok(json!(enabled))
        });
        #[cfg(windows)]
        let h = handle.clone();
        #[cfg(windows)]
        r.register(write("shot.folder"), move |_, args| {
            parse_args::<Which>(args)?;
            h.state::<Arc<App>>().platform.open_path(&shot::folder(&h)?)?;
            Ok(json!({}))
        });
    }
    let on = |s: CommandSpec| CommandSpec { module: Some(ModuleId::Shot), ..s };
    let h = handle.clone();
    r.register(on(CommandSpec { sources: UI_AND_HOTKEY, ..write("shot.start") }), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            mode: Mode,
        }
        #[derive(Deserialize, PartialEq)]
        #[serde(rename_all = "snake_case")]
        enum Mode {
            Area,
            Screen,
        }
        start(&h, parse_args::<Args>(args)?.mode == Mode::Screen)?;
        Ok(json!({}))
    });
    let h = handle.clone();
    r.register(on(read("shot.image")), move |_, args| {
        let s = shots(&h).find(parse_args::<Which>(args)?.id)?;
        let png = std::fs::read(&s.file).map_err(|_| gone())?;
        let url = format!("data:image/png;base64,{}", BASE64.encode(png));
        Ok(json!({ "id": s.id, "url": url, "saved": matches!(s.automatic, Some(Ok(_))), "failure": s.automatic.and_then(Result::err), "width": s.size.0, "height": s.size.1, "scale": s.scale }))
    });
    let h = handle.clone();
    // Not kept for a second time, unlike other changes: a picture is large, and it is nobody's business afterwards. What
    // was drawn may also come in while the module is being switched off.
    r.register(CommandSpec { mutating: false, ..write("shot.apply") }, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: u64,
            png: String,
        }
        let bad = || AppError::invalid("편집한 스크린샷을 읽지 못했습니다.");
        let Args { id, png } = parse_args(args)?;
        let png = BASE64.decode(png).map_err(|_| bad())?;
        let (new, out) = shots(&h).apply(id, &png)?;
        let png = with_scale(&png, new.scale);
        // The page must receive the new id even if another app holds the clipboard.
        let copied = shot::copy(&png).is_ok();
        #[cfg(windows)]
        let _ = out;
        #[cfg(target_os = "macos")]
        if out {
            if let Err(e) = show(&h, &new, None, png) {
                crate::alarm::trouble(&h, "스크린샷", &e.message);
            }
        }
        Ok(json!({ "id": new.id, "copied": copied }))
    });
    let h = handle.clone();
    r.register(on(write("shot.copy")), move |_, args| {
        copy(&shots(&h).find(target(args)?)?)?;
        Ok(json!({}))
    });
    for command in ["shot.save", "shot.reveal", "shot.delete"] {
        let h = handle.clone();
        r.register(on(write(command)), move |_, args| {
            let id = parse_args::<Required>(args)?.id;
            let shots = shots(&h);
            let mut held = shots.held();
            if command == "shot.save" {
                return Ok(json!({ "name": save(&h, &mut held, id)? }));
            }
            let s = held.page.iter().find(|s| s.id == id).ok_or_else(gone)?;
            let path = s.automatic.as_ref().and_then(|a| a.as_ref().ok()).ok_or_else(gone)?;
            let app = h.state::<Arc<App>>();
            if command == "shot.reveal" {
                let path = path.clone();
                drop(held);
                return reveal_item(&app, &path);
            }
            check_original(&s.file, path)?;
            app.platform.trash(path)?;
            s.done.store(true, Ordering::Relaxed);
            held.page.retain(|p| p.id != id);
            #[cfg(target_os = "macos")]
            if held.card.as_ref().is_some_and(|c| c.id == id) {
                held.card = None;
                drop(held);
                let _ = on_main(shot::hide);
            }
            Ok(json!({}))
        });
    }
    let h = handle.clone();
    r.register(on(write("shot.text")), move |_, args| Ok(json!({ "text": text(&shots(&h).find(target(args)?)?)? })));
    // The page is done with a picture. Its card stays.
    let h = handle.clone();
    r.register(write("shot.close"), move |_, args| {
        let id = target(args)?;
        let left: Vec<Shot> = {
            let shots = shots(&h);
            let mut held = shots.held();
            held.page.extract_if(.., |s| id.is_none_or(|id| s.id == id)).collect()
        };
        let_go(&h, left);
        Ok(json!({}))
    });
}

/// For tests: opens the page for drawing, as the card does.
#[cfg(all(feature = "selftest", target_os = "macos"))]
pub fn draw_for_test(app: &AppHandle) -> AppResult<()> {
    let id = shots(app).held().card.as_ref().map_or(0, |s| s.id);
    answer(app, id, Wish::Draw)
}
/// For tests: the number on the card and those the page has open.
#[cfg(all(feature = "selftest", target_os = "macos"))]
pub fn held(app: &AppHandle) -> (Option<u64>, Vec<u64>) {
    let shots = shots(app);
    let h = shots.held();
    (h.card.as_ref().map(|s| s.id), h.page.iter().map(|s| s.id).collect())
}
/// For tests: how many pictures of this run lie in the temporary folder.
#[cfg(all(feature = "selftest", target_os = "macos"))]
pub fn rooms() -> usize {
    let new = |d: &std::fs::DirEntry| {
        d.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t.as_secs() < 90))
    };
    let all = std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten();
    all.filter(|d| d.file_name().to_string_lossy().starts_with(ROOM) && new(d)).count()
}
/// For tests: takes a part without asking and shows the card.
#[cfg(all(feature = "selftest", target_os = "macos"))]
pub fn take_for_test(app: &AppHandle, part: Part) -> AppResult<()> {
    take(app, part, true)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn days_are_those_of_the_calendar() {
        assert_eq!(date(0), (1970, 1, 1));
        assert_eq!(date(20_812), (2026, 12, 25));
        assert_eq!((date(19_782), date(19_783)), ((2024, 2, 29), (2024, 3, 1)));
    }
    #[test]
    fn only_a_png_has_a_size() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 2, 0, 0, 0, 1, 0]);
        assert_eq!(size_of(&png), Some((512, 256)));
        assert_eq!(size_of(&png[..20]), None);
        assert_eq!(size_of(b"GIF89a, and so on, long enough"), None);
    }
    fn picture(id: u64) -> Shot {
        let room = Room::new().unwrap();
        let file = room.path().join("a.png");
        std::fs::write(&file, b"png").unwrap();
        let (room, screen) = (room.seal(&file).unwrap(), Rect::new(0.0, 0.0, 9.0, 9.0));
        Shot { id, room, file, drawn: false, automatic: None, done: Arc::default(), size: (2, 2), scale: 1.0, screen }
    }
    #[test]
    fn a_picture_is_found_by_its_number_and_lives_as_long_as_somebody_has_it() {
        let shots = Shots::default();
        assert!(shots.find(None).is_err());
        let (a, b) = (picture(1), picture(2));
        let (old, new) = (a.file.clone(), b.file.clone());
        shots.held().page.push(a);
        shots.held().card = Some(b);
        // The page works on the one it has open, also when a newer one has come.
        assert_eq!(shots.find(None).unwrap().id, 1);
        assert_eq!(shots.find(Some(2)).unwrap().id, 2);
        assert!(shots.find(Some(3)).is_err());
        let read = shots.find(Some(1)).unwrap();
        shots.held().page.clear();
        assert!(old.exists(), "somebody is still reading it");
        drop(read);
        assert!(!old.exists() && new.exists());
        shots.held().card = None;
        assert!(!new.exists());
    }
    #[test]
    fn capture_and_edit_keep_one_readable_file() {
        assert!(automatic(None));
        assert!(automatic(Some("1")));
        assert!(!automatic(Some("0")));
        let shots = Shots::default();
        let to = tempfile::tempdir().unwrap();
        let mut original = picture(1);
        let encode = |n| {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgba8(n, n).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            bytes.into_inner()
        };
        std::fs::write(&original.file, encode(2)).unwrap();
        let path = put(&original.file, to.path()).unwrap();
        assert_eq!(image::open(&path).unwrap().width(), 2);
        original.automatic = Some(Ok(path.clone()));
        shots.held().last = 1;
        shots.held().page.push(original);
        shots.apply(1, &encode(3)).unwrap();
        assert_eq!(image::open(&path).unwrap().width(), 3);
        assert_eq!(std::fs::read_dir(to.path()).unwrap().count(), 1);
        assert!(shots.apply(2, &encode(4)[..32]).is_err());
        assert_eq!(image::open(&path).unwrap().width(), 3);
        std::fs::write(&path, encode(5)).unwrap();
        assert!(shots.apply(2, &encode(6)).is_err());
        assert_eq!(image::open(path).unwrap().width(), 5);
    }
    #[test]
    fn save_selected_and_drawn_png_by_current_id() {
        let shots = Shots::default();
        let to = tempfile::tempdir().unwrap();
        for (id, size) in [(1, (800u32, 600u32)), (3, (123, 87)), (5, (1920, 1080))] {
            // Window, region and screen all enter the editor as a PNG.
            let mut original = picture(id);
            original.size = size;
            let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            png.extend(size.0.to_be_bytes());
            png.extend(size.1.to_be_bytes());
            png.resize(128, 0);
            std::fs::write(&original.file, &png).unwrap();
            shots.held().last = id;
            shots.held().page.push(original);
            let save_id = |n| {
                let s = shots.find(Some(n)).unwrap();
                let name = save_to(&s, to.path()).unwrap();
                assert!(s.done.load(Ordering::Relaxed));
                std::fs::read(to.path().join(name)).unwrap()
            };
            assert_eq!(save_id(id), png);
            png.push(1);
            let edited = shots.apply(id, &png).unwrap().0;
            assert!(shots.find(Some(id)).is_err());
            assert_eq!(save_id(edited.id), with_scale(&png, 1.0));
        }
    }
    #[test]
    fn editing_an_older_page_keeps_the_newest_picture_and_rejects_replays() {
        let shots = Shots::default();
        let original = picture(1);
        shots.held().page = vec![original.clone(), picture(2)];
        shots.held().last = 2;
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x02".to_vec();
        png.resize(100_000, 0);
        let (edited, _) = shots.apply(1, &png).unwrap();
        assert_eq!(edited.id, 3);
        assert_ne!(original.room.path(), edited.room.path());
        assert_eq!(std::fs::read(&original.file).unwrap(), b"png");
        assert!(edited.drawn && original.done.load(Ordering::Relaxed));
        assert_eq!(std::fs::read(&edited.file).unwrap(), with_scale(&png, 1.0));
        assert_eq!(shots.find(None).unwrap().id, 2);
        assert!(shots.apply(1, &png).is_err());
    }
    #[test]
    fn what_others_put_beside_a_picture_is_kept() {
        let (s, to) = (picture(1), tempfile::tempdir().unwrap());
        s.room.rescue(to.path());
        assert_eq!(std::fs::read_dir(to.path()).unwrap().count(), 0, "our own picture is no loss");
        std::fs::write(s.room.path().join("a.jpg"), b"result").unwrap();
        std::fs::write(&s.file, b"changed by another app").unwrap();
        s.room.rescue(to.path());
        assert_eq!(std::fs::read(to.path().join("a.jpg")).unwrap(), b"result");
        assert_eq!(std::fs::read(to.path().join("a.png")).unwrap(), b"changed by another app");
    }
    #[test]
    fn our_own_picture_is_known_however_its_name_is_written() {
        // Written apart into single letters, as programs of the system do it.
        let apart = "\u{1109}\u{1173}\u{110f}\u{1173}\u{1105}\u{1175}\u{11ab}.png";
        let (room, to) = (Room::new().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(room.path().join(apart), b"png").unwrap();
        let file = room.path().join("\u{c2a4}\u{d06c}\u{b9b0}.png");
        if file.exists() {
            let room = room.seal(&file).unwrap();
            room.rescue(to.path());
            assert_eq!(std::fs::read_dir(to.path()).unwrap().count(), 0);
        }
    }
    #[test]
    fn a_picture_says_how_large_it_is_in_points() {
        assert_eq!(crc(b"IEND"), 0xAE42_6082);
        let png = [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(), &[7; 40]].concat();
        let new = with_scale(&png, 2.0);
        assert_eq!((&new[..33], &new[54..]), (&png[..33], &png[33..]));
        // 96 points to the inch on Windows, 72 elsewhere.
        let per_metre: u32 = if cfg!(windows) { 7559 } else { 5669 };
        assert_eq!((&new[37..41], &new[41..45], new[49]), (b"pHYs".as_slice(), per_metre.to_be_bytes().as_slice(), 1));
        assert_eq!(with_scale(&new, 2.0), new);
    }
    #[test]
    fn saving_never_replaces_anything() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let file = a.path().join("스크린샷 1.png");
        std::fs::write(&file, b"new").unwrap();
        std::fs::write(b.path().join("스크린샷 1.png"), b"old").unwrap();
        let to = put(&file, b.path()).unwrap();
        assert_eq!(to.file_name().unwrap().to_string_lossy(), "스크린샷 1 2.png");
        assert_eq!(std::fs::read(b.path().join("스크린샷 1.png")).unwrap(), b"old");
        assert_eq!(std::fs::read(to).unwrap(), b"new");
    }

    #[test]
    fn last_available_screenshot_name_then_exhaustion_leaves_no_debris() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let source = dir.join("사진.원본.png");
        std::fs::write(&source, b"capture").unwrap();
        for n in 2..99 {
            std::fs::write(dir.join(format!("사진.원본 {n}.png")), b"old").unwrap();
        }
        let last = put(&source, dir).unwrap();
        assert_eq!(last, dir.join("사진.원본 99.png"));
        assert_eq!(std::fs::read(&last).unwrap(), b"capture");
        std::fs::write(&source, b"next").unwrap();
        assert!(put(&source, dir).is_err());
        assert_eq!(std::fs::read(source).unwrap(), b"next");
        assert_eq!(std::fs::read(last).unwrap(), b"capture");
        for n in 2..99 {
            assert_eq!(std::fs::read(dir.join(format!("사진.원본 {n}.png"))).unwrap(), b"old");
        }
        assert_eq!(std::fs::read_dir(dir).unwrap().count(), 99);
    }
}

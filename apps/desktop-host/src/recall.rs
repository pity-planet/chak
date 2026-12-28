//! The memory: what was copied and what the user added, searchable, on this computer only. Off until switched on.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_recall::{is_link, refuse, snippet, ALWAYS_EXCLUDED, LONGEST};
use ol_storage::{Found, Memory, Search};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const KEY: &str = "recall";
/// macOS and Windows tell nobody when something is copied; the counter costs next to nothing to look at.
const LOOK: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Prefs {
    clipboard: bool,
    file_refs: bool,
    days: u32,
    megabytes: u32,
    /// Identifier and name of apps whose copies are left alone.
    excluded: Vec<(String, String)>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self { file_refs: false, clipboard: false, days: 30, megabytes: 50, excluded: Vec::new() }
    }
}

pub struct Recall {
    app: Arc<App>,
    capture: Mutex<Option<(u64, Vec<u8>)>>,
    next: AtomicU64,
    prefs: Mutex<Prefs>,
    turn: AtomicU64,
    /// Count of the clipboard after we wrote to it ourselves.
    own: AtomicI64,
    /// Things left out since the start, by reason; shown so that silence is not mistaken for a fault.
    left_out: AtomicU64,
    /// The app in front now, the one before it, and when they changed places.
    fronts: Mutex<Option<(String, String, Instant)>>,
}

fn unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

impl Recall {
    pub fn new(app: &Arc<App>) -> Self {
        let prefs =
            app.store().setting(KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Self {
            app: app.clone(),
            capture: Mutex::default(),
            next: AtomicU64::new(1),
            prefs: Mutex::new(prefs),
            turn: AtomicU64::new(0),
            own: AtomicI64::new(-1),
            left_out: AtomicU64::new(0),
            fronts: Mutex::default(),
        }
    }
    fn prefs(&self) -> Prefs {
        self.prefs.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
    fn listening(&self) -> bool {
        self.app.is_enabled(ModuleId::Recall) && !self.app.is_paused() && self.prefs().clipboard
    }

    fn keep(&self, m: &Memory) -> AppResult<i64> {
        self.keep_with_reason(m, None)
    }
    fn keep_with_reason(&self, m: &Memory, reason: Option<&str>) -> AppResult<i64> {
        let p = self.prefs();
        let mut store = self.app.store();
        if m.source.is_some() && !self.prefs().clipboard {
            return Err(AppError::new(ErrorCode::Cancelled, "저장을 중지했습니다."));
        }
        let id = store.remember(m)?;
        if m.kind == "file" {
            store.memory_reason(id, reason)?;
        }
        store.trim_memory(unix() - i64::from(p.days) * 86_400, i64::from(p.megabytes) * 1_000_000)?;
        drop(store);
        self.app.bus.publish("recall.changed", None, Value::Null);
        Ok(id)
    }

    fn look(&self) {
        let os = &self.app.platform;
        // Asked first: while the screen is locked or a password manager is in front, nothing is even read.
        if os.is_locked() {
            return;
        }
        let from = os.front_app();
        let excluded = |id: &str| ALWAYS_EXCLUDED.contains(&id) || self.prefs().excluded.iter().any(|(x, _)| x == id);
        // The copy is noticed a moment late. Whoever was in front in that moment may have made it.
        let before = self.fronts.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let before = before.filter(|(.., at)| at.elapsed() < LOOK + Duration::from_millis(700)).map(|(_, b, _)| b);
        // Not knowing where it came from is reason enough to leave it.
        if from.as_deref().is_none_or(excluded) || before.as_deref().is_some_and(excluded) {
            self.left_out.fetch_add(1, Ordering::Relaxed);
            return;
        }
        // `None` also when the copying app has marked the content as secret or passing.
        let count = os.clipboard_count();
        let Some(text) = os.clipboard_text() else {
            if self.prefs().file_refs && !self.app.demo && std::env::var_os("OL_TEST_CLIPBOARD").is_none() {
                #[cfg(target_os = "macos")]
                let copied = pasteboard::files();
                #[cfg(windows)]
                let copied =
                    ol_platform_windows::clipboard::files().into_iter().map(|p| p.to_string_lossy().into_owned());
                for path in copied {
                    if !self.listening()
                        || !self.prefs().file_refs
                        || os.clipboard_count() != count
                        || os.front_app() != from
                        || os.is_locked()
                    {
                        break;
                    }
                    let Some(name) = Path::new(&path).file_name().and_then(|n| n.to_str()) else { continue };
                    if refuse(name).is_some() {
                        continue;
                    }
                    if self
                        .keep(&Memory {
                            kind: "file",
                            body: name,
                            target: Some(&path),
                            source: from.as_deref(),
                            at: unix(),
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
            return;
        };
        if os.clipboard_count() != count || !self.listening() {
            return;
        }
        if refuse(&text).is_some() {
            self.left_out.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let text: String = text.trim().chars().take(LONGEST).collect();
        let link = is_link(&text);
        let m = Memory {
            kind: if link { "link" } else { "text" },
            body: &text,
            target: link.then_some(text.as_str()),
            source: from.as_deref(),
            at: unix(),
        };
        if let Err(e) = self.keep(&m) {
            eprintln!("memory not kept: {}", e.code.as_str());
        }
    }

    /// Remembers a file the user pointed at: its name, place and, for plain text, its beginning; for a picture such as a
    /// screenshot, the letters in it, read on this computer.
    fn add_file(&self, path: &Path) -> AppResult<()> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let place = path.to_str().ok_or_else(|| AppError::invalid("이름을 읽을 수 없는 파일입니다."))?;
        let mut body = name.clone();
        let mut reason = Some("내용을 읽을 수 없는 형식");
        let plain = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase);
        if plain.is_some_and(|e| ["txt", "md", "csv", "tsv", "log", "json", "srt"].contains(&e.as_str())) {
            use std::io::Read;
            let mut bytes = Vec::new();
            reason = Some("읽을 수 없거나 빈 파일");
            if let Ok(f) = std::fs::File::open(path) {
                if f.take(LONGEST as u64 * 3).read_to_end(&mut bytes).is_err() {
                    bytes.clear();
                }
            }
            let text: String = String::from_utf8_lossy(&bytes).chars().take(LONGEST).collect();
            // A file with a key in it is remembered by name only.
            if !text.is_empty() && !text.contains(char::REPLACEMENT_CHARACTER) {
                if refuse(&text).is_some() {
                    reason = Some("민감한 내용이 있어 제외함");
                } else {
                    reason = None;
                    body = format!("{name}\n{text}");
                }
            }
        }
        let picture = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase);
        if picture.is_some_and(|e| ["png", "jpg", "jpeg", "heic", "webp", "tif", "tiff"].contains(&e.as_str())) {
            let os = crate::file_commands::native();
            // Without letters, or where the system cannot read them, the name still helps.
            let text = os.decode_image(path).and_then(|b| os.letters(&b)).unwrap_or_default();
            let text: String = text.chars().take(LONGEST).collect();
            reason =
                Some(if text.is_empty() { "글자를 찾지 못함" } else { "민감한 내용이 있어 제외함" });
            if !text.is_empty() && refuse(&text).is_none() {
                reason = None;
                body = format!("{name}\n{text}");
            }
        }
        self.keep_with_reason(
            &Memory { kind: "file", body: &body, target: Some(place), source: None, at: unix() },
            reason,
        )?;
        Ok(())
    }
}

fn me(app: &AppHandle) -> Arc<Recall> {
    app.state::<Arc<Recall>>().inner().clone()
}

/// Hears of every change of the app in front.
pub fn front_changed(app: &AppHandle, pid: i32) {
    let r = me(app);
    if !r.listening() {
        return;
    }
    let Some(id) = r.app.platform.app_of(&[pid]) else { return };
    let mut f = r.fronts.lock().unwrap_or_else(PoisonError::into_inner);
    let was = f.as_ref().map(|(now, ..)| now.clone()).unwrap_or_default();
    if was != id {
        *f = Some((id, was, Instant::now()));
    }
}

/// Lets go of what is older than the user wants to keep, also while nothing new comes in.
pub fn tidy(app: &AppHandle) {
    let r = me(app);
    let p = r.prefs();
    let gone = r.app.store().trim_memory(unix() - i64::from(p.days) * 86_400, i64::from(p.megabytes) * 1_000_000);
    if let Err(e) = gone {
        eprintln!("memory not tidied: {}", e.code.as_str());
    }
}

/// Starts or stops looking at the clipboard. What was copied before is not taken in.
pub fn refresh(app: &AppHandle) {
    let r = me(app);
    let turn = r.turn.fetch_add(1, Ordering::SeqCst) + 1;
    if !r.listening() {
        return;
    }
    std::thread::spawn(move || {
        let count = || r.app.platform.clipboard_count();
        let mut last = count();
        while r.turn.load(Ordering::SeqCst) == turn {
            std::thread::sleep(LOOK);
            let now = count();
            if now != last {
                last = now;
                if now != Some(r.own.load(Ordering::SeqCst)) && r.turn.load(Ordering::SeqCst) == turn {
                    r.look();
                }
            }
        }
    });
}

fn shown(f: &Found, query: &str) -> Value {
    let missing = f.kind == "file" && f.target.as_deref().is_some_and(|t| !Path::new(t).exists());
    json!({ "id": f.id,"project":f.project,"reason":f.reason,"score":f.score, "kind": f.kind, "text": snippet(&f.body, query, 140), "source": f.source, "at": f.at,
            "length": f.body.chars().count(), "missing": missing })
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Recall), ..spec };
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ById {
        id: i64,
    }
    let view = |x: &Recall| -> AppResult<Value> {
        let (count, bytes) = x.app.store().memory_size()?;
        Ok(json!({ "prefs": x.prefs(), "count": count, "bytes": bytes, "leftOut": x.left_out.load(Ordering::Relaxed),
                   "listening": x.listening() }))
    };

    let h = handle.clone();
    r.register(on(write("recall.capture")), move |_, args| {
        use base64::Engine;
        parse_args::<NoArgs>(args)?;
        let x = me(&h);
        if x.app.is_paused() || x.app.platform.is_locked() {
            return Err(AppError::invalid("화면이 잠겨 있거나 기능이 일시 정지되어 있습니다."));
        }
        let mut slot = x.capture.try_lock().map_err(|_| AppError::invalid("이미 스크린샷을 찍고 있습니다."))?;
        *slot = None;
        #[cfg(windows)]
        let capture_once = || {
            std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        ol_platform_windows::shot::capture(false, || {
                            !x.app.is_paused() && !x.app.platform.is_locked() && x.app.is_enabled(ModuleId::Recall)
                        })
                        .map(|(png, _)| png)
                    })
                    .join()
                    .map_err(|_| AppError::internal("스크린샷을 찍지 못했습니다. 다시 시도하세요."))?
            })
        };
        let bytes = capture_once()?;
        let id = x.next.fetch_add(1, Ordering::Relaxed);
        let image = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes));
        *slot = Some((id, bytes));
        Ok(json!({"id":id,"image":image}))
    });
    let h = handle.clone();
    r.register(on(write("recall.capture_decide")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: u64,
            save: bool,
        }
        let a: Args = parse_args(args)?;
        let x = me(&h);
        let (_, bytes) = x
            .capture
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take_if(|(id, _)| *id == a.id)
            .ok_or_else(|| AppError::invalid("시간이 지나 저장할 수 없습니다. 스크린샷을 다시 찍으세요."))?;
        if !a.save {
            return Ok(json!(false));
        }
        let Some(path) =
            rfd::FileDialog::new().set_title("스크린샷을 PNG 파일로 저장").set_file_name("스크린샷.png").save_file()
        else {
            return Ok(json!(false));
        };
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
            return Err(AppError::invalid("파일 이름은 .png로 끝나야 합니다."));
        }
        save_capture(&path, &bytes)?;
        x.add_file(&path)?;
        Ok(json!(true))
    });
    let h = handle.clone();
    r.register(on(read("recall.status")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        view(&me(&h))
    });
    let h = handle.clone();
    r.register(on(read("recall.search")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            query: String,
            #[serde(default)]
            vector: bool,
            project: Option<String>,
            kind: Option<String>,
            /// Only the last so many days.
            days: Option<u32>,
            limit: u32,
        }
        let a: Args = parse_args(args)?;
        if a.query.chars().count() > 200 {
            return Err(AppError::invalid("검색어가 너무 깁니다."));
        }
        let since = a.days.map_or(0, |d| unix() - i64::from(d) * 86_400);
        let search =
            Search { project: a.project.as_deref(), query: &a.query, kind: a.kind.as_deref(), since, limit: a.limit };
        let x = me(&h);
        let found = if a.vector { x.app.store().vector_search(&search)? } else { x.app.store().recall(&search)? };
        Ok(json!(found.iter().map(|f| shown(f, &a.query)).collect::<Vec<_>>()))
    });
    let h = handle.clone();
    r.register(on(write("recall.use")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: i64,
            /// Copy, or go to where it came from.
            open: bool,
        }
        let a: Args = parse_args(args)?;
        let x = me(&h);
        let f = x.app.store().memory(a.id)?;
        match (a.open, f.kind.as_str(), &f.target) {
            (true, "link", Some(t)) => x.app.platform.open_url(t)?,
            (true, "file", Some(t)) => {
                let path = PathBuf::from(t);
                if !path.exists() {
                    return Err(AppError::new(ErrorCode::NotFound, "파일이 옮겨졌거나 삭제되었습니다."));
                }
                x.app.platform.reveal(&path)?;
            }
            _ => {
                let text = f.target.filter(|_| f.kind != "text").unwrap_or(f.body);
                crate::system_commands::copy(text)?;
                x.own.store(x.app.platform.clipboard_count().unwrap_or(-1), Ordering::SeqCst);
            }
        }
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("recall.project")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: i64,
            project: Option<String>,
        }
        let a: Args = parse_args(args)?;
        let x = me(&h);
        x.app.store().memory_project(a.id, a.project.as_deref())?;
        x.app.bus.publish("recall.changed", None, Value::Null);
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("recall.delete")), move |_, args| {
        let x = me(&h);
        x.app.store().forget(parse_args::<ById>(args)?.id)?;
        x.app.bus.publish("recall.changed", None, Value::Null);
        Ok(Value::Null)
    });
    // Works while the module is off: switching it off is when people want to clear it.
    let h = handle.clone();
    r.register(write("recall.clear"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let x = me(&h);
        let n = x.app.store().forget_all()?;
        x.app.bus.publish("recall.changed", None, Value::Null);
        Ok(json!({ "count": n }))
    });
    let h = handle.clone();
    r.register(on(write("recall.migrate")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let x = me(&h);
        let Some(folder) = rfd::FileDialog::new().set_title("복사 기록을 저장할 새 폴더 선택").pick_folder()
        else {
            return Ok(json!(false));
        };
        let path = folder.join("recall.sqlite");
        let size = x.app.store().memory_size()?;
        let lines = [
            path.display().to_string(),
            format!(
                "복사 기록 {}개({}KB)를 새 폴더에 복사하고, 앞으로 그곳에 저장합니다.",
                size.0,
                (size.1 + 999) / 1000
            ),
            "이전 폴더의 기록은 그대로 남습니다. 앞으로 삭제하는 기록은 새 폴더에서만 삭제됩니다.".to_owned(),
        ];
        if crate::ask::confirm(&h, "복사 기록의 저장 위치를 바꿀까요?", &lines, "변경", &|| false).is_err()
        {
            return Ok(json!(false));
        }
        x.app.store().migrate_memory(&path, size)?;
        Ok(json!(true))
    });
    let h = handle.clone();
    r.register(on(write("recall.rebuild")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!({ "count": me(&h).app.store().rebuild_memory()? }))
    });
    let h = handle.clone();
    r.register(on(write("recall.set")), move |_, args| {
        let p: Prefs = parse_args(args)?;
        if !(1..=365).contains(&p.days) || !(1..=1000).contains(&p.megabytes) || p.excluded.len() > 100 {
            return Err(AppError::invalid("보관 기간은 1~365일, 최대 크기는 1~1000MB로 정하세요."));
        }
        let x = me(&h);
        let text = serde_json::to_string(&p).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
        x.app.store().set_setting(KEY, &text)?;
        x.app.store().trim_memory(unix() - i64::from(p.days) * 86_400, i64::from(p.megabytes) * 1_000_000)?;
        *x.prefs.lock().unwrap_or_else(PoisonError::into_inner) = p;
        refresh(&h);
        view(&x)
    });
    // What a shorter time or smaller size would delete, before it does.
    let h = handle.clone();
    r.register(on(read("recall.preview_limit")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            days: u32,megabytes:Option<u32>,
        }
 let a:Args=parse_args(args)?;let before = unix() - i64::from(a.days) * 86_400;
        Ok(json!({ "count": me(&h).app.store().trim_count(before,i64::from(a.megabytes.unwrap_or(u32::MAX))*1_000_000)? }))
    });
    let h = handle.clone();
    r.register(on(write("recall.add_files")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let picked = rfd::FileDialog::new().set_title("추가할 파일 선택").pick_files().unwrap_or_default();
        let x = me(&h);
        for p in picked.iter().take(200) {
            x.add_file(p)?;
        }
        Ok(json!({ "count": picked.len().min(200) }))
    });
    let h = handle.clone();
    r.register(on(write("recall.export")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let picked = rfd::FileDialog::new().set_title("복사 기록 내보내기").set_file_name("복사 기록.json").save_file();
        let Some(path) = picked else { return Ok(json!({ "saved": false })) };
        let place = ol_file::output::Place::chosen(&path);
        let x = me(&h);
        let mut all: Vec<Found> = Vec::new();
        x.app.store().every_memory(|f| all.push(f))?;
        let text =
            serde_json::to_string_pretty(&all).map_err(|_| AppError::internal("복사 기록을 내보내지 못했습니다."))?;
        place.write(text.as_bytes())?;
        Ok(json!({ "saved": true, "count": all.len() }))
    });
}

/// For tests: takes in one file without the dialog.
#[cfg(feature = "selftest")]
pub fn add_for_test(app: &AppHandle, path: &Path) -> AppResult<()> {
    me(app).add_file(path)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn capture_once() -> AppResult<Vec<u8>> {
    Err(AppError::invalid("복사 기록에 스크린샷을 저장하는 기능은 macOS에서만 사용할 수 있습니다."))
}
#[cfg(target_os = "macos")]
fn capture_once() -> AppResult<Vec<u8>> {
    let fail = || AppError::invalid("스크린샷을 찍지 못했습니다. 시스템 설정에서 화면 기록 권한을 확인하세요.");
    let dir = tempfile::tempdir().map_err(|_| fail())?;
    let path = dir.path().join("preview.png");
    let result = std::process::Command::new("/usr/sbin/screencapture")
        .args(["-i", "-t", "png"])
        .arg(&path)
        .status()
        .map_err(|_| fail())?;
    if !result.success() || !path.is_file() {
        return Err(fail());
    }
    if path.metadata().map_err(|_| fail())?.len() > 24_000_000 {
        return Err(AppError::invalid("영역이 너무 큽니다. 더 작게 선택하세요."));
    }
    let bytes = std::fs::read(path).map_err(|_| fail())?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(fail());
    }
    Ok(bytes)
}
fn save_capture(path: &Path, bytes: &[u8]) -> AppResult<()> {
    use std::io::Write;
    let fail = || AppError::invalid("새 파일로 저장하지 못했습니다. 다른 이름이나 위치를 선택하세요.");
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(fail)?).map_err(|_| fail())?;
    tmp.write_all(bytes).and_then(|()| tmp.as_file().sync_all()).map_err(|_| fail())?;
    tmp.persist_noclobber(path).map_err(|_| fail())?;
    Ok(())
}
#[test]
#[allow(clippy::unwrap_used)]
fn capture_never_replaces() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("test.png");
    save_capture(&path, b"first").unwrap();
    assert!(save_capture(&path, b"second").is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"first");
    let p: Prefs = serde_json::from_str("{}").unwrap();
    assert!(!p.file_refs);
}

#[cfg(target_os = "macos")]
mod pasteboard {
    use std::ffi::c_void;
    type Ref = *const c_void;
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {

        fn PasteboardCreate(name: Ref, out: *mut Ref) -> i32;
        fn PasteboardSynchronize(board: Ref) -> u32;
        fn PasteboardGetItemCount(board: Ref, count: *mut usize) -> i32;
        fn PasteboardGetItemIdentifier(board: Ref, index: isize, id: *mut Ref) -> i32;
        fn PasteboardCopyItemFlavors(board: Ref, id: Ref, types: *mut Ref) -> i32;
        fn PasteboardCopyItemFlavorData(board: Ref, id: Ref, kind: Ref, data: *mut Ref) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(obj: Ref);
        fn CFStringCreateWithCString(allocator: Ref, s: *const i8, encoding: u32) -> Ref;
        fn CFArrayGetCount(obj: Ref) -> isize;
        fn CFArrayGetValueAtIndex(obj: Ref, index: isize) -> Ref;
        fn CFStringGetCString(obj: Ref, buf: *mut i8, size: isize, enc: u32) -> u8;
        fn CFDataGetLength(obj: Ref) -> isize;
        fn CFDataGetBytePtr(obj: Ref) -> *const u8;
    }
    struct Owned(Ref);
    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: only Create and Copy results are owned.
                unsafe { CFRelease(self.0) }
            }
        }
    }
    pub fn files() -> Vec<String> {
        read().unwrap_or_default()
    }
    fn read() -> Option<Vec<String>> {
        let mut out = Vec::new();
        let mut board = Owned(std::ptr::null());
        // SAFETY: references stay live through each borrowed array and data access.
        unsafe {
            let name = Owned(CFStringCreateWithCString(
                std::ptr::null(),
                c"com.apple.pasteboard.clipboard".as_ptr(),
                0x08000100,
            ));
            if name.0.is_null() || PasteboardCreate(name.0, &mut board.0) != 0 || board.0.is_null() {
                return None;
            }
            PasteboardSynchronize(board.0);
            let mut count = 0usize;
            if PasteboardGetItemCount(board.0, &mut count) != 0 || count > 100 {
                return None;
            }
            for i in 1..=count {
                let mut id = std::ptr::null();
                let mut types = Owned(std::ptr::null());
                if PasteboardGetItemIdentifier(board.0, i as isize, &mut id) != 0
                    || PasteboardCopyItemFlavors(board.0, id, &mut types.0) != 0
                    || types.0.is_null()
                {
                    return None;
                }
                let mut file = std::ptr::null();
                for j in 0..CFArrayGetCount(types.0) {
                    let kind = CFArrayGetValueAtIndex(types.0, j);
                    let mut buf = [0i8; 256];
                    if CFStringGetCString(kind, buf.as_mut_ptr(), 256, 0x08000100) == 0 {
                        return None;
                    }
                    match std::ffi::CStr::from_ptr(buf.as_ptr()).to_str().ok()? {
                        "org.nspasteboard.ConcealedType"
                        | "org.nspasteboard.TransientType"
                        | "org.nspasteboard.AutoGeneratedType"
                        | "com.agilebits.onepassword"
                        | "de.petermaurer.TransientPasteboardType"
                        | "Pasteboard generator type" => return None,
                        "public.file-url" => file = kind,
                        _ => {}
                    }
                }
                if file.is_null() {
                    continue;
                }
                let mut data = Owned(std::ptr::null());
                if PasteboardCopyItemFlavorData(board.0, id, file, &mut data.0) != 0 || data.0.is_null() {
                    return None;
                }
                let n = CFDataGetLength(data.0);
                if !(1..=16384).contains(&n) {
                    return None;
                }
                let url = std::str::from_utf8(std::slice::from_raw_parts(CFDataGetBytePtr(data.0), n as usize)).ok()?;
                if let Some(path) = ol_recall::local_file(url) {
                    out.push(path)
                }
            }
        }
        Some(out)
    }
}

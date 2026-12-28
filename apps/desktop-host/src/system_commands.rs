//! System controls, command palette, selection context and the Backspace option.

use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY, UI_AND_REMOTE};
use crate::slide::{self, Slide};
use ol_core::platform::{Selected, TrashOutcome};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Manager};

const LINKS: &str = "launcher.links";
const RECENT: &str = "launcher.recent";
const RECENT_LIMIT: usize = 8;

fn system(spec: CommandSpec) -> CommandSpec {
    CommandSpec { module: Some(ModuleId::System), allowed_when_paused: false, ..spec }
}

/// The selection taken when the palette opened. Memory only, replaced each time and dropped when it closes.
#[derive(Default)]
pub struct Picked(Mutex<Selected>);

impl Picked {
    fn set(&self, s: Selected) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = s;
    }
    pub fn get(&self) -> Selected {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Broad kind by extension. Only used to choose suggestions; tools check the real content themselves.
fn kind(path: &Path) -> &'static str {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "heic" | "gif" | "tif" | "tiff" | "bmp" => "image",
        "pdf" => "pdf",
        "mp4" | "mov" | "m4v" | "avi" | "mkv" | "webm" => "video",
        "mp3" | "wav" | "m4a" | "aac" | "flac" | "aiff" | "ogg" => "audio",
        "hwp" | "hwpx" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "csv" | "txt" | "md" => "document",
        "zip" => "archive",
        _ if ext.is_empty() => "folder_or_other",
        _ => "other",
    }
}

/// What the UI may know: how many and which kinds, never names or text.
fn summary(s: &Selected) -> Value {
    match s {
        Selected::Nothing => json!({ "kind": "nothing" }),
        Selected::Files(f) => {
            let kinds: BTreeSet<_> = f.iter().map(|p| kind(p)).collect();
            json!({ "kind": "files", "count": f.len(), "kinds": kinds })
        }
        Selected::Text(t) => json!({ "kind": "text", "characters": t.chars().count() }),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    id: String,
    label: String,
    /// Empty for a file or folder.
    url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<PathBuf>,
}

/// Web addresses only: no file, script or app-specific schemes.
fn clean_url(text: &str) -> AppResult<String> {
    let text = text.trim();
    let full = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
    tauri::Url::parse(&full)
        .ok()
        .filter(|u| {
            matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| h.contains('.') || h == "localhost")
        })
        .filter(|u| u.username().is_empty() && u.password().is_none() && full.len() <= 2000)
        .map(|u| u.to_string())
        .ok_or_else(|| AppError::invalid("http:// 또는 https://로 시작하는 주소를 입력하세요."))
}

fn load<T: serde::de::DeserializeOwned + Default>(app: &App, key: &str) -> AppResult<T> {
    Ok(app.store().setting(key)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
}

pub fn remember_app(app: &App, id: &str) -> AppResult<()> {
    let mut recent: Vec<String> = load(app, RECENT)?;
    recent.retain(|r| r != id);
    recent.insert(0, id.to_owned());
    recent.truncate(RECENT_LIMIT);
    app.store().set_setting(RECENT, &json!(recent).to_string())
}

pub fn start_keys(app: &Arc<App>) -> AppResult<()> {
    let target = Arc::downgrade(app);
    app.platform.start_backspace(Arc::new(move |outcome| {
        let Some(app) = target.upgrade() else { return };
        let payload = match outcome {
            TrashOutcome::Moved { count } => json!({ "result": "moved", "count": count }),
            TrashOutcome::Unconfirmed { left } => json!({ "result": "unconfirmed", "count": left }),
            TrashOutcome::Left(reason) => json!({ "result": "left", "reason": reason }),
            TrashOutcome::Stopped => json!({ "result": "stopped" }),
        };
        // The key handler must not wait for the interface.
        std::thread::spawn(move || app.bus.publish("keys.outcome", None, payload));
    }))
}

pub fn copy(text: String) -> AppResult<()> {
    #[cfg(all(feature = "selftest", target_os = "macos"))]
    if std::env::var_os("OL_TEST_CLIPBOARD").is_some() {
        ol_platform_macos::probe::copy(&text, false);
        return Ok(());
    }
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|_| AppError::internal("클립보드에 복사하지 못했습니다."))
}

const SAMPLES: usize = 3;
fn sample_file(dir: &std::path::Path, n: usize) -> PathBuf {
    dir.join(format!("지워도 되는 파일 {n}.txt"))
}

/// Three small files in a new temporary folder, for trying the Backspace option without risk.
fn sample_folder() -> AppResult<PathBuf> {
    let io = |_| AppError::internal("연습용 폴더를 만들지 못했습니다.");
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let dir = std::env::temp_dir().join(format!("operating-layer-sample-{stamp}"));
    std::fs::create_dir(&dir).map_err(io)?;
    for n in 1..=SAMPLES {
        std::fs::write(sample_file(&dir, n), "Operating Layer가 만든 연습용 파일입니다.\n").map_err(io)?;
    }
    Ok(dir)
}

pub fn register(r: &mut Router, handle: &AppHandle, app: &Arc<App>) {
    r.register(read("touch.tick"), |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Tick {
            strong: bool,
        }
        let Tick { strong } = parse_args(args)?;
        #[cfg(target_os = "macos")]
        ol_platform_macos::on_main(move |_| ol_platform_macos::actions::knock(strong))?;
        #[cfg(not(target_os = "macos"))]
        let _ = strong;
        Ok(Value::Null)
    });
    let a = app.clone();
    r.register(read("keys.status"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!({ "enabled": a.is_enabled(ModuleId::Keys), "active": a.platform.backspace_on() }))
    });
    let a = app.clone();
    let made: Arc<std::sync::Mutex<Option<PathBuf>>> = Arc::default();
    let sample = made.clone();
    r.register(write("keys.sample"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let dir = sample_folder()?;
        a.platform.reveal(&dir)?;
        *made.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(dir);
        Ok(Value::Null)
    });
    // How many of them are in the folder: fewer after Backspace, all again after undoing it in the file manager.
    r.register(read("keys.sample_state"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let dir = sample.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        Ok(json!(dir.map(
            |d| json!({ "of": SAMPLES, "here": (1..=SAMPLES).filter(|n| sample_file(&d, *n).is_file()).count() })
        )))
    });

    let (h, a) = (handle.clone(), app.clone());
    r.register(CommandSpec { sources: UI_AND_REMOTE, ..system(read("control.get")) }, move |_, args| {
        parse_args::<NoArgs>(args)?;
        let audio = a.platform.audio();
        let brightness = a.platform.brightness();
        Ok(json!({
            "audio": audio.as_ref().ok(),
            "audioError": audio.err().map(|e| e.message),
            "brightness": brightness.as_ref().ok(),
            "brightnessError": brightness.err().map(|e| e.message),
            "minBrightness": h.state::<Slide>().prefs().darkest,
            // The screen the panel is on, so the dial turns the light in front of the user.
            "displayId": slide::display_in_use(&h).ok().map(|d| d.id),
        }))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(CommandSpec { sources: UI_AND_REMOTE, ..system(write("control.set")) }, move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(tag = "target", rename_all = "snake_case", deny_unknown_fields)]
        enum Args {
            Volume {
                level: f64,
            },
            Mute {
                muted: bool,
            },
            Brightness {
                #[serde(rename = "displayId")]
                display_id: String,
                level: f64,
            },
        }
        let range = |v: f64| {
            if (0.0..=1.0).contains(&v) {
                Ok(v)
            } else {
                Err(AppError::invalid("값은 0에서 1 사이여야 합니다."))
            }
        };
        let value = match parse_args(args)? {
            Args::Volume { level } => json!({ "audio": a.platform.set_volume(range(level)?)? }),
            Args::Mute { muted } => json!({ "audio": a.platform.set_muted(muted)? }),
            Args::Brightness { display_id, level } => {
                let lowest = h.state::<Slide>().prefs().darkest;
                // From afar nobody sees that a screen has gone dark.
                let far = ctx.source == ol_core::Source::Remote;
                let lowest = if far { lowest.max(ol_core::platform::MIN_BRIGHTNESS) } else { lowest };
                let actual = a.platform.set_brightness(&display_id, range(level)?.max(lowest))?;
                json!({ "displayId": display_id, "level": actual })
            }
        };
        a.bus.publish("control.changed", Some(ctx.request_id), value.clone());
        Ok(value)
    });

    let (h, a) = (handle.clone(), app.clone());
    let palette = move |_: &ol_core::CallContext, args: Value| {
        parse_args::<NoArgs>(args)?;
        // Taken before the palette gets the keyboard, and only when the user allowed it.
        let picked = if h.state::<Slide>().prefs().read_selection {
            a.platform.selection().unwrap_or_default()
        } else {
            Selected::Nothing
        };
        h.state::<Picked>().set(picked);
        Ok(json!({ "visible": slide::toggle(&h, Some("palette"))? }))
    };
    // Without the ring under the pointer, the search offers what can be done with the selection.
    #[cfg(windows)]
    r.register(CommandSpec { sources: UI_AND_HOTKEY, ..system(write("ring.help")) }, palette.clone());
    r.register(CommandSpec { sources: UI_AND_HOTKEY, ..system(write("palette.toggle")) }, palette);
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_HOTKEY, ..system(write("quick.toggle")) }, move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            page: String,
        }
        let page = parse_args::<Args>(args)?.page;
        if !["dial", "slider"].contains(&page.as_str()) {
            return Err(AppError::invalid("열 수 없는 화면입니다."));
        }
        Ok(json!({ "visible": slide::toggle(&h, Some(&page))? }))
    });

    let h = handle.clone();
    r.register(system(write("quick.tear")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        slide::tear(&h)?;
        Ok(Value::Null)
    });

    let h = handle.clone();
    r.register(system(read("selection.context")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(summary(&h.state::<Picked>().get()))
    });
    let h = handle.clone();
    r.register(system(write("selection.run")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Action {
            CopyPaths,
            CopyNames,
            TotalSize,
            CopyPlainText,
            CountText,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            action: Action,
        }
        let picked = h.state::<Picked>().get();
        let wrong = || AppError::new(ErrorCode::Conflict, "선택한 항목이 바뀌었습니다. 검색을 다시 여세요.");
        let message = match (parse_args::<Args>(args)?.action, picked) {
            (Action::CopyPaths, Selected::Files(f)) => {
                copy(f.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n"))?;
                format!("경로 {}개를 복사했습니다.", f.len())
            }
            (Action::CopyNames, Selected::Files(f)) => {
                copy(
                    f.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy()).collect::<Vec<_>>().join("\n"),
                )?;
                format!("이름 {}개를 복사했습니다.", f.len())
            }
            (Action::TotalSize, Selected::Files(f)) => {
                let sizes: Vec<_> =
                    f.iter().filter_map(|p| p.symlink_metadata().ok().filter(|m| m.is_file())).collect();
                let total: u64 = sizes.iter().map(std::fs::Metadata::len).sum();
                let skipped = f.len() - sizes.len();
                let note = if skipped > 0 { format!(" (폴더 등 {skipped}개 제외)") } else { String::new() };
                format!("파일 {}개, 전체 크기 {}{note}", sizes.len(), human_size(total))
            }
            (Action::CopyPlainText, Selected::Text(t)) => {
                copy(t.split_whitespace().collect::<Vec<_>>().join(" "))?;
                "줄바꿈 없이 복사했습니다.".into()
            }
            (Action::CountText, Selected::Text(t)) => {
                let spaceless = t.chars().filter(|c| !c.is_whitespace()).count();
                format!("{}자, 공백 제외 {}자, {}단어", t.chars().count(), spaceless, t.split_whitespace().count())
            }
            _ => return Err(wrong()),
        };
        Ok(json!({ "message": message }))
    });

    let a = app.clone();
    r.register(system(read("apps.recent")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(load::<Vec<String>>(&a, RECENT)?))
    });
    let a = app.clone();
    r.register(system(read("links.list")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(load::<Vec<Link>>(&a, LINKS)?))
    });
    let a = app.clone();
    r.register(system(write("links.add")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            label: String,
            url: String,
        }
        let Args { label, url } = parse_args(args)?;
        let label = label.trim().to_owned();
        if label.is_empty() || label.chars().count() > 60 {
            return Err(AppError::invalid("이름은 60자 이내로 입력하세요."));
        }
        let mut links: Vec<Link> = load(&a, LINKS)?;
        if links.len() >= 50 {
            return Err(AppError::invalid("바로가기는 50개까지 추가할 수 있습니다."));
        }
        links.push(Link { id: format!("link-{}", ctx.request_id), label, url: clean_url(&url)?, path: None });
        a.store().set_setting(LINKS, &json!(links).to_string())?;
        Ok(json!(links))
    });
    let a = app.clone();
    r.register(system(write("links.add_file")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            folder: bool,
        }
        let dialog = rfd::FileDialog::new().set_title("바로가기로 추가할 항목 선택");
        // Only what the user picks here; no path is ever taken from the page.
        let picked = if parse_args::<Args>(args)?.folder { dialog.pick_folder() } else { dialog.pick_file() };
        let mut links: Vec<Link> = load(&a, LINKS)?;
        let Some(path) = picked else { return Ok(json!(links)) };
        if links.len() >= 50 {
            return Err(AppError::invalid("바로가기는 50개까지 추가할 수 있습니다."));
        }
        links.retain(|l| l.path.as_ref() != Some(&path));
        let label = path.file_name().map_or_else(|| "폴더".into(), |n| n.to_string_lossy().chars().take(60).collect());
        links.push(Link { id: format!("link-{}", ctx.request_id), label, url: String::new(), path: Some(path) });
        a.store().set_setting(LINKS, &json!(links).to_string())?;
        Ok(json!(links))
    });
    let a = app.clone();
    r.register(system(write("links.remove")), move |_, args| {
        let id = parse_args::<Id>(args)?.id;
        let mut links: Vec<Link> = load(&a, LINKS)?;
        links.retain(|l| l.id != id);
        a.store().set_setting(LINKS, &json!(links).to_string())?;
        Ok(json!(links))
    });
    let a = app.clone();
    r.register(system(write("links.open")), move |_, args| {
        let id = parse_args::<Id>(args)?.id;
        let link = load::<Vec<Link>>(&a, LINKS)?
            .into_iter()
            .find(|l| l.id == id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "바로가기를 찾을 수 없습니다."))?;
        match &link.path {
            Some(p) if p.exists() => a.platform.open_path(p)?,
            Some(_) => {
                return Err(AppError::new(
                    ErrorCode::NotFound,
                    "파일이 옮겨졌거나 삭제되었습니다. 바로가기를 다시 추가하세요.",
                ))
            }
            None => a.platform.open_url(&clean_url(&link.url)?)?,
        }
        Ok(Value::Null)
    });
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: String,
}

fn human_size(bytes: u64) -> String {
    let mut v = bytes as f64;
    let mut unit = "B";
    for u in ["KB", "MB", "GB", "TB"] {
        if v < 1000.0 {
            break;
        }
        v /= 1000.0;
        unit = u;
    }
    if unit == "B" {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_web_addresses_become_links() {
        assert_eq!(clean_url("example.com/a").unwrap(), "https://example.com/a");
        assert_eq!(clean_url(" http://localhost:3000 ").unwrap(), "http://localhost:3000/");
        for bad in
            ["", "file:///etc/passwd", "javascript:alert(1)", "https://user:pw@example.com", "notahost", "ssh://a.b"]
        {
            assert!(clean_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_interface_never_sees_names_or_text() {
        let s = summary(&Selected::Files(vec!["/x/비밀 문서.pdf".into(), "/x/사진.HEIC".into()]));
        assert_eq!(s, json!({ "kind": "files", "count": 2, "kinds": ["image", "pdf"] }));
        assert_eq!(summary(&Selected::Text("비밀번호".into())), json!({ "kind": "text", "characters": 4 }));
    }

    #[test]
    fn sizes_read_like_finder() {
        assert_eq!(human_size(999), "999 B");
        assert_eq!(human_size(1_500_000), "1.5 MB");
    }
}

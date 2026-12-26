//! Adds and removes our entries in Claude Code's settings. Everything else in the file stays exactly as it was.

use ol_core::{AppError, AppResult, ErrorCode};
use serde_json::{json, Map, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Marks a hook command as ours.
pub const MARK: &str = "--agent-event";
/// Marks a status line command as ours. Only a status line is told how much of the plan is used; no hook is.
pub const LINE: &str = "--agent-limits";
const STATUS_LINE: &str = "statusLine";
/// Tool use is left out before the fact: it would start a process for every step without telling more.
const EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PostToolUse",
    "PermissionRequest",
    "Notification",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

fn ours(hook: &Value) -> bool {
    hook.get("command").and_then(Value::as_str).is_some_and(|c| c.contains(MARK))
}

/// Whose status line the settings name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusLine {
    None,
    Ours,
    Theirs,
}
pub fn status_line(settings: &Value) -> StatusLine {
    match settings.get(STATUS_LINE) {
        None => StatusLine::None,
        Some(l) if l.get("command").and_then(Value::as_str).is_some_and(|c| c.contains(LINE)) => StatusLine::Ours,
        Some(_) => StatusLine::Theirs,
    }
}

pub fn installed(settings: &Value) -> bool {
    EVENTS.iter().all(|e| {
        settings
            .pointer(&format!("/hooks/{e}"))
            .and_then(Value::as_array)
            .is_some_and(|groups| groups.iter().filter_map(|g| g.get("hooks")?.as_array()).flatten().any(ours))
    })
}

/// Takes our entries out, together with groups and events that only existed for them.
pub fn without(mut settings: Value) -> Value {
    if status_line(&settings) == StatusLine::Ours {
        settings.as_object_mut().map(|o| o.shift_remove(STATUS_LINE));
    }
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else { return settings };
    let mut touched = false;
    for groups in hooks.values_mut().filter_map(Value::as_array_mut) {
        groups.retain_mut(|g| {
            let Some(list) = g.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
            let before = list.len();
            list.retain(|h| !ours(h));
            touched |= list.len() != before;
            list.len() == before || !list.is_empty()
        });
    }
    if touched {
        hooks.retain(|_, v| v.as_array().is_none_or(|a| !a.is_empty()));
        if hooks.is_empty() {
            settings.as_object_mut().map(|o| o.shift_remove("hooks"));
        }
    }
    settings
}

/// Adds our hooks, and our status line where there is none. One of the user's own is never touched.
pub fn with(settings: Value, command: &str, line: &str) -> AppResult<Value> {
    let odd = || AppError::new(ErrorCode::Conflict, "Claude Code의 설정 파일 형식이 달라 바꾸지 않았습니다.");
    let mut settings = without(settings);
    let root = settings.as_object_mut().ok_or_else(odd)?;
    let hooks = root.entry("hooks").or_insert_with(|| Value::Object(Map::new())).as_object_mut().ok_or_else(odd)?;
    for e in EVENTS {
        let groups = hooks.entry(*e).or_insert_with(|| json!([])).as_array_mut().ok_or_else(odd)?;
        groups.push(json!({ "hooks": [{ "type": "command", "command": command, "timeout": 5 }] }));
    }
    if status_line(&settings) == StatusLine::None {
        settings[STATUS_LINE] = json!({ "type": "command", "command": line });
    }
    Ok(settings)
}

fn failed(what: &str) -> impl Fn(std::io::Error) -> AppError + '_ {
    move |_| AppError::internal(format!("Claude Code 설정 파일을 {what} 못했습니다."))
}

/// A missing file counts as empty settings.
pub fn read(file: &Path) -> AppResult<Value> {
    match std::fs::read_to_string(file) {
        Ok(text) if text.trim().is_empty() => Ok(json!({})),
        Ok(text) => serde_json::from_str(&text).map_err(|_| {
            AppError::new(ErrorCode::Conflict, "Claude Code의 설정 파일을 읽을 수 없어 바꾸지 않았습니다.")
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(failed("읽지")(e)),
    }
}

/// Replaces the file in one step and keeps the previous one beside it. Returns the backup, if there was a file.
pub fn write(file: &Path, settings: &Value) -> AppResult<Option<PathBuf>> {
    // Settings kept elsewhere through a link stay there.
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_owned());
    let save = failed("저장하지");
    let dir = file.parent().ok_or_else(|| AppError::invalid("설정 폴더가 올바르지 않습니다."))?;
    std::fs::create_dir_all(dir).map_err(&save)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    // Always a new file that only this user can read. Nobody knows its name before, so nobody can have put a link there.
    let beside = |what: &str| {
        let prefix = format!("{name}.{what}-");
        tempfile::Builder::new().prefix(&prefix).rand_bytes(16).tempfile_in(dir).map_err(&save)
    };
    let mut text =
        serde_json::to_string_pretty(settings).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))?;
    text.push('\n');
    let mut new = beside("operating-layer-new")?;
    new.write_all(text.as_bytes()).and_then(|()| new.as_file().sync_all()).map_err(&save)?;
    let old = match std::fs::File::open(&file) {
        Ok(mut old) => {
            let mut copy = beside("before-operating-layer")?;
            std::io::copy(&mut old, &mut copy).and_then(|_| copy.as_file().sync_all()).map_err(&save)?;
            Some((copy, old.metadata().map_err(&save)?.permissions()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(save(e)),
    };
    let new = new.persist(&file).map_err(|e| save(e.error))?;
    let Some((copy, rights)) = old else { return Ok(None) };
    // Whoever could read the settings before still can.
    let _ = new.set_permissions(rights);
    Ok(Some(copy.keep().map_err(|e| save(e.error))?.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const L: &str = "'/x' --agent-limits '/s'";

    fn user() -> Value {
        json!({
            "model": "opus",
            "hooks": { "Stop": [{ "matcher": "", "hooks": [{ "type": "command", "command": "say done" }] }] },
            "zebra": 1, "alpha": 2
        })
    }

    #[test]
    fn install_and_remove_leave_the_users_settings_alone() {
        let on = with(user(), "'/x' --agent-event '/s'", L).unwrap();
        assert!(installed(&on) && !installed(&user()));
        assert_eq!(on["hooks"]["Stop"].as_array().unwrap().len(), 2);
        // Installing again must not pile up entries.
        assert_eq!(with(on.clone(), "'/x' --agent-event '/s'", L).unwrap(), on);
        let off = without(on);
        assert_eq!(off, user());
        assert_eq!(serde_json::to_string(&off).unwrap(), serde_json::to_string(&user()).unwrap());
        assert_eq!(without(with(json!({}), "--agent-event", L).unwrap()), json!({}));
    }

    #[test]
    fn a_status_line_of_the_user_stays() {
        let on = with(user(), "--agent-event", L).unwrap();
        assert_eq!((status_line(&on), &on["statusLine"]["command"]), (StatusLine::Ours, &json!(L)));
        assert_eq!(status_line(&without(on)), StatusLine::None);
        let mut own = user();
        own["statusLine"] = json!({ "type": "command", "command": "~/.claude/line.sh", "padding": 2 });
        let on = with(own.clone(), "--agent-event", L).unwrap();
        assert!(installed(&on) && status_line(&on) == StatusLine::Theirs && on["statusLine"] == own["statusLine"]);
        assert_eq!(without(on), own);
        // One the user put in place of ours after connecting is the user's as well.
        let mut later = with(user(), "--agent-event", L).unwrap();
        later["statusLine"] = own["statusLine"].clone();
        assert_eq!(without(later), own);
    }

    #[test]
    fn strange_files_are_refused() {
        for odd in [json!([]), json!({ "hooks": 3 }), json!({ "hooks": { "Stop": "x" } })] {
            assert!(with(odd, "--agent-event", L).is_err());
        }
    }

    #[test]
    fn backups_survive_later_writes() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("settings.json");
        std::fs::write(&f, "{}").unwrap();
        let first = write(&f, &user()).unwrap().unwrap();
        let second = write(&f, &json!({})).unwrap().unwrap();
        assert_ne!(first, second);
        assert_eq!((read(&first).unwrap(), read(&second).unwrap(), read(&f).unwrap()), (json!({}), user(), json!({})));
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_put_there_before_leads_nowhere() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let d = tempfile::tempdir().unwrap();
        let (f, other) = (d.path().join("settings.json"), d.path().join("other"));
        std::fs::write(&f, user().to_string()).unwrap();
        std::fs::set_permissions(&f, PermissionsExt::from_mode(0o644)).unwrap();
        std::fs::write(&other, "mine").unwrap();
        // The names of earlier versions.
        for end in ["before-operating-layer", "operating-layer-new"] {
            symlink(&other, d.path().join(format!("settings.json.{end}"))).unwrap();
        }
        let backup = write(&f, &json!({ "a": 1 })).unwrap().unwrap();
        assert_eq!(std::fs::read(&other).unwrap(), b"mine");
        assert_eq!((read(&backup).unwrap(), read(&f).unwrap()), (user(), json!({ "a": 1 })));
        // The backup is for this user only; the settings themselves stay as open as they were.
        let mode = |p: &Path| std::fs::symlink_metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&backup), mode(&f)), (0o600, 0o644));
        // Settings that were not there yet begin closed.
        let fresh = d.path().join("new/settings.json");
        assert_eq!((write(&fresh, &json!({})).unwrap(), mode(&fresh)), (None, 0o600));
    }

    #[test]
    fn the_file_is_replaced_with_a_backup() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("settings.json");
        assert_eq!(read(&f).unwrap(), json!({}));
        std::fs::write(&f, user().to_string()).unwrap();
        let b = write(&f, &with(read(&f).unwrap(), "--agent-event", L).unwrap()).unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(b).unwrap(), user().to_string());
        assert!(installed(&read(&f).unwrap()));
        std::fs::write(&f, "{ broken").unwrap();
        assert!(read(&f).is_err());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
    }
}

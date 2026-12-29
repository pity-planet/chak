//! Gemini CLI session journals only. Ignore content, tool payloads and other files.
use serde::Deserialize;
use std::{collections::HashMap, path::Path};

#[derive(Deserialize)]
struct Message {
    id: String,
    timestamp: String,
    #[serde(rename = "type")]
    kind: String,
    tokens: Option<Tokens>,
}
#[derive(Deserialize)]
struct Tokens {
    total: u64,
}

fn count(messages: impl Iterator<Item = Message>, since: i64) -> Option<u64> {
    let mut totals = HashMap::new();
    for m in messages {
        if m.kind == "gemini" && !m.id.is_empty() && super::unix(&m.timestamp).is_some_and(|t| t >= since) {
            if let Some(tokens) = m.tokens {
                totals.insert(m.id, tokens.total);
            }
        }
    }
    if totals.is_empty() {
        return None;
    }
    totals.values().try_fold(0u64, |sum, n| sum.checked_add(*n))
}

fn journal(data: &str, since: i64) -> Option<u64> {
    #[derive(Deserialize)]
    struct Session {
        messages: Vec<Message>,
    }
    if let Ok(session) = serde_json::from_str::<Session>(data) {
        return count(session.messages.into_iter(), since);
    }
    count(data.lines().filter_map(|line| serde_json::from_str(line).ok()), since)
}

fn entries(dir: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    std::fs::read_dir(dir).into_iter().flatten().flatten()
}

pub fn total(home: &Path, since: i64) -> Option<u64> {
    let root = home.join(".gemini/tmp");
    if !root.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let mut sum = None;
    for project in entries(&root).filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
        let chats = project.path().join("chats");
        if !chats.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            continue;
        }
        for file in entries(&chats) {
            let path = file.path();
            if !file.file_type().is_ok_and(|t| t.is_file())
                || !file.file_name().to_string_lossy().starts_with("session-")
                || !matches!(path.extension().and_then(|s| s.to_str()), Some("jsonl" | "json"))
            {
                continue;
            }
            let Ok(meta) = file.metadata() else { continue };
            if meta.len() > 32 * 1024 * 1024
                || meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .is_some_and(|d| (d.as_secs() as i64) < since)
            {
                continue;
            }
            let Ok(data) = std::fs::read_to_string(&path) else { continue };
            if let Some(n) = journal(&data, since) {
                sum = Some(sum.unwrap_or(0u64).checked_add(n)?);
            }
        }
    }
    sum
}

#[test]
fn journal_updates_replace_previous_usage() {
    let line = r#"{"id":"m","timestamp":"2026-01-01T00:00:00Z","type":"gemini","tokens":{"total":31}}"#;
    assert_eq!(journal(&format!(r#"{{"messages":[{line},{line}]}}"#), 0), Some(31));
    assert_eq!(journal(line, 0), Some(31));
    let other = line.replace("gemini", "user");
    let records = || [line, line, &other, "{"].into_iter().filter_map(|l| serde_json::from_str(l).ok());
    assert_eq!(count(records(), 0), Some(31));
    assert_eq!(count(records(), 1800000000), None);
}

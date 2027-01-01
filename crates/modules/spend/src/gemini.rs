//! Gemini CLI and Antigravity CLI session journals. Ignore content, tool payloads and other files.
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

/// Usage metadata only. The transcript can also contain prompts, tool calls and code.
#[derive(Deserialize)]
struct Step {
    #[serde(rename = "type")]
    kind: String,
    model: String,
    created_at: String,
    step_index: u64,
    input_tokens: u64,
    output_tokens: u64,
    #[serde(default)]
    cache_read_tokens: u64,
}

fn transcript(input: impl std::io::BufRead, since: i64) -> Option<u64> {
    let mut seen = std::collections::HashSet::new();
    let mut total = None;
    for line in input.lines().map_while(Result::ok) {
        let Ok(s) = serde_json::from_str::<Step>(&line) else { continue };
        if s.kind != "PLANNER_RESPONSE"
            || !s.model.starts_with("gemini-")
            || super::unix(&s.created_at).is_none_or(|t| t < since)
            || !seen.insert(s.step_index)
        {
            continue;
        }
        let count = s.input_tokens.checked_add(s.cache_read_tokens)?.checked_add(s.output_tokens)?;
        total = Some(total.unwrap_or(0_u64).checked_add(count)?);
    }
    total
}

pub fn antigravity(home: &Path, since: i64) -> Option<u64> {
    use std::io::{BufReader, Read};
    let mut root = home.to_owned();
    for part in [".gemini", "antigravity-cli", "brain"] {
        root.push(part);
        if !root.symlink_metadata().ok()?.is_dir() {
            return None;
        }
    }
    let mut sum = None;
    for dir in entries(&root).filter(|d| d.file_type().is_ok_and(|t| t.is_dir())) {
        let system = dir.path().join(".system_generated");
        let logs = system.join("logs");
        if ![&system, &logs].iter().all(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir())) {
            continue;
        }
        let path = logs.join("transcript.jsonl");
        let Ok(meta) = path.symlink_metadata() else { continue };
        if !meta.is_file()
            || meta.len() > 32 * 1024 * 1024
            || meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .is_some_and(|d| (d.as_secs() as i64) < since)
        {
            continue;
        }
        let Ok(file) = std::fs::File::open(path) else { continue };
        if let Some(n) = transcript(BufReader::new(file.take(meta.len())), since) {
            sum = Some(sum.unwrap_or(0_u64).checked_add(n)?);
        }
    }
    sum
}

#[test]
fn counted_once_per_gemini_response() {
    let row = r#"{"type":"PLANNER_RESPONSE","step_index":2,"model":"gemini-fast","created_at":"2026-12-01T00:00:00Z","input_tokens":10,"cache_read_tokens":30,"output_tokens":7}"#;
    let data = [
        row.to_owned(),
        row.to_owned(),
        row.replace("gemini-fast", "other"),
        row.replace("PLANNER_RESPONSE", "USER_INPUT"),
    ]
    .join("\n");
    assert_eq!(transcript(data.as_bytes(), 0), Some(47));
    assert_eq!(transcript(data.as_bytes(), i64::MAX), None);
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

/// agy usage reports remaining quota, never infer a percentage from session totals.
pub fn quota(data: &[u8]) -> [Option<f64>; 2] {
    let mut used = [None; 2];
    let Ok(report) = std::str::from_utf8(data) else { return used };
    for row in report.lines() {
        let mut fields = row.split('\t').map(str::trim);
        if fields.next() != Some("Gemini Models") {
            continue;
        }
        let Some(window) = fields.next().and_then(|s| s.strip_suffix(" Limit Remaining")) else { continue };
        let index = match window.to_ascii_lowercase().as_str() {
            "weekly" => 1,
            "5h" | "5 hour" | "5-hour" | "5 hours" | "5-hour rolling" => 0,
            _ => continue,
        };
        let Some(percent) = fields.next().and_then(|p| p.strip_suffix('%')) else { continue };
        if let Some(left) = percent.parse::<f64>().ok().filter(|p| (0.0..=100.0).contains(p)) {
            used[index] = Some(100.0 - left);
        }
    }
    used
}

#[test]
fn gemini_remaining_by_window() {
    let report = b"Gemini Models\tWeekly Limit Remaining\t77%\t2027-01-06T04:54:56Z\r\nOther\tWeekly Limit Remaining\t0%\nGemini Models\t5-Hour Limit Remaining\t99.5%\t-";
    assert_eq!(quota(b"Gemini Models\tWeekly Limit Remaining\t77%\t2027-01-06T04:54:56Z"), [None, Some(23.)]);
    assert_eq!(quota(report), [Some(0.5), Some(23.)]);
    for value in ["101%", "NaN%", "-1%", "77", ""] {
        assert_eq!(quota(format!("Gemini Models\tWeekly Limit Remaining\t{value}").as_bytes()), [None, None]);
    }
    assert_eq!(quota(b"Login required"), [None, None]);
}

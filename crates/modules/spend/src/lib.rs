//! What the coding assistants on this computer have used. Claude Code and Codex write down every answer they got; of
//! those records only the model, the time and the token counts are taken. No text is kept, nothing is sent anywhere,
//! and a part of a file that was read once is not read again.

pub mod gemini;
pub mod limits;

pub use limits::Limits;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Dollars for a million tokens, as published by Anthropic (platform.claude.com, read on 2026-12-25).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub input: f64,
    /// A million tokens read back from the cache.
    pub read: f64,
    pub output: f64,
}
/// Keeping something in the cache costs this much more than plain input: for five minutes, and for an hour.
const WRITE: (f64, f64) = (1.25, 2.0);

const PRICES: &[(&str, Price)] = &[
    ("claude-fable-5-2", Price { input: 8.0, read: 0.20, output: 40.0 }),
    ("claude-mythos-5-2", Price { input: 8.0, read: 0.20, output: 40.0 }),
    ("claude-fable-5-1", Price { input: 10.0, read: 0.25, output: 50.0 }),
    ("claude-mythos-5-1", Price { input: 10.0, read: 0.25, output: 50.0 }),
    ("claude-fable-5", Price { input: 10.0, read: 1.0, output: 50.0 }),
    ("claude-mythos-5", Price { input: 10.0, read: 1.0, output: 50.0 }),
    ("claude-opus-5-6", Price { input: 4.0, read: 0.20, output: 20.0 }),
    ("claude-opus-5-5", Price { input: 4.0, read: 0.20, output: 20.0 }),
    ("claude-opus-5", Price { input: 5.0, read: 0.50, output: 25.0 }),
    ("claude-opus-4-8", Price { input: 5.0, read: 0.50, output: 25.0 }),
    ("claude-opus-4-7", Price { input: 5.0, read: 0.50, output: 25.0 }),
    ("claude-opus-4-6", Price { input: 5.0, read: 0.50, output: 25.0 }),
    ("claude-opus-4-5", Price { input: 5.0, read: 0.50, output: 25.0 }),
    ("claude-sonnet-5-6", Price { input: 2.0, read: 0.10, output: 10.0 }),
    ("claude-sonnet-5-5", Price { input: 2.0, read: 0.10, output: 10.0 }),
    ("claude-sonnet-5", Price { input: 2.0, read: 0.20, output: 10.0 }),
    ("claude-sonnet-4", Price { input: 3.0, read: 0.30, output: 15.0 }),
    ("claude-haiku-5-5", Price { input: 0.10, read: 0.01, output: 0.50 }),
    ("claude-haiku-4-5", Price { input: 1.0, read: 0.10, output: 5.0 }),
];
/// Haiku 5.5 costs five times as much once a prompt is longer than this.
const LONG: u64 = 100_000;

/// The longest name that fits, so that 5.6 is never taken for 5. Unknown models have no price rather than a guess.
pub fn price(model: &str, prompt: u64) -> Option<Price> {
    let whole = |rest: &str| rest.is_empty() || rest.starts_with(['-', '@', '[']);
    let (name, p) = PRICES
        .iter()
        .filter(|(n, _)| model.strip_prefix(n).is_some_and(|rest| whole(rest) || *n == "claude-sonnet-4"))
        .max_by_key(|(n, _)| n.len())?;
    let k = if *name == "claude-haiku-5-5" && prompt > LONG { 5.0 } else { 1.0 };
    Some(Price { input: p.input * k, read: p.read * k, output: p.output * k })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Tokens {
    pub input: u64,
    pub read: u64,
    /// Kept for five minutes, and for an hour.
    pub written: (u64, u64),
    pub output: u64,
}
impl Tokens {
    pub fn all(&self) -> u64 {
        self.input + self.read + self.written.0 + self.written.1 + self.output
    }
    fn prompt(&self) -> u64 {
        self.all() - self.output
    }
    pub fn cost(&self, model: &str) -> Option<f64> {
        let p = price(model, self.prompt())?;
        let m = |n: u64, price: f64| n as f64 * price / 1e6;
        Some(
            m(self.input, p.input)
                + m(self.read, p.read)
                + m(self.written.0, p.input * WRITE.0)
                + m(self.written.1, p.input * WRITE.1)
                + m(self.output, p.output),
        )
    }
}

/// One answer of a model.
#[derive(Debug, Clone, PartialEq)]
pub struct Use {
    pub at: i64,
    pub model: String,
    pub tokens: Tokens,
    fast: bool,
}

impl Use {
    fn cost(&self) -> Option<f64> {
        let cost = self.tokens.cost(&self.model)?;
        if !self.fast {
            return Some(cost);
        }
        let model = self.model.split(['[', '@']).next()?;
        match model {
            "claude-fable-5-2" | "claude-opus-5-6" | "claude-opus-5-5" | "claude-opus-5" => Some(cost * 2.0),
            _ => None,
        }
    }
}

/// Seconds since 1970 of a time like 2026-12-24T21:03:34.051Z.
pub fn unix(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (y, era_m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * era_m + 2) / 5 + d - 1;
    Some((era * 146_097 + doe - 719_468) * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
}

#[derive(Deserialize)]
struct ClaudeLine {
    #[serde(rename = "type")]
    kind: String,
    timestamp: String,
    #[serde(rename = "requestId", default)]
    request: Option<String>,
    message: ClaudeMessage,
}
#[derive(Deserialize)]
struct ClaudeMessage {
    #[serde(default)]
    id: Option<String>,
    model: String,
    usage: ClaudeUsage,
}
#[derive(Deserialize)]
struct ClaudeUsage {
    speed: Option<String>,
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_creation: Option<ClaudeWritten>,
    #[serde(default)]
    output_tokens: u64,
}
#[derive(Deserialize)]
struct ClaudeWritten {
    #[serde(default)]
    ephemeral_1h_input_tokens: u64,
}

/// An answer from a record of Claude Code, with the name it goes by. The same answer is written once for each of its
/// parts, so the name is needed to count it once.
fn claude_line(line: &str) -> Option<(String, Use)> {
    if !line.contains("\"usage\"") {
        return None;
    }
    let l: ClaudeLine = serde_json::from_str(line).ok()?;
    if l.kind != "assistant" || l.message.model.starts_with('<') {
        return None;
    }
    let u = l.message.usage;
    let hour = u.cache_creation.map_or(0, |c| c.ephemeral_1h_input_tokens).min(u.cache_creation_input_tokens);
    let tokens = Tokens {
        input: u.input_tokens,
        read: u.cache_read_input_tokens,
        written: (u.cache_creation_input_tokens - hour, hour),
        output: u.output_tokens,
    };
    let name = format!("{}/{}", l.message.id.unwrap_or_default(), l.request.unwrap_or_default());
    Some((
        name,
        Use { at: unix(&l.timestamp)?, model: l.message.model, tokens, fast: u.speed.as_deref() == Some("fast") },
    ))
}

#[derive(Deserialize)]
struct CodexLine {
    timestamp: String,
    #[serde(rename = "type")]
    kind: String,
    payload: CodexPayload,
}
#[derive(Deserialize)]
struct CodexPayload {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    info: Option<CodexInfo>,
    #[serde(default)]
    rate_limits: Option<limits::Codex>,
}
#[derive(Deserialize)]
struct Total {
    total_tokens: u64,
}
#[derive(Deserialize)]
struct CodexInfo {
    total_token_usage: Option<Total>,
    #[serde(default)]
    last_token_usage: Option<CodexUsage>,
}
#[derive(Deserialize)]
struct CodexUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cached_input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
}
/// A line of Codex. The model is only named now and then, so it is remembered from line to line.
fn codex_line(line: &str, place: &mut Place) -> (Option<Use>, Option<(i64, Limits)>) {
    if !line.contains("\"token_count\"") && !line.contains("\"turn_context\"") {
        return (None, None);
    }
    let Ok(l) = serde_json::from_str::<CodexLine>(line) else { return (None, None) };
    if l.kind == "turn_context" {
        place.model = l.payload.model.or(place.model.take());
        return (None, None);
    }
    let Some(at) = unix(&l.timestamp).filter(|_| l.payload.kind.as_deref() == Some("token_count")) else {
        return (None, None);
    };
    let limits = l.payload.rate_limits.and_then(|r| Some((at, r.limits(at)?)));
    let used = l
        .payload
        .info
        .and_then(|i| {
            let total = i.total_token_usage?.total_tokens;
            if place.total.replace(total) == Some(total) || total == 0 {
                return None;
            }
            i.last_token_usage
        })
        .map(|u| Use {
            at,
            fast: false,
            model: place.model.clone().unwrap_or_else(|| "codex".into()),
            tokens: Tokens {
                input: u.input_tokens.saturating_sub(u.cached_input_tokens),
                read: u.cached_input_tokens,
                written: (0, 0),
                output: u.output_tokens,
            },
        });
    (used.filter(|u| u.tokens.all() > 0), limits)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Claude,
    Codex,
}

#[derive(Debug, Default)]
struct Place {
    /// Read up to here.
    at: u64,
    total: Option<u64>,
    codex: Vec<Use>,
    model: Option<String>,
}

/// Everything counted so far, by day and model.
#[derive(Default)]
pub struct Book {
    files: HashMap<PathBuf, Place>,
    claude: HashMap<String, Use>,
    /// The newest event of Codex that told any limit.
    codex: Option<(i64, Limits)>,
    /// The last time Claude was refused for each limit.
    refused: Limits,
}

/// Days that can be looked at.
pub const DAYS: i64 = 30;

impl Book {
    /// Reads what is new in the records below these folders. Older ones than can be shown are left alone.
    pub fn refresh(&mut self, roots: &[(Source, PathBuf)], now: i64, stop: &dyn Fn() -> bool) {
        let oldest = now - (DAYS + 1) * 86_400;
        for (source, root) in roots {
            let mut found = Vec::new();
            records(root, 0, oldest, &mut found);
            for path in found {
                if stop() {
                    return;
                }
                self.read(*source, &path);
            }
        }
        self.claude.retain(|_, u| u.at >= oldest);
        for p in self.files.values_mut() {
            p.codex.retain(|u| u.at >= oldest);
        }
    }

    fn read(&mut self, source: Source, path: &Path) -> Option<()> {
        let mut file = std::fs::File::open(path).ok()?;
        let length = file.metadata().ok()?.len();
        let place = self.files.entry(path.to_owned()).or_default();
        if length < place.at {
            // Written anew: what it told before may be told again, and is counted once by its name.
            *place = Place::default();
        }
        if length == place.at {
            return None;
        }
        file.seek(SeekFrom::Start(place.at)).ok()?;
        let mut lines = BufReader::with_capacity(1 << 18, file);
        let mut line = Vec::new();
        loop {
            line.clear();
            let n = lines.read_until(b'\n', &mut line).ok()?;
            // The last line may still be being written.
            if n == 0 || line.last() != Some(&b'\n') {
                return Some(());
            }
            place.at += n as u64;
            let Ok(text) = std::str::from_utf8(&line) else { continue };
            match source {
                Source::Claude => {
                    if let Some(l) = limits::refused(text) {
                        self.refused = self.refused.newest(l);
                    } else if let Some((name, u)) = claude_line(text) {
                        let old = self.claude.entry(name).or_insert_with(|| u.clone());
                        if u.tokens.all() > old.tokens.all() {
                            *old = u;
                        }
                    }
                }
                Source::Codex => {
                    let (used, limits) = codex_line(text, place);
                    place.codex.extend(used);
                    if limits.is_some_and(|l| self.codex.is_none_or(|old| l.0 >= old.0)) {
                        self.codex = limits;
                    }
                }
            }
        }
    }

    pub fn codex_limits(&self) -> Limits {
        self.codex.map_or_else(Limits::default, |(_, l)| l)
    }
    /// Which limits of Claude are used up, as far as its records tell.
    pub fn claude_refused(&self) -> Limits {
        limits::still_refused(self.refused, self.claude_used_at())
    }
    /// When Claude answered last.
    pub fn claude_used_at(&self) -> Option<i64> {
        self.claude.values().map(|u| u.at).max()
    }

    /// The models used in the last `days` days, today included, the dearest first.
    pub fn report(&self, days: i64, now: i64, offset_minutes: i32) -> Vec<Row> {
        let local = |at: i64| (at + i64::from(offset_minutes) * 60).div_euclid(86_400);
        let first = local(now) - days + 1;
        let mut sums: BTreeMap<&str, (u64, Option<f64>)> = BTreeMap::new();
        for u in self.claude.values().chain(self.files.values().flat_map(|p| &p.codex)).filter(|u| local(u.at) >= first)
        {
            let s = sums.entry(&u.model).or_insert((0, Some(0.0)));
            s.0 += u.tokens.all();
            // Priced answer by answer, because a long prompt may have a price of its own.
            s.1 = s.1.zip(u.cost()).map(|(a, b)| a + b);
        }
        let mut rows: Vec<Row> = sums
            .into_iter()
            .map(|(model, (tokens, cost))| Row { model: model.to_owned(), name: name_of(model), tokens, cost })
            .collect();
        rows.sort_by(|a, b| b.cost.unwrap_or(0.0).total_cmp(&a.cost.unwrap_or(0.0)).then(b.tokens.cmp(&a.tokens)));
        rows
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub model: String,
    pub name: String,
    pub tokens: u64,
    /// `None` for a model without a published price we know.
    pub cost: Option<f64>,
}

fn records(dir: &Path, depth: u32, oldest: i64, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        let path = e.path();
        if kind.is_dir() && depth < 6 {
            records(&path, depth + 1, oldest, out);
        } else if kind.is_file() && path.extension().is_some_and(|x| x == "jsonl") {
            let changed = e.metadata().ok().and_then(|m| m.modified().ok());
            let changed = changed.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            if changed.is_none_or(|t| t.as_secs() as i64 >= oldest) {
                out.push(path);
            }
        }
    }
}

/// "claude-opus-5-6" is Claude Opus 5.6 to people, "gpt-6.3-astra" is GPT-6.3 Astra.
pub fn name_of(model: &str) -> String {
    let capital = |w: &str| {
        let mut c = w.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
    };
    let parts: Vec<&str> = model.split(['-', '[', '@']).filter(|p| !p.is_empty()).collect();
    if parts.first() == Some(&"claude") {
        let number = |p: &&&str| p.len() <= 2 && p.chars().all(|c| c.is_ascii_digit());
        let words = parts.iter().filter(|p| !p.starts_with(|c: char| c.is_ascii_digit())).map(|p| capital(p));
        let version: Vec<&str> = parts.iter().filter(number).copied().collect();
        return format!("{} {}", words.collect::<Vec<_>>().join(" "), version.join(".")).trim().to_owned();
    }
    match parts.as_slice() {
        ["gpt", version, rest @ ..] => {
            let rest: String = rest.iter().map(|r| format!(" {}", capital(r))).collect();
            format!("GPT-{version}{rest}")
        }
        _ => parts.iter().map(|p| capital(p)).collect::<Vec<_>>().join(" "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn claude(id: &str, output: u64, at: &str) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{at}","requestId":"r{id}","message":{{"id":"m{id}","model":"claude-opus-5-6","content":[{{"type":"text","text":"비밀"}}],"usage":{{"input_tokens":1000000,"cache_read_input_tokens":1000000,"cache_creation_input_tokens":2000000,"cache_creation":{{"ephemeral_1h_input_tokens":1000000,"ephemeral_5m_input_tokens":1000000}},"output_tokens":{output}}}}}}}"#
        )
    }

    #[test]
    fn prices_follow_the_exact_model() {
        assert_eq!(price("claude-opus-5-6", 1).unwrap().read, 0.20);
        assert_eq!(price("claude-opus-5", 1).unwrap().input, 5.0);
        assert_eq!(price("claude-opus-5-6[1m]", 1).unwrap().input, 4.0);
        assert_eq!(price("claude-haiku-4-5-20251001", 1).unwrap().input, 1.0);
        assert_eq!(price("claude-haiku-5-5", 100_001).unwrap().output, 2.5);
        assert_eq!(price("claude-sonnet-4-6", 1).unwrap().output, 15.0);
        // Never a guess.
        assert!(price("gpt-6.3-astra", 1).is_none() && price("claude-opus-9", 1).is_none());
        assert!(price("claude-opus-5x", 1).is_none());
    }
    #[test]
    fn cost_is_the_sum_of_its_parts() {
        let (_, u) = claude_line(&claude("1", 1_000_000, "2026-12-25T01:00:00.000Z")).unwrap();
        // 4 in, 0.20 from the cache, 5 and 8 into it, 20 out.
        assert!((u.tokens.cost("claude-opus-5-6").unwrap() - 37.2).abs() < 1e-9);
        assert_eq!(u.at, 1_798_160_400);
    }
    #[test]
    fn an_answer_counts_once_and_new_lines_are_added() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let mut f = std::fs::File::create(&path).unwrap();
        let now = 1_798_160_400;
        writeln!(f, "{}", claude("1", 5, "2026-12-25T01:00:00.000Z")).unwrap();
        writeln!(f, "{}", claude("1", 9, "2026-12-25T01:00:01.000Z")).unwrap();
        writeln!(f, r#"{{"type":"user","message":{{"content":"\"usage\""}}}}"#).unwrap();
        // Half a line: still being written.
        let next = claude("2", 1, "2026-12-25T01:00:02.000Z");
        write!(f, "{}", &next[..60]).unwrap();
        let mut b = Book::default();
        let roots = [(Source::Claude, dir.path().to_owned())];
        b.refresh(&roots, now, &|| false);
        assert_eq!(b.report(1, now, 540)[0].tokens, 4_000_009);
        writeln!(f, "{}", &next[60..]).unwrap();
        b.refresh(&roots, now, &|| false);
        assert_eq!(b.report(1, now, 540)[0].tokens, 8_000_010);
        // Nothing new, nothing changes.
        b.refresh(&roots, now, &|| false);
        assert_eq!(b.report(1, now, 540)[0].tokens, 8_000_010);
        // Tomorrow it is no longer today, but still this week.
        assert!(b.report(1, now + 86_400, 540).is_empty());
        assert_eq!(b.report(7, now + 86_400, 540).len(), 1);
    }
    #[test]
    fn codex_tells_its_model_apart_and_what_is_left() {
        let mut model = Place::default();
        let turn =
            r#"{"timestamp":"2026-12-25T01:00:00.000Z","type":"turn_context","payload":{"model":"gpt-6.3-astra"}}"#;
        assert_eq!(codex_line(turn, &mut model), (None, None));
        let count = r#"{"timestamp":"2026-12-25T01:00:00.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":105},"last_token_usage":{"input_tokens":100,"cached_input_tokens":80,"output_tokens":5}},"rate_limits":{"limit_id":"codex","primary":{"used_percent":21.0,"window_minutes":300,"resets_at":1798170000},"secondary":null}}}"#;
        let (u, l) = codex_line(count, &mut model);
        let u = u.unwrap();
        assert_eq!((u.model.as_str(), u.tokens.input, u.tokens.read, u.tokens.all()), ("gpt-6.3-astra", 20, 80, 105));
        let l = l.unwrap().1;
        assert_eq!((l.five.unwrap().used, l.week), (21.0, None));
    }
    #[test]
    fn repeated_totals_only_refresh_limits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("count.jsonl");
        let log = include_str!("count.jsonl");
        let mut b = Book::default();
        std::fs::write(&path, log).unwrap();
        let roots = [(Source::Codex, dir.path().to_owned())];
        b.refresh(&roots, 1798160400, &|| false);
        let used = |b: &Book, now| b.codex_limits().standing(now, None).map(|s| s.map(|s| s.used));
        assert_eq!(used(&b, 1798160400), [Some(21.0), Some(97.0)]);
        assert_eq!(used(&b, 1798160500), [Some(21.0), Some(0.0)]);
        assert_eq!(b.report(1, 1798160400, 0)[0].tokens, 20);
        std::fs::write(&path, log.split_inclusive('\n').next().unwrap()).unwrap();
        b.read(Source::Codex, &path);
        assert_eq!(b.report(1, 1798160400, 0)[0].tokens, 10);
    }

    #[test]
    fn fast_prices_only_when_known() {
        let line =
            claude("1", 1_000_000, "2026-12-25T01:00:00Z").replace(r#""usage":{"#, r#""usage":{"speed":"fast","#);
        let (_, mut u) = claude_line(&line).unwrap();
        assert_eq!(u.cost(), Some(74.4));
        u.model = "claude-sonnet-5".into();
        assert_eq!(u.cost(), None);
    }

    #[test]
    fn names_for_people() {
        assert_eq!(name_of("claude-opus-5-6"), "Claude Opus 5.6");
        assert_eq!(name_of("claude-haiku-4-5-20251001"), "Claude Haiku 4.5");
        assert_eq!(name_of("claude-opus-5-6[1m]"), "Claude Opus 5.6");
        assert_eq!(name_of("gpt-6.3-astra"), "GPT-6.3 Astra");
        assert_eq!(name_of("codex"), "Codex");
    }
}

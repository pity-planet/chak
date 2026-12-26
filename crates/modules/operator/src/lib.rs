//! Repeated work as a small graph of steps: what may be in it, in which order it runs, and when it is worth offering.
//! Nothing runs here; the host carries steps out through the same commands the user has.

use ol_core::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

pub mod words;

pub const SCHEMA: u32 = 1;
const MOST_NODES: usize = 40;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Trigger {
    /// Only when the user starts it.
    Manual,
    Hotkey {
        keys: String,
    },
    /// Every chosen weekday, Monday first, at a local time.
    Daily {
        hour: u8,
        minute: u8,
        weekdays: [bool; 7],
    },
    /// Something new has settled in a folder.
    Folder {
        folder: PathBuf,
    },
    TimerDone,
    AgentWaiting,
    /// An app comes to the front.
    App {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Work {
    /// One of `ACTIONS`.
    Do {
        action: String,
        args: BTreeMap<String, Value>,
    },
    /// The steps after this one run only between two local times; may span midnight.
    IfTime {
        from: u16,
        to: u16,
    },
    IfWeekday {
        weekdays: [bool; 7],
    },
    IfApp {
        id: String,
        running: bool,
    },
    Wait {
        seconds: u32,
    },
    /// A program the user has approved, by its identifier in the list of approvals.
    Script {
        id: String,
    },
    /// Has the chosen AI read one document, masked, and keeps its answer as a note. The answer starts nothing.
    Ai {
        instruction: String,
        file: PathBuf,
        /// The user agreed that the masked text may leave this computer.
        outside: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub work: Work,
    /// Steps that must have succeeded before. Empty means right at the start.
    #[serde(default)]
    pub after: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub on: bool,
    pub trigger: Trigger,
    pub nodes: Vec<Node>,
}

/// What a step may touch, told to the user before anything runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// Windows, sound, timers: seen at once and easily changed back.
    Screen,
    /// Writes something down inside this app.
    Notes,
    /// Moves or copies the user's files by an existing rule, with undo.
    Files,
    /// Hands an address to the browser.
    Outside,
    /// Runs a program of the user's.
    Program,
    /// Lets an AI read a document.
    Ai,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    App,
    Text,
    /// 0 to 100.
    Percent,
    Minutes,
    Place,
    Direction,
    Player,
    Shortcut,
    Project,
    Rule,
    Link,
    Endpoint,
}

/// What can be picked for an input that has a list: how it is stored and what the user reads. The first one is the
/// usual one. Empty for whatever is written or looked up.
pub fn choices(kind: Input) -> &'static [(&'static str, &'static str)] {
    match kind {
        Input::Place => &[
            ("left_half", "왼쪽 절반"),
            ("right_half", "오른쪽 절반"),
            ("maximize", "화면 가득 채우기"),
            ("center", "가운데"),
            ("top_half", "위쪽 절반"),
            ("bottom_half", "아래쪽 절반"),
        ],
        Input::Direction => &[("next", "다음"), ("previous", "이전")],
        Input::Player => &[("play_pause", "재생/일시 정지"), ("next", "다음 곡"), ("previous", "이전 곡")],
        Input::Shortcut => {
            &[("previous", "이전 데스크톱"), ("next", "다음 데스크톱"), ("play_pause", "재생/일시 정지")]
        }
        Input::App
        | Input::Text
        | Input::Percent
        | Input::Minutes
        | Input::Project
        | Input::Rule
        | Input::Link
        | Input::Endpoint => &[],
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ActionDef {
    pub id: &'static str,
    pub label: &'static str,
    pub reach: Reach,
    /// Name, label and kind of each input. All are required.
    pub inputs: &'static [(&'static str, &'static str, Input)],
}

/// Everything a workflow can do. A command that is not here cannot be reached from one. Whatever is added needs words in
/// `words.rs` as well.
pub const ACTIONS: &[ActionDef] = &[
    ActionDef { id: "window.restore", label: "창을 원래 위치로", reach: Reach::Screen, inputs: &[] },
    ActionDef {
        id: "os.shortcut",
        label: "단축키 누르기",
        reach: Reach::Screen,
        inputs: &[("key", "동작", Input::Shortcut)],
    },
    ActionDef { id: "app.open", label: "앱 열기", reach: Reach::Screen, inputs: &[("app", "앱", Input::App)] },
    ActionDef {
        id: "app.float",
        label: "Slide Over로 열기",
        reach: Reach::Screen,
        inputs: &[("app", "앱", Input::App)],
    },
    ActionDef {
        id: "window.place",
        label: "창 옮기기",
        reach: Reach::Screen,
        inputs: &[("place", "위치", Input::Place)],
    },
    ActionDef {
        id: "desktop.step",
        label: "데스크톱 전환",
        reach: Reach::Screen,
        inputs: &[("direction", "방향", Input::Direction)],
    },
    ActionDef {
        id: "volume.set",
        label: "음량 조절",
        reach: Reach::Screen,
        inputs: &[("percent", "음량", Input::Percent)],
    },
    ActionDef {
        id: "timer.start",
        label: "타이머 시작",
        reach: Reach::Screen,
        inputs: &[("minutes", "분", Input::Minutes)],
    },
    ActionDef {
        id: "media.control",
        label: "음악 재생 조절",
        reach: Reach::Screen,
        inputs: &[("player", "동작", Input::Player)],
    },
    ActionDef {
        id: "note.add", label: "메모 추가", reach: Reach::Notes, inputs: &[("text", "내용", Input::Text)]
    },
    ActionDef {
        id: "check.add", label: "할 일 추가", reach: Reach::Notes, inputs: &[("text", "할 일", Input::Text)]
    },
    ActionDef {
        id: "project.open",
        label: "프로젝트 열기",
        reach: Reach::Screen,
        inputs: &[("project", "프로젝트", Input::Project)],
    },
    ActionDef {
        id: "files.tidy",
        label: "폴더 자동 정리",
        reach: Reach::Files,
        inputs: &[("rule", "규칙", Input::Rule)],
    },
    ActionDef {
        id: "http.get",
        label: "이 컴퓨터의 주소에 요청 보내기",
        reach: Reach::Outside,
        inputs: &[("url", "주소 (http://127.0.0.1:…)", Input::Endpoint)],
    },
    ActionDef {
        id: "link.open",
        label: "링크 열기",
        reach: Reach::Outside,
        inputs: &[("link", "주소 (https://…)", Input::Link)],
    },
];

pub fn action(id: &str) -> Option<&'static ActionDef> {
    ACTIONS.iter().find(|a| a.id == id)
}

pub fn endpoint(url: &str) -> Option<(u16, &str)> {
    let (port, path) = url.strip_prefix("http://127.0.0.1:")?.split_once('/')?;
    let port = port.parse::<u16>().ok()?;
    if port < 1024
        || path.len() > 1000
        || path.starts_with('/')
        || !path.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~/".contains(&b))
    {
        return None;
    }
    Some((port, path))
}
fn input_ok(kind: Input, v: &Value) -> bool {
    let text = |most: usize| v.as_str().is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= most);
    let within = |a: f64, b: f64| v.as_f64().is_some_and(|n| (a..=b).contains(&n));
    match kind {
        Input::App => v.as_str().is_some_and(|s| {
            !s.is_empty() && s.len() <= 255 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        }),
        Input::Text => text(2000),
        Input::Percent => within(0.0, 100.0),
        Input::Minutes => within(1.0, 1440.0),
        Input::Place | Input::Direction | Input::Shortcut | Input::Player => {
            v.as_str().is_some_and(|s| choices(kind).iter().any(|(id, _)| *id == s))
        }
        Input::Project | Input::Rule => text(200),
        Input::Endpoint => v.as_str().and_then(endpoint).is_some(),
        Input::Link => v.as_str().is_some_and(|s| {
            (s.starts_with("https://") || s.starts_with("http://"))
                && s.len() <= 2000
                && !s.contains(char::is_whitespace)
        }),
    }
}

fn check_work(w: &Work) -> AppResult<()> {
    let bad = |m: &str| Err(AppError::invalid(m));
    match w {
        Work::Do { action: id, args } => {
            let Some(def) = action(id) else { return bad("추가할 수 없는 작업입니다.") };
            let known = args.keys().all(|k| def.inputs.iter().any(|(n, ..)| n == k));
            let filled = def.inputs.iter().all(|(n, _, kind)| args.get(*n).is_some_and(|v| input_ok(*kind, v)));
            if known && filled {
                Ok(())
            } else {
                bad(&format!("“{}” 단계의 내용을 확인하세요.", def.label))
            }
        }
        Work::IfTime { from, to } if *from >= 1440 || *to >= 1440 || from == to => {
            bad("시작 시간과 끝 시간을 확인하세요.")
        }
        Work::IfWeekday { weekdays } if !weekdays.contains(&true) => bad("요일을 하나 이상 선택하세요."),
        Work::IfApp { id, .. } if id.is_empty() => bad("앱을 선택하세요."),
        Work::Wait { seconds } if !(1..=600).contains(seconds) => bad("기다리는 시간은 1초에서 10분 사이로 정하세요."),
        Work::Script { id } if id.is_empty() => bad("프로그램을 선택하세요."),
        Work::Ai { instruction, file, .. }
            if instruction.trim().is_empty() || instruction.chars().count() > 500 || !file.is_absolute() =>
        {
            bad("AI에게 시킬 일을 입력하고 읽을 문서를 선택하세요.")
        }
        _ => Ok(()),
    }
}

/// Checks everything and returns the order in which the steps run.
pub fn check(w: &Workflow) -> AppResult<Vec<usize>> {
    if w.schema != SCHEMA {
        return Err(AppError::invalid("다른 버전의 앱에서 만든 자동 실행이라 사용할 수 없습니다."));
    }
    if w.name.trim().is_empty() || w.name.chars().count() > 80 {
        return Err(AppError::invalid("이름을 80자 이내로 입력하세요."));
    }
    if w.nodes.is_empty() || w.nodes.len() > MOST_NODES {
        return Err(AppError::invalid("작업을 1개 이상 40개 이하로 추가하세요."));
    }
    match &w.trigger {
        Trigger::Daily { hour, minute, weekdays } if *hour > 23 || *minute > 59 || !weekdays.contains(&true) => {
            return Err(AppError::invalid("시간과 요일을 선택하세요."));
        }
        Trigger::Hotkey { keys } if keys.trim().is_empty() => return Err(AppError::invalid("단축키를 입력하세요.")),
        Trigger::Folder { folder } if !folder.is_absolute() => return Err(AppError::invalid("폴더를 선택하세요.")),
        Trigger::App { id } if id.is_empty() => return Err(AppError::invalid("앱을 선택하세요.")),
        _ => {}
    }
    w.nodes.iter().try_for_each(|n| check_work(&n.work))?;
    order(&w.nodes)
}

/// Kahn's algorithm; keeps the given order wherever the arrows leave a choice.
fn order(nodes: &[Node]) -> AppResult<Vec<usize>> {
    let index: BTreeMap<&str, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    if index.len() != nodes.len() {
        return Err(AppError::invalid("같은 ID의 단계가 두 개 이상 있습니다."));
    }
    let mut waits: Vec<usize> = Vec::new();
    for n in nodes {
        if n.after.iter().any(|a| !index.contains_key(a.as_str())) {
            return Err(AppError::invalid("연결된 단계를 찾을 수 없습니다."));
        }
        waits.push(n.after.len());
    }
    let mut ready: VecDeque<usize> = waits.iter().enumerate().filter(|(_, w)| **w == 0).map(|(i, _)| i).collect();
    let mut out = Vec::with_capacity(nodes.len());
    while let Some(i) = ready.pop_front() {
        out.push(i);
        let done = nodes.get(i).map(|n| n.id.as_str()).unwrap_or_default();
        for (k, n) in nodes.iter().enumerate() {
            if n.after.contains(done) {
                if let Some(w) = waits.get_mut(k) {
                    *w -= 1;
                    if *w == 0 {
                        ready.push_back(k);
                    }
                }
            }
        }
    }
    if out.len() == nodes.len() {
        Ok(out)
    } else {
        Err(AppError::invalid("단계의 순서가 서로 맞물려 실행할 수 없습니다."))
    }
}

/// Everything the workflow may touch.
pub fn reach(w: &Workflow) -> BTreeSet<Reach> {
    w.nodes
        .iter()
        .filter_map(|n| match &n.work {
            Work::Do { action: id, .. } => action(id).map(|a| a.reach),
            Work::Script { .. } => Some(Reach::Program),
            Work::Ai { .. } => Some(Reach::Ai),
            _ => None,
        })
        .collect()
}

/// Minutes since midnight.
pub fn in_hours(from: u16, to: u16, now: u16) -> bool {
    if from < to {
        (from..to).contains(&now)
    } else {
        now >= from || now < to
    }
}

/// Seconds until a daily workflow is due next. `weekday` counts from Monday.
pub fn until_due(hour: u8, minute: u8, weekdays: &[bool; 7], weekday: usize, second_of_day: u32) -> Option<u32> {
    let due = u32::from(hour) * 3600 + u32::from(minute) * 60;
    (0..=7u32).find_map(|d| {
        let on = weekdays.get((weekday + d as usize) % 7).copied().unwrap_or(false);
        let at = d * 86_400 + due;
        (on && at > second_of_day).then(|| at - second_of_day)
    })
}

/// A workflow started by hand at about the same time on several days might as well start by itself. `starts` holds
/// day numbers and minutes of the day. Returns the usual minute.
pub fn habit(starts: &[(i64, u16)]) -> Option<u16> {
    const DAYS: usize = 3;
    const NEAR: u16 = 20;
    starts.iter().map(|(_, m)| *m).find_map(|m| {
        let near: Vec<(i64, u16)> = starts.iter().filter(|(_, x)| x.abs_diff(m) <= NEAR).copied().collect();
        let days: BTreeSet<i64> = near.iter().map(|(d, _)| *d).collect();
        (days.len() >= DAYS).then(|| {
            let mut minutes: Vec<u16> = near.iter().map(|(_, m)| *m).collect();
            minutes.sort_unstable();
            minutes.get(minutes.len() / 2).copied().unwrap_or(m) / 5 * 5
        })
    })
}

// ---- programs of the user's own -------------------------------------------------------------------------------------

/// What the user agreed to. Any change to the file makes the approval void.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Script {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
    /// Given to the program one by one; nothing is ever put together into a command line.
    #[serde(default)]
    pub args: Vec<String>,
    /// The one folder it may read and write. `None` means nowhere.
    #[serde(default)]
    pub folder: Option<PathBuf>,
    #[serde(default)]
    pub network: bool,
    pub seconds: u32,
}

pub fn check_script(s: &Script) -> AppResult<()> {
    let ok = s.path.is_absolute()
        && !s.name.trim().is_empty()
        && s.sha256.len() == 64
        && (1..=600).contains(&s.seconds)
        && s.args.len() <= 20
        && s.args.iter().all(|a| a.len() <= 1000 && !a.contains('\0'))
        && s.folder.as_ref().is_none_or(|f| f.is_absolute() && f.parent().is_some());
    if ok {
        Ok(())
    } else {
        Err(AppError::invalid("프로그램의 허용 범위가 올바르지 않습니다."))
    }
}

/// What programs read to start: the system, its developer tools, and what package managers and installers put there.
/// Nobody keeps files of their own in these places. dyld wants to open the root itself.
const TO_START: &str = r##"(allow file-read* (literal "/")
  (subpath "/bin") (subpath "/sbin") (subpath "/usr/bin") (subpath "/usr/sbin") (subpath "/usr/lib") (subpath "/usr/libexec")
  (subpath "/usr/share") (subpath "/System/Library") (subpath "/System/iOSSupport") (subpath "/System/Cryptexes")
  (subpath "/System/Volumes/Preboot/Cryptexes") (subpath "/Library/Apple") (subpath "/Library/Developer")
  (subpath "/Library/Fonts") (subpath "/Library/Frameworks") (subpath "/Library/Java") (subpath "/Library/Perl")
  (subpath "/Library/Python") (subpath "/Library/Ruby") (subpath "/Applications") (subpath "/private/etc")
  (regex #"^/(usr/local|opt/[^/]+)/(bin|sbin|lib|libexec|share|etc|ssl|opt|go|envs|Cellar|Caskroom|Frameworks|Library)(/|$)")
  (subpath "/private/var/select") (subpath "/private/var/db/timezone") (literal "/private/var/db/xcode_select_link")
  (literal "/private/var/run/resolv.conf") (literal "/dev/null") (literal "/dev/zero") (literal "/dev/random")
  (literal "/dev/urandom") (literal "/dev/dtracehelper") (literal "/dev/autofs_nowait") (literal "/dev/stdin")
  (literal "/dev/stdout") (literal "/dev/stderr") (subpath "/dev/fd"))
(allow file-read-metadata (regex #"^/[^/]*$") (regex #"^/opt/[^/]+$") (literal "/usr/local") (literal "/private/var")
  (literal "/private/var/db") (literal "/private/var/run") (literal "/System/Volumes") (literal "/System/Volumes/Preboot"))
"##;

/// Rules for the system's sandbox: read what programs need to start and one folder, write to that folder, reach the
/// network or not.
pub fn sandbox_profile(s: &Script) -> AppResult<String> {
    let quoted = |p: &std::path::Path| {
        let t = p.to_str().filter(|t| !t.contains(['"', '\\', '\n', '\r', '\0']));
        t.map(|t| format!("\"{t}\"")).ok_or_else(|| AppError::invalid("이 이름의 폴더는 허용할 수 없습니다."))
    };
    let mut out = String::from("(version 1)\n(allow default)\n(deny file-write*)\n(allow file-write* (literal \"/dev/null\") (literal \"/dev/stdout\") (literal \"/dev/stderr\"))\n");
    // Whatever another program does for it is done outside, and `open` starts any program there is.
    out += "(deny appleevent-send lsopen)\n";
    if let Some(f) = &s.folder {
        out += &format!("(allow file-write* (subpath {}))\n", quoted(f)?);
    }
    if !s.network {
        out += "(deny network*)\n";
    }
    // A program started by this app would otherwise share its rights to see the screen and press keys.
    out += "(deny mach-lookup (global-name \"com.apple.windowserver.active\") (global-name \"com.apple.windowserver\") (global-name \"com.apple.axserver\") (global-name \"com.apple.SecurityServer\") (global-name \"com.apple.securityd.xpc\") (global-name \"com.apple.replayd\") (global-name \"com.apple.pasteboard.1\"))\n";
    // Nothing is read but what is named from here on, not even names, sizes and dates. All of these rules are about
    // `file-read*`, of which the last one that fits counts; one about `file-read-data` alone would outweigh them all.
    out += "(deny file-read*)\n";
    out += TO_START;
    for (kind, p) in [("subpath", s.folder.as_deref()), ("literal", Some(s.path.as_path()))] {
        let Some(p) = p else { continue };
        out += &format!("(allow file-read* ({kind} {}))\n", quoted(p)?);
        // Programs follow a path from the top. They see the folders on the way, not what else is in them.
        for up in p.ancestors().skip(1) {
            out += &format!("(allow file-read-metadata (literal {}))\n", quoted(up)?);
        }
    }
    // Keys and passwords, wherever they are.
    out += "(deny file-read* (regex #\"/\\.ssh(/|$)\") (regex #\"/\\.aws(/|$)\") (regex #\"/\\.gnupg(/|$)\") (regex #\"/Library/Keychains(/|$)\") (regex #\"/Library/Application Support/local\\.operatinglayer\"))\n";
    Ok(out)
}

#[cfg(test)]
mod tests;

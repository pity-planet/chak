//! What a workflow says about itself, in words for people. The page, the question before a step and the record after it
//! all ask here, so that none of them can tell another story.

use crate::{action, choices, Input, Trigger, Work, Workflow};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Names for what a step has only an identifier of. What is gone has none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Names {
    pub apps: BTreeMap<String, String>,
    pub projects: BTreeMap<String, String>,
    /// Of a rule also what it does, such as 파일 옮기기: the name its owner gave it may promise less.
    pub rules: BTreeMap<String, (String, String)>,
    pub programs: BTreeMap<String, String>,
    /// Keys are written the way they stand on the keyboard of this computer.
    pub mac: bool,
}

/// One step. It never sounds smaller than what happens: what is sent, moved or run is called that.
pub fn step(w: &Work, names: &Names) -> String {
    match w {
        // A command of a later version, or one that was forgotten here, is no reason to show its insides.
        Work::Do { action: id, args } => deed(id, args, names).unwrap_or_else(|| match action(id) {
            Some(a) => format!("{} (내용을 알 수 없음)", a.label),
            None => "알 수 없는 작업".into(),
        }),
        Work::IfTime { from, to } => {
            let next_day = if from < to { "" } else { "다음 날 " };
            format!("{}~{next_day}{}에만 계속", clock(*from), clock(*to))
        }
        Work::IfWeekday { weekdays } if !weekdays.contains(&false) => "요일에 관계없이 계속".into(),
        Work::IfWeekday { weekdays } => format!("{}에만 계속", days(weekdays)),
        Work::IfApp { id, running } => {
            format!("{}이 {} 있을 때만 계속", app(id, names), if *running { "열려" } else { "닫혀" })
        }
        Work::Wait { seconds } => format!("{seconds}초 기다리기"),
        Work::Script { id } => match names.programs.get(id) {
            Some(name) => format!("“{name}” 프로그램 실행"),
            None => "허용하지 않은 프로그램 실행".into(),
        },
        Work::Ai { file, outside: true, .. } => format!("“{}” 파일을 AI에 보내고 답을 메모로 저장하기", last(file)),
        Work::Ai { file, .. } => format!("“{}” 파일을 이 컴퓨터의 AI로 읽고 답을 메모로 저장하기", last(file)),
    }
}

/// `None` when there are no words for the command, or for what it was given.
fn deed(id: &str, args: &BTreeMap<String, Value>, names: &Names) -> Option<String> {
    let text = |k: &str| args.get(k).and_then(Value::as_str).filter(|s| !s.trim().is_empty());
    let number = |k: &str| args.get(k).and_then(Value::as_f64);
    let picked = |kind: Input, k: &str| text(k).and_then(|v| choices(kind).iter().find(|c| c.0 == v)).copied();
    let steer = |(id, name): (&str, &str)| {
        if id == "play_pause" {
            format!("음악 {name}")
        } else {
            format!("{} 이동", toward(name))
        }
    };
    Some(match id {
        "app.open" => match names.apps.get(text("app")?) {
            Some(name) => format!("{name} 열기"),
            None => "알 수 없는 앱 열기".into(),
        },
        "app.float" => format!("{}을 Slide Over로 열기", app(text("app")?, names)),
        "window.restore" => "창을 원래 위치로 되돌리기".into(),
        "window.place" => match picked(Input::Place, "place")? {
            ("maximize", name) => format!("창을 {name}"),
            (_, name) => format!("창을 {} 옮기기", toward(name)),
        },
        "desktop.step" => format!("{} 데스크톱으로 이동", picked(Input::Direction, "direction")?.1),
        "os.shortcut" => steer(picked(Input::Shortcut, "key")?),
        "media.control" => steer(picked(Input::Player, "player")?),
        "volume.set" => format!("음량을 {}%로 조절", number("percent")?),
        "timer.start" => format!("{}분 타이머 시작", number("minutes")?),
        "note.add" => format!("{} 메모 추가", quoted(text("text")?)),
        "check.add" => format!("{} 할 일 추가", quoted(text("text")?)),
        "project.open" => match names.projects.get(text("project")?) {
            Some(name) => format!("“{name}” 프로젝트 열기"),
            None => "알 수 없는 프로젝트 열기".into(),
        },
        "files.tidy" => match names.rules.get(text("rule")?) {
            Some((name, does)) => format!("“{name}” 규칙으로 {does}"),
            None => "알 수 없는 규칙으로 폴더 자동 정리".into(),
        },
        "http.get" => format!("“{}” 주소에 요청 보내기", text("url")?.trim_start_matches("http://")),
        "link.open" => format!("{} 열기", site(text("link")?)),
        _ => return None,
    })
}

/// What a workflow waits for.
pub fn when(t: &Trigger, names: &Names) -> String {
    match t {
        Trigger::Manual => "직접 실행".into(),
        Trigger::Hotkey { keys } => format!("{} 누르면", chord(keys, names.mac)),
        Trigger::Daily { hour, minute, weekdays } => format!("{} {hour:02}:{minute:02}", days(weekdays)),
        Trigger::Folder { folder } => format!("“{}” 폴더에 새 파일이 생기면", last(folder)),
        Trigger::TimerDone => "타이머가 끝나면".into(),
        Trigger::AgentWaiting => "AI가 답을 기다리면".into(),
        Trigger::App { id } => format!("{}으로 전환하면", app(id, names)),
    }
}

/// The words of a step as a question: 옮기기 is asked as 옮길까요?, 실행 as 실행할까요?
pub fn question(words: &str) -> String {
    let Some(stem) = words.strip_suffix('기') else { return format!("{words}할까요?") };
    let mut stem = stem.to_owned();
    match stem.chars().last().and_then(closing) {
        // An open syllable takes the ㄹ in, one that ends in it already has it.
        Some(0) => {
            let last = stem.pop().and_then(|c| char::from_u32(c as u32 + RIEUL));
            stem.extend(last);
            stem + "까요?"
        }
        Some(RIEUL) => stem + "까요?",
        _ => stem + "을까요?",
    }
}

/// The app a step is about. Finding names takes a moment, so only these are looked for.
pub fn app_of(w: &Work) -> Option<&str> {
    match w {
        Work::IfApp { id, .. } => Some(id),
        Work::Do { action: id, args } => {
            let (name, ..) = action(id)?.inputs.iter().find(|i| i.2 == Input::App)?;
            args.get(*name)?.as_str()
        }
        _ => None,
    }
}
/// Every app a workflow speaks of.
pub fn apps(w: &Workflow) -> BTreeSet<&str> {
    let front = if let Trigger::App { id } = &w.trigger { Some(id.as_str()) } else { None };
    front.into_iter().chain(w.nodes.iter().filter_map(|n| app_of(&n.work))).collect()
}

/// With the word after its name, so that 이 and 을 fit whatever the app is called.
fn app(id: &str, names: &Names) -> String {
    names.apps.get(id).map_or_else(|| "알 수 없는 앱".into(), |name| format!("{name} 앱"))
}

fn last(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// What the user wrote, as it stands there; of something long the beginning.
fn quoted(text: &str) -> String {
    const MOST: usize = 40;
    let all = text.trim();
    let line = all.lines().next().unwrap_or_default().trim_end();
    let start: String = line.chars().take(MOST).collect();
    format!("“{start}{}”", if start.len() < all.len() { "…" } else { "" })
}

/// Where an address leads. What stands before an @ only looks like a place, so it is left out.
fn site(link: &str) -> &str {
    let rest = link.split_once("://").map_or(link, |(_, r)| r);
    let place = rest.split(['/', '?', '#', '\\']).next().and_then(|p| p.rsplit('@').next());
    place.filter(|p| !p.is_empty()).unwrap_or(link)
}

fn clock(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

fn days(on: &[bool; 7]) -> String {
    match on {
        [true, true, true, true, true, true, true] => "매일".into(),
        [true, true, true, true, true, false, false] => "평일".into(),
        [false, false, false, false, false, true, true] => "주말".into(),
        _ => {
            let week = ["월", "화", "수", "목", "금", "토", "일"].into_iter().zip(on);
            week.filter(|(_, on)| **on).map(|(day, _)| day).collect::<Vec<_>>().join("·")
        }
    }
}

/// `Alt+Shift+K` as it stands on the keys.
fn chord(keys: &str, mac: bool) -> String {
    let cap = |k: &str| {
        let (sign, word) = match k.to_ascii_lowercase().as_str() {
            "control" | "ctrl" => ("⌃", "Ctrl"),
            "alt" | "option" => ("⌥", "Alt"),
            "shift" => ("⇧", "Shift"),
            "super" | "command" | "cmd" => ("⌘", "Win"),
            "commandorcontrol" | "commandorctrl" | "cmdorctrl" | "cmdorcontrol" => ("⌘", "Ctrl"),
            "arrowleft" | "left" => ("←", "←"),
            "arrowright" | "right" => ("→", "→"),
            "arrowup" | "up" => ("↑", "↑"),
            "arrowdown" | "down" => ("↓", "↓"),
            "space" => ("스페이스", "스페이스"),
            "comma" => (",", ","),
            "period" => (".", "."),
            "slash" => ("/", "/"),
            "semicolon" => (";", ";"),
            "minus" => ("-", "-"),
            "equal" => ("=", "="),
            low => {
                let bare = low.strip_prefix("key").or_else(|| low.strip_prefix("digit")).filter(|r| r.len() == 1);
                return bare.map_or_else(|| k.to_owned(), str::to_uppercase);
            }
        };
        if mac { sign } else { word }.to_owned()
    };
    keys.split('+').map(|k| cap(k.trim())).collect::<Vec<_>>().join(if mac { "" } else { "+" })
}

const RIEUL: u32 = 8;
/// The final consonant of a syllable as Unicode counts them, 0 for none.
fn closing(c: char) -> Option<u32> {
    (c as u32).checked_sub(0xAC00).filter(|n| *n < 11_172).map(|n| n % 28)
}
/// 절반으로, but 가운데로.
fn toward(name: &str) -> String {
    let open = matches!(name.chars().last().and_then(closing), None | Some(0 | RIEUL));
    format!("{name}{}", if open { "로" } else { "으로" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{input_ok, Reach, ACTIONS};
    use serde_json::json;

    fn names() -> Names {
        let one = |id: &str, name: &str| BTreeMap::from([(id.to_owned(), name.to_owned())]);
        Names {
            apps: one("com.apple.Safari", "Safari"),
            projects: one("project-1", "논문"),
            rules: BTreeMap::from([("rule-1".into(), ("영수증 모으기".into(), "파일 옮기기".into()))]),
            programs: one("script-1", "백업"),
            mac: true,
        }
    }
    fn run(action: &str, args: Value) -> Work {
        Work::Do { action: action.into(), args: serde_json::from_value(args).unwrap() }
    }
    /// Values that can be stored for an input, each with what has to be read of it. A new kind does not compile before
    /// it is here.
    fn samples(kind: Input) -> Vec<(Value, &'static str)> {
        match kind {
            Input::App => vec![(json!("com.apple.Safari"), "Safari"), (json!("com.example.gone"), "알 수 없는 앱")],
            Input::Text => vec![(json!("물 마시기"), "“물 마시기”")],
            Input::Percent => vec![(json!(30), "30%"), (json!(0.0), "0%"), (json!(100), "100%")],
            Input::Minutes => vec![(json!(10), "10분"), (json!(1.5), "1.5분")],
            Input::Project => vec![(json!("project-1"), "“논문”"), (json!("project-9"), "알 수 없는 프로젝트")],
            Input::Rule => vec![(json!("rule-1"), "“영수증 모으기”"), (json!("rule-9"), "알 수 없는 규칙")],
            Input::Link => vec![(json!("https://example.com/a?b=c"), "example.com")],
            Input::Endpoint => vec![(json!("http://127.0.0.1:8080/on"), "127.0.0.1:8080/on")],
            Input::Place | Input::Direction | Input::Player | Input::Shortcut => {
                choices(kind).iter().map(|(id, name)| (json!(id), *name)).collect()
            }
        }
    }
    /// Nothing of how it is stored: no brackets or quotes of JSON, no identifiers, no names of commands.
    fn plain(words: &str) -> bool {
        let inside = ["{", "}", "[", "]", "\"", "\\", "null", "_", "com.", "project-", "rule-", "script-"];
        !words.is_empty()
            && !inside.iter().any(|x| words.contains(x))
            && !ACTIONS.iter().any(|a| words.contains(a.id))
            && words.chars().any(|c| closing(c).is_some())
    }

    /// Whoever adds a command to `ACTIONS` finds out here that it has no words yet.
    #[test]
    fn every_command_has_words_for_every_value() {
        let names = names();
        for a in ACTIONS {
            let usual = |i: &(&str, &str, Input)| (i.0.to_owned(), samples(i.2)[0].0.clone());
            let args: BTreeMap<String, Value> = a.inputs.iter().map(usual).collect();
            let words = deed(a.id, &args, &names);
            assert!(words.is_some(), "{} is in ACTIONS but has no words in words.rs", a.id);
            assert!(words.is_some_and(|w| plain(&w)), "{}", a.id);
            for (name, _, kind) in a.inputs {
                let mut said = BTreeSet::new();
                for (value, read) in samples(*kind) {
                    assert!(input_ok(*kind, &value), "{kind:?} {value}");
                    let args = BTreeMap::from_iter(args.clone().into_iter().chain([((*name).to_owned(), value)]));
                    let words = deed(a.id, &args, &names).unwrap_or_default();
                    assert!(plain(&words) && words.contains(read), "{}: {words}", a.id);
                    assert!(said.insert(words), "{}: two values, the same words", a.id);
                }
            }
        }
    }

    #[test]
    fn steps_in_a_few_words() {
        let names = names();
        let week = |on: &str| -> [bool; 7] { std::array::from_fn(|i| on.as_bytes()[i] == b'1') };
        let ai = |outside| Work::Ai { instruction: "요약".into(), file: "/x/계약서.pdf".into(), outside };
        for (w, words) in [
            (run("app.open", json!({ "app": "com.apple.Safari" })), "Safari 열기"),
            (run("app.float", json!({ "app": "com.apple.Safari" })), "Safari 앱을 Slide Over로 열기"),
            (run("window.restore", json!({})), "창을 원래 위치로 되돌리기"),
            (run("window.place", json!({ "place": "left_half" })), "창을 왼쪽 절반으로 옮기기"),
            (run("window.place", json!({ "place": "center" })), "창을 가운데로 옮기기"),
            (run("window.place", json!({ "place": "maximize" })), "창을 화면 가득 채우기"),
            (run("desktop.step", json!({ "direction": "next" })), "다음 데스크톱으로 이동"),
            (run("os.shortcut", json!({ "key": "previous" })), "이전 데스크톱으로 이동"),
            (run("os.shortcut", json!({ "key": "play_pause" })), "음악 재생/일시 정지"),
            (run("media.control", json!({ "player": "next" })), "다음 곡으로 이동"),
            (run("volume.set", json!({ "percent": 30 })), "음량을 30%로 조절"),
            (run("timer.start", json!({ "minutes": 10 })), "10분 타이머 시작"),
            (run("note.add", json!({ "text": "장보기\n우유" })), "“장보기…” 메모 추가"),
            (run("check.add", json!({ "text": "물 마시기" })), "“물 마시기” 할 일 추가"),
            (run("project.open", json!({ "project": "project-1" })), "“논문” 프로젝트 열기"),
            (run("files.tidy", json!({ "rule": "rule-1" })), "“영수증 모으기” 규칙으로 파일 옮기기"),
            (run("http.get", json!({ "url": "http://127.0.0.1:8080/on" })), "“127.0.0.1:8080/on” 주소에 요청 보내기"),
            (run("link.open", json!({ "link": "https://example.com/a" })), "example.com 열기"),
            (Work::IfTime { from: 540, to: 1080 }, "09:00~18:00에만 계속"),
            (Work::IfTime { from: 1320, to: 390 }, "22:00~다음 날 06:30에만 계속"),
            (Work::IfWeekday { weekdays: week("1111100") }, "평일에만 계속"),
            (Work::IfWeekday { weekdays: week("0000011") }, "주말에만 계속"),
            (Work::IfWeekday { weekdays: week("1010100") }, "월·수·금에만 계속"),
            (Work::IfWeekday { weekdays: week("1111111") }, "요일에 관계없이 계속"),
            (Work::IfApp { id: "com.apple.Safari".into(), running: true }, "Safari 앱이 열려 있을 때만 계속"),
            (Work::IfApp { id: "x.y".into(), running: false }, "알 수 없는 앱이 닫혀 있을 때만 계속"),
            (Work::Wait { seconds: 5 }, "5초 기다리기"),
            (Work::Script { id: "script-1".into() }, "“백업” 프로그램 실행"),
            (Work::Script { id: "script-9".into() }, "허용하지 않은 프로그램 실행"),
            (ai(true), "“계약서.pdf” 파일을 AI에 보내고 답을 메모로 저장하기"),
            (ai(false), "“계약서.pdf” 파일을 이 컴퓨터의 AI로 읽고 답을 메모로 저장하기"),
        ] {
            assert_eq!(step(&w, &names), words);
            assert!(plain(words), "{words}");
        }
    }

    #[test]
    fn what_starts_it() {
        let names = names();
        let daily = |hour, on: &str| Trigger::Daily {
            hour,
            minute: 0,
            weekdays: std::array::from_fn(|i| on.as_bytes()[i] == b'1'),
        };
        for (t, words) in [
            (Trigger::Manual, "직접 실행"),
            (Trigger::Hotkey { keys: "Alt+Shift+K".into() }, "⌥⇧K 누르면"),
            (Trigger::Hotkey { keys: "cmd + digit1".into() }, "⌘1 누르면"),
            (Trigger::Hotkey { keys: "Control+Space".into() }, "⌃스페이스 누르면"),
            (daily(9, "1111111"), "매일 09:00"),
            (daily(18, "1111100"), "평일 18:00"),
            (daily(7, "0100010"), "화·토 07:00"),
            (Trigger::Folder { folder: "/Users/a/받은 파일".into() }, "“받은 파일” 폴더에 새 파일이 생기면"),
            (Trigger::TimerDone, "타이머가 끝나면"),
            (Trigger::AgentWaiting, "AI가 답을 기다리면"),
            (Trigger::App { id: "com.apple.Safari".into() }, "Safari 앱으로 전환하면"),
            (Trigger::App { id: "com.example.gone".into() }, "알 수 없는 앱으로 전환하면"),
        ] {
            assert_eq!(when(&t, &names), words);
            assert!(plain(words), "{words}");
        }
        assert_eq!(chord("Alt+Shift+KeyK", false), "Alt+Shift+K");
        assert_eq!(chord("CmdOrCtrl+F5", false), "Ctrl+F5");
    }

    #[test]
    fn what_is_not_known_is_never_shown_as_it_is_stored() {
        let none = Names::default();
        assert_eq!(step(&run("files.shred", json!({ "path": "/x", "deep": { "a": [1] } })), &none), "알 수 없는 작업");
        for (w, words) in [
            (run("window.place", json!({ "place": "top_left" })), "창 옮기기 (내용을 알 수 없음)"),
            (run("volume.set", json!({ "percent": { "to": 3 } })), "음량 조절 (내용을 알 수 없음)"),
            (run("timer.start", json!({})), "타이머 시작 (내용을 알 수 없음)"),
            (run("note.add", json!({ "text": " " })), "메모 추가 (내용을 알 수 없음)"),
        ] {
            assert_eq!(step(&w, &none), words);
            assert!(plain(words));
        }
        // Whatever is in the list says at least its label, whatever it was given.
        for a in ACTIONS.iter().filter(|a| !a.inputs.is_empty()) {
            assert_eq!(step(&run(a.id, json!({ "odd": [1] })), &none), format!("{} (내용을 알 수 없음)", a.label));
        }
    }

    /// Whatever reaches further than the screen and the notes of this app says so by name.
    #[test]
    fn nothing_sounds_smaller_than_it_is() {
        let names = names();
        for a in ACTIONS {
            let args = a.inputs.iter().map(|i| (i.0.to_owned(), samples(i.2)[0].0.clone())).collect();
            let words = step(&Work::Do { action: a.id.into(), args }, &names);
            let must: &[&str] = match a.reach {
                Reach::Screen | Reach::Notes => &[""],
                // The rule moves files, so it must not be called tidying.
                Reach::Files => &["옮기기"],
                Reach::Outside => &["보내기", "열기"],
                Reach::Program => &["실행"],
                Reach::Ai => &["AI"],
            };
            assert!(must.iter().any(|m| words.contains(m)), "{words}");
        }
        // The place that is opened, not the one it pretends to be.
        assert_eq!(site("https://www.bank.example@evil.example/login"), "evil.example");
        assert_eq!(site("https://evil.example\\@bank.example"), "evil.example");
        assert_eq!(site("https://evil.example?https://bank.example/"), "evil.example");
        assert_eq!(site("http://example.com:8443/a@b"), "example.com:8443");
        assert_eq!(site("https:///x"), "https:///x");
    }

    #[test]
    fn a_question_keeps_every_word() {
        for (words, asked) in [
            ("“백업” 프로그램 실행", "“백업” 프로그램 실행할까요?"),
            ("example.com 열기", "example.com 열까요?"),
            ("주소에 요청 보내기", "주소에 요청 보낼까요?"),
            ("파일 옮기기", "파일 옮길까요?"),
            ("파일 복사하기", "파일 복사할까요?"),
            ("파일 이름 바꾸기", "파일 이름 바꿀까요?"),
            ("사본 만들기", "사본 만들까요?"),
            ("답을 메모로 남기기", "답을 메모로 남길까요?"),
            ("목록에 넣기", "목록에 넣을까요?"),
        ] {
            assert_eq!(question(words), asked);
        }
    }

    #[test]
    fn long_words_are_cut_and_say_so() {
        assert_eq!(quoted("  짧게 "), "“짧게”");
        let long = "가".repeat(41);
        assert_eq!(quoted(&long), format!("“{}…”", "가".repeat(40)));
        assert_eq!(quoted(&"가".repeat(40)), format!("“{}”", "가".repeat(40)));
    }

    #[test]
    fn only_apps_that_are_mentioned_are_looked_for() {
        let node = |work| crate::Node { id: "a".into(), work, after: BTreeSet::new() };
        let w = Workflow {
            schema: crate::SCHEMA,
            id: "w".into(),
            name: "아침".into(),
            on: false,
            trigger: Trigger::App { id: "a.front".into() },
            nodes: vec![
                node(run("app.open", json!({ "app": "a.open" }))),
                node(Work::IfApp { id: "a.if".into(), running: true }),
                node(run("volume.set", json!({ "percent": 3 }))),
            ],
        };
        assert_eq!(apps(&w), BTreeSet::from(["a.front", "a.open", "a.if"]));
    }
}

//! Windows: the notices of an iPhone that is paired with this computer. A drop at the upper edge says them as they come,
//! and the page of the phone lists them. They are only kept in memory and gone when the app ends.

use crate::alarm::{self, About, Note};
use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, AppError, AppResult, ErrorCode, Router};
use ol_platform_windows::drive::{To, Told};
use ol_platform_windows::iphone::{self, News, Notice, Status};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Manager};

const PREFS: &str = "iphone";
const MOST: usize = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Prefs {
    on: bool,
    /// Whether the drop shows the words, or only the app they are from.
    words: bool,
    /// Identifier and name of apps that say nothing.
    quiet: BTreeMap<String, String>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self { on: false, words: true, quiet: BTreeMap::new() }
    }
}
#[derive(Default)]
struct State {
    status: Option<Status>,
    battery: Option<u8>,
    /// The newest first.
    notices: Vec<Notice>,
    /// The one the drop says right now, as far as is known.
    said: Option<u32>,
}
#[derive(Default)]
pub struct Phone(Mutex<State>);
impl Phone {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn prefs(app: &App) -> Prefs {
    app.store().setting(PREFS).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn view(app: &AppHandle) -> Value {
    let p = prefs(app.state::<Arc<App>>().inner());
    let phone = app.state::<Phone>();
    let s = phone.state();
    json!({ "on": p.on, "words": p.words, "quiet": p.quiet, "status": s.status.unwrap_or(Status::Off),
            "battery": s.battery, "notices": s.notices })
}
fn changed(app: &AppHandle) {
    app.state::<Arc<App>>().bus.publish("iphone.changed", None, view(app));
}

/// Begins or ends as the person has chosen.
pub fn refresh(app: &AppHandle) {
    let a = app.state::<Arc<App>>().inner().clone();
    if prefs(&a).on && !a.is_paused() {
        let h = app.clone();
        let say = Arc::new(move |n| heard(&h, n));
        // A demo never comes near the person's own phone.
        if !a.demo {
            iphone::watch(say);
        } else {
            #[cfg(feature = "selftest")]
            fake::play(say);
        }
    } else {
        ol_platform_windows::drive::stop();
        iphone::stop();
        let phone = app.state::<Phone>();
        let said = {
            let mut s = phone.state();
            std::mem::take(&mut *s).said
        };
        if said.is_some() {
            alarm::quiet(app);
        }
        changed(app);
    }
}

/// What the drop says of a notice, in one line.
fn words(n: &Notice, open: bool) -> (String, String) {
    let app = if n.name.is_empty() { "아이폰" } else { &n.name };
    if !open {
        return (app.to_owned(), if n.rings { "전화가 왔습니다" } else { "새 알림" }.to_owned());
    }
    let text = n.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.title.is_empty() || n.title == app {
        return (app.to_owned(), text);
    }
    (n.title.clone(), if text.is_empty() { app.to_owned() } else { format!("{app} · {text}") })
}

fn heard(app: &AppHandle, news: News) {
    let a = app.state::<Arc<App>>().inner().clone();
    let p = prefs(&a);
    if !p.on {
        return;
    }
    let phone = app.state::<Phone>();
    match news {
        News::Status(now) => {
            let mut s = phone.state();
            s.status = Some(now);
            if now != Status::On {
                // The numbers of the notices are only good for one connection.
                s.notices.clear();
                s.battery = None;
                if s.said.take().is_some() {
                    drop(s);
                    alarm::quiet(app);
                }
            }
        }
        News::Battery(n) => phone.state().battery = Some(n),
        News::Gone(uid) => {
            let ours = {
                let mut s = phone.state();
                s.notices.retain(|n| n.uid != uid);
                s.said.take_if(|u| *u == uid).is_some()
            };
            if ours {
                alarm::quiet(app);
            }
        }
        News::Notice(n) => {
            {
                let mut s = phone.state();
                let at = s.notices.iter().position(|o| o.uid == n.uid);
                match at {
                    Some(i) => s.notices[i] = (*n).clone(),
                    None => s.notices.insert(0, (*n).clone()),
                }
                s.notices.sort_by(|a, b| b.date.cmp(&a.date));
                s.notices.truncate(MOST);
            }
            let hushed = p.quiet.contains_key(&n.app) || a.platform.is_locked() || ol_platform_windows::dock::full();
            if !n.old && !n.silent && !hushed {
                phone.state().said = Some(n.uid);
                let act = |yes: bool| json!({ "uid": n.uid, "yes": yes });
                let mut buttons: Vec<(&'static str, &'static str, Value)> = Vec::new();
                if n.rings {
                    if n.yes.is_some() {
                        buttons.push(("받기", "iphone.act", act(true)));
                    }
                    if n.no.is_some() {
                        buttons.push(("거절", "iphone.act", act(false)));
                    }
                } else if n.no.is_some() {
                    buttons.push(("지우기", "iphone.act", act(false)));
                }
                let (title, text) = words(&n, p.words);
                // A call stays until it is taken or over.
                let hold = (!n.rings || buttons.is_empty()).then_some(5.0);
                let about = if n.rings { About::Call } else { About::Phone };
                alarm::say(app, Note { about, title, text, buttons, hold, page: "today" });
            }
        }
    }
    changed(app);
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let h = handle.clone();
    r.register(read("iphone.get"), move |_, args| parse_args::<NoArgs>(args).map(|_| view(&h)));
    let h = handle.clone();
    r.register(write("iphone.set"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: Option<bool>,
            words: Option<bool>,
        }
        let Args { on, words } = parse_args(args)?;
        let a = h.state::<Arc<App>>().inner().clone();
        let was = prefs(&a);
        let now = Prefs { on: on.unwrap_or(was.on), words: words.unwrap_or(was.words), ..was.clone() };
        a.store().set_setting(PREFS, &json!(now).to_string())?;
        if now.on != was.on {
            refresh(&h);
        }
        changed(&h);
        Ok(view(&h))
    });
    // An app whose notices only go into the list.
    let h = handle.clone();
    r.register(write("iphone.hush"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            app: String,
            name: String,
            quiet: bool,
        }
        let Args { app, name, quiet } = parse_args(args)?;
        let a = h.state::<Arc<App>>().inner().clone();
        let mut p = prefs(&a);
        if quiet && app.len() <= 200 && name.chars().count() <= 100 && p.quiet.len() < 200 {
            p.quiet.insert(app, name);
        } else {
            p.quiet.remove(&app);
        }
        a.store().set_setting(PREFS, &json!(p).to_string())?;
        changed(&h);
        Ok(view(&h))
    });
    let h = handle.clone();
    r.register(write("iphone.drive"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        if parse_args::<Args>(args)?.on {
            let goal = if h.state::<Arc<App>>().demo { To::Paper } else { To::Phone };
            drive(&h, goal, None)?;
        } else {
            ol_platform_windows::drive::stop();
        }
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(write("iphone.act"), move |_, args| -> AppResult<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            uid: u32,
            yes: bool,
        }
        let Args { uid, yes } = parse_args(args)?;
        #[cfg(feature = "selftest")]
        if h.state::<Arc<App>>().demo {
            heard(&h, News::Gone(uid));
            return Ok(Value::Null);
        }
        let _ = &h;
        iphone::act(uid, yes)?;
        Ok(Value::Null)
    });
}

// ---- the mouse and the keyboard at the phone

/// Gives them to the phone, or to the computer of that name.
pub fn drive(app: &AppHandle, goal: To, computer: Option<&str>) -> AppResult<()> {
    let a = app.state::<Arc<App>>().inner().clone();
    if a.is_paused() {
        return Err(AppError::new(ErrorCode::Conflict, "모든 기능이 일시 정지되어 있습니다."));
    }
    let scale = crate::slide::display_in_use(app).map_or(1.0, |d| d.scale.max(1.0));
    let caps = a.store().setting("caps_hangul")?.as_deref() == Some("1");
    let (h, computer) = (app.clone(), computer.map(ToOwned::to_owned));
    let who = computer.as_ref().map_or("아이폰".to_owned(), |n| format!("“{n}”"));
    let near = if computer.is_some() {
        "저쪽에서 끝냈거나 연결이 끊겼습니다"
    } else {
        "아이폰의 Bluetooth가 켜져 있고 가까이 있는지 확인하세요"
    };
    if computer.is_none() {
        say(app, About::Phone, "아이폰에 연결하는 중", "잠시만 기다리세요", 12.0);
    }
    let told = Arc::new(move |t: Told| {
        let (title, text, hold) = match t {
            Told::Began => (format!("{who} 조작 중"), "Ctrl과 Alt를 함께 누르면 이 PC로 돌아옵니다", 5.0),
            Told::Ended => ("이 PC로 돌아왔습니다".into(), "마우스와 키보드가 다시 이 PC를 조작합니다", 2.0),
            Told::Lost => ("연결이 끊겼습니다".into(), "마우스와 키보드가 이 PC로 돌아왔습니다", 4.0),
            Told::Refused => (format!("{who} 조작을 시작하지 못했습니다"), near, 5.0),
        };
        say(&h, if matches!(t, Told::Began | Told::Ended) { About::Phone } else { About::Trouble }, &title, text, hold);
        h.state::<Arc<App>>().bus.publish("iphone.drive", None, json!({ "on": t == Told::Began }));
    });
    ol_platform_windows::drive::start(goal, 1.0 / scale, caps, told)
}
fn say(app: &AppHandle, about: About, title: &str, text: &str, hold: f64) {
    let (title, text) = (title.to_owned(), text.to_owned());
    alarm::say(app, Note { about, title, text, buttons: Vec::new(), hold: Some(hold), page: "today" });
}

/// A phone that exists only here, for tests.
#[cfg(feature = "selftest")]
mod fake {
    use super::*;
    use std::time::Duration;

    pub fn play(say: Arc<dyn Fn(News) + Send + Sync>) {
        let n = |uid: u32, name: &str, title: &str, text: &str| Notice {
            uid,
            app: format!("com.example.{uid}"),
            name: name.into(),
            title: title.into(),
            text: text.into(),
            date: format!("20261228T2315{uid:02}"),
            rings: false,
            silent: false,
            old: false,
            yes: None,
            no: Some("지우기".into()),
        };
        std::thread::spawn(move || {
            say(News::Status(Status::On));
            say(News::Battery(78));
            say(News::Notice(Box::new(Notice {
                old: true, ..n(1, "메일", "주간 소식", "이번 주에 새로 나온 것들")
            })));
            std::thread::sleep(Duration::from_secs(4));
            say(News::Notice(Box::new(n(2, "메시지", "지민", "내일 세 시에 도서관 앞에서 봐요"))));
            std::thread::sleep(Duration::from_secs(9));
            let call = Notice {
                rings: true,
                yes: Some("응답".into()),
                no: Some("거절".into()),
                ..n(3, "전화", "지민", "수신 전화")
            };
            say(News::Notice(Box::new(call)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_says_who_and_what_or_only_the_app() {
        let n = Notice {
            uid: 1,
            app: "a".into(),
            name: "메시지".into(),
            title: "지민".into(),
            text: "안녕\n내일 봐".into(),
            date: String::new(),
            rings: false,
            silent: false,
            old: false,
            yes: None,
            no: None,
        };
        assert_eq!(words(&n, true), ("지민".into(), "메시지 · 안녕 내일 봐".into()));
        assert_eq!(words(&n, false), ("메시지".into(), "새 알림".into()));
        assert_eq!(words(&Notice { title: "메시지".into(), ..n }, true), ("메시지".into(), "안녕 내일 봐".into()));
    }
}

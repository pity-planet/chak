//! A question before something that was not agreed to yet. It stands in the app's own window and is answered at this
//! computer only. No answer, a closed window, pause or stop all mean no.

use crate::commands::{read, write, NoArgs};
use crate::slide;
use ol_core::{parse_args, AppError, AppResult, ErrorCode, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const PAGE: &str = "confirm";
const PATIENCE: Duration = Duration::from_secs(120);
const LINES: usize = 200;

#[derive(Debug, Clone, Serialize)]
struct Question {
    id: u64,
    title: String,
    /// Exactly what will happen, one thing per line.
    lines: Vec<String>,
    more: usize,
    yes: String,
}

#[derive(Default)]
struct Desk {
    next: u64,
    asked: Option<Question>,
    answer: Option<bool>,
}

#[derive(Default)]
pub struct Ask(Mutex<Desk>);
impl Ask {
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Puts the question on the desk unless another one is there.
    fn put(&self, title: &str, lines: &[String], yes: &str) -> Option<u64> {
        let mut d = self.desk();
        if d.asked.is_some() {
            return None;
        }
        d.next += 1;
        let id = d.next;
        d.answer = None;
        d.asked = Some(Question {
            id,
            title: title.to_owned(),
            lines: lines.iter().take(LINES).cloned().collect(),
            more: lines.len().saturating_sub(LINES),
            yes: yes.to_owned(),
        });
        Some(id)
    }
    /// Only the question that is being shown can be answered, and only once.
    fn answer(&self, id: u64, yes: bool) -> AppResult<()> {
        let mut d = self.desk();
        if d.answer.is_some() || d.asked.as_ref().map(|q| q.id) != Some(id) {
            return Err(AppError::new(ErrorCode::NotFound, "이미 답한 요청입니다."));
        }
        d.answer = Some(yes);
        Ok(())
    }
    fn clear(&self) {
        let mut d = self.desk();
        d.asked = None;
        d.answer = None;
    }
}

/// Waits for the answer. Never call it on the main thread, which has to draw the question.
pub fn confirm(app: &AppHandle, title: &str, lines: &[String], yes: &str, stop: &dyn Fn() -> bool) -> AppResult<()> {
    let no = |why: &str| Err(AppError::new(ErrorCode::Cancelled, why.to_owned()));
    let desk = app.state::<Ask>();
    let state = app.state::<std::sync::Arc<crate::app::App>>();
    let until = Instant::now() + PATIENCE;
    loop {
        if stop() || state.is_paused() || Instant::now() > until {
            return no("확인을 받지 못해 실행하지 않았습니다.");
        }
        match desk.put(title, lines, yes) {
            Some(_) => break,
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let publish = || state.bus.publish("ask.changed", None, json!({}));
    publish();
    let shown = slide::show(app, Some(PAGE), true);
    let begun = Instant::now();
    let said = loop {
        let answer = desk.desk().answer;
        // The first moment is for the window to come up. After that a window that is gone was closed by the user.
        let gone = begun.elapsed() > Duration::from_millis(1500)
            && (app.state::<slide::Slide>().page() != PAGE || !slide::is_visible(app));
        if answer.is_some() || shown.is_err() || gone || stop() || state.is_paused() || Instant::now() > until {
            break answer;
        }
        std::thread::sleep(Duration::from_millis(60));
    };
    desk.clear();
    publish();
    if app.state::<slide::Slide>().page() == PAGE {
        let _ = slide::hide(app);
    }
    if said == Some(true) && !stop() {
        Ok(())
    } else {
        no("승인하지 않아 실행하지 않았습니다.")
    }
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let h = handle.clone();
    r.register(read("ask.get"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(h.state::<Ask>().desk().asked))
    });
    let h = handle.clone();
    r.register(write("ask.answer"), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: u64,
            yes: bool,
        }
        let a: Args = parse_args(args)?;
        h.state::<Ask>().answer(a.id, a.yes)?;
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_question_one_answer() {
        let a = Ask::default();
        let lines: Vec<String> = (0..205).map(|n| n.to_string()).collect();
        let id = a.put("하나", &lines, "하기").unwrap();
        assert!(a.put("둘", &[], "하기").is_none());
        assert_eq!(a.desk().asked.as_ref().map(|q| (q.lines.len(), q.more)), Some((200, 5)));
        assert!(a.answer(id + 1, true).is_err());
        assert!(a.answer(id, false).is_ok());
        // A yes that comes late changes nothing.
        assert!(a.answer(id, true).is_err());
        assert_eq!(a.desk().answer, Some(false));
        a.clear();
        assert!(a.answer(id, true).is_err());
        assert_eq!(a.put("둘", &[], "하기"), Some(id + 1));
        assert_eq!(a.desk().answer, None);
    }
}

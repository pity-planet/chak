//! What this app itself has to tell: a timer that ended, an agent that waits, files that are done. Other apps'
//! notifications are none of its business, and nothing here is stored.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, AppError, ErrorCode, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Manager};

const KEPT: usize = 50;

struct Page {
    id: u64,
    source: &'static str,
    text: String,
    at: String,
    /// Where the source can be seen.
    page: &'static str,
}

#[derive(Default)]
struct State {
    next: u64,
    pages: Vec<Page>,
}

#[derive(Default)]
pub struct Pager(Mutex<State>);

impl Pager {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn view(&self) -> Value {
        let s = self.state();
        json!(s
            .pages
            .iter()
            .rev()
            .map(|p| json!({ "id": p.id, "source": p.source, "text": p.text, "at": p.at }))
            .collect::<Vec<_>>())
    }
}

/// Turns events of the app into pages. Subscribers run while an event is being delivered, so publishing waits.
pub fn listen(handle: &AppHandle, app: &Arc<App>) {
    let h = handle.clone();
    let waiting_before = Mutex::new(0usize);
    app.bus.subscribe(move |e| {
        let p = &e.payload;
        let found: Option<(&'static str, String, &'static str)> = match e.kind.as_str() {
            "timer.changed" if p["phase"] == "complete" => Some(("타이머", "타이머가 끝났습니다.".into(), "progress")),
            "agent.changed" => {
                let waiting =
                    |s: &Value| s["status"].as_str().is_some_and(|x| x.starts_with("waiting")) && s["stale"] == false;
                let n = p.as_array().map_or(0, |l| l.iter().filter(|s| waiting(s)).count());
                let mut before = waiting_before.lock().unwrap_or_else(PoisonError::into_inner);
                let more = n > *before;
                *before = n;
                more.then(|| ("AI 작업", "Claude Code가 답을 기다리고 있습니다.".into(), "progress"))
            }
            "flow.ran" => {
                let (done, waiting) = (p["done"].as_u64().unwrap_or(0), p["waiting"].as_u64().unwrap_or(0));
                let rule = p["rule"].as_str().unwrap_or_default();
                let text = if waiting > 0 {
                    format!(
                        "“{rule}” 규칙에 맞는 파일이 {waiting}개로 너무 많아 중지했습니다. 미리보기에서 확인하세요."
                    )
                } else {
                    format!("“{rule}” 규칙이 파일 {done}개를 정리했습니다.")
                };
                Some(("폴더 자동 정리", text, "settings:flow"))
            }
            "context.switched" => Some((
                "프로젝트",
                format!(
                    "“{}”의 창 {}개를 저장한 위치로 옮겼습니다.",
                    p["name"].as_str().unwrap_or_default(),
                    p["moved"]
                ),
                "layouts",
            )),
            "share.ended" => {
                let peer = p["peer"].as_str().unwrap_or_default();
                let text = match (p["way"].as_str(), p["state"].as_str()) {
                    (Some("in"), Some("done")) => Some(format!("“{peer}”에서 파일 {}개를 받았습니다.", p["count"])),
                    (Some("in"), Some("failed")) => Some(format!("“{peer}”에서 파일을 받지 못했습니다.")),
                    (_, Some("failed")) => {
                        Some(format!("“{peer}”에 보내지 못했습니다. {}", p["message"].as_str().unwrap_or_default()))
                    }
                    _ => None,
                };
                text.map(|t| ("기기 함께 쓰기", t, "settings:share"))
            }
            "jobs.changed" => finished(p).map(|text| ("파일 변환", text.into(), "drop")),
            _ => None,
        };
        let Some((source, text, page)) = found else { return };
        let h = h.clone();
        std::thread::spawn(move || {
            let pager = h.state::<Pager>();
            {
                let mut s = pager.state();
                s.next += 1;
                let id = s.next;
                s.pages.push(Page { id, source, text, at: ol_core::now_rfc3339(), page });
                let extra = s.pages.len().saturating_sub(KEPT);
                s.pages.drain(..extra);
            }
            h.state::<Arc<App>>().bus.publish("pager.changed", None, pager.view());
        });
    });
}

/// Every job reports its end exactly once.
fn finished(job: &Value) -> Option<&'static str> {
    match job["status"].as_str()? {
        "succeeded" => Some("파일 변환이 끝났습니다."),
        "failed" | "partial" => Some("변환하지 못한 파일이 있습니다."),
        _ => None,
    }
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Which {
        /// `None` means all.
        id: Option<u64>,
    }
    let h = handle.clone();
    r.register(read("pager.list"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(h.state::<Pager>().view())
    });
    let h = handle.clone();
    r.register(write("pager.dismiss"), move |_, args| {
        let id = parse_args::<Which>(args)?.id;
        let pager = h.state::<Pager>();
        pager.state().pages.retain(|p| id.is_some_and(|i| i != p.id));
        let v = pager.view();
        h.state::<Arc<App>>().bus.publish("pager.changed", None, v.clone());
        Ok(v)
    });
    let h = handle.clone();
    r.register(write("pager.open"), move |_, args| {
        let id = parse_args::<Which>(args)?.id;
        let page = h.state::<Pager>().state().pages.iter().find(|p| Some(p.id) == id).map(|p| p.page);
        let page = page.ok_or_else(|| AppError::new(ErrorCode::NotFound, "알림을 찾을 수 없습니다."))?;
        // Some things live in the settings window, not on the side panel.
        match page.strip_prefix("settings:") {
            Some(p) => crate::shell::show(&h, Some(p))?,
            None => crate::slide::show(&h, Some(page), true)?,
        }
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_end_of_a_job_is_news() {
        for (status, news) in
            [("queued", false), ("running", false), ("cancelled", false), ("succeeded", true), ("failed", true)]
        {
            assert_eq!(finished(&json!({ "id": 3, "status": status })).is_some(), news, "{status}");
        }
        assert!(finished(&Value::Null).is_none());
    }
}

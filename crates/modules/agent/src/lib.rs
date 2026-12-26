//! What coding agents are doing, from their own official hook events only. Prompts, tool input and output are dropped
//! before anything is kept, and nothing here can answer a permission question.

pub mod hooks;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Without news for this long, the state is no longer claimed to be true.
pub const STALE_SECONDS: f64 = 600.0;
const KEPT: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Started,
    Working,
    /// The agent asked for permission; only the user can answer, in the agent itself.
    WaitingForApproval,
    WaitingForInput,
    Completed,
    Failed,
    Ended,
    Unknown,
}

/// The only things taken from a hook message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signal {
    pub session: String,
    pub status: Status,
    /// Processes above the agent, nearest first: one of them is the app its window belongs to.
    #[serde(default)]
    pub parents: Vec<i32>,
    /// Last part of the folder the agent works in, and the kind of tool it uses. The app drops both unless the user
    /// asked to see them; what the tool was told to do is never read.
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub tool: Option<String>,
}

/// Reads one official Claude Code hook message. `None` for events that say nothing about the state.
pub fn from_claude(message: &Value) -> Option<Signal> {
    let text = |k: &str| message.get(k).and_then(Value::as_str);
    let status = match text("hook_event_name")? {
        "SessionStart" => Status::Started,
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "PostToolUseFailure" | "SubagentStart" | "PreCompact" => {
            Status::Working
        }
        "PermissionRequest" => Status::WaitingForApproval,
        "Notification" => match text("notification_type")? {
            "permission_prompt" => Status::WaitingForApproval,
            "idle_prompt" | "agent_needs_input" | "elicitation_dialog" => Status::WaitingForInput,
            _ => return None,
        },
        "Stop" => Status::Completed,
        "StopFailure" => Status::Failed,
        "SessionEnd" => Status::Ended,
        _ => return None,
    };
    let id = text("session_id").filter(|s| !s.is_empty() && s.len() <= 200)?;
    let plain = |s: &str| s.chars().filter(|c| !c.is_control()).take(60).collect::<String>();
    let folder = text("cwd").and_then(|c| c.rsplit(['/', '\\']).find(|p| !p.is_empty())).map(plain);
    let tool = text("tool_name").filter(|_| status == Status::Working).map(plain);
    Some(Signal { session: short(id), status, parents: Vec::new(), folder, tool })
}

/// A stable label that does not give the real session number away.
fn short(id: &str) -> String {
    let h = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |a, b| (a ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{:08x}", (h >> 32) ^ (h & 0xffff_ffff))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub agent: &'static str,
    pub status: Status,
    /// True when `status` is the last thing heard but too old to rely on.
    pub stale: bool,
    pub seconds_since_news: f64,
    /// Identifier of the app the agent runs in, to go there.
    pub app_id: Option<String>,
    pub folder: Option<String>,
    pub tool: Option<String>,
}

struct Known {
    status: Status,
    at: f64,
    app_id: Option<String>,
    folder: Option<String>,
    tool: Option<String>,
}

#[derive(Default)]
pub struct Board {
    sessions: BTreeMap<String, Known>,
}

impl Board {
    /// Returns true when the visible state changed.
    pub fn hear(&mut self, s: Signal, app_id: Option<String>, now: f64) -> bool {
        if s.status == Status::Ended {
            return self.sessions.remove(&s.session).is_some();
        }
        let changed = self.sessions.get(&s.session).is_none_or(|k| {
            k.status != s.status || now - k.at > STALE_SECONDS || k.tool != s.tool || k.folder != s.folder
        });
        let app_id = app_id.or_else(|| self.sessions.get(&s.session).and_then(|k| k.app_id.clone()));
        self.sessions.insert(s.session, Known { status: s.status, at: now, app_id, folder: s.folder, tool: s.tool });
        while self.sessions.len() > KEPT {
            let Some(oldest) = self.sessions.iter().min_by(|a, b| a.1.at.total_cmp(&b.1.at)).map(|(id, _)| id.clone())
            else {
                break;
            };
            self.sessions.remove(&oldest);
        }
        changed
    }

    /// Those that need the user first, then the newest.
    pub fn list(&self, now: f64) -> Vec<Session> {
        let mut v: Vec<_> = self
            .sessions
            .iter()
            .map(|(id, k)| {
                let age = (now - k.at).max(0.0);
                // A finished turn stays finished; only claims about the present go stale.
                let settled = matches!(k.status, Status::Completed | Status::Failed);
                Session {
                    id: id.clone(),
                    agent: "claude_code",
                    status: k.status,
                    stale: !settled && age > STALE_SECONDS,
                    seconds_since_news: age,
                    app_id: k.app_id.clone(),
                    folder: k.folder.clone(),
                    tool: k.tool.clone(),
                }
            })
            .collect();
        let waiting =
            |s: &Session| matches!(s.status, Status::WaitingForApproval | Status::WaitingForInput) && !s.stale;
        v.sort_by(|a, b| waiting(b).cmp(&waiting(a)).then(a.seconds_since_news.total_cmp(&b.seconds_since_news)));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hook(name: &str, session: &str) -> Value {
        json!({ "hook_event_name": name, "session_id": session, "prompt": "비밀 내용", "tool_input": { "command": "secret" }, "cwd": "/Users/me/secret" })
    }

    #[test]
    fn a_turn_from_start_to_finish() {
        let mut b = Board::default();
        for (name, want) in [
            ("SessionStart", Status::Started),
            ("UserPromptSubmit", Status::Working),
            ("PermissionRequest", Status::WaitingForApproval),
            ("PostToolUse", Status::Working),
            ("Stop", Status::Completed),
        ] {
            b.hear(from_claude(&hook(name, "s1")).unwrap(), None, 1.0);
            assert_eq!(b.list(1.0)[0].status, want, "{name}");
        }
        assert!(b.hear(from_claude(&hook("SessionEnd", "s1")).unwrap(), None, 2.0));
        assert!(b.list(2.0).is_empty());
    }

    #[test]
    fn nothing_private_survives() {
        let mut s = from_claude(&hook("UserPromptSubmit", "real-session-id")).unwrap();
        // Of the path only its last part ever leaves the message, and the app forgets even that unless asked.
        assert_eq!(s.folder.take().as_deref(), Some("secret"));
        let mut b = Board::default();
        b.hear(s, None, 0.0);
        let shown = serde_json::to_string(&b.list(0.0)).unwrap();
        for secret in ["비밀", "secret", "Users", "real-session-id"] {
            assert!(!shown.contains(secret), "{secret}");
        }
    }

    #[test]
    fn kind_of_work_without_its_content() {
        let mut m = hook("PreToolUse", "a");
        m["tool_name"] = json!("Bash");
        let s = from_claude(&m).unwrap();
        assert_eq!((s.tool.as_deref(), s.folder.as_deref()), (Some("Bash"), Some("secret")));
        assert!(!serde_json::to_string(&s).unwrap().contains("command"));
        let mut b = Board::default();
        assert!(b.hear(s.clone(), None, 0.0) && !b.hear(s.clone(), None, 1.0));
        assert!(b.hear(Signal { tool: Some("Edit".into()), ..s }, None, 2.0));
    }

    #[test]
    fn silence_is_reported_as_silence() {
        let mut b = Board::default();
        b.hear(from_claude(&hook("PreToolUse", "a")).unwrap(), None, 0.0);
        b.hear(from_claude(&hook("Stop", "b")).unwrap(), None, 0.0);
        let l = b.list(STALE_SECONDS + 1.0);
        assert!(l.iter().find(|s| s.status == Status::Working).unwrap().stale);
        assert!(!l.iter().find(|s| s.status == Status::Completed).unwrap().stale);
    }

    #[test]
    fn whoever_waits_for_the_user_comes_first() {
        let mut b = Board::default();
        let note =
            json!({ "hook_event_name": "Notification", "notification_type": "permission_prompt", "session_id": "w" });
        b.hear(from_claude(&note).unwrap(), None, 0.0);
        b.hear(from_claude(&hook("PreToolUse", "x")).unwrap(), None, 5.0);
        assert_eq!(b.list(6.0)[0].status, Status::WaitingForApproval);
    }

    #[test]
    fn unknown_or_broken_messages_change_nothing() {
        for m in [
            json!(null),
            json!({}),
            hook("SomethingNew", "s"),
            json!({ "hook_event_name": "Stop" }),
            json!({ "hook_event_name": "Notification", "session_id": "s" }),
        ] {
            assert!(from_claude(&m).is_none());
        }
    }

    #[test]
    fn the_board_stays_small() {
        let mut b = Board::default();
        for i in 0..100 {
            b.hear(from_claude(&hook("PreToolUse", &format!("s{i}"))).unwrap(), None, f64::from(i));
        }
        assert_eq!(b.list(100.0).len(), KEPT);
    }
}

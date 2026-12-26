use crate::{AppError, AppResult, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;
/// A picture that was drawn on comes back from our own page. Everything else fits into a few lines.
pub const MAX_PICTURE_BYTES: usize = 80_000_000;
const WITH_PICTURE: &str = "shot.apply";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    LocalUi,
    Hotkey,
    Workflow,
    Remote,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalUi => "local-ui",
            Self::Hotkey => "hotkey",
            Self::Workflow => "workflow",
            Self::Remote => "remote",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub schema_version: u32,
    pub request_id: String,
    pub command: String,
    pub args: Value,
    pub source: Source,
    #[serde(default)]
    pub actor_id: Option<String>,
}

fn is_token(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Request {
    pub fn parse(raw: Value) -> AppResult<Self> {
        let picture = raw["command"] == WITH_PICTURE && raw["source"] == Source::LocalUi.as_str();
        if raw.to_string().len() > if picture { MAX_PICTURE_BYTES } else { MAX_REQUEST_BYTES } {
            return Err(AppError::invalid("요청이 너무 큽니다."));
        }
        let req: Self = serde_json::from_value(raw).map_err(|_| AppError::invalid("요청 형식이 올바르지 않습니다."))?;
        if req.schema_version != SCHEMA_VERSION {
            return Err(AppError::invalid("지원하지 않는 요청 버전입니다."));
        }
        if !is_token(&req.request_id) || req.actor_id.as_deref().is_some_and(|a| !is_token(a)) {
            return Err(AppError::invalid("요청 식별자가 올바르지 않습니다."));
        }
        if req.source == Source::Remote && req.actor_id.is_none() {
            return Err(AppError::new(ErrorCode::SecurityDenied, "기기 식별자가 없는 원격 요청입니다."));
        }
        Ok(req)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub request_id: String,
    pub result: AppResult<Value>,
}

impl Serialize for Response {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.result {
            Ok(v) => json!({"ok": true, "value": v, "requestId": self.request_id}),
            Err(e) => {
                let mut o = json!({"ok": false, "code": e.code, "message": e.message, "requestId": self.request_id});
                if let Some(p) = &e.partial {
                    o["partial"] = p.clone();
                }
                o
            }
        }
        .serialize(s)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_a_picture_of_our_own_page_may_be_large() {
        let ask = |command: &str, source: &str| {
            let png = "a".repeat(MAX_REQUEST_BYTES * 20);
            let raw = json!({ "schemaVersion": 1, "requestId": "r-1", "command": command, "args": { "png": png }, "source": source, "actorId": "phone" });
            Request::parse(raw)
        };
        assert_eq!(ask("shot.apply", "local-ui").unwrap().command, "shot.apply");
        assert!(ask("shot.apply", "remote").is_err());
        assert!(ask("notes.save", "local-ui").is_err());
    }
}

//! Shared contract: requests, results, events, capabilities, modules and the command router.
//! This crate has no OS, database or UI dependency.

pub mod agenda;
pub mod capability;
pub mod error;
pub mod event;
pub mod media;
pub mod module;
pub mod platform;
pub mod player;
pub mod request;
pub mod router;
pub mod vault;
pub mod window;

pub use capability::{CapabilityInfo, CapabilityState};
pub use error::{AppError, AppResult, ErrorCode};
pub use event::{Event, EventBus};
pub use module::ModuleId;
pub use platform::PlatformAdapter;
pub use request::{Request, Response, Source};
pub use router::{parse_args, CallContext, CommandSpec, Gate, LedgerEntry, Router};

/// Hour and minute of a stored timestamp on a clock that is `offset` minutes ahead.
pub fn wall_clock(at: &str, offset: i32) -> Option<String> {
    use time::format_description::well_known::Rfc3339;
    let t = time::OffsetDateTime::parse(at, &Rfc3339).ok()? + time::Duration::minutes(offset.into());
    Some(format!("{:02}:{:02}", t.hour(), t.minute()))
}

/// RFC 3339 UTC timestamp.
pub fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| String::from("1970-01-01T00:00:00Z"))
}

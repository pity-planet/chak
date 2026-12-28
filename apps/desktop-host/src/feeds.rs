//! Calendars that are read from an address: Google Calendar and others that give out a private one (iCal). They are only
//! read, never written.
//!
//! Whoever knows such an address can see the calendar, so it is kept like a password: in the system's vault, never in
//! the database, a log, an event or an error. What comes from there stays in memory.

use crate::app::App;
use ol_core::{vault::SecretVault, AppError, AppResult, ErrorCode};
use ol_focus::ics;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const FEEDS: &str = "focus_feeds";
/// Marks what comes from an address. It stays on this computer, as what the calendar of the system holds.
pub const MARK: &str = "feed:";
const FRESH: Duration = Duration::from_secs(15 * 60);
/// After a failure it is tried again sooner, but not with every look.
const AGAIN: Duration = Duration::from_secs(2 * 60);
const LARGEST: usize = 8 << 20;
const MOST: usize = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Feed {
    id: String,
    name: String,
}

#[derive(Default)]
struct Kept {
    address: Option<String>,
    text: Option<Arc<str>>,
    asked: Option<Instant>,
    failed: bool,
    busy: bool,
}

pub struct Feeds {
    app: Arc<App>,
    kept: Mutex<HashMap<String, Kept>>,
}

fn account(id: &str) -> String {
    format!("calendar-{id}")
}

/// The address as it is asked for, or what is wrong with it. Never says the address itself.
fn address(typed: &str) -> AppResult<String> {
    let t = typed.trim();
    let t = t.strip_prefix("webcal://").map_or_else(|| t.to_owned(), |rest| format!("https://{rest}"));
    if t.len() > 2000 || !t.starts_with("https://") || !t.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(AppError::invalid("https://로 시작하는 iCal 주소를 붙여 넣으세요."));
    }
    // The page of the calendar is what is copied by mistake most often.
    if t.starts_with("https://calendar.google.com/") && !t.contains("/ical/") {
        return Err(AppError::invalid(
            "캘린더 화면의 주소입니다. 구글 캘린더 설정의 ‘캘린더 통합’에서 ‘iCal 형식의 비공개 주소’를 복사하세요.",
        ));
    }
    Ok(t)
}

fn text_of(body: Vec<u8>) -> AppResult<String> {
    let text = String::from_utf8(body).ok().filter(|t| {
        let t = t.trim_start_matches('\u{feff}').trim_start();
        t.get(..15).is_some_and(|s| s.eq_ignore_ascii_case("BEGIN:VCALENDAR"))
    });
    text.ok_or_else(|| AppError::invalid("이 주소에서 일정을 읽지 못했습니다. iCal 주소가 맞는지 확인하세요."))
}

/// The name the calendar gives itself.
fn name_of(text: &str) -> Option<String> {
    let mut lines = text.lines();
    let first = lines.by_ref().find_map(|l| {
        let (key, value) = l.split_once(':')?;
        key.split(';').next()?.eq_ignore_ascii_case("X-WR-CALNAME").then(|| value.to_owned())
    })?;
    // Long lines go on in the next ones, which begin with a space.
    let whole = lines.take_while(|l| l.starts_with([' ', '\t'])).fold(first, |mut all, l| {
        all.push_str(&l[1..]);
        all
    });
    let plain = whole.replace("\\,", ",").replace("\\;", ";").replace("\\n", " ").replace("\\\\", "\\");
    let plain: String = plain.chars().filter(|c| !c.is_control()).take(60).collect();
    Some(plain.trim().to_owned()).filter(|n| !n.is_empty())
}

impl Feeds {
    pub fn new(app: &Arc<App>) -> Self {
        Self { app: app.clone(), kept: Mutex::default() }
    }
    fn kept(&self) -> MutexGuard<'_, HashMap<String, Kept>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn list(&self) -> Vec<Feed> {
        self.app.store().setting(FEEDS).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    fn save(&self, all: &[Feed]) -> AppResult<()> {
        self.app.store().set_setting(FEEDS, &json!(all).to_string())
    }
    fn ask(&self, address: &str) -> AppResult<String> {
        text_of(self.app.platform.fetch_long(address, LARGEST)?)
    }

    /// Reads it once before anything is kept, so that a wrong address is told at once.
    pub fn link(&self, id: &str, typed: &str) -> AppResult<Value> {
        let address = address(typed)?;
        let mut all = self.list();
        if all.len() >= MOST {
            return Err(AppError::invalid("캘린더는 12개까지 연결할 수 있습니다."));
        }
        let known = |id: &str| self.address(id).ok().flatten().as_deref() == Some(address.as_str());
        if all.iter().any(|f| known(&f.id)) {
            return Err(AppError::new(ErrorCode::Conflict, "이미 연결한 캘린더입니다."));
        }
        let text = self.ask(&address).map_err(|e| {
            if e.code == ErrorCode::InvalidInput {
                e
            } else {
                AppError::new(ErrorCode::Timeout, "캘린더를 읽지 못했습니다. 주소와 인터넷 연결을 확인하세요.")
            }
        })?;
        let name = name_of(&text).unwrap_or_else(|| "캘린더".to_owned());
        let id = id.to_owned();
        // A demo keeps it only as long as it runs.
        if !self.app.demo {
            crate::data::vault().set(&account(&id), address.as_bytes())?;
        }
        all.push(Feed { id: id.clone(), name: name.clone() });
        self.save(&all)?;
        let now = Some(Instant::now());
        let k = Kept { address: Some(address), text: Some(text.into()), asked: now, ..Kept::default() };
        self.kept().insert(id, k);
        Ok(json!({ "name": name }))
    }
    pub fn unlink(&self, id: &str) -> AppResult<()> {
        let mut all = self.list();
        if !all.iter().any(|f| f.id == id) {
            return Ok(());
        }
        if !self.app.demo {
            crate::data::vault().delete(&account(id))?;
        }
        all.retain(|f| f.id != id);
        self.kept().remove(id);
        self.save(&all)
    }
    /// Before everything of the app is erased.
    pub fn forget(&self) -> AppResult<()> {
        self.list().iter().try_for_each(|f| self.unlink(&f.id))
    }
    fn address(&self, id: &str) -> AppResult<Option<String>> {
        if let Some(a) = self.kept().get(id).and_then(|k| k.address.clone()) {
            return Ok(Some(a));
        }
        if self.app.demo {
            return Ok(None);
        }
        let a = crate::data::vault().get(&account(id))?.and_then(|b| String::from_utf8(b).ok());
        if let Some(a) = &a {
            self.kept().entry(id.to_owned()).or_default().address = Some(a.clone());
        }
        Ok(a)
    }

    /// What is known of these days, at once. Whatever is old is asked for behind the page, which hears of it.
    pub fn events(self: &Arc<Self>, from: &str, to: &str) -> (Vec<ics::Event>, Vec<Value>, Vec<String>) {
        let (mut events, mut views, mut bad) = (Vec::new(), Vec::new(), Vec::new());
        for f in self.list() {
            let (text, failed) = {
                let mut all = self.kept();
                let k = all.entry(f.id.clone()).or_default();
                let wait = if k.failed { AGAIN } else { FRESH };
                if !k.busy && k.asked.is_none_or(|t| t.elapsed() >= wait) {
                    k.busy = true;
                    k.asked = Some(Instant::now());
                    let (me, id) = (self.clone(), f.id.clone());
                    std::thread::spawn(move || me.renew(&id));
                }
                (k.text.clone(), k.failed)
            };
            let read = text.map(|t| ics::events(&t, from, to, |at| self.app.platform.local_offset(at)));
            let ok = match read {
                Some(Ok(l)) => {
                    events.extend(l.into_iter().map(|e| ics::Event { uid: format!("{MARK}{}", e.uid), ..e }));
                    true
                }
                Some(Err(_)) => false,
                // Not there yet is no failure.
                None => !failed,
            };
            if !ok {
                bad.push(f.name.clone());
            }
            views.push(json!({ "id": f.id, "name": f.name }));
        }
        (events, views, bad)
    }
    fn renew(&self, id: &str) {
        let got = self.address(id).and_then(|a| {
            self.ask(&a.ok_or_else(|| AppError::new(ErrorCode::NotFound, "캘린더 주소가 없습니다. 다시 연결하세요."))?)
        });
        let news = {
            let mut all = self.kept();
            // Let go of in the meantime.
            let Some(k) = all.get_mut(id) else { return };
            k.busy = false;
            let was = (k.failed, k.text.clone());
            match got {
                Ok(t) => (k.failed, k.text) = (false, Some(t.into())),
                Err(_) => k.failed = true,
            }
            was != (k.failed, k.text.clone())
        };
        if news {
            self.app.bus.publish("focus.changed", None, Value::Null);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_address_of_a_calendar_is_taken() {
        let good = "https://calendar.google.com/calendar/ical/a%40b/private-0/basic.ics";
        assert_eq!(address(&format!("  {good}\n")).unwrap(), good);
        assert_eq!(address("webcal://p01.example.com/a.ics").unwrap(), "https://p01.example.com/a.ics");
        for bad in [
            "",
            "http://a.b/c.ics",
            "file:///c.ics",
            "https://a b",
            "https://calendar.google.com/calendar/u/0/r/settings",
            "https://calendar.google.com/calendar/embed?src=a",
        ] {
            let e = address(bad).unwrap_err();
            assert!(bad.is_empty() || !e.message.contains(bad), "{bad}");
        }
    }
    #[test]
    fn a_page_is_no_calendar_and_names_are_read() {
        assert!(text_of(b"<!doctype html><title>Sign in</title>".to_vec()).is_err());
        assert!(text_of(vec![0xff, 0xfe]).is_err());
        let t = text_of(b"\xef\xbb\xbfBEGIN:VCALENDAR\r\nX-WR-CALNAME:Work\\, ho\r\n me\r\nEND:VCALENDAR".to_vec());
        assert_eq!(name_of(&t.unwrap()).as_deref(), Some("Work, home"));
        assert_eq!(name_of("BEGIN:VCALENDAR\nX-WR-CALNAME: \nEND:VCALENDAR"), None);
    }
}

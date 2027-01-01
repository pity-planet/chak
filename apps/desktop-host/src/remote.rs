//! Lets phones the user has paired see and control a short list of things. Off until the user switches it on.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{
    now_rfc3339, parse_args, vault::SecretVault, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router,
};
use ol_remote::host::{Asking, Home, Host, INVITE_LASTS};
use ol_remote::invite::Invite;
use ol_remote::{Device, Identity, Scope, PORT};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const DEVICES: &str = "remote_devices";
const ON: &str = "remote_on";

type News = (&'static str, Value, Scope);

pub struct Remote {
    handle: AppHandle,
    app: Arc<App>,
    host: Mutex<Option<Arc<Host>>>,
    /// Read from the vault once per run.
    key: Mutex<Option<Identity>>,
    /// Sending to a slow phone must not hold up whoever caused the event.
    news: Mutex<Option<Sender<News>>>,
}

/// What a phone may ask for, and the right it needs. There is no other way in.
fn allowed(command: &str) -> Option<(&'static str, Scope)> {
    Some(match command {
        "state" => ("state", Scope::Status),
        "timer.view" => ("timer.view", Scope::Status),
        "agent.status" => ("agent.status", Scope::Status),
        "control.get" => ("control.get", Scope::Status),
        "control.set" => ("control.set", Scope::Control),
        "desktop.step" => ("desktop.step", Scope::Control),
        "window.snap" => ("window.snap", Scope::Control),
        "launcher.list" => ("launcher.list", Scope::Launch),
        "apps.launch" => ("apps.launch", Scope::Launch),
        "timer.start" => ("timer.start", Scope::Timer),
        "timer.pause" => ("timer.pause", Scope::Timer),
        "timer.resume" => ("timer.resume", Scope::Timer),
        "timer.reset" => ("timer.reset", Scope::Timer),
        "media.control" => ("media.control", Scope::Media),
        "projects.list" => ("projects.list", Scope::Launch),
        "projects.open" => ("projects.open", Scope::Launch),
        _ => return None,
    })
}

/// What a phone may ask for while the computer is locked: nothing that changes anything, and nothing about the person.
fn fine_while_locked(command: &str) -> bool {
    matches!(command, "state" | "timer.view")
}
/// What it hears then. Everything else has names in it: of songs, folders and headphones.
fn news_while_locked(kind: &str) -> bool {
    matches!(kind, "timer.changed" | "app.paused" | "presence.locked")
}

/// Everything the first screen of the phone shows. `open` holds what is only told while the computer is not locked, and is
/// not even looked up otherwise.
fn picture(mut closed: Value, locked: impl Fn() -> bool, open: impl FnOnce() -> Value) -> Value {
    let nothing =
        json!({ "locked": true, "control": null, "track": null, "media": false, "schedule": null, "agents": [] });
    let more = if locked() { Value::Null } else { open() };
    // Somebody may have locked it in the meantime.
    let more = if more.is_null() || locked() { nothing } else { more };
    if let (Some(all), Value::Object(more)) = (closed.as_object_mut(), more) {
        all.extend(more);
    }
    closed
}

fn no(code: ErrorCode, message: &str) -> Value {
    json!({ "ok": false, "code": code, "message": message })
}

impl Remote {
    pub fn new(handle: &AppHandle, app: &Arc<App>) -> Arc<Self> {
        let me = Arc::new(Self {
            handle: handle.clone(),
            app: app.clone(),
            host: Mutex::default(),
            key: Mutex::default(),
            news: Mutex::default(),
        });
        let weak = Arc::downgrade(&me);
        app.bus.subscribe(move |e| {
            let Some(me) = weak.upgrade() else { return };
            let (kind, payload) = match e.kind.as_str() {
                "timer.changed" => ("timer.changed", e.payload.clone()),
                "control.changed" => ("control.changed", e.payload.clone()),
                "app.paused" => ("app.paused", e.payload.clone()),
                "presence.locked" => ("presence.locked", e.payload.clone()),
                "agent.changed" => ("agent.changed", agents(&e.payload)),
                "ambient.changed" => ("media.changed", e.payload.get("track").cloned().unwrap_or_default()),
                _ => return,
            };
            let to = me.news.lock().unwrap_or_else(PoisonError::into_inner).clone();
            if let Some(tx) = to {
                let _ = tx.send((kind, payload, Scope::Status));
            }
        });
        me
    }

    fn host(&self) -> MutexGuard<'_, Option<Arc<Host>>> {
        self.host.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The computer's own key, made on first use and kept in the system's vault.
    fn identity(&self) -> AppResult<Identity> {
        let mut known = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = known.as_ref() {
            return Ok(id.clone());
        }
        // A test run must neither use nor replace the real one, nor make the system ask about it.
        let id = if self.app.demo { Identity::new()? } else { Self::stored_identity()? };
        *known = Some(id.clone());
        Ok(id)
    }
    fn stored_identity() -> AppResult<Identity> {
        let (vault, account) = (vault(), "remote-host");
        if let Some(id) = vault.get(account)?.as_deref().and_then(Identity::from_bytes) {
            return Ok(id);
        }
        let id = Identity::new()?;
        vault.set(account, &id.to_bytes())?;
        Ok(id)
    }

    /// What the switches say, also where the listener has not followed them yet.
    fn wanted(&self) -> AppResult<bool> {
        let on = self.app.store().setting(ON)?.as_deref() == Some("on");
        Ok(on && self.app.is_enabled(ModuleId::Remote) && !self.app.is_paused())
    }

    /// Brings the listener in line with the switches.
    pub fn refresh(self: &Arc<Self>) -> AppResult<()> {
        // Looked at only when it is this one's turn: of two changes at once the last one counts.
        let mut host = self.host();
        if !self.wanted()? {
            // Said out loud, since news on its way to a slow phone may hold on to it for a while.
            if let Some(h) = host.take() {
                h.stop();
            }
            *self.news.lock().unwrap_or_else(PoisonError::into_inner) = None;
            return Ok(());
        }
        if host.is_some() {
            return Ok(());
        }
        let id = self.identity()?;
        // Tests run beside the real one.
        let port = if self.app.demo { PORT + 1 } else { PORT };
        let h = Arc::new(Host::start_for(id, self.clone(), port, self.app.demo)?);
        let (tx, rx) = channel::<News>();
        *self.news.lock().unwrap_or_else(PoisonError::into_inner) = Some(tx);
        let (to, app) = (Arc::downgrade(&h), self.app.clone());
        std::thread::spawn(move || {
            while let Ok((kind, payload, scope)) = rx.recv() {
                // A phone asks for everything again when it hears that it may, so that has to be true by then.
                if kind == "presence.locked" && payload["locked"] == false {
                    let still = |_: &u32| app.platform.is_locked();
                    (0..20).take_while(still).for_each(|_| std::thread::sleep(Duration::from_millis(100)));
                }
                let Some(h) = to.upgrade() else { break };
                // Looked at here and not where it happened: it may have waited behind a slow phone.
                if news_while_locked(kind) || !app.platform.is_locked() {
                    h.tell(kind, &payload, scope);
                }
            }
        });
        *host = Some(h);
        Ok(())
    }

    fn running(&self) -> AppResult<Arc<Host>> {
        self.host()
            .clone()
            .ok_or_else(|| AppError::new(ErrorCode::Conflict, "컴퓨터에서 ‘휴대폰 연결 허용’이 꺼져 있습니다."))
    }

    fn store(&self, all: &[Device]) -> AppResult<()> {
        let text = serde_json::to_string(all).map_err(|_| AppError::internal("기기 목록을 저장하지 못했습니다."))?;
        self.app.store().set_setting(DEVICES, &text)
    }

    fn view(&self) -> AppResult<Value> {
        let host = self.host().clone();
        let connected = host.as_ref().map(|h| h.connected()).unwrap_or_default();
        let devices: Vec<Value> = self
            .devices()
            .into_iter()
            .map(|d| {
                json!({ "id": d.id, "name": d.name, "scopes": d.scopes, "pairedAt": d.paired_at,
                        "connected": connected.contains(&d.id) })
            })
            .collect();
        Ok(json!({
            "on": self.app.store().setting(ON)?.as_deref() == Some("on"),
            "listening": host.is_some(),
            "devices": devices,
            "asking": host.and_then(|h| h.asking()),
        }))
    }

    fn announce(&self) {
        if let Ok(v) = self.view() {
            self.app.bus.publish("remote.changed", None, v);
        }
    }

    fn favourites(&self) -> Vec<String> {
        let saved = self.app.store().setting(crate::window_commands::DOCK_KEY).ok().flatten();
        saved.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    fn state(&self) -> Value {
        let get = |command: &str| {
            let r = crate::commands::run_quietly(&self.handle, "remote-state", command, json!({}));
            r.unwrap_or(Value::Null)
        };
        let closed = json!({
            "name": self.name(),
            "paused": self.app.is_paused(),
            "timer": get("timer.view"),
            "battery": self.app.platform.battery(),
        });
        let locked = || self.app.platform.is_locked();
        picture(closed, locked, || {
            let media = get("media.status");
            json!({
                "locked": false,
                "control": get("control.get"),
                "track": media.get("track"),
                "media": media.is_object(),
                "schedule": self.appointments(),
                "agents": agents(get("agent.status").get("sessions").unwrap_or(&Value::Null)),
            })
        })
    }

    /// The next few appointments of today: when and what, nothing else from the calendar.
    fn appointments(&self) -> Value {
        let now = crate::focus::unix();
        let day = |back: i64| crate::focus::day_text(&self.app, now + back * 86_400);
        let args = json!({ "today": day(0), "tomorrow": day(1) });
        let Ok(v) = crate::commands::run_quietly(&self.handle, "remote-schedule", "focus.today", args) else {
            return Value::Null;
        };
        let list = v["schedule"]["events"].as_array().cloned().unwrap_or_default();
        json!(list
            .iter()
            // What the system's calendar and those from an address hold stays on this computer.
            .filter(|e| {
                let uid = e["uid"].as_str().unwrap_or_default();
                !uid.starts_with(crate::agenda::MARK) && !uid.starts_with(crate::feeds::MARK)
            })
            .filter(|e| e["day"] == day(0) && e["startUnix"].as_i64().is_none_or(|t| t >= now - 1800))
            .take(4)
            .map(|e| json!({ "title": e["title"], "startUnix": e["startUnix"], "allDay": e["allDay"] }))
            .collect::<Vec<_>>())
    }

    /// Names only: paths, links and notes stay here.
    fn projects(&self) -> AppResult<Value> {
        let v = crate::commands::run_quietly(&self.handle, "remote-projects", "projects.list", json!({}))?;
        let list = v["projects"].as_array().cloned().unwrap_or_default();
        Ok(json!(list
            .iter()
            .filter(|p| p["archived"] != true)
            .take(12)
            .map(|p| json!({ "id": p["id"], "name": p["name"], "color": p["color"] }))
            .collect::<Vec<_>>()))
    }

    /// Opens what is ready, in the places it was saved in. Whatever is missing is counted, not guessed.
    fn open_project(&self, args: &Value) -> AppResult<Value> {
        let id = args["id"].as_str().ok_or_else(|| AppError::invalid("프로젝트를 선택하세요."))?;
        let run = |command: &str, args: Value| {
            crate::commands::run_quietly(&self.handle, &format!("remote-{command}"), command, args)
        };
        let plan = run("projects.plan", json!({ "id": id }))?;
        let steps = plan["steps"].as_array().cloned().unwrap_or_default();
        let ready: Vec<&Value> =
            steps.iter().filter(|s| s["state"] == "ready" || s["state"] == "open").map(|s| &s["index"]).collect();
        let windows = plan["windows"].as_u64().unwrap_or(0) > 0;
        let r = run("projects.restore", json!({ "id": id, "chosen": ready, "windows": windows }))?;
        let failed = r["refs"].as_array().map_or(0, |l| l.iter().filter(|x| x["outcome"] == "failed").count());
        Ok(json!({ "opened": ready.len() - failed, "of": steps.len() }))
    }

    fn launcher(&self) -> AppResult<Value> {
        use base64::Engine;
        let ids = self.favourites();
        let apps = self.app.platform.list_apps()?;
        let icon = |id: &str| {
            let png = self.app.platform.app_icon(id, 96).ok()?;
            Some(base64::engine::general_purpose::STANDARD.encode(png))
        };
        let list: Vec<Value> = ids
            .iter()
            .filter_map(|id| apps.iter().find(|a| a.id == *id))
            .map(|a| json!({ "id": a.id, "name": a.name, "running": a.running, "icon": icon(&a.id) }))
            .collect();
        Ok(json!(list))
    }
}

/// Without the app it runs in: that is nobody's business outside this computer.
fn agents(list: &Value) -> Value {
    let short = |s: &Value| json!({ "id": s["id"], "agent": s["agent"], "status": s["status"], "stale": s["stale"], "secondsSinceNews": s["secondsSinceNews"], "folder": s["folder"], "tool": s["tool"] });
    json!(list.as_array().map(|l| l.iter().map(short).collect::<Vec<_>>()).unwrap_or_default())
}

#[cfg(target_os = "macos")]
fn vault() -> impl SecretVault {
    ol_platform_macos::KeychainVault::new("Operating Layer")
}
#[cfg(windows)]
fn vault() -> impl SecretVault {
    ol_platform_windows::CredentialVault::new("Operating Layer")
}
#[cfg(not(any(windows, target_os = "macos")))]
fn vault() -> impl SecretVault {
    ol_core::vault::MemoryVault::default()
}

impl Remote {
    fn answer(&self, d: &Device, id: &str, command: &str, args: Value) -> Value {
        let Some((name, scope)) = allowed(command) else {
            return no(ErrorCode::SecurityDenied, "휴대폰에서는 할 수 없는 작업입니다.");
        };
        if !self.wanted().unwrap_or(false) {
            return no(ErrorCode::PermissionDenied, "컴퓨터에서 ‘휴대폰 연결 허용’이 꺼져 있습니다.");
        }
        // The rights as they are now, not as they were when the phone connected.
        let now = self.devices().into_iter().find(|x| x.key == d.key);
        if now.is_none_or(|x| !x.scopes.contains(&scope)) {
            return no(
                ErrorCode::PermissionDenied,
                "이 휴대폰에 허용되지 않은 작업입니다. 컴퓨터에서 권한을 확인하세요.",
            );
        }
        if !fine_while_locked(name) && self.app.platform.is_locked() {
            return no(ErrorCode::PermissionDenied, "컴퓨터가 잠겨 있습니다. 잠금을 해제하세요.");
        }
        match name {
            "state" => return json!({ "ok": true, "value": self.state() }),
            "launcher.list" => {
                return match self.launcher() {
                    Ok(v) => json!({ "ok": true, "value": v }),
                    Err(e) => no(e.code, &e.message),
                }
            }
            "projects.list" | "projects.open" => {
                let r = if name == "projects.list" { self.projects() } else { self.open_project(&args) };
                return match r {
                    Ok(v) => json!({ "ok": true, "value": v }),
                    Err(e) => no(e.code, &e.message),
                };
            }
            // Only what the user put on the list; an identifier from outside is never enough.
            "apps.launch" if !args["id"].as_str().is_some_and(|i| self.favourites().iter().any(|f| f == i)) => {
                return no(ErrorCode::SecurityDenied, "컴퓨터에서 즐겨찾기에 추가한 앱만 열 수 있습니다.");
            }
            // A phone moves the window in front, never one it names.
            "window.snap" if !args["id"].is_null() => {
                return no(ErrorCode::InvalidInput, "현재 창만 옮길 수 있습니다.")
            }
            _ => {}
        }
        let raw = json!({ "schemaVersion": 1, "requestId": id, "command": name, "args": args,
                          "source": "remote", "actorId": d.id });
        match self.handle.state::<Router>().dispatch(raw).result {
            Ok(v) if name == "agent.status" => json!({ "ok": true, "value": agents(&v["sessions"]) }),
            Ok(v) if name == "media.control" => json!({ "ok": true, "value": v["track"] }),
            Ok(v) => json!({ "ok": true, "value": v }),
            Err(e) => no(e.code, &e.message),
        }
    }
}

impl Home for Remote {
    fn name(&self) -> String {
        let n = self.app.platform.host_name();
        n.strip_suffix(".local").unwrap_or(&n).to_owned()
    }
    fn devices(&self) -> Vec<Device> {
        let saved = self.app.store().setting(DEVICES).ok().flatten();
        saved.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    fn save(&self, d: Device) -> AppResult<()> {
        let mut all = self.devices();
        // The same phone paired again keeps one entry.
        all.retain(|x| x.key != d.key);
        all.push(d);
        self.store(&all)?;
        self.announce();
        Ok(())
    }

    fn call(&self, d: &Device, id: &str, command: &str, args: Value) -> Value {
        let began = std::time::Instant::now();
        let out = self.answer(d, id, command, args);
        // What goes through the router is recorded there; the rest, refusals included, is recorded here.
        let direct = matches!(command, "state" | "launcher.list" | "projects.list" | "projects.open");
        let refused = out["ok"] == false && matches!(out["code"].as_str(), Some("SecurityDenied" | "PermissionDenied"));
        if direct || refused {
            let known = allowed(command).map_or("unknown", |(name, _)| name);
            self.app.record_remote(id, known, out["ok"] == false, began.elapsed());
        }
        out
    }

    fn asked(&self, who: Option<&Asking>) {
        if who.is_some() {
            let _ = self.app.platform.chime();
            crate::commands::run_in_background(&self.handle, "surface.show", json!({ "page": "remote" }));
        }
        self.announce();
    }
    fn connected(&self, _: Vec<String>) {
        self.announce();
    }
}

pub(crate) fn qr(text: &str) -> AppResult<String> {
    use qrcode::render::svg::Color;
    let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M)
        .map_err(|_| AppError::internal("QR 코드를 만들지 못했습니다."))?;
    Ok(code.render::<Color>().min_dimensions(220, 220).dark_color(Color("#000")).light_color(Color("#fff")).build())
}

pub fn register(r: &mut Router, remote: &Arc<Remote>) {
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Remote), ..spec };
    let me = remote.clone();
    r.register(on(read("remote.status")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        me.view()
    });
    let me = remote.clone();
    r.register(on(write("remote.listen")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        let on = parse_args::<Args>(args)?.on;
        me.app.store().set_setting(ON, if on { "on" } else { "off" })?;
        if let Err(e) = me.refresh() {
            me.app.store().set_setting(ON, "off")?;
            return Err(e);
        }
        me.view()
    });
    let me = remote.clone();
    r.register(on(write("remote.invite")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let host = me.running()?;
        let mut places = vec![me.app.platform.host_name()];
        places.extend(ol_remote::host::own_addresses());
        places.retain(|p| !p.is_empty() && p.is_ascii());
        let host_key = me.identity()?.public;
        let text = Invite { host_key, secret: host.invite()?, port: host.port(), places }.encode();
        Ok(json!({ "svg": qr(&text)?, "text": text, "seconds": INVITE_LASTS.as_secs(), "at": now_rfc3339() }))
    });
    let me = remote.clone();
    r.register(on(write("remote.answer")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            allow: bool,
            code: String,
            scopes: Vec<Scope>,
        }
        let a: Args = parse_args(args)?;
        me.running()?.answer(&a.code, a.allow.then_some(a.scopes))?;
        Ok(Value::Null)
    });
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Change {
        id: String,
        /// Empty means the phone is removed.
        scopes: Option<Vec<Scope>>,
    }
    let me = remote.clone();
    r.register(on(write("remote.scopes")), move |_, args| {
        let c: Change = parse_args(args)?;
        let mut all = me.devices();
        let d = all.iter_mut().find(|d| d.id == c.id);
        d.ok_or_else(|| AppError::new(ErrorCode::NotFound, "연결된 기기를 찾을 수 없습니다."))?.scopes =
            c.scopes.unwrap_or_default();
        me.store(&all)?;
        // It connects again by itself and then hears only what it may.
        if let Some(h) = me.host().clone() {
            h.drop_device(&c.id);
        }
        me.view()
    });
    let me = remote.clone();
    r.register(on(write("remote.revoke")), move |_, args| {
        let c: Change = parse_args(args)?;
        let mut all = me.devices();
        let before = all.len();
        all.retain(|d| d.id != c.id);
        if all.len() == before {
            return Err(AppError::new(ErrorCode::NotFound, "연결된 기기를 찾을 수 없습니다."));
        }
        me.store(&all)?;
        if let Some(h) = me.host().clone() {
            h.drop_device(&c.id);
        }
        me.view()
    });
    let me = remote.clone();
    r.register(on(write("remote.revoke_all")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let all = me.devices();
        me.store(&[])?;
        if let Some(h) = me.host().clone() {
            h.withdraw_invite();
            all.iter().for_each(|d| h.drop_device(&d.id));
        }
        me.view()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_commands_do_not_exist_for_phones() {
        for c in [
            "files.enqueue",
            "apps.list",
            "over.attach",
            "keys.sample",
            "app.quit",
            "modules.set",
            "remote.revoke",
            "activity.list",
            "window.close",
            "agent.connect",
            "selection.run",
            "",
            "state ",
        ] {
            assert!(allowed(c).is_none(), "{c}");
        }
        assert_eq!(allowed("control.set").unwrap().1, Scope::Control);
    }

    #[test]
    fn a_locked_computer_tells_nothing_about_the_person() {
        let asked = std::cell::Cell::new(0);
        let open = || {
            asked.set(asked.get() + 1);
            json!({ "locked": false, "control": { "audio": { "device": "지민의 AirPods", "level": 0.5 } }, "media": true,
                    "track": { "title": "비밀 노래" }, "schedule": [{ "title": "병원 예약", "startUnix": 1 }],
                    "agents": [{ "id": "a", "folder": "비밀 프로젝트", "tool": "Bash" }] })
        };
        let closed = || json!({ "name": "컴퓨터", "paused": false, "timer": { "phase": "idle" }, "battery": null });
        let secrets = ["지민", "비밀", "병원", "Bash"];
        let full = picture(closed(), || false, open);
        assert!(secrets.iter().all(|s| full.to_string().contains(s)) && full["locked"] == false);
        let count = |v: &Value| v.as_object().map(serde_json::Map::len);

        // Locked from the start: nobody even looks.
        let dark = picture(closed(), || true, open);
        assert_eq!((asked.get(), count(&dark)), (1, count(&full)));
        // Locked while it was being put together.
        let looks = std::cell::Cell::new(0);
        let late = picture(closed(), || looks.replace(looks.get() + 1) > 0, open);
        assert_eq!(asked.get(), 2);
        for v in [dark, late] {
            assert!(secrets.iter().all(|s| !v.to_string().contains(s)), "{v}");
            assert_eq!((&v["locked"], &v["schedule"], &v["agents"]), (&json!(true), &Value::Null, &json!([])));
            assert_eq!(v["timer"]["phase"], "idle");
        }
    }

    #[test]
    fn while_locked_a_phone_can_ask_for_little_and_hears_no_names() {
        let all = [
            "state",
            "timer.view",
            "agent.status",
            "control.get",
            "control.set",
            "desktop.step",
            "window.snap",
            "launcher.list",
            "apps.launch",
            "timer.start",
            "timer.pause",
            "timer.resume",
            "timer.reset",
            "media.control",
            "projects.list",
            "projects.open",
        ];
        assert!(all.iter().all(|c| allowed(c).is_some()));
        assert_eq!(all.iter().filter(|c| fine_while_locked(c)).collect::<Vec<_>>(), [&"state", &"timer.view"]);
        for named in ["media.changed", "agent.changed", "control.changed", "anything else"] {
            assert!(!news_while_locked(named), "{named}");
        }
        assert!(["timer.changed", "app.paused", "presence.locked"].into_iter().all(news_while_locked));
    }

    #[test]
    fn agents_lose_the_name_of_their_app() {
        let v = agents(
            &json!([{ "id": "a", "agent": "claude_code", "status": "working", "stale": false, "secondsSinceNews": 1.0, "appId": "com.secret" }]),
        );
        assert!(!v.to_string().contains("secret") && v[0]["status"] == "working");
        assert_eq!(agents(&Value::Null), json!([]));
    }

    #[test]
    fn the_code_is_a_picture() {
        assert!(qr("operating-layer:1.x").unwrap().contains("<svg"));
    }
}

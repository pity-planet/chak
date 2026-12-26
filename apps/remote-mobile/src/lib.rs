//! The remote control as an app of its own. All traffic goes through `ol_remote`; the screen only sees plain commands
//! and never a key or an address.

mod keep;

use keep::{Keep, Known};
use ol_core::{AppError, AppResult, ErrorCode};
use ol_remote::client::{pair, News, Session};
use ol_remote::invite::Invite;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// How the line to the computer stands. Everything on the screen that is not `Online` is shown as old.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case", rename_all_fields = "camelCase")]
enum Link {
    None,
    Connecting,
    Online {
        ms: f64,
    },
    Offline {
        why: String,
        retry_in: u64,
    },
    /// The user hung up.
    Left,
    /// Trying again by itself would not help.
    Refused {
        why: String,
    },
}

struct Line {
    session: Option<Arc<Session>>,
    link: Link,
}

struct Phone {
    keep: Keep,
    known: Mutex<Known>,
    line: Mutex<Line>,
    /// Raised whenever the wanted computer changes or the app comes back; ends every older attempt.
    turn: AtomicU64,
    /// The line has just died, which its owner should look at before the next sign of life is due.
    lost: AtomicBool,
    wake: (Mutex<()>, Condvar),
    hidden: AtomicBool,
    /// The user hung up; waking the phone does not call again.
    away: AtomicBool,
}

fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Serialize)]
struct Failure {
    code: &'static str,
    message: String,
}
impl From<AppError> for Failure {
    fn from(e: AppError) -> Self {
        Self { code: e.code.as_str(), message: e.message }
    }
}

impl Phone {
    fn set_link(&self, app: &AppHandle, turn: u64, link: Link) {
        let mut line = guard(&self.line);
        if self.turn.load(Ordering::SeqCst) == turn {
            line.link = link.clone();
            let _ = app.emit("phone:link", link);
        }
    }

    /// Sleeps, unless the user or the system wants something new.
    fn rest(&self, seconds: f64, turn: u64) -> bool {
        let g = guard(&self.wake.0);
        let _ = self.wake.1.wait_timeout_while(g, Duration::from_secs_f64(seconds), |()| {
            self.turn.load(Ordering::SeqCst) == turn && !self.lost.load(Ordering::SeqCst)
        });
        self.turn.load(Ordering::SeqCst) == turn
    }

    /// Keeps the line to the current computer up until told otherwise.
    fn go(self: &Arc<Self>, app: &AppHandle) {
        self.away.store(false, Ordering::SeqCst);
        let turn = {
            let _g = guard(&self.wake.0);
            self.turn.fetch_add(1, Ordering::SeqCst) + 1
        };
        self.wake.1.notify_all();
        if let Some(s) = guard(&self.line).session.take() {
            s.close();
        }
        self.set_link(app, turn, Link::Connecting);
        if self.hidden.load(Ordering::SeqCst) {
            return;
        }
        let computer = {
            let k = guard(&self.known);
            k.computers.get(k.current).cloned()
        };
        let Some(computer) = computer else {
            self.set_link(app, turn, Link::None);
            return;
        };
        let (me, app) = (self.clone(), app.clone());
        std::thread::spawn(move || {
            let mut wait = 1u64;
            while me.turn.load(Ordering::SeqCst) == turn {
                me.set_link(&app, turn, Link::Connecting);
                let news = {
                    let (app, me) = (app.clone(), me.clone());
                    me.lost.store(false, Ordering::SeqCst);
                    move |n| match n {
                        News::Event { kind, payload } => {
                            if me.turn.load(Ordering::SeqCst) != turn {
                                return;
                            }
                            let _ = app.emit("phone:event", json!({ "kind": kind, "payload": payload }));
                        }
                        News::Lost if me.turn.load(Ordering::SeqCst) == turn => {
                            let _g = guard(&me.wake.0);
                            me.lost.store(true, Ordering::SeqCst);
                            me.wake.1.notify_all();
                        }
                        News::Lost => {}
                    }
                };
                let result = me.keep.identity().and_then(|id| Session::connect(&computer, &id, news));
                let why = match result {
                    Ok(s) => {
                        {
                            let mut line = guard(&me.line);
                            if me.turn.load(Ordering::SeqCst) != turn {
                                drop(line);
                                s.close();
                                return;
                            }
                            line.session = Some(s.clone());
                        }
                        // Doubles as the sign of life the computer expects.
                        while let Ok(ms) = s.ping() {
                            wait = 1;
                            me.set_link(&app, turn, Link::Online { ms });
                            if !me.rest(10.0, turn) {
                                return;
                            }
                        }
                        let mut line = guard(&me.line);
                        if me.turn.load(Ordering::SeqCst) != turn {
                            return;
                        }
                        line.session = None;
                        "연결이 끊어졌습니다.".to_owned()
                    }
                    Err(e) if e.code == ErrorCode::SecurityDenied => {
                        me.set_link(&app, turn, Link::Refused { why: e.message });
                        return;
                    }
                    Err(e) => e.message,
                };
                me.lost.store(false, Ordering::SeqCst);
                me.set_link(&app, turn, Link::Offline { why, retry_in: wait });
                if !me.rest(wait as f64, turn) {
                    return;
                }
                wait = (wait * 2).min(30);
            }
        });
    }

    fn view(&self) -> Value {
        let k = guard(&self.known);
        let names: Vec<Value> = k.computers.iter().map(|c| json!({ "name": c.name })).collect();
        json!({ "computers": names, "current": k.current, "link": guard(&self.line).link })
    }
}

fn phone(app: &AppHandle) -> Arc<Phone> {
    app.state::<Arc<Phone>>().inner().clone()
}

#[tauri::command(async)]
fn phone_state(app: AppHandle) -> Value {
    phone(&app).view()
}

/// `code` is the text of the QR code. The six digits arrive as an event while the computer waits for its user.
#[tauri::command(async)]
fn phone_pair(app: AppHandle, code: String, name: String) -> Result<Value, Failure> {
    let p = phone(&app);
    let invite = Invite::decode(&code)?;
    let shown = app.clone();
    let computer = pair(&invite, &p.keep.identity()?, &name, move |digits| {
        let _ = shown.emit("phone:code", digits);
    })?;
    {
        let mut k = guard(&p.known);
        k.computers.retain(|c| c.key != computer.key);
        k.computers.push(computer);
        k.current = k.computers.len() - 1;
        p.keep.save_known(&k)?;
    }
    p.go(&app);
    Ok(p.view())
}

// Visibility changes also cover WebView suspension without a native resume event.
#[tauri::command]
fn phone_visible(app: AppHandle, visible: bool) {
    let p = phone(&app);
    if p.hidden.swap(!visible, Ordering::SeqCst) != visible {
        return;
    }
    if !p.away.load(Ordering::SeqCst) && !matches!(guard(&p.line).link, Link::Refused { .. } | Link::None) {
        // Invalidates the old worker and wakes its timed wait even when hidden.
        p.go(&app);
    }
}

/// Chooses a computer, or tries the current one again at once.
#[tauri::command(async)]
fn phone_use(app: AppHandle, index: usize) -> Result<Value, Failure> {
    let p = phone(&app);
    {
        let mut k = guard(&p.known);
        if index >= k.computers.len() {
            return Err(AppError::new(ErrorCode::NotFound, "컴퓨터를 찾을 수 없습니다. 다시 연결하세요.").into());
        }
        k.current = index;
        p.keep.save_known(&k)?;
    }
    p.go(&app);
    Ok(p.view())
}

/// Hangs up and stays away until the user wants the computer again. The pairing is kept.
#[tauri::command(async)]
fn phone_leave(app: AppHandle) -> Value {
    let p = phone(&app);
    let turn = {
        let _g = guard(&p.wake.0);
        p.turn.fetch_add(1, Ordering::SeqCst) + 1
    };
    p.wake.1.notify_all();
    if let Some(s) = guard(&p.line).session.take() {
        s.close();
    }
    p.away.store(true, Ordering::SeqCst);
    p.set_link(&app, turn, Link::Left);
    p.view()
}

#[tauri::command(async)]
fn phone_forget(app: AppHandle, index: usize) -> Result<Value, Failure> {
    let p = phone(&app);
    {
        let mut k = guard(&p.known);
        if index < k.computers.len() {
            k.computers.remove(index);
            k.current = 0;
            p.keep.save_known(&k)?;
        }
    }
    p.go(&app);
    Ok(p.view())
}

#[tauri::command(async)]
fn phone_call(app: AppHandle, command: String, args: Value) -> Result<Value, Failure> {
    let s = guard(&phone(&app).line).session.clone();
    let s = s.ok_or_else(|| AppError::new(ErrorCode::Cancelled, "컴퓨터와 연결되어 있지 않습니다."))?;
    Ok(s.call(&command, args)?)
}

fn setup(app: &AppHandle) -> AppResult<()> {
    let dir = std::env::var_os("OL_REMOTE_DATA")
        .filter(|_| cfg!(not(any(target_os = "ios", target_os = "android"))))
        .map(std::path::PathBuf::from);
    let dir = match dir {
        Some(d) => d,
        None => app.path().app_data_dir().map_err(|_| AppError::internal("저장할 폴더를 찾지 못했습니다."))?,
    };
    let keep = Keep::open(dir)?;
    let known = Mutex::new(keep.known());
    let line = Mutex::new(Line { session: None, link: Link::None });
    let p = Arc::new(Phone {
        keep,
        known,
        line,
        turn: AtomicU64::new(0),
        lost: AtomicBool::new(false),
        hidden: AtomicBool::new(false),
        away: AtomicBool::new(false),
        wake: (Mutex::new(()), Condvar::new()),
    });
    app.manage(p.clone());
    p.go(app);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    let built = builder
        .invoke_handler(tauri::generate_handler![
            phone_visible,
            phone_state,
            phone_pair,
            phone_use,
            phone_leave,
            phone_forget,
            phone_call
        ])
        .setup(|app| Ok(setup(app.handle())?))
        .build(tauri::generate_context!());
    match built {
        Ok(app) => app.run(|_, _| {}),
        Err(e) => eprintln!("startup failed: {e}"),
    }
}

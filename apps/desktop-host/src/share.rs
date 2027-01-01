//! One clipboard and a way for files between the computers of the user. Off until it is switched on; then only computers
//! that have been connected by hand hear anything.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, vault::SecretVault, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
#[cfg(target_os = "macos")]
use ol_platform_macos::control as desktop;
#[cfg(windows)]
use ol_platform_windows as desktop;
use ol_remote::Identity;
use ol_share::files::Offer;
use ol_share::{Clip, Home, Peer, Share, Transfer, Way, PORT};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[path = "share_board.rs"]
mod board;
#[cfg(windows)]
#[path = "share_tablet.rs"]
mod tablet;
#[cfg(target_os = "macos")]
mod tablet {
    pub const ID: &str = "tablet";
}
const PEERS: &str = "share_peers";
const INBOX: &str = "share_inbox";
pub const ACCOUNT: &str = "share-key";
/// How often the clipboard's number is looked at while there is somebody to share it with, and while there is nobody.
const LOOK: Duration = Duration::from_millis(600);
const REST: Duration = Duration::from_secs(3);
const LONGEST_TEXT: usize = 4_000_000;

/// What the entries in the menu of the file manager start this app with: the device, then the files.
pub const SEND: &str = "--send-to";

/// The device and the files, when the app was started from there. Anything else on the line is not for this.
pub fn asked_to_send(args: &[String]) -> Option<(String, Vec<PathBuf>)> {
    let mut rest = args.iter().skip_while(|a| *a != SEND).skip(1);
    let id = rest.next().filter(|i| i.len() == 8 && i.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let paths: Vec<PathBuf> = rest.map(PathBuf::from).filter(|p| p.is_absolute()).collect();
    (!paths.is_empty()).then(|| (id.clone(), paths))
}
#[test]
fn only_a_device_and_whole_paths_are_taken() {
    let line = |a: &[&str]| asked_to_send(&a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    let file = if cfg!(windows) { r"C:\일\a.txt" } else { "/일/a.txt" };
    assert_eq!(line(&["app", SEND, "0a1b2c3d", file, "b.txt"]), Some(("0a1b2c3d".into(), vec![file.into()])));
    assert!(line(&["app", SEND, "0a1b2c3d"]).is_none() && line(&["app", file]).is_none());
    assert!(line(&["app", SEND, "../x", file]).is_none());
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Shares {
    handle: AppHandle,
    app: Arc<App>,
    share: Mutex<Option<Arc<Share>>>,
    #[cfg(windows)]
    pad: Mutex<Option<tablet::Tablet>>,
    #[cfg(windows)]
    pad_at: Mutex<(i32, i32)>,
    active: Mutex<Option<String>>,
    cancel_turn: std::sync::atomic::AtomicU64,
    peers: Mutex<Option<Vec<Peer>>>,
    desks: Mutex<std::collections::BTreeMap<String, ol_share::desk::Desk>>,
    monitors: Mutex<Vec<ol_share::desk::Screen>>,
    key: Mutex<Option<Identity>>,
    /// The number of the clipboard after something was put there from another computer. Held while that is done.
    own: Mutex<Option<i64>>,
    /// Files let go over the page of the devices.
    pub dropped: Mutex<Vec<PathBuf>>,
    /// Many things change at once while files move; the page hears of it at most so often.
    telling: AtomicBool,
    told_large: AtomicBool,
    /// The number of the clipboard when files for it began to come.
    arriving: Mutex<Option<i64>>,
    me: std::sync::Weak<Shares>,
}

impl Shares {
    pub fn new(handle: &AppHandle, app: &Arc<App>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            handle: handle.clone(),
            app: app.clone(),
            share: Mutex::default(),
            active: Mutex::default(),
            cancel_turn: Default::default(),
            #[cfg(windows)]
            pad: Mutex::default(),
            #[cfg(windows)]
            pad_at: Mutex::new((30000, 0)),
            peers: Mutex::default(),
            desks: Mutex::default(),
            monitors: Mutex::default(),
            key: Mutex::default(),
            own: Mutex::default(),
            dropped: Mutex::default(),
            telling: AtomicBool::new(false),
            told_large: AtomicBool::new(false),
            arriving: Mutex::default(),
            me: me.clone(),
        })
    }
    fn identity(&self) -> AppResult<Identity> {
        let mut known = lock(&self.key);
        if let Some(id) = known.as_ref() {
            return Ok(id.clone());
        }
        // A test run must neither use nor replace the real one, nor make the system ask about it.
        let id = if self.app.demo {
            Identity::new()?
        } else {
            let vault = crate::data::vault();
            match vault.get(ACCOUNT)?.as_deref().and_then(Identity::from_bytes) {
                Some(id) => id,
                None => {
                    let id = Identity::new()?;
                    vault.set(ACCOUNT, &id.to_bytes())?;
                    id
                }
            }
        };
        *known = Some(id.clone());
        Ok(id)
    }
    fn running(&self) -> AppResult<Arc<Share>> {
        lock(&self.share)
            .clone()
            .ok_or_else(|| AppError::new(ErrorCode::Conflict, "설정에서 ‘기기 함께 쓰기’를 먼저 켜세요."))
    }
    fn wanted(&self) -> bool {
        self.app.is_enabled(ModuleId::Share) && !self.app.is_paused()
    }

    /// Brings it in line with the switches.
    pub fn refresh(self: &Arc<Self>) -> AppResult<()> {
        let mut share = lock(&self.share);
        if !self.wanted() {
            #[cfg(target_os = "macos")]
            {
                self.cancel_turn.fetch_add(1, Ordering::SeqCst);
                desktop::drive::interrupt();
            }
            if let Some(s) = share.take() {
                s.stop();
            }
            drop(share);
            self.offer();
            self.changed();
            return Ok(());
        }
        if share.is_some() {
            return Ok(());
        }
        let port = if self.app.demo { PORT + 2 } else { PORT };
        // Two test runs beside each other.
        #[cfg(feature = "selftest")]
        let port = std::env::var("OL_SHARE_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(port);
        let s = Arc::new(Share::start_for(self.identity()?, self.clone(), port, self.app.demo)?);
        *share = Some(s.clone());
        drop(share);
        self.watch(&Arc::downgrade(&s));
        // The other one of two test runs on this computer.
        #[cfg(feature = "selftest")]
        if let Some(port) = std::env::var("OL_SHARE_HINT").ok().and_then(|p| p.parse::<u16>().ok()) {
            let of = Arc::downgrade(&s);
            std::thread::spawn(move || {
                while let Some(s) = of.upgrade() {
                    s.hint(std::net::SocketAddr::from(([127, 0, 0, 1], port)));
                    drop(s);
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        }
        self.offer();
        self.changed();
        Ok(())
    }
    #[cfg(target_os = "macos")]
    pub fn interrupt(&self) {
        self.cancel_turn.fetch_add(1, Ordering::SeqCst);
        desktop::drive::interrupt();
        if let Some(s) = lock(&self.share).as_ref() {
            s.let_go();
        }
    }
    /// Awake again: the connections from before are gone.
    pub fn wake(&self) {
        if let Some(s) = lock(&self.share).clone() {
            std::thread::spawn(move || s.wake());
        }
    }

    /// Follows the clipboard. Its content is only read when its number has changed and somebody shares it.
    fn watch(self: &Arc<Self>, of: &std::sync::Weak<Share>) {
        let (me, of) = (self.clone(), of.clone());
        std::thread::spawn(move || {
            let count = || me.app.platform.clipboard_count();
            if !me.app.demo {
                let (weak, owner) = (of.clone(), me.clone());
                std::thread::spawn(move || {
                    while let Some(service) = weak.upgrade() {
                        if !lock(&owner.share).as_ref().is_some_and(|now| Arc::ptr_eq(now, &service)) {
                            break;
                        }
                        owner.survey(&service);
                        drop(service);
                        std::thread::sleep(Duration::from_secs(8));
                    }
                });
            }
            let mut last = count();
            loop {
                let Some(s) = of.upgrade() else { return };
                if !lock(&me.share).as_ref().is_some_and(|now| Arc::ptr_eq(now, &s)) {
                    return;
                }
                let company = s.has_company();
                drop(s);
                std::thread::sleep(if company { LOOK } else { REST });
                let own = lock(&me.own);
                let now = count();
                if now == last {
                    continue;
                }
                last = now;
                let ours = own.is_some() && *own == now;
                drop(own);
                if ours || !company || me.app.platform.is_locked() {
                    continue;
                }
                let files = me.app.platform.clipboard_files();
                if !files.is_empty() {
                    // What came from there does not go back.
                    let came = me.room().is_some_and(|r| files.iter().all(|f| f.starts_with(&r)));
                    if let Some(s) = of.upgrade().filter(|_| !came) {
                        me.copied_files(&s, files);
                    }
                    continue;
                }
                let clip = me.copied();
                // Something else may have been copied while this was read; that is found next time.
                if let (Some(c), true, Some(s)) = (clip, count() == now, of.upgrade()) {
                    s.copied(&c);
                }
            }
        });
    }
    /// Files can be many; looking through them does not hold up what is copied next.
    fn copied_files(self: &Arc<Self>, s: &Arc<Share>, files: Vec<PathBuf>) {
        let (me, s) = (self.clone(), s.clone());
        std::thread::spawn(move || {
            if s.copied_files(&files).is_err_and(|e| e.code == ErrorCode::InvalidInput)
                && !me.told_large.swap(true, Ordering::SeqCst)
            {
                // Said once: who copies large files here all day does not want to hear it every time.
                let why = "500MB가 넘는 파일은 저절로 넘기지 않습니다. 설정의 ‘기기 함께 쓰기’에서 보내세요.";
                crate::alarm::trouble(&me.handle, "복사한 파일이 너무 큽니다", why);
            }
        });
    }
    fn room(&self) -> Option<PathBuf> {
        let base = self.handle.path().app_cache_dir().ok()?;
        Some(base.join(if self.app.demo { "copied-demo" } else { "copied" }))
    }
    fn copied(&self) -> Option<Clip> {
        let os = &self.app.platform;
        if let Some(t) = os.clipboard_text().filter(|t| !t.is_empty()) {
            return (t.len() <= LONGEST_TEXT).then_some(Clip::Text(t));
        }
        os.clipboard_picture().filter(|p| p.len() <= ol_share::link::LARGEST_CLIP).map(Clip::Picture)
    }

    fn sign(&self, icon: &'static str, n: Option<u32>) {
        #[cfg(any(windows, target_os = "macos"))]
        crate::media_keys::sign(&self.handle, icon, n);
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = (icon, n);
    }
    /// For the ring under the pointer, which is only on the Mac.
    #[cfg(any(windows, target_os = "macos"))]
    pub fn linked(&self) -> Vec<Value> {
        let Some(s) = lock(&self.share).clone() else { return Vec::new() };
        let linked = s.status().linked;
        self.peers().iter().map(|p| json!({ "id": p.id, "name": p.name, "linked": linked.contains(&p.id) })).collect()
    }
    pub fn send(&self, id: &str, paths: &[PathBuf]) -> AppResult<()> {
        self.running()?.send(id, paths)?;
        self.sign("air", u32::try_from(paths.len()).ok());
        Ok(())
    }
    #[cfg(windows)]
    pub fn transferring(&self) -> bool {
        lock(&self.share)
            .as_ref()
            .is_some_and(|s| s.status().transfers.iter().any(|t| matches!(t.state, "waiting" | "moving")))
    }

    fn edges(self: &Arc<Self>) {
        use desktop::{drive, push};
        let mut sides = Vec::new();
        #[cfg(windows)]
        let mut drops = Vec::new();
        if let Ok(s) = self.running() {
            let layout = self.board();
            #[cfg(windows)]
            self.tablet_edges(&layout, &mut sides);
            let linked = s.status().linked;
            for p in self.peers().into_iter().filter(|p| p.side != 0 && linked.contains(&p.id)) {
                let Some(group) = layout.get(&p.id) else { continue };
                #[cfg(windows)]
                if group.known && group.desk.files && !self.app.demo {
                    for (seam, ..) in board::seams(&layout[""].desk.screens, group) {
                        let peer = p.clone();
                        let weak = self.me.clone();
                        let drop: ol_platform_windows::catch::FileDrop = Arc::new(move |paths| {
                            let Some(me) = weak.upgrade() else { return };
                            let peer = peer.clone();
                            std::thread::spawn(move || {
                                if !me.wanted()
                                    || me.app.demo
                                    || me.app.platform.is_locked()
                                    || me.app.is_paused()
                                    || !me.peers().iter().any(|p| p.key == peer.key && p.id == peer.id && p.side != 0)
                                    || !me.running().is_ok_and(|s| s.status().linked.contains(&peer.id))
                                {
                                    return;
                                }
                                if let Err(e) = me.send(&peer.id, &paths) {
                                    crate::alarm::say(
                                        &me.handle,
                                        crate::alarm::Note {
                                            about: crate::alarm::About::Phone,
                                            title: "파일을 보내지 못했습니다.".into(),
                                            text: e.message,
                                            buttons: vec![],
                                            hold: Some(5.),
                                            page: "share",
                                            open: None,
                                        },
                                    );
                                }
                            });
                        });
                        drops.push((seam, p.id.clone(), drop));
                    }
                }
                if !group.known || !group.desk.pointer || !group.desk.keyboard {
                    continue;
                }
                for (edge, screen, from, to) in board::seams(&layout[""].desk.screens, group) {
                    let weak = self.me.clone();
                    let p = p.clone();
                    let force = p.pressure.max(46);
                    let go: push::Cross = Arc::new(move |side, along| {
                        let Some(me) = weak.upgrade() else { return };
                        let peer = p.clone();
                        let (from, to) = (from.clone(), to.clone());
                        static CALLING: AtomicBool = AtomicBool::new(false);
                        if me.running().is_ok_and(|s| s.receiving_input())
                            || drive::is_on()
                            || CALLING.swap(true, Ordering::SeqCst)
                        {
                            return;
                        }
                        std::thread::spawn(move || {
                            let try_go = || -> AppResult<()> {
                                let share = me.running()?;
                                if share.receiving_input() || !me.wanted() || me.app.platform.is_locked() || me.app.demo
                                {
                                    return Ok(());
                                }
                                #[cfg(target_os = "macos")]
                                let turn = me.cancel_turn.load(Ordering::SeqCst);
                                #[cfg(target_os = "macos")]
                                drive::check()?;
                                let line = share.reach(&peer.id)?;
                                #[cfg(target_os = "macos")]
                                if turn != me.cancel_turn.load(Ordering::SeqCst) {
                                    return Ok(());
                                }
                                if drive::is_on()
                                    || share.receiving_input()
                                    || !line.desk
                                    || !me.wanted()
                                    || me.app.platform.is_locked()
                                    || !me.peers().iter().any(|p| p.key == peer.key && p.side == peer.side)
                                    || !share.status().linked.contains(&peer.id)
                                {
                                    return Ok(());
                                }
                                let Some(along) = from.map(&to, side, along) else { return Ok(()) };
                                if !line.tell(&ol_share::Hand::Land { screen, side, along }) {
                                    return Err(gone());
                                }
                                if crate::slide::is_visible(&me.handle) {
                                    let _ = crate::slide::hide(&me.handle);
                                }
                                if crate::over::is_out(&me.handle) {
                                    crate::over::put_aside(&me.handle);
                                }
                                far::begin(&me.handle, &peer, line)
                            };
                            if let Err(e) = try_go() {
                                crate::alarm::say(
                                    &me.handle,
                                    crate::alarm::Note {
                                        #[cfg(windows)]
                                        about: crate::alarm::About::Phone,
                                        #[cfg(target_os = "macos")]
                                        about: crate::alarm::About::Trouble,
                                        title: "기기를 조작할 수 없습니다.".into(),
                                        text: e.message,
                                        buttons: Vec::new(),
                                        hold: Some(4.),
                                        page: "share",
                                        #[cfg(windows)]
                                        open: None,
                                    },
                                );
                            }
                            CALLING.store(false, Ordering::SeqCst);
                        });
                    });
                    sides.push((edge, force, go));
                }
            }
        }
        #[cfg(windows)]
        ol_platform_windows::catch::file_edges(drops);
        push::neighbours(sides);
    }

    fn view(&self) -> Value {
        let share = lock(&self.share).clone();
        let status = share.as_ref().map(|s| s.status());
        let peers: Vec<_> = self
            .peers()
            .iter()
            .map(|p| {
                let linked = status.as_ref().is_some_and(|s| s.linked.contains(&p.id));
                json!({ "id": p.id, "name": p.name, "system": p.system, "clipboard": p.clipboard, "ask": p.ask, "hands": p.hands, "side": p.side, "pressure": p.pressure.max(46), "linked": linked })
            })
            .collect();
        let board = self.board();
        let driving = lock(&self.active).clone();
        json!({ "driving":driving,"board":board, "running": share.is_some(), "name": self.name(), "peers": peers, "inbox": self.inbox(), "now": status })
    }
    /// From the menu of the file manager. What goes wrong is said on the page, since nothing else is open.
    pub fn send_from_outside(&self, id: &str, paths: &[PathBuf]) {
        if let Err(e) = self.send(id, paths) {
            eprintln!("send: {}", e.code.as_str());
            crate::commands::run_in_background(&self.handle, "surface.show", json!({ "page": "share" }));
        }
    }
    /// Keeps the menu of the file manager in step with the devices.
    fn offer(&self) {
        if self.app.demo {
            return;
        }
        let all = if self.wanted() { self.peers() } else { Vec::new() };
        let places: Vec<_> = all.into_iter().map(|p| (p.name, format!("{SEND} {}", p.id))).collect();
        if let Err(e) = self.app.platform.offer_in_menu(&places) {
            eprintln!("menu: {}", e.message);
        }
    }
    fn store(&self, all: Vec<Peer>) -> AppResult<()> {
        let text = serde_json::to_string(&all).map_err(|_| AppError::internal("기기 목록을 저장하지 못했습니다."))?;
        self.app.store().set_setting(PEERS, &text)?;
        let named = |l: &[Peer]| l.iter().map(|p| (p.id.clone(), p.name.clone())).collect::<Vec<_>>();
        let new = named(&all);
        let old = lock(&self.peers).replace(all).map(|l| named(&l));
        if old.as_ref() != Some(&new) {
            self.offer();
        }
        // Side and pressure changes do not change the Explorer menu or the remote desk.
        self.changed();
        Ok(())
    }
    #[cfg(feature = "selftest")]
    pub fn hint(&self, place: std::net::SocketAddr) {
        if let Some(s) = lock(&self.share).clone() {
            s.hint(place);
        }
    }
}

impl Home for Shares {
    fn identify(&self, _peer: &Peer) {
        if !self.app.demo && self.wanted() && !self.app.platform.is_locked() {
            static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
            let mut last = lock(&LAST);
            if last.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
                *last = Some(std::time::Instant::now());
                desktop::displays::identify();
            }
        }
    }
    fn desk(&self, peer: &Peer, offset: Option<(i32, i32)>) -> ol_share::desk::Desk {
        if self.app.demo || self.app.is_paused() || !self.wanted() || self.app.platform.is_locked() {
            return Default::default();
        }
        if let Some((x, y)) = offset.filter(|(x, y)| x.unsigned_abs() <= 500000 && y.unsigned_abs() <= 500000) {
            let _ = self.position(peer, -x, -y);
            #[cfg(target_os = "macos")]
            self.changed();
        }
        ol_share::desk::Desk {
            screens: board::reported(),
            pointer: peer.hands,
            keyboard: peer.hands,
            clipboard: peer.clipboard,
            files: true,
        }
    }
    fn name(&self) -> String {
        #[cfg(feature = "selftest")]
        if let Ok(n) = std::env::var("OL_SHARE_NAME") {
            return n;
        }
        let n = self.app.platform.host_name();
        n.strip_suffix(".local").unwrap_or(&n).to_owned()
    }
    fn system(&self) -> &'static str {
        if cfg!(windows) {
            "Windows"
        } else {
            "macOS"
        }
    }
    fn peers(&self) -> Vec<Peer> {
        let mut known = lock(&self.peers);
        known
            .get_or_insert_with(|| {
                let saved = self.app.store().setting(PEERS).ok().flatten();
                saved.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
            })
            .clone()
    }
    fn save(&self, p: Peer) -> AppResult<()> {
        let mut all = self.peers();
        #[cfg(windows)]
        let first = all.is_empty();
        match all.iter_mut().find(|x| x.key == p.key) {
            Some(x) => *x = p,
            None => all.push(p),
        }
        self.store(all)?;
        #[cfg(windows)]
        if first && !self.app.demo && self.app.store().setting("desk.hint")?.is_none() {
            self.app.store().set_setting("desk.hint", "1")?;
            crate::alarm::say(
                &self.handle,
                crate::alarm::Note {
                    about: crate::alarm::About::Phone,
                    title: "기기를 연결했습니다.".into(),
                    text: "설정에서 화면을 배치하세요.".into(),
                    buttons: vec![("화면 배치", "surface.show", json!({"page":"share"}))],
                    hold: Some(7.),
                    page: "share",
                    #[cfg(windows)]
                    open: None,
                },
            );
        }
        Ok(())
    }
    fn inbox(&self) -> PathBuf {
        let chosen = self.app.store().setting(INBOX).ok().flatten().map(PathBuf::from).filter(|p| p.is_dir());
        let path = self.handle.path();
        chosen.or_else(|| path.download_dir().ok()).or_else(|| path.home_dir().ok()).unwrap_or_else(std::env::temp_dir)
    }
    fn free(&self) -> Option<u64> {
        let inbox = self.inbox();
        self.app.platform.disk(&inbox).ok().map(|(_, free)| free)
    }
    fn accept(&self, peer: &Peer, offer: &Offer) -> bool {
        let title = format!("“{}”에서 보낸 파일 {}개를 받을까요?", peer.name, offer.things);
        let mut lines: Vec<String> = offer.names.iter().map(|n| ol_share::files::safe_name(n)).collect();
        if offer.things > lines.len() {
            lines.push(format!("외 {}개", offer.things - lines.len()));
        }
        crate::ask::confirm(&self.handle, &title, &lines, "받기", &|| !self.wanted()).is_ok()
    }
    fn clip(&self, _: &Peer, clip: Clip) {
        // Held all the while, so that whoever follows the clipboard does not take this for something copied here.
        let mut own = lock(&self.own);
        let done = match clip {
            Clip::Text(t) if t.len() <= LONGEST_TEXT => crate::system_commands::copy(t),
            Clip::Text(_) => return,
            Clip::Picture(p) => self.app.platform.set_clipboard_picture(&p),
        };
        *own = self.app.platform.clipboard_count();
        if let Err(e) = done {
            eprintln!("shared clipboard: {}", e.code.as_str());
        }
    }
    /// The last ones stay: they may be on the clipboard still, or on their way out of it.
    fn clip_room(&self) -> Option<PathBuf> {
        if !self.app.platform.copies_files() {
            return None;
        }
        let base = self.room()?;
        let mut all: Vec<_> = base.read_dir().into_iter().flatten().flatten().map(|e| e.path()).collect();
        // Named by the time they came.
        all.sort();
        let old = all.len().saturating_sub(1);
        for p in all.into_iter().take(old) {
            let _ = std::fs::remove_dir_all(p);
        }
        *lock(&self.arriving) = self.app.platform.clipboard_count();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
        Some(base.join(format!("{now:016}")))
    }
    fn clip_files(&self, _: &Peer, paths: &[PathBuf]) {
        let mut own = lock(&self.own);
        let count = || self.app.platform.clipboard_count();
        // Something was copied here in the meantime: that is newer.
        if *lock(&self.arriving) != count() {
            return;
        }
        if let Err(e) = self.app.platform.set_clipboard_files(paths) {
            eprintln!("shared files: {}", e.code.as_str());
        }
        *own = count();
    }
    fn hands(&self, peer: &Peer) -> AppResult<Box<dyn FnMut(ol_share::Hand) + Send>> {
        far::take(&self.handle, peer, None)
    }
    fn routed(
        &self,
        peer: &Peer,
        exit: Arc<std::sync::atomic::AtomicU64>,
    ) -> AppResult<Box<dyn FnMut(ol_share::Hand) + Send>> {
        far::take(&self.handle, peer, Some(exit))
    }
    fn ended(&self, t: &Transfer) {
        let payload = json!({ "way": t.way, "state": t.state, "peer": t.peer_name, "count": t.count, "name": t.name, "message": t.message });
        self.app.bus.publish("share.ended", None, payload);
        if t.state == "done" && t.way == Way::In {
            self.sign("drop", u32::try_from(t.count).ok());
        } else if t.state == "failed" && !t.clip {
            self.sign("close", None);
        }
    }
    #[cfg(feature = "selftest")]
    fn may_call(&self) -> bool {
        std::env::var_os("OL_SHARE_PORT").is_none()
    }
    fn changed(&self) {
        if self.telling.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(me) = self.me.upgrade() else { return };
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            me.telling.store(false, Ordering::SeqCst);
            me.edges();
            me.app.bus.publish("share.changed", None, me.view());
        });
    }
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Share), allowed_when_paused: false, ..spec };
    let me = handle.state::<Arc<Shares>>().inner().clone();
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ById {
        id: u64,
    }
    let x = me.clone();
    r.register(on(read("share.status")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(x.view())
    });
    let x = me.clone();
    r.register(on(write("share.look")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: bool,
        }
        let on = parse_args::<Args>(args)?.on;
        // It may not have started when the port was taken.
        x.refresh()?;
        x.running()?.look(on);
        Ok(x.view())
    });
    let x = me.clone();
    r.register(on(write("share.pair")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            place: std::net::SocketAddr,
        }
        x.running()?.pair(parse_args::<Args>(args)?.place)?;
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(write("share.answer")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            code: String,
            yes: bool,
        }
        let a: Args = parse_args(args)?;
        x.running()?.answer(&a.code, a.yes)?;
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(write("share.set")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
            clipboard: Option<bool>,
            ask: Option<bool>,
            hands: Option<bool>,
            side: Option<u8>,
            pressure: Option<u8>,
            position: Option<(i32, i32)>,
        }
        let a: Args = parse_args(args)?;
        #[cfg(windows)]
        if a.id == tablet::ID {
            let (i, j) = a.position.ok_or_else(gone)?;
            *lock(&x.pad_at) = (i.clamp(-500000, 500000), j.clamp(-500000, 500000));
            x.changed();
            return Ok(x.view());
        }
        let mut p = x.peers().into_iter().find(|p| p.id == a.id).ok_or_else(gone)?;
        p.clipboard = a.clipboard.unwrap_or(p.clipboard);
        p.ask = a.ask.unwrap_or(p.ask);
        p.hands = a.hands.unwrap_or(p.hands);
        if let Some(side) = a.side {
            if side > 4 {
                return Err(AppError::invalid("다른 컴퓨터가 쓰지 않는 방향을 고르세요."));
            }
            if side != 0 && side != p.side {
                let mut layout = x.board();
                if let Some(g) = layout.remove(&p.id) {
                    let fixed: Vec<_> =
                        layout.values().flat_map(|q| q.desk.screens.iter().map(|b| b.shift(q.x, q.y))).collect();
                    let (dx, dy) = match side {
                        1 => (-30000, 0),
                        2 => (0, -30000),
                        4 => (0, 30000),
                        _ => (30000, 0),
                    };
                    let (i, j) = ol_share::desk::snap(&fixed, &g.desk.screens, dx, dy).ok_or_else(gone)?;
                    if g.known {
                        x.running()?.desk(&p.id, Some((i, j)))?;
                    }
                    x.position(&p, i, j)?;
                }
            }
            if side == 0 {
                x.cancel_turn.fetch_add(1, Ordering::SeqCst);
                if lock(&x.active).as_deref() == Some(&p.id) {
                    desktop::drive::stop()
                }
            }
            p.side = side;
        }
        if let Some(pressure) = a.pressure {
            p.pressure = pressure.clamp(46, 240);
        }
        if let Some((x0, y0)) = a.position {
            let mut layout = x.board();
            let group = layout.remove(&p.id).ok_or_else(gone)?;
            let fixed: Vec<_> =
                layout.values().flat_map(|g| g.desk.screens.iter().map(|b| b.shift(g.x, g.y))).collect();
            let (i, j) =
                ol_share::desk::snap(&fixed, &group.desk.screens, x0.clamp(-500000, 500000), y0.clamp(-500000, 500000))
                    .ok_or_else(gone)?;
            if i.unsigned_abs() > 500000 || j.unsigned_abs() > 500000 {
                return Err(gone());
            }
            if group.known {
                x.running()?.desk(&p.id, Some((i, j)))?;
            }
            x.position(&p, i, j)?;
        }
        let hands = p.hands;
        x.save(p)?;
        // What is no longer allowed ends now.
        if let (false, Some(false), Ok(s)) = (hands, a.hands, x.running()) {
            s.let_go();
        }
        Ok(x.view())
    });
    let x = me.clone();
    r.register(on(write("share.forget")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
        }
        let id = parse_args::<Args>(args)?.id;
        let mut all = x.peers();
        all.retain(|p| p.id != id);
        x.store(all)?;
        // Afterwards, so that it cannot come back in between.
        if let Ok(s) = x.running() {
            s.drop_peer(&id);
        }
        Ok(x.view())
    });
    let (x, h) = (me.clone(), handle.clone());
    r.register(on(write("share.send")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum What {
            /// Chosen in a dialog.
            Pick,
            PickFolder,
            /// Let go over the page.
            Dropped,
            /// What the ring for files holds.
            Held,
            /// What was selected when the search opened.
            Selected,
            /// What is on the clipboard, also where it is not shared.
            Clipboard,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
            what: What,
        }
        let a: Args = parse_args(args)?;
        let paths = match a.what {
            What::Pick => rfd::FileDialog::new().set_title("보낼 파일 선택").pick_files().unwrap_or_default(),
            What::PickFolder => rfd::FileDialog::new().set_title("보낼 폴더 선택").pick_folders().unwrap_or_default(),
            What::Dropped => std::mem::take(&mut *lock(&x.dropped)),
            What::Held => h.state::<Arc<crate::file_commands::Files>>().dropped(),
            What::Selected => match h.state::<crate::system_commands::Picked>().get() {
                ol_core::platform::Selected::Files(f) => f,
                _ => Vec::new(),
            },
            What::Clipboard => {
                let clip = x
                    .copied()
                    .ok_or_else(|| AppError::new(ErrorCode::NotFound, "보낼 수 있는 복사 내용이 없습니다."))?;
                x.running()?.give(&a.id, &clip)?;
                x.sign("copy", None);
                return Ok(json!({ "sent": 1 }));
            }
        };
        if !paths.is_empty() {
            x.send(&a.id, &paths)?;
        }
        Ok(json!({ "sent": paths.len() }))
    });
    let x = me.clone();
    r.register(on(write("share.cancel")), move |_, args| {
        x.running()?.cancel(parse_args::<ById>(args)?.id);
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(write("share.clear")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        x.running()?.clear();
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(write("share.reveal")), move |_, args| {
        let made = x.running()?.made(parse_args::<ById>(args)?.id);
        let path = made.iter().find(|p| p.exists()).cloned();
        x.app
            .platform
            .reveal(&path.ok_or_else(|| AppError::new(ErrorCode::NotFound, "파일이 옮겨졌거나 없어졌습니다."))?)?;
        Ok(Value::Null)
    });
    // The mouse and the keyboard here go to another computer, or those of another one stop being used here.
    {
        let (x, h) = (me.clone(), handle.clone());
        #[cfg(windows)]
        let pads = me.clone();
        let identify = me.clone();
        r.register(on(write("share.identify")), move |_, args| {
            parse_args::<NoArgs>(args)?;
            if identify.app.demo || !identify.wanted() || identify.app.platform.is_locked() {
                return Err(gone());
            }
            let share = identify.running()?;
            desktop::displays::identify();
            for (id, g) in identify.board() {
                if g.known && !id.is_empty() && id != tablet::ID {
                    let service = share.clone();
                    std::thread::spawn(move || {
                        let _ = service.identify(&id);
                    });
                }
            }
            Ok(Value::Null)
        });
        #[cfg(windows)]
        r.register(on(write("share.tablet")), move |_, args| {
            pads.tablet_set(parse_args(args)?)?;
            Ok(pads.view())
        });
        r.register(on(write("share.drive")), move |_, args| {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                id: String,
            }
            let id = parse_args::<Args>(args)?.id;
            #[cfg(windows)]
            if id == tablet::ID {
                x.drive_tablet(3, 32768)?;
                return Ok(Value::Null);
            }
            let p = x.peers().into_iter().find(|p| p.id == id).ok_or_else(gone)?;
            if !x.board().get(&id).is_some_and(|g| {
                if g.known {
                    g.desk.pointer && g.desk.keyboard
                } else {
                    p.system == "Windows"
                }
            }) {
                return Err(AppError::invalid("이 기기는 아직 조작을 지원하지 않습니다."));
            }
            if x.app.demo || x.app.platform.is_locked() || x.running()?.receiving_input() || !x.wanted() {
                return Err(gone());
            }
            let service = x.running()?;
            #[cfg(target_os = "macos")]
            let turn = x.cancel_turn.load(Ordering::SeqCst);
            #[cfg(target_os = "macos")]
            desktop::drive::check()?;
            let line = service.reach(&id)?;
            #[cfg(target_os = "macos")]
            if turn != x.cancel_turn.load(Ordering::SeqCst) {
                return Err(gone());
            }
            if line.desk && !line.tell(&ol_share::Hand::Land { screen: 0, side: 3, along: 32768 }) {
                return Err(gone());
            }
            if !x.wanted() || service.receiving_input() || !x.peers().iter().any(|q| q.key == p.key) {
                return Err(gone());
            }
            far::begin(&h, &p, line)?;
            Ok(Value::Null)
        });
        let x = me.clone();
        r.register(on(write("share.let_go")), move |_, args| {
            parse_args::<NoArgs>(args)?;
            x.cancel_turn.fetch_add(1, Ordering::SeqCst);
            if lock(&x.active).is_some() {
                desktop::drive::stop();
            }
            x.running()?.let_go();
            Ok(Value::Null)
        });
    }
    let x = me;
    r.register(on(write("share.inbox")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if let Some(d) =
            rfd::FileDialog::new().set_title("받은 파일을 저장할 폴더 선택").set_directory(x.inbox()).pick_folder()
        {
            check(&d)?;
            x.app.store().set_setting(INBOX, &d.to_string_lossy())?;
        }
        Ok(x.view())
    });
}
/// The mouse and the keyboard of one computer at another.
fn available(locked: bool, paused: bool, enabled: bool) -> bool {
    !locked && !paused && enabled
}

#[cfg(test)]
mod safety {
    use super::available;
    #[test]
    fn lock_returns_control() {
        assert!(!available(true, false, true))
    }
    #[test]
    fn pause_returns_control() {
        assert!(!available(false, true, true))
    }
    #[test]
    fn disabling_share_returns_control() {
        assert!(!available(false, false, false))
    }
}
mod far {
    use super::*;
    use crate::alarm::{self, About, Note};
    #[cfg(windows)]
    use desktop::drive::To;
    use desktop::drive::{self, far::Hands, keys::Say, keys::Whose, Far, Out};
    use ol_share::{Hand, Reach};

    struct Line {
        input: Reach,
        owner: std::sync::Weak<Shares>,
        key: Vec<u8>,
        #[cfg(target_os = "macos")]
        turn: u64,
    }
    impl Drop for Line {
        fn drop(&mut self) {
            if let Some(owner) = self.owner.upgrade() {
                #[cfg(windows)]
                let turn = owner.cancel_turn.load(Ordering::SeqCst);
                #[cfg(target_os = "macos")]
                let turn = self.turn;
                let last = lock(&owner.active).take();
                owner.changed();
                if let (Some(from), Some((index, side, along))) = (last, self.input.exit()) {
                    std::thread::spawn(move || {
                        for _ in 0..50 {
                            if !drive::is_on() {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        if drive::is_on()
                            || owner.cancel_turn.load(Ordering::SeqCst) != turn
                            || !owner.wanted()
                            || owner.app.is_paused()
                            || owner.app.platform.is_locked()
                            || lock(&owner.active).is_some()
                        {
                            return;
                        }
                        let layout = owner.board();
                        // Losing the peer or disabling its edge cancels a queued handoff.
                        if !owner.peers().iter().any(|p| p.id == from && p.side != 0) {
                            return;
                        }
                        let Some((id, screen, entry)) = board::next(&layout, &from, index, side, along) else { return };
                        if !id.is_empty()
                            && id != tablet::ID
                            && !owner.peers().iter().any(|p| p.id == id && p.side != 0)
                        {
                            return;
                        }
                        if id.is_empty() {
                            let _ = land(&mut desktop::push::ReturnEdge::default(), screen, side, entry);
                        } else if id == tablet::ID {
                            #[cfg(windows)]
                            let _ = owner.drive_tablet(side, entry);
                        } else if let Some(peer) = owner.peers().into_iter().find(|p| p.id == id) {
                            let Ok(s) = owner.running() else { return };
                            let Ok(line) = s.reach(&id) else { return };
                            if !s.status().linked.contains(&id) {
                                return;
                            }
                            if line.desk
                                && owner.cancel_turn.load(Ordering::SeqCst) == turn
                                && line.tell(&Hand::Land { screen, side, along: entry })
                            {
                                let _ = begin(&owner.handle, &peer, line);
                            }
                        }
                    });
                }
            }
        }
    }
    impl Far for Line {
        /// Reach monitors replies independently of mouse and keyboard traffic.
        fn there(&self) -> bool {
            self.input.connected()
                && self.owner.upgrade().is_some_and(|me| {
                    !me.app.platform.is_locked()
                        && me.wanted()
                        && !me.app.is_paused()
                        && me.peers().iter().any(|p| p.key == self.key)
                })
        }
        fn tell(&self, o: &Out) -> bool {
            self.there()
                && self.input.tell(&match o {
                    Out::Mouse { buttons, dx, dy, wheel } => Hand::Mouse { b: *buttons, x: *dx, y: *dy, w: *wheel },
                    Out::Say(Say::Keys(k)) => Hand::Keys { k: *k },
                    Out::Say(Say::Media(m)) => Hand::Media { m: *m },
                    Out::End => return true,
                })
        }
    }
    pub fn begin(app: &AppHandle, p: &Peer, line: Reach) -> AppResult<()> {
        let whose = if p.system == "Windows" { Whose::Windows } else { Whose::Mac };
        let me = app.state::<Arc<Shares>>();
        {
            if me.app.platform.is_locked() || !me.wanted() || me.running()?.receiving_input() {
                return Err(gone());
            }
            if me.app.is_paused() || !me.peers().iter().any(|q| q.key == p.key && q.id == p.id) {
                return Err(gone());
            }
            let mut active = lock(&me.active);
            if active.is_some() || drive::is_on() {
                return Err(gone());
            }
            *active = Some(p.id.clone());
        }
        me.changed();
        #[cfg(target_os = "macos")]
        return drive::start(
            Box::new(Line {
                input: line,
                owner: me.me.clone(),
                key: p.key.clone(),
                turn: me.cancel_turn.load(Ordering::SeqCst),
            }),
            whose,
        );
        #[cfg(windows)]
        crate::iphone::drive(
            app,
            To::Far(
                Box::new(Line { input: line, owner: app.state::<Arc<Shares>>().me.clone(), key: p.key.clone() }),
                whose,
            ),
            Some(&p.name),
        )
    }

    /// Takes the sign away again when it is over.
    struct Sign(AppHandle);
    impl Drop for Sign {
        fn drop(&mut self) {
            alarm::quiet(&self.0);
        }
    }
    fn land(edge: &mut desktop::push::ReturnEdge, screen: u16, side: u8, along: u16) -> bool {
        board::here().get(usize::from(screen)).is_some_and(|r| {
            edge.arrive_on(
                ol_core::window::Rect::new(r.px.into(), r.py.into(), r.width.into(), r.height.into()),
                side,
                along,
            )
        })
    }
    pub fn take(
        app: &AppHandle,
        p: &Peer,
        exit: Option<Arc<std::sync::atomic::AtomicU64>>,
    ) -> AppResult<Box<dyn FnMut(Hand) + Send>> {
        let a = app.state::<Arc<App>>();
        // Two that use each other would go round in circles.
        if drive::is_on() || a.is_paused() || !p.hands || lock(&app.state::<Arc<Shares>>().active).is_some() {
            return Err(AppError::new(ErrorCode::Conflict, "그 컴퓨터가 지금 다른 기기를 조작하고 있습니다."));
        }
        if a.platform.is_locked() {
            return Err(AppError::new(ErrorCode::Conflict, "그 컴퓨터가 잠겨 있습니다."));
        }
        #[cfg(target_os = "macos")]
        if !app.state::<Arc<Shares>>().wanted() || a.demo {
            return Err(gone());
        }
        #[cfg(target_os = "macos")]
        drive::check()?;
        let note = Note {
            #[cfg(windows)]
            about: About::Phone,
            #[cfg(target_os = "macos")]
            about: About::Trouble,
            #[cfg(windows)]
            title: format!("“{}”에서 이 PC를 조작하고 있습니다.", p.name),
            #[cfg(target_os = "macos")]
            title: format!("“{}”에서 이 Mac을 조작하고 있습니다.", p.name),
            text: "마우스와 키보드를 함께 쓰고 있습니다.".into(),
            buttons: vec![("끝내기", "share.let_go", json!({}))],
            hold: Some(6.0),
            page: "today",
            #[cfg(windows)]
            open: None,
        };
        alarm::say(app, note);
        let sign = Sign(app.clone());
        #[cfg(windows)]
        let mut hands = Hands::default();
        #[cfg(target_os = "macos")]
        let mut hands = Hands::open()?;
        // In a demo both ends are this computer: what comes would go round for ever.
        let paper = a.demo;
        let state = app.state::<Arc<Shares>>().inner().clone();
        let mut edge = desktop::push::ReturnEdge::default();
        let mut mapped = false;
        let local = board::here();
        let mut last_display = std::time::Instant::now();
        let mut finished = false;
        Ok(Box::new(move |h| {
            let _ = &sign;
            if finished {
                return;
            }
            if !available(state.app.platform.is_locked(), state.app.is_paused(), state.wanted()) {
                finished = true;
                if let Ok(s) = state.running() {
                    s.let_go();
                }
                return;
            }
            #[cfg(target_os = "macos")]
            if !hands.live(matches!(h, Hand::Pulse)) {
                finished = true;
                if let Ok(s) = state.running() {
                    s.let_go();
                }
                return;
            }
            match h {
                Hand::Pulse if mapped && last_display.elapsed() >= Duration::from_millis(500) => {
                    last_display = std::time::Instant::now();
                    if board::here() != local {
                        finished = true;
                        if let Ok(s) = state.running() {
                            s.let_go();
                        }
                    }
                }
                Hand::Pulse => {}
                _ if paper => {}
                Hand::Land { screen, side, along } => {
                    let ok = land(&mut edge, screen, side, along);
                    #[cfg(target_os = "macos")]
                    if ok {
                        hands.landed();
                    }
                    mapped = ok;
                    if !ok {
                        finished = true;
                        if let Ok(s) = state.running() {
                            s.let_go();
                        }
                    }
                }
                Hand::Enter { side, along } => {
                    let arrived = edge.arrive(side, along);
                    #[cfg(target_os = "macos")]
                    if arrived {
                        hands.landed();
                    }
                    if !arrived {
                        finished = true;
                        if let Ok(s) = state.running() {
                            s.let_go();
                        }
                    }
                }
                Hand::Mouse { b, x, y, w } => {
                    if b == 0 && mapped && exit.is_some() {
                        if let Some(((px, py), side, along)) = edge.leaving(x, y) {
                            if let Some(signal) = &exit {
                                if let Some(i) = local.iter().position(|r| (r.px, r.py) == (px, py)) {
                                    signal.store(
                                        (i as u64) << 24 | u64::from(side) << 16 | u64::from(along),
                                        Ordering::SeqCst,
                                    );
                                    finished = true;
                                    return;
                                }
                            }
                        }
                    }
                    if !mapped && b == 0 && edge.back(x, y) {
                        finished = true;
                        if let Ok(s) = state.running() {
                            s.let_go();
                        }
                    } else {
                        hands.mouse(b, x, y, w);
                    }
                }
                Hand::Keys { k } => hands.keys(k),
                Hand::Media { m } => hands.media(m),
            }
        }))
    }
}

/// Files over the settings window. The page knows which device lies under them; it gets to know where they are, not which.
pub fn on_drag(app: &AppHandle, event: &tauri::DragDropEvent) {
    use tauri::DragDropEvent::{Drop, Enter, Leave, Over};
    let shares = app.state::<Arc<Shares>>();
    if !shares.wanted() {
        return;
    }
    let (state, at) = match event {
        Enter { position, .. } | Over { position } => ("over", Some(position)),
        Drop { paths, position } => {
            *lock(&shares.dropped) = paths.clone();
            ("drop", Some(position))
        }
        Leave => ("leave", None),
        _ => return,
    };
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    let at = at.map(|p| p.to_logical::<f64>(scale));
    shares.app.bus.publish("share.drag", None, json!({ "state": state, "x": at.map(|p| p.x), "y": at.map(|p| p.y) }));
}
fn gone() -> AppError {
    AppError::new(ErrorCode::NotFound, "연결된 기기가 아닙니다.")
}
/// Found out now rather than when the first file arrives.
fn check(dir: &Path) -> AppResult<()> {
    tempfile::Builder::new()
        .prefix(".chak-")
        .tempfile_in(dir)
        .map(drop)
        .map_err(|_| AppError::new(ErrorCode::PermissionDenied, "이 폴더에는 저장할 수 없습니다."))
}

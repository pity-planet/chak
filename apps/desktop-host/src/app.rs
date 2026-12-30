//! Shared application state and the router gate. No UI or Tauri types here.

use ol_core::{AppError, AppResult, EventBus, Gate, LedgerEntry, ModuleId, PlatformAdapter};
use ol_storage::Store;
use ol_window::{Layout, Recovery};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

/// Highest development stage whose modules exist in this build.
pub const BUILT_STAGE: u8 = 15;
/// What is on in Windows until the person decides otherwise: the panel at the side and the dial in the upper corner need
/// the first two, the button with the use of the AI the third. Tests and measurements begin with nothing.
const FROM_START: &[ModuleId] = if cfg!(all(windows, not(feature = "selftest"))) {
    &[ModuleId::Window, ModuleId::System, ModuleId::Agent]
} else {
    &[]
};

pub struct App {
    store: Mutex<Store>,
    modules: RwLock<BTreeSet<ModuleId>>,
    paused: AtomicBool,
    pub bus: EventBus,
    pub platform: Arc<dyn PlatformAdapter>,
    pub demo: bool,
    pub perf: bool,
}

impl App {
    pub fn new(store: Store, platform: Arc<dyn PlatformAdapter>, demo: bool, perf: bool) -> AppResult<Self> {
        let mut modules: BTreeSet<_> =
            store.enabled_modules()?.into_iter().filter(|m| m.stage() <= BUILT_STAGE).collect();
        for &m in FROM_START.iter().filter(|_| !perf) {
            if !store.module_decided(m)? {
                modules.insert(m);
            }
        }
        Ok(Self {
            store: Mutex::new(store),
            modules: RwLock::new(modules),
            paused: AtomicBool::new(false),
            bus: EventBus::default(),
            platform,
            demo,
            perf,
        })
    }

    /// Never hold this while calling anything that waits for the main thread.
    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    /// Returns false when the state did not change.
    pub fn set_paused(&self, paused: bool, request_id: Option<&str>) -> bool {
        let changed = self.paused.swap(paused, Ordering::SeqCst) != paused;
        if changed {
            self.bus.publish("app.paused", request_id, json!({ "paused": paused }));
        }
        changed
    }

    pub fn is_enabled(&self, m: ModuleId) -> bool {
        self.modules.read().unwrap_or_else(PoisonError::into_inner).contains(&m)
    }

    pub fn set_module(&self, m: ModuleId, on: bool) -> AppResult<()> {
        self.store().set_module(m, on)?;
        let mut set = self.modules.write().unwrap_or_else(PoisonError::into_inner);
        if on {
            set.insert(m);
        } else {
            set.remove(&m);
        }
        Ok(())
    }
}

/// Window module data kept in the shared database.
pub struct WindowData(pub Arc<App>);

fn encode<T: serde::Serialize>(v: &T) -> AppResult<String> {
    serde_json::to_string(v).map_err(|_| AppError::internal("설정을 저장하지 못했습니다."))
}
/// Rows this version cannot read are skipped, not deleted.
fn decode<T: serde::de::DeserializeOwned>(bodies: Vec<String>) -> Vec<T> {
    bodies.iter().filter_map(|b| serde_json::from_str(b).ok()).collect()
}

impl ol_window::WindowStore for WindowData {
    fn recovery(&self) -> AppResult<Vec<Recovery>> {
        self.0.store().window_recovery().map(decode)
    }
    fn put_recovery(&self, r: &Recovery) -> AppResult<()> {
        self.0.store().put_window_recovery(r.slot, &encode(r)?)
    }
    fn remove_recovery(&self, slot: u32) -> AppResult<()> {
        self.0.store().remove_window_recovery(slot)
    }
    fn layouts(&self) -> AppResult<Vec<Layout>> {
        self.0.store().window_layouts().map(decode)
    }
    fn put_layout(&self, l: &Layout) -> AppResult<()> {
        self.0.store().put_window_layout(&l.id, &l.created_at, &encode(l)?)
    }
    fn remove_layout(&self, id: &str) -> AppResult<bool> {
        self.0.store().remove_window_layout(id)
    }
}

impl App {
    /// Something a phone asked for that is answered without the router: what and how it went, never with what.
    pub fn record_remote(&self, request_id: &str, command: &str, refused: bool, took: std::time::Duration) {
        let entry = LedgerEntry {
            request_id: request_id.to_owned(),
            command: command.to_owned(),
            source: ol_core::Source::Remote,
            outcome: if refused { "PermissionDenied" } else { "ok" },
            duration_ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
        };
        if let Err(e) = self.store().record(&entry) {
            eprintln!("ledger write failed: {}", e.code.as_str());
        }
    }
}

pub struct AppGate(pub Arc<App>);

impl Gate for AppGate {
    fn paused(&self) -> bool {
        self.0.is_paused()
    }
    fn module_enabled(&self, module: ModuleId) -> bool {
        self.0.is_enabled(module)
    }
    fn record(&self, entry: LedgerEntry) {
        // Status reads would drown the log and tell the user nothing.
        if entry.outcome == "ok" && READ_ONLY_NOISE.contains(&entry.command.as_str()) {
            return;
        }
        if let Err(e) = self.0.store().record(&entry) {
            eprintln!("ledger write failed: {}", e.code.as_str());
        }
    }
}

const READ_ONLY_NOISE: &[&str] = &[
    "app.status",
    "capabilities.snapshot",
    "modules.list",
    "hotkeys.list",
    "settings.get",
    "activity.list",
    "diag.painted",
    "window.list",
    "window.foreground",
    "window.preview",
    "window.slots",
    "layout.list",
    "apps.list",
    "apps.icon",
    "dock.get",
    "slide.get",
    "slide.flow",
    "taskbar.get",
    "air.ask",
    "air.tell",
    "note.ask",
    "note.tell",
    "over.list",
    "workflow.list",
    "flow.rules",
    "flow.history",
    "atlas.search",
    "find.status",
    "find.search",
    "space.disk",
    "space.look",
    "space.spare",
    "space.twins",
    "atlas.thumb",
    "recall.status",
    "recall.search",
    "projects.list",
    "projects.suggest",
    "projects.plan",
    "pager.list",
    "weather.get",
    "items.list",
    "focus.today",
    "calc.run",
    "remote.status",
    "share.status",
    "pomodoro.control",
    "timer.view",
    "agent.status",
    "ai.shown",
    "bar.get",
    "media.status",
    "media.heard",
    "media.playlists",
    "ambient.areas",
    "files.current",
    "files.plan",
    "files.describe",
    "jobs.list",
    "control.get",
    "keys.status",
    "selection.context",
    "links.list",
    "apps.recent",
    "touch.tick",
];

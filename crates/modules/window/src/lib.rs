//! Snap, edge slots and layouts for real windows of other apps, on top of any `PlatformAdapter`.
//!
//! Two promises: a window's own geometry is remembered before we first touch it, and a slot is written to the
//! recovery journal before the window moves, so a crash never loses the way back.

use ol_core::window::{display_for, edge_rect, Display, Edge, PlaceReport, PlaceStatus, Preset, Rect, WindowInfo};
use ol_core::{AppError, AppResult, ErrorCode, PlatformAdapter};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub const SLOT_WIDTH: (f64, f64) = (280.0, 960.0);
const SAME: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoldMode {
    Minimize,
    /// Put the window back where it was.
    Return,
}

/// Enough to find a window again after a restart. Titles are not stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recovery {
    pub slot: u32,
    pub app_id: String,
    pub app_name: String,
    pub original: Rect,
    pub was_minimized: bool,
    /// Where we last put it.
    pub placed: Rect,
    #[cfg(windows)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide_over: Option<(String, bool)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutWindow {
    pub app_id: String,
    pub app_name: String,
    /// Which window of that app, in list order.
    pub index: usize,
    pub display_id: String,
    pub on_primary: bool,
    pub bounds: Rect,
    pub minimized: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub windows: Vec<LayoutWindow>,
}

pub trait WindowStore: Send + Sync {
    fn recovery(&self) -> AppResult<Vec<Recovery>>;
    fn put_recovery(&self, r: &Recovery) -> AppResult<()>;
    fn remove_recovery(&self, slot: u32) -> AppResult<()>;
    fn layouts(&self) -> AppResult<Vec<Layout>>;
    fn put_layout(&self, l: &Layout) -> AppResult<()>;
    fn remove_layout(&self, id: &str) -> AppResult<bool>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotState {
    Folded,
    Shown,
    /// The window was closed; the slot stays so the user can see what happened.
    Stale,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub id: u32,
    pub window_id: String,
    pub app_id: String,
    pub app_name: String,
    pub edge: Edge,
    pub width: f64,
    pub fold: FoldMode,
    pub state: SlotState,
    #[serde(skip)]
    original: Rect,
    #[serde(skip)]
    was_minimized: bool,
    #[cfg(windows)]
    #[serde(skip)]
    topmost: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Done,
    Partial,
    Refused,
    AppNotRunning,
    WindowMissing,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemReport {
    pub app_name: String,
    pub outcome: Outcome,
}

/// Geometry before our first change, and where we put the window since.
struct Memory {
    original: Rect,
    placed: Rect,
}

#[derive(Default)]
struct State {
    memory: HashMap<String, Memory>,
    slots: Vec<Slot>,
    last_slot: Option<u32>,
}

pub struct WindowService {
    os: Arc<dyn PlatformAdapter>,
    store: Box<dyn WindowStore>,
    state: Mutex<State>,
    waiting: AtomicBool,
}

fn outcome(s: PlaceStatus) -> Outcome {
    match s {
        PlaceStatus::Exact => Outcome::Done,
        PlaceStatus::Partial => Outcome::Partial,
        PlaceStatus::Refused => Outcome::Refused,
    }
}

impl WindowService {
    pub fn new(os: Arc<dyn PlatformAdapter>, store: Box<dyn WindowStore>) -> Self {
        Self { os, store, state: Mutex::default(), waiting: AtomicBool::new(false) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The given window, or the one the user is working in.
    pub fn resolve(&self, id: Option<&str>) -> AppResult<WindowInfo> {
        match id {
            Some(id) => self.os.window(id),
            None => self
                .os
                .foreground_window()?
                .ok_or_else(|| AppError::new(ErrorCode::NotFound, "옮길 수 있는 창이 없습니다.")),
        }
    }

    fn place(&self, w: &WindowInfo, rect: Rect) -> AppResult<PlaceReport> {
        if w.fullscreen {
            return Err(AppError::new(
                ErrorCode::Conflict,
                "전체 화면에서는 창을 옮길 수 없습니다. 전체 화면을 먼저 해제하세요.",
            ));
        }
        if !w.movable {
            return Err(AppError::unsupported("이 앱은 창의 위치를 바꿀 수 없습니다."));
        }
        let actual = self.os.place_window(&w.id, rect)?;
        Ok(PlaceReport::judge(&w.bounds, rect, actual))
    }

    /// Like `place`, but an app that insists on a larger size is moved so that all of it stays inside `area`.
    fn place_inside(&self, w: &WindowInfo, rect: Rect, area: &Rect) -> AppResult<PlaceReport> {
        let mut report = self.place(w, rect)?;
        if report.status == PlaceStatus::Partial {
            let inside = report.actual.clamped_to(area);
            if inside.distance(&report.actual) > SAME {
                report.actual = self.os.place_window(&w.id, inside)?;
            }
        }
        Ok(report)
    }

    /// Places a window and remembers where the user had it. If the user moved it since, that is the new "before".
    fn place_remembering(&self, w: &WindowInfo, rect: Rect, area: &Rect) -> AppResult<PlaceReport> {
        let report = self.place_inside(w, rect, area)?;
        let mut s = self.state();
        let original = match s.memory.get(&w.id) {
            Some(m) if m.placed.distance(&w.bounds) <= SAME => m.original,
            _ => w.bounds,
        };
        s.memory.insert(w.id.clone(), Memory { original, placed: report.actual });
        Ok(report)
    }

    /// Where `snap` would put the window.
    pub fn target(&self, id: Option<&str>, preset: Preset) -> AppResult<Rect> {
        let w = self.resolve(id)?;
        let displays = self.os.list_displays()?;
        let d =
            display_for(&w.bounds, &displays).ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
        Ok(preset.target(&d.work_area, &w.bounds))
    }

    pub fn snap(&self, id: Option<&str>, preset: Preset) -> AppResult<PlaceReport> {
        let w = self.resolve(id)?;
        let displays = self.os.list_displays()?;
        let d =
            display_for(&w.bounds, &displays).ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
        self.place_remembering(&w, preset.target(&d.work_area, &w.bounds), &d.work_area)
    }

    /// Moves a window to the next display, keeping its relative place.
    pub fn move_to_next_display(&self, id: Option<&str>) -> AppResult<PlaceReport> {
        let w = self.resolve(id)?;
        let displays = self.os.list_displays()?;
        let from =
            display_for(&w.bounds, &displays).ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
        if displays.len() < 2 {
            return Err(AppError::unsupported("연결된 화면이 하나뿐입니다."));
        }
        let at = displays.iter().position(|d| d.id == from.id).unwrap_or(0);
        let to = &displays[(at + 1) % displays.len()];
        let rect = w.bounds.normalized(&from.work_area).denormalized(&to.work_area).clamped_to(&to.work_area);
        self.place_remembering(&w, rect, &to.work_area)
    }

    pub fn restore(&self, id: Option<&str>) -> AppResult<PlaceReport> {
        let w = self.resolve(id)?;
        let original = self
            .state()
            .memory
            .get(&w.id)
            .map(|m| m.original)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "이 창의 원래 위치가 저장되어 있지 않습니다."))?;
        let report = self.place(&w, self.reachable(original)?)?;
        if report.status != PlaceStatus::Refused {
            self.state().memory.remove(&w.id);
        }
        Ok(report)
    }

    /// A remembered place may be on a display that is gone.
    fn reachable(&self, r: Rect) -> AppResult<Rect> {
        let displays = self.os.list_displays()?;
        if displays.iter().any(|d| r.overlap(&d.work_area) > 0.0) {
            return Ok(r);
        }
        Ok(display_for(&r, &displays).map_or(r, |d| r.clamped_to(&d.work_area)))
    }

    // ---- edge slots -------------------------------------------------------------------------------------------

    pub fn slots(&self) -> Vec<Slot> {
        let ids: Vec<_> = self.state().slots.iter().map(|s| (s.id, s.window_id.clone())).collect();
        for (slot, window) in ids {
            if self.os.window(&window).is_err_and(|e| e.code == ErrorCode::NotFound) {
                if let Some(s) = self.state().slots.iter_mut().find(|s| s.id == slot) {
                    s.state = SlotState::Stale;
                }
            }
        }
        self.state().slots.clone()
    }

    fn slot(&self, id: u32) -> AppResult<Slot> {
        self.state()
            .slots
            .iter()
            .find(|s| s.id == id)
            .cloned()
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "옆에 붙인 창을 찾을 수 없습니다."))
    }

    pub fn register_slot(&self, id: Option<&str>, edge: Edge, width: f64, fold: FoldMode) -> AppResult<Slot> {
        if !(SLOT_WIDTH.0..=SLOT_WIDTH.1).contains(&width) {
            return Err(AppError::invalid("사용할 수 없는 창 너비입니다."));
        }
        let w = self.resolve(id)?;
        if w.fullscreen || !w.movable {
            return Err(AppError::unsupported("이 창은 옆에 붙일 수 없습니다."));
        }
        if self.state().slots.iter().any(|s| s.window_id == w.id) {
            return Err(AppError::new(ErrorCode::Conflict, "이미 옆에 붙인 창입니다."));
        }
        // Earlier runs may have left journal entries, so their numbers are taken too.
        let used = self.store.recovery()?.iter().map(|r| r.slot).max().unwrap_or(0);
        let mut s = self.state();
        let next = s.slots.iter().map(|s| s.id).max().unwrap_or(0).max(used) + 1;
        let slot = Slot {
            id: next,
            window_id: w.id,
            app_id: w.app_id,
            app_name: w.app_name,
            edge,
            width,
            fold,
            state: SlotState::Folded,
            original: w.bounds,
            was_minimized: w.minimized,
            #[cfg(windows)]
            topmost: None,
        };
        s.slots.push(slot.clone());
        drop(s);
        // Before anything moves it, so that a crash at any later moment finds the way back.
        self.journal(&slot, slot.original)?;
        Ok(slot)
    }

    fn update(&self, id: u32, state: SlotState) {
        if let Some(s) = self.state().slots.iter_mut().find(|s| s.id == id) {
            s.state = state;
        }
    }

    #[cfg(windows)]
    pub fn remember_topmost(&self, id: u32, on: bool) -> AppResult<()> {
        let mut state = self.state();
        let slot = state
            .slots
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or_else(|| AppError::invalid("옆에 붙인 창을 찾을 수 없습니다."))?;
        slot.topmost = Some(on);
        Ok(())
    }
    fn journal(&self, s: &Slot, placed: Rect) -> AppResult<()> {
        self.store.put_recovery(&Recovery {
            slot: s.id,
            app_id: s.app_id.clone(),
            app_name: s.app_name.clone(),
            original: s.original,
            was_minimized: s.was_minimized,
            placed,
            #[cfg(windows)]
            slide_over: s.topmost.map(|on| (s.window_id.clone(), on)),
        })
    }

    pub fn recall_slot(&self, id: u32) -> AppResult<PlaceReport> {
        let s = self.slot(id)?;
        let w = self.os.window(&s.window_id).inspect_err(|e| {
            if e.code == ErrorCode::NotFound {
                self.update(id, SlotState::Stale);
            }
        })?;
        let displays = self.os.list_displays()?;
        let d =
            display_for(&w.bounds, &displays).ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
        let target = edge_rect(&d.work_area, s.edge, s.width);
        self.journal(&s, target)?;
        let report = self.place_inside(&w, target, &d.work_area)?;
        self.journal(&s, report.actual)?;
        self.os.activate_window(&w.id)?;
        self.update(id, SlotState::Shown);
        self.state().last_slot = Some(id);
        Ok(report)
    }

    /// The app made a new window in place of the one it had.
    pub fn follow(&self, id: u32, window: &str) -> AppResult<()> {
        self.slot(id)?;
        if let Some(s) = self.state().slots.iter_mut().find(|s| s.id == id) {
            window.clone_into(&mut s.window_id);
        }
        Ok(())
    }

    /// Whether windows of an earlier run could not be found yet.
    pub fn is_waiting(&self) -> bool {
        self.waiting.load(Ordering::Relaxed)
    }

    /// Records where the slot's window is going to be, for a caller that moves it itself.
    pub fn note_place(&self, id: u32, placed: Rect) -> AppResult<()> {
        self.journal(&self.slot(id)?, placed)?;
        self.update(id, SlotState::Shown);
        Ok(())
    }

    /// Writes the journal, then puts the slot's window at `rect`, without bringing it forward.
    pub fn place_slot(&self, id: u32, rect: Rect, area: &Rect) -> AppResult<PlaceReport> {
        let s = self.slot(id)?;
        let w = self.os.window(&s.window_id)?;
        self.journal(&s, rect)?;
        let report = self.place_inside(&w, rect, area)?;
        self.journal(&s, report.actual)?;
        self.update(id, SlotState::Shown);
        Ok(report)
    }

    pub fn fold_slot(&self, id: u32) -> AppResult<()> {
        let s = self.slot(id)?;
        match s.fold {
            FoldMode::Minimize => self.os.set_minimized(&s.window_id, true)?,
            FoldMode::Return => {
                let w = self.os.window(&s.window_id)?;
                #[cfg(windows)]
                if let Some(on) = s.topmost {
                    self.os.restore_topmost(&w.id, on)?;
                }
                self.place(&w, self.reachable(s.original)?)?;
            }
        }
        self.update(id, SlotState::Folded);
        Ok(())
    }

    /// One key for attached windows, like pushing a Slide Over app in and out: folds the one in use, otherwise
    /// calls the one used last.
    pub fn toggle_slot(&self) -> AppResult<Slot> {
        let slots: Vec<_> = self.slots().into_iter().filter(|s| s.state != SlotState::Stale).collect();
        let front = self.os.foreground_window()?.map(|w| w.id);
        if let Some(s) = slots.iter().find(|s| s.state == SlotState::Shown && Some(&s.window_id) == front.as_ref()) {
            self.fold_slot(s.id)?;
            return self.slot(s.id);
        }
        let last = self.state().last_slot;
        let s = slots
            .iter()
            .find(|s| Some(s.id) == last)
            .or_else(|| slots.last())
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "옆에 붙인 창이 없습니다."))?;
        self.recall_slot(s.id)?;
        self.slot(s.id)
    }

    /// Puts the window back as it was and forgets the slot. A closed window has nothing to put back.
    pub fn release_slot(&self, id: u32) -> AppResult<()> {
        let s = self.slot(id)?;
        match self.os.window(&s.window_id) {
            Ok(w) => {
                #[cfg(windows)]
                if let Some(on) = s.topmost {
                    self.os.restore_topmost(&w.id, on)?;
                }
                self.place(&w, self.reachable(s.original)?)?;
                self.os.set_minimized(&w.id, s.was_minimized)?;
            }
            Err(e) if e.code == ErrorCode::NotFound => {}
            Err(e) => return Err(e),
        }
        self.store.remove_recovery(id)?;
        self.state().slots.retain(|s| s.id != id);
        Ok(())
    }

    /// For quit, pause and module off. Windows that could not be put back stay in the journal.
    pub fn release_all(&self) -> Vec<ItemReport> {
        let slots = self.state().slots.clone();
        slots
            .into_iter()
            .map(|s| ItemReport {
                outcome: if self.release_slot(s.id).is_ok() { Outcome::Done } else { Outcome::Failed },
                app_name: s.app_name,
            })
            .collect()
    }

    /// Journal entries left by a run that did not end cleanly.
    pub fn pending_recovery(&self) -> AppResult<Vec<Recovery>> {
        let active: Vec<_> = self.state().slots.iter().map(|s| s.id).collect();
        Ok(self.store.recovery()?.into_iter().filter(|r| !active.contains(&r.slot)).collect())
    }

    /// Restores only when exactly one window matches; guessing could move the wrong one.
    pub fn recover(&self) -> AppResult<Vec<ItemReport>> {
        let pending = self.pending_recovery()?;
        if pending.is_empty() {
            return Ok(Vec::new());
        }
        let windows = self.os.list_windows()?;
        let mut out = Vec::new();
        for r in pending {
            // Asking for the app by name also finds what waits on another desktop.
            let ask = || self.os.windows_of(&r.app_id).ok().filter(|l| !l.is_empty());
            let mut named = ask();
            if named.is_none() && self.os.unhide(&r.app_id) {
                // Hidden as a whole when the run ended; its windows are only listed once it is shown.
                for _ in 0..12 {
                    std::thread::sleep(Duration::from_millis(100));
                    named = ask();
                    if named.is_some() {
                        break;
                    }
                }
            }
            let named = named.unwrap_or_else(|| windows.iter().filter(|w| w.app_id == r.app_id).cloned().collect());
            // The run may have ended with the card out, and the app on every desktop because of it.
            if let Some(pid) = named.first().and_then(|w| self.os.owner(&w.id).ok()) {
                self.os.everywhere(pid, false);
            }
            let of_app: Vec<_> = named.iter().collect();
            let mut hits: Vec<_> = of_app.iter().filter(|w| w.bounds.distance(&r.placed) <= SAME).collect();
            if hits.is_empty() && of_app.len() == 1 && of_app[0].minimized {
                hits = of_app.iter().collect();
            }
            if hits.is_empty() {
                // Tucked away past the edge of the screen when the run ended.
                let same_size = |w: &&&WindowInfo| {
                    (w.bounds.w - r.placed.w).abs() <= SAME && (w.bounds.h - r.placed.h).abs() <= SAME
                };
                hits = of_app.iter().filter(|w| same_size(w) && self.out_of_sight(&w.bounds)).collect();
            }
            // A frame in flight may match neither endpoint. Windows IDs include process creation time.
            #[cfg(windows)]
            if let Some((id, on)) = &r.slide_over {
                hits = of_app.iter().filter(|w| &w.id == id).collect();
                if let [w] = hits.as_slice() {
                    if self.os.restore_topmost(&w.id, *on).is_err() {
                        out.push(ItemReport { app_name: r.app_name, outcome: Outcome::Failed });
                        continue;
                    }
                }
            }
            if let [w] = hits.as_slice() {
                let _ = self.os.hide_app(&w.id, false);
            }
            let outcome = match hits.as_slice() {
                [] => Outcome::WindowMissing,
                [w] => self
                    .place(w, self.reachable(r.original)?)
                    .and_then(|p| self.os.set_minimized(&w.id, r.was_minimized).map(|()| outcome(p.status)))
                    .unwrap_or(Outcome::Failed),
                _ => Outcome::Failed,
            };
            // An app that shows no window at all is not running yet or on its way; it is asked again when it comes.
            let later = outcome == Outcome::WindowMissing && of_app.is_empty();
            if matches!(outcome, Outcome::Done | Outcome::Partial | Outcome::WindowMissing) && !later {
                self.store.remove_recovery(r.slot)?;
            }
            out.push(ItemReport { app_name: r.app_name, outcome });
        }
        self.waiting.store(!self.pending_recovery()?.is_empty(), Ordering::Relaxed);
        Ok(out)
    }

    fn out_of_sight(&self, r: &Rect) -> bool {
        self.os.list_displays().is_ok_and(|all| {
            all.iter().all(|d| {
                let (a, w) = (&d.frame, 3.0);
                r.x >= a.x + a.w - w || r.y >= a.y + a.h - w || r.x + r.w <= a.x + w || r.y + r.h <= a.y + w
            })
        })
    }

    // ---- layouts ----------------------------------------------------------------------------------------------

    pub fn layouts(&self) -> AppResult<Vec<Layout>> {
        self.store.layouts()
    }

    pub fn save_layout(&self, id: &str, name: &str) -> AppResult<Layout> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 60 {
            return Err(AppError::invalid("이름을 60자 이내로 입력하세요."));
        }
        let windows = self.capture()?;
        let layout = Layout { id: id.into(), name: name.into(), created_at: ol_core::now_rfc3339(), windows };
        self.store.put_layout(&layout)?;
        Ok(layout)
    }

    /// Where the ordinary windows are now, in shares of their display.
    pub fn capture(&self) -> AppResult<Vec<LayoutWindow>> {
        self.capture_with(|_| {})
    }
    pub fn capture_with(&self, mut included: impl FnMut(&WindowInfo)) -> AppResult<Vec<LayoutWindow>> {
        let displays = self.os.list_displays()?;
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut windows = Vec::new();
        for w in self.os.list_windows()? {
            let n = seen.entry(w.app_id.clone()).or_default();
            let index = *n;
            *n += 1;
            let Some(d) = display_for(&w.bounds, &displays) else { continue };
            if w.fullscreen || !w.movable {
                continue;
            }
            included(&w);
            windows.push(LayoutWindow {
                index,
                display_id: d.id.clone(),
                on_primary: d.primary,
                bounds: w.bounds.normalized(&d.work_area),
                minimized: w.minimized,
                app_id: w.app_id,
                app_name: w.app_name,
            });
        }
        if windows.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "저장할 창이 없습니다."));
        }
        Ok(windows)
    }

    pub fn delete_layout(&self, id: &str) -> AppResult<()> {
        if self.store.remove_layout(id)? {
            Ok(())
        } else {
            Err(AppError::new(ErrorCode::NotFound, "창 배치를 찾을 수 없습니다."))
        }
    }

    /// Never starts or quits an app; what could not be placed is reported per window.
    pub fn restore_layout(&self, id: &str, launch: bool) -> AppResult<Vec<ItemReport>> {
        let layout = self
            .store
            .layouts()?
            .into_iter()
            .find(|l| l.id == id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "창 배치를 찾을 수 없습니다."))?;
        if launch {
            self.launch_missing(&layout.windows, std::time::Duration::from_secs(8))?;
        }
        self.restore_windows(layout.windows).map(|(reports, _)| reports)
    }

    /// Opens the apps of a layout that are not running and waits, within reason, until their windows are there.
    fn launch_missing(&self, windows: &[LayoutWindow], patience: std::time::Duration) -> AppResult<()> {
        let there = |all: &[WindowInfo], id: &str| all.iter().any(|w| w.app_id == id);
        let now = self.os.list_windows()?;
        let mut waiting: Vec<&str> = Vec::new();
        for w in windows {
            if !there(&now, &w.app_id) && !waiting.contains(&w.app_id.as_str()) && self.os.launch_app(&w.app_id).is_ok()
            {
                waiting.push(&w.app_id);
            }
        }
        let until = std::time::Instant::now() + patience;
        while !waiting.is_empty() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let now = self.os.list_windows()?;
            waiting.retain(|id| !there(&now, id));
        }
        Ok(())
    }

    /// Also names the windows that were moved, so the caller can offer to take it back.
    pub fn restore_windows(&self, windows: Vec<LayoutWindow>) -> AppResult<(Vec<ItemReport>, Vec<String>)> {
        let displays = self.os.list_displays()?;
        let mut by_app: HashMap<String, Vec<WindowInfo>> = HashMap::new();
        for w in self.os.list_windows()? {
            by_app.entry(w.app_id.clone()).or_default().push(w);
        }
        let (mut out, mut moved) = (Vec::new(), Vec::new());
        for l in windows {
            let outcome = match by_app.get(&l.app_id) {
                None => Outcome::AppNotRunning,
                Some(list) => match list.get(l.index) {
                    None => Outcome::WindowMissing,
                    Some(w) => {
                        let o = self.restore_one(&l, w, &displays).unwrap_or(Outcome::Failed);
                        if matches!(o, Outcome::Done | Outcome::Partial) {
                            moved.push(w.id.clone());
                        }
                        o
                    }
                },
            };
            out.push(ItemReport { app_name: l.app_name, outcome });
        }
        Ok((out, moved))
    }

    fn restore_one(&self, l: &LayoutWindow, w: &WindowInfo, displays: &[Display]) -> AppResult<Outcome> {
        let d = displays
            .iter()
            .find(|d| d.id == l.display_id)
            .or_else(|| displays.iter().find(|d| d.primary))
            .ok_or_else(|| AppError::internal("연결된 화면을 찾지 못했습니다."))?;
        if l.minimized {
            self.os.set_minimized(&w.id, true)?;
            return Ok(Outcome::Done);
        }
        let report = {
            let rect = l.bounds.denormalized(&d.work_area).clamped_to(&d.work_area);
            self.place_remembering(w, rect, &d.work_area)?
        };
        Ok(outcome(report.status))
    }
}

#[cfg(test)]
mod tests;

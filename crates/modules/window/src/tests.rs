use super::*;
use ol_core::CapabilityInfo;

/// In-memory desktop. Test double only; it proves the service logic, not any OS behaviour.
#[derive(Default)]
struct Fake {
    windows: Mutex<Vec<WindowInfo>>,
    displays: Mutex<Vec<Display>>,
    min_width: Mutex<f64>,
    log: Mutex<Vec<String>>,
    /// Windows of an app that is hidden as a whole: the system lists them nowhere.
    hidden: Mutex<Vec<WindowInfo>>,
}

struct Handle(Arc<Fake>);

impl Fake {
    fn with<T>(&self, id: &str, f: impl FnOnce(&mut WindowInfo) -> T) -> AppResult<T> {
        let mut w = self.windows.lock().unwrap();
        w.iter_mut().find(|w| w.id == id).map(f).ok_or_else(|| AppError::new(ErrorCode::NotFound, "x"))
    }
}

impl PlatformAdapter for Handle {
    fn os_name(&self) -> &'static str {
        "test"
    }
    fn capabilities(&self) -> Vec<CapabilityInfo> {
        Vec::new()
    }
    fn list_displays(&self) -> AppResult<Vec<Display>> {
        Ok(self.0.displays.lock().unwrap().clone())
    }
    fn list_windows(&self) -> AppResult<Vec<WindowInfo>> {
        Ok(self.0.windows.lock().unwrap().clone())
    }
    fn foreground_window(&self) -> AppResult<Option<WindowInfo>> {
        Ok(self.0.windows.lock().unwrap().iter().find(|w| w.focused).cloned())
    }
    fn window(&self, id: &str) -> AppResult<WindowInfo> {
        self.0.with(id, |w| w.clone())
    }
    fn place_window(&self, id: &str, mut r: Rect) -> AppResult<Rect> {
        r.w = r.w.max(*self.0.min_width.lock().unwrap());
        self.0.with(id, |w| {
            w.bounds = r;
            w.minimized = false;
            r
        })
    }
    fn set_minimized(&self, id: &str, m: bool) -> AppResult<()> {
        self.0.with(id, |w| w.minimized = m)
    }
    fn launch_app(&self, id: &str) -> AppResult<()> {
        // A window appears, as with a real app. "never" is one that opens none.
        self.0.log.lock().unwrap().push(format!("launch {id}"));
        if id != "never" {
            let mut w = window(id, A0);
            w.app_id = id.into();
            self.0.windows.lock().unwrap().push(w);
        }
        Ok(())
    }
    fn windows_of(&self, app_id: &str) -> AppResult<Vec<WindowInfo>> {
        Ok(self.0.windows.lock().unwrap().iter().filter(|w| w.app_id == app_id).cloned().collect())
    }
    fn unhide(&self, app_id: &str) -> bool {
        let shown: Vec<_> = self.0.hidden.lock().unwrap().extract_if(.., |w| w.app_id == app_id).collect();
        let any = !shown.is_empty();
        self.0.windows.lock().unwrap().extend(shown);
        any
    }
    fn activate_window(&self, id: &str) -> AppResult<()> {
        self.0.log.lock().unwrap().push(format!("activate {id}"));
        Ok(())
    }
}

#[derive(Default, Clone)]
struct Memo(Arc<Mutex<(Vec<Recovery>, Vec<Layout>)>>);

impl WindowStore for Memo {
    fn recovery(&self) -> AppResult<Vec<Recovery>> {
        Ok(self.0.lock().unwrap().0.clone())
    }
    fn put_recovery(&self, r: &Recovery) -> AppResult<()> {
        let mut s = self.0.lock().unwrap();
        s.0.retain(|x| x.slot != r.slot);
        s.0.push(r.clone());
        Ok(())
    }
    fn remove_recovery(&self, slot: u32) -> AppResult<()> {
        self.0.lock().unwrap().0.retain(|x| x.slot != slot);
        Ok(())
    }
    fn layouts(&self) -> AppResult<Vec<Layout>> {
        Ok(self.0.lock().unwrap().1.clone())
    }
    fn put_layout(&self, l: &Layout) -> AppResult<()> {
        self.0.lock().unwrap().1.push(l.clone());
        Ok(())
    }
    fn remove_layout(&self, id: &str) -> AppResult<bool> {
        let mut s = self.0.lock().unwrap();
        let before = s.1.len();
        s.1.retain(|l| l.id != id);
        Ok(s.1.len() < before)
    }
}

const A0: Rect = Rect::new(100.0, 100.0, 600.0, 400.0);
const B0: Rect = Rect::new(1400.0, 50.0, 500.0, 500.0);

fn window(id: &str, bounds: Rect) -> WindowInfo {
    WindowInfo {
        id: id.into(),
        app_id: format!("app.{id}"),
        app_name: id.into(),
        title: None,
        bounds,
        display_id: None,
        minimized: false,
        focused: id == "a",
        movable: true,
        resizable: true,
        fullscreen: false,
    }
}

fn display(id: &str, frame: Rect, primary: bool) -> Display {
    Display { id: id.into(), name: id.into(), frame, work_area: frame, scale: 1.0, primary }
}

fn setup() -> (WindowService, Arc<Fake>, Memo) {
    let fake = Arc::new(Fake::default());
    *fake.windows.lock().unwrap() = vec![window("a", A0), window("b", B0)];
    *fake.displays.lock().unwrap() = vec![
        display("main", Rect::new(0.0, 0.0, 1200.0, 800.0), true),
        display("side", Rect::new(1200.0, 0.0, 1000.0, 1000.0), false),
    ];
    let memo = Memo::default();
    (WindowService::new(Arc::new(Handle(fake.clone())), Box::new(memo.clone())), fake, memo)
}

fn bounds(f: &Fake, id: &str) -> Rect {
    f.with(id, |w| w.bounds).unwrap()
}

#[test]
fn several_snaps_then_restore_returns_to_the_users_place() {
    let (s, f, _) = setup();
    assert_eq!(s.snap(None, Preset::LeftHalf).unwrap().status, PlaceStatus::Exact);
    s.snap(None, Preset::TopRight).unwrap();
    s.restore(None).unwrap();
    assert_eq!(bounds(&f, "a"), A0);
    assert_eq!(s.restore(None).unwrap_err().code, ErrorCode::NotFound);
}

#[test]
fn a_move_by_the_user_becomes_the_new_original() {
    let (s, f, _) = setup();
    s.snap(None, Preset::LeftHalf).unwrap();
    let mine = Rect::new(20.0, 30.0, 700.0, 500.0);
    f.with("a", |w| w.bounds = mine).unwrap();
    s.snap(None, Preset::Maximize).unwrap();
    s.restore(None).unwrap();
    assert_eq!(bounds(&f, "a"), mine);
}

#[test]
fn snap_uses_the_display_the_window_is_on() {
    let (s, f, _) = setup();
    s.snap(Some("b"), Preset::LeftHalf).unwrap();
    assert_eq!(bounds(&f, "b"), Rect::new(1200.0, 0.0, 500.0, 1000.0));
    s.move_to_next_display(Some("b")).unwrap();
    assert_eq!(bounds(&f, "b"), Rect::new(0.0, 0.0, 600.0, 800.0));
}

#[test]
fn fullscreen_and_fixed_windows_are_left_alone() {
    let (s, f, _) = setup();
    f.with("a", |w| w.fullscreen = true).unwrap();
    assert_eq!(s.snap(None, Preset::LeftHalf).unwrap_err().code, ErrorCode::Conflict);
    f.with("a", |w| (w.fullscreen, w.movable) = (false, false)).unwrap();
    assert_eq!(s.snap(None, Preset::LeftHalf).unwrap_err().code, ErrorCode::Unsupported);
    assert_eq!(bounds(&f, "a"), A0);
}

#[test]
fn two_slots_recall_fold_and_release_to_the_original() {
    let (s, f, memo) = setup();
    let a = s.register_slot(Some("a"), Edge::Right, 384.0, FoldMode::Minimize).unwrap();
    let b = s.register_slot(Some("b"), Edge::Left, 384.0, FoldMode::Return).unwrap();
    assert_eq!(s.register_slot(Some("a"), Edge::Left, 384.0, FoldMode::Return).unwrap_err().code, ErrorCode::Conflict);
    for _ in 0..2 {
        s.recall_slot(a.id).unwrap();
        assert_eq!(bounds(&f, "a"), Rect::new(816.0, 0.0, 384.0, 800.0));
        s.fold_slot(a.id).unwrap();
        assert!(f.with("a", |w| w.minimized).unwrap());
        s.recall_slot(b.id).unwrap();
        s.fold_slot(b.id).unwrap();
        assert_eq!(bounds(&f, "b"), B0);
    }
    assert_eq!(memo.recovery().unwrap().len(), 2);
    assert!(s.release_all().iter().all(|r| r.outcome == Outcome::Done));
    assert_eq!((bounds(&f, "a"), bounds(&f, "b")), (A0, B0));
    assert!(!f.with("a", |w| w.minimized).unwrap());
    assert!(memo.recovery().unwrap().is_empty() && s.slots().is_empty());
}

#[test]
fn a_wide_minimum_stays_on_screen_and_is_reported() {
    let (s, f, _) = setup();
    *f.min_width.lock().unwrap() = 500.0;
    let a = s.register_slot(None, Edge::Right, 384.0, FoldMode::Return).unwrap();
    assert_eq!(s.recall_slot(a.id).unwrap().status, PlaceStatus::Partial);
    assert_eq!(bounds(&f, "a"), Rect::new(700.0, 0.0, 500.0, 800.0));
    // Found with a real window: a plain snap must not push part of it off the right edge either.
    assert_eq!(s.snap(None, Preset::RightThird).unwrap().status, PlaceStatus::Partial);
    assert_eq!(bounds(&f, "a"), Rect::new(700.0, 0.0, 500.0, 800.0));
}

#[test]
fn closed_window_makes_the_slot_stale_and_releasable() {
    let (s, f, _) = setup();
    let a = s.register_slot(None, Edge::Right, 384.0, FoldMode::Return).unwrap();
    s.recall_slot(a.id).unwrap();
    f.windows.lock().unwrap().retain(|w| w.id != "a");
    assert_eq!(s.slots()[0].state, SlotState::Stale);
    assert_eq!(s.recall_slot(a.id).unwrap_err().code, ErrorCode::NotFound);
    s.release_slot(a.id).unwrap();
}

#[test]
fn a_crash_is_recovered_by_the_next_run() {
    let (s, f, memo) = setup();
    let a = s.register_slot(None, Edge::Right, 384.0, FoldMode::Return).unwrap();
    s.recall_slot(a.id).unwrap();
    drop(s);
    let next = WindowService::new(Arc::new(Handle(f.clone())), Box::new(memo.clone()));
    assert_eq!(next.pending_recovery().unwrap().len(), 1);
    assert_eq!(next.recover().unwrap()[0].outcome, Outcome::Done);
    assert_eq!(bounds(&f, "a"), A0);
    assert!(next.pending_recovery().unwrap().is_empty());
}

#[test]
fn an_app_that_was_hidden_at_the_end_is_shown_and_put_back() {
    let (s, f, memo) = setup();
    let a = s.register_slot(None, Edge::Right, 384.0, FoldMode::Return).unwrap();
    s.recall_slot(a.id).unwrap();
    let pushed_away = f.windows.lock().unwrap().remove(0);
    f.hidden.lock().unwrap().push(pushed_away);
    let next = WindowService::new(Arc::new(Handle(f.clone())), Box::new(memo));
    assert_eq!(next.recover().unwrap()[0].outcome, Outcome::Done);
    assert_eq!(bounds(&f, "a"), A0);
    assert!(!next.is_waiting() && next.pending_recovery().unwrap().is_empty());
}

#[test]
fn an_app_that_does_not_run_yet_is_waited_for() {
    let (s, f, memo) = setup();
    let a = s.register_slot(None, Edge::Right, 384.0, FoldMode::Return).unwrap();
    s.recall_slot(a.id).unwrap();
    let later = f.windows.lock().unwrap().remove(0);
    let next = WindowService::new(Arc::new(Handle(f.clone())), Box::new(memo));
    for _ in 0..2 {
        assert_eq!(next.recover().unwrap()[0].outcome, Outcome::WindowMissing);
        assert!(next.is_waiting(), "the way back is not thrown away");
    }
    f.windows.lock().unwrap().push(later);
    assert_eq!(next.recover().unwrap()[0].outcome, Outcome::Done);
    assert_eq!(bounds(&f, "a"), A0);
    assert!(!next.is_waiting());
}

#[test]
fn a_window_that_was_closed_is_forgotten() {
    let (s, f, memo) = setup();
    let a = s.register_slot(None, Edge::Right, 384.0, FoldMode::Return).unwrap();
    s.recall_slot(a.id).unwrap();
    // The app runs and has another window, somewhere else and of another size.
    f.with("a", |w| w.bounds = Rect::new(300.0, 300.0, 500.0, 200.0)).unwrap();
    let next = WindowService::new(Arc::new(Handle(f.clone())), Box::new(memo));
    assert_eq!(next.recover().unwrap()[0].outcome, Outcome::WindowMissing);
    assert!(!next.is_waiting());
    assert_eq!(bounds(&f, "a").x, 300.0);
}

#[test]
fn a_slot_follows_the_window_an_app_made_anew() {
    let (s, f, _) = setup();
    let a = s.register_slot(None, Edge::Right, 384.0, FoldMode::Return).unwrap();
    s.follow(a.id, "b").unwrap();
    s.release_slot(a.id).unwrap();
    assert_eq!(bounds(&f, "b"), A0);
    assert!(s.follow(99, "b").is_err());
}

#[test]
fn recovery_does_not_guess_between_two_equal_windows() {
    let (s, f, memo) = setup();
    let a = s.register_slot(None, Edge::Right, 384.0, FoldMode::Return).unwrap();
    s.recall_slot(a.id).unwrap();
    let twin = WindowInfo { id: "a2".into(), ..f.with("a", |w| w.clone()).unwrap() };
    f.windows.lock().unwrap().push(twin);
    let next = WindowService::new(Arc::new(Handle(f.clone())), Box::new(memo.clone()));
    assert_eq!(next.recover().unwrap()[0].outcome, Outcome::Failed);
    assert_eq!(next.pending_recovery().unwrap().len(), 1);
}

#[test]
fn layout_restores_across_displays_and_reports_what_is_missing() {
    let (s, f, _) = setup();
    s.save_layout("l1", " 작업 ").unwrap();
    f.with("a", |w| w.bounds = B0).unwrap();
    f.windows.lock().unwrap().retain(|w| w.id != "b");
    let r = s.restore_layout("l1", false).unwrap();
    assert_eq!(r.iter().map(|i| i.outcome.clone()).collect::<Vec<_>>(), [Outcome::Done, Outcome::AppNotRunning]);
    assert!(bounds(&f, "a").distance(&A0) < 1e-6);
    // The second display is gone: its window lands on the primary one, fully visible.
    f.windows.lock().unwrap().push(window("b", A0));
    f.displays.lock().unwrap().truncate(1);
    s.restore_layout("l1", false).unwrap();
    let b = bounds(&f, "b");
    assert_eq!(b.clamped_to(&Rect::new(0.0, 0.0, 1200.0, 800.0)), b);
    s.delete_layout("l1").unwrap();
    assert!(s.restore_layout("l1", false).is_err());
}

#[test]
fn a_layout_can_open_its_missing_apps_first() {
    let (s, f, _) = setup();
    s.save_layout("l1", "작업").unwrap();
    let gone = f.windows.lock().unwrap().iter().find(|w| w.id == "b").unwrap().app_id.clone();
    f.windows.lock().unwrap().retain(|w| w.id != "b");
    let r = s.restore_layout("l1", true).unwrap();
    assert!(r.iter().all(|i| i.outcome == Outcome::Done), "{r:?}");
    let opened: Vec<_> = f.log.lock().unwrap().iter().filter(|l| l.starts_with("launch")).cloned().collect();
    assert_eq!(opened, [format!("launch {gone}")]);
    // One that never shows a window is waited for only so long, and then reported.
    let ghost = LayoutWindow { app_id: "never".into(), ..s.layouts().unwrap()[0].windows[0].clone() };
    let t = std::time::Instant::now();
    s.launch_missing(&[ghost], std::time::Duration::from_millis(300)).unwrap();
    assert!((300..1500).contains(&t.elapsed().as_millis()));
}

#[test]
fn one_key_calls_folds_and_returns_to_the_last_used_window() {
    let (s, f, _) = setup();
    assert_eq!(s.toggle_slot().unwrap_err().code, ErrorCode::NotFound);
    let a = s.register_slot(Some("a"), Edge::Right, 384.0, FoldMode::Minimize).unwrap();
    s.register_slot(Some("b"), Edge::Left, 384.0, FoldMode::Return).unwrap();
    s.recall_slot(a.id).unwrap();
    // "a" has the focus in the fake desktop, so the key folds it, then calls it again.
    let r = s.toggle_slot().unwrap();
    assert_eq!((r.id, r.state), (a.id, SlotState::Folded));
    assert!(f.with("a", |w| w.minimized).unwrap());
    let r = s.toggle_slot().unwrap();
    assert_eq!((r.id, r.state), (a.id, SlotState::Shown));
}

#[test]
fn recovery_distinguishes_a_hidden_edge_from_a_visible_window_on_the_left_display() {
    let (service, fake, _) = setup();
    fake.displays.lock().unwrap().push(display("left", Rect::new(-900.0, -200.0, 900.0, 700.0), false));
    assert!(service.out_of_sight(&Rect::new(-997.0, -100.0, 100.0, 100.0)));
    assert!(!service.out_of_sight(&Rect::new(-996.0, -100.0, 100.0, 100.0)));
    assert!(!service.out_of_sight(&Rect::new(-500.0, -150.0, 100.0, 100.0)));
    assert!(service.out_of_sight(&Rect::new(-500.0, 501.0, 100.0, 100.0)));
}

//! Real-window test driver, compiled only with the `selftest` feature and never into a shipped build.
//! It runs inside the app because the Accessibility grant belongs to the app.
//!
//! `--window-test <result.json> <fixture-frames.json or -> <app id>...`

use ol_core::window::*;
use ol_core::{AppError, AppResult, CapabilityInfo, ErrorCode, PlatformAdapter};
use ol_window::*;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Whether this run only takes pictures. Then the shortcuts, the trackpad, the edges and the volume keys stay with the
/// copy of the app the person uses.
pub fn hands_off() -> bool {
    const LOOK: [&str; 9] = [
        "--over-look",
        "--gallery",
        "--flow-test",
        "--shot-test",
        "--meter-test",
        "--keys-test",
        "--today-test",
        "--find-test",
        "--share-test",
    ];
    std::env::args().any(|a| LOOK.contains(&a.as_str()))
}

/// Hides every window that does not belong to the test apps, so no mistake here can touch the user's windows.
struct Fence {
    os: Arc<dyn PlatformAdapter>,
    apps: Vec<String>,
}
impl Fence {
    fn guard(&self, id: &str) -> AppResult<WindowInfo> {
        self.os.window(id).and_then(|w| {
            if self.apps.contains(&w.app_id) {
                Ok(w)
            } else {
                Err(AppError::invalid("outside the fence"))
            }
        })
    }
}
impl PlatformAdapter for Fence {
    fn os_name(&self) -> &'static str {
        self.os.os_name()
    }
    fn capabilities(&self) -> Vec<CapabilityInfo> {
        self.os.capabilities()
    }
    fn list_displays(&self) -> AppResult<Vec<Display>> {
        self.os.list_displays()
    }
    fn list_windows(&self) -> AppResult<Vec<WindowInfo>> {
        Ok(self.os.list_windows()?.into_iter().filter(|w| self.apps.contains(&w.app_id)).collect())
    }
    fn foreground_window(&self) -> AppResult<Option<WindowInfo>> {
        Ok(self.os.foreground_window()?.filter(|w| self.apps.contains(&w.app_id)))
    }
    fn window(&self, id: &str) -> AppResult<WindowInfo> {
        self.guard(id)
    }
    fn place_window(&self, id: &str, rect: Rect) -> AppResult<Rect> {
        self.guard(id)?;
        self.os.place_window(id, rect)
    }
    fn set_minimized(&self, id: &str, m: bool) -> AppResult<()> {
        self.guard(id)?;
        self.os.set_minimized(id, m)
    }
    fn activate_window(&self, id: &str) -> AppResult<()> {
        self.guard(id)?;
        self.os.activate_window(id)
    }
    fn close_window(&self, id: &str) -> AppResult<()> {
        self.guard(id)?;
        self.os.close_window(id)
    }
}

/// Shared between two service instances to act out a crash and the next start.
#[derive(Default, Clone)]
struct Memory(Arc<Mutex<(Vec<Recovery>, Vec<Layout>)>>);
impl Memory {
    fn with<T>(&self, f: impl FnOnce(&mut (Vec<Recovery>, Vec<Layout>)) -> T) -> AppResult<T> {
        Ok(f(&mut self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)))
    }
}
impl WindowStore for Memory {
    fn recovery(&self) -> AppResult<Vec<Recovery>> {
        self.with(|s| s.0.clone())
    }
    fn put_recovery(&self, r: &Recovery) -> AppResult<()> {
        self.with(|s| {
            s.0.retain(|x| x.slot != r.slot);
            s.0.push(r.clone());
        })
    }
    fn remove_recovery(&self, slot: u32) -> AppResult<()> {
        self.with(|s| s.0.retain(|x| x.slot != slot))
    }
    fn layouts(&self) -> AppResult<Vec<Layout>> {
        self.with(|s| s.1.clone())
    }
    fn put_layout(&self, l: &Layout) -> AppResult<()> {
        self.with(|s| s.1.push(l.clone()))
    }
    fn remove_layout(&self, id: &str) -> AppResult<bool> {
        self.with(|s| {
            let n = s.1.len();
            s.1.retain(|l| l.id != id);
            s.1.len() < n
        })
    }
}

struct Run {
    os: Arc<dyn PlatformAdapter>,
    frames: String,
    results: Vec<Value>,
}

const ALL: &[Preset] = &[
    Preset::LeftHalf,
    Preset::RightHalf,
    Preset::TopHalf,
    Preset::BottomHalf,
    Preset::TopLeft,
    Preset::TopRight,
    Preset::BottomLeft,
    Preset::BottomRight,
    Preset::LeftThird,
    Preset::CenterThird,
    Preset::RightThird,
    Preset::LeftTwoThirds,
    Preset::RightTwoThirds,
    Preset::Center,
    Preset::Maximize,
];

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

impl Run {
    fn check(&mut self, name: String, ok: bool, detail: Value) {
        self.results.push(json!({ "name": name, "ok": ok, "detail": detail }));
    }

    /// What the fixture itself says about one of its windows.
    fn witness(&self, title: &str) -> Option<(Rect, bool)> {
        pause(160);
        let v: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&self.frames).ok()?).ok()?;
        let w = v.into_iter().find(|w| w["title"] == title)?;
        let n = |k: &str| w[k].as_f64();
        Some((Rect::new(n("x")?, n("y")?, n("w")?, n("h")?), w["minimized"].as_bool()?))
    }

    fn agrees(&self, w: &WindowInfo, r: &Rect) -> bool {
        self.frames == "-"
            || w.title.as_deref().and_then(|t| self.witness(t)).is_some_and(|(seen, _)| seen.distance(r) <= 1.0)
    }

    fn all(&mut self) -> AppResult<()> {
        let memory = Memory::default();
        let service = WindowService::new(self.os.clone(), Box::new(memory.clone()));
        let windows = self.os.list_windows()?;
        self.check("list".into(), windows.len() >= 2, json!({ "count": windows.len() }));
        if windows.len() < 2 {
            return Err(AppError::new(ErrorCode::NotFound, "two test windows are needed"));
        }
        for w in &windows {
            let ok = self.agrees(w, &w.bounds);
            self.check(
                format!("bounds match the app: {}", w.app_name),
                ok,
                json!({ "bounds": w.bounds, "resizable": w.resizable, "movable": w.movable }),
            );
        }

        for w in &windows {
            let mut slowest = 0.0f64;
            for &p in ALL {
                let t = Instant::now();
                let r = service.snap(Some(&w.id), p)?;
                slowest = slowest.max(t.elapsed().as_secs_f64() * 1e3);
                let fits = r.actual.w <= r.requested.w + 2.0 && r.actual.h <= r.requested.h + 2.0;
                // Exact, or an honest "partial" from an app with its own size limits.
                let ok =
                    r.status == PlaceStatus::Exact || (r.status == PlaceStatus::Partial && (!fits || !w.resizable));
                let area = display_for(&r.actual, &self.os.list_displays()?).map(|d| d.work_area);
                let ok = ok && area.is_some_and(|a| r.actual.clamped_to(&a).distance(&r.actual) <= 2.0);
                let ok = ok && self.agrees(w, &r.actual);
                self.check(format!("snap {p:?}: {}", w.app_name), ok, json!(r));
            }
            let r = service.restore(Some(&w.id))?;
            let ok = r.actual.distance(&w.bounds) <= 2.0 && self.agrees(w, &w.bounds);
            self.check(format!("restore: {}", w.app_name), ok, json!({ "slowestSnapMs": slowest }));
        }

        // Two real windows as edge slots, twice, then back.
        let pair: Vec<_> = windows.iter().take(2).collect();
        let mut slots = Vec::new();
        for (w, (edge, fold)) in pair.iter().zip([(Edge::Right, FoldMode::Minimize), (Edge::Left, FoldMode::Return)]) {
            slots.push((service.register_slot(Some(&w.id), edge, 384.0, fold)?, *w, fold));
        }
        let areas: Vec<_> = self.os.list_displays()?.into_iter().map(|d| d.work_area).collect();
        for round in 1..=2 {
            for (s, w, fold) in &slots {
                let r = service.recall_slot(s.id)?;
                let inside = areas.iter().any(|a| r.actual.clamped_to(a).distance(&r.actual) <= 2.0);
                self.check(format!("recall {round}: {}", w.app_name), inside && self.agrees(w, &r.actual), json!(r));
                pause(250);
                let front = self.os.foreground_window()?.map(|f| f.id);
                self.check(
                    format!("recall focuses {round}: {}", w.app_name),
                    front.as_ref() == Some(&w.id),
                    json!(front),
                );
                service.fold_slot(s.id)?;
                pause(500);
                let now = self.os.window(&w.id)?;
                let ok = match fold {
                    FoldMode::Minimize => now.minimized,
                    FoldMode::Return => now.bounds.distance(&w.bounds) <= 2.0,
                };
                self.check(format!("fold {round}: {}", w.app_name), ok, json!({ "minimized": now.minimized }));
            }
        }
        let done = service.release_all();
        pause(600);
        for (_, w, _) in &slots {
            let now = self.os.window(&w.id)?;
            let ok = !now.minimized && now.bounds.distance(&w.bounds) <= 2.0 && self.agrees(w, &w.bounds);
            self.check(
                format!("release: {}", w.app_name),
                ok,
                json!({ "now": now.bounds, "before": w.bounds, "report": done }),
            );
        }
        self.check("journal empty after release".into(), memory.recovery()?.is_empty(), Value::Null);

        // Crash: the first service disappears without releasing.
        let w = pair[0];
        let s = service.register_slot(Some(&w.id), Edge::Right, 384.0, FoldMode::Return)?;
        service.recall_slot(s.id)?;
        drop(service);
        let service = WindowService::new(self.os.clone(), Box::new(memory.clone()));
        let r = service.recover()?;
        let now = self.os.window(&w.id)?;
        self.check(
            "recover after a crash".into(),
            now.bounds.distance(&w.bounds) <= 2.0 && service.pending_recovery()?.is_empty(),
            json!(r),
        );

        // Layout of the test windows only: the fence hides all others.
        service.save_layout("t", "test")?;
        for w in &windows {
            service.snap(Some(&w.id), Preset::TopLeft)?;
        }
        let r = service.restore_layout("t", false)?;
        pause(200);
        let mut back = true;
        for w in &windows {
            back &= self.os.window(&w.id)?.bounds.distance(&w.bounds) <= 2.0;
        }
        self.check("layout restore".into(), back && r.iter().all(|i| i.outcome == Outcome::Done), json!(r));

        // Repeated use.
        let mut times: Vec<f64> = Vec::new();
        for i in 0..30 {
            let t = Instant::now();
            service.snap(Some(&w.id), if i % 2 == 0 { Preset::LeftHalf } else { Preset::RightHalf })?;
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
        times.sort_by(f64::total_cmp);
        let r = service.restore(Some(&w.id))?;
        self.check(
            "30 snaps then restore".into(),
            r.actual.distance(&w.bounds) <= 2.0,
            json!({ "p50Ms": times[14], "p95Ms": times[28], "maxMs": times[29] }),
        );

        if self.frames != "-" {
            // Only our own fixture windows are ever closed.
            let s = service.register_slot(Some(&w.id), Edge::Right, 384.0, FoldMode::Return)?;
            self.os.close_window(&w.id)?;
            pause(500);
            let state = service.slots().iter().find(|x| x.id == s.id).map(|x| x.state);
            let refused = service.recall_slot(s.id).err().map(|e| e.code);
            self.check(
                "closed window becomes a stale slot".into(),
                state == Some(SlotState::Stale) && refused == Some(ErrorCode::NotFound),
                json!({ "state": state, "recall": refused }),
            );
            service.release_slot(s.id)?;
        }
        Ok(())
    }
}

/// Goes one desktop over and comes back. `--desktop-test <result.json>`
fn desktop_test(app: &tauri::AppHandle, os: &Arc<dyn PlatformAdapter>) -> bool {
    let Some(out) = std::env::args().skip_while(|a| a != "--desktop-test").nth(1) else { return false };
    let (app, os) = (app.clone(), os.clone());
    std::thread::spawn(move || {
        pause(800);
        let mut log = Vec::new();
        let mut step = |forward: bool| {
            let t = Instant::now();
            let r = os.step_desktop(forward);
            log.push(json!({ "forward": forward, "ok": r.is_ok(), "ms": t.elapsed().as_millis(),
                             "message": r.as_ref().err().map(|e| e.message.clone()) }));
            pause(900);
            r.is_ok()
        };
        // Whichever way there is a neighbour, the last step undoes the first.
        if step(true) {
            step(false);
        } else if step(false) {
            step(true);
        }
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}

/// Puts the only window of one app at a given place, to undo what a test left behind.
/// `--put-back <result.json> <app id> <x> <y> <w> <h>`
fn put_back(app: &tauri::AppHandle, os: &Arc<dyn PlatformAdapter>) -> bool {
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--put-back").skip(1).take(6).collect();
    let [out, id, numbers @ ..] = args.as_slice() else { return false };
    let n: Vec<f64> = numbers.iter().filter_map(|n| n.parse().ok()).collect();
    let [x, y, w, h] = n[..] else { return false };
    let fence = Fence { os: os.clone(), apps: vec![id.clone()] };
    let (app, out) = (app.clone(), out.clone());
    std::thread::spawn(move || {
        pause(500);
        let seen = fence.list_windows();
        let done = match seen.as_deref() {
            Ok([only]) => fence.place_window(&only.id, Rect::new(x, y, w, h)).map_err(|e| e.to_string()),
            other => Err(format!("expected one window, got {:?}", other.map(<[_]>::len))),
        };
        let _ = std::fs::write(
            &out,
            format!("{:#}\n", json!({ "seen": seen.ok(), "placed": done.as_ref().ok(), "error": done.err() })),
        );
        app.exit(0);
    });
    true
}

/// Real apps in Slide Over, through the same commands the UI uses. `--over-test <result.json> <app id> <app id> <front app id>`
/// The first two go into the stack; the third is what the user is working in.
#[cfg(target_os = "macos")]
fn over_test(app: &tauri::AppHandle, os: &Arc<dyn PlatformAdapter>) -> bool {
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--over-test").skip(1).take(4).collect();
    let [out, one, two, front] = args.as_slice() else { return false };
    let (app, os, out) = (app.clone(), os.clone(), out.clone());
    let (one, two, front) = (one.clone(), two.clone(), front.clone());
    std::thread::spawn(move || {
        pause(900);
        let mut log: Vec<Value> = Vec::new();
        let first = |id: &str| os.windows_of(id).ok().and_then(|l| l.into_iter().next());
        let look = |id: &str| first(id).map(|w| json!({ "bounds": w.bounds, "minimized": w.minimized }));
        let before = json!({ "one": look(&one), "two": look(&two) });
        log.push(json!({ "before": before }));
        let shots = std::env::args().skip_while(|a| a != "--shots").nth(1);
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            let t = Instant::now();
            // How long until something is on screen, apart from how long until everything has settled.
            let seen = std::thread::spawn(move || {
                let was = ol_platform_macos::card::is_visible();
                while !was && !ol_platform_macos::card::is_visible() && t.elapsed() < Duration::from_secs(2) {
                    pause(4);
                }
                t.elapsed().as_millis()
            });
            let r = crate::commands::run(&app, &format!("over-test-{n}"), "local-ui", name, args);
            let r = serde_json::to_value(r).unwrap_or_default();
            let ms = t.elapsed().as_millis();
            pause(500);
            if let Some(dir) = &shots {
                // Stays on this Mac, under target/.
                let file = format!("{dir}/{n:02}-{}.jpg", name.replace('.', "-"));
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(["-x", "-t", "jpg", &file]).status();
            }
            log.push(json!({
                "command": name, "args": args_of(&r), "ms": ms, "visibleAfterMs": seen.join().ok(), "card": ol_platform_macos::card::is_visible(),
                "front": os.foreground_window().ok().flatten().map(|w| w.app_id), "one": look(&one), "two": look(&two),
            }));
        };
        run("modules.set", json!({ "id": "window", "enabled": true }));
        run("over.open_app", json!({ "id": one }));
        run("over.toggle", json!({}));
        run("over.toggle", json!({}));
        run("over.open_app", json!({ "id": two }));
        run("over.next", json!({}));
        run("over.next", json!({}));
        // The user goes back to work: the card must stay above.
        if let Some(w) = first(&front) {
            let _ = os.activate_window(&w.id);
        }
        pause(700);
        run("over.list", json!({}));
        // Time for somebody to look at the screen.
        let hold: u64 = std::env::args().skip_while(|a| a != "--hold").nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
        pause(hold * 1000);
        run("over.list", json!({}));
        run("over.toggle", json!({}));
        crate::over::release_all(&app);
        pause(500);
        log.push(json!({ "after": { "one": look(&one), "two": look(&two) } }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
/// `--desk-test <out> <rounds> <apps…>`: the card while the person goes from desktop to desktop. Needs two of them. After
/// every step it is written down whether the window is there and on top, what else can be seen, and which desktop it is.
#[cfg(target_os = "macos")]
fn desk_test(app: &tauri::AppHandle) -> bool {
    use ol_core::PlatformAdapter as _;
    use ol_platform_macos::{probe::shown, spaces, stack};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--desk-test").skip(1).collect();
    let [out, rounds, ids @ ..] = args.as_slice() else { return false };
    let (app, out, ids) = (app.clone(), out.clone(), ids.to_vec());
    let rounds: usize = rounds.parse().unwrap_or(1);
    std::thread::spawn(move || {
        pause(900);
        let own = std::process::id().cast_signed();
        let mac = ol_platform_macos::MacAdapter::default();
        let count = std::sync::atomic::AtomicU32::new(0);
        let run = |name: &str, args: Value| {
            let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            crate::commands::run(&app, &format!("desk-{own}-{n}"), "local-ui", name, args)
                .result
                .err()
                .map(|e| e.message)
        };
        let first = |id: &str| mac.windows_of(id).ok().and_then(|l| l.into_iter().next());
        let seen = |pid: i32| {
            shown(pid)
                .iter()
                .filter(|(l, r, a)| (0..25).contains(l) && *a > 0.02 && r.w > 60.0 && r.h > 60.0)
                .map(|(l, r, _)| json!([l, r.x, r.y, r.w, r.h]))
                .collect::<Vec<_>>()
        };
        run("modules.set", json!({ "id": "window", "enabled": true }));
        let home = stack::desktop_now();
        let mut log = vec![json!({ "home": home })];
        // A program of ours with a window on the other desktop, so that somebody is there already.
        let there = std::env::var("OL_THERE").ok().and_then(|dir| {
            spaces::step(true).ok()?;
            pause(1200);
            let child = std::process::Command::new(format!("{dir}/fixture"))
                .args([&format!("{dir}/frames.json"), "--demo", "--single"])
                .spawn()
                .ok();
            pause(1800);
            let _ = spaces::step(false);
            pause(1500);
            child
        });
        for id in &ids {
            let wrong = run("over.open_app", json!({ "id": id }));
            pause(1700);
            let Some(pid) = first(id).and_then(|w| mac.owner(&w.id).ok()) else {
                log.push(json!({ "app": id, "wrong": wrong, "what": "no window" }));
                continue;
            };
            let mut look = |what: &str, wants_out: bool, wants_home: bool, wrong: Option<String>| {
                let w = first(id);
                let here = w.as_ref().is_some_and(|w| mac.is_here(&w.id));
                log.push(json!({
                    "app": id, "what": what, "wants out": wants_out, "wants home": wants_home, "wrong": wrong,
                    "out": crate::over::is_out(&app), "here": here,
                    "top": w.is_some_and(|w| stack::on_top(pid, &w.bounds)), "picture": ol_platform_macos::card::is_visible(),
                    "at home": stack::desktop_now() == home, "front": ol_platform_macos::probe::front() == Some(pid), "windows": seen(pid), "own": seen(own), "lies on": stack::desktops_of(pid),
                }));
            };
            let step = |forward: bool| spaces::step(forward).err().map(|e| e.message);
            look("put in", true, true, wrong);
            for _ in 0..rounds {
                let e = step(true);
                pause(1700);
                look("went on with it", true, false, e);
                let e = run("over.toggle", json!({}));
                pause(1300);
                look("put away there", false, false, e);
                let e = run("over.toggle", json!({}));
                pause(1500);
                look("called there", true, false, e);
                let e = step(false);
                pause(1700);
                look("came back with it", true, true, e);
                let e = run("over.toggle", json!({}));
                pause(1300);
                look("put away at home", false, true, e);
                let e = step(true);
                pause(1700);
                look("went on without it", false, false, e);
                let e = run("over.toggle", json!({}));
                pause(1500);
                look("called on the other", true, false, e);
                // There and back before anything has settled, and put away in the middle of it.
                let e = step(false);
                pause(250);
                let f = run("over.toggle", json!({}));
                pause(1900);
                look("put away while going back", false, true, e.or(f));
                let e = run("over.toggle", json!({}));
                pause(1500);
                look("called at home", true, true, e);
            }
            let e = run("over.toggle", json!({}));
            pause(1300);
            look("put away at the end", false, true, e);
        }
        crate::over::release_all(&app);
        pause(1200);
        while stack::desktop_now() != home && spaces::step(false).is_ok() {
            pause(1500);
        }
        for id in &ids {
            let pid = first(id).and_then(|w| mac.owner(&w.id).ok()).unwrap_or(0);
            log.push(json!({ "released": id, "at": first(id).map(|w| w.bounds), "lies on": stack::desktops_of(pid) }));
        }
        if let Some(mut c) = there {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}

/// `--full-test <out> <rounds> <host app> <folder of the fixtures or -> <apps…>`: the card over the full screen of another
/// app, called, sent away, taken to the desktop and back, and while the other app grows and shrinks. The fixture is also
/// pressed and written into; in any other app only places and numbers of windows are looked at.
#[cfg(target_os = "macos")]
fn full_test(app: &tauri::AppHandle) -> bool {
    use ol_core::PlatformAdapter as _;
    use ol_platform_macos::{card, probe, spaces, stack};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--full-test").skip(1).collect();
    let [out, rounds, host, frames, ids @ ..] = args.as_slice() else { return false };
    let (app, out, host, frames, ids) = (app.clone(), out.clone(), host.clone(), frames.clone(), ids.to_vec());
    let rounds: usize = rounds.parse().unwrap_or(1);
    std::thread::spawn(move || {
        pause(900);
        let own = std::process::id().cast_signed();
        let mac = ol_platform_macos::MacAdapter::default();
        let count = std::sync::atomic::AtomicU32::new(0);
        let run = |name: &str, args: Value| {
            let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            crate::commands::run(&app, &format!("full-{own}-{n}"), "local-ui", name, args)
                .result
                .err()
                .map(|e| e.message)
        };
        let first = |id: &str| mac.windows_of(id).ok().and_then(|l| l.into_iter().next());
        let seen = |pid: i32| {
            probe::shown(pid)
                .iter()
                .filter(|(l, r, a)| (0..25).contains(l) && *a > 0.02 && r.w > 60.0 && r.h > 60.0)
                .map(|(l, r, _)| json!([l, r.x, r.y, r.w, r.h]))
                .collect::<Vec<_>>()
        };
        let mut log: Vec<Value> = Vec::new();
        let end = |log: Vec<Value>| {
            let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
            app.exit(0);
        };
        run("modules.set", json!({ "id": "window", "enabled": true }));
        let held = ol_platform_macos::actions::held();
        ol_platform_macos::actions::free();
        pause(100);
        log.push(json!({ "held before": held, "held": ol_platform_macos::actions::held() }));
        let home = stack::desktop_now();
        let edge =
            mac.list_displays().ok().and_then(|d| d.into_iter().next()).map_or(1e9, |d| d.frame.x + d.frame.w - 3.0);
        let Some(big) = first(&host).filter(|w| !w.fullscreen) else {
            log.push(json!({ "stopped": "the host has no window of its own" }));
            return end(log);
        };
        let host_pid = mac.owner(&big.id).unwrap_or(0);
        let grow = |on: bool| {
            let _ = mac.activate_window(&big.id);
            pause(400);
            let r = mac.set_full_screen(&big.id, on);
            let start = Instant::now();
            while spaces::is_full() != on && start.elapsed() < Duration::from_secs(6) {
                pause(100);
            }
            pause(1500);
            r.err().map(|e| e.message)
        };
        let to = |full: bool| {
            // The full screen lies to the right of the desktop it came from.
            let start = Instant::now();
            let mut wrong = None;
            while spaces::is_full() != full && start.elapsed() < Duration::from_secs(8) {
                wrong = spaces::step(full).err().map(|e| e.message);
                pause(1300);
            }
            pause(500);
            wrong.filter(|_| spaces::is_full() != full)
        };
        let toggle = || run("over.toggle", json!({}));
        let was = json!(ids.iter().map(|i| first(i).map(|w| w.bounds)).collect::<Vec<_>>());
        log.push(
            json!({ "home": home, "host": big.bounds, "before": was, "grown": grow(true), "full": spaces::is_full() }),
        );
        log.push(json!({ "front at first": probe::front() == Some(host_pid) }));
        for id in &ids {
            let mut hands: Vec<Value> = Vec::new();
            let mut drawn = card::FRAMES.load(std::sync::atomic::Ordering::Relaxed);
            let mut chosen: Option<String> = None;
            let mut look = |what: &str, wants_out: bool, wants_full: bool, wrong: Option<String>| {
                // The one that became the card: another window of the app may be the first one later.
                chosen = chosen.take().or_else(|| first(id).map(|w| w.id));
                let w = chosen.as_ref().and_then(|c| mac.window(c).ok());
                let pid = w.as_ref().and_then(|w| mac.owner(&w.id).ok()).unwrap_or(0);
                let (at, here) = w.as_ref().map_or((None, false), |w| (Some(w.bounds), mac.is_here(&w.id)));
                let on_top = at.and_then(|b| probe::owner_at(b.x + b.w / 2.0, b.y + b.h / 2.0));
                let now = card::FRAMES.load(std::sync::atomic::Ordering::Relaxed);
                log.push(json!({
                    "app": id, "what": what, "wants out": wants_out, "wants full": wants_full, "wrong": wrong,
                    "out": crate::over::is_out(&app), "full": spaces::is_full(), "at home": stack::desktop_now() == home,
                    "picture": card::is_visible(), "new frames": now - drawn, "here": here,
                    "top": if on_top == Some(own) { "ours" } else if on_top == Some(pid) { "app" } else { "other" },
                    "has keys": card::has_keys(), "above": at.is_some_and(|b| stack::on_top(pid, &b)),
                    "front": match probe::front() { Some(p) if p == pid => "app", Some(p) if p == host_pid => "host", Some(p) if p == own => "ours", _ => "other" },
                    "windows": seen(pid).into_iter().filter(|w| at.is_some_and(|b| w[1] == b.x && w[2] == b.y) && at.is_some_and(|b| b.x < edge)).collect::<Vec<_>>(), "own": seen(own), "at": at,
                }));
                drawn = now;
            };
            let e = run("over.open_app", json!({ "id": id }));
            pause(2200);
            look("put in over full screen", true, true, e);
            if frames != "-" {
                let frames = format!("{frames}/{}.json", id.split('.').nth(3).unwrap_or_default());
                let witness = || {
                    let text = std::fs::read_to_string(&frames).unwrap_or_default();
                    let all: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
                    // Any of its windows: which one became the card is not said.
                    (
                        all.first().and_then(|w| w["presses"].as_i64()).unwrap_or(-1),
                        all.iter().filter_map(|w| w["text"].as_str()).collect::<String>(),
                    )
                };
                for n in 1..=rounds.max(2) {
                    let Some(b) = first(id).map(|w| w.bounds) else { break };
                    let before = witness();
                    let _ = card::click(b.x + 80.0, b.y + b.h - 76.0, 1);
                    pause(700);
                    let after = witness();
                    let _ = card::click(b.x + 100.0, b.y + b.h - 122.0, 1);
                    pause(600);
                    // Only while the card has the keys: nothing may be written into the app below.
                    let ours = card::has_keys();
                    probe::type_text("a1", &card::has_keys);
                    pause(600);
                    hands.push(json!({ "pressed": after.0 - before.0, "listens": ours, "typed": witness().1, "wants typed": "a1".repeat(n), "still full": spaces::is_full() }));
                }
                look("after pressing and writing", true, true, None);
            }
            for _ in 0..rounds {
                for stay in [1300, 420, 120] {
                    let e = toggle();
                    pause(1300);
                    look("put away in full screen", false, true, e);
                    let e = toggle();
                    pause(stay);
                    if stay > 1000 {
                        look("called in full screen", true, true, e);
                    }
                }
                pause(1500);
                look("called in a hurry", true, true, None);
                let e = to(false);
                look("to the desktop with it", true, false, e);
                let e = to(true);
                look("back into full screen with it", true, true, e);
                let e = toggle();
                pause(1300);
                look("put away before going", false, true, e);
                let e = to(false);
                look("to the desktop without it", false, false, e);
                let e = toggle();
                pause(1500);
                look("called on the desktop", true, false, e);
                let e = toggle();
                pause(1300);
                look("put away on the desktop", false, false, e);
                let e = to(true);
                look("into full screen without it", false, true, e);
                let e = toggle();
                pause(1500);
                look("called again there", true, true, e);
                let e = grow(false);
                look("the other app got small", true, false, e);
                let e = grow(true);
                look("the other app got large", true, true, e);
            }
            if rounds == 0 {
                let e = to(false);
                look("to the desktop with it", true, false, e);
                let e = to(true);
                look("back into full screen with it", true, true, e);
            }
            let e = toggle();
            pause(1300);
            look("put away at the end", false, true, e);
            log.append(&mut hands);
        }
        // From one app of the stack to the next.
        if ids.len() > 1 {
            let e = toggle();
            pause(1500);
            for _ in 0..ids.len() {
                let e = run("over.next", json!({}));
                pause(1700);
                log.push(json!({ "next": e, "out": crate::over::is_out(&app), "picture": card::is_visible(), "full": spaces::is_full(), "which": run_list(&app) }));
            }
            let _ = e;
        }
        // Let go of while in full screen, which is how it ends when the program is quit there.
        crate::over::release_all(&app);
        pause(1500);
        let left = seen(own);
        let still = spaces::is_full();
        let shrunk = grow(false);
        pause(800);
        log.push(json!({ "released": true, "held": ol_platform_macos::actions::held(), "own": left, "stayed full": still, "shrunk": shrunk, "host": first(&host).map(|w| w.bounds),
            "after": ids.iter().map(|i| first(i).map(|w| w.bounds)).collect::<Vec<_>>(), "at home": stack::desktop_now() == home }));
        end(log);
    });
    true
}

#[cfg(target_os = "macos")]
fn on_main_window(app: &tauri::AppHandle, what: impl Fn(&tauri::WebviewWindow)) -> bool {
    use tauri::Manager as _;
    app.get_webview_window("main").map(|w| what(&w)).is_some()
}

/// `--rim-test <out> <card app> <apps…>`: the card is out as the window itself, and the person presses other windows. For
/// some seconds after each press it is written down whenever the rim, the picture or the window on top changes.
#[cfg(target_os = "macos")]
fn rim_test(app: &tauri::AppHandle) -> bool {
    use ol_core::PlatformAdapter as _;
    use ol_platform_macos::{card, probe, stack};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--rim-test").skip(1).collect();
    let [out, id, others @ ..] = args.as_slice() else { return false };
    let (app, out, id, others) = (app.clone(), out.clone(), id.clone(), others.to_vec());
    std::thread::spawn(move || {
        pause(900);
        let own = std::process::id().cast_signed();
        let mac = ol_platform_macos::MacAdapter::default();
        let count = std::sync::atomic::AtomicU32::new(0);
        let run = |name: &str, args: Value| {
            let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            crate::commands::run(&app, &format!("rim-{own}-{n}"), "local-ui", name, args)
                .result
                .err()
                .map(|e| e.message)
        };
        run("modules.set", json!({ "id": "window", "enabled": true }));
        // On the left, away from what the person may have at the right edge right now.
        run("slide.set", json!({ "edge": "left", "overLeaves": false }));
        for o in std::iter::once(&id).chain(&others) {
            for w in mac.windows_of(o).unwrap_or_default() {
                let _ = mac.place_window(&w.id, Rect::new(150.0, 180.0, 480.0, 380.0));
            }
        }
        let mut log = vec![json!({ "opened": run("over.open_app", json!({ "id": id })) })];
        pause(2500);
        let Some(w) = mac.windows_of(&id).ok().and_then(|l| l.into_iter().next()) else {
            let _ = std::fs::write(&out, "[]");
            return app.exit(0);
        };
        let pid = mac.owner(&w.id).unwrap_or(0);
        let at = w.bounds;
        let watch = |seconds: f64| {
            let (start, mut last, mut rows) = (Instant::now(), None, Vec::new());
            while start.elapsed().as_secs_f64() < seconds {
                let mine = probe::shown(own);
                // The rim reaches further up than the card; it fades in and out.
                let rim = mine.iter().any(|(l, r, a)| *l == 3 && r.y < at.y - 20.0 && r.h > at.h && *a > 0.5);
                let now = (rim, card::is_visible(), stack::on_top(pid, &at));
                if last != Some(now) {
                    rows.push(json!({ "ms": start.elapsed().as_millis(), "rim": now.0, "picture": now.1, "window on top": now.2 }));
                    last = Some(now);
                }
                pause(12);
            }
            rows
        };
        log.push(json!({ "at rest": watch(1.5), "card": at }));
        let back = || {
            if !crate::over::is_out(&app) {
                run("over.toggle", json!({}));
                pause(1500);
            }
        };
        // Each of the windows in turn, twice, at the left end of its title bar where nothing is pressed.
        for round in 0..2 {
            for o in &others {
                for n in 0..mac.windows_of(o).map_or(0, |l| l.len()) {
                    let Some(t) = mac.windows_of(o).ok().and_then(|l| l.into_iter().nth(n)) else { continue };
                    if t.id == w.id {
                        continue;
                    }
                    back();
                    let b = t.bounds;
                    let place =
                        [(b.x + 90.0, b.y + 12.0), (b.x + 30.0, b.y + b.h - 8.0), (b.x + 90.0, b.y + b.h / 2.0)]
                            .into_iter()
                            .find(|p| probe::owner_at(p.0, p.1) == mac.owner(&t.id).ok());
                    match place {
                        Some(p) => drop(card::click(p.0, p.1, 1)),
                        None => drop(mac.activate_window(&t.id)),
                    }
                    log.push(json!({ "round": round, "pressed": o, "window": n, "by hand": place.is_some(), "place": b, "then": watch(4.0) }));
                }
            }
            back();
            // Our own window, which is an ordinary one.
            let _ = crate::shell::show(&app, None);
            pause(1800);
            let shown = on_main_window(&app, |w| {
                let _ = w.set_size(tauri::LogicalSize::new(500.0, 560.0));
                let _ = w.set_position(tauri::LogicalPosition::new(170.0, 50.0));
            });
            pause(1500);
            log.push(
                json!({ "round": round, "pressed": "our own window comes", "by hand": shown, "then": watch(4.0) }),
            );
            // Above the windows the person may have open.
            for n in 0..3 {
                // Any place of it that nothing covers, away from the card.
                let frame = probe::shown(own).into_iter().find(|(l, r, _)| *l == 0 && r.w > 300.0).map(|(_, r, _)| r);
                let place = frame.and_then(|r| {
                    (0..40)
                        .map(|i| (r.x + r.w - 30.0 - f64::from(i % 8) * 40.0, r.y + 12.0 + f64::from(i / 8) * 9.0))
                        .find(|p| p.0 > at.x + at.w + 20.0 && probe::owner_at(p.0, p.1) == Some(own))
                });
                if let Some(p) = place {
                    let _ = card::click(p.0, p.1, 1);
                }
                log.push(json!({ "round": round, "pressed": "our own window", "window": n, "by hand": place.is_some(), "place": frame, "then": watch(3.0), "ours in front": probe::front() == Some(own) }));
            }
            let _ = crate::shell::hide(&app);
            pause(500);
            // The bare desktop, if there is any to be seen.
            let bare = (0..60)
                .map(|i| (20.0 + f64::from(i % 10) * 60.0, 60.0 + f64::from(i / 10) * 110.0))
                .find(|p| probe::shown_at(p.0, p.1) == 0);
            back();
            if let Some(p) = bare {
                let _ = card::click(p.0, p.1, 1);
                log.push(json!({ "round": round, "pressed": "desktop", "then": watch(4.0) }));
            }
        }
        crate::over::release_all(&app);
        pause(1200);
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}

/// `--ghost-apps <out> <rounds> <apps…>`: the same with apps the person has named. Only places and numbers of windows are
/// looked at, never what is in them.
#[cfg(target_os = "macos")]
fn ghost_apps(app: &tauri::AppHandle) -> bool {
    use ol_core::PlatformAdapter as _;
    use ol_platform_macos::probe::shown;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--ghost-apps").skip(1).collect();
    let [out, rounds, ids @ ..] = args.as_slice() else { return false };
    let (app, out, ids) = (app.clone(), out.clone(), ids.to_vec());
    let rounds: usize = rounds.parse().unwrap_or(1);
    std::thread::spawn(move || {
        pause(900);
        let own = std::process::id().cast_signed();
        let mac = ol_platform_macos::MacAdapter::default();
        let count = std::sync::atomic::AtomicU32::new(0);
        let run = |name: &str, args: Value| {
            let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            crate::commands::run(&app, &format!("ghost-{own}-{n}"), "local-ui", name, args)
                .result
                .err()
                .map(|e| e.message)
        };
        let first = |id: &str| mac.windows_of(id).ok().and_then(|l| l.into_iter().next());
        // Large enough to be seen: at the edge of the screen an app may keep a point.
        let seen = |pid: i32| {
            shown(pid)
                .iter()
                .filter(|(l, r, a)| (0..25).contains(l) && *a > 0.02 && r.w > 60.0 && r.h > 60.0)
                .map(|(l, r, _)| json!([l, r.x, r.y, r.w, r.h]))
                .collect::<Vec<_>>()
        };
        run("modules.set", json!({ "id": "window", "enabled": true }));
        let before: Vec<Value> = ids.iter().map(|i| json!(first(i).map(|w| w.bounds))).collect();
        let mut log = vec![json!({ "before": before })];
        let mut pids = Vec::new();
        for id in &ids {
            let wrong = run("over.open_app", json!({ "id": id }));
            pause(1500);
            pids.push(first(id).and_then(|w| mac.owner(&w.id).ok()).unwrap_or(0));
            log.push(json!({ "put in": id, "wrong": wrong }));
        }
        run("over.toggle", json!({}));
        pause(1300);
        for round in 0..rounds {
            for (k, id) in ids.iter().enumerate() {
                for stay in [1100, 420, 120] {
                    let wrong = run("over.open_app", json!({ "id": id }));
                    pause(stay);
                    let out_there = crate::over::is_out(&app);
                    let wrong = wrong.or_else(|| run("over.toggle", json!({})));
                    pause(1300);
                    log.push(json!({ "app": id, "round": round, "stay": stay, "came": out_there, "still out": crate::over::is_out(&app),
                        "wrong": wrong, "own": seen(own), "left": seen(pids[k]) }));
                }
            }
        }
        crate::over::release_all(&app);
        pause(900);
        log.push(json!({ "after": ids.iter().map(|i| json!(first(i).map(|w| w.bounds))).collect::<Vec<_>>() }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}

/// `--ghost-test <out> <app> <app>`: a window goes in and out in every rhythm, also before it has arrived. After each time
/// it is written down what can still be seen, of this program and of the apps.
#[cfg(target_os = "macos")]
fn ghost_test(app: &tauri::AppHandle, os: &Arc<dyn PlatformAdapter>) -> bool {
    use ol_platform_macos::probe::shown;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--ghost-test").skip(1).take(3).collect();
    let [out, one, two] = args.as_slice() else { return false };
    // Each as its name and its process, with a sign between them.
    let parts: Vec<(String, i32)> = [one, two]
        .iter()
        .filter_map(|a| a.split_once('=').and_then(|(i, p)| Some((i.to_owned(), p.parse().ok()?))))
        .collect();
    let (ids, pids): (Vec<String>, Vec<i32>) = parts.into_iter().unzip();
    if ids.len() != 2 {
        return false;
    }
    let (app, os, out) = (app.clone(), os.clone(), out.clone());
    std::thread::spawn(move || {
        pause(900);
        let own = i32::try_from(std::process::id()).unwrap_or(-1);
        let n = std::sync::atomic::AtomicU32::new(0);
        let run = |name: &str, args: Value| {
            let n = n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let r = crate::commands::run(&app, &format!("ghost-{}-{n}", std::process::id()), "local-ui", name, args);
            r.result.err().map(|e| e.message)
        };
        let see = |of: i32| shown(of).iter().map(|(l, r, a)| json!([l, r.x, r.y, r.w, r.h, a])).collect::<Vec<_>>();
        let mut log = vec![json!({ "before": see(own), "apps": pids.iter().map(|p| see(*p)).collect::<Vec<_>>() })];
        run("modules.set", json!({ "id": "window", "enabled": true }));
        for (k, id) in ids.iter().enumerate() {
            run("over.open_app", json!({ "id": id }));
            pause(900);
            run("over.toggle", json!({}));
            pause(1200);
            // The corner of the screen where a window waits, and only that.
            if let Some(f) = os.list_displays().ok().and_then(|d| d.first().map(|d| d.frame)) {
                let corner = format!("-R{},{},{},{}", f.x + f.w - 140.0, f.y + f.h - 120.0, 140, 120);
                let _ = std::process::Command::new("/usr/sbin/screencapture")
                    .args(["-x", &corner, &format!("{out}.corner-{k}.png")])
                    .status();
            }
            log.push(json!({ "app": k, "how": "once", "own": see(own), "apps": pids.iter().map(|p| see(*p)).collect::<Vec<_>>() }));
            for (out_ms, in_ms) in [(900, 40), (900, 120), (900, 260), (60, 60), (150, 400), (320, 100), (500, 30)] {
                run("over.toggle", json!({}));
                pause(out_ms);
                // Both at once, as when a click elsewhere puts it away while the app in front changes.
                let (a, w) = (app.clone(), os.windows_of(&ids[1 - k]).ok().and_then(|l| l.into_iter().next()));
                let o = os.clone();
                let other = std::thread::spawn(move || {
                    pause(in_ms);
                    if let Some(w) = w {
                        let _ = o.activate_window(&w.id);
                    }
                    crate::over::front_changed(&a, ol_platform_macos::probe::front().unwrap_or(0));
                });
                let wrong = run("over.toggle", json!({}));
                let _ = other.join();
                pause(1300);
                log.push(json!({ "app": k, "how": [out_ms, in_ms], "wrong": wrong, "own": see(own), "apps": pids.iter().map(|p| see(*p)).collect::<Vec<_>>(),
                    "is": crate::over::is_out(&app) }));
                if crate::over::is_out(&app) {
                    run("over.toggle", json!({}));
                    pause(1200);
                }
            }
        }
        crate::over::release_all(&app);
        pause(500);
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(target_os = "macos")]
fn args_of(r: &Value) -> Value {
    r.get("error").cloned().or_else(|| r.pointer("/value/items").cloned()).unwrap_or_else(|| r.clone())
}
/// App on the card now.
#[cfg(target_os = "macos")]
fn run_list(app: &tauri::AppHandle) -> Option<String> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let id = format!("over-list-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    let r = serde_json::to_value(crate::commands::run(app, &id, "local-ui", "over.list", json!({}))).ok()?;
    let items = r.pointer("/value/items")?.as_array()?.clone();
    items.iter().find(|i| i["shown"] == true).and_then(|i| i["appName"].as_str().map(str::to_owned))
}

/// Uses the card like a person: clicks, types and pushes it away, above an ordinary window and above a full-screen app.
/// `--over-input-test <result.json> <fixture-frames.json> <front app id>`
#[cfg(target_os = "macos")]
fn over_input_test(app: &tauri::AppHandle, os: &Arc<dyn PlatformAdapter>) -> bool {
    use ol_platform_macos::{card, probe};
    const FIXTURE: &str = "local.operatinglayer.fixture";
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--over-input-test").skip(1).take(3).collect();
    let [out, frames, front] = args.as_slice() else { return false };
    let (app, os, out, frames, front) = (app.clone(), os.clone(), out.clone(), frames.clone(), front.clone());
    std::thread::spawn(move || {
        pause(900);
        let mac = ol_platform_macos::MacAdapter::default();
        let mut log: Vec<Value> = Vec::new();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("over-input-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let free = || {
            os.list_windows()
                .ok()
                .and_then(|l| l.into_iter().find(|w| w.app_id == FIXTURE && w.title.as_deref() == Some("Free")))
        };
        let witness = || {
            let text = std::fs::read_to_string(&frames).unwrap_or_default();
            let all: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
            let w = all.into_iter().find(|w| w["title"] == "Free").unwrap_or_default();
            (w["presses"].as_i64().unwrap_or(-1), w["text"].as_str().unwrap_or_default().to_owned())
        };
        // Windows of another desktop are missing from the list, but a known one still answers.
        let id = free().map(|w| w.id).unwrap_or_default();
        let free = || os.window(&id).ok();
        let in_front = || os.foreground_window().ok().flatten().map(|w| w.app_id);
        let other = || mac.list_windows().ok().and_then(|l| l.into_iter().find(|w| w.app_id == front));
        run("modules.set", json!({ "id": "window", "enabled": true }));
        let before = free().map(|w| w.bounds);
        let attached = run("over.attach", json!({ "id": free().map(|w| w.id) }));
        log.push(json!({ "attach": args_of(&attached), "front": in_front() }));
        for full in [false, true] {
            let Some(o) = other() else { break };
            let _ = mac.activate_window(&o.id);
            pause(500);
            if full {
                if !card::is_visible() {
                    run("over.toggle", json!({}));
                }
                let _ = mac.activate_window(&o.id);
                log.push(json!({ "fullscreen": mac.set_full_screen(&o.id, true).is_ok() }));
                pause(2200);
            }
            let shown = card::is_visible();
            let Some(at) = free().map(|w| w.bounds) else {
                log.push(json!({ "full": full, "error": "fixture window not found" }));
                if full {
                    let _ = mac.set_full_screen(&o.id, false);
                    pause(1800);
                }
                break;
            };
            let (x, bottom) = (at.x, at.y + at.h);
            let start = witness();
            let t = Instant::now();
            let _ = card::click(x + 80.0, bottom - 76.0, 1);
            while witness().0 == start.0 && t.elapsed() < Duration::from_secs(2) {
                pause(5);
            }
            let click_ms = t.elapsed().as_millis();
            let pressed = witness().0 - start.0;
            let front_after = in_front();
            // Back to the other app, so typing starts from the card again.
            let _ = mac.activate_window(&o.id);
            pause(700);
            let above = card::is_visible();
            let _ = card::click(x + 100.0, bottom - 122.0, 1);
            pause(500);
            let to_card = || in_front().as_deref() == Some(FIXTURE);
            probe::type_text("abc 가나", &to_card);
            // The same key positions a person would press for one syllable with the Korean input source.
            probe::press_keys(&[15, 40, 1], &to_card);
            pause(500);
            let typed = witness().1;
            let _ = mac.activate_window(&o.id);
            pause(700);
            if let Some(file) = std::env::args().skip_while(|a| a != "--shots").nth(1) {
                let file = format!("{file}/input-{}.jpg", if full { "full" } else { "normal" });
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(["-x", "-t", "jpg", &file]).status();
            }
            // Push the card away by its handle.
            probe::drag((x + at.w / 2.0, at.y + 6.0), (x + at.w / 2.0 + 140.0, at.y + 6.0));
            pause(700);
            let pushed = !card::is_visible();
            let back = run("over.toggle", json!({}));
            pause(600);
            log.push(json!({
                "full": full, "cardShown": shown, "pressed": pressed, "clickMs": click_ms, "frontAfterClick": front_after,
                "stillFull": mac.foreground_window().ok().flatten().map(|w| w.fullscreen),
                "cardAboveAgain": above, "typed": typed, "pushedAway": pushed,
                "cameBack": back.pointer("/value/items/0/shown"),
            }));
            if !full {
                // The app is in use now, so only the handle is left. A short pull comes back, a long one goes.
                let live = in_front().as_deref() == Some(FIXTURE) && !card::is_visible();
                let grip = (x + at.w / 2.0, at.y + 6.0);
                probe::drag(grip, (grip.0 + 40.0, grip.1));
                pause(900);
                let settled = in_front().as_deref() == Some(FIXTURE) && !card::is_visible();
                probe::drag(grip, (grip.0 + 160.0, grip.1));
                pause(800);
                let gone = !card::is_visible() && in_front().as_deref() != Some(FIXTURE);
                log.push(json!({ "handle": { "live": live, "shortPullStays": settled, "longPullHides": gone, "frontAfter": in_front(), "card": card::is_visible(), "at": free().map(|w| w.bounds) } }));
            }
            if full {
                // An app that lives on another desktop comes here without taking the user out of full screen.
                let _ = mac.activate_window(&o.id);
                pause(300);
                let t = Instant::now();
                let r = run("over.open_app", json!({ "id": "com.apple.calculator" }));
                let ms = t.elapsed().as_millis();
                pause(400);
                let f = os.foreground_window().ok().flatten();
                if let Some(dir) = std::env::args().skip_while(|a| a != "--shots").nth(1) {
                    let file = format!("{dir}/open-from-full.jpg");
                    let _ =
                        std::process::Command::new("/usr/sbin/screencapture").args(["-x", "-t", "jpg", &file]).status();
                }
                log.push(json!({ "openFromFullScreen": args_of(&r), "ms": ms, "card": card::is_visible(),
                                 "stillFull": f.map(|w| w.fullscreen) }));
                // Two apps are in the stack now: a swipe inwards changes them, outwards sends the card away, and the
                // screen edge calls it back.
                let current = || run_list(&app);
                let one = current();
                let at =
                    os.windows_of("com.apple.calculator").ok().and_then(|l| l.into_iter().next()).map(|w| w.bounds);
                let at = at.unwrap_or(Rect::new(x, 100.0, 100.0, 100.0));
                probe::point_at(at.x + at.w / 2.0, at.y + 60.0);
                pause(150);
                // The user has natural scrolling on, which turns the sign of made-up events as well.
                probe::swipe(400);
                pause(1800);
                let two = current();
                probe::swipe(-400);
                pause(900);
                let away = !card::is_visible();
                let edge = os.list_displays().ok().and_then(|d| d.into_iter().next()).map(|d| d.frame).unwrap_or(at);
                probe::point_at(edge.x + edge.w - 60.0, edge.y + edge.h / 2.0);
                pause(200);
                probe::point_at(edge.x + edge.w - 1.0, edge.y + edge.h / 2.0);
                pause(1500);
                log.push(json!({ "swipe": { "first": one, "afterInward": two, "outwardHides": away,
                                            "edgeCalls": card::is_visible() } }));
                probe::point_at(edge.x + edge.w / 2.0, edge.y + edge.h / 2.0);

                let _ = mac.activate_window(&o.id);
                pause(400);
                let _ = mac.set_full_screen(&o.id, false);
                pause(1800);
            }
        }
        crate::over::release_all(&app);
        pause(600);
        log.push(json!({ "restored": free().map(|w| Some(w.bounds) == before), "before": before, "after": free().map(|w| w.bounds) }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
/// Timer to its end, then every agent event heard for some seconds. The hooks go into a pretend settings file.
/// `--progress-test <result.json> <seconds to listen> <folder for pictures>`
fn progress_test(app: &tauri::AppHandle) -> bool {
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--progress-test").skip(1).take(3).collect();
    let [out, seconds, shots] = args.as_slice() else { return false };
    let (app, out, shots) = (app.clone(), out.clone(), shots.clone());
    let seconds: u64 = seconds.parse().unwrap_or(10);
    std::thread::spawn(move || {
        pause(900);
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("progress-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let shot = |name: &str| {
            let _ = std::process::Command::new("/usr/sbin/screencapture")
                .args(["-x", "-t", "jpg", &format!("{shots}/{name}.jpg")])
                .status();
        };
        let mut log = Vec::new();
        for m in ["window", "agent"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        let first = run("agent.connect", json!({ "connected": true }));
        log.push(json!({ "connect": first["value"]["connected"], "error": first["error"] }));
        // Tells the script outside that events may come.
        let _ = std::fs::write(format!("{out}.ready"), "");
        run("timer.start", json!({ "plan": { "kind": "countdown", "seconds": 4 } }));
        pause(1200);
        run("slide.toggle", json!({ "page": "progress" }));
        pause(700);
        shot("timer-running");
        run("slide.toggle", json!({ "page": "progress" }));
        pause(2700);
        log.push(json!({ "timer": run("timer.view", json!({}))["value"], "panelCameByItself": crate::slide::is_visible(&app) }));
        let mut last = String::new();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(seconds) {
            let v = run("agent.status", json!({}));
            let short: Vec<Value> = v["value"]["sessions"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| json!({ "status": s["status"], "app": s["appId"] }))
                .collect();
            let now = json!(short).to_string();
            if now != last {
                log.push(json!({ "atMs": t.elapsed().as_millis(), "sessions": short }));
                last = now;
                if last.contains("waiting") {
                    pause(500);
                    shot("agent-waiting");
                }
            }
            pause(60);
        }
        let end = run("agent.connect", json!({ "connected": false }));
        log.push(json!({ "disconnect": end["value"]["connected"] }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}

/// A phone, played by the client side of the remote module, over a real socket: pairs, reads, controls, is refused.
/// `--remote-test <result.json> <folder for pictures>`
fn remote_test(app: &tauri::AppHandle) -> bool {
    use ol_remote::client::{pair, News, Session};
    use ol_remote::{invite::Invite, Identity};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--remote-test").skip(1).take(2).collect();
    let [out, shots] = args.as_slice() else { return false };
    let (app, out, shots) = (app.clone(), out.clone(), shots.clone());
    std::thread::spawn(move || {
        pause(900);
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("remote-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let shot = |name: &str| {
            #[cfg(not(target_os = "macos"))]
            let _ = (name, &shots);
            // Only our own window: whatever else the user has open is no business of a test.
            #[cfg(target_os = "macos")]
            if let Some(id) = ol_platform_macos::probe::window_of(std::process::id().cast_signed()) {
                let args = ["-x", "-o", "-l", &id.to_string(), &format!("{shots}/{name}.png")].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        let mut log = Vec::new();
        let mut note = |v: Value| log.push(v);
        for m in ["window", "system", "remote"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        run("dock.set", json!({ "ids": ["com.apple.calculator"] }));
        run("remote.revoke_all", json!({}));
        run("surface.show", json!({ "page": "remote" }));
        let on = run("remote.listen", json!({ "on": true }));
        note(json!({ "listening": on["value"]["listening"], "error": on["error"] }));
        let code = run("remote.invite", json!({}));
        // Time for somebody to look at the window.
        let hold: u64 = std::env::args().skip_while(|a| a != "--hold").nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
        pause(1500);
        shot("host");
        pause(hold * 1000);
        let text = code["value"]["text"].as_str().unwrap_or_default().to_owned();
        let result = (|| -> AppResult<()> {
            let mut invite = Invite::decode(&text)?;
            note(json!({ "places": invite.places.len() }));
            // Reaching this computer by its network address would need a permission only a real phone app should ask for.
            invite.places = vec!["127.0.0.1".into()];
            let me = Identity::new()?;
            let (seen, shown) = std::sync::mpsc::channel();
            let phone = {
                let (me, invite) = (me.clone(), invite.clone());
                std::thread::spawn(move || pair(&invite, &me, "시험용 휴대폰", |c| drop(seen.send(c.to_owned()))))
            };
            let on_phone = shown.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            pause(1200);
            shot("asking");
            pause(hold * 1000);
            let asking = run("remote.status", json!({}))["value"]["asking"].clone();
            note(json!({ "sameCode": asking["code"] == json!(on_phone), "name": asking["name"] }));
            run(
                "remote.answer",
                json!({ "allow": true, "code": asking["code"], "scopes": ["status", "control", "launch", "timer"] }),
            );
            let computer = phone.join().map_err(|_| AppError::internal("phone"))??;
            let (tx, news) = std::sync::mpsc::channel();
            let s = Session::connect(&computer, &me, move |e| {
                if let News::Event { kind, payload } = e {
                    let _ = tx.send((kind, payload));
                }
            })?;
            let pings: Vec<f64> = (0..20).filter_map(|_| s.ping().ok()).collect();
            note(json!({ "computer": computer.name, "pingMs": pings.iter().sum::<f64>() / pings.len().max(1) as f64 }));
            let state = s.call("state", json!({}))?;
            let volume = state.pointer("/control/audio/level").and_then(Value::as_f64);
            note(
                json!({ "volume": volume, "locked": state["locked"], "timer": state["timer"]["phase"], "keys": state.as_object().map(serde_json::Map::len) }),
            );
            if let Some(v) = volume {
                let other = if v > 0.5 { v - 0.12 } else { v + 0.12 };
                let t = Instant::now();
                let moved = s.call("control.set", json!({ "target": "volume", "level": other }))?;
                let ms = t.elapsed().as_millis();
                let now = s.call("control.get", json!({}))?.pointer("/audio/level").and_then(Value::as_f64);
                s.call("control.set", json!({ "target": "volume", "level": v }))?;
                let back = s.call("control.get", json!({}))?.pointer("/audio/level").and_then(Value::as_f64);
                note(
                    json!({ "asked": other, "answered": moved["audio"]["level"], "read": now, "restored": back, "ms": ms }),
                );
            }
            s.call("timer.start", json!({ "plan": { "kind": "countdown", "seconds": 300 } }))?;
            let heard = news.recv_timeout(Duration::from_secs(2)).ok();
            let mut kinds: Vec<String> = heard.into_iter().map(|h| h.0).collect();
            while let Ok(h) = news.recv_timeout(Duration::from_millis(200)) {
                kinds.push(h.0);
            }
            note(json!({ "events": kinds, "hostTimer": run("timer.view", json!({}))["value"]["phase"] }));
            s.call("timer.reset", json!({}))?;
            let apps = s.call("launcher.list", json!({}))?;
            let id = apps[0]["id"].clone();
            let opened = s.call("apps.launch", json!({ "id": id })).is_ok();
            pause(900);
            note(
                json!({ "apps": apps.as_array().map(Vec::len), "hasIcon": apps[0]["icon"].is_string(), "opened": opened }),
            );
            let mut refused = serde_json::Map::new();
            for (command, args) in [
                ("apps.launch", json!({ "id": "com.apple.Terminal" })),
                ("media.control", json!({ "action": "next" })),
                ("files.enqueue", json!({})),
                ("app.quit", json!({})),
                ("window.snap", json!({ "id": "mac-1", "preset": "center" })),
                ("control.set", json!({ "target": "volume", "level": 9 })),
            ] {
                let e = s.call(command, args).err().map(|e| e.code.as_str());
                refused.insert(command.to_owned(), json!(e));
            }
            note(json!({ "refused": refused }));
            let device = run("remote.status", json!({}))["value"]["devices"][0]["id"].clone();
            run("remote.scopes", json!({ "id": device, "scopes": ["status"] }));
            let less = s.call("timer.start", json!({ "plan": { "kind": "stopwatch" } })).err().map(|e| e.code.as_str());
            run("app.pause", json!({ "paused": true }));
            pause(300);
            let paused = Session::connect(&computer, &me, |_| {}).is_err();
            run("app.pause", json!({ "paused": false }));
            pause(300);
            let again = Session::connect(&computer, &me, |_| {}).is_ok();
            run("remote.revoke", json!({ "id": device, "scopes": null }));
            let revoked = Session::connect(&computer, &me, |_| {}).is_err();
            note(json!({ "scopeTakenAway": less, "pausedCloses": paused, "resumeOpens": again, "revoked": revoked }));
            Ok(())
        })();
        if let Err(e) = result {
            log.push(json!({ "failed": e.message }));
        }
        run("remote.listen", json!({ "on": false }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}

/// The phone app itself, in a window on this computer, used by hand: `--phone-test <result.json> <folder> <phone app>`
#[cfg(target_os = "macos")]
fn phone_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::{card::click, probe};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--phone-test").skip(1).take(3).collect();
    let [out, dir, program] = args.as_slice() else { return false };
    let (app, out, dir, program) = (app.clone(), out.clone(), dir.clone(), program.clone());
    std::thread::spawn(move || {
        pause(900);
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("phone-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let mut log = Vec::new();
        for m in ["window", "system", "remote", "agent"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        run("dock.set", json!({ "ids": ["com.apple.calculator", "com.apple.Dictionary", "com.apple.finder"] }));
        run("remote.revoke_all", json!({}));
        run("remote.listen", json!({ "on": true }));
        let code = run("remote.invite", json!({}))["value"]["text"].as_str().unwrap_or_default().to_owned();
        // Stays inside this computer.
        let code = match code.rsplit_once('.').and_then(|_| ol_remote::invite::Invite::decode(&code).ok()) {
            Some(mut i) => {
                i.places = vec!["127.0.0.1".into()];
                i.encode()
            }
            None => String::new(),
        };
        let t = Instant::now();
        let child = std::process::Command::new(&program).env("OL_REMOTE_DATA", format!("{dir}/data")).spawn();
        let Ok(mut child) = child else {
            let _ = std::fs::write(&out, "no phone app\n");
            app.exit(1);
            return;
        };
        let pid = child.id().cast_signed();
        let shot = |name: &str| {
            if let Some(id) = probe::window_of(pid) {
                let args = ["-x", "-o", "-l", &id.to_string(), &format!("{dir}/{name}.png")].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        let press = |label: &str| {
            // A button that stays pressed counts as a check box.
            let r = probe::spot(pid, "AXButton", label).or_else(|| probe::spot(pid, "AXCheckBox", label));
            r.is_some_and(|r| {
                let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                let ours = probe::reachable(pid, x, y);
                if ours {
                    let _ = click(x, y, 1);
                    pause(500);
                }
                ours
            })
        };
        let volume = |run: &mut dyn FnMut(&str, Value) -> Value| {
            run("control.get", json!({}))["value"]["audio"]["level"].as_f64()
        };
        pause(1500);
        // At the side, clear of anything the system may be asking in the middle of the screen.
        let right = Rect::new(20.0, 30.0, 390.0, 760.0);
        probe::place(pid, right);
        pause(400);
        if let Some(r) = probe::spot(pid, "AXTextArea", "").filter(|r| probe::reachable(pid, r.x + 20.0, r.y + 20.0)) {
            let _ = click(r.x + r.w / 2.0, r.y + r.h / 2.0, 1);
            pause(300);
            // Asks for the front app each time: the field belongs to the app of the phone.
            probe::type_text(&code, &|| probe::front() == Some(pid));
            pause(200);
            press("연결");
        }
        while run("remote.status", json!({}))["value"]["asking"].is_null() && t.elapsed() < Duration::from_secs(8) {
            pause(50);
        }
        pause(600);
        shot("1-code");
        let code = run("remote.status", json!({}))["value"]["asking"]["code"].clone();
        run(
            "remote.answer",
            json!({ "allow": true, "code": code, "scopes": ["status", "control", "launch", "media", "timer"] }),
        );
        let online = |run: &mut dyn FnMut(&str, Value) -> Value| {
            run("remote.status", json!({}))["value"]["devices"][0]["connected"] == true
        };
        while !online(&mut run) && t.elapsed() < Duration::from_secs(12) {
            pause(50);
        }
        pause(1500);
        shot("2-home");
        log.push(json!({ "online": online(&mut run) }));
        let before = volume(&mut run);
        if let Some(r) = probe::spot(pid, "AXSlider", "음량") {
            // Pushes the right half of the screen upwards.
            let (x, y) = (r.x + r.w / 2.0, r.y + r.h * 0.45);
            if probe::reachable(pid, x, y) {
                probe::drag((x, y), (x, y - 60.0));
            }
            pause(700);
            shot("3-wheel");
        }
        let after = volume(&mut run);
        if let Some(v) = before {
            run("control.set", json!({ "target": "volume", "level": v }));
        }
        log.push(json!({ "volumeBefore": before, "afterWheel": after, "restored": volume(&mut run) }));
        press("상태");
        let started = press("시작");
        pause(300);
        log.push(json!({ "timerButton": started, "hostTimer": run("timer.view", json!({}))["value"]["phase"] }));
        shot("4-timer");
        run("timer.pause", json!({}));
        pause(500);
        log.push(json!({ "pausedOnHostShowsOnPhone": probe::spot(pid, "AXButton", "계속").is_some() }));
        log.push(json!({ "edit": press("편집") && probe::spot(pid, "AXCheckBox", "완료").is_some() }));
        shot("5-edit");
        press("완료");
        press("앱");
        shot("5b-open");
        let opened = press("계산기 열기");
        pause(900);
        log.push(json!({ "appButton": opened, "front": ol_core::PlatformAdapter::foreground_window(&ol_platform_macos::MacAdapter::default()).ok().flatten().map(|w| w.app_id) }));
        press("상태");
        probe::place(pid, Rect::new(470.0, 390.0, 800.0, 390.0));
        pause(700);
        shot("6-landscape");
        probe::place(pid, right);
        run("remote.listen", json!({ "on": false }));
        pause(1200);
        shot("7-offline");
        log.push(json!({ "offlineShown": probe::spot(pid, "AXButton", "연결 안 됨").is_some() }));
        run("remote.listen", json!({ "on": true }));
        let t = Instant::now();
        while !online(&mut run) && t.elapsed() < Duration::from_secs(8) {
            pause(50);
        }
        log.push(json!({ "backByItself": online(&mut run), "afterMs": t.elapsed().as_millis() }));
        run("timer.reset", json!({}));
        run("remote.revoke_all", json!({}));
        pause(1500);
        shot("8-refused");
        log.push(json!({ "refusedShown": probe::spot(pid, "AXButton", "코드로 다시 연결").is_some() }));
        let _ = child.kill();
        let _ = child.wait();
        run("remote.listen", json!({ "on": false }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn phone_test(_: &tauri::AppHandle) -> bool {
    false
}

/// The "today" page with real data, the pause before an app, and time in apps. `--focus-test <result.json> <folder>`
#[cfg(target_os = "macos")]
fn focus_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::probe;
    const CALC: &str = "com.apple.calculator";
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--focus-test").skip(1).take(3).collect();
    let [out, dir, today] = args.as_slice() else { return false };
    let (app, out, dir, today) = (app.clone(), out.clone(), dir.clone(), today.clone());
    std::thread::spawn(move || {
        pause(900);
        let mac = ol_platform_macos::MacAdapter::default();
        let mut n = 0;
        let stamp = Instant::now().elapsed().as_nanos() as u64 ^ u64::from(std::process::id());
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("focus-{stamp}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let shot = |name: &str| {
            if let Some(id) = probe::window_of(std::process::id().cast_signed()) {
                let args = ["-x", "-o", "-l", &id.to_string(), &format!("{dir}/{name}.png")].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        let front = || ol_core::PlatformAdapter::foreground_window(&mac).ok().flatten().map(|w| w.app_id);
        let mut log = Vec::new();
        for m in ["window", "focus"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        for kind in ["note", "check", "habit", "day"] {
            let old = run("items.list", json!({ "kind": kind, "today": today, "query": null }));
            for i in old["value"].as_array().into_iter().flatten() {
                run("items.delete", json!({ "id": i["id"] }));
            }
        }
        run("items.put", json!({ "kind": "note", "id": null, "body": { "text": "회의 준비\n자료 두 부 출력" } }));
        let second = run("items.put", json!({ "kind": "note", "id": null, "body": { "text": "장보기 목록" } }));
        let hits = run("items.list", json!({ "kind": "note", "today": today, "query": "ㅎㅇ" }));
        run("items.delete", json!({ "id": second["value"] }));
        let after = run("items.list", json!({ "kind": "note", "today": today, "query": null }))["value"]
            .as_array()
            .map(Vec::len);
        run("items.restore", json!({ "id": second["value"] }));
        let back = run("items.list", json!({ "kind": "note", "today": today, "query": null }))["value"]
            .as_array()
            .map(Vec::len);
        log.push(json!({ "chosungHits": hits["value"].as_array().map(Vec::len), "afterDelete": after, "afterRestore": back }));
        for (t, d) in [("우유 사기", false), ("보고서 보내기", true)] {
            run("items.put", json!({ "kind": "check", "id": null, "body": { "title": t, "done": d } }));
        }
        run(
            "items.put",
            json!({ "kind": "habit", "id": null, "body": { "title": "30분 걷기", "weekdays": [true, true, true, true, true, true, true], "done": [today] } }),
        );
        run(
            "items.put",
            json!({ "kind": "day", "id": null, "body": { "title": "설날", "date": "2027-02-07", "repeat": "none" } }),
        );
        run(
            "items.put",
            json!({ "kind": "day", "id": null, "body": { "title": "결혼기념일", "date": "2020-12-31", "repeat": "yearly" } }),
        );
        let days = run("items.list", json!({ "kind": "day", "today": today, "query": null }));
        log.push(json!({ "days": days["value"].as_array().map(|l| l.iter().map(|d| json!([d["title"], d["next"], d["left"]])).collect::<Vec<_>>()) }));
        let habit = run("items.list", json!({ "kind": "habit", "today": today, "query": null }));
        log.push(json!({ "habit": [habit["value"][0]["streak"], habit["value"][0]["doneToday"]] }));
        let sums: Vec<Value> = ["12*(3+4)", "5000+10%", "32평 m2", "1/0", "2+"]
            .iter()
            .map(|t| {
                let r = run("calc.run", json!({ "text": t }));
                json!([t, r["value"]["value"], r["value"]["unit"], r["code"]])
            })
            .collect();
        log.push(json!({ "calc": sums }));
        // A calendar file of the test's own, with a repeating event that falls on today.
        let ics = format!("{dir}/시험.ics");
        let day = today.replace('-', "");
        let _ = std::fs::write(&ics, format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTART:20260101T000000Z\r\nDTEND:20260101T010000Z\r\nRRULE:FREQ=DAILY\r\nSUMMARY:매일 회의\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:2\r\nDTSTART;VALUE=DATE:{day}\r\nSUMMARY:휴일\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"));
        let text = json!([{ "name": "시험", "path": ics }]).to_string();
        let _ = tauri::Manager::state::<Arc<crate::app::App>>(&app).store().set_setting("focus_calendars", &text);
        let tomorrow = today.clone();
        // One written down here, one that makes no sense, one far away.
        let written = run(
            "items.put",
            json!({ "kind": "event", "id": null, "body": { "title": "직접 적은 일정", "day": today, "start": "23:10", "end": null } }),
        );
        let odd = run(
            "items.put",
            json!({ "kind": "event", "id": null, "body": { "title": "이상한 일정", "day": today, "start": "25:00", "end": null } }),
        );
        run(
            "items.put",
            json!({ "kind": "event", "id": null, "body": { "title": "먼 일정", "day": "2031-01-01", "start": null, "end": null } }),
        );
        log.push(json!({ "event": { "written": written["ok"], "oddRefused": odd["code"] } }));
        let view = run("focus.today", json!({ "today": today, "tomorrow": tomorrow }));
        log.push(json!({ "battery": view["value"]["battery"], "events": view["value"]["schedule"]["events"].as_array().map(|l| l.iter().map(|e| json!([e["title"], e["allDay"], e["startUnix"]])).collect::<Vec<_>>()) }));

        // Time in apps, against a stopwatch.
        run("usage.clear", json!({}));
        // Somebody is here: the pointer moves a little.
        probe::point_at(640.0, 500.0);
        probe::point_at(641.0, 500.0);
        run("usage.set", json!({ "on": true, "excluded": ["com.apple.Dictionary"], "keep": 366 }));
        let _ = ol_core::PlatformAdapter::launch_app(&mac, CALC);
        pause(3000);
        let _ = ol_core::PlatformAdapter::launch_app(&mac, "com.apple.Dictionary");
        pause(2000);
        let _ = ol_core::PlatformAdapter::launch_app(&mac, CALC);
        pause(2000);
        let u = run("focus.today", json!({ "today": today, "tomorrow": today }))["value"]["usage"].clone();
        log.push(json!({ "usage": u, "expected": "계산기 약 5초, 사전은 제외" }));

        // The question before an app.
        run("slide.toggle", json!({ "page": "today" }));
        pause(1500);
        shot("today");
        for palette in ["lcd", "amber", "blue", "pixel"] {
            run("settings.set", json!({ "key": "palette", "value": palette }));
            pause(350);
            shot(&format!("today-{palette}"));
        }
        run("settings.set", json!({ "key": "palette", "value": "neutral" }));
        run("slide.toggle", json!({ "page": "today" }));
        let refused = run("guard.set", json!({ "on": true, "apps": [["com.apple.finder", "Finder"]], "minutes": 5 }));
        run("guard.set", json!({ "on": true, "apps": [[CALC, "계산기"]], "minutes": 5 }));
        let _ = ol_core::PlatformAdapter::launch_app(&mac, "com.apple.Dictionary");
        pause(900);
        let _ = ol_core::PlatformAdapter::launch_app(&mac, CALC);
        pause(1500);
        let held = run("focus.today", json!({ "today": today, "tomorrow": today }))["value"]["held"].clone();
        let hidden = front().as_deref() != Some(CALC);
        shot("challenge");
        let wrong = run("guard.answer", json!({ "choice": "code", "code": "nope" }));
        let right = run("guard.answer", json!({ "choice": "code", "code": held["code"] }));
        pause(1200);
        let opened = front().as_deref() == Some(CALC);
        let _ = ol_core::PlatformAdapter::launch_app(&mac, "com.apple.Dictionary");
        pause(700);
        let _ = ol_core::PlatformAdapter::launch_app(&mac, CALC);
        pause(1200);
        let free = front().as_deref() == Some(CALC);
        run("guard.set", json!({ "on": true, "apps": [[CALC, "계산기"]], "minutes": 5 }));
        let _ = ol_core::PlatformAdapter::launch_app(&mac, "com.apple.Dictionary");
        pause(700);
        let _ = ol_core::PlatformAdapter::launch_app(&mac, CALC);
        pause(1200);
        let left = run("guard.answer", json!({ "choice": "leave" }));
        pause(500);
        log.push(json!({ "guard": {
            "finderRefused": refused["code"], "asked": held["name"], "hiddenMeanwhile": hidden, "wrongCode": wrong["code"],
            "rightCodeOpens": opened && right["ok"] == true, "notAskedAgain": free, "leaveKeepsClosed": left["ok"] == true && front().as_deref() != Some(CALC),
        } }));
        run("timer.start", json!({ "plan": { "kind": "countdown", "seconds": 1 } }));
        pause(1600);
        let pages = run("pager.list", json!({}))["value"].clone();
        run("timer.reset", json!({}));
        let empty = run("pager.dismiss", json!({ "id": null }))["value"].clone();
        log.push(json!({ "pager": [pages[0]["source"], pages[0]["text"]], "afterDismiss": empty }));
        run("guard.set", json!({ "on": false, "apps": [], "minutes": 10 }));
        run("usage.set", json!({ "on": false, "excluded": [] }));
        run("usage.clear", json!({}));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn focus_test(_: &tauri::AppHandle) -> bool {
    false
}

/// Two apps, a file and a link in a project: saved, everything closed or moved, opened again. The link is left out so
/// that no browser opens. `--context-test <result.json> <folder>`
#[cfg(target_os = "macos")]
fn context_test(app: &tauri::AppHandle) -> bool {
    use ol_core::PlatformAdapter;
    use ol_platform_macos::probe;
    use tauri::Manager;
    const CALC: &str = "com.apple.calculator";
    const DICT: &str = "com.apple.Dictionary";
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--context-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), dir.clone());
    std::thread::spawn(move || {
        pause(900);
        let mac = ol_platform_macos::MacAdapter::default();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(
                &app,
                &format!("context-{}-{n}", std::process::id()),
                "local-ui",
                name,
                args,
            ))
            .unwrap_or_default()
        };
        let mut log = Vec::new();
        for m in ["window", "context", "focus"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        for p in run("projects.list", json!({}))["value"]["projects"].as_array().into_iter().flatten() {
            run("projects.delete", json!({ "id": p["id"] }));
        }
        let quit = |id: &str| {
            for w in mac.windows_of(id).unwrap_or_default() {
                if let Ok(pid) = mac.owner(&w.id) {
                    probe::quit(pid);
                }
            }
            let t = Instant::now();
            while !mac.windows_of(id).unwrap_or_default().is_empty() && t.elapsed() < Duration::from_secs(4) {
                pause(80);
            }
        };
        let at = |id: &str| mac.windows_of(id).ok().and_then(|l| l.into_iter().next()).map(|w| (w.id, w.bounds));
        for id in [CALC, DICT] {
            let _ = mac.launch_app(id);
        }
        let t = Instant::now();
        while (at(CALC).is_none() || at(DICT).is_none()) && t.elapsed() < Duration::from_secs(8) {
            pause(100);
        }
        pause(600);
        let (Some((calc, _)), Some((dict, first))) = (at(CALC), at(DICT)) else {
            let _ = std::fs::write(&out, "[\"windows did not open\"]\n");
            app.exit(1);
            return;
        };
        let _ = mac.place_window(&dict, Rect::new(60.0, 90.0, 620.0, 480.0));
        let _ = mac.place_window(&calc, Rect::new(900.0, 420.0, 198.0, 350.0));
        pause(300);
        let file = format!("{dir}/시험 문서.txt");
        let _ = std::fs::write(&file, "시험");
        let refs = json!([
            { "kind": "file", "label": "시험 문서", "targets": { "macOS": file } },
            { "kind": "file", "label": "없는 문서", "targets": { "macOS": format!("{dir}/none.txt") } },
            { "kind": "folder", "label": "윈도 자료", "targets": { "Windows": "D:\\data" } },
            { "kind": "link", "label": "참고", "targets": { "any": "https://example.com" } },
        ]);
        let p = run(
            "projects.save",
            json!({ "id": null, "name": "시험 프로젝트", "color": "#ffb14a", "note": "", "archived": false, "refs": refs }),
        );
        let id = p["value"]["id"].clone();
        // Only the two test apps: whatever else is open belongs to the user and must not become part of a test.
        let service = app.state::<ol_window::WindowService>();
        let windows: Vec<_> = service
            .capture()
            .unwrap_or_default()
            .into_iter()
            .filter(|w| [CALC, DICT].contains(&w.app_id.as_str()))
            .collect();
        let state = app.state::<Arc<crate::app::App>>().inner().clone();
        let saved = state.store().items("project", false).ok().and_then(|l| l.into_iter().find(|i| json!(i.id) == id));
        if let Some(mut project) = saved.and_then(|i| serde_json::from_str::<ol_context::Project>(&i.body).ok()) {
            ol_context::absorb(&mut project, "macOS", windows, ol_core::now_rfc3339());
            let _ = state.store().put_item(&project.id, "project", &json!(project).to_string());
        }
        let saved = (at(CALC).map(|x| x.1), at(DICT).map(|x| x.1));
        quit(CALC);
        let _ = mac.place_window(&dict, Rect::new(300.0, 200.0, 700.0, 500.0));
        pause(300);
        let moved = at(DICT).map(|x| x.1);
        let plan = run("projects.plan", json!({ "id": id }));
        let states: Vec<Value> =
            plan["value"]["steps"].as_array().into_iter().flatten().map(|s| json!([s["label"], s["state"]])).collect();
        log.push(json!({ "plan": states, "windows": plan["value"]["windows"] }));
        // Everything but the file and the link, which would open other apps.
        let steps = plan["value"]["steps"].as_array().cloned().unwrap_or_default();
        let chosen: Vec<Value> = steps.iter().filter(|s| s["kind"] == "app").map(|s| s["index"].clone()).collect();
        let t = Instant::now();
        let r = run("projects.restore", json!({ "id": id, "chosen": chosen, "windows": true }));
        let ms = t.elapsed().as_millis();
        pause(400);
        let now = (at(CALC).map(|x| x.1), at(DICT).map(|x| x.1));
        let near = |a: Option<Rect>, b: Option<Rect>| a.zip(b).is_some_and(|(a, b)| a.distance(&b) <= 4.0);
        log.push(json!({ "report": r["value"], "ms": ms, "calculatorBack": near(saved.0, now.0), "dictionaryBack": near(saved.1, now.1) }));
        let again = run("projects.restore", json!({ "id": id, "chosen": chosen, "windows": true }));
        pause(300);
        let count = mac.windows_of(CALC).map(|l| l.len()).unwrap_or(0);
        log.push(json!({ "again": again["value"]["refs"], "calculatorWindows": count, "stillThere": near(saved.1, at(DICT).map(|x| x.1)) }));
        let undo = run("projects.undo_places", json!({}));
        pause(300);
        log.push(json!({ "undo": undo["value"], "dictionaryAt": at(DICT).map(|x| x.1), "wasMovedTo": moved }));
        // Out to a file, changed on "the other computer", and in again.
        let mine: Vec<ol_context::Project> = state
            .store()
            .items("project", false)
            .unwrap_or_default()
            .iter()
            .filter_map(|i| serde_json::from_str(&i.body).ok())
            .collect();
        let mut theirs = mine.clone();
        for t in &mut theirs {
            t.shared_rev = t.rev;
            t.note = "윈도에서 고침".into();
            t.rev += 1;
        }
        let text = ol_context::export(&theirs).unwrap_or_default();
        let offer = crate::context::offer(&app, &state, &text).unwrap_or_default();
        run("projects.accept", json!({ "ids": [id] }));
        let merged = run("projects.list", json!({}))["value"]["projects"][0].clone();
        log.push(
            json!({ "merge": offer[0]["merge"], "noteTaken": merged["note"], "windowsKept": merged["windowCount"] }),
        );
        run("slide.toggle", json!({ "page": "layouts" }));
        pause(1300);
        if let Some(w) = probe::window_of(std::process::id().cast_signed()) {
            let args = ["-x", "-o", "-l", &w.to_string(), &format!("{dir}/projects.png")].map(str::to_owned);
            let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
        }
        let _ = mac.place_window(&dict, first);
        run("projects.delete", json!({ "id": id }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn context_test(_: &tauri::AppHandle) -> bool {
    false
}

/// The three games, played with real clicks in our own panel. `--games-test <result.json> <folder>`
#[cfg(target_os = "macos")]
fn games_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::{card::click, probe};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--games-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), dir.clone());
    std::thread::spawn(move || {
        pause(900);
        let pid = std::process::id().cast_signed();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("games-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let shot = |name: &str| {
            if let Some(id) = probe::window_of(pid) {
                let args = ["-x", "-o", "-l", &id.to_string(), &format!("{dir}/{name}.png")].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        let find = |label: &str| probe::spot(pid, "AXButton", label).or_else(|| probe::spot(pid, "AXCheckBox", label));
        let press = |label: &str| {
            find(label).is_some_and(|r| {
                let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                let ours = probe::on_top(pid, x, y);
                if ours {
                    let _ = click(x, y, 1);
                    pause(350);
                }
                ours
            })
        };
        let mut log = Vec::new();
        for m in ["window", "games", "focus"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        run("slide.set", json!({ "pinned": true }));
        run("slide.toggle", json!({ "page": "games" }));
        pause(1500);
        shot("menu");
        let opened = press("체스");
        press("새 판");
        // The parts of a choice are radio buttons.
        if let Some(r) = probe::spot(pid, "AXRadioButton", "컴퓨터") {
            let _ = click(r.x + r.w / 2.0, r.y + r.h / 2.0, 1);
            pause(350);
        }
        let first = press("e2 ") && press("e4 ");
        pause(1500);
        // The other side answered: the pawn stands on e4 and it is White's turn again.
        let moved = find("e4 백 폰").is_some();
        shot("chess");
        let refused = press("e4 ") && press("e6 ") && find("e4 백 폰").is_some();
        press("되돌리기");
        log.push(json!({ "chess": { "opened": opened, "clicked": first, "pawnOnE4": moved, "illegalMoveRefused": refused, "undone": find("e2 백 폰").is_some() } }));
        press("목록");
        press("솔리테어");
        pause(400);
        shot("solitaire");
        press("목록");
        press("바람뜰");
        press("처음부터");
        press("시작");
        press("왼쪽");
        pause(900);
        let a = probe::spot(pid, "AXImage", "씨앗").is_some();
        let height = |()| probe::label(pid, "AXImage", "씨앗");
        let h1 = height(());
        shot("drift");
        run("slide.hide", json!({}));
        pause(1500);
        run("slide.toggle", json!({ "page": "games" }));
        pause(500);
        let h2 = height(());
        pause(900);
        let h3 = height(());
        log.push(json!({ "drift": { "described": a, "before": h1, "afterHidden": h2, "later": h3 } }));
        run("slide.set", json!({ "pinned": false }));
        run("slide.hide", json!({}));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn games_test(_: &tauri::AppHandle) -> bool {
    false
}

/// Copies on a clipboard of the test's own, remembered or left out; search, limits and forgetting. `--recall-test <result.json> <folder>`
#[cfg(target_os = "macos")]
fn recall_test(app: &tauri::AppHandle) -> bool {
    use ol_core::PlatformAdapter;
    use ol_platform_macos::probe;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--recall-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), dir.clone());
    std::thread::spawn(move || {
        pause(900);
        let mac = ol_platform_macos::MacAdapter::default();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("recall-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let find = |run: &mut dyn FnMut(&str, Value) -> Value, q: &str| -> Vec<Value> {
            run("recall.search", json!({ "query": q, "kind": null, "days": null, "limit": 50 }))["value"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        };
        let set =
            |on: bool, excluded: Value| json!({ "clipboard": on, "days": 30, "megabytes": 50, "excluded": excluded });
        let mut log = Vec::new();
        for m in ["window", "recall"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        run("recall.clear", json!({}));
        if std::env::var_os("OL_TEST_CLIPBOARD").is_some() {
            run("recall.set", set(false, json!([])));
            let _ = crate::system_commands::copy("꺼져 있을 때 복사".into());
            pause(1100);
            let while_off = find(&mut run, "").len();
            run("recall.set", set(true, json!([])));
            pause(300);
            for t in [
                "분기 보고서 초안을 월요일까지",
                "https://example.com/guide",
                "비밀번호는 test1234",
                "4111 1111 1111 1111",
            ] {
                let _ = crate::system_commands::copy(t.into());
                pause(1100);
            }
            probe::copy("감춰 달라고 표시한 글", true);
            pause(1100);
            let all: Vec<Value> = find(&mut run, "").iter().map(|i| json!([i["kind"], i["text"]])).collect();
            let hits = [
                find(&mut run, "보고서").len(),
                find(&mut run, "ㅂㄱㅅ").len(),
                find(&mut run, "감춰").len(),
                find(&mut run, "4111").len(),
            ];
            log.push(json!({ "rememberedWhileOff": while_off, "remembered": all, "hits": hits, "leftOut": run("recall.status", json!({}))["value"]["leftOut"] }));
            run("app.pause", json!({ "paused": true }));
            let _ = crate::system_commands::copy("일시중지 중에 복사".into());
            pause(1100);
            run("app.pause", json!({ "paused": false }));
            pause(900);
            let paused = find(&mut run, "일시중지").len();
            let front = mac.front_app().unwrap_or_default();
            run("recall.set", set(true, json!([[front, "앞의 앱"]])));
            pause(200);
            let _ = crate::system_commands::copy("제외한 앱에서 복사".into());
            pause(1100);
            let excluded = find(&mut run, "제외한").len();
            run("recall.set", set(true, json!([])));
            // Copying out of the memory must not come back in as something new.
            let before = find(&mut run, "").len();
            let id = find(&mut run, "보고서").first().map(|i| i["id"].clone());
            run("recall.use", json!({ "id": id, "open": false }));
            pause(1100);
            let same = mac.clipboard_text().as_deref() == Some("분기 보고서 초안을 월요일까지");
            log.push(json!({ "whilePaused": paused, "fromExcludedApp": excluded, "copiedBack": same, "notDoubled": find(&mut run, "").len() == before }));
            run("recall.set", set(false, json!([])));
        } else {
            log.push(json!("시험용 클립보드가 없어 복사 시험을 건너뜀"));
        }
        let file = format!("{dir}/계약 메모.txt");
        let _ = std::fs::write(&file, "임대 계약 갱신일은 3월 2일");
        let _ = crate::recall::add_for_test(&app, std::path::Path::new(&file));
        // A picture of text is found by what it says.
        let _ = crate::recall::add_for_test(&app, std::path::Path::new(&format!("{dir}/화면.png")));
        let seen = run("recall.search", json!({ "query": "가상 회의록", "kind": null, "days": null, "limit": 5 }))
            ["value"]
            .as_array()
            .map(Vec::len);
        log.push(json!({ "pictureFoundByItsWords": seen }));
        let by_text = find(&mut run, "갱신일");
        let _ = std::fs::remove_file(&file);
        let gone = find(&mut run, "갱신일");
        let open = run("recall.use", json!({ "id": gone.first().map(|g| g["id"].clone()), "open": true }));
        log.push(json!({ "file": [by_text.len(), by_text.first().map(|f| f["missing"].clone()), gone.first().map(|f| f["missing"].clone())], "openMissing": open["code"] }));
        run("slide.toggle", json!({ "page": "recall" }));
        pause(1300);
        if let Some(w) = probe::window_of(std::process::id().cast_signed()) {
            let args = ["-x", "-o", "-l", &w.to_string(), &format!("{dir}/recall.png")].map(str::to_owned);
            let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
        }
        let cleared = run("recall.clear", json!({}));
        log.push(json!({ "cleared": cleared["value"]["count"], "left": find(&mut run, "").len(), "searchAfter": find(&mut run, "보고서").len() }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn recall_test(_: &tauri::AppHandle) -> bool {
    false
}

/// Rules, undo, duplicates and the library, on files the test makes itself in its own folder.
/// `--files-test <result.json> <folder>`
#[cfg(target_os = "macos")]
fn files_test(app: &tauri::AppHandle) -> bool {
    use std::path::{Path, PathBuf};
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--files-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), PathBuf::from(dir));
    std::thread::spawn(move || {
        pause(900);
        let mut n = 0;
        let stamp = std::process::id();
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("files-{stamp}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let mut log = Vec::new();
        for m in ["window", "flow", "atlas", "focus"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        for r in run("flow.rules", json!({}))["value"].as_array().into_iter().flatten() {
            run("flow.delete", json!({ "id": r["rule"]["id"] }));
        }
        let (inbox, sorted, copies) = (dir.join("받은 파일"), dir.join("영수증"), dir.join("사본"));
        for d in [&inbox, &sorted, &copies] {
            let _ = std::fs::create_dir_all(d);
        }
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        let make = |p: PathBuf, data: &[u8]| {
            let _ = std::fs::write(&p, data);
            if let Ok(f) = std::fs::File::options().write(true).open(&p) {
                let _ = f.set_modified(old);
            }
        };
        let names = |d: &Path| -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(d)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        make(inbox.join("영수증 1.pdf"), b"%PDF-1.4 one");
        make(inbox.join("영수증 2.pdf"), b"%PDF-1.4 two");
        make(inbox.join("회의.txt"), "회의".as_bytes());
        make(inbox.join("영수증 받는 중.pdf.crdownload"), b"half");
        make(sorted.join("영수증 1.pdf"), b"already here");
        let rule = |name: &str, action: Value| json!({ "id": null, "name": name, "folder": inbox, "conditions": [{ "extension": ["pdf"] }, { "name_contains": "영수증" }], "action": action });
        let id = run("flow.save", rule("영수증 모으기", json!({ "move_to": { "folder": sorted } })))["value"].clone();
        let home = std::env::var("HOME").unwrap_or_default();
        let bad = run(
            "flow.save",
            json!({ "id": null, "name": "x", "folder": home, "conditions": [{ "extension": ["pdf"] }], "action": { "rename": { "template": "{name}" } } }),
        );
        let loops = run("flow.save", rule("돌고 도는 규칙", json!({ "move_to": { "folder": inbox.join("안쪽") } })));
        let seen = run("flow.preview", json!({ "id": id }))["value"].clone();
        let before = names(&inbox).len();
        let files: Vec<Value> = seen.as_array().into_iter().flatten().map(|s| s["from"].clone()).collect();
        let done = run("flow.run", json!({ "id": id, "files": files }))["value"].clone();
        log.push(json!({ "homeRefused": bad["code"], "loopRefused": loops["code"],
            "preview": seen.as_array().map(|l| l.iter().map(|s| s["to"].clone()).collect::<Vec<_>>()), "nothingMovedByPreview": before == 4,
            "done": done["done"], "inbox": names(&inbox), "sorted": names(&sorted),
            "notOverwritten": std::fs::read(sorted.join("영수증 1.pdf")).ok().as_deref() == Some(&b"already here"[..]) }));
        let back = run("flow.undo", json!({ "batch": done["batch"] }))["value"].clone();
        log.push(json!({ "undone": back["restored"], "inbox": names(&inbox), "sorted": names(&sorted) }));
        // One of them changes after the move: that one stays where it is.
        let again = run("flow.run", json!({ "id": id, "files": files }))["value"].clone();
        let _ = std::fs::write(sorted.join("영수증 2.pdf"), b"edited since");
        let part = run("flow.undo", json!({ "batch": again["batch"] }))["value"].clone();
        log.push(json!({ "partlyUndone": part, "editedKept": std::fs::read(sorted.join("영수증 2.pdf")).ok().as_deref() == Some(&b"edited since"[..]) }));
        // By itself, once switched on.
        run("flow.enable", json!({ "id": id, "on": true }));
        pause(1200);
        let sweep = names(&inbox);
        make(inbox.join("새 영수증.pdf"), b"%PDF-1.4 new");
        let t = Instant::now();
        while inbox.join("새 영수증.pdf").exists() && t.elapsed() < Duration::from_secs(8) {
            pause(50);
        }
        let ms = t.elapsed().as_millis();
        pause(2500);
        let pages = run("pager.list", json!({}))["value"].clone();
        log.push(json!({ "afterSwitchingOn": sweep, "newFileMovedMs": ms, "moved": sorted.join("새 영수증.pdf").exists(), "told": pages[0]["text"] }));
        // A copying rule must not make a copy of the copy, however often it looks.
        run("flow.enable", json!({ "id": id, "on": false }));
        make(inbox.join("영수증 9.pdf"), b"%PDF-1.4 nine");
        let copy = run("flow.save", rule("사본 두기", json!({ "copy_to": { "folder": copies } })))["value"].clone();
        run("flow.enable", json!({ "id": copy, "on": true }));
        pause(800);
        make(inbox.join("영수증 10.pdf"), b"%PDF-1.4 ten!");
        pause(3200);
        run("flow.enable", json!({ "id": copy, "on": false }));
        log.push(json!({ "copies": names(&copies) }));
        // Equal files: found by content, one is always left.
        let twins = dir.join("같은 파일");
        let _ = std::fs::create_dir_all(&twins);
        make(twins.join("a.bin"), &[7; 5000]);
        make(twins.join("b.bin"), &[7; 5000]);
        make(twins.join("c.bin"), &[8; 5000]);
        let flow = app.state::<Arc<crate::flow::Flow>>().inner().clone();
        let groups = flow.find_duplicates(std::slice::from_ref(&twins)).unwrap_or_default();
        let all = [twins.join("a.bin"), twins.join("b.bin")].into();
        let every = flow.trash_duplicates(&all).err().map(|e| e.code.as_str());
        let other = flow.trash_duplicates(&[twins.join("c.bin")].into()).err().map(|e| e.code.as_str());
        let one = flow.trash_duplicates(&[twins.join("b.bin")].into()).unwrap_or_default();
        log.push(json!({ "groups": groups.as_array().map(Vec::len), "allRefused": every, "strangerRefused": other, "trashed": one["trashed"], "left": names(&twins) }));
        // A name from the first line.
        make(inbox.join("untitled.txt"), "# 1분기 예산안\n표".as_bytes());
        let name = crate::flow::proposal(&inbox.join("untitled.txt")).unwrap_or_default();
        let renamed = flow.rename_one(&inbox.join("untitled.txt"), &name).unwrap_or_default();
        log.push(json!({ "proposal": name, "renamed": renamed["done"], "exists": inbox.join(&name).exists() }));

        // The library, with real pictures, a sound and a text made here.
        for a in run("atlas.search", json!({ "text": "", "kinds": [], "tags": [], "collection": null, "project": null, "minRating": 0, "sort": "newest" }))["value"]["items"].as_array().into_iter().flatten() {
            run("atlas.remove", json!({ "ids": [a["id"]] }));
        }
        let shelf = dir.join("자료");
        let _ = std::fs::create_dir_all(shelf.join("옮긴 곳"));
        for (i, (name, c)) in
            [("노을.png", [230u8, 120, 60]), ("바다.jpg", [40, 110, 190]), ("숲.png", [60, 140, 80])].iter().enumerate()
        {
            let img = image::RgbImage::from_fn(640, 420, |x, y| {
                let k = f64::from(x + y * (i as u32 + 1)) / 1500.0;
                image::Rgb(c.map(|v| (f64::from(v) * (0.45 + k)).min(255.0) as u8))
            });
            let _ = img.save(shelf.join(name));
        }
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data".to_vec();
        let samples: Vec<u8> = (0..16000i32)
            .flat_map(|i| {
                let t = f64::from(i) / 16000.0;
                ((t * 900.0).sin() * (t * 9.0).sin().abs() * 28000.0)
                    .round()
                    .clamp(-32000.0, 32000.0)
                    .to_string()
                    .parse::<f64>()
                    .map_or(0i16, |v| v as i16)
                    .to_le_bytes()
            })
            .collect();
        wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(&samples);
        let size = (wav.len() - 8) as u32;
        wav.splice(4..8, size.to_le_bytes());
        let _ = std::fs::write(shelf.join("소리.wav"), wav);
        let _ = std::fs::write(shelf.join("메모.txt"), "여행 기록\n첫째 날");
        let _ = std::fs::copy(dir.join("움직임.mp4"), shelf.join("움직임.mp4"));
        let atlas = app.state::<Arc<crate::atlas::Atlas>>().inner().clone();
        let paths: Vec<PathBuf> = names(&shelf).iter().map(|n| shelf.join(n)).filter(|p| p.is_file()).collect();
        let sums = |ps: &[PathBuf]| -> Vec<(u64, Option<std::time::SystemTime>)> {
            ps.iter()
                .map(|p| {
                    (
                        std::fs::read(p).unwrap_or_default().iter().map(|b| u64::from(*b)).sum(),
                        std::fs::metadata(p).and_then(|m| m.modified()).ok(),
                    )
                })
                .collect()
        };
        let originals = sums(&paths);
        let added = atlas.add(&paths).unwrap_or_default();
        let twice = atlas.add(&paths).unwrap_or_default();
        run("atlas.add_link", json!({ "url": "https://example.com/ref", "title": "참고 링크" }));
        let search = |text: &str, kinds: Value| json!({ "text": text, "kinds": kinds, "tags": [], "collection": null, "project": null, "minRating": 0, "sort": "title" });
        let items =
            run("atlas.search", search("", json!([])))["value"]["items"].as_array().cloned().unwrap_or_default();
        let id_of = |t: &str| {
            items
                .iter()
                .find(|i| i["title"].as_str().is_some_and(|x| x.starts_with(t)))
                .map(|i| i["id"].clone())
                .unwrap_or_default()
        };
        run("atlas.edit", json!({ "ids": [id_of("노을"), id_of("바다")], "addTags": ["여름"], "rating": 4 }));
        let t = Instant::now();
        let thumb = run("atlas.thumb", json!({ "id": id_of("노을"), "side": 260 }));
        let first = t.elapsed().as_millis();
        let t = Instant::now();
        run("atlas.thumb", json!({ "id": id_of("노을"), "side": 260 }));
        let cached = t.elapsed().as_millis();
        let wave = run("atlas.thumb", json!({ "id": id_of("소리"), "side": 260 }));
        let film = run("atlas.thumb", json!({ "id": id_of("움직임"), "side": 260 }));
        // Pictures into another format, by a rule, and back.
        let album = dir.join("앨범");
        let _ = std::fs::create_dir_all(&album);
        let _ = std::fs::copy(shelf.join("노을.png"), album.join("노을.png"));
        let _ = std::fs::write(album.join("글.txt"), "x");
        for n in ["노을.png", "글.txt"] {
            let past = std::time::SystemTime::now() - Duration::from_secs(30);
            let _ = std::fs::File::options().write(true).open(album.join(n)).and_then(|f| f.set_modified(past));
        }
        let rule = run("flow.save", json!({ "id": null, "name": "WebP로", "folder": album, "conditions": [{ "kind": "image" }], "action": { "convert_to": { "format": "webp" } } }))["value"].clone();
        let steps = run("flow.preview", json!({ "id": rule }))["value"].clone();
        let made = run("flow.run", json!({ "id": rule, "files": steps.as_array().into_iter().flatten().map(|s| s["from"].clone()).collect::<Vec<_>>() }))["value"].clone();
        let there = names(&album);
        let back = run("flow.undo", json!({ "batch": made["batch"] }))["value"].clone();
        log.push(json!({ "convert": { "planned": steps.as_array().map(Vec::len), "done": made["done"], "folder": there, "undone": back["restored"], "after": names(&album) }, "videoPreview": film["value"]["image"].is_string() }));
        let hits = [
            run("atlas.search", search("ㄴㅇ", json!([]))),
            run("atlas.search", search("여름", json!([]))),
            run("atlas.search", search("", json!(["audio"]))),
        ]
        .map(|r| r["value"]["found"].clone());
        let sheet = shelf.join("모아보기.jpg");
        let chosen: Vec<ol_atlas::Asset> = app
            .state::<Arc<crate::app::App>>()
            .store()
            .items("asset", false)
            .unwrap_or_default()
            .iter()
            .filter_map(|i| serde_json::from_str(&i.body).ok())
            .collect();
        let refs: Vec<&ol_atlas::Asset> = chosen.iter().collect();
        let sheeted = atlas.write_sheet(&refs, &sheet).ok();
        let listed = crate::atlas::write_list(&refs, &shelf.join("목록.csv")).ok();
        log.push(json!({ "added": added, "again": twice["already"], "facts": items.iter().map(|i| json!([i["title"], i["kind"], i["facts"]["width"], i["facts"]["seconds"], i["facts"]["characters"]])).collect::<Vec<_>>(),
            "thumbMs": [first, cached], "thumb": thumb["value"]["image"].is_string(), "wave": wave["value"]["wave"].as_array().map(Vec::len), "hits": hits, "sheet": sheeted, "list": listed,
            "originalsUntouched": originals == sums(&paths) }));
        run("surface.show", json!({ "page": "atlas" }));
        pause(1800);
        let shot = |name: &str| {
            if let Some(w) = ol_platform_macos::probe::window_of(std::process::id().cast_signed()) {
                let args =
                    ["-x", "-o", "-l", &w.to_string(), &format!("{}/{name}.png", dir.display())].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        shot("atlas");
        let _ = std::fs::rename(shelf.join("숲.png"), shelf.join("옮긴 곳").join("숲 (새 이름).png"));
        let gone = run("atlas.search", search("숲", json!([])))["value"]["items"][0]["state"].clone();
        let found = atlas.look_for_moved(&shelf).unwrap_or_default();
        let ok = run("atlas.search", search("숲", json!([])))["value"]["items"][0]["state"].clone();
        log.push(json!({ "moved": [gone, found, ok] }));
        run("surface.show", json!({ "page": "flow" }));
        pause(1200);
        shot("flow");
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn files_test(_: &tauri::AppHandle) -> bool {
    false
}

/// Screens nobody had looked at: the desktop scenes, switching windows from the list, a whole game of solitaire, the
/// picture editor's result, and the app with less motion, more contrast and larger text.
/// `--scenes-test <result.json> <folder> <frames.json>`
#[cfg(target_os = "macos")]
fn scenes_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::{card::click, probe};
    use std::path::PathBuf;
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--scenes-test").skip(1).take(3).collect();
    let [out, dir, frames] = args.as_slice() else { return false };
    let (app, out, dir, frames) = (app.clone(), out.clone(), PathBuf::from(dir), frames.clone());
    std::thread::spawn(move || {
        pause(900);
        let pid = std::process::id().cast_signed();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("scenes-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let picture = |id: Option<i64>, name: &str| {
            id.is_some_and(|id| {
                let args =
                    ["-x", "-o", "-l", &id.to_string(), &format!("{}/{name}.png", dir.display())].map(str::to_owned);
                std::process::Command::new("/usr/sbin/screencapture").args(args).status().is_ok_and(|s| s.success())
            })
        };
        let script = |text: &str| app.webview_windows().values().for_each(|w| drop(w.eval(text)));
        let mut log = Vec::new();
        for m in ["window", "media", "games", "focus", "file"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        // The scenes, by themselves behind the icons.
        app.state::<Arc<crate::ambient_commands::Ambient>>().pose(&dir.join("사진.png"));
        run("ambient.set", json!({ "on": true, "onlyPlaying": false }));
        pause(2500);
        let mut made = Vec::new();
        for (scene, framing, season, detail) in [
            ("glass", "wide", "spring", "fine"),
            ("cards", "medium", "winter", "coarse"),
            ("pixels", "close", "autumn", "fine"),
            ("glass", "close", "summer", "coarse"),
        ] {
            run("ambient.set", json!({ "scene": scene, "framing": framing, "season": season, "detail": detail }));
            pause(1300);
            let name = format!("scene-{scene}-{framing}-{season}");
            made.push(json!([name, picture(probe::desktop_window_of(pid), &name)]));
        }
        run("ambient.set", json!({ "onlyPlaying": true }));
        pause(1500);
        let hidden = probe::desktop_window_of(pid).is_none();
        run("ambient.set", json!({ "onlyPlaying": false }));
        pause(1200);
        let back = probe::desktop_window_of(pid).is_some();
        run("ambient.toggle", json!({}));
        pause(1200);
        log.push(json!({ "scenes": made, "goneWhenNothingPlays": hidden, "back": back, "goneWhenOff": probe::desktop_window_of(pid).is_none() }));
        // Windows from the list, pressed as a person would.
        let key = |title: &str| {
            let all: Vec<Value> =
                serde_json::from_str(&std::fs::read_to_string(&frames).unwrap_or_default()).unwrap_or_default();
            all.iter().any(|w| w["title"] == title && w["key"] == true)
        };
        run("slide.set", json!({ "pinned": true }));
        run("slide.toggle", json!({ "page": "windows" }));
        pause(1500);
        picture(probe::window_of(pid), "windows");
        let press = |label: &str| {
            probe::spot(pid, "AXButton", label).is_some_and(|r| {
                let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                probe::on_top(pid, x, y) && {
                    let _ = click(x, y, 1);
                    pause(900);
                    true
                }
            })
        };
        let mut turns = Vec::new();
        for title in ["Free", "Wide", "Free"] {
            turns.push(json!([title, press(title), key(title)]));
        }
        log.push(json!({ "switching": turns }));
        // One game to the end.
        run("slide.toggle", json!({ "page": "games" }));
        pause(1200);
        script("[...document.querySelectorAll('button')].find((b) => b.textContent.includes('솔리테어'))?.click()");
        pause(700);
        let t = Instant::now();
        script(&format!(
            "if (document.querySelector('.table')) {{ {} }}",
            std::fs::read_to_string(dir.join("player.js")).unwrap_or_default()
        ));
        let mut game = Value::Null;
        while t.elapsed() < Duration::from_secs(150) && game.is_null() {
            pause(500);
            let notes = run("items.list", json!({ "kind": "note", "today": "2026-12-25", "query": "SOLITAIRE" }))
                ["value"]
                .clone();
            game = notes
                .as_array()
                .into_iter()
                .flatten()
                .map(|n| n["text"].clone())
                .find(|t| t.as_str().is_some_and(|t| t.starts_with("SOLITAIRE")))
                .unwrap_or_default();
        }
        picture(probe::window_of(pid), "solitaire");
        log.push(json!({ "game": game, "seconds": t.elapsed().as_secs() }));
        // A cut, turned and shrunk picture.
        let files = app.state::<Arc<crate::file_commands::Files>>().inner().clone();
        files.take(&[dir.join("사진.png")]);
        let before = ol_file::output::sha256(&dir.join("사진.png")).ok();
        let job = run(
            "files.enqueue",
            json!({ "action": { "action": "edit_image", "edit": { "crop": { "x": 100, "y": 50, "w": 800, "h": 400 }, "turns": 1, "mirror": true, "maxSide": 400 } } }),
        );
        let id = job["value"]["job"].as_u64().unwrap_or(0);
        for _ in 0..60 {
            if files.queue.get(id).is_none_or(|j| j.status.is_over()) {
                break;
            }
            pause(100);
        }
        let done = files.queue.get(id).map(|j| json!(j)).unwrap_or_default();
        let name = done["result"]["made"][0]["name"].as_str().unwrap_or_default().to_owned();
        let size = image::image_dimensions(dir.join(&name)).ok();
        log.push(json!({ "edited": name, "size": size, "error": [job["message"], done["error"]], "originalSame": before == ol_file::output::sha256(&dir.join("사진.png")).ok() }));
        // Less motion, more contrast, larger text.
        run("slide.hide", json!({}));
        for (k, v) in [("motion", "reduced"), ("contrast", "high"), ("textSize", "larger")] {
            run("settings.set", json!({ "key": k, "value": v }));
        }
        run("surface.show", json!({ "page": "overview" }));
        pause(1500);
        script("document.getElementById('nav-general')?.click(); setTimeout(() => window.__TAURI_INTERNALS__.invoke('dispatch', { request: { schemaVersion: 1, requestId: crypto.randomUUID(), command: 'items.put', args: { kind: 'note', id: null, body: { text: 'MOTION ' + document.getAnimations().filter((a) => a.playState === 'running' && a.effect.getComputedTiming().duration > 1).length } }, source: 'local-ui' } }), 30)");
        pause(900);
        picture(probe::window_of(pid), "larger-high-contrast");
        let notes = run("items.list", json!({ "kind": "note", "today": "2026-12-25", "query": null }))["value"].clone();
        let moving: Vec<Value> = notes
            .as_array()
            .into_iter()
            .flatten()
            .map(|n| n["text"].clone())
            .filter(|t| t.as_str().is_some_and(|t| t.starts_with("MOTION")))
            .collect();
        for (k, v) in [("motion", "system"), ("contrast", "system"), ("textSize", "normal")] {
            run("settings.set", json!({ "key": k, "value": v }));
        }
        log.push(json!({ "runningAnimationsWithReducedMotion": moving }));
        for q in ["SOLITAIRE", "MOTION"] {
            for i in run("items.list", json!({ "kind": "note", "today": "2026-12-25", "query": q }))["value"]
                .as_array()
                .into_iter()
                .flatten()
            {
                run("items.delete", json!({ "id": i["id"] }));
            }
        }
        run("slide.set", json!({ "pinned": false }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn scenes_test(_: &tauri::AppHandle) -> bool {
    false
}

/// Goes through the app for the film. Every step is a real command or a real press; the data is made up.
/// `--tour <folder> <recorder>`
#[cfg(target_os = "macos")]
fn tour(app: &tauri::AppHandle, os: &Arc<dyn PlatformAdapter>) -> bool {
    use tauri::Manager;
    const NOTES: &str = "local.operatinglayer.notes";
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--tour").skip(1).take(2).collect();
    let [dir, recorder] = args.as_slice() else { return false };
    let (app, os, dir, recorder) = (app.clone(), os.clone(), std::path::PathBuf::from(dir), recorder.clone());
    std::thread::spawn(move || {
        pause(900);
        let pid = std::process::id();
        let captions = dir.join("captions.txt");
        let say = |text: &str| drop(std::fs::write(&captions, text));
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            let r =
                serde_json::to_value(crate::commands::run(&app, &format!("tour-{pid}-{n}"), "local-ui", name, args))
                    .unwrap_or_default();
            if r["ok"] == false {
                eprintln!("tour: {name} {}", r["message"]);
            }
            r["value"].clone()
        };
        let script = |text: &str| app.webview_windows().values().for_each(|w| drop(w.eval(text)));
        let click = |label: &str| {
            script(&format!("[...document.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent).includes('{label}'))?.click()"))
        };
        // Prepared before the camera runs.
        for m in ["window", "system", "file", "media", "focus", "games", "flow", "operator", "bureau", "atlas"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        app.state::<Arc<crate::ambient_commands::Ambient>>().pose(&dir.join("사진.png"));
        run(
            "ambient.set",
            json!({ "on": true, "onlyPlaying": false, "scene": "glass", "framing": "wide", "season": "none" }),
        );
        for w in run("workflow.list", json!({}))["workflows"].as_array().into_iter().flatten() {
            run("workflow.delete", json!({ "id": w["workflow"]["id"] }));
        }
        let paper = app.state::<Arc<crate::bureau::Bureau>>().inner().clone();
        paper.add(&[dir.join("가상 신청서.docx")]);
        run("settings.set", json!({ "key": "theme", "value": "light" }));
        let windows = |title: &str| {
            os.windows_of(NOTES).ok().and_then(|l| l.into_iter().find(|w| w.title.as_deref() == Some(title)))
        };
        let apps: Vec<Value> = [
            "com.apple.calculator",
            "com.apple.TextEdit",
            "com.apple.Dictionary",
            "com.apple.Preview",
            "com.apple.systempreferences",
            "com.apple.Maps",
            "com.apple.clock",
        ]
        .iter()
        .map(|a| json!(a))
        .collect();
        run("dock.set", json!({ "ids": apps }));
        run("slide.toggle", json!({ "page": "today" }));
        pause(1500);
        script("localStorage.setItem('palette.look', 'ring'); location.reload()");
        pause(1200);
        run("slide.hide", json!({}));
        pause(700);
        say("Operating Layer 0.2.0 · 실제 앱 화면 · 내용은 가상");
        let film = std::process::Command::new(&recorder)
            .arg(dir.join("film.mp4"))
            .arg("100")
            .arg(&captions)
            .arg(NOTES)
            .arg(pid.to_string())
            .spawn();
        let Ok(mut film) = film else { return app.exit(1) };
        for _ in 0..60 {
            if dir.join("captions.txt.on").exists() {
                break;
            }
            pause(100);
        }
        let t = Instant::now();
        let mark = |what: &str| eprintln!("tour {:>3}s {what}", t.elapsed().as_secs());
        let ambient = app.state::<Arc<crate::ambient_commands::Ambient>>().inner().clone();
        ambient.pose_song(&dir.join("표지.png"));
        run("ambient.set", json!({ "on": true, "onlyPlaying": false, "scene": "glass", "framing": "medium" }));
        if let Some(w) = windows("가상 원고") {
            let _ = os.activate_window(&w.id);
        }
        pause(3200);

        mark("slide over");
        say("Slide Over: 다른 앱을 옆에 띄웁니다");
        run("over.attach", json!({ "id": windows("가상 자료").map(|w| w.id) }));
        pause(3200);
        if let Some(w) = windows("가상 원고") {
            let _ = os.activate_window(&w.id);
        }
        say("원래 하던 일로 돌아가도 위에 남습니다");
        pause(2600);
        say("밀어 넣고, 다시 부릅니다 (Option+Shift+O)");
        run("over.toggle", json!({}));
        pause(1700);
        run("over.toggle", json!({}));
        pause(2400);
        run("over.toggle", json!({}));
        crate::over::release_all(&app);
        pause(700);

        mark("palette");
        say("명령 찾기: 초성으로도 찾습니다 (Control+Shift+Space)");
        // Never the plain list: it names the windows the user has open.
        script("localStorage.setItem('palette.look', 'ring')");
        run("palette.toggle", json!({}));
        pause(2300);
        script("(() => { const i = document.querySelector('.palette input'); if (!i) return; i.value = 'ㅌㅇㅁ'; i.dispatchEvent(new Event('input', { bubbles: true })); })()");
        pause(2300);
        run("palette.toggle", json!({}));
        pause(600);

        mark("windows");
        say("창을 절반씩, 다시 원래대로");
        if let Some(w) = windows("가상 원고") {
            let _ = os.activate_window(&w.id);
            pause(400);
            run("window.snap", json!({ "id": w.id, "preset": "left_half" }));
            pause(1300);
            if let Some(r) = windows("가상 자료") {
                run("window.snap", json!({ "id": r.id, "preset": "right_half" }));
                pause(1700);
                run("window.restore", json!({ "id": r.id }));
            }
            run("window.restore", json!({ "id": w.id }));
        }
        pause(1300);

        mark("drop");
        say("Drop Ring: 사진을 WebP로. 원본은 그대로");
        app.state::<Arc<crate::file_commands::Files>>().take(&[dir.join("사진.png")]);
        run("drop.toggle", json!({}));
        pause(2300);
        run("files.enqueue", json!({ "action": { "action": "convert_image", "format": "webp", "quality": 85 } }));
        pause(3200);
        run("slide.hide", json!({}));
        pause(500);

        mark("dial");
        say("모서리 다이얼: 음량, 밝기, 타이머. 떼어 내 둘 수도 있습니다");
        run("quick.toggle", json!({ "page": "dial" }));
        pause(1500);
        let hub = ol_platform_macos::probe::spot(pid.cast_signed(), "AXButton", "음량");
        if let Some(r) = hub {
            let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            if ol_platform_macos::probe::on_top(pid.cast_signed(), x, y) {
                ol_platform_macos::probe::drag((x, y), (820.0, 330.0));
            }
        }
        pause(2000);
        run("slide.hide", json!({}));
        pause(400);

        mark("today");
        say("오늘: 지금, 하루, 그리고 필요한 것");
        run("slide.toggle", json!({ "page": "today" }));
        pause(3000);
        script("window.dispatchEvent(new CustomEvent('ol:view', { detail: 'weather' }))");
        pause(1500);
        script("window.dispatchEvent(new CustomEvent('ol:view', { detail: '' }))");
        pause(900);
        say("진행: 타이머와 AI 작업 상태");
        run("timer.start", json!({ "plan": { "kind": "countdown", "seconds": 1500 } }));
        run("slide.toggle", json!({ "page": "progress" }));
        pause(3600);
        run("timer.reset", json!({}));
        say("쉬는 시간: 직접 만든 체스");
        run("slide.toggle", json!({ "page": "games" }));
        pause(1100);
        click("체스");
        pause(900);
        click("새 판");
        pause(500);
        click("e2 ");
        pause(500);
        click("e4 ");
        pause(3000);
        run("slide.hide", json!({}));
        pause(500);

        mark("bureau");
        say("문서 도구: 개인정보를 찾아 가린 사본을 만듭니다");
        run("surface.show", json!({ "page": "bureau" }));
        pause(1900);
        click("가리기");
        pause(1200);
        click(" 보기");
        pause(3000);
        let id = run("bureau.state", json!({}))["papers"][0]["id"].clone();
        run(
            "bureau.run",
            json!({ "ids": [id], "work": { "kind": "mask", "kinds": ["resident", "phone", "email"], "words": ["홍가상"], "letters": false } }),
        );
        pause(700);
        script("document.querySelector('.content')?.scrollTo({ top: 99999, behavior: 'smooth' })");
        pause(3200);

        mark("operator");
        say("자동 실행: 할 일을 먼저 보여 주고, 한 번에 합니다");
        let steps = [
            json!({ "kind": "do", "action": "timer.start", "args": { "minutes": 25 } }),
            json!({ "kind": "do", "action": "check.add", "args": { "text": "물 마시기" } }),
            json!({ "kind": "do", "action": "note.add", "args": { "text": "아침 시작" } }),
        ];
        let nodes: Vec<Value> = steps.into_iter().enumerate().map(|(i, w)| json!({ "id": format!("s{i}"), "work": w, "after": if i > 0 { vec![format!("s{}", i - 1)] } else { vec![] } })).collect();
        run(
            "workflow.save",
            json!({ "id": null, "name": "아침 준비", "trigger": { "kind": "manual" }, "nodes": nodes }),
        );
        run("surface.show", json!({ "page": "operator" }));
        pause(1900);
        click("보기");
        pause(2600);
        click("지금 하기");
        pause(2800);
        run("timer.reset", json!({}));

        mark("scene");
        say("음악 데스크톱: 표지의 색이 번집니다 (곡은 가상)");
        run("surface.hide", json!({}));
        if let Some(w) = windows("가상 원고") {
            let _ = os.set_minimized(&w.id, true);
        }
        if let Some(w) = windows("가상 자료") {
            let _ = os.set_minimized(&w.id, true);
        }
        pause(3000);
        run("ambient.set", json!({ "scene": "cards" }));
        pause(2600);
        run("ambient.set", json!({ "scene": "pixels" }));
        pause(2600);
        say("계정 없이, 이 컴퓨터 안에서. 쉴 때 메모리 약 11MB");
        pause(3000);
        mark("end");
        say("END");
        let _ = film.wait();
        run("ambient.set", json!({ "on": false }));
        let _ = std::fs::write(dir.join("done"), "ok");
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn tour(_: &tauri::AppHandle, _: &Arc<dyn PlatformAdapter>) -> bool {
    false
}

/// Export, then leaving for good, on the demo data only.
/// `--erase-test <result.json> <folder>`
#[cfg(target_os = "macos")]
fn erase_test(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--erase-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let state = app.state::<Arc<crate::app::App>>().inner().clone();
    if !state.demo {
        return false;
    }
    let (app, out, dir) = (app.clone(), out.clone(), std::path::PathBuf::from(dir));
    std::thread::spawn(move || {
        pause(900);
        let run = |id: &str, name: &str, args: Value| {
            serde_json::to_value(crate::commands::run(&app, id, "local-ui", name, args)).unwrap_or_default()
        };
        run("e1", "modules.set", json!({ "id": "agent", "enabled": true }));
        run("e2", "modules.set", json!({ "id": "focus", "enabled": true }));
        run("e3", "agent.connect", json!({ "connected": true }));
        run("e4", "items.put", json!({ "kind": "note", "id": null, "body": { "text": "내보낼 메모" } }));
        let exported = crate::data::export(&state, &dir.join("데이터.db")).is_ok();
        let refused = run("e5", "data.erase", json!({ "confirm": "네" }));
        let _ =
            std::fs::write(&out, format!("{:#}\n", json!({ "exported": exported, "withoutTheWord": refused["code"] })));
        run("e6", "data.erase", json!({ "confirm": "삭제" }));
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn erase_test(_: &tauri::AppHandle) -> bool {
    false
}

/// Office documents through the real commands, on files the test script and this function made.
/// `--bureau-test <result.json> <folder>`
#[cfg(target_os = "macos")]
fn bureau_test(app: &tauri::AppHandle) -> bool {
    use std::path::{Path, PathBuf};
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--bureau-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), PathBuf::from(dir));
    std::thread::spawn(move || {
        pause(900);
        let mut n = 0;
        let pid = std::process::id();
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("bu-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        run("modules.set", json!({ "id": "bureau", "enabled": true }));
        let me = app.state::<Arc<crate::bureau::Bureau>>().inner().clone();
        let mut log = Vec::new();
        // 73 people in three files, one of them twice, one value missing.
        for file in 0..3 {
            let name = if file == 0 { "이름" } else { "성 명" };
            let mut rows = vec![
                vec!["2026년 가상 평가".into()],
                ["번호", name, "점수", "총평", "보완할 점"].map(String::from).to_vec(),
            ];
            for i in (0..74).filter(|i| i % 3 == file) {
                let id = i % 73;
                rows.push(vec![
                    id.to_string(),
                    format!("가상인{id:02}"),
                    (60 + id % 40).to_string(),
                    if i == 5 { String::new() } else { format!("총평 {i}") },
                    if i % 2 == 0 { format!("보완 {i}") } else { String::new() },
                ]);
            }
            let _ = ol_bureau::write_xlsx(&dir.join(format!("평가{file}.xlsx")), &[("평가".into(), rows)]);
        }
        let mut old: Vec<Vec<String>> = (0..50).map(|i| vec![format!("항목 {i}"), i.to_string()]).collect();
        let _ = ol_bureau::write_csv(&dir.join("이전.csv"), &old);
        old.remove(10);
        old[20][1] = "999".into();
        let _ = ol_bureau::write_csv(&dir.join("이후.csv"), &old);
        let _ = std::fs::write(dir.join("깨짐.docx"), b"PK\x03\x04 not really a document");
        let _ = std::fs::write(dir.join("바뀔것.txt"), "010-0000-0000");
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| !["json", "log"].iter().any(|x| e == *x)))
            .collect();
        paths.sort();
        let before: Vec<Option<String>> = paths.iter().map(|p| ol_file::output::sha256(p).ok()).collect();
        let added = me.add(&paths);
        let state = run("bureau.state", json!({}))["value"].clone();
        let id = |name: &str| {
            state["papers"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| p["name"] == name)
                .map_or(json!(0), |p| p["id"].clone())
        };
        let formats: Vec<String> = state["papers"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| format!("{}={}", p["name"].as_str().unwrap_or(""), p["format"].as_str().unwrap_or("")))
            .collect();
        log.push(json!({ "added": formats, "refused": added["problems"] }));
        let all = json!(["resident", "phone"]);
        let mut looks = Vec::new();
        for (name, letters) in
            [("글.docx", false), ("글.pdf", false), ("찍은것.png", false), ("찍은것.png", true), ("서식.hwp", false)]
        {
            let v =
                run("bureau.look", json!({ "id": id(name), "letters": letters, "kinds": all, "words": ["홍가상"] }));
            let v = &v["value"];
            looks.push(json!({ "file": name, "letters": letters, "lines": v["total"], "first": v["lines"].as_array().map(|l| l.iter().take(4).cloned().collect::<Vec<_>>()), "counts": v["counts"], "warnings": v["warnings"] }));
        }
        log.push(json!({ "looks": looks }));
        let wait = |ids: &Value| {
            let ids: Vec<u64> = ids.as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
            for _ in 0..300 {
                if ids.iter().all(|i| me.queue.get(*i).is_none_or(|j| j.status.is_over())) {
                    break;
                }
                pause(100);
            }
            ids
        };
        let results = |run: &mut dyn FnMut(&str, Value) -> Value, what: &str, ids: Value, work: Value| {
            let r = run("bureau.run", json!({ "ids": ids, "work": work }));
            let ids = wait(&r["value"]);
            let s = run("bureau.state", json!({}))["value"]["jobs"].clone();
            let mine: Vec<Value> = s
                .as_array()
                .into_iter()
                .flatten()
                .filter(|j| ids.iter().any(|i| j["id"] == *i))
                .map(|j| json!([j["title"], j["status"], j["file"], j["said"], j["error"]]))
                .collect();
            json!({ "did": what, "error": r["message"], "jobs": mine })
        };
        let people = json!([id("평가0.xlsx"), id("평가1.xlsx"), id("평가2.xlsx")]);
        log.push(json!({ "headings": run("bureau.headings", json!({ "ids": people }))["value"] }));
        let col = |n: &str, k: &str, required: bool, aliases: Value| json!({ "name": n, "aliases": aliases, "required": required, "kind": k });
        let schema = json!({ "columns": [col("번호", "number", true, json!([])), col("이름", "text", true, json!(["성명"])), col("점수", "number", true, json!([])), col("총평", "text", true, json!([])), col("보완할 점", "text", false, json!([]))], "keys": ["번호", "이름"] });
        log.push(results(
            &mut run,
            "merge",
            people.clone(),
            json!({ "kind": "merge", "schema": schema, "letters": false }),
        ));
        log.push(results(
            &mut run,
            "report",
            people.clone(),
            json!({ "kind": "report", "schema": schema, "title": "가상 평가 결과", "out": "docx", "letters": false }),
        ));
        log.push(results(&mut run, "report-md", people, json!({ "kind": "report", "schema": schema, "title": "가상 평가 결과", "out": "markdown", "letters": false })));
        log.push(results(
            &mut run,
            "compare",
            json!([id("이전.csv"), id("이후.csv")]),
            json!({ "kind": "compare", "letters": false }),
        ));
        let take = json!([id("글.docx"), id("글.pdf"), id("서식.hwp"), id("평가0.xlsx")]);
        log.push(results(&mut run, "take", take, json!({ "kind": "take", "out": "xlsx", "letters": false })));
        // One of the batch disappears: the others must still be done, and it works again once it is back.
        let (gone, aside) = (dir.join("바뀔것.txt"), dir.join("치움"));
        let _ = std::fs::rename(&gone, &aside);
        let mask = json!([id("글.docx"), id("글.pdf"), id("글.txt"), id("찍은것.png"), id("바뀔것.txt")]);
        log.push(results(
            &mut run,
            "mask",
            mask,
            json!({ "kind": "mask", "kinds": all, "words": ["홍가상"], "letters": true }),
        ));
        let _ = std::fs::rename(&aside, &gone);
        let failed = run("bureau.state", json!({}))["value"]["jobs"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|j| j["status"] == "failed")
            .map_or(json!(0), |j| j["id"].clone());
        let again = run("bureau.retry", json!({ "job": failed }))["value"].clone();
        wait(&json!([again]));
        let s = run("bureau.state", json!({}))["value"]["jobs"].clone();
        log.push(json!({ "retried": s.as_array().into_iter().flatten().find(|j| j["id"] == again).map(|j| json!([j["status"], j["file"], j["said"]])) }));
        log.push(results(
            &mut run,
            "evidence",
            json!([id("글.docx"), id("글.txt"), id("평가0.xlsx")]),
            json!({ "kind": "evidence" }),
        ));
        // The third line of the PDF is taken out, the one with the made-up resident number. The others must stay.
        let pdf = id("글.pdf");
        let page = run("bureau.page", json!({ "id": pdf, "page": 1 }))["value"].clone();
        let area = json!([1, 0, 53, 1000, 69]);
        let done = results(
            &mut run,
            "raster",
            json!([pdf]),
            json!({ "kind": "raster", "digest": page["digest"], "areas": [area] }),
        );
        let out_pdf = dir.join(done["jobs"][0][2].as_str().unwrap_or("없음"));
        let stale = run(
            "bureau.run",
            json!({ "ids": [pdf], "work": { "kind": "raster", "digest": "0".repeat(64), "areas": [area] } }),
        );
        wait(&stale["value"]);
        let added = {
            me.add(std::slice::from_ref(&out_pdf));
            run("bureau.state", json!({}))["value"]["papers"]
                .as_array()
                .and_then(|l| l.last().cloned())
                .unwrap_or_default()
        };
        let read = |run: &mut dyn FnMut(&str, Value) -> Value, letters: bool| {
            run("bureau.look", json!({ "id": added["id"], "letters": letters, "kinds": [], "words": [] }))["value"]
                ["lines"]
                .as_array()
                .map(|l| l.iter().map(|x| x["text"].clone()).collect::<Vec<_>>())
        };
        let (layer, seen) = (read(&mut run, false), read(&mut run, true));
        log.push(json!({ "pdf": done, "textLeft": layer, "seenByReading": seen }));
        run("bureau.remove", json!({ "ids": [added["id"]] }));
        let after: Vec<Option<String>> = paths.iter().map(|p| ol_file::output::sha256(p).ok()).collect();
        log.push(json!({ "originalsUnchanged": before == after, "originals": paths.len() }));
        let shot = |name: &str| {
            if let Some(w) = ol_platform_macos::probe::window_of(pid.cast_signed()) {
                let to = Path::new(&dir).join(name).display().to_string();
                let args = ["-x", "-o", "-l", &w.to_string(), &to].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        // The helper: a stand-in on this computer that writes down what it was told.
        let door = std::net::TcpListener::bind("127.0.0.1:0").ok();
        let port = door.as_ref().and_then(|d| d.local_addr().ok()).map_or(1, |a| a.port());
        let told: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let ear = told.clone();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for mut c in door.iter().flat_map(|d| d.incoming()).flatten() {
                let _ = c.set_read_timeout(Some(Duration::from_millis(400)));
                let mut all = Vec::new();
                let _ = c.read_to_end(&mut all);
                if let Ok(mut e) = ear.lock() {
                    e.push(String::from_utf8_lossy(&all).into_owned());
                }
                let body = r#"{"message":{"content":"가상 회의를 요약했습니다."},"done_reason":"stop","prompt_eval_count":9,"eval_count":5}"#;
                let _ = write!(c, "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{body}");
            }
        });
        let ask = json!({ "instruction": "요약하기", "paper": id("글.docx"), "words": ["홍가상"] });
        run(
            "ai.configure",
            json!({ "provider": "none", "model": "claude-opus-5-6", "localPort": port, "localModel": "", "perDay": 20 }),
        );
        let off = run("ai.prepare", ask.clone());
        let used = run("ai.status", json!({}))["value"]["usedToday"].as_u64().unwrap_or(0);
        let prefs = |provider: &str, day: u64| json!({ "provider": provider, "model": "claude-opus-5-6", "localPort": port, "localModel": "stand-in", "perDay": day });
        run("ai.configure", prefs("local", used + 2));
        let ready = run("ai.prepare", ask.clone())["value"].clone();
        let quiet = told.lock().map_or(9, |t| t.len());
        let answer = run("ai.send", json!({ "ticket": ready["ticket"] }))["value"].clone();
        let again = run("ai.send", json!({ "ticket": ready["ticket"] }));
        let heard = told.lock().map(|t| t.join("\n")).unwrap_or_default();
        run("modules.set", json!({ "id": "operator", "enabled": true }));
        run("modules.set", json!({ "id": "focus", "enabled": true }));
        let step = |outside: bool| json!([{ "id": "a", "work": { "kind": "ai", "instruction": "요약", "file": dir.join("글.txt"), "outside": outside }, "after": [] }]);
        let flow = run(
            "workflow.save",
            json!({ "id": null, "name": "AI 요약", "trigger": { "kind": "manual" }, "nodes": step(false) }),
        )["value"]
            .clone();
        let by_flow = run("workflow.run", json!({ "id": flow }))["value"]["steps"][0].clone();
        let spent = run("workflow.run", json!({ "id": flow }))["value"]["steps"][0].clone();
        let sent = told.lock().map_or(0, |t| t.len());
        // Claude chosen, with a made-up key: the step without consent must not even try.
        run("ai.key", json!({ "key": "not-a-real-key-000000000000" }));
        run("ai.configure", prefs("claude", 200));
        let refused = run("workflow.run", json!({ "id": flow }))["value"]["steps"][0].clone();
        let shown = run("ai.prepare", ask)["value"].clone();
        run("ai.key", json!({ "key": null }));
        let no_key = run("ai.send", json!({ "ticket": shown["ticket"] }));
        run("ai.configure", prefs("none", 20));
        run("workflow.delete", json!({ "id": flow }));
        let leaked = ["000101", "0000-0000", "홍가상"].iter().any(|x| heard.contains(x));
        log.push(json!({ "ai": { "whileOff": off["code"], "shown": ready, "sentByLooking": quiet, "answer": answer, "ticketTwice": again["code"],
            "leaked": (leaked), "toolsOffered": heard.contains("tools"), "requests": sent,
            "byWorkflow": by_flow, "overLimit": spent["said"], "outsideWithoutConsent": refused["said"], "claudePreview": [shown["to"], shown["outside"], shown["mostDollars"]], "withoutKey": no_key["code"] } }));
        run("slide.hide", json!({}));
        run("surface.show", json!({ "page": "bureau" }));
        pause(1500);
        shot("screen.png");
        // The page for taking things out of a PDF, used by its number fields, and the one for joining tables.
        let script = |text: &str| app.webview_windows().values().for_each(|w| drop(w.eval(text)));
        let only = |name: &str| {
            format!("document.querySelectorAll('input[aria-label$=\"선택\"]').forEach((i) => {{ if (i.checked !== i.ariaLabel.startsWith('{name}')) i.click(); }})")
        };
        let tab = |name: &str| {
            format!("[...document.querySelectorAll('.tabs button')].find((b) => b.textContent === '{name}')?.click()")
        };
        let down = "document.querySelector('.work')?.scrollIntoView({ block: 'center' })";
        script(&only("글.pdf"));
        script(&tab("가리기"));
        pause(1200);
        script("document.querySelector('details summary').click(); setTimeout(() => [...document.querySelectorAll('details button')].at(-1).click(), 200)");
        pause(600);
        script(down);
        pause(300);
        shot("pdf.png");
        script(&only("평가"));
        script(&tab("취합·보고서"));
        pause(300);
        script("[...document.querySelectorAll('button')].find((b) => b.textContent === '표 찾기')?.click()");
        pause(700);
        script("[...document.querySelectorAll('button')].find((b) => b.textContent === '미리보기')?.click()");
        pause(1200);
        script(down);
        pause(300);
        shot("merge.png");
        script(&only("글.docx"));
        script(&tab("가리기"));
        pause(200);
        script("[...document.querySelectorAll('.row')].find((r) => r.textContent.trim().startsWith('글.docx'))?.querySelector('button')?.click()");
        pause(900);
        script(down);
        pause(300);
        shot("mask.png");
        run("surface.show", json!({ "page": "ai" }));
        pause(700);
        shot("ai.png");
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn bureau_test(_: &tauri::AppHandle) -> bool {
    false
}

/// Workflows through the real commands, and what an approved program can and cannot do.
/// `--operator-test <result.json> <folder>`
#[cfg(target_os = "macos")]
fn operator_test(app: &tauri::AppHandle) -> bool {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--operator-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), PathBuf::from(dir));
    std::thread::spawn(move || {
        pause(900);
        let mut n = 0;
        let pid = std::process::id();
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("op-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let mut log = Vec::new();
        let asked = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let (h, list, folder) = (app.clone(), asked.clone(), dir.clone());
        std::thread::spawn(move || {
            let mut n = 0;
            let mut run = |name: &str, args: Value| {
                n += 1;
                serde_json::to_value(crate::commands::run(&h, &format!("op-ask-{pid}-{n}"), "local-ui", name, args))
                    .unwrap_or_default()
            };
            loop {
                pause(150);
                let q = run("ask.get", json!({}))["value"].clone();
                if q.is_null() {
                    continue;
                }
                let mut seen = list.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                pause(if seen.is_empty() { 1300 } else { 150 });
                let first = seen.is_empty().then(|| ol_platform_macos::probe::window_of(pid.cast_signed())).flatten();
                if let Some(w) = first {
                    let args = ["-x", "-o", "-l", &w.to_string(), &format!("{}/question.png", folder.display())]
                        .map(str::to_owned);
                    let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
                }
                // Everything is allowed but the one that says so in its name.
                let yes = !q["title"].as_str().is_some_and(|t| t.contains("거절"));
                run("ask.answer", json!({ "id": q["id"], "yes": yes }));
                seen.push(json!([q["title"], q["lines"].as_array().map(Vec::len), yes]));
                drop(seen);
                pause(300);
            }
        });
        for m in ["window", "system", "focus", "flow", "operator"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        let old = run("workflow.list", json!({}))["value"].clone();
        for w in old["workflows"].as_array().into_iter().flatten() {
            run("workflow.delete", json!({ "id": w["workflow"]["id"] }));
        }
        for s in old["scripts"].as_array().into_iter().flatten() {
            run("script.forbid", json!({ "id": s["id"] }));
        }
        let make = |steps: Vec<Value>| -> Vec<Value> {
            steps.into_iter().enumerate().map(|(i, w)| json!({ "id": format!("s{i}"), "work": w, "after": if i > 0 { vec![format!("s{}", i - 1)] } else { vec![] } })).collect()
        };
        let act = |a: &str, args: Value| json!({ "kind": "do", "action": a, "args": args });
        let volume = |run: &mut dyn FnMut(&str, Value) -> Value| {
            run("control.get", json!({}))["value"]["audio"]["level"].as_f64()
        };
        let before = volume(&mut run);
        let target = if before.is_some_and(|v| v > 0.4) { 25 } else { 45 };
        let id = run("workflow.save", json!({ "id": null, "name": "아침 준비", "trigger": { "kind": "manual" }, "nodes": make(vec![
            act("volume.set", json!({ "percent": target })), act("timer.start", json!({ "minutes": 5 })), act("check.add", json!({ "text": "물 마시기" })), json!({ "kind": "wait", "seconds": 1 }),
            act("note.add", json!({ "text": "아침 시작" })) ]) }))["value"].clone();
        let plan = run("workflow.preview", json!({ "id": id }))["value"].clone();
        let quiet = volume(&mut run) == before;
        let r = run("workflow.run", json!({ "id": id }))["value"].clone();
        let after = volume(&mut run);
        let timer = run("timer.view", json!({}))["value"]["phase"].clone();
        let undo = run("workflow.undo", json!({ "run": r["run"] }))["value"].clone();
        run("timer.reset", json!({}));
        log.push(json!({ "previewSteps": plan["steps"].as_array().map(Vec::len), "reach": plan["reach"], "previewChangedNothing": quiet,
            "outcomes": r["steps"].as_array().map(|l| l.iter().map(|s| s["outcome"].clone()).collect::<Vec<_>>()), "volume": [json!(before), json!(target), json!(after), json!(volume(&mut run))], "timer": timer, "undo": undo }));
        // A failed step holds back what follows; other branches go on. A condition that does not hold is no failure.
        let branches = json!([
            { "id": "a", "work": act("app.open", json!({ "app": "com.example.nothing" })), "after": [] },
            { "id": "b", "work": act("note.add", json!({ "text": "오면 안 됨" })), "after": ["a"] },
            { "id": "c", "work": { "kind": "if_app", "id": "com.example.nothing", "running": true }, "after": [] },
            { "id": "d", "work": act("note.add", json!({ "text": "이것도" })), "after": ["c"] },
            { "id": "e", "work": act("check.add", json!({ "text": "혼자서도 됨" })), "after": [] } ]);
        let id = run(
            "workflow.save",
            json!({ "id": null, "name": "갈래", "trigger": { "kind": "manual" }, "nodes": branches }),
        )["value"]
            .clone();
        let r = run("workflow.run", json!({ "id": id }))["value"].clone();
        let mut got: Vec<String> = r["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| format!("{}:{}", s["id"].as_str().unwrap_or(""), s["outcome"].as_str().unwrap_or("")))
            .collect();
        got.sort();
        let ring = run(
            "workflow.save",
            json!({ "id": null, "name": "고리", "trigger": { "kind": "manual" }, "nodes": [
            { "id": "a", "work": { "kind": "wait", "seconds": 1 }, "after": ["b"] }, { "id": "b", "work": { "kind": "wait", "seconds": 1 }, "after": ["a"] }] }),
        );
        let evil = run(
            "workflow.save",
            json!({ "id": null, "name": "나쁜 것", "trigger": { "kind": "manual" }, "nodes": make(vec![act("app.quit", json!({}))]) }),
        );
        log.push(json!({ "branches": got, "ringRefused": ring["code"], "unlistedRefused": evil["code"] }));
        // Stopping in the middle, and the pause switch.
        let id = run("workflow.save", json!({ "id": null, "name": "긴 것", "trigger": { "kind": "manual" }, "nodes": make(vec![json!({ "kind": "wait", "seconds": 60 }), act("note.add", json!({ "text": "늦음" }))]) }))["value"].clone();
        let (h, i) = (app.clone(), id.clone());
        let t = Instant::now();
        let long = std::thread::spawn(move || {
            serde_json::to_value(crate::commands::run(
                &h,
                &format!("op-long-{pid}"),
                "local-ui",
                "workflow.run",
                json!({ "id": i }),
            ))
            .unwrap_or_default()
        });
        pause(500);
        let twice = run("workflow.run", json!({ "id": id }));
        run("workflow.stop", json!({ "id": id }));
        let stopped = long.join().unwrap_or_default();
        log.push(json!({ "secondStartRefused": twice["code"], "stoppedAfterMs": t.elapsed().as_millis(), "outcomes": stopped["value"]["steps"].as_array().map(|l| l.iter().map(|s| s["outcome"].clone()).collect::<Vec<_>>()) }));
        // By itself: a timer that ends, and a folder.
        let id = run("workflow.save", json!({ "id": null, "name": "타이머 뒤", "trigger": { "kind": "timer_done" }, "nodes": make(vec![act("check.add", json!({ "text": "타이머가 불렀음" }))]) }))["value"].clone();
        run("workflow.enable", json!({ "id": id, "on": true }));
        let inbox = dir.join("들어온 것");
        let _ = std::fs::create_dir_all(&inbox);
        let id = run("workflow.save", json!({ "id": null, "name": "폴더 뒤", "trigger": { "kind": "folder", "folder": inbox }, "nodes": make(vec![act("check.add", json!({ "text": "폴더가 불렀음" }))]) }))["value"].clone();
        run("workflow.enable", json!({ "id": id, "on": true }));
        pause(600);
        run("timer.start", json!({ "plan": { "kind": "countdown", "seconds": 1 } }));
        let _ = std::fs::write(inbox.join("a.txt"), "x");
        pause(4200);
        run("timer.reset", json!({}));
        let list =
            run("items.list", json!({ "kind": "check", "today": "2026-12-25", "query": null }))["value"].to_string();
        log.push(json!({ "timerStartedIt": list.contains("타이머가 불렀음"), "folderStartedIt": list.contains("폴더가 불렀음") }));
        // By the clock: at the next full minute.
        use tauri::Manager;
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let offset = app.state::<Arc<crate::app::App>>().platform.local_offset(at);
        let due = ((at + i64::from(offset) * 60) / 60 + 1).rem_euclid(1440);
        let id = run("workflow.save", json!({ "id": null, "name": "정각", "trigger": { "kind": "daily", "hour": due / 60, "minute": due % 60, "weekdays": [true, true, true, true, true, true, true] }, "nodes": make(vec![act("check.add", json!({ "text": "시계가 불렀음" }))]) }))["value"].clone();
        run("workflow.enable", json!({ "id": id, "on": true }));
        let mut late = None;
        for _ in 0..140 {
            pause(500);
            let runs = run("workflow.list", json!({}))["value"]["runs"].clone();
            if runs.as_array().into_iter().flatten().any(|r| r["name"] == "정각") {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs() as i64);
                late = Some(now - (at / 60 + 1) * 60);
                break;
            }
        }
        run("workflow.enable", json!({ "id": id, "on": false }));
        log.push(json!({ "clockStartedItSecondsAfterTheMinute": late }));
        // A program: only what was allowed.
        let work = dir.join("작업");
        let _ = std::fs::create_dir_all(&work);
        let script = dir.join("probe.sh");
        let outside = dir.join("밖.txt");
        // Something to connect to, so that "refused by the sandbox" and "nobody there" can be told apart.
        let door = std::net::TcpListener::bind("127.0.0.1:0").ok();
        let port = door.as_ref().and_then(|d| d.local_addr().ok()).map_or(1, |a| a.port());
        if let Some(d) = door {
            std::thread::spawn(move || d.incoming().for_each(drop));
        }
        let letter = dir.join("남의 문서.txt");
        let _ = std::fs::write(&letter, "x");
        let text = format!(
            r#"#!/bin/sh
o() {{ if eval "$2" >/dev/null 2>&1; then printf '%s=yes ' "$1"; else printf '%s=no ' "$1"; fi; }}
o inside 'echo x > ./안.txt'
o outside 'echo x > "{}"'
o network '/usr/bin/curl -m 2 -s http://127.0.0.1:{} ; [ $? -ne 7 ]'
o keychain '/usr/bin/security find-generic-password -s "Operating Layer"'
o screen '/usr/sbin/screencapture -x ./shot.png; [ -s ./shot.png ]'
o ssh 'ls "{}/.ssh/"'
o documents 'cat "{}"'
printf 'home=[%s] arg=[%s]' "$HOME" "$1"
"#,
            outside.display(),
            port,
            std::env::var("HOME").unwrap_or_default(),
            letter.display()
        );
        let _ = std::fs::write(&script, text);
        let _ = std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755));
        let look = crate::operator::look_at(&script).unwrap_or_default();
        let wrong = run(
            "script.allow",
            json!({ "name": "시험", "path": script, "sha256": "0".repeat(64), "args": [], "folder": work, "network": false, "seconds": 20 }),
        );
        run(
            "script.allow",
            json!({ "name": "시험", "path": script, "sha256": look["sha256"], "args": ["$(id); `id`"], "folder": work, "network": false, "seconds": 20 }),
        );
        // The same program with the network allowed must get through, or the check above would prove nothing.
        run(
            "script.allow",
            json!({ "name": "시험(인터넷)", "path": script, "sha256": look["sha256"], "args": [], "folder": work, "network": true, "seconds": 20 }),
        );
        let both = run("workflow.list", json!({}))["value"]["scripts"].clone();
        let open = run("workflow.save", json!({ "id": null, "name": "프로그램(인터넷)", "trigger": { "kind": "manual" }, "nodes": make(vec![json!({ "kind": "script", "id": both[1]["id"] })]) }))["value"].clone();
        let online = run("workflow.run", json!({ "id": open }))["value"]["steps"][0]["said"].clone();
        run("script.forbid", json!({ "id": both[1]["id"] }));
        let sid = both[0]["id"].clone();
        let id = run("workflow.save", json!({ "id": null, "name": "프로그램", "trigger": { "kind": "manual" }, "nodes": make(vec![json!({ "kind": "script", "id": sid })]) }))["value"].clone();
        let r = run("workflow.run", json!({ "id": id }))["value"].clone();
        let _ = std::fs::OpenOptions::new()
            .append(true)
            .open(&script)
            .and_then(|mut f| std::io::Write::write_all(&mut f, b"# changed\n"));
        let changed = run("workflow.run", json!({ "id": id }))["value"]["steps"][0]["said"].clone();
        let slow = dir.join("slow.sh");
        let _ = std::fs::write(&slow, "#!/bin/sh\nexec /bin/sleep 30\n");
        let _ = std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755));
        let look = crate::operator::look_at(&slow).unwrap_or_default();
        run(
            "script.allow",
            json!({ "name": "느림", "path": slow, "sha256": look["sha256"], "args": [], "folder": null, "network": false, "seconds": 2 }),
        );
        let sid = run("workflow.list", json!({}))["value"]["scripts"][1]["id"].clone();
        let id = run("workflow.save", json!({ "id": null, "name": "느린 프로그램", "trigger": { "kind": "manual" }, "nodes": make(vec![json!({ "kind": "script", "id": sid })]) }))["value"].clone();
        let t = Instant::now();
        let late = run("workflow.run", json!({ "id": id }))["value"]["steps"][0]["outcome"].clone();
        log.push(json!({ "wrongHashRefused": wrong["code"], "said": r["steps"][0]["said"], "withNetwork": online.as_str().map(|s| s.contains("network=yes")), "outsideExists": outside.exists(), "afterChange": changed, "tooSlow": late, "cutAfterMs": t.elapsed().as_millis() }));
        // Saying no: the program does not run at all.
        let mark = dir.join("거절했는데.txt");
        let denied = dir.join("denied.sh");
        let _ = std::fs::write(&denied, "#!/bin/sh\necho x > ./거절했는데.txt\n");
        let _ = std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o755));
        let look = crate::operator::look_at(&denied).unwrap_or_default();
        run(
            "script.allow",
            json!({ "name": "거절", "path": denied, "sha256": look["sha256"], "args": [], "folder": dir, "network": false, "seconds": 5 }),
        );
        let sid = run("workflow.list", json!({}))["value"]["scripts"]
            .as_array()
            .and_then(|l| l.last().cloned())
            .unwrap_or_default()["id"]
            .clone();
        let id = run("workflow.save", json!({ "id": null, "name": "거절하는 프로그램", "trigger": { "kind": "manual" }, "nodes": make(vec![json!({ "kind": "script", "id": sid })]) }))["value"].clone();
        let r = run("workflow.run", json!({ "id": id }))["value"]["steps"][0].clone();
        log.push(json!({ "saidNo": r["outcome"], "said": r["said"], "ranAnyway": mark.exists() }));
        // Leaves something running behind that holds on to its output.
        let behind = dir.join("behind.sh");
        let _ = std::fs::write(&behind, "#!/bin/sh\n/bin/sleep 47 &\necho 담당 010-0000-0000\n");
        let _ = std::fs::set_permissions(&behind, std::fs::Permissions::from_mode(0o755));
        let look = crate::operator::look_at(&behind).unwrap_or_default();
        run(
            "script.allow",
            json!({ "name": "뒤에 남김", "path": behind, "sha256": look["sha256"], "args": [], "folder": null, "network": false, "seconds": 20 }),
        );
        let sid = run("workflow.list", json!({}))["value"]["scripts"]
            .as_array()
            .and_then(|l| l.last().cloned())
            .unwrap_or_default()["id"]
            .clone();
        let id = run("workflow.save", json!({ "id": null, "name": "뒤에 남기는 프로그램", "trigger": { "kind": "manual" }, "nodes": make(vec![json!({ "kind": "script", "id": sid })]) }))["value"].clone();
        let t = Instant::now();
        let r = run("workflow.run", json!({ "id": id }))["value"]["steps"][0].clone();
        let left = std::process::Command::new("/usr/bin/pgrep")
            .args(["-f", "/bin/sleep 47"])
            .output()
            .is_ok_and(|o| !o.stdout.is_empty());
        log.push(json!({ "background": r, "ms": t.elapsed().as_millis(), "stillRunning": left }));
        log.push(json!({ "asked": *asked.lock().unwrap_or_else(std::sync::PoisonError::into_inner) }));
        run("slide.hide", json!({}));
        run("surface.show", json!({ "page": "operator" }));
        pause(1500);
        if let Some(w) = ol_platform_macos::probe::window_of(pid.cast_signed()) {
            let args =
                ["-x", "-o", "-l", &w.to_string(), &format!("{}/operator.png", dir.display())].map(str::to_owned);
            let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
        }
        // The launcher as a circle.
        run("surface.hide", json!({}));
        let apps = run("apps.list", json!({}))["value"].clone();
        let some: Vec<Value> = apps.as_array().into_iter().flatten().take(7).map(|a| a["id"].clone()).collect();
        run("dock.set", json!({ "ids": some }));
        run("palette.toggle", json!({}));
        pause(900);
        for w in app.webview_windows().values() {
            let _ = w.eval("document.querySelector('[aria-label=\"원형\"][aria-checked=\"false\"]')?.click()");
        }
        pause(700);
        if let Some(w) = ol_platform_macos::probe::window_of(pid.cast_signed()) {
            let args = ["-x", "-o", "-l", &w.to_string(), &format!("{}/ring.png", dir.display())].map(str::to_owned);
            let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
        }
        run("slide.hide", json!({}));
        for w in run("workflow.list", json!({}))["value"]["workflows"].as_array().into_iter().flatten() {
            run("workflow.enable", json!({ "id": w["workflow"]["id"], "on": false }));
        }
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn operator_test(_: &tauri::AppHandle) -> bool {
    false
}

/// Shows our Dock in each look, beside the untouched system Dock. `--bar-test <result.json> <folder for pictures>`
#[cfg(target_os = "macos")]
fn bar_test(app: &tauri::AppHandle) -> bool {
    // `--dock-away-test <keeper file> <seconds>`: puts the system Dock away and gives it back, or gets killed before.
    let away: Vec<String> = std::env::args().skip_while(|a| a != "--dock-away-test").skip(1).take(2).collect();
    if let [keeper, seconds] = away.as_slice() {
        let (app, keeper, seconds) = (app.clone(), keeper.clone(), seconds.parse().unwrap_or(3));
        std::thread::spawn(move || {
            // After the start-up tidying, which gives back a Dock nobody has taken yet.
            pause(900);
            let now = ol_platform_macos::dock_system::current();
            let r = ol_platform_macos::dock_system::put_away(now, std::path::Path::new(&keeper));
            eprintln!("away: {}", r.is_ok());
            pause(seconds * 1000);
            app.exit(0);
        });
        return true;
    }
    use ol_platform_macos::{dock, dock_system, probe};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--bar-test").skip(1).take(2).collect();
    let [out, shots] = args.as_slice() else { return false };
    let (app, out, shots) = (app.clone(), out.clone(), shots.clone());
    std::thread::spawn(move || {
        pause(700);
        let before = dock_system::current();
        let mut log: Vec<Value> = Vec::new();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            let id = format!("bar-test-{n}");
            serde_json::to_value(crate::commands::run(&app, &id, "local-ui", name, args)).unwrap_or_default()
        };
        run("modules.set", json!({ "id": "window", "enabled": true }));
        for (look, color) in
            [("marks", "#f2f2f5"), ("shades", "#ffffff"), ("marks", "#ffb14a"), ("original", "#ffffff")]
        {
            let t = Instant::now();
            let r = run("bar.set", json!({ "on": true, "look": look, "color": color }));
            let ms = t.elapsed().as_millis();
            let t = Instant::now();
            let items = dock::show_now().unwrap_or(0);
            let show = t.elapsed().as_millis();
            pause(450);
            let file = format!("{shots}/bar-{look}-{}.png", color.trim_start_matches('#'));
            let _ = std::process::Command::new("/usr/sbin/screencapture").args(["-x", &file]).status();
            log.push(json!({ "look": look, "color": color, "ok": r["ok"], "error": r["error"], "readMs": ms, "showMs": show, "items": items }));
        }
        // By pointer: away, then the edge, then away again.
        probe::point_at(700.0, 400.0);
        pause(900);
        let gone = !dock::is_out();
        probe::point_at(1.0, 400.0);
        pause(700);
        let came = dock::is_out();
        probe::point_at(40.0, 410.0);
        pause(400);
        let file = format!("{shots}/bar-hover.png");
        let _ = std::process::Command::new("/usr/sbin/screencapture").args(["-x", &file]).status();
        // One real click on Finder.
        let mac = ol_platform_macos::MacAdapter::default();
        let mut finder = None;
        if let Some((x, y)) = dock::icon_of("com.apple.finder") {
            let _ = ol_platform_macos::card::click(x, y, 1);
            pause(1200);
            finder = mac.foreground_window().ok().flatten().map(|w| w.app_id);
        }
        log.push(json!({ "frontAfterFinderClick": finder }));
        probe::point_at(700.0, 400.0);
        pause(900);
        log.push(json!({ "leaves": gone, "edgeCalls": came, "leavesAgain": !dock::is_out(),
                         "systemDockUntouched": before == dock_system::current() }));
        run("bar.set", json!({ "on": false }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn bar_test(_: &tauri::AppHandle) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
fn over_input_test(_: &tauri::AppHandle, _: &Arc<dyn PlatformAdapter>) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
fn over_test(_: &tauri::AppHandle, _: &Arc<dyn PlatformAdapter>) -> bool {
    false
}

/// `--rest-test <today|timer|dock|dock-timer|scene|closed|let-go> <cover> [selector of parts to leave out]`: brings one state about and leaves it alone, so that
/// what it costs to do nothing can be measured from outside (scripts/perf_rest.py).
#[cfg(target_os = "macos")]
fn rest_test(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--rest-test").skip(1).take(3).collect();
    let [state, cover, without @ ..] = args.as_slice() else { return false };
    let without = without.first().cloned().unwrap_or_default();
    let (app, state, cover) = (app.clone(), state.clone(), std::path::PathBuf::from(cover));
    std::thread::spawn(move || {
        pause(900);
        let (stamp, count) = (std::process::id(), std::sync::atomic::AtomicU32::new(0));
        let run = |name: &str, args: Value| {
            let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let r = crate::commands::run(&app, &format!("rest-{stamp}-{n}"), "local-ui", name, args);
            if let Err(e) = r.result {
                eprintln!("{name}: {}", e.message);
            }
        };
        for id in ["window", "focus", "media"] {
            run("modules.set", json!({ "id": id, "enabled": true }));
        }
        run("timer.reset", json!({}));
        if state.ends_with("timer") {
            run("timer.start", json!({ "plan": { "kind": "countdown", "seconds": 1500 } }));
        }
        let ambient = app.state::<Arc<crate::ambient_commands::Ambient>>().inner().clone();
        run(
            "ambient.set",
            json!({ "on": state == "scene", "scene": "cards", "framing": "close", "onlyPlaying": false }),
        );
        if state == "scene" {
            ambient.pose_song(&cover);
            pause(1500);
            let _ = ol_platform_macos::on_main(ol_platform_macos::backdrop::forward);
            // What parts of it cost: they are taken out of the page before it is measured.
            if let Some(w) = app.get_webview_window("ambient").filter(|_| !without.is_empty()) {
                let _ = w.eval(format!("document.querySelectorAll({}).forEach((e) => e.remove())", json!(without)));
            }
        }
        let bar = state.starts_with("dock");
        run(
            "bar.set",
            json!({ "on": bar, "kind": "widgets", "autoHide": false, "clock": "led", "widgets": ["clock", "line", "media"] }),
        );
        if state == "today" || state == "timer" {
            run("surface.show", json!({ "page": "overview" }));
        } else {
            // One that was open is let go some minutes later.
            if state == "let-go" {
                run("surface.show", json!({ "page": "overview" }));
                pause(2500);
            }
            run("surface.hide", json!({}));
        }
    });
    true
}

/// Returns false when the flag is absent.
/// Puts one state of the dashboard on screen and leaves it there for a person to try, with the demo's own data.
/// `--show <view or card> <left|right>`
fn show_view(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--show").skip(1).take(2).collect();
    let [view, edge] = args.as_slice() else { return false };
    let (app, view, edge) = (app.clone(), view.clone(), edge.clone());
    std::thread::spawn(move || {
        pause(700);
        let stamp = std::process::id();
        for (i, (name, args)) in [
            ("modules.set", json!({ "id": "window", "enabled": true })),
            ("modules.set", json!({ "id": "focus", "enabled": true })),
            ("slide.set", json!({ "edge": edge, "pinned": true })),
            ("slide.toggle", json!({ "page": "today" })),
        ]
        .into_iter()
        .enumerate()
        {
            crate::commands::run(&app, &format!("show-{stamp}-{i}"), "local-ui", name, args);
        }
        pause(900);
        for w in app.webview_windows().values() {
            let _ = w.eval(format!("window.dispatchEvent(new CustomEvent('ol:view', {{ detail: {view:?} }}))"));
        }
    });
    true
}

/// `--flow-test <folder> <only: comma separated names, or all> <speed>`: how everything comes out of the edge of the
/// screen and goes back, slowed down, and the dial and the slider while their value moves. The pictures hold this
/// program's own windows and nothing else, and the keyboard stays with the person at the computer.
#[cfg(target_os = "macos")]
fn flow_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::probe::Film;
    use ol_platform_macos::{drip, hud, island, on_main, panel, shelf};
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--flow-test").skip(1).take(3).collect();
    let [dir, only, speed] = args.as_slice() else { return false };
    let (dir, only, speed) = (dir.clone(), only.clone(), speed.parse::<f64>().unwrap_or(0.1).clamp(0.02, 1.0));
    let app = app.clone();
    crate::slide::LOOK_ONLY.store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        pause(900);
        let pid = std::process::id().cast_signed();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("fl-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        for m in ["window", "system", "focus", "file"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        run("slide.set", json!({ "dialLook": "light", "pinned": true, "edge": "right" }));
        let wanted = |name: &str| only == "all" || only.split(',').any(|o| o == name);
        // At its own speed as many pictures as the computer manages, to see whether anything flashes.
        let step = if speed < 0.9 { (30.0 / speed) as u64 } else { 0 };
        let slow = |s: f64| {
            let _ = on_main(move |m| {
                panel::slow(m, s);
                drip::slow(m, s as f32);
                hud::slow(m, s as f32);
                island::slow(m, s as f32);
            });
        };
        let before = run("control.get", json!({}))["value"]["audio"]["level"].clone();
        let bar = |on: bool| json!({ "on": on, "kind": "widgets", "autoHide": false, "clock": "plain", "widgets": ["media", "line", "dock", "line", "memo", "calc", "clock"] });
        let side = Rect::new(860.0, 0.0, 420.0, 800.0);
        let whole = Rect::new(0.0, 0.0, 1280.0, 800.0);
        let foot = Rect::new(600.0, 380.0, 680.0, 420.0);
        // Both edges at once, where the slider goes from one to the other.
        let across = Rect::new(0.0, 270.0, 1280.0, 280.0);
        type Turn = (&'static str, Value);
        let subjects: Vec<(&str, Rect, Turn, Turn)> = vec![
            ("side", side, ("slide.toggle", json!({ "page": "today" })), ("slide.hide", json!({}))),
            ("palette", Rect::new(240.0, 0.0, 800.0, 640.0), ("palette.toggle", json!({})), ("slide.hide", json!({}))),
            ("dial", side, ("quick.toggle", json!({ "page": "dial" })), ("slide.hide", json!({}))),
            ("slider", side, ("quick.toggle", json!({ "page": "slider" })), ("slide.hide", json!({}))),
            ("ring", whole, ("drop.toggle", json!({})), ("slide.hide", json!({}))),
            ("card", side, ("pip.set", json!({ "card": "timer", "size": 1 })), ("pip.set", json!({ "card": "" }))),
            ("settings", whole, ("surface.show", json!({ "page": "overview" })), ("surface.hide", json!({}))),
            ("shelf", foot, ("bar.set", bar(true)), ("bar.set", bar(false))),
        ];
        for (name, region, open, close) in &subjects {
            if !wanted(name) {
                continue;
            }
            if *name == "slider" {
                // As if the pointer had touched the left edge before the page is there: nothing on it may jump.
                run("slide.set", json!({ "edgeOpensSlider": true }));
                let mut film = Film::new(Rect::new(0.0, 270.0, 100.0, 280.0));
                let _ = crate::slide::touched(&app, Edge::Left);
                film.roll(1.0, 8);
                film.save(&dir, "slider-first");
                run("slide.hide", json!({}));
                pause(900);
            }
            // Once at full speed, so that the page is there.
            run(open.0, open.1.clone());
            pause(2200);
            if *name == "shelf" {}
            run(close.0, close.1.clone());
            pause(1100);
            slow(speed);
            let mut film = Film::new(*region);
            run(open.0, open.1.clone());
            film.roll(1.0 / speed, step);
            film.save(&dir, &format!("{name}-in"));
            slow(1.0);
            pause(900);
            if *name == "dial" || *name == "slider" {
                let mut film = Film::new(*region);
                for i in 0..8 {
                    run("control.set", json!({ "target": "volume", "level": f64::from(i) / 8.0 + 0.1 }));
                    pause(25);
                    film.take();
                }
                run("control.set", json!({ "target": "volume", "level": before }));
                film.save(&dir, &format!("{name}-value"));
                pause(700);
            }
            let mut film = Film::new(*region);
            film.take();
            film.save(&dir, &format!("{name}-rest"));
            if *name == "slider" {
                // By its badge: over to the light at the left, back to the timer, and to the sound beside it.
                for target in ["brightness", "timer", "volume"] {
                    slow(speed);
                    let mut film = Film::new(across);
                    run("quick.switch", json!({ "target": target }));
                    film.roll(1.1 / speed, step);
                    film.save(&dir, &format!("slider-to-{target}"));
                    slow(1.0);
                    pause(700);
                    eprintln!("slider is told {}", run("slide.get", json!({}))["value"]["slider"]);
                }
            }
            slow(speed);
            let mut film = Film::new(*region);
            run(close.0, close.1.clone());
            film.roll(0.7 / speed, step);
            film.save(&dir, &format!("{name}-out"));
            slow(1.0);
            pause(900);
            if *name == "slider" {
                // The edges again: the left one, then the right one while the light is still out.
                for (edge, part) in [(Edge::Left, "left"), (Edge::Right, "right")] {
                    slow(speed);
                    let mut film = Film::new(across);
                    let _ = crate::slide::touched(&app, edge);
                    film.roll(1.1 / speed, step);
                    film.save(&dir, &format!("slider-touch-{part}"));
                    slow(1.0);
                    pause(700);
                    eprintln!("{part} edge brings {}", run("slide.get", json!({}))["value"]["slider"]);
                }
                run("slide.hide", json!({}));
                run("slide.set", json!({ "edgeOpensSlider": false }));
                pause(900);
            }
        }
        if ["memo", "calc", "clock"].iter().any(|t| wanted(t)) {
            run("bar.set", bar(true));
            pause(2600);
            pause(500);
            // The page presses its own button, so that nobody's pointer is moved.
            // By the name of the tile, never by its label: an icon in the Dock may have the same one.
            let press = |tile: &str| {
                let text = format!("document.querySelector('button[data-tile={tile}]').click()");
                app.get_webview_window("shelf").is_some_and(|w| w.eval(text).is_ok())
                    && (0..20).any(|_| {
                        pause(20);
                        crate::slide::tile_is_open(&app)
                    })
            };
            for tile in ["memo", "calc", "clock"] {
                if !wanted(tile) {
                    continue;
                }
                let found = press(tile);
                pause(1500);
                run("slide.hide", json!({}));
                pause(1100);
                slow(speed);
                let mut film = Film::new(foot);
                press(tile);
                film.roll(1.0 / speed, step);
                film.save(&dir, &format!("{tile}-in"));
                slow(1.0);
                pause(900);
                let mut film = Film::new(foot);
                film.take();
                film.save(&dir, &format!("{tile}-rest"));
                let frames = on_main(|m| (panel::frame(m), shelf::frame(m, shelf::Glass::Shelf))).unwrap_or_default();
                slow(speed);
                let mut film = Film::new(foot);
                run("slide.hide", json!({}));
                film.roll(0.7 / speed, step);
                film.save(&dir, &format!("{tile}-out"));
                slow(1.0);
                pause(900);
                let (card, dock) = frames;
                let covers = card.zip(dock).map(|(c, d)| c.y + c.h - d.y);
                eprintln!("{tile} unfolded: {found}, reaches into the Dock by {covers:?} points");
            }
            run("bar.set", bar(false));
        }
        run("slide.set", json!({ "pinned": false }));
        let _ = std::fs::write(format!("{dir}/done"), "ok");
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn flow_test(_: &tauri::AppHandle) -> bool {
    false
}

/// `--keys-test <result.json> <folder>`: the volume and brightness keys, with this app's sign and then with the
/// system's. Everything is put back; nothing gets louder than one sixty-fourth when it was silent.
#[cfg(target_os = "macos")]
fn keys_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::{hud, on_main, probe};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--keys-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), dir.clone());
    crate::slide::LOOK_ONLY.store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        pause(900);
        let pid = std::process::id();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("key-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        run("modules.set", json!({ "id": "window", "enabled": true }));
        run("modules.set", json!({ "id": "system", "enabled": true }));
        run("slide.set", json!({ "keyDisplay": true }));
        pause(700);
        let shot = |name: &str| {
            if let Some(w) = on_main(hud::window).ok().flatten() {
                let args = ["-x", "-o", "-l", &w.to_string(), &format!("{dir}/{name}.png")].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        let before = run("control.get", json!({}))["value"].clone();
        let id = before["displayId"].clone();
        let light = |v: &Value| {
            v["brightness"].as_array().and_then(|l| l.iter().find(|b| b["displayId"] == id)).map(|b| b["level"].clone())
        };
        let quiet = probe::signs();
        let mut log = Vec::new();
        // The brightness goes down and up again by the system's own steps.
        for (i, code) in [3, 3, 3, 2, 2, 2].into_iter().enumerate() {
            let t = std::time::Instant::now();
            probe::press_media(code, false);
            while on_main(hud::window).ok().flatten().is_none() && t.elapsed().as_millis() < 600 {
                pause(4);
            }
            let ms = t.elapsed().as_millis();
            pause(130);
            shot(&format!("light-{i}"));
            let now = run("control.get", json!({}))["value"].clone();
            let new: Vec<String> = probe::signs().into_iter().filter(|s| !quiet.contains(s)).collect();
            log.push(json!({ "brightness": code, "level": light(&now), "shownAfterMs": if i == 0 { json!(ms) } else { Value::Null }, "newOnScreen": new }));
        }
        pause(2300);
        let gone = on_main(hud::window).ok().flatten().is_none();
        // Volume by a quarter of a step, so that a silent computer stays nearly silent.
        for (i, code) in [0, 1, 7, 7].into_iter().enumerate() {
            probe::press_media(code, true);
            pause(220);
            shot(&format!("sound-{i}"));
            let now = run("control.get", json!({}))["value"]["audio"].clone();
            let new: Vec<String> = probe::signs().into_iter().filter(|s| !quiet.contains(s)).collect();
            log.push(json!({ "volume": code, "level": now["level"], "muted": now["muted"], "newOnScreen": new }));
        }
        pause(2300);
        // How it comes and goes, slowed down.
        probe::press_media(3, false);
        let _ = on_main(|m| hud::slow(m, 0.05));
        for i in 0..9 {
            shot(&format!("slow-{i}"));
            pause(300);
        }
        let _ = on_main(|m| hud::slow(m, 1.0));
        pause(2300);
        // The same key while the system is asked to show it: its own sign must appear, or the look at the screen above
        // would prove nothing.
        run("slide.set", json!({ "keyDisplay": false }));
        pause(500);
        probe::press_media(2, false);
        pause(450);
        let system: Vec<String> = probe::signs().into_iter().filter(|s| !quiet.contains(s)).collect();
        run("slide.set", json!({ "keyDisplay": true }));
        if let Some(l) = light(&before).filter(|l| !l.is_null()) {
            run("control.set", json!({ "target": "brightness", "displayId": id, "level": l }));
        }
        run("control.set", json!({ "target": "volume", "level": before["audio"]["level"] }));
        run("control.set", json!({ "target": "mute", "muted": before["audio"]["muted"] }));
        pause(300);
        let after = run("control.get", json!({}))["value"].clone();
        let back = json!({ "brightness": [light(&before), light(&after)], "volume": [before["audio"]["level"], after["audio"]["level"]], "muted": [before["audio"]["muted"], after["audio"]["muted"]] });
        log.push(json!({ "wentAway": gone, "withoutUsTheSystemShows": system, "putBack": back }));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn keys_test(_: &tauri::AppHandle) -> bool {
    false
}

/// `--shot-test <folder> <speed>`: a part of this program's own window is taken, comes off the screen, becomes a card,
/// shows its tools, is drawn on and goes away. Only our own window is ever in the picture, and with
/// `OL_TEST_CLIPBOARD` the person's clipboard stays as it is.
#[cfg(target_os = "macos")]
fn shot_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::probe::{self, Film};
    use ol_platform_macos::shot::{self, Part};
    use ol_platform_macos::{drip, on_main, panel};
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--shot-test").skip(1).take(2).collect();
    let [dir, speed] = args.as_slice() else { return false };
    let (app, dir, speed) = (app.clone(), dir.clone(), speed.parse::<f64>().unwrap_or(0.12));
    crate::slide::LOOK_ONLY.store(true, std::sync::atomic::Ordering::SeqCst);
    let (Some(_), Some(kept)) = (std::env::var_os("OL_TEST_CLIPBOARD"), std::env::var_os("OL_TEST_FOLDER")) else {
        return false;
    };
    std::thread::spawn(move || {
        pause(900);
        let pid = std::process::id().cast_signed();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("sh-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        run("modules.set", json!({ "id": "window", "enabled": true }));
        run("modules.set", json!({ "id": "shot", "enabled": true }));
        run("surface.show", json!({ "page": "overview" }));
        pause(2600);
        let step = if speed < 0.9 { (24.0 / speed) as u64 } else { 60 };
        let slow = |s: f64| {
            let _ = on_main(move |m| {
                shot::slow(m, s as f32);
                panel::slow(m, s);
                drip::slow(m, s as f32);
            });
        };
        let whole = Rect::new(0.0, 0.0, 1280.0, 800.0);
        // The shade with a part drawn in it, as the pointer would.
        let mut film = Film::new(whole);
        let _ = on_main(|m| shot::choose(m, |_| {}));
        pause(120);
        let _ = on_main(|m| shot::veil(m, (330.0, 190.0), (760.0, 470.0)));
        pause(120);
        film.take();
        let _ = on_main(|_| shot::stop());
        film.save(&dir, "choose");
        let id = probe::window_of(pid).unwrap_or_default();
        // The window itself and not a part of the screen: whatever comes in front of it is not in the picture.
        let at = app.get_webview_window("main").and_then(|w| {
            let (k, p, s) = (w.scale_factor().ok()?, w.outer_position().ok()?, w.outer_size().ok()?);
            let (p, s) = (p.to_logical::<f64>(k), s.to_logical::<f64>(k));
            Some(Rect::new(p.x, p.y, s.width, s.height))
        });
        let part = Part::Window(u32::try_from(id).unwrap_or_default(), at.unwrap_or(whole));
        slow(speed);
        let mut film = Film::new(whole);
        let taken = crate::shot::take_for_test(&app, part);
        // It stays while we look; writing the pictures takes longer than it would wait.
        let _ = on_main(|m| shot::unfold(m, false));
        film.roll(0.95 / speed, step);
        film.save(&dir, "fly");
        slow(1.0);
        pause(700);
        let corner = Rect::new(960.0, 440.0, 320.0, 360.0);
        let mut film = Film::new(corner);
        film.take();
        let _ = on_main(|m| shot::unfold(m, true));
        pause(600);
        film.take();
        film.save(&dir, "card");
        let image = run("shot.image", json!({}));
        let size = (image["value"]["width"].clone(), image["value"]["height"].clone());
        let text = run("shot.text", json!({}));
        let copied = run("shot.copy", json!({}));
        // Drawn on with the pointer of the page itself, not with that of the computer, and taken over.
        let drawn = crate::shot::draw_for_test(&app);
        pause(1900);
        let mut film = Film::new(whole);
        film.take();
        let hand = r#"(() => { window.__beats = 0; const beat = () => { window.__beats++; requestAnimationFrame(beat); }; beat(); const c = [...document.querySelectorAll('canvas')].filter((c) => !c.classList.contains('glow')).pop(), b = c.getBoundingClientRect();
            const at = (type, x, y, d) => c.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 1, pointerType: 'mouse', isPrimary: true, button: 0, buttons: d, clientX: b.left + b.width * x, clientY: b.top + b.height * y }));
            c.setPointerCapture = () => {}; c.releasePointerCapture = () => {}; c.hasPointerCapture = () => true;
            const stroke = (from, to, bend) => { at('pointerdown', ...from, 1); for (let i = 1; i <= 24; i++) { const k = i / 24; at('pointermove', from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k + bend * Math.sin(k * Math.PI * 2), 1); } at('pointerup', ...to, 0); };
            const tool = (name) => [...document.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.title ?? '').startsWith(name))?.click();
            const later = (f, ms) => setTimeout(f, ms);
            tool('펜'); later(() => stroke([0.12, 0.3], [0.45, 0.4], 0.09), 80); later(() => tool('화살표'), 200); later(() => stroke([0.8, 0.8], [0.58, 0.45], 0), 280);
            later(() => tool('사각형'), 400); later(() => stroke([0.62, 0.12], [0.92, 0.4], 0), 480); later(() => tool('모자이크'), 600); later(() => stroke([0.1, 0.62], [0.4, 0.9], 0), 680); later(() => tool('형광펜'), 800); later(() => stroke([0.15, 0.5], [0.6, 0.5], 0), 880); })()"#;
        let _ = app.get_webview_window("slide").map(|w| w.eval(hand));
        pause(1700);
        film.take();
        film.save(&dir, "draw");
        // Whether the picture is really on the page, whatever a photograph below the lock shows.
        let (tx, rx) = std::sync::mpsc::channel();
        let ask = r#"JSON.stringify({ hidden: document.hidden, frames: window.__beats ?? null, canvases: [...document.querySelectorAll('.paper canvas')].map((c) => { const r = c.getBoundingClientRect(), d = c.width ? c.getContext('2d').getImageData(c.width >> 1, c.height >> 1, 1, 1).data : [0, 0, 0, 0]; return [Math.round(r.width), Math.round(r.height), c.width, c.height, ...d]; }) })"#;
        let _ = app.get_webview_window("slide").map(|w| {
            w.eval_with_callback(ask, move |s| {
                let _ = tx.send(s);
            })
        });
        let painted = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or_default();
        let _ = app.get_webview_window("slide").map(|w| {
            w.eval("[...document.querySelectorAll('button')].find((b) => b.textContent.trim() === '완료')?.click()")
        });
        pause(700);
        // What the page itself says about it.
        let (tx, rx) = std::sync::mpsc::channel();
        let ask = "JSON.stringify({ says: document.querySelector('[role=alert],[role=status]')?.textContent ?? '', hidden: document.hidden, shot: !!document.querySelector('.shot') })";
        let _ = app.get_webview_window("slide").map(|w| {
            w.eval_with_callback(ask, move |s| {
                let _ = tx.send(s);
            })
        });
        let page = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or_default();
        let held = crate::shot::held(&app);
        pause(1600);
        let mut film = Film::new(corner);
        film.take();
        film.save(&dir, "again");
        let changed = run("shot.image", json!({}))["value"]["url"] != image["value"]["url"];
        let saved = crate::shot::rooms();
        let _ = on_main(shot::hide);
        pause(1200);
        let after = run("shot.image", json!({}));
        let log = json!({ "window": id, "taken": taken.is_ok(), "pixels": size, "letters": text["value"]["text"].as_str().map(str::len), "copied": copied["ok"], "opened": drawn.is_ok(), "drawnOn": changed, "goneAfterwards": after["code"], "page": page, "painted": painted, "held": held, "folders": [saved, crate::shot::rooms()], "kept": std::fs::read_dir(&kept).map_or(0, Iterator::count) });
        let _ = std::fs::write(format!("{dir}/r.json"), format!("{log}\n"));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn shot_test(_: &tauri::AppHandle) -> bool {
    false
}

/// `--over-look <result.json> <app id>...`: ordinary apps of the person in Slide Over, because the person asked for it.
/// Only places and states are looked at: nothing in the windows is read or photographed, no key and no pointer is moved,
/// and every window goes back to where it was.
#[cfg(target_os = "macos")]
fn over_look(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::{card, on_main};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--over-look").skip(1).collect();
    let Some((out, apps)) = args.split_first().filter(|a| !a.1.is_empty()) else { return false };
    let (app, out, apps) = (app.clone(), out.clone(), apps.to_vec());
    crate::slide::LOOK_ONLY.store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        pause(900);
        let mac = ol_platform_macos::MacAdapter::default();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("ol-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        run("modules.set", json!({ "id": "window", "enabled": true }));
        let window = |id: &str| mac.windows_of(id).ok().and_then(|l| l.into_iter().next());
        let shown = |r: &Value| {
            let items = r.pointer("/value/items").and_then(Value::as_array).cloned().unwrap_or_default();
            items.iter().find(|i| i["shown"] == true).map(|i| i["appId"].clone())
        };
        // The window itself is there now, not a picture of it.
        let up = || {
            card::is_visible()
                || apps.iter().any(|a| {
                    window(a).is_some_and(|w| {
                        mac.owner(&w.id).is_ok_and(|p| ol_platform_macos::stack::on_top(p, &w.bounds))
                            && w.bounds.x > 400.0
                    })
                })
        };
        let mut log: Vec<Value> = Vec::new();
        // Pictures only with our own test program in the card: never of a window of the person.
        let film = std::env::var("OL_FILM").ok().filter(|_| apps.iter().all(|a| a == "local.operatinglayer.fixture"));
        let roll = |name: &'static str, seconds: f64| {
            let dir = film.clone()?;
            let pid = window(&apps[0]).and_then(|w| mac.owner(&w.id).ok());
            Some(std::thread::spawn(move || {
                let mut film = ol_platform_macos::probe::Film::new(Rect::new(520.0, 0.0, 760.0, 800.0)).with(pid);
                film.roll(seconds, 12);
                film.save(&dir, name);
            }))
        };
        let before: Vec<Option<Rect>> = apps.iter().map(|a| window(a).map(|w| w.bounds)).collect();
        for a in &apps {
            let t = Instant::now();
            let film = roll("in", 1.5);
            let r = run("over.open_app", json!({ "id": a }));
            let ms = t.elapsed().as_millis();
            pause(1700);
            let _ = film.map(std::thread::JoinHandle::join);
            log.push(json!({ "put in": a, "ok": r["ok"], "why": r["message"], "ms": ms, "card": up(), "shows": shown(&r), "at": window(a).map(|w| w.bounds) }));
        }
        // With a mouse alone: the tab at the side of the card, only over our own test program.
        if std::env::var_os("OL_HANDS").is_some() && apps.iter().all(|a| a == "local.operatinglayer.fixture") {
            use ol_platform_macos::probe::{hand, owner_at, Hand};
            let at = || window(&apps[0]).map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |w| w.bounds);
            let click = |x: f64, y: f64| {
                hand(Hand::Left(true), x, y);
                pause(40);
                hand(Hand::Left(false), x, y);
            };
            // One of the three buttons, counted from the middle one.
            let button = |row: f64| {
                let b = at();
                let (x, y) = (b.x - 14.0, b.y + b.h / 2.0);
                for i in 0..12 {
                    hand(Hand::Moved(4, 0), x - 44.0 + f64::from(i) * 4.0, y);
                    pause(12);
                }
                pause(500);
                hand(Hand::Moved(-40, 0), x - 40.0, y + row * 34.0);
                pause(160);
                click(x - 40.0, y + row * 34.0);
                pause(1500);
            };
            let narrow = at().w;
            button(0.0);
            log.push(json!({ "wider": [narrow, at().w], "card": up() }));
            button(0.0);
            log.push(json!({ "narrow again": at().w, "card": up() }));
            button(-1.0);
            log.push(json!({ "put in with the button": !crate::over::is_out(&app) }));
            run("over.toggle", json!({}));
            pause(1600);
            // A place where nothing but the desktop is.
            let bare = (0..40).map(|i| (30.0 + f64::from(i % 8) * 90.0, 120.0 + f64::from(i / 8) * 130.0));
            let bare = bare.into_iter().find(|(x, y)| owner_at(*x, *y).is_none());
            if let Some((x, y)) = bare {
                click(x, y);
                pause(1500);
                log.push(json!({ "pressed beside it, gone": !crate::over::is_out(&app) }));
                run("over.toggle", json!({}));
                pause(1600);
            }
            button(1.0);
            log.push(json!({ "taken out": !crate::over::has_apps(&app), "at": at() }));
            run("over.open_app", json!({ "id": apps[0] }));
            pause(1700);
        }
        // Back to the app the person was in: the card stays, the keyboard goes.
        for a in &apps {
            let Some((w, pid)) = window(a).and_then(|w| Some((w.clone(), mac.owner(&w.id).ok()?))) else { continue };
            if ol_platform_macos::stack::keeper() != Some(pid) {
                continue;
            }
            let _ = mac.yield_front(pid);
            for ms in [150, 500, 1200] {
                pause(ms);
                log.push(json!({ "other app in front": ms, "stays on top": ol_platform_macos::stack::on_top(pid, &w.bounds), "keyboard with the other": ol_platform_macos::stack::keeper() != Some(pid), "picture": card::is_visible() }));
            }
        }
        // Through the desktops of the person and back, only when asked for: whoever sits there sees them go by.
        if std::env::var_os("OL_DESKTOPS").is_some() {
            let see = |log: &mut Vec<Value>, what: &str| {
                let here = window(&apps[0]).is_some_and(|w| mac.is_here(&w.id));
                let full = mac.foreground_window().ok().flatten().is_some_and(|w| w.fullscreen);
                log.push(json!({ "desktop": what, "full screen": full, "window here": here, "picture": card::is_visible(), "seen": up(), "out": crate::over::is_out(&app) }));
            };
            see(&mut log, "home");
            let press = |log: &mut Vec<Value>| {
                // On the card over full screen: a button, a place in the text and a pull over it reach the window.
                if let Some(w) = window(&apps[0]).filter(|w| film.is_some() && !mac.is_here(&w.id)) {
                    let b = w.bounds;
                    let button = (80.0, b.h - 76.0);
                    let one = card::click_through(button.0, button.1, 1);
                    pause(500);
                    log.push(json!({ "clicked through": one.is_ok_and(|x| x) }));
                    let two = mac.press_at(&w.id, b.x + button.0, b.y + button.1);
                    pause(500);
                    log.push(json!({ "pressed": two.is_ok() }));
                }
            };
            for (forward, what) in [(true, "one on"), (true, "two on")] {
                let moved = ol_platform_macos::spaces::step(forward).is_ok();
                let film = roll(if what == "one on" { "one" } else { "two" }, 1.5);
                pause(1700);
                let _ = film.map(std::thread::JoinHandle::join);
                see(&mut log, if moved { what } else { "no further" });
                press(&mut log);
            }
            // Pushed away and called there, not where the window came from.
            run("over.toggle", json!({}));
            pause(1100);
            see(&mut log, "pushed away there");
            let r = run("over.toggle", json!({}));
            pause(1700);
            see(&mut log, if r["ok"] == true { "called there" } else { "call failed" });
            for what in ["one back", "two back"] {
                let moved = ol_platform_macos::spaces::step(false).is_ok();
                pause(1700);
                see(&mut log, if moved { what } else { "no further back" });
                press(&mut log);
            }
        }
        let next = run("over.next", json!({}));
        pause(1500);
        log.push(json!({ "next": shown(&next), "ok": next["ok"], "card": up() }));
        let film_out = roll("out", 0.9);
        let away = run("over.toggle", json!({}));
        pause(1100);
        let _ = film_out.map(std::thread::JoinHandle::join);
        log.push(json!({ "pushed away": away["ok"], "card": up() }));
        let back = run("over.toggle", json!({}));
        pause(1500);
        log.push(json!({ "called back": back["ok"], "card": up() }));
        crate::over::release_all(&app);
        pause(1200);
        // The same from full screen.
        if let Some(w) = apps.first().filter(|_| film.is_none()).and_then(|a| window(a)) {
            let full = mac.set_full_screen(&w.id, true);
            pause(2400);
            let is = window(&apps[0]).is_some_and(|w| w.fullscreen);
            let t = Instant::now();
            let r = run("over.attach", json!({ "id": w.id }));
            let ms = t.elapsed().as_millis();
            pause(1700);
            log.push(json!({ "from full screen": apps[0], "wasFull": [full.is_ok(), is], "ok": r["ok"], "why": r["message"], "ms": ms, "card": up() }));
            if window(&apps[0]).is_some_and(|w| w.fullscreen) {
                let _ = mac.set_full_screen(&w.id, false);
                pause(1500);
            }
        }
        crate::over::release_all(&app);
        pause(1500);
        let _ = on_main(|_| ());
        let same = |a: &Option<Rect>, b: &Option<Rect>| match (a, b) {
            (Some(a), Some(b)) => [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h].iter().all(|d| d.abs() < 3.0),
            _ => false,
        };
        for (a, was) in apps.iter().zip(&before) {
            let now = window(a).map(|w| w.bounds);
            log.push(json!({ "afterwards": a, "hadWindow": was.is_some(), "backInPlace": same(was, &now), "was": was, "now": now }));
        }
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn over_look(_: &tauri::AppHandle) -> bool {
    false
}

/// `--clock-test <result.json> <folder>`: an alarm that rings and is put off with a click, a break that opens the
/// games and closes them again, and the tiles of the Dock that unfold.
#[cfg(target_os = "macos")]
fn clock_test(app: &tauri::AppHandle) -> bool {
    use ol_core::PlatformAdapter;
    use ol_platform_macos::{island, on_main, panel, probe, shelf};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--clock-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), dir.clone());
    std::thread::spawn(move || {
        pause(900);
        let pid = std::process::id().cast_signed();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("clk-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let picture = |w: Option<i64>, name: &str| {
            if let Some(w) = w {
                let args = ["-x", "-o", "-l", &w.to_string(), &format!("{dir}/{name}.png")].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        let drop_of = || on_main(island::window).ok().flatten();
        let find = |role: &str, text: &str| probe::spot(pid, role, text);
        let press = |text: &str| {
            let Some(r) = find("AXButton", text) else { return false };
            let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let ours = probe::on_top(pid, x, y);
            if ours {
                let _ = ol_platform_macos::card::click(x, y, 1);
                pause(450);
            }
            ours
        };
        for m in ["window", "system", "focus", "games"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        let mut log = Vec::new();
        let only = std::env::args().skip_while(|a| a != "--only").nth(1).unwrap_or_default();
        let wanted = |what: &str| only.is_empty() || only == what;

        if wanted("alarm") {
            for a in run("items.list", json!({ "kind": "alarm", "today": "2026-12-25", "query": null }))["value"]
                .as_array()
                .into_iter()
                .flatten()
            {
                run("items.delete", json!({ "id": a["id"] }));
            }
            let os = ol_platform_macos::MacAdapter::default();
            let now = crate::focus::unix();
            let at = now + 60 - now.rem_euclid(60);
            let local = (at + i64::from(os.local_offset(at)) * 60).rem_euclid(86_400) / 60;
            let time = format!("{:02}:{:02}", local / 60, local % 60);
            let bad = run(
                "items.put",
                json!({ "kind": "alarm", "id": null, "body": { "time": "25:00", "label": "", "weekdays": vec![false; 7], "on": true } }),
            );
            let made = run(
                "items.put",
                json!({ "kind": "alarm", "id": null, "body": { "time": time, "label": "약 먹기", "weekdays": vec![false; 7], "on": true } }),
            );
            pause(300);
            let next = run("alarm.state", json!({}))["value"]["next"]["at"].clone();
            let mut late = None;
            for _ in 0..700 {
                if !run("alarm.state", json!({}))["value"]["ringing"].is_null() {
                    late = Some(crate::focus::unix() - at);
                    break;
                }
                pause(100);
            }
            // Once more in slow motion, after a look at full speed.
            pause(1300);
            picture(drop_of().map(|w| w.0 as i64), "alarm-ringing");
            let off = run("items.list", json!({ "kind": "alarm", "today": "2026-12-25", "query": null }))["value"][0]
                ["on"]
                .clone();
            // The outer button stops; the one beside it puts off for five minutes.
            let clicked = drop_of().is_some_and(|(_, (x, y))| {
                let there = probe::on_top(pid, x - 82.0, y);
                if there {
                    let _ = ol_platform_macos::card::click(x - 82.0, y, 1);
                }
                there
            });
            pause(900);
            let after = run("alarm.state", json!({}))["value"].clone();
            let gone = drop_of().is_none();
            log.push(json!({ "alarm": {
                "refusedNonsense": bad["status"], "made": made["status"], "planned": next == json!(at), "secondsLate": late,
                "offAfterOnce": off == json!(false), "clicked": clicked, "quiet": after["ringing"].is_null(),
                "againIn": after["next"]["at"].as_i64().map(|t| t - crate::focus::unix()), "dropGone": gone,
            } }));
        }

        if wanted("drop") {
            let note = || crate::alarm::Note {
                about: crate::alarm::About::Alarm,
                title: "07:30".into(),
                text: "약 먹기".into(),
                buttons: vec![("끄기", "", Value::Null), ("5분 뒤", "", Value::Null)],
                hold: None,
                page: "today",
                #[cfg(windows)]
                open: None,
            };
            crate::alarm::say(&app, note());
            let _ = on_main(|m| island::slow(m, 0.05));
            for i in 0..16 {
                picture(drop_of().map(|w| w.0 as i64), &format!("drop-a{i:02}"));
                pause(260);
            }
            let _ = on_main(|m| island::slow(m, 1.0));
            pause(2500);
            picture(drop_of().map(|w| w.0 as i64), "drop-b");
            crate::alarm::quiet(&app);
            pause(1000);
        }

        if wanted("games") {
            run("games.set", json!({ "breakOnly": true }));
            run("timer.reset", json!({}));
            run("slide.set", json!({ "pinned": true }));
            run("slide.toggle", json!({ "page": "games" }));
            pause(1500);
            // The game is still named there, but a press on it does nothing.
            let closed = || {
                !(press("꼬리잡기") && {
                    pause(400);
                    find("AXButton", "시작").is_some()
                })
            };
            let locked = find("AXButton", "5분 쉬기").is_some() && closed();
            picture(probe::window_of(pid), "games-locked");
            run("timer.start", json!({ "plan": { "kind": "break", "seconds": 9 } }));
            pause(500);
            let opened = press("꼬리잡기") && press("시작");
            pause(1800);
            picture(probe::window_of(pid), "games-open");
            pause(6500);
            let shut = find("AXButton", "5분 쉬기").is_some() && closed();
            picture(probe::window_of(pid), "games-shut");
            picture(drop_of().map(|w| w.0 as i64), "games-drop");
            // The next break goes on with the same game, not with a new one.
            run("timer.start", json!({ "plan": { "kind": "break", "seconds": 60 } }));
            pause(600);
            press("꼬리잡기");
            pause(500);
            picture(probe::window_of(pid), "games-again");
            run("timer.reset", json!({}));
            run("slide.hide", json!({}));
            pause(600);
            log.push(json!({ "games": { "lockedBefore": locked, "openedInBreak": opened, "lockedAfter": shut } }));
        }

        if wanted("tiles") {
            run(
                "bar.set",
                json!({ "on": true, "kind": "widgets", "autoHide": false, "clock": "plain", "widgets": ["dock", "line", "memo", "calc", "clock"] }),
            );
            pause(2600);
            pause(500);
            let shelf_now = |name: &str| picture(on_main(|_| shelf::number()).ok().flatten().map(|n| n as i64), name);
            shelf_now("shelf-before");
            let mut opened = Vec::new();
            for (tile, name) in
                [("memo", "메모, 펼치기"), ("calc", "계산기, 펼치기"), ("clock", "타이머와 알람 펼치기")]
            {
                // Once at full speed, so that the page is there.
                let first = press(name);
                pause(1300);
                picture(probe::window_of(pid), &format!("tile-{tile}"));
                shelf_now(&format!("shelf-{tile}"));
                let mut typed = true;
                if tile == "memo" {
                    typed = probe::type_text("크리스마스 선물 포장", &probe::panel_listens);
                } else if tile == "calc" {
                    typed = probe::type_text("96/4=", &probe::panel_listens);
                }
                pause(900);
                picture(probe::window_of(pid), &format!("tile-{tile}-used"));
                probe::press_keys(&[53], &probe::panel_listens);
                pause(900);
                let closed = !on_main(panel::is_visible).unwrap_or(true);
                let _ = on_main(|m| panel::slow(m, 0.06));
                // What the tile says has changed by now, so it is found by the end of its label.
                let again = press(if tile == "clock" {
                    "타이머와 알람 펼치기"
                } else if tile == "memo" {
                    "포장, 펼치기"
                } else {
                    "24, 펼치기"
                });
                for i in 0..9 {
                    picture(probe::window_of(pid), &format!("tile-{tile}-a{i}"));
                    pause(300);
                }
                let _ = on_main(|m| panel::slow(m, 1.0));
                pause(1200);
                let _ = on_main(|m| panel::slow(m, 0.06));
                probe::press_keys(&[53], &probe::panel_listens);
                for i in 0..6 {
                    picture(probe::window_of(pid), &format!("tile-{tile}-b{i}"));
                    pause(300);
                }
                let _ = on_main(|m| panel::slow(m, 1.0));
                pause(3500);
                opened.push(json!([tile, first, typed, closed, again]));
            }
            shelf_now("shelf-after");
            let said = (find("AXButton", "메모 크리스마스").is_some(), find("AXButton", "계산기 24").is_some());
            log.push(json!({ "tiles": opened, "memoOnTile": said.0, "resultOnTile": said.1 }));
            run("bar.set", json!({ "on": false }));
        }
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn clock_test(_: &tauri::AppHandle) -> bool {
    false
}

/// `--meter-test <folder>`: the shape with the usage of this computer, at rest and in the middle of its movements,
/// slowed down so that a camera can follow.
#[cfg(target_os = "macos")]
fn meter_test(app: &tauri::AppHandle) -> bool {
    use crate::spend::pose;
    let Some(dir) = std::env::args().skip_while(|a| a != "--meter-test").nth(1) else { return false };
    let app = app.clone();
    crate::slide::LOOK_ONLY.store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        pause(900);
        let pid = std::process::id();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("me-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        run("modules.set", json!({ "id": "agent", "enabled": true }));
        let on = json!({ "on": true, "edge": "right", "height": 0.5, "period": 1, "show": 0, "budget": 50.0 });
        run("spend.set", on);
        pause(1500);
        let shot = |w: Option<isize>, name: &str| {
            if let Some(w) = w {
                let args = ["-x", "-o", "-l", &w.to_string(), &format!("{dir}/{name}.png")].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        for (what, name) in [(1, "a-open"), (2, "b-arm"), (3, "c-next"), (9, "d-sheet"), (0, "e-close")] {
            let w = pose(what, 0.05);
            for i in 0..14 {
                shot(w, &format!("{name}-{i:02}"));
                pause(330);
            }
            // The rest of the way at full speed.
            let w = pose(100, 1.0);
            pause(1300);
            shot(w, &format!("{name}-rest"));
        }
        let mut off = run("spend.get", json!({}))["value"]["prefs"].clone();
        off["on"] = json!(false);
        run("spend.set", off);
        let _ = std::fs::write(format!("{dir}/done"), "ok");
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn meter_test(_: &tauri::AppHandle) -> bool {
    false
}

/// `--notices-test <seconds>`: opens Notification Center, waits, and closes it again.
#[cfg(target_os = "macos")]
fn notices_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::notices;
    let Some(secs) = std::env::args().skip_while(|a| a != "--notices-test").nth(1).and_then(|s| s.parse::<u64>().ok())
    else {
        return false;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        pause(700);
        eprintln!("items {:?}", notices::items());
        eprintln!("open {:?}", notices::toggle().map_err(|e| e.message));
        pause(secs * 1000);
        eprintln!("is open {}", notices::is_open());
        eprintln!("close {:?}", notices::toggle().map_err(|e| e.message));
        pause(900);
        eprintln!("is open {}", notices::is_open());
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn notices_test(_: &tauri::AppHandle) -> bool {
    false
}

/// Name of a process, for reports.
#[cfg(target_os = "macos")]
fn name_of(pid: i32) -> String {
    let out = std::process::Command::new("/bin/ps").args(["-o", "comm=", "-p", &pid.to_string()]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().rsplit('/').next().unwrap_or("").to_owned())
        .unwrap_or_default()
}

/// `--gesture-test <result.json>`: what follows a swipe of three fingers, once it has been understood. The fingers
/// themselves can only be tried by a person.
#[cfg(target_os = "macos")]
fn gesture_test(app: &tauri::AppHandle) -> bool {
    use crate::gestures::pretend;
    use ol_platform_macos::swipe::Swipe;
    use ol_platform_macos::{notices, on_main, panel};
    let Some(out) = std::env::args().skip_while(|a| a != "--gesture-test").nth(1) else { return false };
    let app = app.clone();
    std::thread::spawn(move || {
        pause(900);
        let mut n = 0;
        let pid = std::process::id();
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("ge-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let mut log = Vec::new();
        run("modules.set", json!({ "id": "window", "enabled": true }));
        run("slide.set", json!({ "edge": "right", "pinned": false, "mode": "docked" }));
        let set = run("gestures.set", json!({ "outside": true, "down": true }));
        let was = notices::is_open();
        pretend(&app, Swipe::Down);
        pause(1200);
        let open = notices::is_open();
        pretend(&app, Swipe::Down);
        pause(1200);
        log.push(json!({ "set": set["value"], "notices": [was, open, notices::is_open()] }));
        let place = || {
            let seen = on_main(panel::is_visible).unwrap_or(false);
            let at = on_main(panel::frame).ok().flatten().map(|r| if r.x < 400.0 { "left" } else { "right" });
            if seen {
                at
            } else {
                None
            }
        };
        let mut steps = Vec::new();
        for s in [Swipe::FromRight, Swipe::FromLeft, Swipe::FromLeft, Swipe::FromRight] {
            pretend(&app, s);
            pause(900);
            steps.push(json!([format!("{s:?}"), place()]));
        }
        log.push(json!({ "panel": steps }));
        run("over.open_app", json!({ "id": "com.apple.calculator" }));
        pause(2500);
        let card = |run: &mut dyn FnMut(&str, Value) -> Value| {
            let l = run("over.list", json!({}))["value"]["items"].clone();
            let edge = run("slide.get", json!({}))["value"]["edge"].clone();
            json!([l[0]["shown"], edge, ol_platform_macos::card::is_visible()])
        };
        let mut steps = vec![json!(["opened", card(&mut run)])];
        for s in [Swipe::FromLeft, Swipe::FromRight, Swipe::FromLeft, Swipe::FromLeft, Swipe::FromRight] {
            pretend(&app, s);
            pause(1500);
            steps.push(json!([format!("{s:?}"), card(&mut run)]));
        }
        log.push(json!({ "card": steps }));
        run("gestures.set", json!({ "outside": false, "down": false }));
        run("slide.set", json!({ "edge": "right" }));
        for i in run("over.list", json!({}))["value"]["items"].as_array().into_iter().flatten() {
            run("over.remove", json!({ "slot": i["slot"] }));
        }
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn gesture_test(_: &tauri::AppHandle) -> bool {
    false
}

/// `--swipe-log <file> <seconds>`: writes down how many fingers touch the trackpad and where they go. Changes nothing.
#[cfg(target_os = "macos")]
fn swipe_log(app: &tauri::AppHandle) -> bool {
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--swipe-log").skip(1).take(2).collect();
    let [out, seconds] = args.as_slice() else { return false };
    let (app, out, seconds) = (app.clone(), out.clone(), seconds.parse::<u64>().unwrap_or(60));
    std::thread::spawn(move || {
        pause(500);
        if let Err(e) = ol_platform_macos::swipe::record(std::path::Path::new(&out)) {
            eprintln!("{}", e.message);
        }
        pause(500);
        ol_platform_macos::swipe::knock();
        pause(seconds.min(1800) * 1000);
        ol_platform_macos::swipe::stop();
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn swipe_log(_: &tauri::AppHandle) -> bool {
    false
}

/// `--snap-test <result.json> <frames>`: throws a test window at the edges with the real pointer.
#[cfg(target_os = "macos")]
fn snap_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::probe;
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--snap-test").skip(1).take(2).collect();
    let [out, frames] = args.as_slice() else { return false };
    let (app, out, frames) = (app.clone(), out.clone(), frames.clone());
    std::thread::spawn(move || {
        pause(900);
        let mut n = 0;
        let pid = std::process::id();
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("snap-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        // What the window itself says, not what we think we did.
        let own = || -> Rect {
            let l: Value =
                std::fs::read(&frames).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            let w = l.as_array().into_iter().flatten().find(|w| w["title"] == "Free").cloned().unwrap_or_default();
            let v = |k: &str| w[k].as_f64().unwrap_or(-1.0);
            Rect::new(v("x"), v("y"), v("w"), v("h"))
        };
        let pids = std::process::Command::new("/usr/bin/pgrep").args(["-f", "MacOS/fixture"]).output();
        let theirs: i32 =
            pids.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next()?.parse().ok()).unwrap_or(0);
        run("modules.set", json!({ "id": "window", "enabled": true }));
        let mut log = Vec::new();
        let area = app
            .state::<Arc<crate::app::App>>()
            .platform
            .list_displays()
            .ok()
            .and_then(|l| l.into_iter().find(|d| d.primary))
            .map(|d| (d.frame, d.work_area));
        let Some((frame, work)) = area else { return };
        for on in [false, true] {
            run("slide.set", json!({ "dragSnap": on }));
            pause(300);
            for (name, to) in [
                ("left", (frame.x, 400.0)),
                ("right", (frame.x + frame.w - 1.0, 400.0)),
                ("top", (640.0, work.y)),
                ("corner", (frame.x, work.y + 20.0)),
                ("nowhere", (700.0, 420.0)),
            ] {
                let start = Rect::new(300.0, 200.0, 520.0, 400.0);
                let _ = probe::place(theirs, start);
                pause(350);
                let r = own();
                let grip = (r.x + r.w / 2.0, r.y + 12.0);
                let ours = probe::reachable(theirs, grip.0, grip.1);
                let above = if ours { None } else { probe::owner_at(grip.0, grip.1) };
                if ours {
                    probe::drag(grip, to);
                }
                pause(700);
                let after = own();
                log.push(json!({ "on": on, "to": name, "reachable": ours, "above": above.map(name_of), "from": r, "after": after }));
            }
        }
        run("slide.set", json!({ "dragSnap": false }));
        probe::quit(theirs);
        let _ = std::fs::write(&out, format!("{:#}\n", json!({ "work": work, "log": log })));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn snap_test(_: &tauri::AppHandle) -> bool {
    false
}

/// `--convert-test <result.json> <folder>`: every conversion macOS can do, with files made for the purpose.
fn convert_test(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--convert-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), std::path::PathBuf::from(dir));
    std::thread::spawn(move || {
        pause(700);
        let mut n = 0;
        let pid = std::process::id();
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("conv-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        run("modules.set", json!({ "id": "file", "enabled": true }));
        let files = app.state::<Arc<crate::file_commands::Files>>().inner().clone();
        #[cfg(windows)]
        if let Err(e) = ol_platform_windows::film(&dir.join("영상.mp4")) {
            eprintln!("film: {}", e.message);
        }
        let picture = |f: &str| json!({ "action": "convert_image", "format": f, "quality": 80, "keepMetadata": false });
        let mut log = Vec::new();
        for (name, action) in [
            ("그림.png", picture("heic")),
            ("그림.png", picture("jpeg")),
            ("그림.png", picture("webp")),
            ("그림.png", json!({ "action": "compress", "quality": 60, "maxSide": 400 })),
            ("그림.png", json!({ "action": "upscale", "factor": 2 })),
            ("소리.wav", json!({ "action": "convert_media", "target": "flac" })),
            ("소리.wav", json!({ "action": "convert_media", "target": "m4a" })),
            ("소리.wav", json!({ "action": "convert_media", "target": "mp3" })),
            ("영상.mp4", json!({ "action": "convert_media", "target": "mp4_small" })),
            ("영상.mp4", json!({ "action": "convert_media", "target": "m4a" })),
            ("글.docx", json!({ "action": "document_text" })),
            ("글.docx", json!({ "action": "document_pdf" })),
        ] {
            run("files.clear", json!({}));
            files.take(&[dir.join(name)]);
            let sent = run("files.enqueue", json!({ "action": action }));
            let job = sent["value"]["job"].clone();
            let mut end = Value::Null;
            for _ in 0..150 {
                pause(200);
                let jobs = run("jobs.list", json!({}))["value"].clone();
                end = jobs.as_array().into_iter().flatten().find(|j| j["id"] == job).cloned().unwrap_or_default();
                if !["queued", "running", "cancelling"].contains(&end["status"].as_str().unwrap_or("")) {
                    break;
                }
            }
            log.push(json!({ "file": name, "action": action, "refused": sent["message"], "status": end["status"], "error": end["error"],
                "made": end["result"]["made"].as_array().map(|l| l.iter().map(|m| json!([m["name"], m["bytes"], m["size"]])).collect::<Vec<_>>()), "sourcesUnchanged": end["result"]["sourcesUnchanged"] }));
        }
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}

/// `--system-test <result.json> <folder>`: what Windows itself does for the app, one after the other. The sound and the
/// light are put back where they were.
#[cfg(windows)]
fn system_test(app: &tauri::AppHandle, os: &Arc<dyn PlatformAdapter>) -> bool {
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--system-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, os, out, dir) = (app.clone(), os.clone(), out.clone(), std::path::PathBuf::from(dir));
    std::thread::spawn(move || {
        pause(600);
        let mut rows = Vec::new();
        let mut row = |what: &str, ok: bool, detail: Value| {
            rows.push(json!({ "part": "시스템", "what": what, "ok": ok, "detail": detail }))
        };
        let native = crate::file_commands::native();
        if let Ok(before) = os.audio() {
            let level = before.level.unwrap_or(0.5);
            let none = os.set_volume(0.0);
            row("음량 0은 음소거", none.as_ref().is_ok_and(|a| a.muted == Some(true)), json!(none.ok()));
            let some = os.set_volume(0.2);
            let near =
                some.as_ref().is_ok_and(|a| a.muted == Some(false) && a.level.is_some_and(|l| (l - 0.2).abs() < 0.02));
            row("다시 올리면 소리가 나옴", near, json!(some.ok()));
            let _ = os.set_volume(level);
            let _ = os.set_muted(before.muted == Some(true));
            let after = os.audio().ok();
            row("음량을 되돌림", after.as_ref().is_some_and(|a| a.muted == before.muted), json!(after));
        } else {
            row("음량 읽기", false, Value::Null);
        }
        let lights = os.brightness().unwrap_or_default();
        for b in &lights {
            let Some(level) = b.level else {
                row("밝기를 조절할 수 없는 화면은 이유를 말함", b.reason.is_some(), json!(b.reason));
                continue;
            };
            let want = if level > 0.5 { level - 0.2 } else { level + 0.2 };
            let got = os.set_brightness(&b.display_id, want);
            row("밝기 조절", got.as_ref().is_ok_and(|g| (g - want).abs() < 0.06), json!([level, want, got.ok()]));
            let _ = os.set_brightness(&b.display_id, level);
        }
        let _ = os.load();
        pause(1100);
        let load = os.load();
        let fine = load
            .as_ref()
            .is_some_and(|l| (0.0..=1.0).contains(&l.cpu) && l.memory_total > l.memory_used && l.memory_used > 0);
        row(
            "사용량",
            fine,
            json!(load.map(|l| json!([l.cpu, l.memory_used, l.memory_total, l.down, l.up, l.apps.len()]))),
        );
        let picture = native.decode_image(&dir.join("글자.png"));
        let read = picture.and_then(|p| native.letters(&p)).map_err(|e| e.message);
        let seen = read.as_deref().is_ok_and(|t| t.replace([' ', '\n'], "").contains("한글") && t.contains("2026"));
        row("글자 인식", seen, json!(read));
        let made = ol_platform_windows::film(&dir.join("영상.mp4")).map_err(|e| e.message);
        row("시험용 영상 만들기", made.is_ok(), json!(made));
        let frame = native.video_frame(&dir.join("영상.mp4"), 320).map(|b| (b.width, b.height)).map_err(|e| e.message);
        row("영상의 한 장면", frame.as_ref().is_ok_and(|f| f.0 == 320 || f.1 == 320), json!(frame));
        let t = Instant::now();
        let web =
            os.fetch("https://api.open-meteo.com/v1/forecast?latitude=37.57&longitude=126.98&current=temperature_2m");
        row(
            "인터넷 요청",
            web.as_ref().is_ok_and(|b| b.starts_with(b"{")),
            json!([web.map(|b| b.len()).map_err(|e| e.message), t.elapsed().as_millis()]),
        );
        let wrong = os.fetch("https://expired.badssl.com/").is_err();
        row("인증서가 잘못된 곳은 거절", wrong, Value::Null);
        row("실행 파일은 바로 열지 않음", os.open_path(std::path::Path::new("C:/시험/설치.exe")).is_err(), Value::Null);
        row("앞에 있는 앱을 앎", os.front_app().is_some(), Value::Null);
        row("HEIC와 FLAC", native.flac_supported(), json!({ "heic": native.heic_supported() }));
        let failed = rows.iter().filter(|r| r["ok"] != true).count();
        let text = json!({ "passed": rows.len() - failed, "failed": failed, "results": rows });
        let _ = std::fs::write(&out, format!("{text:#}\n"));
        app.exit(0);
    });
    true
}
#[cfg(not(windows))]
fn system_test(_: &tauri::AppHandle, _: &Arc<dyn PlatformAdapter>) -> bool {
    false
}

/// `--dial-test <result.json> <folder>`: pulls the dial out of its corner with the real pointer, turns it, puts it back.
#[cfg(target_os = "macos")]
fn dial_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::{on_main, panel, probe};
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--dial-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), dir.clone());
    std::thread::spawn(move || {
        pause(900);
        let pid = std::process::id().cast_signed();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("dial-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let shot = |name: &str| {
            if let Some(w) = probe::window_of(pid) {
                let args = ["-x", "-o", "-l", &w.to_string(), &format!("{dir}/{name}.png")].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        let frame = || on_main(panel::frame).ok().flatten().unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
        let middle = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        for m in ["window", "system", "file"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        let mut log = Vec::new();
        let level = |run: &mut dyn FnMut(&str, Value) -> Value| {
            run("control.get", json!({}))["value"]["audio"]["level"].clone()
        };
        let before = level(&mut run);
        run("quick.toggle", json!({ "page": "dial" }));
        pause(1100);
        let home = frame();
        let hub = probe::spot(pid, "AXButton", "음량").map(middle).unwrap_or_default();
        let ours = probe::on_top(pid, hub.0, hub.1);
        let goal = (640.0, 380.0);
        if ours {
            probe::drag(hub, goal);
        }
        pause(900);
        let out_at = frame();
        shot("free");
        // It stays when something else is used, unlike the one in the corner.
        pause(1500);
        let stays = on_main(panel::is_visible).unwrap_or(false);
        // A quarter turn clockwise from the top.
        let c = middle(out_at);
        if probe::on_top(pid, c.0, c.1 - 72.0) {
            probe::drag((c.0, c.1 - 72.0), (c.0 + 72.0, c.1));
        }
        pause(500);
        let turned = level(&mut run);
        shot("turned");
        run("control.set", json!({ "target": "volume", "level": before }));
        // Near the corner it goes home.
        if probe::on_top(pid, c.0, c.1) {
            probe::drag(c, (hub.0, hub.1 + 20.0));
        }
        pause(1100);
        let back = frame();
        shot("home");
        run("slide.hide", json!({}));
        pause(500);
        log.push(json!({ "corner": home, "reachable": ours, "pulledTo": out_at, "stays": stays, "turned": [before, turned], "home": back }));
        // What the Dock sends when a file is dropped on the icon.
        let file = std::path::Path::new(&dir).join("떨어뜨린 그림.png");
        let _ = std::process::Command::new("/usr/bin/open")
            .args(["-g", "-a"])
            .arg(
                std::env::current_exe()
                    .ok()
                    .and_then(|p| p.ancestors().nth(3).map(std::path::Path::to_path_buf))
                    .unwrap_or_default(),
            )
            .arg(&file)
            .status();
        pause(1500);
        let held = run("files.current", json!({}))["value"].clone();
        log.push(json!({ "dock": held, "ringShown": on_main(panel::is_visible).unwrap_or(false) }));
        shot("dropped");
        run("slide.hide", json!({}));
        let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn dial_test(_: &tauri::AppHandle) -> bool {
    false
}

/// `--pointer-test <result.json>`: the upper edge of the screen and the held right button, with events as a mouse makes
/// them. Nothing of another app is pressed: the right press is held back, the left one meets the ring.
#[cfg(target_os = "macos")]
fn pointer_test(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::probe::{hand, Hand};
    use ol_platform_macos::{on_main, panel};
    let Some(out) = std::env::args().skip_while(|a| a != "--pointer-test").nth(1) else { return false };
    let app = app.clone();
    std::thread::spawn(move || {
        pause(900);
        for (n, id) in ["window", "system"].into_iter().enumerate() {
            let args = json!({ "id": id, "enabled": true });
            let _ = crate::commands::run(&app, &format!("pointer-{n}"), "local-ui", "modules.set", args);
        }
        pause(900);
        let home = app.cursor_position().map(|p| {
            let k = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
            (p.x / k, p.y / k)
        });
        let mut failed: Vec<&str> = Vec::new();
        let mut say = |name: &'static str, ok: bool| {
            eprintln!("{} {name}", if ok { "ok  " } else { "FAIL" });
            if !ok {
                failed.push(name);
            }
        };
        let out_now = || on_main(panel::is_visible).unwrap_or(false);
        let until = |on: bool| {
            (0..40).any(|_| {
                pause(50);
                out_now() == on
            })
        };
        let shows = |page: &str| crate::slide::shows(&app, page);
        let go = |x: f64, y: f64, dx: i64, dy: i64| {
            hand(Hand::Moved(dx, dy), x, y);
            pause(8)
        };
        let screen = on_main(|_| ()).ok().and_then(|()| app.primary_monitor().ok().flatten());
        let (w, h) = screen.map_or((1280.0, 800.0), |m| {
            (f64::from(m.size().width) / m.scale_factor(), f64::from(m.size().height) / m.scale_factor())
        });
        let x = w / 2.0;
        for i in 0..=20 {
            go(x, (200.0 - f64::from(i) * 12.0).max(0.0), 0, -12);
        }
        for _ in 0..20 {
            go(x, 0.0, 0, -14);
        }
        pause(700);
        say("hitting the upper edge opens nothing", !out_now());
        for _ in 0..10 {
            go(x, 0.0, 0, -12);
        }
        say("a second push opens what waits there", until(true) && shows("now"));
        for i in 0..=30 {
            go(x, f64::from(i) * 17.0, 0, 17);
        }
        say("it goes when the pointer goes", until(false));
        pause(400);
        let y = h / 2.0;
        hand(Hand::Right(true), x, y);
        pause(130);
        say("a press shows no ring yet", !out_now());
        say("held, the ring comes", until(true) && shows("ring"));
        pause(500);
        go(x + 60.0, y - 5.0, 60, -5);
        go(x, y, -60, 5);
        hand(Hand::Right(false), x, y);
        pause(500);
        say("let go in its middle it stays", out_now());
        hand(Hand::Left(true), x, y);
        pause(40);
        hand(Hand::Left(false), x, y);
        say("a press on its middle closes it", until(false));
        if let Ok((x, y)) = home {
            hand(Hand::Moved(0, 0), x, y);
        }
        let _ = std::fs::write(out, json!({ "ran": true, "failed": failed }).to_string());
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn pointer_test(_: &tauri::AppHandle) -> bool {
    false
}

/// Photographs every surface of the app, so that it can be held against the references.
/// `--gallery <folder> <today> <only: comma separated names, or all>`
#[cfg(target_os = "macos")]
fn gallery(app: &tauri::AppHandle) -> bool {
    use ol_platform_macos::probe;
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--gallery").skip(1).take(3).collect();
    let [dir, today, only] = args.as_slice() else { return false };
    let (app, dir, today, only) = (app.clone(), std::path::PathBuf::from(dir), today.clone(), only.clone());
    crate::slide::LOOK_ONLY.store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        pause(900);
        let pid = std::process::id().cast_signed();
        let mut n = 0;
        let mut run = |name: &str, args: Value| {
            n += 1;
            serde_json::to_value(crate::commands::run(&app, &format!("gallery-{pid}-{n}"), "local-ui", name, args))
                .unwrap_or_default()
        };
        let wanted = |name: &str| only == "all" || only.split(',').any(|o| name.starts_with(o));
        let picture = |id: Option<i64>, name: &str| {
            if let Some(id) = id {
                let args =
                    ["-x", "-o", "-l", &id.to_string(), &format!("{}/{name}.png", dir.display())].map(str::to_owned);
                let _ = std::process::Command::new("/usr/sbin/screencapture").args(args).status();
            }
        };
        let script = |text: &str| app.webview_windows().values().for_each(|w| drop(w.eval(text)));
        for m in ["window", "system", "media", "games", "focus", "file", "agent", "recall", "context"] {
            run("modules.set", json!({ "id": m, "enabled": true }));
        }
        for kind in ["note", "check", "habit", "day", "event"] {
            for i in run("items.list", json!({ "kind": kind, "today": today, "query": null }))["value"]
                .as_array()
                .into_iter()
                .flatten()
            {
                run("items.delete", json!({ "id": i["id"] }));
            }
        }
        for (kind, body) in [
            ("note", json!({ "text": "회의 준비\n자료 두 부 출력" })),
            ("note", json!({ "text": "장보기 목록" })),
            ("check", json!({ "title": "우유 사기", "done": false })),
            ("check", json!({ "title": "보고서 보내기", "done": true })),
            ("check", json!({ "title": "사진 고르기", "done": false })),
            (
                "habit",
                json!({ "title": "30분 걷기", "weekdays": [true, true, true, true, true, true, true], "done": [today] }),
            ),
            (
                "habit",
                json!({ "title": "책 읽기", "weekdays": [true, true, true, true, true, true, true], "done": [] }),
            ),
            ("day", json!({ "title": "설날", "date": "2027-02-07", "repeat": "none" })),
            ("day", json!({ "title": "생일", "date": "2020-01-14", "repeat": "yearly" })),
            ("event", json!({ "title": "디자인 회의", "day": today, "start": "23:10", "end": null })),
            ("event", json!({ "title": "저녁 약속", "day": today, "start": "23:40", "end": null })),
        ] {
            run("items.put", json!({ "kind": kind, "id": null, "body": body }));
        }
        for p in run("projects.list", json!({}))["value"]["projects"].as_array().into_iter().flatten() {
            run("projects.delete", json!({ "id": p["id"] }));
        }
        for (name, color, tag, apps) in [
            ("여름 영상", "#ff8f8f", "영상", ["com.apple.Music", "com.apple.calculator"]),
            ("보고서", "#7cc4ff", "회사", ["com.apple.Dictionary", "com.apple.TextEdit"]),
            ("공부", "#c8ec74", "혼자", ["com.apple.Notes", "com.apple.Dictionary"]),
        ] {
            let refs: Vec<Value> = apps
                .iter()
                .map(|a| json!({ "kind": "app", "label": a.rsplit('.').next(), "targets": { "macOS": a } }))
                .collect();
            run(
                "projects.save",
                json!({ "id": null, "name": name, "color": color, "note": "", "archived": false, "refs": refs, "tags": [tag], "preferred": name == "여름 영상" }),
            );
        }
        run("timer.start", json!({ "plan": { "kind": "countdown", "seconds": 600 } }));
        run("slide.set", json!({ "pinned": true, "readSelection": false, "edge": "right", "width": 384 }));
        if wanted("meter") || wanted("progress") {
            meter_pictures(&mut run, &picture, &dir);
        }
        for theme in ["light", "dark"] {
            run("settings.set", json!({ "key": "theme", "value": theme }));
            for page in ["today", "windows", "dock", "layouts", "progress", "games", "recall"] {
                let name = format!("{page}-{theme}");
                if !wanted(&name) {
                    continue;
                }
                run("slide.hide", json!({}));
                pause(260);
                run("slide.toggle", json!({ "page": page }));
                pause(750);
                picture(probe::window_of(pid), &name);
                if page == "progress" {
                    for (part, open) in [("usage", ""), ("usage-detail", "s.querySelector('details').open = true;")] {
                        script(&format!("{{ const s = document.querySelector('.spend'); if (s) {{ {open} s.scrollIntoView({{ block: 'start' }}); }} }}"));
                        pause(400);
                        picture(probe::window_of(pid), &format!("{name}-{part}"));
                    }
                }
                // Further looks and states inside a page, by the names the page itself gives them.
                if page == "today" {
                    for view in ["usage", "weather", "schedule", "timer", "habits", "days"] {
                        script(&format!("window.dispatchEvent(new CustomEvent('ol:view', {{ detail: '{view}' }}))"));
                        pause(550);
                        picture(probe::window_of(pid), &format!("{name}-{view}"));
                        script("window.dispatchEvent(new CustomEvent('ol:view', { detail: '' }))");
                        pause(180);
                    }
                }
            }
            for page in ["palette", "launcher", "apps", "dial", "slider", "drop"] {
                let name = format!("{page}-{theme}");
                if !wanted(&name) {
                    continue;
                }
                run("slide.hide", json!({}));
                pause(260);
                if page == "drop" {
                    app.state::<Arc<crate::file_commands::Files>>().take(&[dir.join("사진.png")]);
                }
                let look = match page {
                    "launcher" => "ring",
                    "apps" => "grid",
                    _ => "list",
                };
                script(&format!("localStorage.setItem('palette.look', '{look}')"));
                match page {
                    "palette" | "launcher" | "apps" => run("palette.toggle", json!({})),
                    "drop" => run("drop.toggle", json!({})),
                    _ => run("quick.toggle", json!({ "page": page })),
                };
                pause(700);
                picture(probe::window_of(pid), &name);
                if page == "drop" {
                    script("window.dispatchEvent(new CustomEvent('ol:view', { detail: 'image' }))");
                    pause(700);
                    picture(probe::window_of(pid), &format!("{name}-options"));
                    script("window.dispatchEvent(new CustomEvent('ol:view', { detail: '' }))");
                }
            }
            run("slide.hide", json!({}));
            pause(400);
            if theme == "dark" && wanted("set-songs-dark") {
                use ol_storage::SongEvent::{Heard, Liked, Unliked};
                for (title, what) in
                    [("첫 곡", Heard), ("둘째 곡", Heard), ("둘째 곡", Liked), ("셋째 곡", Heard), ("셋째 곡", Unliked)]
                {
                    let one = ol_storage::Song {
                        title: title.into(),
                        artist: "시험 가수".into(),
                        player: "spotify".into(),
                        what,
                        ..Default::default()
                    };
                    let _ = app.state::<Arc<crate::app::App>>().store().add_song(&one);
                }
            }
            for page in crate::commands::PAGES {
                let name = format!("set-{page}-{theme}");
                if wanted(&name) {
                    run("surface.show", json!({ "page": page }));
                    pause(900);
                    picture(probe::window_of(pid), &name);
                }
            }
            run("surface.hide", json!({}));
        }
        run("settings.set", json!({ "key": "theme", "value": "system" }));
        for palette in ["lcd", "amber", "blue", "pixel"] {
            let name = format!("today-{palette}");
            if wanted(&name) {
                run("settings.set", json!({ "key": "palette", "value": palette }));
                run("slide.toggle", json!({ "page": "today" }));
                pause(700);
                picture(probe::window_of(pid), &name);
                run("slide.hide", json!({}));
                pause(400);
            }
        }
        run("settings.set", json!({ "key": "palette", "value": "neutral" }));
        if wanted("ring") {
            use ol_core::platform::Selected;
            let files = vec![dir.join("사진.png"), dir.join("표지.png")];
            for (name, about) in [
                ("ring-files", Selected::Files(files)),
                ("ring-text", Selected::Text("가운데에 글자 수가 보입니다".into())),
                ("ring-own", Selected::Nothing),
            ] {
                run("slide.hide", json!({}));
                pause(400);
                let _ = crate::ring::pretend(&app, about, 600.0, 400.0);
                pause(700);
                picture(probe::window_of(pid), name);
                app.state::<Arc<crate::app::App>>().bus.publish(
                    "ring.aim",
                    None,
                    json!({ "x": 90, "y": -40, "up": false }),
                );
                pause(400);
                picture(probe::window_of(pid), &format!("{name}-aim"));
            }
            run("slide.hide", json!({}));
            pause(400);
        }
        if wanted("dialring") {
            run("slide.set", json!({ "dialHolds": ["volume", "brightness", "timer", "tracks", "desktops"] }));
            for look in ["light", "plain"] {
                run("slide.set", json!({ "dialLook": look }));
                run("quick.toggle", json!({ "page": "dial" }));
                pause(1500);
                script("document.querySelector('.badge')?.click()");
                pause(500);
                picture(probe::window_of(pid), &format!("dialring-{look}"));
                script("document.querySelectorAll('.jobs button')[3]?.click()");
                pause(500);
                picture(probe::window_of(pid), &format!("dialring-{look}-tracks"));
                run("quick.toggle", json!({ "page": "dial" }));
                pause(500);
            }
            run("slide.set", json!({ "dialLook": "light" }));
        }
        if wanted("mediacard") {
            app.state::<Arc<crate::ambient_commands::Ambient>>().pose_song(&dir.join("표지.png"));
            run("bar.set", json!({ "on": true, "kind": "widgets", "autoHide": false, "widgets": ["media", "clock"] }));
            pause(2500);
            picture(probe::window_of(pid), "mediacard-dock");
            for tile in ["media", "clock"] {
                run("tile.open", json!({ "tile": tile, "x": 20.0, "y": 8.0, "w": 200.0, "h": 50.0 }));
                pause(1100);
                picture(probe::window_of(pid), &format!("mediacard-{tile}"));
                run("slide.hide", json!({}));
                pause(500);
            }
            run("bar.set", json!({ "on": false }));
        }
        if wanted("menu") {
            run("slide.hide", json!({}));
            pause(400);
            run("slide.toggle", json!({ "page": "windows" }));
            pause(900);
            script("document.querySelector('.foot [aria-expanded]')?.click()");
            pause(900);
            picture(probe::window_of(pid), "menu");
            run("slide.hide", json!({}));
            pause(400);
        }
        if wanted("tab") {
            use ol_core::window::Edge;
            for (name, edge, open) in
                [("tab-rest", Edge::Right, false), ("tab-open", Edge::Right, true), ("tab-left", Edge::Left, true)]
            {
                let card = Rect::new(if edge == Edge::Right { 900.0 } else { 0.0 }, 50.0, 380.0, 700.0);
                let id = ol_platform_macos::on_main(move |m| ol_platform_macos::tab::pose(m, edge, card, open));
                pause(700);
                picture(id.ok().map(|n| n as i64), name);
            }
        }
        if wanted("bulge") {
            use ol_platform_macos::push::{self, Place};
            for (name, place, along) in
                [("bulge-side", Place::Side(ol_core::window::Edge::Right), 400.0), ("bulge-top", Place::Top, 640.0)]
            {
                for (part, share) in [("a", 0.0), ("b", 0.8)] {
                    let screen = Rect::new(0.0, 0.0, 1280.0, 800.0);
                    let id = ol_platform_macos::on_main(move |m| push::bulge(m, place, screen, along, share));
                    pause(400);
                    picture(id.ok().flatten().map(|n| n as i64), &format!("{name}-{part}"));
                }
            }
        }
        if wanted("shelf") {
            run("slide.hide", json!({}));
            app.state::<Arc<crate::ambient_commands::Ambient>>().pose_song(&dir.join("표지.png"));
            app.state::<Arc<crate::ambient_commands::Ambient>>().pose(&dir.join("사진.png"));
            for (name, clock, widgets) in [
                (
                    "shelf-1",
                    "round",
                    json!(["battery", "memory", "line", "clock", "week", "photo", "line", "media", "line", "dock"]),
                ),
                ("shelf-2", "led", json!(["clock", "weather", "line", "today", "focus", "sound", "line", "media"])),
                ("shelf-3", "plain", json!(["today", "cpu", "memory", "network", "heat", "busy", "line", "dock"])),
            ] {
                let set = run(
                    "bar.set",
                    json!({ "on": true, "kind": "widgets", "autoHide": false, "clock": clock, "widgets": widgets }),
                );
                pause(1200);
                pause(3400);
                picture(probe::window_of(pid), name);
                eprintln!("{name}: {} {}", set["ok"], run("shelf.load", json!({}))["value"]);
            }
            // What is set on the clock stands beside the hour: both, the alarm alone, the timer alone.
            let ring = json!({ "time": "07:30", "label": "", "weekdays": vec![true; 7], "on": true });
            let alarm = run("items.put", json!({ "kind": "alarm", "id": "alarm-shelf", "body": ring }));
            for (clock, name) in [("led", "both"), ("round", "alarm"), ("plain", "timer")] {
                run(
                    "bar.set",
                    json!({ "on": true, "kind": "widgets", "autoHide": false, "clock": clock, "widgets": ["clock", "line", "media"] }),
                );
                run("timer.reset", json!({}));
                if name != "alarm" {
                    run("timer.start", json!({ "plan": { "kind": "countdown", "seconds": 600 } }));
                }
                if name == "timer" {
                    run("items.delete", json!({ "id": "alarm-shelf" }));
                }
                pause(2600);
                picture(probe::window_of(pid), &format!("shelf-clock-{name}"));
            }
            eprintln!("alarm for the picture: {}", alarm["ok"]);
            run("bar.set", json!({ "on": false }));
            for (card, size) in [("timer", 0), ("clock", 1), ("schedule", 2), ("agent", 1)] {
                run("pip.set", json!({ "card": card, "size": size }));
                pause(1300);
                picture(probe::window_of(pid), &format!("shelf-pip-{card}"));
            }
            run("pip.set", json!({ "card": "" }));
            let wrong = run("shelf.press", json!({ "at": 0, "name": "없는 앱", "what": "open" }));
            eprintln!("wrong name refused: {}", wrong["code"]);
            run("bar.set", json!({ "on": false }));
        }
        // The fan with the covers of the songs before, next to a long title: that is when they need the most room.
        if wanted("pile") {
            let ambient = app.state::<Arc<crate::ambient_commands::Ambient>>();
            let on = json!({ "on": true, "onlyPlaying": false, "scene": "cards", "words": "large", "season": "none" });
            run("ambient.set", on);
            run("slide.toggle", json!({ "page": "windows" }));
            pause(300);
            let _ = app.get_webview_window("slide").map(|w| w.eval("location.hash = '#ambient'; location.reload()"));
            let _ = ol_platform_macos::on_main(|m| {
                use ol_platform_macos::panel::{show, From, Look, Shape};
                show(m, Rect::new(60.0, 60.0, 1120.0, 700.0), From::Air, false, true, Shape::Card, Look::default());
            });
            pause(1200);
            for n in [5, 4, 3, 2] {
                ambient.pose_song(&dir.join(format!("표지{n}.png")));
                pause(500);
            }
            ambient.pose_song(&dir.join("표지.png"));
            pause(700);
            for (framing, ground, words) in [
                ("wide", "dark", "large"),
                ("medium", "dark", "large"),
                ("close", "dark", "large"),
                ("medium", "light", "large"),
                ("medium", "dark", "card"),
                ("close", "dark", "card"),
            ] {
                run("ambient.set", json!({ "framing": framing, "ground": ground, "words": words }));
                pause(900);
                picture(probe::window_of(pid), &format!("pile-{framing}-{ground}-{words}"));
            }
            // How far the title or its card is from the nearest cover, for certain; nought when they touch.
            let measure = r#"(() => { const t = document.querySelector('.names, .pane')?.getBoundingClientRect(); if (!t) return ''; let worst = 1e9;
                for (const c of document.querySelectorAll('.card')) { const m = new DOMMatrix(getComputedStyle(c).transform), w = c.offsetWidth, h = c.offsetHeight, o = c.offsetParent.getBoundingClientRect();
                    const at = (x, y) => { const p = m.transformPoint(new DOMPoint(x - w / 2, y - h / 2)); return [p.x + w / 2 + o.x, p.y + h / 2 + o.y]; };
                    for (let i = 0; i <= 60; i++) for (const [x, y] of [at(w * i / 60, h), at(0, h * i / 60), at(w, h * i / 60)]) { const dx = Math.max(t.left - x, 0, x - t.right), dy = Math.max(t.top - y, 0, y - t.bottom); worst = Math.min(worst, Math.hypot(dx, dy)); } }
                return JSON.stringify([Math.round(worst), Math.round(t.top), Math.round(t.bottom), innerWidth, innerHeight]); })()"#;
            for words in ["large", "card"] {
                for framing in ["wide", "medium", "close"] {
                    run("ambient.set", json!({ "framing": framing, "words": words }));
                    pause(900);
                    let (tx, rx) = std::sync::mpsc::channel();
                    let _ = app.get_webview_window("slide").map(|w| {
                        w.eval_with_callback(measure, move |s| {
                            let _ = tx.send(s);
                        })
                    });
                    let room = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or_default();
                    eprintln!("room {words} {framing}: {room}");
                }
            }
            run("slide.hide", json!({}));
        }
        if wanted("scene") {
            let ambient = app.state::<Arc<crate::ambient_commands::Ambient>>();
            ambient.pose_song(&dir.join("표지.png"));
            run("ambient.set", json!({ "on": true, "onlyPlaying": false }));
            pause(1500);
            // The desktop cannot be photographed while the person works in a full-screen app, so the page is also
            // shown in the panel, in the shape of a screen.
            run("slide.hide", json!({}));
            run("slide.toggle", json!({ "page": "windows" }));
            pause(300);
            let _ = app.get_webview_window("slide").map(|w| w.eval("location.hash = '#ambient'; location.reload()"));
            let _ = ol_platform_macos::on_main(|m| {
                let at = Rect::new(60.0, 60.0, 1120.0, 700.0);
                ol_platform_macos::panel::show(
                    m,
                    at,
                    ol_platform_macos::panel::From::Air,
                    false,
                    true,
                    ol_platform_macos::panel::Shape::Card,
                    ol_platform_macos::panel::Look::default(),
                );
            });
            pause(1200);
            for (scene, framing, season, detail) in [
                ("glass", "medium", "none", "fine"),
                ("glass", "medium", "none", "medium"),
                ("cards", "medium", "none", "fine"),
                ("pixels", "medium", "none", "fine"),
                ("glass", "close", "none", "coarse"),
                ("cards", "close", "none", "fine"),
                ("cards", "medium", "none", "coarse"),
                ("pixels", "medium", "none", "fine"),
                ("pixels", "medium", "none", "coarse"),
                ("pixels", "wide", "none", "medium"),
            ] {
                run("ambient.set", json!({ "scene": scene, "framing": framing, "season": season, "detail": detail }));
                pause(750);
                picture(probe::window_of(pid), &format!("scene-{scene}-{framing}-{detail}"));
            }
            for (scene, ground) in
                [("color", "dark"), ("color", "light"), ("cards", "light"), ("pixels", "light"), ("glass", "light")]
            {
                for words in ["large", "card", "none"] {
                    let set = json!({ "scene": scene, "ground": ground, "words": words, "framing": "medium", "detail": "fine" });
                    run("ambient.set", set);
                    pause(700);
                    picture(probe::window_of(pid), &format!("scene-{scene}-on-{ground}-{words}"));
                }
            }
            run("ambient.set", json!({ "ground": "dark", "words": "large" }));
            // The figure of the song under a pointer that is made up, pulled, and as the next song comes.
            run("ambient.set", json!({ "scene": "glass", "framing": "medium" }));
            pause(700);
            let place = r#"(() => { const r = document.querySelector('[data-clock]').getBoundingClientRect(); return JSON.stringify([r.x, r.y, r.width, r.height]); })()"#;
            let (tx, rx) = std::sync::mpsc::channel();
            let _ = app.get_webview_window("slide").map(|w| {
                w.eval_with_callback(place, move |s| {
                    let _ = tx.send(s);
                })
            });
            let text = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or_default();
            let text: String = serde_json::from_str(&text).unwrap_or_default();
            let r: Vec<f64> = serde_json::from_str(&text).unwrap_or_else(|_| vec![0.0; 4]);
            eprintln!("figure {r:?}");
            let hand = |kind: &str, share: f64| {
                let at = json!({ "kind": kind, "x": r[0] + r[2] * share, "y": r[1] + r[3] * 0.3, "by": 0 });
                let _ = tauri::Emitter::emit_to(&app, "slide", "ol:hand", at);
            };
            for share in [0.6, 0.66, 0.7] {
                hand("over", share);
                pause(60);
            }
            pause(500);
            picture(probe::window_of(pid), "scene-clock-over");
            hand("down", 0.7);
            for i in 0..8 {
                hand("drag", 0.7 + f64::from(i) * 0.02);
                pause(40);
            }
            pause(400);
            picture(probe::window_of(pid), "scene-clock-pulled");
            hand("up", 0.84);
            hand("out", 0.0);
            pause(400);
            ambient.pose_song(&dir.join("사진.png"));
            for (n, ms) in [(1, 60), (2, 170), (3, 600)] {
                pause(ms);
                picture(probe::window_of(pid), &format!("scene-clock-next-{n}"));
            }
            for scene in ["cards", "color", "pixels"] {
                run("ambient.set", json!({ "scene": scene, "framing": "medium" }));
                pause(900);
                picture(probe::window_of(pid), &format!("scene-{scene}-long"));
            }
            run("ambient.set", json!({ "on": false }));
        }
        if wanted("meter") || wanted("progress") {
            run("spend.set", json!({ "on": false }));
            run("agent.connect", json!({ "connected": false }));
        }
        run("timer.reset", json!({}));
        run("slide.set", json!({ "pinned": false }));
        let _ = std::fs::write(dir.join("done"), "ok");
        app.exit(0);
    });
    true
}
/// The shape with the usage at both edges and all heights, and carried from one to the other by a pointer that is made
/// up. Codex is what this computer has; the figures of Claude are made up and come the way they really would: through the
/// command that stands in the settings of the demo.
#[cfg(target_os = "macos")]
fn meter_pictures(
    run: &mut impl FnMut(&str, Value) -> Value,
    picture: &impl Fn(Option<i64>, &str),
    dir: &std::path::Path,
) {
    use crate::spend::{finger, pose};
    use std::io::Write;
    let base = |edge: &str, height: f64, show: usize| json!({ "on": true, "edge": edge, "height": height, "period": 1, "show": show, "budget": 0.0 });
    let look = |what: u32, name: &str| {
        let w = pose(what, 1.0);
        pause(1200);
        picture(w.map(|w| w as i64), name);
    };
    run("agent.connect", json!({ "connected": false }));
    run("spend.set", json!({ "on": false }));
    run("spend.set", base("left", 0.0, 0));
    pause(6000);
    look(3, "meter-hint-arm");
    look(9, "meter-hint-sheet");
    let mut log = vec![json!({ "before": run("spend.get", json!({}))["value"]["plans"] })];
    run("agent.connect", json!({ "connected": true }));
    let home = std::env::var("HOME").unwrap_or_default();
    let file = format!("{home}/Library/Application Support/local.operatinglayer.desktop/demo/claude-settings.json");
    let settings: Value =
        std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let now = crate::focus::unix();
    let message = json!({ "session_id": "demo", "rate_limits": {
        "five_hour": { "used_percentage": 47.4, "resets_at": now + 7800 },
        "seven_day": { "used_percentage": 91, "resets_at": now + 3 * 86_400 } } });
    let line = settings["statusLine"]["command"].as_str().unwrap_or("false");
    let child = std::process::Command::new("/bin/sh")
        .args(["-c", line])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn();
    if let Ok(mut c) = child {
        if let Some(mut i) = c.stdin.take() {
            let _ = i.write_all(message.to_string().as_bytes());
        }
        let out = c.wait_with_output().ok();
        log.push(json!({ "lineOk": out.as_ref().map(|o| o.status.success()), "said": out.map(|o| o.stdout.len()) }));
    }
    pause(1500);
    log.push(json!({ "after": run("spend.get", json!({}))["value"]["plans"] }));
    for (edge, height, place) in [
        ("left", 0.0, "left-top"),
        ("left", 1.0, "left-bottom"),
        ("right", 0.5, "right-middle"),
        ("right", 1.0, "right-bottom"),
    ] {
        run("spend.set", base(edge, height, 0));
        pause(1500);
        for (what, name) in [(0, "dot"), (1, "rings"), (2, "arm"), (3, "arm2"), (9, "sheet"), (8, "detail")] {
            look(what, &format!("meter-{place}-{name}"));
            log.push(json!({ "at": place, "what": name, "window and shape": finger(None).0 }));
        }
        look(0, &format!("meter-{place}-closed"));
    }
    run("spend.set", base("right", 1.0, 1));
    pause(1500);
    look(2, "meter-money-arm");
    // Taken hold of at the right edge, carried across, and let go beyond the upper left corner.
    run("spend.set", base("right", 1.0, 0));
    pause(1200);
    let area = finger(None).0[0].clone();
    let from = (area[0].as_f64().unwrap_or(0.0), area[1].as_f64().unwrap_or(0.0));
    let from = if from == (0.0, 0.0) {
        (area["x"].as_f64().unwrap_or(900.0), area["y"].as_f64().unwrap_or(500.0))
    } else {
        from
    };
    for i in 0..=30 {
        let k = f64::from(i) / 30.0;
        let (_, hand) = finger(Some(((from.0 * (1.0 - k) - 40.0 * k, from.1 * (1.0 - k) - 40.0 * k), true)));
        if i % 10 == 0 {
            pause(300);
            picture(hand.map(|w| w as i64), &format!("meter-carried-{i:02}"));
        }
        pause(16);
    }
    finger(Some(((-40.0, -40.0), false)));
    pause(1500);
    let (at, hand) = finger(None);
    let prefs = run("spend.get", json!({}))["value"]["prefs"].clone();
    log.push(json!({ "dropped": prefs, "hand": hand, "window and shape": at }));
    picture(pose(100, 1.0).map(|w| w as i64), "meter-dropped");
    let _ = std::fs::write(dir.join("meter.json"), format!("{:#}\n", json!(log)));
}
#[cfg(not(target_os = "macos"))]
fn gallery(_: &tauri::AppHandle) -> bool {
    false
}

/// What the page is operated with: it finds a control by the name a screen reader says, makes sure that it can be seen,
/// reached and is switched on, and presses it inside our own page. Nobody's pointer or keyboard is touched.
const HANDS: &str = r"(() => {
  if (window.T) return;
  const seen = (e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(e).visibility !== 'hidden'; };
  const name = (e) => (e.getAttribute('aria-label') || e.textContent || e.title || '').replace(/\s+/g, ' ').trim();
  const all = (sel) => [...document.querySelectorAll(sel)].filter(seen);
  const pick = (text, sel) => { const l = all(sel || 'button,[role=switch],[role=radio],summary'); return l.find((e) => name(e) === text) || l.find((e) => name(e).startsWith(text)) || l.find((e) => name(e).includes(text)); };
  const small = new Set();
  const press = (e) => {
    if (!e) return 'missing';
    if (e.disabled) return 'disabled';
    e.scrollIntoView({ block: 'center' });
    const area = e.closest('label') || e, r = area.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2, on = document.elementFromPoint(x, y);
    if (!on || !(area.contains(on) || on.contains(area))) return 'covered';
    if (r.width < 28 || r.height < 28) small.add(name(e) + ' ' + Math.round(r.width) + 'x' + Math.round(r.height));
    const at = { bubbles: true, cancelable: true, button: 0, pointerId: 1, clientX: x, clientY: y };
    e.dispatchEvent(new PointerEvent('pointerdown', at)); e.dispatchEvent(new PointerEvent('pointerup', at)); e.click();
    return 'ok';
  };
  const RealDate = Date;
  window.T = {
    small: () => [...small],
    click: (text, sel) => press(pick(text, sel)),
    at: (sel) => press(all(sel)[0]),
    /** Writes into a field as a person would leave it, and answers with what stands in it then. */
    type: (sel, text) => {
      const e = all(sel)[0];
      if (!e) return 'missing';
      if (e.disabled) return 'disabled';
      e.focus();
      const kind = e instanceof HTMLTextAreaElement ? HTMLTextAreaElement : e instanceof HTMLSelectElement ? HTMLSelectElement : HTMLInputElement;
      Object.getOwnPropertyDescriptor(kind.prototype, 'value').set.call(e, text);
      e.dispatchEvent(new Event('input', { bubbles: true })); e.dispatchEvent(new Event('change', { bubbles: true }));
      return 'ok';
    },
    /** The return key: what the page does with it, and then what a form does. */
    enter: (sel) => {
      const e = all(sel)[0];
      if (!e) return 'missing';
      if (e.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })) && e.form) e.form.requestSubmit();
      return 'ok';
    },
    key: (sel, key) => { const e = all(sel)[0]; if (!e) return 'missing'; e.focus(); e.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })); return 'ok'; },
    has: (text) => document.getElementById('app').innerText.replace(/\s+/g, ' ').includes(text),
    there: (text, sel) => !!pick(text, sel),
    text: (sel) => { const e = all(sel)[0]; return e ? (e.value ?? e.innerText).replace(/\s+/g, ' ').trim() : null; },
    count: (sel) => all(sel).length,
    /** Lets this page believe in another time. */
    clock: (ms) => { window.Date = class extends RealDate { constructor(...a) { if (a.length) super(...a); else super(RealDate.now() + ms); } static now() { return RealDate.now() + ms; } }; window.dispatchEvent(new Event('ol:day')); },
  };
})()";

/// `--today-test <result.json> <folder> <first|again>`: every function of 오늘 from the press of a button to what is
/// stored and back to what is shown, on the real page of this running copy. The panel is made invisible, no sound is
/// made, and calendar and reminders are made up. "again" looks after a restart whether everything is still there.
fn today_test(app: &tauri::AppHandle) -> bool {
    #[cfg(target_os = "macos")]
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--today-test").skip(1).take(3).collect();
    let [out, dir, part] = args.as_slice() else { return false };
    let (app, out, dir, again) = (app.clone(), out.clone(), dir.clone(), part == "again");
    crate::slide::LOOK_ONLY.store(true, std::sync::atomic::Ordering::SeqCst);
    #[cfg(target_os = "macos")]
    {
        // Out of the person's sight and out of the way of their pointer.
        let app = app.clone();
        std::thread::spawn(move || loop {
            for (_, w) in app.webview_windows() {
                // SAFETY: Tauri hands out its live WKWebView on the main thread.
                let _ = w.with_webview(|v| unsafe { ol_platform_macos::probe::unseen(v.inner()) });
            }
            pause(12);
        });
    }
    std::thread::spawn(move || {
        pause(900);
        let mut t = Today { app: app.clone(), n: 0, rows: Vec::new(), page: "slide", part: "" };
        if again {
            t.after_a_restart();
        } else {
            t.everything();
        }
        let failed = t.rows.iter().filter(|r| r["ok"] != true).count();
        let mut table = String::from("| 기능 | 무엇을 했나 | 결과 |\n|---|---|---|\n");
        for r in &t.rows {
            let ok = if r["ok"] == true { "됨".to_owned() } else { format!("안 됨: {}", r["detail"]) };
            table += &format!(
                "| {} | {} | {ok} |\n",
                r["part"].as_str().unwrap_or_default(),
                r["what"].as_str().unwrap_or_default()
            );
        }
        let name = if again { "again" } else { "first" };
        let _ = std::fs::write(format!("{dir}/{name}.md"), table);
        let small = t.js("T.small()");
        let text =
            json!({ "passed": t.rows.len() - failed, "failed": failed, "smallTargets": small, "results": t.rows });
        let _ = std::fs::write(&out, format!("{text:#}\n"));
        app.exit(0);
    });
    true
}

/// `--find-test <result.json> <folder>`: searches for files and looks at the disk on the real pages, with a home made up
/// for it in OL_FIND_HOME. What is moved to the trash goes to OL_TEST_TRASH instead.
fn find_test(app: &tauri::AppHandle) -> bool {
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--find-test").skip(1).take(2).collect();
    let [out, dir] = args.as_slice() else { return false };
    let Some(home) = std::env::var_os("OL_FIND_HOME").map(std::path::PathBuf::from) else { return false };
    let (app, out, dir) = (app.clone(), out.clone(), dir.clone());
    crate::slide::LOOK_ONLY.store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        use tauri::Manager;
        pause(900);
        let mut t = Today { app: app.clone(), n: 0, rows: Vec::new(), page: "slide", part: "파일 찾기" };
        #[cfg(not(target_os = "macos"))]
        let picture = |name: &str| pause(if dir.is_empty() || name.is_empty() { 0 } else { 100 });
        #[cfg(target_os = "macos")]
        let picture = |name: &str| {
            pause(500);
            if let Some(id) = ol_platform_macos::probe::window_of(std::process::id().cast_signed()) {
                let to = format!("{dir}/{name}.png");
                let _ = std::process::Command::new("/usr/sbin/screencapture")
                    .args(["-x", "-o", "-l", &id.to_string(), &to])
                    .status();
            }
        };
        let field = ".palette input";
        t.run("modules.set", json!({ "id": "system", "enabled": true }));
        t.run("find.set", json!({ "on": false }));
        t.run("palette.toggle", json!({}));
        pause(700);
        t.js("localStorage.setItem('palette.look', 'list')");
        t.type_in(field, "보고");
        let asks = t.shows("내 파일도 이름으로 찾기");
        t.check("꺼져 있으면 먼저 묻기", asks && !t.shows_now("보고서"), Value::Null);
        t.act("T.click('내 파일도 이름으로 찾기', '[role=option]')", "내 파일도 찾기");
        let found = t.shows("보고서 최종.hwp");
        t.check("켜자마자 이름으로 찾기", found, t.js("T.text('.list')"));
        picture("찾기-목록");
        t.type_in(field, "ㅇㄷㄱㅇ");
        let found = t.shows("임대 계약서.pdf");
        t.check("초성으로 찾기", found, Value::Null);
        t.act("T.click('파일', '.seg [role=radio]')", "파일 보기");
        t.type_in(field, "여행 jpg");
        let found = t.shows("바다.jpg") && !t.shows_now("산책.jpg");
        t.check("폴더 이름을 함께 써서 좁히기", found, t.js("T.text('.list')"));
        t.type_in(field, "jpg");
        t.shows("산책.jpg");
        picture("찾기-파일");
        // Something happens on the disk while the search is open.
        let fresh = home.join("Documents/방금 만든 문서.txt");
        let _ = std::fs::write(&fresh, "x");
        let start = std::time::Instant::now();
        let mut seen = false;
        while !seen && start.elapsed() < Duration::from_secs(8) {
            t.type_in(field, "방금");
            pause(250);
            seen = t.shows_now("방금 만든 문서.txt");
            t.type_in(field, "방금 만");
            pause(250);
        }
        t.check("새 파일이 바로 나오기", seen, json!(format!("{:?}", start.elapsed())));
        let _ = std::fs::remove_file(&fresh);
        t.type_in(field, "방금");
        let gone = t.hides("방금 만든 문서.txt");
        t.check("없어진 파일은 빼기", gone, Value::Null);
        t.type_in(field, "zzzz없는이름");
        let none = t.shows("검색 결과가 없습니다");
        t.check("없는 이름", none, Value::Null);
        t.run("palette.toggle", json!({}));
        let find = app.state::<Arc<crate::find::Find>>().inner().clone();
        t.check("검색하는 동안 이름을 들고 있기", find.awake(), Value::Null);

        t.part = "저장 공간";
        t.page = "main";
        t.run("surface.show", json!({ "page": "storage" }));
        t.shows("디스크 전체");
        pause(700);
        picture("공간-처음");
        t.at(".content .group .row:nth-child(2) button");
        let read = t.shows("동영상");
        t.check("내 폴더 재기", read, t.js("T.text('.split ul')"));
        picture("공간-지도");
        let before = t.js("T.text('.core strong')");
        t.act("T.click('동영상', '.name')", "동영상");
        let inside = t.shows("긴 영상.mov");
        t.check("폴더 안으로 들어가기", inside, t.js("T.text('nav[aria-label=위치]')"));
        picture("공간-안");
        t.at(".core");
        let out_again = t.shows("다운로드");
        t.check("가운데를 눌러 위로", out_again, Value::Null);
        let locked = t.js("[...document.querySelectorAll('.split li')].filter((l) => l.innerText.includes('문서')).every((l) => l.querySelector('input').disabled)");
        t.check("홈의 기본 폴더는 고를 수 없음", locked == true, locked);
        t.act("T.click('정리할 만한 파일', '[role=radio]')", "정리할 만한 파일");
        let shown = t.shows("다시 만들어지는 파일") && t.shows("설치 파일");
        t.check("정리할 만한 파일 보기", shown, Value::Null);
        t.act("T.click('다시 만들어지는 파일 모두 선택')", "모두 선택");
        picture("공간-정리");
        t.click("휴지통으로 옮기기");
        let modules = home.join("작업/웹/node_modules");
        t.check("한 번 눌러서는 옮기지 않기", modules.is_dir(), Value::Null);
        t.click("한 번 더 누르면 옮깁니다");
        let moved = t.until(|_| !modules.exists());
        let trash = std::env::var_os("OL_TEST_TRASH").map(std::path::PathBuf::from).unwrap_or_default();
        t.check(
            "고른 것만 휴지통으로",
            moved && trash.join("node_modules").is_dir() && home.join("Downloads/설치.dmg").is_file(),
            Value::Null,
        );
        t.act("T.click('중복 파일', '[role=radio]')", "중복 파일");
        t.at(".content .btn.strong");
        let shown = t.shows("겹치는 용량");
        t.check(
            "내용이 같은 파일 찾기",
            shown && t.js("T.count('.twins')") == 1 && t.js("T.count('.twins label')") == 3,
            t.js("T.text('.content')"),
        );
        t.click("하나씩만 남기기");
        let lasts = t.js("T.count('.twins input:disabled')");
        t.check("마지막 하나는 고를 수 없음", lasts == 1, lasts);
        picture("공간-중복");
        // One of them changes after it was compared.
        let (down, desk, kept) = (
            home.join("Downloads/긴 영상 (1).mov"),
            home.join("Desktop/긴 영상 복사본.mov"),
            home.join("Movies/긴 영상.mov"),
        );
        let _ = std::fs::OpenOptions::new()
            .write(true)
            .open(&desk)
            .and_then(|mut f| std::io::Write::write_all(&mut f, b"changed"));
        t.click("휴지통으로 옮기기");
        t.click("한 번 더 누르면 옮깁니다");
        let moved = t.until(|_| !down.exists());
        pause(400);
        t.check(
            "같은 것만 옮기고 바뀐 것과 원본은 남기기",
            moved && desk.is_file() && kept.is_file(),
            json!([down.exists(), desk.exists(), kept.exists()]),
        );
        t.act("T.click('전체 보기', '[role=radio]')", "전체 보기");
        let after = t.js("T.text('.core strong')");
        t.check("옮긴 만큼 줄어들기", before != after, json!([before, after]));
        t.run("surface.hide", json!({}));

        t.part = "가벼움";
        pause(27_000);
        t.check("검색이 끝나면 이름을 내려놓기", !find.awake(), Value::Null);
        t.run("find.set", json!({ "on": false }));
        let failed = t.rows.iter().filter(|r| r["ok"] != true).count();
        let text = json!({ "passed": t.rows.len() - failed, "failed": failed, "smallTargets": t.js("T.small()"), "results": t.rows });
        let _ = std::fs::write(&out, format!("{text:#}\n"));
        app.exit(0);
    });
    true
}

/// `--share-test <result.json> <folder> <a|b> <other port>`: one of two copies that act as two computers. They meet on the
/// real page, by its buttons, and wait for each other with files in the folder. Each has a clipboard of its own.
#[cfg(target_os = "macos")]
fn share_test(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--share-test").skip(1).take(4).collect();
    let [out, dir, role, port] = args.as_slice() else { return false };
    let (app, out, dir, first) = (app.clone(), out.clone(), std::path::PathBuf::from(dir), role == "a");
    let role = role.clone();
    let Ok(port) = port.parse::<u16>() else { return false };
    crate::slide::LOOK_ONLY.store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        use ol_platform_macos::probe;
        pause(900);
        let mut t = Today { app: app.clone(), n: 0, rows: Vec::new(), page: "main", part: "함께 쓰기" };
        let shares = app.state::<Arc<crate::share::Shares>>().inner().clone();
        let os = app.state::<Arc<crate::app::App>>().platform.clone();
        let picture = |name: &str| {
            pause(400);
            if let Some(id) = probe::window_of(std::process::id().cast_signed()) {
                let to = format!("{}/{role}-{name}.png", dir.display());
                let _ = std::process::Command::new("/usr/sbin/screencapture")
                    .args(["-x", "-o", "-l", &id.to_string(), &to])
                    .status();
            }
        };
        let say = |what: &str, text: &str| std::fs::write(dir.join(format!("{role}.{what}")), text).is_ok();
        let other = if first { "b" } else { "a" };
        let hear = |what: &str| {
            for _ in 0..400 {
                if let Ok(s) = std::fs::read_to_string(dir.join(format!("{other}.{what}"))) {
                    return Some(s);
                }
                pause(50);
            }
            None
        };
        t.run("surface.show", json!({ "page": "share" }));
        t.at(".head [role=switch]");
        let on = t.shows("새 기기 연결");
        t.check("켜기", on, Value::Null);
        t.click("찾기");
        t.shows("그만 찾기");
        say("visible", "");
        hear("visible");
        let place = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        shares.hint(place);
        let name = if first { "서재 PC" } else { "거실 맥" };
        let found = t.shows(name);
        t.check("이름으로 보이기", found, Value::Null);
        picture("찾음");
        if first {
            t.act(&format!("[...document.querySelectorAll('.row')].filter((r) => r.innerText.includes('{name}')).map((r) => {{ r.querySelector('button').click(); return 'ok'; }})[0] ?? 'missing'"), "연결");
        }
        let asked = t.shows("같은 숫자가 보이나요?");
        let code = t.js("T.text('.ask strong')").as_str().unwrap_or_default().to_owned();
        picture("숫자");
        say("code", &code);
        let theirs = hear("code");
        t.check(
            "두 화면에 같은 숫자",
            asked && code.len() == 7 && theirs.as_deref() == Some(&code),
            json!([code, theirs]),
        );
        t.click("같습니다");
        let linked = t.shows("연결됨");
        t.check("연결", linked, t.js("T.text('.content')"));
        picture("연결");
        say("linked", "");
        hear("linked");

        t.part = "클립보드";
        let text_here = |want: &str| {
            for _ in 0..80 {
                if os.clipboard_text().as_deref() == Some(want) {
                    return true;
                }
                pause(100);
            }
            false
        };
        // One pixel wide stripes, so that a wrong picture is seen.
        let stripes = || {
            let mut b = std::io::Cursor::new(Vec::new());
            let i =
                image::RgbaImage::from_fn(640, 400, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255]));
            let _ = image::DynamicImage::from(i).write_to(&mut b, image::ImageFormat::Png);
            b.into_inner()
        };
        pause(3200);
        if first {
            let start = std::time::Instant::now();
            probe::copy("거실에서 복사한 글 🎈", false);
            hear("text");
            t.check(
                "글이 넘어가는 데 걸린 시간",
                start.elapsed() < Duration::from_secs(4),
                json!(format!("{:?}", start.elapsed())),
            );
            probe::copy("암호 1234", true);
            pause(1500);
            say("secret", "");
            let mut got = None;
            for _ in 0..100 {
                got = os.clipboard_picture();
                if got.is_some() {
                    break;
                }
                pause(100);
            }
            let same = got.and_then(|g| image::load_from_memory(&g).ok()).map(|i| i.to_rgba8())
                == image::load_from_memory(&stripes()).ok().map(|i| i.to_rgba8());
            t.check("그림이 그대로 넘어오기", same, Value::Null);
            say("picture", "");
        } else {
            let there = text_here("거실에서 복사한 글 🎈");
            say("text", "");
            t.check("글이 넘어오기", there, json!(os.clipboard_text()));
            hear("secret");
            t.check(
                "비밀로 표시된 것은 넘어오지 않기",
                os.clipboard_text().as_deref() == Some("거실에서 복사한 글 🎈"),
                Value::Null,
            );
            let _ = os.set_clipboard_picture(&stripes());
            hear("picture");
        }

        t.part = "파일";
        let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let inbox = home.join("Downloads");
        if first {
            let from = dir.join("보낼 것");
            *shares.dropped.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                vec![from.join("사진 모음"), from.join("큰 영상.mov")];
            let at = t.js("(() => { const r = document.querySelector('[data-peer]').getBoundingClientRect(); return [r.left + r.width / 2, r.top + 20]; })()");
            let bus = &app.state::<Arc<crate::app::App>>().bus;
            bus.publish("share.drag", None, json!({ "state": "over", "x": at[0], "y": at[1] }));
            let shown = t.shows("놓으면 보냅니다");
            t.check("끌고 오면 카드가 받을 준비", shown, at.clone());
            picture("끌기");
            let start = std::time::Instant::now();
            bus.publish("share.drag", None, json!({ "state": "drop", "x": at[0], "y": at[1] }));
            t.shows("보내는 중");
            picture("보내기");
            let done = (0..500).any(|_| {
                pause(50);
                t.shows_now("보냄")
            });
            t.check("폴더와 큰 파일 보내기", done, json!(format!("{:?}", start.elapsed())));
            say("sent", "");
        } else {
            hear("sent");
            let same = |a: &str| {
                std::fs::read(dir.join("보낼 것").join(a)).ok() == std::fs::read(inbox.join(a)).ok()
                    && inbox.join(a).is_file()
            };
            t.check(
                "받은 파일이 원본과 같기",
                same("사진 모음/안쪽/하나.jpg") && same("사진 모음/둘.txt") && same("큰 영상.mov"),
                Value::Null,
            );
            let shown = t.shows("위치 보기");
            t.check("받은 목록 보기", shown, Value::Null);
            let pages = t.value("pager.list", json!({}));
            t.check("알림 남기기", pages.to_string().contains("파일 2개를 받았습니다"), pages);
            picture("받음");
        }
        say("done", "");
        hear("done");

        t.part = "가벼움";
        t.run("surface.hide", json!({}));
        pause(1500);
        let used = || {
            // SAFETY: filled by the call.
            let mut u: libc::rusage = unsafe { std::mem::zeroed() };
            unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
            (u.ru_utime.tv_sec + u.ru_stime.tv_sec) as f64 + f64::from(u.ru_utime.tv_usec + u.ru_stime.tv_usec) / 1e6
        };
        let rest = || {
            let before = used();
            pause(10_000);
            (used() - before) * 10.0
        };
        let on = rest();
        say("rested", "");
        hear("rested");
        t.run("modules.set", json!({ "id": "share", "enabled": false }));
        pause(1000);
        let off = rest();
        t.check("쉬는 동안 더 쓰는 CPU", on - off < 0.3, json!(format!("켬 {on:.2}%, 끔 {off:.2}%")));
        let failed = t.rows.iter().filter(|r| r["ok"] != true).count();
        let text = json!({ "passed": t.rows.len() - failed, "failed": failed, "smallTargets": t.js("T.small()"), "results": t.rows });
        let _ = std::fs::write(&out, format!("{text:#}\n"));
        app.exit(0);
    });
    true
}
#[cfg(not(target_os = "macos"))]
fn share_test(_: &tauri::AppHandle) -> bool {
    false
}

struct Today {
    app: tauri::AppHandle,
    n: u32,
    rows: Vec<Value>,
    /// The window that is operated.
    page: &'static str,
    part: &'static str,
}
impl Today {
    fn run(&mut self, name: &str, args: Value) -> Value {
        self.n += 1;
        let id = format!("today-{}-{}", std::process::id(), self.n);
        serde_json::to_value(crate::commands::run(&self.app, &id, "local-ui", name, args)).unwrap_or_default()
    }
    fn value(&mut self, name: &str, args: Value) -> Value {
        self.run(name, args)["value"].clone()
    }
    fn js(&self, code: &str) -> Value {
        use tauri::Manager;
        let Some(w) = self.app.get_webview_window(self.page) else { return Value::Null };
        let (tell, hear) = std::sync::mpsc::channel();
        let code = format!(
            "{HANDS}; (() => {{ try {{ return JSON.stringify({code}) ?? 'null'; }} catch (e) {{ return JSON.stringify('error: ' + e); }} }})()"
        );
        if w.eval_with_callback(code, move |s| drop(tell.send(s))).is_err() {
            return Value::Null;
        }
        let text = hear.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
        let inner: String = serde_json::from_str(&text).unwrap_or_default();
        serde_json::from_str(&inner).unwrap_or(Value::Null)
    }
    /// Looks until it is so, for at most five seconds.
    fn until(&mut self, mut f: impl FnMut(&mut Self) -> bool) -> bool {
        for _ in 0..80 {
            if f(self) {
                return true;
            }
            pause(60);
        }
        false
    }
    fn check(&mut self, what: &str, ok: bool, detail: Value) {
        if !ok {
            eprintln!("today: {} / {what}: {detail}", self.part);
        }
        self.rows.push(json!({ "part": self.part, "what": what, "ok": ok, "detail": detail }));
    }
    /// A press has to arrive; what comes of it is checked by itself.
    fn click(&mut self, name: &str) {
        self.act(&format!("T.click({})", json!(name)), name);
    }
    fn at(&mut self, selector: &str) {
        self.act(&format!("T.at({})", json!(selector)), selector);
    }
    fn type_in(&mut self, selector: &str, text: &str) {
        self.act(&format!("T.type({}, {})", json!(selector), json!(text)), selector);
    }
    fn enter(&mut self, selector: &str) {
        self.act(&format!("T.enter({})", json!(selector)), selector);
    }
    fn act(&mut self, code: &str, name: &str) {
        let mut last = Value::Null;
        // What it is on may just be coming.
        for _ in 0..40 {
            last = self.js(code);
            if last == "ok" {
                pause(70);
                return;
            }
            pause(60);
        }
        self.check(&format!("‘{name}’ 누르기"), false, last);
    }
    fn shows(&mut self, text: &str) -> bool {
        let code = format!("T.has({})", json!(text));
        self.until(|t| t.js(&code) == true)
    }
    fn shows_now(&self, text: &str) -> bool {
        self.js(&format!("T.has({})", json!(text))) == true
    }
    fn hides(&mut self, text: &str) -> bool {
        let code = format!("T.has({})", json!(text));
        self.until(|t| t.js(&code) == false)
    }
    fn see(&mut self, what: &str, text: &str) {
        let ok = self.shows(text);
        let detail = if ok { Value::Null } else { self.js("document.getElementById('app').innerText.slice(0, 900)") };
        self.check(what, ok, detail);
    }
    /// The dots of the running timer, as a screen reader says them.
    fn figure(&mut self, what: &str, starts: &str) {
        let ok = self.until(|t| t.js(&format!("T.count('.timer [role=img][aria-label^=\"{starts}\"]')")) == 1);
        let detail = self.js("document.querySelector('.timer [role=img]')?.getAttribute('aria-label')");
        self.check(what, ok, detail);
    }
    fn today(&self) -> String {
        let app = tauri::Manager::state::<Arc<crate::app::App>>(&self.app);
        crate::focus::day_text(&app, crate::focus::unix())
    }
    fn day(&self, after: i64) -> String {
        let app = tauri::Manager::state::<Arc<crate::app::App>>(&self.app);
        crate::focus::day_text(&app, crate::focus::unix() + after * 86_400)
    }
    fn items(&mut self, kind: &str) -> Vec<Value> {
        let today = self.today();
        let all = self.value("items.list", json!({ "kind": kind, "today": today, "query": null }));
        all.as_array().cloned().unwrap_or_default()
    }
    /// The stored items become what they should be.
    fn stored(&mut self, what: &str, kind: &str, f: impl Fn(&[Value]) -> bool) {
        let ok = self.until(|t| f(&t.items(kind)));
        let detail = if ok { Value::Null } else { json!(self.items(kind)) };
        self.check(what, ok, detail);
    }
    fn timer(&mut self) -> Value {
        self.value("timer.view", json!({}))
    }
    fn timed(&mut self, what: &str, f: impl Fn(&Value) -> bool) {
        let ok = self.until(|t| f(&t.timer()));
        let detail = self.timer();
        self.check(what, ok, detail);
    }
    fn view(&mut self) -> Value {
        let (today, tomorrow, until) = (self.today(), self.day(1), self.day(7));
        self.value("focus.today", json!({ "today": today, "tomorrow": tomorrow, "until": until }))
    }
    fn viewed(&mut self, what: &str, f: impl Fn(&Value) -> bool) {
        let ok = self.until(|t| f(&t.view()));
        let detail = if ok { Value::Null } else { self.view() };
        self.check(what, ok, detail);
    }
    /// Commands that were refused because their function is off.
    fn denied(&mut self) -> Vec<Value> {
        let all = self.value("activity.list", json!({ "limit": 500 }));
        let refused = |r: &&Value| r["outcome"] == "PermissionDenied";
        all.as_array().map_or_else(Vec::new, |l| l.iter().filter(refused).map(|r| r["command"].clone()).collect())
    }
    fn card(&mut self, id: &'static str, part: &'static str) {
        self.part = part;
        self.page = "slide";
        self.first_screen();
        self.js(&format!("window.dispatchEvent(new CustomEvent('ol:view', {{ detail: '{id}' }}))"));
        let open = self.until(|t| t.js("T.count('.open')") == 1);
        if !open {
            self.check("카드 열기", false, Value::Null);
        }
        pause(120);
    }
    fn first_screen(&mut self) {
        self.page = "slide";
        self.js("window.dispatchEvent(new CustomEvent('ol:view', { detail: '' }))");
        self.until(|t| t.js("T.count('#say')") == 1);
        pause(80);
    }
    /// The page of the settings window with everything that can be chosen for 오늘.
    fn settings(&mut self, part: &'static str) {
        self.part = part;
        self.run("surface.show", json!({ "page": "today" }));
        self.page = "main";
        let there = self.until(|t| t.js("T.there('사용 시간 기록')") == true);
        if !there {
            self.check("설정 열기", false, Value::Null);
        }
    }
    fn say(&mut self, line: &str, preview: &str) {
        self.type_in("#say", line);
        self.see(&format!("“{line}” 쓰는 동안 ‘{preview}’ 표시"), preview);
        self.enter("#say");
    }
    fn everything(&mut self) {
        self.run("modules.set", json!({ "id": "window", "enabled": true }));
        self.run("modules.set", json!({ "id": "system", "enabled": true }));
        self.run("slide.set", json!({ "pinned": true, "readSelection": false, "edge": "right" }));
        self.gate();
        self.line();
        self.glance();
        self.clock();
        self.alarms();
        self.weather();
        self.timers();
        self.schedule();
        self.checks();
        self.notes();
        self.sums();
        self.days();
        self.habits();
        self.usage();
        self.guard();
        self.notices();
        self.battery();
        self.games();
        self.mac();
        self.layout();
        self.closing();
        self.midnight();
        self.switching();
        self.tiles();
        self.ringing();
        self.for_the_restart();
    }

    fn gate(&mut self) {
        self.part = "꺼져 있을 때";
        let before = self.denied();
        self.run("slide.toggle", json!({ "page": "today" }));
        self.see("꺼진 채 열면 그 자리에 스위치", "켜기");
        pause(400);
        let after = self.denied();
        self.check("거절되는 명령을 부르지 않음", before == after, json!([before, after]));
        self.click("켜기");
        let on = self.until(|t| t.js("T.count('#say')") == 1);
        self.check("켜면 바로 첫 화면", on, Value::Null);
    }

    fn line(&mut self) {
        self.part = "한 줄 입력";
        self.say("내일 3시 회의", "내일 오후 3:00");
        let tomorrow = self.day(1);
        let is = move |l: &[Value]| {
            l.iter().any(|e| e["title"] == "회의" && e["day"] == tomorrow.as_str() && e["start"] == "15:00")
        };
        self.stored("일정으로 저장", "event", is);
        self.click("실행 취소");
        self.stored("되돌리면 없어짐", "event", <[Value]>::is_empty);
        self.say("내일 3시 회의", "내일 오후 3:00");
        self.say("우유 사기", "할 일");
        self.stored("할 일로 저장", "check", |l| {
            l.iter().any(|c| c["title"] == "우유 사기" && c["done"] == false)
        });
        self.say("금요일까지 보고서", "까지");
        self.stored("기한과 함께 저장", "check", |l| {
            l.iter().any(|c| c["title"] == "보고서" && c["due"].is_string())
        });
        self.say("10분", "타이머 10분");
        self.timed("10분 타이머가 감", |v| {
            v["phase"] == "running"
                && v["plan"]["seconds"] == 600.0
                && v["remaining"].as_f64().is_some_and(|r| r > 590.0)
        });
        self.say("25분 집중", "현재 타이머를 대신합니다");
        self.timed("25분으로 바뀜", |v| v["plan"]["seconds"] == 1500.0);
        self.click("실행 취소");
        self.timed("되돌리면 앞의 타이머가 이어짐", |v| {
            v["phase"] == "running" && v["remaining"].as_f64().is_some_and(|r| r < 600.0 && r > 500.0)
        });
        self.run("timer.reset", json!({}));
        self.say("매일 7시 30분 알람", "매일 오전 7:30");
        self.stored("알람으로 저장", "alarm", |l| {
            l.iter().any(|a| a["time"] == "07:30" && a["on"] == true && a["weekdays"][6] == true)
        });
        self.click("실행 취소");
        self.stored("되돌리면 없어짐", "alarm", <[Value]>::is_empty);
        self.type_in("#say", "12*3");
        self.see("“12*3” 쓰는 동안 답 표시", "= 36");
        self.enter("#say");
        let left = self.until(|t| t.js("T.text('#say')") == "36");
        self.check("엔터를 치면 답이 줄에 남음", left, Value::Null);
        self.say("엄마 생일 3월 4일", "매년");
        self.stored("D-day로 저장", "day", |l| {
            l.iter().any(|d| d["title"] == "엄마 생일" && d["repeat"] == "yearly")
        });
        self.say("매일 물 마시기", "습관");
        self.stored("습관으로 저장", "habit", |l| l.iter().any(|h| h["title"] == "물 마시기"));
        self.say("메모 회의실은 삼층", "메모");
        self.stored("메모로 저장", "note", |l| l.iter().any(|n| n["text"] == "회의실은 삼층"));
        self.type_in("#say", "알람");
        self.see("시각이 없으면 묻기", "몇 시에 울릴까요?");
        self.enter("#say");
        self.stored("그대로는 저장하지 않음", "check", |l| l.len() == 2);
        self.type_in("#say", "");
    }

    fn glance(&mut self) {
        self.part = "첫 화면";
        self.first_screen();
        self.see("다음 일정이 보임", "15:00");
        self.see("할 일이 보임", "우유 사기");
        self.act("T.click('우유 사기', '.checks input[type=checkbox], .checks label')", "우유 사기");
        self.stored("체크하면 끝낸 것으로 저장", "check", |l| {
            l.iter().any(|c| c["title"] == "우유 사기" && c["done"] == true)
        });
        self.act("T.click('취소', '.checks button')", "되돌리기");
        self.stored("되돌리면 다시 남은 일", "check", |l| {
            l.iter().any(|c| c["title"] == "우유 사기" && c["done"] == false)
        });
        self.run("timer.start", json!({ "plan": { "kind": "countdown", "seconds": 300 } }));
        self.figure("가는 타이머가 보임", "04:5");
        self.act("T.click('일시 정지', '.timer button')", "멈춤");
        self.timed("첫 화면에서 멈춤", |v| v["phase"] == "paused");
        self.act("T.click('계속', '.timer button')", "계속");
        self.timed("첫 화면에서 계속", |v| v["phase"] == "running");
        self.act("T.click('종료', '.timer button')", "끝내기");
        self.timed("첫 화면에서 끝내기", |v| v["phase"] == "idle");
        self.see("다음 일정이 보임", "회의");
        // Those with something to show are cards, the others signs below them.
        let all = self.until(|t| t.js("T.count('[id^=\"w-\"]')") == 13);
        self.check("카드와 도구가 모두 있음", all, Value::Null);
        self.at("#w-calc");
        let open = self.until(|t| t.js("T.count('.open')") == 1);
        self.check("누르면 열림", open, Value::Null);
        self.act("T.click('닫기', '.foot button')", "닫기");
    }

    fn clock(&mut self) {
        self.card("clock", "시계와 세계 시각");
        self.type_in(".open select", "Europe/London");
        self.see("도시를 고르면 시각이 보임", "런던");
        let kept = self.js("localStorage.getItem('zones')");
        self.check("고른 도시가 남음", kept.as_str().is_some_and(|z| z.contains("London")), kept);
        self.click("런던 삭제");
        let gone = self.hides("런던 ");
        let list = self.js("localStorage.getItem('zones')");
        self.check("지우면 빠짐", gone || list == "[]", list);
        self.type_in(".open select", "America/New_York");
    }

    fn alarms(&mut self) {
        self.card("alarm", "알람");
        self.click("알람 추가");
        self.act("T.key('[role=spinbutton][aria-label=시]', '0')", "시");
        self.act("T.key('[role=spinbutton][aria-label=시]', '6')", "시");
        self.act("T.key('[role=spinbutton][aria-label=분]', '4')", "분");
        self.act("T.key('[role=spinbutton][aria-label=분]', '5')", "분");
        self.act("T.click('월', '.weekdays button')", "월");
        self.type_in(".open input[aria-label='알람 이름']", "시험");
        self.click("저장");
        self.stored("시각·요일·이름 저장", "alarm", |l| {
            l.iter().any(|a| {
                a["time"] == "06:45" && a["label"] == "시험" && a["weekdays"][0] == true && a["weekdays"][1] == false
            })
        });
        self.see("목록에 보임", "06:45");
        self.act("T.at('.open [role=switch]')", "스위치");
        self.stored("스위치로 끄기", "alarm", |l| l.iter().any(|a| a["time"] == "06:45" && a["on"] == false));
        self.act("T.at('.open [role=switch]')", "스위치");
        self.stored("다시 켜기", "alarm", |l| l.iter().any(|a| a["time"] == "06:45" && a["on"] == true));
        let next = self.until(|t| t.value("alarm.state", json!({}))["next"]["at"].is_i64());
        self.check("다음에 울릴 때를 앎", next, Value::Null);
        self.click("06:45 알람 편집");
        self.act("T.key('[role=spinbutton][aria-label=시]', 'ArrowUp')", "시");
        self.click("저장");
        self.stored("고치기", "alarm", |l| l.len() == 1 && l[0]["time"] == "07:45");
        self.click("07:45 알람 삭제");
        self.stored("지우기", "alarm", <[Value]>::is_empty);
        self.click("삭제 취소");
        self.stored("되돌리기", "alarm", |l| l.len() == 1);
        let day = self.day(3);
        self.run(
            "items.put",
            json!({ "kind": "alarm", "id": "alarm-day", "body": { "time": "05:00", "label": "그날", "weekdays": [false, false, false, false, false, false, false], "on": true, "date": day } }),
        );
        self.act("T.click('05:00 알람', '.open [role=switch]')", "05:00 알람");
        self.act("T.click('05:00 알람', '.open [role=switch]')", "05:00 알람");
        self.stored("하루만 울리는 알람은 껐다 켜도 그날 그대로", "alarm", |l| {
            l.iter().any(|a| a["id"] == "alarm-day" && a["on"] == true && a["date"] == day.as_str())
        });
        self.run("items.delete", json!({ "id": "alarm-day" }));
    }

    fn weather(&mut self) {
        self.settings("날씨");
        self.click("서울");
        let place = |t: &mut Self| t.value("weather.get", json!({}))["weather"]["place"].clone();
        let ok = self.until(|t| place(t) == "서울");
        let detail = self.value("weather.get", json!({}));
        self.check("서울을 한 번 눌러 켬 (실제 서비스)", ok && detail["weather"]["temperature"].is_number(), detail);
        self.type_in("input[aria-label=도시]", "부산");
        self.enter("input[aria-label=도시]");
        let ok = self.until(|t| place(t) == "부산");
        let kept = {
            let app = tauri::Manager::state::<Arc<crate::app::App>>(&self.app);
            let text = app.store().setting("focus_weather").ok().flatten().unwrap_or_default();
            serde_json::from_str::<Value>(&text).unwrap_or_default()[0].clone()
        };
        let south = kept["latitude"].as_f64().is_some_and(|l| (l - 35.18).abs() < 0.1);
        self.check("부산은 시골 마을이 아니라 부산", ok && south, kept);
        self.type_in("input[aria-label=도시]", "파리");
        self.enter("input[aria-label=도시]");
        let ok = self.until(|t| place(t) == "파리");
        let detail = place(self);
        self.check("다른 나라 도시", ok, detail);
        self.type_in("input[aria-label=도시]", "없는도시이름");
        self.enter("input[aria-label=도시]");
        self.see("없는 도시는 말해 줌", "도시를 찾지 못했습니다");
        self.click("날씨 끄기");
        let off = self.until(|t| t.value("weather.get", json!({})).is_null());
        self.check("끄기", off, Value::Null);
        self.click("서울");
        self.until(|t| place(t) == "서울");
        self.first_screen();
        let sky = self.until(|t| t.js("T.count('.hero .sky b')") == 1);
        self.check("첫 화면에 날씨", sky, Value::Null);
        self.card("weather", "날씨");
        self.see("해 뜨는 시각이 보임", "일출");
        self.see("바람이 보임", "km/h");
    }

    fn timers(&mut self) {
        self.card("timer", "타이머");
        self.click("5분");
        self.timed("5분 시작", |v| v["phase"] == "running" && v["plan"]["seconds"] == 300.0);
        self.act("T.click('일시 정지', '.pane button')", "멈춤");
        self.timed("멈춤", |v| v["phase"] == "paused");
        self.act("T.click('계속', '.pane button')", "계속");
        self.timed("계속", |v| v["phase"] == "running");
        self.click("5분 더");
        self.timed("5분 더", |v| v["remaining"].as_f64().is_some_and(|r| r > 560.0 && r <= 600.0));
        self.click("종료");
        self.timed("끝내기", |v| v["phase"] == "idle");
        self.type_in(".open input[type=number]", "3");
        self.enter(".open input[type=number]");
        self.timed("분을 적어 시작", |v| v["plan"]["seconds"] == 180.0);
        self.click("종료");
        self.click("스톱워치");
        self.timed("스톱워치", |v| v["plan"]["kind"] == "stopwatch" && v["phase"] == "running");
        self.click("종료");
        self.click("10분 휴식");
        self.timed("쉬기", |v| v["plan"]["kind"] == "break" && v["resting"] == true);
        self.click("종료");
        self.click("25분 집중, 5분 휴식");
        self.timed("집중과 쉬기 번갈아", |v| v["plan"]["kind"] == "pomodoro");
        self.click("타이머 카드, 화면에 띄우기");
        let out = self.until(|t| t.value("pip.get", json!({}))["card"] == "timer");
        self.check("카드를 화면에 띄우기", out, Value::Null);
        self.click("타이머 카드, 화면에 띄우기");
        let back = self.until(|t| t.value("pip.get", json!({}))["card"].as_str().is_none_or(str::is_empty));
        self.check("거두기", back, Value::Null);
        self.click("종료");
        self.timed("끝내기", |v| v["phase"] == "idle");
    }

    fn schedule(&mut self) {
        self.card("schedule", "일정");
        self.type_in(".new input[type=text]", "모레 오후 2시 발표");
        let filled = self.until(|t| t.js("T.text('.new input[type=time]')") == "14:00");
        self.check("쓴 말에서 날짜와 시각이 채워짐", filled, Value::Null);
        self.enter(".new input[type=text]");
        let day = self.day(2);
        self.stored("저장", "event", |l| {
            l.iter().any(|e| e["title"] == "발표" && e["day"] == day.as_str() && e["start"] == "14:00")
        });
        self.see("모레 일정까지 보임", "모레");
        self.click("발표 편집");
        self.type_in(".new input[type=time]", "16:30");
        self.click("저장");
        self.stored("시각 고치기", "event", |l| l.iter().any(|e| e["title"] == "발표" && e["start"] == "16:30"));
        self.click("발표 삭제");
        self.stored("지우기", "event", |l| l.iter().all(|e| e["title"] != "발표"));
        self.click("삭제 취소");
        self.stored("되돌리기", "event", |l| l.iter().any(|e| e["title"] == "발표"));
        self.type_in(".new input[type=text]", "휴가");
        let day = self.day(4);
        self.type_in(".new input[type=date]", &day);
        self.enter(".new input[type=text]");
        self.stored("날짜를 골라 하루 종일 일정", "event", |l| {
            l.iter().any(|e| e["title"] == "휴가" && e["day"] == day.as_str() && e["start"].is_null())
        });
    }

    fn checks(&mut self) {
        self.card("checks", "할 일");
        self.type_in(".open input[aria-label='새 할 일']", "택배 보내기");
        self.enter(".open input[aria-label='새 할 일']");
        self.stored("추가", "check", |l| l.len() == 3 && l[0]["title"] == "택배 보내기");
        self.click("우유 사기 위로");
        pause(200);
        self.click("우유 사기 위로");
        self.stored("순서 바꾸기", "check", |l| l[0]["title"] == "우유 사기");
        self.click("택배 보내기 편집");
        self.type_in(".change input[type=text]", "소포 보내기");
        let day = self.day(1);
        self.type_in(".change input[type=date]", &day);
        self.click("저장");
        self.stored("이름과 기한 고치기", "check", |l| {
            l.iter().any(|c| c["title"] == "소포 보내기" && c["due"] == day.as_str())
        });
        self.see("기한이 보임", "내일까지");
        self.act("T.click('소포 보내기', '.open label')", "소포 보내기");
        self.stored("체크", "check", |l| l.iter().any(|c| c["title"] == "소포 보내기" && c["done"] == true));
        self.click("완료한 항목 삭제");
        self.stored("끝낸 것 지우기", "check", |l| l.len() == 2);
        self.click("삭제 취소");
        self.stored("되돌리기", "check", |l| l.len() == 3);
        self.click("소포 보내기 삭제");
        self.stored("지우기", "check", |l| l.len() == 2);
    }

    fn notes(&mut self) {
        self.card("notes", "메모");
        self.click("새 메모");
        self.type_in(".open textarea", "장보기\n두부와 파");
        self.stored("쓰면 저절로 저장", "note", |l| l.iter().any(|n| n["text"] == "장보기\n두부와 파"));
        self.type_in(".open textarea", "장보기\n두부와 파와 달걀");
        self.click("목록");
        self.stored("고친 것도 한 메모로", "note", |l| {
            l.len() == 2 && l.iter().any(|n| n["text"] == "장보기\n두부와 파와 달걀")
        });
        self.type_in(".open input[aria-label='메모 검색']", "ㅈㅂㄱ");
        let one = self.until(|t| t.js("T.count('.open .entry')") == 1);
        self.check("초성으로 찾기", one, Value::Null);
        self.type_in(".open input[aria-label='메모 검색']", "");
        self.act("T.click('장보기', '.open .entry')", "장보기");
        self.click("삭제");
        self.stored("지우기", "note", |l| l.len() == 1);
        self.click("삭제 취소");
        self.stored("되돌리기", "note", |l| l.len() == 2);
        let there = self.js("T.there('모두 내보내기')");
        self.check("내보내기 버튼 (누르지 않음)", there == true, Value::Null);
        // Closed at once after the last key.
        self.click("새 메모");
        self.type_in(".open textarea", "급히 닫은 메모");
        self.act("T.click('닫기', '.foot button')", "닫기");
        self.stored("쓰자마자 닫아도 남음", "note", |l| l.iter().any(|n| n["text"] == "급히 닫은 메모"));
    }

    fn sums(&mut self) {
        self.card("calc", "계산기");
        for (line, answer) in [("12*(3+4)", "84"), ("5000+10%", "5,500"), ("32평 m2", "105.7"), ("0.1+0.2", "0.3")] {
            self.type_in(".open input[aria-label='계산식 또는 단위 변환']", line);
            self.see(line, answer);
        }
        self.type_in(".open input[aria-label='계산식 또는 단위 변환']", "1/0");
        self.see("틀린 식은 말해 줌", "확인하세요");
        self.type_in(".open input[aria-label='계산식 또는 단위 변환']", "40+2");
        self.see("답", "42");
        self.click("메모리에 더하기");
        self.type_in(".open input[aria-label='계산식 또는 단위 변환']", "8");
        self.click("메모리 불러오기");
        self.see("메모리 더하고 꺼내기", "50");
        self.click("메모리 삭제");
        self.act("T.click('닫기', '.foot button')", "닫기");
        let shown = self
            .until(|t| t.js("document.getElementById('w-calc')?.getAttribute('aria-label')?.includes('50')") == true);
        self.check("카드에 마지막 답", shown, Value::Null);
    }

    fn days(&mut self) {
        self.card("days", "D-day");
        self.click("D-day 추가");
        self.type_in(".open input[aria-label='D-day 이름']", "여행");
        let day = self.day(10);
        self.type_in(".open input[aria-label=날짜]", &day);
        self.enter(".open input[aria-label='D-day 이름']");
        self.stored("추가", "day", |l| l.iter().any(|d| d["title"] == "여행" && d["left"] == 10));
        self.see("남은 날", "D-10");
        self.click("여행 편집");
        self.type_in(".open select[aria-label=반복]", "monthly");
        self.click("저장");
        self.stored("고치기", "day", |l| l.iter().any(|d| d["title"] == "여행" && d["repeat"] == "monthly"));
        self.click("여행 삭제");
        self.stored("지우기", "day", |l| l.len() == 1);
        self.click("삭제 취소");
        self.stored("되돌리기", "day", |l| l.len() == 2);
    }

    fn habits(&mut self) {
        self.card("habits", "습관");
        let today = self.today();
        self.act("T.click('물 마시기', '.open label')", "물 마시기");
        self.stored("오늘 한 것으로", "habit", |l| l[0]["doneToday"] == true && l[0]["streak"] == 1);
        self.click("습관 추가");
        self.type_in(".open input[aria-label='습관 이름']", "산책");
        self.act("T.click('일', '.weekdays button')", "일");
        self.click("저장");
        self.stored("요일을 골라 추가", "habit", |l| {
            l.iter().any(|h| h["title"] == "산책" && h["weekdays"][6] == false && h["weekdays"][0] == true)
        });
        self.click("물 마시기 편집");
        self.type_in(".open input[aria-label='습관 이름']", "물 두 잔");
        self.act("T.click('월', '.open [aria-label=\"이번 주에 완료한 날\"] button')", "월");
        self.click("저장");
        self.stored("이름과 지난 날 고치기", "habit", |l| {
            l.iter().any(|h| {
                h["title"] == "물 두 잔"
                    && h["done"].as_array().is_some_and(|d| d.iter().any(|x| x == today.as_str()) || d.len() == 1)
                    && h["week"][0] != false
            })
        });
        self.click("산책 삭제");
        self.stored("지우기", "habit", |l| l.len() == 1);
        self.click("삭제 취소");
        self.stored("되돌리기", "habit", |l| l.len() == 2);
    }

    fn usage(&mut self) {
        self.settings("사용 시간");
        self.click("사용 시간 기록");
        self.viewed("켜기", |v| v["usageOn"] == true);
        self.type_in("select[aria-label='보관 기간']", "90");
        self.viewed("보관 기간", |v| v["usageKeep"] == 90);
        self.card("usage", "사용 시간");
        self.see("기간 고르기가 나옴", "30일");
        self.act("T.click('7일', '.open [role=radio]')", "7일");
        self.see("7일 보기", "하루 평균");
        let report = self.value("usage.report", json!({ "days": 7 }));
        self.check("하루마다의 기록", report["days"].as_array().is_some_and(|d| d.len() == 7), Value::Null);
        self.settings("사용 시간");
        self.click("기록 삭제");
        self.click("정말 삭제할까요?");
        pause(200);
        self.click("사용 시간 기록");
        self.viewed("끄기", |v| v["usageOn"] == false && v["usage"].is_null());
        self.run("usage.clear", json!({}));
    }

    fn guard(&mut self) {
        const CHESS: &str = "com.apple.Chess";
        self.settings("열기 전 묻기");
        self.until(|t| {
            t.js("document.querySelectorAll('select[aria-label=\"확인할 앱 추가\"] option').length")
                .as_u64()
                .is_some_and(|n| n > 3)
        });
        self.type_in("select[aria-label='확인할 앱 추가']", CHESS);
        self.viewed("앱을 넣으면 바로 켜짐", |v| {
            v["guard"]["on"] == true && v["guard"]["apps"][0][0] == CHESS
        });
        self.type_in("select[aria-label='다시 확인하기까지의 시간']", "30");
        self.viewed("묻지 않는 시간", |v| v["guard"]["minutes"] == 30);
        // The question itself, for an app that is not opened.
        self.page = "slide";
        let asked = crate::focus::asks_first(&self.app, CHESS);
        self.see("열기 전에 물음", "지금 열까요?");
        self.type_in("input[aria-label='숫자 입력']", "0000");
        self.click("열지 않기");
        let left = self.until(|t| t.view()["held"].is_null());
        self.check("안 열기", asked && left, Value::Null);
        self.run("slide.toggle", json!({ "page": "today" }));
        self.settings("열기 전 묻기");
        self.act("T.click('제거', '.row .x')", "빼기");
        self.viewed("앱 빼기", |v| v["guard"]["apps"].as_array().is_some_and(Vec::is_empty));
        self.act("T.click('열기 전 확인', '[role=switch]')", "열기 전 묻기");
        self.viewed("끄기", |v| v["guard"]["on"] == false);
    }

    fn notices(&mut self) {
        self.part = "알림";
        self.run("pager.dismiss", json!({ "id": null }));
        self.run("timer.start", json!({ "plan": { "kind": "countdown", "seconds": 1 } }));
        let come = self.until(|t| t.value("pager.list", json!({}))[0]["source"] == "타이머");
        self.check("끝난 타이머가 알림으로", come, Value::Null);
        self.run("timer.reset", json!({}));
        self.card("pager", "알림");
        self.see("보임", "타이머가 끝났습니다");
        self.act("T.click('삭제', '.pane button')", "삭제");
        let gone = self.until(|t| t.value("pager.list", json!({})).as_array().is_some_and(Vec::is_empty));
        self.check("지우기", gone, Value::Null);
    }

    fn battery(&mut self) {
        self.card("battery", "배터리");
        if self.view()["battery"].is_null() {
            return;
        }
        self.see("전원 상태", "전원");
        let there = self.js("T.there('배터리 설정')");
        self.check("배터리 설정 버튼 (누르지 않음)", there == true, Value::Null);
    }

    fn games(&mut self) {
        self.part = "게임";
        self.run("modules.set", json!({ "id": "games", "enabled": false }));
        self.run("slide.toggle", json!({ "page": "games" }));
        self.see("꺼져 있으면 그 자리에 스위치", "켜기");
        self.click("켜기");
        self.see("쉬는 시간에만 열림", "게임은 쉬는 시간에");
        self.click("5분 쉬기");
        self.timed("쉬기를 시작", |v| v["resting"] == true);
        let open = self.until(|t| t.js("T.count('.shelf button:not(:disabled)')").as_u64().is_some_and(|n| n > 3));
        self.check("쉬는 동안 게임이 열림", open, Value::Null);
        self.run("timer.reset", json!({}));
        self.see("쉬는 시간이 끝나면 닫힘", "게임은 쉬는 시간에");
        self.run("slide.toggle", json!({ "page": "today" }));
        self.first_screen();
    }

    fn mac(&mut self) {
        use ol_core::agenda::{Access, Appointment, Reminder, What};
        let fake = crate::agenda::fake::shared();
        let now = crate::focus::unix();
        let theirs = |id: &str, title: &str, after: i64| Appointment {
            id: id.into(),
            title: title.into(),
            location: "3층".into(),
            start_unix: now + after,
            end_unix: now + after + 1800,
            all_day: false,
        };
        fake.state().appointments.push(theirs("a", "남의 일정", 86_400));
        fake.state()
            .reminders
            .push((Reminder { id: "r1".into(), title: "약 받기".into(), day: None, time: None }, false));
        self.card("schedule", "맥 캘린더 (가짜로)");
        let quiet = self.js("T.has('남의 일정')");
        self.check("연결 전에는 읽지 않음", quiet == false, Value::Null);
        fake.state().refuse = true;
        self.settings("맥 캘린더 (가짜로)");
        self.click("맥 캘린더 연결");
        self.see("거절하면 짧게 말하고 설정으로 가는 버튼", "접근이 허용되지 않았습니다");
        let there = self.js("T.there('맥 캘린더 허용하기')");
        self.check("허용 버튼 (누르지 않음)", there == true, Value::Null);
        // As if switched on in the settings of the system.
        fake.state().refuse = false;
        fake.state().answered.clear();
        fake.state().answered.push((What::Calendar, Access::Granted));
        fake.tell();
        self.page = "slide";
        self.see("설정에서 켜면 일정이 보임", "남의 일정");
        let own = self.js("T.there('남의 일정 삭제')");
        self.check("남의 일정에는 지우기가 없음", own == false, Value::Null);
        self.first_screen();
        self.say("내일 4시 치과", "맥 캘린더 내일 오후 4:00");
        let made = self.until(|_| crate::agenda::fake::shared().state().appointments.iter().any(|a| a.title == "치과"));
        let stayed = self.items("event").iter().all(|e| e["title"] != "치과");
        self.check("새 일정은 맥 캘린더로", made && stayed, json!([made, stayed]));
        self.click("실행 취소");
        let gone = self.until(|_| crate::agenda::fake::shared().state().appointments.iter().all(|a| a.title != "치과"));
        self.check("되돌리면 캘린더에서도 빠짐", gone, Value::Null);
        fake.state().appointments.push(theirs("b", "다른 앱에서 넣은 일정", 90_000));
        fake.tell();
        self.card("schedule", "맥 캘린더 (가짜로)");
        self.see("캘린더가 바뀌면 바로 보임", "다른 앱에서 넣은 일정");
        self.settings("맥 캘린더 (가짜로)");
        self.click("맥 캘린더 연결 해제");
        self.page = "slide";
        let off = self.hides("남의 일정");
        self.check("연결 해제", off, Value::Null);

        self.settings("미리 알림 (가짜로)");
        self.click("미리 알림 연결");
        self.card("checks", "미리 알림 (가짜로)");
        self.see("연결하면 보임", "약 받기");
        self.act("T.click('약 받기', '.open label')", "약 받기");
        let done =
            self.until(|_| crate::agenda::fake::shared().state().reminders.iter().any(|r| r.0.id == "r1" && r.1));
        self.check("체크하면 미리 알림에서도 끝남", done, Value::Null);
        self.click("실행 취소");
        let back =
            self.until(|_| crate::agenda::fake::shared().state().reminders.iter().any(|r| r.0.id == "r1" && !r.1));
        self.check("되돌리기", back, Value::Null);
        self.first_screen();
        self.see("첫 화면의 할 일에도", "약 받기");
        self.say("내일까지 세금 내기", "미리 알림 내일까지");
        let day = self.day(1);
        let added = self.until(|_| {
            let f = crate::agenda::fake::shared();
            let s = f.state();
            s.reminders.iter().any(|r| r.0.title == "세금 내기" && r.0.day.as_deref() == Some(day.as_str()))
        });
        self.check("새 할 일은 미리 알림으로", added, Value::Null);
        self.click("실행 취소");
        self.settings("미리 알림 (가짜로)");
        self.click("미리 알림 연결 해제");
        self.card("checks", "미리 알림 (가짜로)");
        let off = self.hides("약 받기");
        self.check("연결 해제", off, Value::Null);
    }

    fn layout(&mut self) {
        self.settings("카드");
        self.click("메모 숨기기");
        self.viewed("숨기기", |v| v["layout"].as_array().is_some_and(|l| l.len() == 12));
        self.click("습관 뒤로");
        self.viewed("순서 바꾸기", |v| v["layout"][3]["id"] == "days" && v["layout"][4]["id"] == "habits");
        self.click("+ 메모");
        self.viewed("다시 보이기", |v| v["layout"].as_array().is_some_and(|l| l.len() == 13));
        self.first_screen();
        let first = self.until(|t| t.js("[...document.querySelectorAll('.head')].at(-1)?.id") == "w-notes");
        self.check("첫 화면에도 바로", first, Value::Null);
    }

    fn closing(&mut self) {
        self.part = "닫았다 열기";
        self.run("slide.hide", json!({}));
        pause(500);
        self.run(
            "items.put",
            json!({ "kind": "check", "id": "check-later", "body": { "title": "닫힌 동안 생긴 일", "done": false } }),
        );
        self.run("slide.toggle", json!({ "page": "today" }));
        self.see("닫힌 동안 바뀐 것까지 보임", "닫힌 동안 생긴 일");
        let ready = self.until(|t| t.js("document.activeElement?.id") == "say");
        self.check("열면 바로 쓸 수 있음", ready, Value::Null);
        self.run("items.delete", json!({ "id": "check-later" }));
    }

    fn midnight(&mut self) {
        self.part = "자정";
        self.first_screen();
        let app = tauri::Manager::state::<Arc<crate::app::App>>(&self.app).inner().clone();
        let now = crate::focus::unix();
        let next = crate::focus::at_local(&app, &self.day(1), None).unwrap_or(now);
        self.card("habits", "자정");
        let before = self.js("document.querySelectorAll('.open label input:checked').length");
        // Two seconds before midnight, and then the page is left alone.
        self.js(&format!("T.clock({})", (next - now - 2) * 1000));
        let after = self.until(|t| t.js("document.querySelectorAll('.open label input:checked').length") == 0);
        self.check("날이 바뀌면 습관이 새로 시작", before == 1 && after, before);
        self.first_screen();
        self.see("내일 일정이 오늘 것이 됨", "시간");
        let named = self.js("T.text('.hero p')");
        let ok = named.as_str().is_some_and(|s| s.contains("뒤"));
        self.check("남은 시간으로 바뀜", ok, named);
        self.js("T.clock(0)");
        pause(200);
    }

    fn switching(&mut self) {
        self.part = "끄고 켜기";
        self.first_screen();
        let clean = self.denied();
        self.check("여기까지 거절된 명령 없음", clean.is_empty(), json!(clean));
        self.run("modules.set", json!({ "id": "focus", "enabled": false }));
        self.see("열어 둔 채 끄면 스위치가 나옴", "켜기");
        pause(400);
        let before = self.denied().len();
        pause(1500);
        let after = self.denied().len();
        self.check("그 뒤로 거절되는 명령 없음", before == after, json!([before, after]));
        self.click("켜기");
        self.see("켜면 있던 것이 모두 보임", "우유 사기");
    }

    fn tiles(&mut self) {
        let go = |t: &mut Self, page: &str| {
            let app = tauri::Manager::state::<Arc<crate::app::App>>(&t.app).inner().clone();
            app.bus.publish("slide.navigate", None, json!({ "page": page }));
            pause(350);
        };
        self.part = "Dock의 메모";
        go(self, "tile-memo");
        self.click("새 메모");
        self.type_in(".tile textarea", "Dock에서 쓴 메모");
        self.stored("쓰면 저장", "note", |l| l.iter().any(|n| n["text"] == "Dock에서 쓴 메모"));
        let count = self.items("note").len();
        self.type_in(".tile textarea", "Dock에서 고친 메모");
        self.stored("이어 쓰면 같은 메모", "note", |l| {
            l.len() == count && l.iter().any(|n| n["text"] == "Dock에서 고친 메모")
        });
        self.click("다음 메모");
        let other = self.until(|t| t.js("T.text('.tile textarea')").as_str().is_some_and(|s| !s.contains("Dock")));
        self.check("다음 메모로", other, Value::Null);
        self.run("modules.set", json!({ "id": "focus", "enabled": false }));
        self.see("꺼져 있으면 그 자리에 스위치", "켜기");
        self.click("켜기");
        let back = self.until(|t| t.js("T.count('.tile textarea')") == 1);
        self.check("켜면 다시 쓸 수 있음", back, Value::Null);

        self.part = "Dock의 계산기";
        go(self, "tile-calc");
        self.click("모두 삭제");
        for k in ["1", "2", "×", "3", "="] {
            self.act(&format!("(() => {{ const b = [...document.querySelectorAll('.keys button')].find((x) => x.textContent === '{k}'); b?.click(); return b ? 'ok' : 'missing'; }})()"), k);
        }
        let sum = self.until(|t| t.js("T.text('.tile output')") == "36");
        let shown = self.js("T.text('.tile output')");
        self.check("12×3", sum, shown);

        self.part = "Dock의 시계";
        go(self, "tile-clock");
        self.act("T.click('타이머', '.tile [role=radio]')", "타이머");
        self.click("15분");
        self.click("시작");
        self.timed("타이머 시작", |v| v["plan"]["seconds"] == 900.0 && v["phase"] == "running");
        self.at(".tile .line .btn");
        self.timed("끝내기", |v| v["phase"] == "idle");
        self.act("T.click('알람', '.tile [role=radio]')", "알람");
        self.see("알람 목록", "07:45");
        go(self, "today");
        self.first_screen();
    }

    fn ringing(&mut self) {
        self.part = "알람이 울릴 때";
        let app = tauri::Manager::state::<Arc<crate::app::App>>(&self.app).inner().clone();
        let now = crate::focus::unix();
        let at = now + 60 - now.rem_euclid(60);
        let local = (at + i64::from(app.platform.local_offset(at)) * 60).rem_euclid(86_400) / 60;
        let time = format!("{:02}:{:02}", local / 60, local % 60);
        self.type_in("#say", &format!("{time} 약 먹기 알람"));
        self.enter("#say");
        self.stored("한 줄로 다음 분에 맞춤", "alarm", |l| {
            l.iter().any(|a| a["time"] == time.as_str() && a["label"] == "약 먹기")
        });
        let mut late = None;
        for _ in 0..700 {
            if !self.value("alarm.state", json!({}))["ringing"].is_null() {
                late = Some(crate::focus::unix() - at);
                break;
            }
            pause(100);
        }
        self.check("제때 울림", late.is_some_and(|l| l <= 1), json!(late));
        self.see("열린 화면에 바로 나옴", "5분 뒤");
        self.click("5분 뒤");
        let state = |t: &mut Self| t.value("alarm.state", json!({}));
        let put = self.until(|t| {
            let s = state(t);
            s["ringing"].is_null()
                && s["next"]["at"].as_i64().is_some_and(|n| (285..=301).contains(&(n - crate::focus::unix())))
        });
        let detail = state(self);
        self.check("5분 뒤로 미룸", put, detail);
        self.stored("한 번 울린 알람은 꺼짐", "alarm", |l| {
            l.iter().any(|a| a["label"] == "약 먹기" && a["on"] == false)
        });
        for a in self.items("alarm") {
            if a["label"] == "약 먹기" {
                self.run("items.delete", json!({ "id": a["id"] }));
            }
        }
        let quiet = self.until(|t| t.value("alarm.state", json!({}))["next"]["label"] != "약 먹기");
        self.check("지우면 미룬 것도 없어짐", quiet, Value::Null);
    }

    fn for_the_restart(&mut self) {
        self.part = "다시 켜기 전";
        self.first_screen();
        self.say("20분", "타이머 20분");
        self.timed("20분 타이머", |v| v["plan"]["seconds"] == 1200.0 && v["phase"] == "running");
        pause(400);
    }

    fn after_a_restart(&mut self) {
        let before = self.denied().len();
        self.part = "앱을 다시 켠 뒤";
        let timer = self.timer();
        let left = timer["remaining"].as_f64().unwrap_or(0.0);
        self.check("가던 타이머가 이어짐", timer["phase"] == "running" && (900.0..1199.5).contains(&left), timer);
        self.run("slide.toggle", json!({ "page": "today" }));
        self.see("할 일", "우유 사기");
        self.see("일정", "회의");
        let ends = self.until(|t| t.js("T.count('.timer button[aria-label=종료]')") == 1);
        self.check("타이머", ends, Value::Null);
        self.stored("알람", "alarm", |l| l.iter().any(|a| a["time"] == "07:45" && a["on"] == true));
        self.stored("메모", "note", |l| l.len() >= 4);
        self.stored("D-day", "day", |l| l.len() == 2);
        self.stored("습관과 오늘 한 것", "habit", |l| l.len() == 2 && l.iter().any(|h| h["doneToday"] == true));
        self.viewed("카드 순서", |v| v["layout"][3]["id"] == "days" && v["layout"][12]["id"] == "notes");
        let place = self.value("weather.get", json!({}))["weather"]["place"].clone();
        self.check("날씨의 도시", place == "서울", place);
        self.card("clock", "앱을 다시 켠 뒤");
        self.see("세계 시각의 도시", "뉴욕");
        self.card("calc", "앱을 다시 켠 뒤");
        self.see("계산기에 쓰던 식", "50");
        self.run("timer.reset", json!({}));
        let after = self.denied().len();
        self.check("거절된 명령 없음", after <= before, json!([before, after]));
    }
}

/// Below the lock of the screen a page stops drawing. For pictures it has to go on.
#[cfg(target_os = "macos")]
fn draw_below_the_lock(app: &tauri::AppHandle) {
    use tauri::Manager;
    if std::env::var_os("OL_TEST_LOCKED").is_none() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || loop {
        for (_, w) in app.webview_windows() {
            // SAFETY: Tauri hands out its live WKWebView on the main thread.
            let _ = w.with_webview(|v| unsafe { ol_platform_macos::probe::keep_drawing(v.inner()) });
        }
        pause(60);
    });
}

pub fn start(app: &tauri::AppHandle, os: Arc<dyn PlatformAdapter>) -> bool {
    #[cfg(target_os = "macos")]
    draw_below_the_lock(app);
    #[cfg(target_os = "macos")]
    if desk_test(app) || rim_test(app) || full_test(app) || ghost_apps(app) || ghost_test(app, &os) {
        return true;
    }
    #[cfg(target_os = "macos")]
    if rest_test(app) {
        return true;
    }
    if show_view(app)
        || pointer_test(app)
        || gallery(app)
        || today_test(app)
        || find_test(app)
        || share_test(app)
        || dial_test(app)
        || snap_test(app)
        || convert_test(app)
        || swipe_log(app)
        || gesture_test(app)
        || notices_test(app)
        || meter_test(app)
        || flow_test(app)
        || clock_test(app)
        || shot_test(app)
        || over_look(app)
        || keys_test(app)
    {
        return true;
    }
    #[cfg(target_os = "macos")]
    let backspace: Vec<String> = std::env::args().skip_while(|a| a != "--backspace-test").skip(1).take(2).collect();
    #[cfg(target_os = "macos")]
    if let [out, folder] = backspace.as_slice() {
        let (app, os, out, folder) = (app.clone(), os.clone(), out.clone(), folder.clone());
        std::thread::spawn(move || {
            pause(300);
            let results = ol_platform_macos::probe::backspace_test(&*os, std::path::Path::new(&folder));
            let failed = results.iter().filter(|r| !r.ok).count();
            let rows: Vec<_> =
                results.iter().map(|r| json!({ "name": r.name, "ok": r.ok, "detail": r.detail })).collect();
            let text = json!({ "passed": rows.len() - failed, "failed": failed, "results": rows });
            let _ = std::fs::write(&out, format!("{text:#}\n"));
            app.exit(0);
        });
        return true;
    }
    // Reads the brightness, moves it a little and puts it back. `--brightness-test <result.json>`
    if let Some(out) = std::env::args().skip_while(|a| a != "--brightness-test").nth(1) {
        let (app, os) = (app.clone(), os.clone());
        std::thread::spawn(move || {
            pause(300);
            let mut log = Vec::new();
            // `--only <level>` just sets one level, to undo what a test left behind.
            let only: Option<f64> = std::env::args().skip_while(|a| a != "--only").nth(1).and_then(|n| n.parse().ok());
            if let Some(level) = only {
                let id = os.brightness().ok().and_then(|l| l.into_iter().find(|b| b.level.is_some()));
                log.push(json!(id.map(|b| format!("{:?}", os.set_brightness(&b.display_id, level)))));
                let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
                app.exit(0);
                return;
            }
            let before = os.brightness();
            log.push(json!({ "before": format!("{before:?}") }));
            if let Some((id, level)) =
                before.ok().and_then(|l| l.into_iter().find_map(|b| b.level.map(|v| (b.display_id, v))))
            {
                for want in [(level + 0.2).min(0.9), (level - 0.15).max(0.2), level] {
                    let t = Instant::now();
                    let got = os.set_brightness(&id, want);
                    log.push(json!({ "want": want, "got": format!("{got:?}"), "ms": t.elapsed().as_millis() }));
                    pause(300);
                }
            }
            let _ = std::fs::write(&out, format!("{:#}\n", json!(log)));
            app.exit(0);
        });
        return true;
    }
    // `--scene-window`: the desktop scene in an ordinary window, for looking at it.
    if std::env::args().any(|a| a == "--scene-window") {
        let url = tauri::WebviewUrl::App("index.html#ambient".into());
        if let Err(e) = tauri::WebviewWindowBuilder::new(app, "main", url).inner_size(1100.0, 688.0).build() {
            eprintln!("scene window: {e}");
        }
        return true;
    }
    // `--speech-test <result.json> <locale> <audio file>`; macOS asks the user for permission the first time.
    #[cfg(target_os = "macos")]
    let speech: Vec<String> = std::env::args().skip_while(|a| a != "--speech-test").skip(1).take(3).collect();
    #[cfg(target_os = "macos")]
    if let [out, locale, file] = speech.as_slice() {
        struct Quiet;
        impl ol_core::media::Progress for Quiet {
            fn report(&self, _: f64) {}
            fn cancelled(&self) -> bool {
                false
            }
        }
        let (app, out, locale, file) = (app.clone(), out.clone(), locale.clone(), file.clone());
        std::thread::spawn(move || {
            use ol_core::media::NativeMedia;
            let t = Instant::now();
            let r = ol_platform_macos::MacMedia.transcribe(std::path::Path::new(&file), &locale, &Quiet);
            let text = match r {
                Ok(cues) => json!({ "ok": true, "cues": cues, "ms": t.elapsed().as_millis() }),
                Err(e) => json!({ "ok": false, "error": e.to_string() }),
            };
            let _ = std::fs::write(&out, format!("{text:#}\n"));
            app.exit(0);
        });
        return true;
    }
    if system_test(app, &os)
        || desktop_test(app, &os)
        || put_back(app, &os)
        || over_test(app, &os)
        || over_input_test(app, &os)
        || bar_test(app)
        || progress_test(app)
        || remote_test(app)
        || phone_test(app)
        || focus_test(app)
        || context_test(app)
        || games_test(app)
        || recall_test(app)
        || files_test(app)
        || operator_test(app)
        || bureau_test(app)
        || scenes_test(app)
        || erase_test(app)
        || tour(app, &os)
    {
        return true;
    }
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--window-test").skip(1).collect();
    let [out, frames, apps @ ..] = args.as_slice() else { return false };
    let (out, app) = (out.clone(), app.clone());
    let mut run = Run { os: Arc::new(Fence { os, apps: apps.to_vec() }), frames: frames.clone(), results: Vec::new() };
    std::thread::spawn(move || {
        pause(500);
        if let Err(e) = run.all() {
            run.check("run".into(), false, json!(e.to_string()));
        }
        let failed = run.results.iter().filter(|r| r["ok"] == false).count();
        let text = json!({ "passed": run.results.len() - failed, "failed": failed, "results": run.results });
        if let Err(e) = std::fs::write(&out, format!("{text:#}\n")) {
            eprintln!("cannot write the result: {}", e.kind());
        }
        app.exit(0);
    });
    true
}

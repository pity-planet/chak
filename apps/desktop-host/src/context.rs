//! Projects on this computer: keeping them, opening everything that belongs to one, and exchanging them as files.

mod snapshot;
use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_WORKFLOW};
use ol_context::{
    absorb, check, compare, export, import, plan, suggest, take, Here, Merge, Project, Ref, RefKind, StepState,
};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_window::WindowService;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const KIND: &str = "project";
const REFUSED: &str = "context_refused";
/// How long an app may take to show its first window.
const PATIENCE: Duration = Duration::from_secs(12);

#[derive(Default)]
pub struct Context {
    review: Mutex<Option<snapshot::Review>>,
    /// Projects read from a file, waiting for the user's decision on each.
    offered: Mutex<Vec<Project>>,
    /// Windows moved by the last restore, for taking that back.
    moved: Mutex<Vec<String>>,
    now: Mutex<Now>,
}

/// What is being worked on at the moment. Lives only as long as the app runs.
#[derive(Default)]
struct Now {
    project: Option<String>,
    /// Apps that were in front, and when; kept only while projects are followed.
    recent: Vec<(String, i64)>,
    /// The app moved windows by itself for this project, and the user has not objected yet.
    by_itself: Option<String>,
    /// Projects the user took a change back for. Not tried again in this run.
    left_alone: BTreeSet<String>,
}

/// Off unless the user turned it on.
const FOLLOW: &str = "context_follow";
/// The last times a project was opened: when, which and how it went. No paths.
const HISTORY: &str = "context_history";

fn follows(app: &App) -> bool {
    app.is_enabled(ModuleId::Context)
        && !app.is_paused()
        && app.store().setting(FOLLOW).ok().flatten().as_deref() == Some("on")
}

fn now_of(app: &AppHandle) -> Option<tauri::State<'_, Context>> {
    app.try_state::<Context>()
}

/// Another app came to the front. When that makes clear which project is meant, its open windows go to their places.
/// Nothing is started or closed, and one press takes it back.
pub fn front_changed(app: &AppHandle, pid: i32) {
    let state = app.state::<Arc<App>>().inner().clone();
    if !follows(&state) {
        return;
    }
    let (Some(id), Some(cx)) = (state.platform.app_of(&[pid]), now_of(app)) else { return };
    let at = crate::focus::unix();
    let Ok(projects) = all(&state) else { return };
    let found = {
        let mut n = cx.now.lock().unwrap_or_else(PoisonError::into_inner);
        n.recent.retain(|(a, t)| *a != id && at - t <= ol_context::FRESH);
        n.recent.push((id, at));
        let p = ol_context::sense(&n.recent, &projects, state.platform.os_name(), at);
        let Some(p) = p.filter(|p| n.project.as_ref() != Some(&p.id) && !n.left_alone.contains(&p.id)) else {
            return;
        };
        n.project = Some(p.id.clone());
        p.clone()
    };
    let list = found.windows.get(state.platform.os_name()).cloned().unwrap_or_default();
    if list.is_empty() {
        return;
    }
    let Ok((_, ids)) = app.state::<WindowService>().restore_windows(list) else { return };
    if ids.is_empty() {
        return;
    }
    let count = ids.len();
    *cx.moved.lock().unwrap_or_else(PoisonError::into_inner) = ids;
    cx.now.lock().unwrap_or_else(PoisonError::into_inner).by_itself = Some(found.id.clone());
    state.bus.publish("context.switched", None, json!({ "id": found.id, "name": found.name, "moved": count }));
}

/// Saves window places of the current project when it asks for that. Called every ten minutes.
pub fn save_places(app: &AppHandle) {
    let state = app.state::<Arc<App>>().inner().clone();
    if !state.is_enabled(ModuleId::Context) || state.is_paused() || state.platform.is_locked() {
        return;
    }
    let current = now_of(app).and_then(|c| c.now.lock().unwrap_or_else(PoisonError::into_inner).project.clone());
    let Some(mut p) = current.and_then(|id| one(&state, &id).ok()).filter(|p| p.auto_save) else { return };
    let Ok(windows) = app.state::<WindowService>().capture() else { return };
    let own: BTreeSet<String> =
        p.refs.iter().filter_map(|r| r.target(state.platform.os_name()).map(str::to_owned)).collect();
    let windows: Vec<_> = windows.into_iter().filter(|w| own.contains(&w.app_id)).collect();
    if !windows.is_empty() {
        p.windows.insert(state.platform.os_name().to_owned(), windows);
        p.snapshot_at = Some(ol_core::now_rfc3339());
        let _ = keep(&state, &p);
    }
}

fn remember(app: &App, p: &Project, report: &Value) {
    let count = |k: &str| report["refs"].as_array().map_or(0, |l| l.iter().filter(|r| r["outcome"] == k).count());
    let mut list: Vec<Value> =
        app.store().setting(HISTORY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    list.insert(
        0,
        json!({ "at": ol_core::now_rfc3339(), "id": p.id, "name": p.name,
            "opened": count("opened") + count("already_open"), "missing": count("missing") + count("needs_mapping"),
            "failed": count("failed"), "windows": report["windows"].as_array().map_or(0, Vec::len) }),
    );
    list.truncate(30);
    let _ = app.store().set_setting(HISTORY, &json!(list).to_string());
}

fn all(app: &App) -> AppResult<Vec<Project>> {
    let rows = app.store().items(KIND, false)?;
    Ok(rows.iter().filter_map(|r| serde_json::from_str(&r.body).ok()).collect())
}
fn one(app: &App, id: &str) -> AppResult<Project> {
    all(app)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "프로젝트를 찾을 수 없습니다."))
}
fn keep(app: &App, p: &Project) -> AppResult<()> {
    check(p)?;
    let body = serde_json::to_string(p).map_err(|_| AppError::internal("프로젝트를 저장하지 못했습니다."))?;
    app.store().put_item(&p.id, KIND, &body)?;
    app.bus.publish("projects.changed", None, Value::Null);
    Ok(())
}

fn installed(app: &App) -> AppResult<BTreeMap<String, bool>> {
    Ok(app.platform.list_apps()?.into_iter().map(|a| (a.id, a.running)).collect())
}

fn steps(app: &App, p: &Project) -> AppResult<Vec<ol_context::Step>> {
    let apps = installed(app)?;
    let here = Here { os: app.platform.os_name(), apps: &apps, exists: &|x| Path::new(x).exists() };
    Ok(plan(p, &here))
}

/// Opens what was chosen, waits for windows to appear, then puts them back in place. Quits and closes nothing.
fn restore(app: &AppHandle, p: &Project, chosen: &BTreeSet<usize>, windows: bool) -> AppResult<Value> {
    let state = app.state::<Arc<App>>();
    let os = state.platform.clone();
    let mut report = Vec::new();
    let tabs = snapshot::restore_tabs(os.as_ref(), &p.refs, chosen);
    for s in steps(&state, p)? {
        let target = p.refs[s.index].target(os.os_name()).map(str::to_owned);
        let outcome = match (s.state, target) {
            _ if !chosen.contains(&s.index) => "skipped",
            (StepState::Open, _) => "already_open",
            (StepState::Missing, _) => "missing",
            (StepState::NeedsMapping, _) | (_, None) => "needs_mapping",
            (StepState::Ready, Some(t)) if p.refs[s.index].snapshot_app.is_some() => {
                if s.kind == RefKind::File {
                    snapshot::reopen(os.as_ref(), p.refs[s.index].snapshot_app.as_deref().unwrap_or_default(), &t)
                } else {
                    tabs.get(&s.index).copied().unwrap_or("failed")
                }
            }
            (StepState::Ready, Some(t)) => {
                let done = match s.kind {
                    RefKind::App => os.open_behind(&t),
                    RefKind::Link => os.open_url(&t),
                    RefKind::File | RefKind::Folder => os.open_path(Path::new(&t)),
                };
                if done.is_ok() {
                    "opened"
                } else {
                    "failed"
                }
            }
        };
        report.push(json!({ "label": s.label, "kind": s.kind, "outcome": outcome }));
    }
    let mut placed = Vec::new();
    if let Some(list) = p.windows.get(os.os_name()).filter(|_| windows) {
        let chosen_apps: BTreeSet<&str> = p
            .refs
            .iter()
            .enumerate()
            .filter(|(i, r)| r.kind == RefKind::App && chosen.contains(i))
            .filter_map(|(_, r)| r.target(os.os_name()))
            .collect();
        let list: Vec<_> = list.iter().filter(|w| chosen_apps.contains(w.app_id.as_str())).cloned().collect();
        let apps: BTreeSet<&str> = list.iter().map(|w| w.app_id.as_str()).collect();
        let until = Instant::now() + PATIENCE;
        let shown = |id: &str| os.list_windows().is_ok_and(|l| l.iter().any(|w| w.app_id == id));
        while Instant::now() < until && !apps.iter().all(|a| shown(a)) {
            std::thread::sleep(Duration::from_millis(150));
        }
        let (reports, ids) = app.state::<WindowService>().restore_windows(list)?;
        *app.state::<Context>().moved.lock().unwrap_or_else(PoisonError::into_inner) = ids;
        placed = reports;
    }
    Ok(json!({ "refs": report, "windows": placed }))
}

fn view(app: &App, p: &Project) -> Value {
    let mut v = json!(p);
    v["windowCount"] = json!(p.windows.get(app.platform.os_name()).map_or(0, Vec::len));
    if let Some(o) = v.as_object_mut() {
        o.remove("windows");
    }
    v
}

pub fn register(r: &mut Router, handle: &AppHandle, app: &Arc<App>) {
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Context), ..spec };
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ById {
        id: String,
    }

    let a = app.clone();
    r.register(on(read("projects.list")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!({ "snapshotReason":a.platform.snapshot_support().err().map(|e|e.message),"os": a.platform.os_name(), "projects": all(&a)?.iter().map(|p| view(&a, p)).collect::<Vec<_>>() }))
    });
    let a = app.clone();
    r.register(on(write("projects.save")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Args {
            id: Option<String>,
            name: String,
            color: String,
            note: String,
            archived: bool,
            refs: Vec<Ref>,
            #[serde(default)]
            tags: Vec<String>,
            #[serde(default)]
            preferred: bool,
            #[serde(default)]
            auto_save: bool,
        }
        let x: Args = parse_args(args)?;
        let old = x.id.as_deref().map(|id| one(&a, id)).transpose()?;
        let id = old.as_ref().map_or_else(|| format!("project-{}", ctx.request_id), |p| p.id.clone());
        let include_tabs = old.as_ref().is_some_and(|p| p.include_tabs);
        let (windows, snapshot_at, rev, shared_rev) =
            old.map_or_else(|| (BTreeMap::new(), None, 0, 0), |p| (p.windows, p.snapshot_at, p.rev, p.shared_rev));
        let p = Project {
            id,
            name: x.name.trim().to_owned(),
            color: x.color,
            note: x.note,
            archived: x.archived,
            tags: x.tags.iter().map(|t| t.trim().to_owned()).collect(),
            preferred: x.preferred,
            auto_save: x.auto_save,
            include_tabs,
            refs: x.refs,
            windows,
            snapshot_at,
            rev: rev + 1,
            shared_rev,
        };
        keep(&a, &p)?;
        if p.preferred {
            for mut other in all(&a)?.into_iter().filter(|o| o.preferred && o.id != p.id) {
                other.preferred = false;
                other.rev += 1;
                keep(&a, &other)?;
            }
        }
        Ok(view(&a, &p))
    });
    let a = app.clone();
    r.register(on(write("projects.delete")), move |_, args| {
        a.store().set_item_deleted(&parse_args::<ById>(args)?.id, true)?;
        a.bus.publish("projects.changed", None, Value::Null);
        Ok(Value::Null)
    });
    let a = app.clone();
    r.register(on(write("projects.undelete")), move |_, args| {
        a.store().set_item_deleted(&parse_args::<ById>(args)?.id, false)?;
        a.bus.publish("projects.changed", None, Value::Null);
        Ok(Value::Null)
    });
    // The system's own dialog, so the user points at each file and nothing is searched.
    let a = app.clone();
    r.register(on(read("projects.pick")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            folder: bool,
        }
        let folder = parse_args::<Args>(args)?.folder;
        let d = rfd::FileDialog::new();
        let picked = if folder {
            d.set_title("폴더 선택").pick_folders()
        } else {
            d.set_title("파일 선택").pick_files()
        };
        let kind = if folder { RefKind::Folder } else { RefKind::File };
        let refs: Vec<Ref> = picked
            .unwrap_or_default()
            .iter()
            .filter_map(|p| {
                let targets = BTreeMap::from([(a.platform.os_name().to_owned(), p.to_str()?.to_owned())]);
                Some(Ref { snapshot_app: None, kind, label: p.file_name()?.to_string_lossy().into_owned(), targets })
            })
            .collect();
        Ok(json!(refs))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(on(write("projects.snapshot")), move |ctx, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
            apps: Option<BTreeSet<String>>,
            #[serde(default)]
            tabs: bool,
        }
        let Args { id, apps, tabs } = parse_args(args)?;
        let mut p = one(&a, &id)?;
        let os = a.platform.as_ref();
        if tabs {
            os.snapshot_support()?;
        }
        let selected = |app: &str| apps.as_ref().is_none_or(|set| set.contains(app));
        let mut docs = vec![];
        let mut windows = h.state::<WindowService>().capture_with(|w| {
            if selected(&w.app_id) && os.snapshot_support().is_ok() {
                if let Some(doc) = snapshot::document(os, &w.app_id, &w.id) {
                    if !docs.contains(&doc) {
                        docs.push(doc);
                    }
                }
            }
        })?;
        windows.retain(|w| selected(&w.app_id));
        if windows.is_empty() {
            return Err(AppError::invalid("선택한 앱의 창이 열려 있지 않습니다."));
        }
        let browsers = windows.iter().map(|w| w.app_id.clone()).collect();
        if os.snapshot_support().is_ok() {
            p.refs.retain(|r| r.snapshot_app.is_none());
            p.include_tabs = tabs;
            p.refs.extend(docs);
        }
        absorb(&mut p, os.os_name(), windows, ol_core::now_rfc3339());
        p.rev += 1;
        check(&p)?;
        if tabs {
            let (tabs, warnings) = snapshot::preview(os, browsers);
            let reply = json!({"token":ctx.request_id,"tabs":tabs,"warnings":warnings});
            *h.state::<Context>().review.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(snapshot::Review { token: ctx.request_id.to_string(), project: p, tabs });
            return Ok(reply);
        }
        keep(&a, &p)?;
        Ok(view(&a, &p))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(on(write("projects.approve")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            token: String,
            chosen: Option<BTreeSet<usize>>,
        }
        let x: Args = parse_args(args)?;
        let stale = || AppError::invalid("창이 바뀌었습니다. 다시 선택하세요.");
        let review = h
            .state::<Context>()
            .review
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take_if(|r| r.token == x.token)
            .ok_or_else(stale)?;
        let Some(chosen) = x.chosen else { return Ok(Value::Null) };
        if one(&a, &review.project.id)?.rev + 1 != review.project.rev {
            return Err(stale());
        }
        let p = snapshot::approve(review, chosen)?;
        keep(&a, &p)?;
        Ok(view(&a, &p))
    });
    let a = app.clone();
    r.register(CommandSpec { sources: UI_AND_WORKFLOW, ..on(read("projects.plan")) }, move |_, args| {
        let p = one(&a, &parse_args::<ById>(args)?.id)?;
        Ok(json!({ "steps": steps(&a, &p)?, "windows": p.windows.get(a.platform.os_name()).map_or(0, Vec::len) }))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(
        CommandSpec { allowed_when_paused: false, sources: UI_AND_WORKFLOW, ..on(write("projects.restore")) },
        move |_, args| {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                id: String,
                /// Positions of the references the user left ticked.
                chosen: BTreeSet<usize>,
                windows: bool,
            }
            let x: Args = parse_args(args)?;
            let p = one(&a, &x.id)?;
            let report = restore(&h, &p, &x.chosen, x.windows)?;
            remember(&a, &p, &report);
            let cx = h.state::<Context>();
            let mut n = cx.now.lock().unwrap_or_else(PoisonError::into_inner);
            n.project = Some(p.id);
            n.by_itself = None;
            Ok(report)
        },
    );
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_WORKFLOW, ..on(write("projects.undo_places")) }, move |_, args| {
        parse_args::<NoArgs>(args)?;
        let ids = std::mem::take(&mut *h.state::<Context>().moved.lock().unwrap_or_else(PoisonError::into_inner));
        let service = h.state::<WindowService>();
        {
            // Taken back after the app moved them by itself: it was wrong about this one.
            let cx = h.state::<Context>();
            let mut n = cx.now.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(id) = n.by_itself.take() {
                n.left_alone.insert(id);
                n.project = None;
            }
        }
        let back = ids.iter().filter(|id| service.restore(Some(id.as_str())).is_ok()).count();
        Ok(json!({ "restored": back, "of": ids.len() }))
    });

    let (h, a) = (handle.clone(), app.clone());
    r.register(on(write("projects.follow")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            on: Option<bool>,
        }
        if let Some(on) = parse_args::<Args>(args)?.on {
            if on {
                a.store().set_setting(FOLLOW, "on")?;
            } else {
                a.store().set_setting(FOLLOW, "off")?;
            }
            let cx = h.state::<Context>();
            *cx.now.lock().unwrap_or_else(PoisonError::into_inner) = Now::default();
        }
        let cx = h.state::<Context>();
        let n = cx.now.lock().unwrap_or_else(PoisonError::into_inner);
        let history: Value =
            a.store().setting(HISTORY)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!([]));
        Ok(json!({ "on": a.store().setting(FOLLOW)?.as_deref() == Some("on"), "current": n.project, "byItself": n.by_itself, "history": history }))
    });
    let a = app.clone();
    r.register(on(write("projects.export")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            ids: Vec<String>,
        }
        let ids = parse_args::<Args>(args)?.ids;
        let mut list: Vec<Project> = all(&a)?.into_iter().filter(|p| ids.is_empty() || ids.contains(&p.id)).collect();
        for p in &mut list {
            p.shared_rev = p.rev;
        }
        let picked =
            rfd::FileDialog::new().set_title("프로젝트 내보내기").set_file_name("프로젝트.olproject").save_file();
        let Some(path) = picked else { return Ok(json!({ "saved": false })) };
        ol_file::output::Place::chosen(&path).write(export(&list)?.as_bytes())?;
        // From here on both copies are known to have been the same.
        list.iter().try_for_each(|p| keep(&a, p))?;
        Ok(json!({ "saved": true, "count": list.len() }))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(on(write("projects.open_file")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let picked = rfd::FileDialog::new()
            .set_title("프로젝트 파일 선택")
            .add_filter("프로젝트", &["olproject", "json"])
            .pick_file();
        let Some(path) = picked else { return Ok(json!([])) };
        let text = std::fs::read_to_string(path).map_err(|_| AppError::internal("파일을 읽지 못했습니다."))?;
        offer(&h, &a, &text)
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(on(write("projects.accept")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            ids: Vec<String>,
        }
        let ids = parse_args::<Args>(args)?.ids;
        let offered = std::mem::take(&mut *h.state::<Context>().offered.lock().unwrap_or_else(PoisonError::into_inner));
        let mine = all(&a)?;
        let mut count = 0;
        for t in offered.into_iter().filter(|t| ids.contains(&t.id)) {
            let old = mine.iter().find(|p| p.id == t.id);
            keep(&a, &take(old, t, a.platform.os_name()))?;
            count += 1;
        }
        Ok(json!({ "count": count }))
    });

    let (h, a) = (handle.clone(), app.clone());
    r.register(on(read("projects.suggest")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let refused: BTreeSet<String> =
            a.store().setting(REFUSED)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let history = crate::focus::history(&h, 14);
        let names: BTreeMap<String, String> = a.platform.list_apps()?.into_iter().map(|x| (x.id, x.name)).collect();
        let found = suggest(&history, &all(&a)?, a.platform.os_name(), &refused);
        Ok(json!(found
            .iter()
            .map(|s| json!({ "id": s.id, "days": s.days,
                "apps": s.apps.iter().map(|x| json!([x, names.get(x).unwrap_or(x)])).collect::<Vec<_>>() }))
            .collect::<Vec<_>>()))
    });
    let a = app.clone();
    r.register(on(write("projects.refuse")), move |_, args| {
        let id = parse_args::<ById>(args)?.id;
        let mut refused: BTreeSet<String> =
            a.store().setting(REFUSED)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        refused.insert(id);
        a.store().set_setting(REFUSED, &json!(refused).to_string())?;
        Ok(Value::Null)
    });
}

/// What each project in a file would mean here. Nothing is taken over before the user says so.
pub fn offer(handle: &AppHandle, app: &App, text: &str) -> AppResult<Value> {
    let theirs = import(text)?;
    let mine = all(app)?;
    let out: Vec<Value> = theirs
        .iter()
        .map(|t| {
            let m: Merge = compare(mine.iter().find(|p| p.id == t.id), t);
            json!({ "id": t.id, "name": t.name, "merge": m })
        })
        .collect();
    *handle.state::<Context>().offered.lock().unwrap_or_else(PoisonError::into_inner) = theirs;
    Ok(json!(out))
}

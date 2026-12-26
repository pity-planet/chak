//! Projects: what belongs to a piece of work, and how to have it all open again. Only references are kept; no file is
//! ever moved, copied or closed.

use ol_core::{AppError, AppResult};
use ol_window::LayoutWindow;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: &str = "operating-layer-projects";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    App,
    File,
    Folder,
    Link,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ref {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_app: Option<String>,
    pub kind: RefKind,
    pub label: String,
    /// App identifier, path or address, per operating system. A link has a single one under "any".
    pub targets: BTreeMap<String, String>,
}

impl Ref {
    pub fn target(&self, os: &str) -> Option<&str> {
        self.targets.get(if self.kind == RefKind::Link { "any" } else { os }).map(String::as_str)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Project {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The one to open first thing; at most one project carries this.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preferred: bool,
    /// While this project is the current one, the places of its windows are saved now and then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_save: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_tabs: bool,
    #[serde(default)]
    pub refs: Vec<Ref>,
    /// Where the windows were, per operating system.
    #[serde(default)]
    pub windows: BTreeMap<String, Vec<LayoutWindow>>,
    #[serde(default)]
    pub snapshot_at: Option<String>,
    /// Counts changes, so two copies can be told apart.
    #[serde(default)]
    pub rev: u64,
    /// `rev` both copies had when they were last exchanged.
    #[serde(default)]
    pub shared_rev: u64,
}

pub fn check(p: &Project) -> AppResult<()> {
    let len = |s: &str, most: usize| s.chars().count() <= most;
    if p.name.trim().is_empty() || !len(&p.name, 80) || !len(&p.note, 5000) || p.refs.len() > 100 {
        return Err(AppError::invalid("이름은 80자, 메모는 5,000자, 항목은 100개까지 저장할 수 있습니다."));
    }
    let color = p.color.is_empty()
        || p.color.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    if !color {
        return Err(AppError::invalid("색은 #rrggbb 형식이어야 합니다."));
    }
    let mut seen = BTreeSet::new();
    if p.tags.len() > 12 || p.tags.iter().any(|t| t.trim().is_empty() || !len(t, 24) || !seen.insert(t)) {
        return Err(AppError::invalid("태그는 12개까지, 각각 24자 이내로 입력하세요."));
    }
    for r in &p.refs {
        if r.snapshot_app
            .as_ref()
            .is_some_and(|a| a.is_empty() || a.len() > 255 || !matches!(r.kind, RefKind::File | RefKind::Link))
        {
            return Err(AppError::invalid("창을 저장할 앱을 확인하세요."));
        }
        if r.targets.is_empty() || !len(&r.label, 200) || r.targets.values().any(|t| t.is_empty() || t.len() > 4000) {
            return Err(AppError::invalid("항목의 이름이나 주소가 올바르지 않습니다."));
        }
        let web = |t: &str| t.starts_with("https://") || t.starts_with("http://");
        if r.kind == RefKind::Link && !r.target("").is_some_and(web) {
            return Err(AppError::invalid("http:// 또는 https://로 시작하는 주소를 입력하세요."));
        }
    }
    Ok(())
}

// ---- opening everything again ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Ready,
    /// An app that is open already; nothing to do for it.
    Open,
    /// Not on this computer any more.
    Missing,
    /// Known only for the other operating system.
    NeedsMapping,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// Position in `refs`.
    pub index: usize,
    pub kind: RefKind,
    pub label: String,
    pub state: StepState,
}

pub struct Here<'a> {
    pub os: &'a str,
    /// Identifier and whether it runs.
    pub apps: &'a BTreeMap<String, bool>,
    pub exists: &'a dyn Fn(&str) -> bool,
}

/// What restoring would do, to be shown before anything happens.
pub fn plan(p: &Project, here: &Here) -> Vec<Step> {
    let state = |r: &Ref| match (r.kind, r.target(here.os)) {
        (_, None) => StepState::NeedsMapping,
        (RefKind::Link, _) => StepState::Ready,
        (RefKind::App, Some(id)) => match here.apps.get(id) {
            Some(true) => StepState::Open,
            Some(false) => StepState::Ready,
            None => StepState::Missing,
        },
        (RefKind::File | RefKind::Folder, Some(path)) if (here.exists)(path) => StepState::Ready,
        (RefKind::File | RefKind::Folder, Some(_)) => StepState::Missing,
    };
    p.refs
        .iter()
        .enumerate()
        .map(|(index, r)| Step { index, kind: r.kind, label: r.label.clone(), state: state(r) })
        .collect()
}

/// Adds the apps of a snapshot that the project does not have yet.
pub fn absorb(p: &mut Project, os: &str, windows: Vec<LayoutWindow>, now: String) {
    for w in &windows {
        let known = p.refs.iter().any(|r| r.kind == RefKind::App && r.target(os) == Some(&w.app_id));
        if !known {
            let targets = BTreeMap::from([(os.to_owned(), w.app_id.clone())]);
            p.refs.push(Ref { snapshot_app: None, kind: RefKind::App, label: w.app_name.clone(), targets });
        }
    }
    p.windows.insert(os.to_owned(), windows);
    p.snapshot_at = Some(now);
}

// ---- moving between computers ---------------------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    version: u32,
    projects: Vec<Project>,
}

pub fn export(projects: &[Project]) -> AppResult<String> {
    let file = File { format: FORMAT.into(), version: VERSION, projects: projects.to_vec() };
    serde_json::to_string_pretty(&file).map_err(|_| AppError::internal("프로젝트를 내보내지 못했습니다."))
}

pub fn import(text: &str) -> AppResult<Vec<Project>> {
    let bad = |_| AppError::invalid("Operating Layer에서 내보낸 프로젝트 파일이 아닙니다.");
    if text.len() > 5_000_000 {
        return Err(AppError::invalid("파일이 너무 큽니다."));
    }
    let head: serde_json::Value = serde_json::from_str(text).map_err(bad)?;
    if head["format"] == FORMAT && head["version"].as_u64().is_some_and(|v| v > u64::from(VERSION)) {
        return Err(AppError::invalid("더 새로운 버전에서 내보낸 파일입니다. 앱을 업데이트하세요."));
    }
    let file: File = serde_json::from_str(text).map_err(bad)?;
    if file.format != FORMAT || file.projects.len() > 500 {
        return Err(AppError::invalid("Operating Layer에서 내보낸 프로젝트 파일이 아닙니다."));
    }
    file.projects.iter().try_for_each(check)?;
    Ok(file.projects)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Merge {
    New,
    Same,
    /// Only the other copy has changed: take it.
    Update,
    /// Only this copy has changed: keep it.
    Older,
    /// Both have changed since they were last the same. The user decides.
    Conflict,
}

pub fn compare(mine: Option<&Project>, theirs: &Project) -> Merge {
    let Some(mine) = mine else { return Merge::New };
    let plain = |p: &Project| Project { rev: 0, shared_rev: 0, ..p.clone() };
    if plain(mine) == plain(theirs) {
        return Merge::Same;
    }
    let base = mine.shared_rev.min(theirs.shared_rev).max(if mine.shared_rev == 0 { theirs.shared_rev } else { 0 });
    match (mine.rev > base, theirs.rev > base) {
        (true, true) => Merge::Conflict,
        (true, false) => Merge::Older,
        _ => Merge::Update,
    }
}

/// Takes the other copy, but keeps what only this computer knows: its own paths and window places.
pub fn take(mine: Option<&Project>, theirs: Project, os: &str) -> Project {
    let mut out = theirs;
    if let Some(m) = mine {
        for r in &mut out.refs {
            let twin = m.refs.iter().find(|x| x.kind == r.kind && x.label == r.label);
            if let Some(t) = twin.and_then(|x| x.targets.get(os)) {
                r.targets.insert(os.to_owned(), t.clone());
            }
        }
        if let Some(w) = m.windows.get(os) {
            out.windows.insert(os.to_owned(), w.clone());
        }
        out.rev = out.rev.max(m.rev);
    }
    out.shared_rev = out.rev;
    out
}

// ---- noticing which project is being worked on ------------------------------------------------------------------------

/// How long ago an app may have been in front and still speak for a project.
pub const FRESH: i64 = 10 * 60;

/// The one project the apps of the last minutes clearly belong to. `recent` holds apps and when they were last in
/// front. Two of its apps are needed, most of what was used must belong to it, and no other project may fit as well.
pub fn sense<'a>(recent: &[(String, i64)], projects: &'a [Project], os: &str, now: i64) -> Option<&'a Project> {
    let used: BTreeSet<&str> = recent.iter().filter(|(_, t)| now - t <= FRESH).map(|(a, _)| a.as_str()).collect();
    let fits = |p: &Project| {
        let own: BTreeSet<&str> =
            p.refs.iter().filter(|r| r.kind == RefKind::App).filter_map(|r| r.target(os)).collect();
        let both = own.intersection(&used).count();
        (both >= 2 && both * 10 >= used.len() * 6).then_some(both)
    };
    let mut found: Vec<(usize, &Project)> =
        projects.iter().filter(|p| !p.archived).filter_map(|p| Some((fits(p)?, p))).collect();
    found.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    match found.as_slice() {
        [(_, p)] => Some(p),
        [(a, p), (b, _), ..] if a > b => Some(p),
        _ => None,
    }
}

// ---- noticing habits ------------------------------------------------------------------------------------------------

/// Used together on at least this many days before it is worth a word.
pub const DAYS: usize = 3;
const MINUTES: i64 = 10;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    /// Stable, so that a "no" is remembered.
    pub id: String,
    pub apps: Vec<String>,
    pub days: usize,
}

/// Groups of apps that were each used for a while on the same days. `history` holds seconds per app for every day.
pub fn suggest(
    history: &[Vec<(String, i64)>],
    projects: &[Project],
    os: &str,
    refused: &BTreeSet<String>,
) -> Vec<Suggestion> {
    let mut on: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for (day, apps) in history.iter().enumerate() {
        for (id, seconds) in apps {
            if *seconds >= MINUTES * 60 {
                on.entry(id).or_default().insert(day);
            }
        }
    }
    let often: Vec<_> = on.iter().filter(|(_, d)| d.len() >= DAYS).collect();
    let mut found: Vec<Suggestion> = Vec::new();
    for (i, (first, days)) in often.iter().enumerate() {
        // Those that keep the first one company nearly always, not merely sometimes.
        let mut shared: BTreeSet<usize> = (*days).clone();
        let mut apps = vec![(**first).to_owned()];
        for (other, theirs) in often.iter().skip(i + 1) {
            let both: BTreeSet<usize> = shared.intersection(theirs).copied().collect();
            if both.len() >= DAYS && both.len() * 5 >= theirs.len().max(days.len()) * 4 && apps.len() < 5 {
                shared = both;
                apps.push((**other).to_owned());
            }
        }
        if apps.len() < 2 || found.iter().any(|s| apps.iter().all(|a| s.apps.contains(a))) {
            continue;
        }
        let known = projects
            .iter()
            .any(|p| apps.iter().all(|a| p.refs.iter().any(|r| r.kind == RefKind::App && r.target(os) == Some(a))));
        let id = apps.join("+");
        if !known && !refused.contains(&id) {
            found.push(Suggestion { id, apps, days: shared.len() });
        }
    }
    found.sort_by_key(|s| std::cmp::Reverse(s.days));
    found.truncate(3);
    found
}

#[cfg(test)]
mod tests;

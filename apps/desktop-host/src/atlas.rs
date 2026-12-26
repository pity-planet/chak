//! A library of pictures, videos, sounds, documents and links. It points at files and never changes them.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use base64::Engine;
use ol_atlas::{
    check, contact_sheet, find_moved, inspect, manifest_csv, relink, same_target, search, thumbnail, waveform, Asset,
    Cache, Facts, Kind, Query, Seen, Sort, State, Target,
};
use ol_core::media::NativeMedia;
use ol_core::{now_rfc3339, parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Manager};

const KIND: &str = "asset";
const CACHE_BYTES: u64 = 200_000_000;
const PAGE: usize = 300;

pub struct Atlas {
    app: Arc<App>,
    native: Arc<dyn NativeMedia>,
    cache: Mutex<Option<Cache>>,
}

impl Atlas {
    pub fn new(app: &Arc<App>) -> Self {
        Self { app: app.clone(), native: crate::file_commands::native(), cache: Mutex::new(None) }
    }

    fn all(&self) -> AppResult<Vec<Asset>> {
        Ok(self.app.store().items(KIND, false)?.iter().filter_map(|r| serde_json::from_str(&r.body).ok()).collect())
    }
    fn one(&self, id: &str) -> AppResult<Asset> {
        let found = self.all()?.into_iter().find(|a| a.id == id);
        found.ok_or_else(|| AppError::new(ErrorCode::NotFound, "보관함에서 자료를 찾을 수 없습니다."))
    }
    fn keep(&self, a: &Asset) -> AppResult<()> {
        check(a)?;
        let body = serde_json::to_string(a).map_err(|_| AppError::internal("자료를 저장하지 못했습니다."))?;
        self.app.store().put_item(&a.id, KIND, &body)
    }
    fn announce(&self) {
        self.app.bus.publish("atlas.changed", None, Value::Null);
    }

    pub fn add(&self, paths: &[PathBuf]) -> AppResult<Value> {
        self.import(paths, None)
    }
    fn import(&self, paths: &[PathBuf], copies: Option<&Path>) -> AppResult<Value> {
        let mut known = self.all()?;
        let (mut added, mut already, mut failed) = (0, 0, Vec::new());
        for (n, p) in paths.iter().enumerate() {
            let target = Target::File(p.clone());
            if copies.is_none() && same_target(&known, &target).is_some() {
                already += 1;
                continue;
            }
            let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let info = if p.is_dir() {
                p.read_dir()
                    .map_err(|e| ol_file::output::io(&e))
                    .map(|_| (Kind::Folder, Facts::default(), Seen::default()))
            } else {
                inspect(p, &*self.native)
            };
            let made = info.and_then(|(kind, facts, seen)| {
                let mut a = asset(n, name.clone(), target, kind, facts, seen);
                if let Some(dir) = copies {
                    let path = copy_asset(p, dir)?;
                    a.original = Some(p.clone());
                    a.target = Target::File(path.clone());
                    (a.kind, a.facts, a.seen) = inspect(&path, &*self.native)?;
                }
                self.keep(&a).map(|()| a)
            });
            match made {
                Ok(a) => {
                    known.push(a);
                    added += 1;
                }
                Err(e) => failed.push(json!([name, e.message])),
            }
        }
        self.announce();
        Ok(json!({ "added": added, "already": already, "failed": failed }))
    }

    /// From the cache, or made now. Runs on a command thread, so a large picture holds nothing up.
    fn preview(&self, a: &Asset, side: u32) -> AppResult<Vec<u8>> {
        let Target::File(path) = &a.target else {
            return Err(AppError::unsupported("링크에는 미리보기가 없습니다."));
        };
        // Seen at the file as it is now, so a changed file gets a new picture.
        let seen =
            now_seen(path, &a.seen).ok_or_else(|| AppError::new(ErrorCode::NotFound, "파일을 찾을 수 없습니다."))?;
        {
            let mut c = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if c.is_none() {
                *c = Some(Cache::open(&self.cache_dir()?, CACHE_BYTES)?);
            }
            if let Some(hit) = c.as_ref().and_then(|c| c.get(&a.id, &seen, side)) {
                return Ok(hit);
            }
        }
        let made = thumbnail(path, a.kind, side, &*self.native)?;
        if let Some(c) = self.cache.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            // A full disk must not keep the picture from being shown.
            let _ = c.put(&a.id, &seen, side, &made);
        }
        Ok(made)
    }
    fn cache_dir(&self) -> AppResult<PathBuf> {
        let base = std::env::temp_dir().join("operating-layer-previews");
        Ok(if self.app.demo { base.join("demo") } else { base.join("user") })
    }
}

fn copy_asset(src: &Path, dir: &Path) -> AppResult<PathBuf> {
    use ol_file::output;
    if !src.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(AppError::invalid("복사할 수 없는 파일입니다."));
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| output::io(&e))?;
    let mut input = std::fs::File::open(src).map_err(|e| output::io(&e))?;
    std::io::copy(&mut input, &mut tmp).map_err(|e| output::io(&e))?;
    if output::sha256(src)? != output::sha256(tmp.path())? {
        return Err(AppError::invalid("복사하는 동안 파일이 바뀌었습니다. 다시 시도하세요."));
    }
    let dest = dir.join(src.file_name().ok_or_else(|| AppError::invalid("파일 이름을 읽을 수 없습니다."))?);
    tmp.persist_noclobber(&dest).map_err(|e| output::io(&e.error))?;
    Ok(dest)
}
#[test]
#[allow(clippy::unwrap_used)]
fn copies_never_replace() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a");
    std::fs::write(&src, "one").unwrap();
    let out = tempfile::tempdir().unwrap();
    let kept = copy_asset(&src, out.path()).unwrap();
    std::fs::write(&src, "two").unwrap();
    assert!(copy_asset(&src, out.path()).is_err());
    assert_eq!(std::fs::read(kept).unwrap(), b"one");
}
fn asset(n: usize, title: String, target: Target, kind: Kind, facts: Facts, seen: Seen) -> Asset {
    let stamp = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_micros());
    Asset {
        original: None,
        id: format!("asset-{stamp}-{n}"),
        title,
        target,
        kind,
        tags: BTreeSet::new(),
        collections: BTreeSet::new(),
        rating: 0,
        note: String::new(),
        project_ids: BTreeSet::new(),
        added_at: now_rfc3339(),
        facts,
        seen,
    }
}

/// Size and time as they are now, without reading the content; enough to tell whether to look closer.
fn now_seen(path: &Path, was: &Seen) -> Option<Seen> {
    let m = path.symlink_metadata().ok().filter(std::fs::Metadata::is_file)?;
    let modified_unix = m.modified().ok()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    Some(Seen { size: m.len(), modified_unix, sha256_head: was.sha256_head.clone() })
}
fn quick_state(a: &Asset) -> State {
    match &a.target {
        Target::Link(_) => State::Unchanged,
        Target::File(_) if a.kind == Kind::Folder => ol_atlas::state(a),
        Target::File(p) => match now_seen(p, &a.seen) {
            None => State::Missing,
            Some(s) if s == a.seen => State::Unchanged,
            Some(_) => State::Changed,
        },
    }
}

fn view(a: &Asset) -> Value {
    let state = match quick_state(a) {
        State::Unchanged => "ok",
        State::Changed => "changed",
        State::Missing => "missing",
    };
    let link = if let Target::Link(l) = &a.target { Some(l) } else { None };
    json!({ "original":a.original,"path":if let Target::File(p)=&a.target{Some(p)}else{None},"id": a.id, "title": a.title, "kind": if a.kind==Kind::Folder{Kind::Other}else{a.kind},"folder":a.kind==Kind::Folder, "tags": a.tags, "collections": a.collections, "rating": a.rating,
            "note": a.note, "projectIds": a.project_ids, "addedAt": a.added_at, "facts": a.facts, "state": state, "link": link })
}

fn data_url(jpeg: &[u8]) -> String {
    format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg))
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Atlas), ..spec };
    let me = handle.state::<Arc<Atlas>>().inner().clone();
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ById {
        id: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Many {
        ids: Vec<String>,
    }

    let x = me.clone();
    r.register(on(read("atlas.search")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Args {
            text: String,
            kinds: BTreeSet<Kind>,
            tags: BTreeSet<String>,
            collection: Option<String>,
            project: Option<String>,
            min_rating: u8,
            sort: String,
        }
        let a: Args = parse_args(args)?;
        let all = x.all()?;
        let sort = match a.sort.as_str() {
            "title" => Sort::Title,
            "rating" => Sort::Rating,
            _ => Sort::Newest,
        };
        let q = Query {
            text: a.text,
            kinds: a.kinds,
            tags: a.tags,
            collection: a.collection,
            project: a.project,
            min_rating: a.min_rating,
            sort,
        };
        let hits = search(&all, &q);
        let collect = |f: fn(&Asset) -> &BTreeSet<String>| all.iter().flat_map(f).cloned().collect::<BTreeSet<_>>();
        Ok(json!({
            "total": all.len(), "found": hits.len(),
            "items": hits.iter().take(PAGE).filter_map(|i| all.get(*i)).map(view).collect::<Vec<_>>(),
            "tags": collect(|a| &a.tags), "collections": collect(|a| &a.collections),
        }))
    });
    let x = me.clone();
    let h = handle.clone();
    r.register(on(write("atlas.files")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            ids: BTreeSet<String>,
        }
        let a: Args = parse_args(args)?;
        if !x.app.is_enabled(ModuleId::File) || x.app.is_paused() {
            return Err(AppError::invalid("‘파일 변환’ 기능을 먼저 켜세요."));
        }
        let paths: Vec<_> = x
            .all()?
            .into_iter()
            .filter(|item| a.ids.contains(&item.id))
            .filter_map(|item| match item.target {
                Target::File(p) if p.is_file() => Some(p),
                _ => None,
            })
            .collect();
        if paths.len() != a.ids.len() || paths.is_empty() {
            return Err(AppError::invalid("없어진 파일은 빼고 선택하세요."));
        }
        h.state::<Arc<crate::file_commands::Files>>().take(&paths);
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(write("atlas.folder")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let paths: Vec<_> =
            rfd::FileDialog::new().set_title("보관함에 추가할 폴더 선택").pick_folder().into_iter().collect();
        x.add(&paths)
    });
    let x = me.clone();
    r.register(on(write("atlas.remap")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            old: PathBuf,
        }
        let a: Args = parse_args(args)?;
        let Some(new) = rfd::FileDialog::new().set_title("새 폴더 위치 선택").pick_folder() else {
            return Ok(json!(0));
        };
        let mut all = x.all()?;
        let mut changed = Vec::new();
        for i in 0..all.len() {
            let Some(next) = ol_atlas::remap(&all[i], &a.old, &new)? else { continue };
            if same_target(&all, &next.target).is_none() {
                all[i] = next;
                changed.push(i);
            }
        }
        let count = changed.len();
        for index in changed {
            x.keep(&all[index])?;
        }
        x.announce();
        Ok(json!(count))
    });
    let x = me.clone();
    let h = handle.clone();
    r.register(on(write("atlas.add")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            #[serde(default)]
            copy: bool,
        }
        let a: Args = parse_args(args)?;
        let picked = rfd::FileDialog::new().set_title("보관함에 추가할 파일 선택").pick_files().unwrap_or_default();
        if a.copy && !picked.is_empty() {
            let dir = h
                .path()
                .app_data_dir()
                .map_err(|_| AppError::internal("복사본을 저장할 폴더를 열 수 없습니다."))?
                .join(if x.app.demo { "demo-assets" } else { "assets" });
            std::fs::create_dir_all(&dir).map_err(|e| ol_file::output::io(&e))?;
            x.import(&picked, Some(&dir))
        } else {
            x.add(&picked)
        }
    });
    let x = me.clone();
    r.register(on(write("atlas.add_link")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            url: String,
            title: String,
        }
        let a: Args = parse_args(args)?;
        let target = Target::Link(a.url.trim().to_owned());
        if same_target(&x.all()?, &target).is_some() {
            return Err(AppError::new(ErrorCode::Conflict, "이미 추가한 링크입니다."));
        }
        x.keep(&asset(0, a.title, target, Kind::Link, Facts::default(), Seen::default()))?;
        x.announce();
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(write("atlas.edit")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Args {
            ids: Vec<String>,
            title: Option<String>,
            note: Option<String>,
            rating: Option<u8>,
            #[serde(default)]
            add_tags: BTreeSet<String>,
            #[serde(default)]
            remove_tags: BTreeSet<String>,
            #[serde(default)]
            add_collections: BTreeSet<String>,
            #[serde(default)]
            remove_collections: BTreeSet<String>,
            #[serde(default)]
            add_projects: BTreeSet<String>,
            #[serde(default)]
            remove_projects: BTreeSet<String>,
        }
        let a: Args = parse_args(args)?;
        let clean = |s: &BTreeSet<String>| {
            s.iter()
                .map(|t| t.trim().chars().take(60).collect::<String>())
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
        };
        for id in &a.ids {
            let mut one = x.one(id)?;
            if let Some(t) = &a.title {
                one.title = t.chars().take(200).collect();
            }
            if let Some(n) = &a.note {
                one.note = n.chars().take(5000).collect();
            }
            one.rating = a.rating.unwrap_or(one.rating);
            one.tags.extend(clean(&a.add_tags));
            one.tags.retain(|t| !a.remove_tags.contains(t));
            one.collections.extend(clean(&a.add_collections));
            one.collections.retain(|t| !a.remove_collections.contains(t));
            one.project_ids.extend(a.add_projects.iter().cloned());
            one.project_ids.retain(|t| !a.remove_projects.contains(t));
            x.keep(&one)?;
        }
        x.announce();
        Ok(Value::Null)
    });
    // Out of the library only. The file stays where it is.
    let x = me.clone();
    r.register(on(write("atlas.remove")), move |_, args| {
        for id in parse_args::<Many>(args)?.ids {
            x.app.store().set_item_deleted(&id, true)?;
        }
        x.announce();
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(read("atlas.thumb")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
            side: u32,
        }
        let a: Args = parse_args(args)?;
        if !(32..=1600).contains(&a.side) {
            return Err(AppError::invalid("미리보기 크기가 올바르지 않습니다."));
        }
        let one = x.one(&a.id)?;
        if one.kind == Kind::Audio {
            let Target::File(p) = &one.target else { return Ok(Value::Null) };
            return Ok(json!({ "wave": waveform(p, 96)? }));
        }
        Ok(json!({ "image": data_url(&x.preview(&one, a.side)?) }))
    });
    let x = me.clone();
    r.register(on(write("atlas.open")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: String,
            reveal: bool,
        }
        let a: Args = parse_args(args)?;
        match (&x.one(&a.id)?.target, a.reveal) {
            (Target::Link(l), _) => x.app.platform.open_url(l)?,
            (Target::File(p), _) if !p.exists() => {
                return Err(AppError::new(ErrorCode::NotFound, "파일이 옮겨졌거나 삭제되었습니다."));
            }
            (Target::File(p), true) => x.app.platform.reveal(p)?,
            (Target::File(p), false) => x.app.platform.open_path(p)?,
        }
        Ok(Value::Null)
    });
    // Takes note of a file that has changed on purpose.
    let x = me.clone();
    r.register(on(write("atlas.refresh")), move |_, args| {
        let mut a = x.one(&parse_args::<ById>(args)?.id)?;
        if a.kind == Kind::Folder {
            return Ok(view(&a));
        }
        if let Target::File(p) = &a.target {
            (a.kind, a.facts, a.seen) = inspect(p, &*x.native)?;
            x.keep(&a)?;
        }
        x.announce();
        Ok(view(&a))
    });
    let x = me.clone();
    r.register(on(write("atlas.find_moved")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let Some(folder) = rfd::FileDialog::new().set_title("파일을 찾을 폴더 선택").pick_folder() else {
            return Ok(json!({ "found": 0, "missing": 0 }));
        };
        x.look_for_moved(&folder)
    });
    let x = me.clone();
    r.register(on(write("atlas.export")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            ids: Vec<String>,
            sheet: bool,
        }
        let a: Args = parse_args(args)?;
        let all = x.all()?;
        let chosen: Vec<&Asset> = all.iter().filter(|y| a.ids.is_empty() || a.ids.contains(&y.id)).collect();
        let name = if a.sheet { "자료 모아보기.jpg" } else { "자료 목록.csv" };
        let Some(path) = rfd::FileDialog::new().set_title("저장할 위치 선택").set_file_name(name).save_file()
        else {
            return Ok(json!({ "saved": false }));
        };
        let count = if a.sheet { x.write_sheet(&chosen, &path)? } else { write_list(&chosen, &path)? };
        Ok(json!({ "saved": true, "count": count }))
    });
}

impl Atlas {
    pub fn look_for_moved(&self, folder: &Path) -> AppResult<Value> {
        let all = self.all()?;
        let missing = all.iter().filter(|a| quick_state(a) == State::Missing).count();
        let mut done = BTreeSet::new();
        for (id, path) in find_moved(&all, folder) {
            // Two copies of the same file: the first will do.
            if let Some(a) = all.iter().find(|a| a.id == id).filter(|_| !done.contains(&id)) {
                self.keep(&relink(a, &path)?)?;
                done.insert(id);
            }
        }
        self.announce();
        Ok(json!({ "found": done.len(), "missing": missing }))
    }
    pub fn write_sheet(&self, chosen: &[&Asset], path: &Path) -> AppResult<usize> {
        // Before the pictures, which take their time.
        let place = ol_file::output::Place::chosen(path);
        let pictures: Vec<(String, Vec<u8>)> =
            chosen.iter().take(200).filter_map(|a| Some((a.title.clone(), self.preview(a, 320).ok()?))).collect();
        if pictures.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "미리보기를 만들 수 있는 자료가 없습니다."));
        }
        let sheet = contact_sheet(&pictures, 5)?;
        let mut jpeg = std::io::Cursor::new(Vec::new());
        sheet
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .map_err(|_| AppError::internal("이미지를 만들지 못했습니다."))?;
        place.write(jpeg.get_ref())?;
        Ok(pictures.len())
    }
}
pub fn write_list(chosen: &[&Asset], path: &Path) -> AppResult<usize> {
    // The mark at the front tells Excel that this is Unicode.
    let text = format!("\u{feff}{}", manifest_csv(chosen));
    ol_file::output::Place::chosen(path).write(text.as_bytes())?;
    Ok(chosen.len())
}

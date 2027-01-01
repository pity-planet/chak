//! Drop Ring: the files the user handed over, what can be done with them, and the jobs that do it.
//! Paths stay here. The interface gets names, kinds and numbers.

use crate::app::App;
use crate::commands::{read, write, NoArgs, UI_AND_HOTKEY};
use crate::slide;
use crate::system_commands::Picked;
use base64::Engine;
use ol_core::media::NativeMedia;
use ol_core::platform::Selected;
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_file::sniff::Group;
use ol_file::{images, Action, Input};
use ol_jobs::Queue;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, DragDropEvent, Manager};

const WORKERS: usize = 2;

#[derive(Default)]
struct Held {
    inputs: Vec<Input>,
    problems: Vec<String>,
    folder: Option<u64>,
    /// As they were dropped, folders included.
    dropped: Vec<PathBuf>,
}

pub struct Files {
    held: Mutex<Held>,
    /// Results of each job, so the user can be shown where they are.
    made: Mutex<HashMap<u64, Vec<PathBuf>>>,
    pub queue: Queue,
    native: Arc<dyn NativeMedia>,
    app: Arc<App>,
}

#[cfg(target_os = "macos")]
pub fn native() -> Arc<dyn NativeMedia> {
    Arc::new(ol_platform_macos::MacMedia)
}
#[cfg(windows)]
pub fn native() -> Arc<dyn NativeMedia> {
    Arc::new(ol_platform_windows::WinMedia)
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn native() -> Arc<dyn NativeMedia> {
    struct Nothing;
    impl NativeMedia for Nothing {}
    Arc::new(Nothing)
}

impl Files {
    pub fn new(app: &Arc<App>) -> Self {
        let bus = app.clone();
        Self {
            held: Mutex::default(),
            made: Mutex::default(),
            queue: Queue::new(WORKERS, move |job| {
                bus.bus.publish("jobs.changed", None, json!(job));
            }),
            native: native(),
            app: app.clone(),
        }
    }
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn state(&self) -> Value {
        let h = self.held();
        json!({ "inputs": h.inputs, "problems": h.problems,"folder":h.folder })
    }
    /// Replaces what is held; a new drop is a new task.
    pub fn take(&self, paths: &[PathBuf]) {
        let (inputs, problems) = ol_file::inspect(paths);
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let folder = paths
            .iter()
            .any(|p| p.is_dir() && !p.is_symlink())
            .then(|| NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        *self.held() = Held { inputs, problems, folder, dropped: paths.to_vec() };
        self.app.bus.publish("files.changed", None, self.state());
    }
    /// Everything that is held, as it was dropped, if nothing was taken out since.
    pub fn dropped(&self) -> Vec<PathBuf> {
        self.held().dropped.clone()
    }
    fn inputs(&self) -> AppResult<Vec<Input>> {
        let held = self.held();
        if held.folder.is_some() {
            return Err(AppError::invalid("폴더에서 찾은 파일을 먼저 확인하세요."));
        }
        let v = held.inputs.clone();
        if v.is_empty() {
            return Err(AppError::invalid("파일을 먼저 추가하세요."));
        }
        Ok(v)
    }
    fn selected(&self, result: Option<ResultFile>) -> AppResult<Vec<Input>> {
        let Some(result) = result else { return self.inputs() };
        let path = self
            .made
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&result.job)
            .and_then(|v| v.get(result.index))
            .cloned()
            .ok_or_else(|| AppError::invalid("결과 파일을 찾지 못했습니다."))?;
        if !path.is_file() {
            return Err(AppError::invalid("결과 파일을 찾지 못했습니다."));
        }
        let (inputs, problems) = ol_file::inspect(&[path]);
        if inputs.len() != 1 || !problems.is_empty() {
            return Err(AppError::invalid("결과 파일을 읽지 못했습니다."));
        }
        Ok(inputs)
    }
    fn enqueue(self: &Arc<Self>, action: Action, result: Option<ResultFile>) -> AppResult<u64> {
        let inputs = self.selected(result)?;
        ol_file::plan(&inputs, &action, &*self.native)?;
        let title = match inputs.as_slice() {
            [one] => one.name.clone(),
            [first, rest @ ..] => format!("{} 외 {}개", first.name, rest.len()),
            [] => String::new(),
        };
        let kind = serde_json::to_value(&action)
            .ok()
            .and_then(|v| v["action"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "file".into());
        if !matches!(action, Action::EditSubtitle { .. } | Action::EditText { .. }) {
            let store = self.app.store();
            let mut last = last_actions(&store.setting("files.last")?)?;
            let key = match action {
                Action::ConvertPicture { .. } => "convert_image",
                Action::CompressImage { .. } => "compress",
                Action::ExportMedia { .. } => "convert_media",
                _ => &kind,
            };
            last.insert(key.to_string(), action.clone());
            store.set_setting("files.last", &json!(last).to_string())?;
        }
        let native = self.native.clone();
        let me = Arc::downgrade(self);
        Ok(self.queue.submit(&kind, &title, move |progress| {
            // A screenshot lies in a folder that goes away; what is made of it does not belong there.
            let dir = inputs.first().and_then(|i| crate::shot::results_of(&i.path));
            let done = ol_file::run_with(&inputs, &action, dir.as_deref(), &*native, progress, document)?;
            if let (Some(me), Some(id)) = (me.upgrade(), progress.job_id()) {
                let mut made = me.made.lock().unwrap_or_else(PoisonError::into_inner);
                made.retain(|key, _| me.queue.get(*key).is_some());
                made.insert(id, done.made.iter().map(|m| m.path.clone()).collect());
            }
            Ok(done.finish)
        }))
    }
}

/// Files dropped on the icon in the Dock, or opened with this app. They only go into the ring; nothing is done to them.
#[cfg(target_os = "macos")]
pub fn opened(app: &AppHandle, urls: &[tauri::Url]) {
    let paths: Vec<PathBuf> = urls.iter().filter_map(|u| u.to_file_path().ok()).collect();
    let state = app.state::<Arc<App>>();
    if paths.is_empty() || !state.is_enabled(ModuleId::File) || state.is_paused() {
        return;
    }
    let (files, app) = (app.state::<Arc<Files>>().inner().clone(), app.clone());
    std::thread::spawn(move || {
        files.take(&paths);
        let _ = slide::show(&app, Some("drop"), true);
    });
}

/// Called by the panel's webview for drags from other apps.
pub fn on_drag(app: &AppHandle, event: &DragDropEvent) {
    let files = app.state::<Arc<Files>>();
    let state = app.state::<Arc<App>>();
    if !state.is_enabled(ModuleId::File) || state.is_paused() {
        return;
    }
    match event {
        DragDropEvent::Enter { paths, .. } => {
            let count = paths.len();
            state.bus.publish("files.dragging", None, json!({ "over": true, "count": count }));
        }
        DragDropEvent::Leave => {
            state.bus.publish("files.dragging", None, json!({ "over": false }));
        }
        DragDropEvent::Drop { paths, .. } => {
            state.bus.publish("files.dragging", None, json!({ "over": false }));
            let (files, paths) = (files.inner().clone(), paths.clone());
            // Reading the files must not hold up the drag.
            std::thread::spawn(move || files.take(&paths));
        }
        _ => {}
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResultFile {
    job: u64,
    index: usize,
}

fn action(mut value: Value) -> AppResult<Action> {
    // Keep the original Rust constructors used by other modules.
    match value["action"].as_str() {
        Some("convert_image") if value.get("options").is_some() => value["action"] = json!("convert_picture"),
        Some("compress") if value.get("maxSide").is_some() => value["action"] = json!("compress_image"),
        Some("convert_media") if matches!(value["target"].as_str(), Some("flac" | "mp3" | "webm")) => {
            value["action"] = json!("export_media")
        }
        _ => {}
    }
    parse_args(value)
}
fn preview_action(history: Vec<Value>, step: usize) -> AppResult<Action> {
    let value = history.into_iter().nth(step).ok_or_else(|| AppError::invalid("되돌릴 편집 내용이 없습니다."))?;
    let act = action(value)?;
    match &act {
        Action::EditImage { .. }
        | Action::ConvertImage { .. }
        | Action::ConvertPicture { .. }
        | Action::Upscale { .. }
        | Action::EditText { .. }
        | Action::EditSubtitle { .. }
        | Action::CompressImage { .. } => Ok(act),
        Action::TrimMedia { start, end } if end - start <= 15. => Ok(act),
        _ => Err(AppError::invalid("이미지, 텍스트, 자막 편집이나 15초 이내의 구간만 미리 볼 수 있습니다.")),
    }
}
fn document(path: &std::path::Path, native: &dyn NativeMedia, p: &dyn ol_core::media::Progress) -> AppResult<String> {
    use ol_bureau::Block;
    let doc = ol_bureau::extract_with(path, native, false, p)?;
    if !doc.warnings.is_empty() {
        return Err(AppError::invalid(doc.warnings.join(" ")));
    }
    Ok(doc
        .blocks
        .into_iter()
        .map(|b| match b {
            Block::Paragraph { text, .. } => text,
            Block::Table { rows, .. } => rows.into_iter().map(|row| row.join("\t")).collect::<Vec<_>>().join("\n"),
        })
        .collect::<Vec<_>>()
        .join("\n"))
}
fn last_actions(raw: &Option<String>) -> AppResult<HashMap<String, Action>> {
    serde_json::from_str(raw.as_deref().unwrap_or("{}"))
        .map_err(|_| AppError::invalid("지난 파일 설정을 불러오지 못했습니다."))
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    label: String,
    action: Value,
}
fn validate_presets(items: &[Preset]) -> AppResult<()> {
    if items.len() > 32 {
        return Err(AppError::invalid("내 도구는 32개까지 저장할 수 있습니다."));
    }
    for (n, item) in items.iter().enumerate() {
        let name = item.label.trim();
        if name.is_empty() || name.chars().count() > 40 || items[..n].iter().any(|v| v.label.trim() == name) {
            return Err(AppError::invalid("다른 도구와 겹치지 않는 이름을 40자 이내로 입력하세요."));
        }
        if matches!(action(item.action.clone())?, Action::EditText { .. } | Action::EditSubtitle { .. }) {
            return Err(AppError::invalid("텍스트와 자막 편집은 내 도구로 저장할 수 없습니다."));
        }
    }
    Ok(())
}
fn order(mut tools: Vec<String>) -> AppResult<Vec<String>> {
    let defaults = ["image", "compress", "upscale", "edit", "pdf", "media", "trim", "text", "zip", "document"];
    for (n, t) in tools.iter().enumerate() {
        if !defaults.contains(&t.as_str()) || tools[..n].contains(t) {
            return Err(AppError::invalid("도구 순서를 저장하지 못했습니다."));
        }
    }
    for t in defaults {
        if !tools.iter().any(|s| s == t) {
            tools.push(t.to_owned());
        }
    }
    Ok(tools)
}
fn on(spec: CommandSpec) -> CommandSpec {
    CommandSpec { module: Some(ModuleId::File), allowed_when_paused: false, ..spec }
}

/// Files from elsewhere in the app, held for the next tool.
#[cfg(any(windows, target_os = "macos"))]
pub fn hold(app: &AppHandle, paths: &[PathBuf]) {
    app.state::<Arc<Files>>().take(paths);
}
/// Files over a window of ours, wherever they come from.
#[cfg(windows)]
fn catch(app: &AppHandle) {
    use ol_platform_windows::catch::{self, Event};
    let h = app.clone();
    // Whoever carries the files waits for our answer, and that may be the thread of our own windows. So nothing is asked
    // of them while it waits.
    let (tx, rx) = std::sync::mpsc::channel();
    catch::watch(Arc::new(move |window, event, x, y| {
        let _ = tx.send((window, event, x, y));
    }));
    let work = move |(window, event, x, y): (isize, Event, f64, f64)| {
        let label = h.webview_windows().into_iter().find(|(_, w)| w.hwnd().is_ok_and(|w| w.0 as isize == window));
        let Some((label, _)) = label else { return };
        let position = tauri::PhysicalPosition::new(x, y);
        let event = match event {
            Event::Enter(paths) => DragDropEvent::Enter { paths, position },
            Event::Over => DragDropEvent::Over { position },
            Event::Drop(paths) => DragDropEvent::Drop { paths, position },
            Event::Leave => DragDropEvent::Leave,
        };
        match (label.as_str(), &event) {
            ("shelf", DragDropEvent::Drop { paths, .. }) => crate::bar::drop_files(&h, paths, x, y),
            ("main", e) => crate::share::on_drag(&h, e),
            ("slide", e) => on_drag(&h, e),
            _ => {}
        }
    };
    let _ = std::thread::Builder::new().name("dropped".into()).spawn(move || rx.into_iter().for_each(work));
}
pub fn register(r: &mut Router, handle: &AppHandle, app: &Arc<App>) {
    #[cfg(windows)]
    catch(handle);
    #[cfg_attr(windows, allow(unused_variables))]
    let plugin = tauri::plugin::Builder::<tauri::Wry>::new("file-events")
        .on_event(|h, event| match event {
            // On Windows nothing of a drag reaches the page, see `catch`.
            #[cfg(not(windows))]
            tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::DragDrop(d), .. } if label != "slide" => {
                #[cfg(target_os = "macos")]
                if label == "shelf" {
                    if let DragDropEvent::Drop { paths, .. } = d {
                        crate::bar::drop_files(h, paths);
                    }
                    return;
                }
                // The settings window has no ring for files; its page about the devices takes them.
                if label == "main" {
                    return crate::share::on_drag(h, d);
                }
                on_drag(h, d)
            }
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Opened { urls, .. } => {
                let state = h.state::<Arc<App>>();
                if !state.is_enabled(ModuleId::File) || state.is_paused() {
                    return;
                }
                let paths: Vec<_> = urls.iter().filter_map(|u| u.to_file_path().ok()).collect();
                if !paths.is_empty() {
                    let files = h.state::<Arc<Files>>().inner().clone();
                    let h = h.clone();
                    std::thread::spawn(move || {
                        files.take(&paths);
                        let _ = slide::show(&h, Some("drop"), true);
                    });
                }
            }
            _ => {}
        })
        .build();
    if handle.plugin(plugin).is_err() {
        eprintln!("파일 열기 이벤트를 연결하지 못했습니다.");
    }
    let files = |h: &AppHandle| h.state::<Arc<Files>>().inner().clone();

    let a = app.clone();
    r.register(on(read("files.preferences")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let store = a.store();
        let tools = serde_json::from_str(&store.setting("files.order")?.unwrap_or_else(|| "[]".into()))
            .map_err(|_| AppError::invalid("도구 순서를 불러오지 못했습니다."))?;
        let presets: Vec<Preset> =
            serde_json::from_str(&store.setting("files.presets")?.unwrap_or_else(|| "[]".into()))
                .map_err(|_| AppError::invalid("내 도구를 불러오지 못했습니다."))?;
        Ok(json!({"order":order(tools)?,"last":last_actions(&store.setting("files.last")?)?,"presets":presets}))
    });
    let a = app.clone();
    r.register(on(write("files.presets")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            presets: Vec<Preset>,
        }
        let presets = parse_args::<Args>(args)?.presets;
        validate_presets(&presets)?;
        let saved = json!(presets);
        if saved.to_string().len() > 65536 {
            return Err(AppError::invalid("저장할 설정이 너무 큽니다."));
        }
        a.store().set_setting("files.presets", &saved.to_string())?;
        Ok(saved)
    });
    let a = app.clone();
    r.register(on(write("files.order")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            tools: Vec<String>,
        }
        let tools = order(parse_args::<Args>(args)?.tools)?;
        a.store().set_setting("files.order", &json!(tools).to_string())?;
        Ok(json!(tools))
    });
    let h = handle.clone();
    r.register(on(write("files.confirm_folder")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            folder: u64,
        }
        let f = files(&h);
        let mut held = f.held();
        if held.folder != Some(parse_args::<Args>(args)?.folder) {
            return Err(AppError::invalid("폴더의 파일 목록이 바뀌었습니다. 다시 추가하세요."));
        }
        held.folder = None;
        drop(held);
        f.app.bus.publish("files.changed", None, f.state());
        Ok(f.state())
    });
    let h = handle.clone();
    r.register(CommandSpec { sources: UI_AND_HOTKEY, ..on(write("drop.toggle")) }, move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!({ "visible": slide::toggle(&h, Some("drop"))? }))
    });
    let h = handle.clone();
    r.register(on(write("drop.open")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            open: bool,
        }
        slide::open_ring(&h, parse_args::<Args>(args)?.open)?;
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(read("files.current")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(files(&h).state())
    });
    let h = handle.clone();
    r.register(on(write("files.clear")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        files(&h).take(&[]);
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("files.pick")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let picked = rfd::FileDialog::new().set_title("파일 선택").pick_files();
        if let Some(paths) = picked {
            files(&h).take(&paths);
        }
        // The panel gave way to the dialog.
        slide::show(&h, Some("drop"), true)?;
        Ok(files(&h).state())
    });
    // Takes over what was selected when the command palette opened.
    let h = handle.clone();
    r.register(on(write("files.from_selection")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let Selected::Files(paths) = h.state::<Picked>().get() else {
            return Err(AppError::new(ErrorCode::Conflict, "선택한 파일이 없습니다."));
        };
        files(&h).take(&paths);
        slide::show(&h, Some("drop"), true)?;
        Ok(Value::Null)
    });

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Act {
        action: Value,
        result: Option<ResultFile>,
    }
    let h = handle.clone();
    r.register(on(read("files.plan")), move |_, args| {
        let f = files(&h);
        let a = parse_args::<Act>(args)?;
        let inputs = f.selected(a.result)?;
        let act = action(a.action)?;
        let mut plan = ol_file::plan(&inputs, &act, &*f.native)?;
        if matches!(act, Action::DocumentText | Action::DocumentPdf) {
            for (i, decoder) in inputs.iter().zip(&mut plan.decoders) {
                let format = ol_bureau::detect(&i.path)?;
                let cap = ol_bureau::capability(format);
                if !cap.extract {
                    return Err(AppError::unsupported(cap.why.unwrap_or("문서 내용을 읽을 수 없습니다.")));
                }
                *decoder = format!("Bureau {format:?}");
            }
        }
        Ok(json!(plan))
    });
    let h = handle.clone();
    r.register(on(write("files.enqueue")), move |_, args| {
        let a = parse_args::<Act>(args)?;
        Ok(json!({ "job": files(&h).enqueue(action(a.action)?,a.result)? }))
    });
    // What the editors need to know about one held file: size in pixels, pages or seconds, and a small picture.
    let h = handle.clone();
    r.register(on(read("files.describe")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            index: usize,
            page: Option<u32>,
            job: Option<u64>,
            edit: Option<images::Edit>,
            options: Option<images::Options>,
            text: Option<bool>,
            cues: Option<bool>,
        }
        let f = files(&h);
        let args = parse_args::<Args>(args)?;
        let input = if let Some(job) = args.job {
            f.selected(Some(ResultFile { job, index: args.index }))?.into_iter().next()
        } else {
            f.inputs()?.into_iter().nth(args.index)
        }
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "파일을 찾을 수 없습니다."))?;
        let picture = |image: image::DynamicImage| -> AppResult<Value> {
            let small = image.thumbnail(720, 720);
            let mut png = Vec::new();
            let p = images::Picture { image: small, icc: None, exif: None };
            let how = images::Encode { format: images::ImageFormat::Png, quality: 100, keep_metadata: false };
            images::encode(&p, how, &mut png)?;
            Ok(json!(base64::engine::general_purpose::STANDARD.encode(png)))
        };
        Ok(match input.group {
            Group::Image => {
                let mut p = images::load(&input.path, input.kind, &*f.native)?;
                if let Some(e) = args.edit {
                    p = images::edit(p, &e)?;
                }
                if let Some(o) = args.options {
                    p = o.apply(p);
                }
                json!({ "size": [p.image.width(), p.image.height()], "picture": picture(p.image)? })
            }
            Group::Pdf => {
                let pages = f.native.pdf_pages(&input.path)?;
                let page = args.page.unwrap_or(0);
                if page >= pages {
                    return Err(AppError::invalid("PDF에 없는 쪽입니다."));
                }
                let b = f.native.render_pdf_page(&input.path, page, 720)?;
                let first = image::RgbaImage::from_raw(b.width, b.height, b.rgba).map(image::DynamicImage::from);
                json!({ "pages": pages, "picture": first.map(picture).transpose()? })
            }
            Group::Text if args.text == Some(true) || args.cues == Some(true) => {
                let text = ol_file::read_text(&input)?;
                if args.cues == Some(true) {
                    json!({"cues":ol_file::subtitle::parse(&text)?})
                } else {
                    json!({"text":text})
                }
            }
            Group::Media => {
                let av = f.native.av_info(&input.path)?;
                let frame = if av.video.is_some() {
                    f.native
                        .video_frame(&input.path, 720)
                        .ok()
                        .and_then(|b| image::RgbaImage::from_raw(b.width, b.height, b.rgba))
                        .map(image::DynamicImage::from)
                        .map(picture)
                        .transpose()?
                } else {
                    None
                };
                json!({"av":av,"picture":frame})
            }
            _ => json!({}),
        })
    });

    let h = handle.clone();
    r.register(on(read("files.preview")),move|_,args|{
 #[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Args{index:usize,history:Vec<Value>,step:usize}
 let a=parse_args::<Args>(args)?;
 let f=files(&h);
 let input=f.inputs()?.into_iter().nth(a.index).ok_or_else(||AppError::invalid("파일을 찾을 수 없습니다."))?;
 let act=preview_action(a.history,a.step)?;
 let inputs=[input];
 ol_file::plan(&inputs,&act,&*f.native)?;
 let dir=tempfile::tempdir().map_err(|e|ol_file::output::io(&e))?;
 struct Preview;
 impl ol_core::media::Progress for Preview{fn report(&self,_:f64){} fn cancelled(&self)->bool{false}}
 let result=ol_file::run(&inputs,&act,Some(dir.path()),&*f.native,&Preview)?;
 let file=&result.made[0];
 let (kind,_)=ol_file::sniff::of_file(&file.path)?;
 let (mime,data)=if kind.group()==Group::Image{
 let image=images::load(&file.path,kind,&*f.native)?.image.thumbnail(960,960);
 let mut png=Vec::new();
 images::encode(&images::Picture{image,icc:None,exif:None},images::Encode{format:images::ImageFormat::Png,quality:100,keep_metadata:false},&mut png)?;
 ("image/png",png)
 }else{
 if file.bytes>16<<20{return Err(AppError::invalid("미리보기가 너무 큽니다. 구간을 줄이세요."))}
 let mime=if file.name.ends_with(".m4a"){"audio/mp4"}else if file.name.ends_with(".mp4"){"video/mp4"}else{"text/plain"};
 (mime,std::fs::read(&file.path).map_err(|e|ol_file::output::io(&e))?)
 };
 Ok(json!({"mime":mime,"data":base64::engine::general_purpose::STANDARD.encode(data),"size":file.size,"bytes":file.bytes}))
 });
    let h = handle.clone();
    r.register(on(read("files.cues")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            index: usize,
            job: Option<u64>,
        }
        let a = parse_args::<Args>(args)?;
        let f = files(&h);
        let input = if let Some(job) = a.job {
            f.selected(Some(ResultFile { job, index: a.index }))?.pop()
        } else {
            f.inputs()?.into_iter().nth(a.index)
        }
        .ok_or_else(|| AppError::invalid("파일을 찾을 수 없습니다."))?;
        Ok(json!(ol_file::subtitle::parse(&ol_file::read_text(&input)?)?))
    });
    let h = handle.clone();
    r.register(on(read("jobs.list")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(json!(files(&h).queue.list()))
    });
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct JobId {
        job: u64,
    }
    let h = handle.clone();
    r.register(on(write("jobs.cancel")), move |_, args| {
        files(&h).queue.cancel(parse_args::<JobId>(args)?.job)?;
        Ok(Value::Null)
    });
    let h = handle.clone();
    r.register(on(write("jobs.retry")), move |_, args| {
        Ok(json!({ "job": files(&h).queue.retry(parse_args::<JobId>(args)?.job)? }))
    });
    let h = handle.clone();
    r.register(on(write("jobs.clear")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let f = files(&h);
        f.queue.clear_finished();
        f.made.lock().unwrap_or_else(PoisonError::into_inner).retain(|key, _| f.queue.get(*key).is_some());
        Ok(json!(files(&h).queue.list()))
    });
    let (h, a) = (handle.clone(), app.clone());
    r.register(on(write("jobs.reveal")), move |_, args| {
        let id = parse_args::<JobId>(args)?.job;
        let first =
            files(&h).made.lock().unwrap_or_else(PoisonError::into_inner).get(&id).and_then(|v| v.first().cloned());
        let path = first.filter(|p| p.exists()).ok_or_else(|| {
            AppError::new(ErrorCode::NotFound, "결과 파일을 찾지 못했습니다. 옮겼거나 삭제했을 수 있습니다.")
        })?;
        a.platform.reveal(&path)?;
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn options_keep_order_and_reject_unknown_fields() {
        let tools = order(vec!["zip".into(), "edit".into()]).unwrap();
        assert_eq!(&tools[..3], ["zip", "edit", "image"]);
        assert!(validate_presets(&[Preset {
            label: "작게".into(),
            action: json!({"action":"compress","maxSide":640})
        }])
        .is_ok());
        assert!(validate_presets(&[Preset {
            label: "글".into(),
            action: json!({"action":"edit_text","text":"private"})
        }])
        .is_err());
        assert!(order(vec!["zip".into(), "zip".into()]).is_err());
        let v = json!({"action":"compress","quality":71,"maxSide":200});
        let act = action(v).unwrap();
        assert_eq!(act, Action::CompressImage { quality: 71, max_side: 200 });
        let saved = json!({"compress":act}).to_string();
        assert_eq!(last_actions(&Some(saved)).unwrap()["compress"], act);
        assert!(action(json!({"action":"compress","bad":1})).is_err());
        assert!(action(json!({"action":"edit_image","edit":{"turns":0,"mirror":false}})).is_ok());
    }
    #[test]
    fn preview_uses_selected_snapshot() {
        let history = vec![json!({"action":"edit_text","text":"first"}), json!({"action":"edit_text","text":"last"})];
        assert_eq!(preview_action(history.clone(), 0).unwrap(), Action::EditText { text: "first".into() });
        assert!(preview_action(history, 2).is_err());
        assert!(preview_action(vec![json!({"action":"trim_media","start":0,"end":30})], 0).is_err());
    }
    #[test]
    fn bureau_reads_document_in_queue() {
        struct Local;
        impl NativeMedia for Local {}
        impl ol_core::media::Progress for Local {
            fn report(&self, _: f64) {}
            fn cancelled(&self) -> bool {
                false
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("text.txt");
        std::fs::write(&path, "본문 한 줄").unwrap();
        let inputs = ol_file::inspect(&[path]).0;
        let out = ol_file::run_with(&inputs, &Action::DocumentText, None, &Local, &Local, document).unwrap();
        assert_eq!(std::fs::read_to_string(&out.made[0].path).unwrap().trim(), "본문 한 줄");
    }
}

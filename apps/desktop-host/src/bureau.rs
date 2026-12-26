//! Office documents: a tray of files, and what is made from them. Results are new files beside the originals.
//! Paths stay here; the interface gets names, places and text.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_bureau::pii::{Kind, Rules};
use ol_bureau::{
    capability, changes_sheet, compare_with, detect, document_sheets, headings, markdown, merge_local, merged_sheets,
    redact_as_text, redact_encoded, report, write_csv, write_docx, write_xlsx, Block, Document, Format, Schema,
};
use ol_bureau::{extract_batch, report_sheet, summaries, Encoding, Locale, Normalize};
use ol_core::media::{NativeMedia, Progress};
use ol_core::{parse_args, AppError, AppResult, CommandSpec, ErrorCode, ModuleId, Router};
use ol_jobs::{Finish, Queue};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Manager};

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Input {
    encoding: Encoding,
    locale: Locale,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    ids: Vec<u64>,
    schema: Schema,
    letters: bool,
    #[serde(default)]
    input: Input,
    retry: Option<u64>,
    file: Option<u64>,
}
type Reviewed = (Schema, Input, Option<Vec<(String, Document)>>);
struct Batch {
    draft: String,
    ticket: u64,
    request: Review,
    files: ol_bureau::ReadBatch,
}

const MOST_FILES: usize = 500;
const SHOWN: usize = 400;

#[derive(Clone)]
struct Paper {
    id: u64,
    path: PathBuf,
    name: String,
    format: Format,
}

pub struct Bureau {
    app: Arc<App>,
    native: Arc<dyn NativeMedia>,
    batch: Mutex<Option<Batch>>,
    papers: Mutex<Vec<Paper>>,
    next: AtomicU64,
    pub queue: Queue,
    /// What each finished job wrote, and what there is to say about it.
    made: Arc<Mutex<HashMap<u64, (PathBuf, String)>>>,
    /// The number each piece of work reports under; a second try has a new one.
    slots: Mutex<HashMap<u64, Arc<Mutex<u64>>>>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Out {
    Xlsx,
    Csv,
    Docx,
    Markdown,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Work {
    /// One result per file.
    Take {
        out: Out,
        letters: bool,
    },
    Raster {
        digest: String,
        areas: Vec<[u32; 5]>,
    },
    Mask {
        #[serde(default)]
        choices: Vec<(String, bool)>,
        kinds: Vec<Kind>,
        words: Vec<String>,
        letters: bool,
    },
    /// One result from all of them.
    Merge {
        ticket: Option<u64>,
        schema: Schema,
        letters: bool,
    },
    Report {
        ticket: Option<u64>,
        schema: Schema,
        title: String,
        out: Out,
        letters: bool,
    },
    Compare {
        #[serde(default)]
        normalize: Normalize,
        letters: bool,
    },
    Evidence {
        #[serde(default)]
        needs: Vec<String>,
    },
}

struct Silent;
impl Progress for Silent {
    fn report(&self, _: f64) {}
    fn cancelled(&self) -> bool {
        false
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
fn stem(p: &Path) -> String {
    p.file_stem().map(|s| ol_bureau::composed(&s.to_string_lossy())).unwrap_or_default()
}
/// Beside the original, under a name that is still free.
fn place(near: &Path, name: &str, ext: &str) -> AppResult<PathBuf> {
    let dir = near.parent().ok_or_else(|| AppError::invalid("폴더를 알 수 없습니다."))?;
    let name = ol_file::output::safe_stem(name);
    (1..1000)
        .map(|n| dir.join(if n == 1 { format!("{name}.{ext}") } else { format!("{name} {n}.{ext}") }))
        .find(|p| p.symlink_metadata().is_err())
        .ok_or_else(|| AppError::new(ErrorCode::Conflict, "같은 이름의 파일이 너무 많습니다."))
}
fn write_out(
    out: Out,
    near: &Path,
    name: &str,
    title: &str,
    blocks: &[Block],
    d: Option<&Document>,
) -> AppResult<PathBuf> {
    match out {
        Out::Xlsx | Out::Csv => {
            let sheets = d.map(document_sheets).unwrap_or_else(|| vec![report_sheet(blocks)]);
            if matches!(out, Out::Xlsx) {
                let p = place(near, name, "xlsx")?;
                write_xlsx(&p, &sheets)?;
                return Ok(p);
            }
            // CSV has no sheets, so each table is a file; the first one is shown afterwards.
            let mut first = None;
            for (n, rows) in &sheets {
                let p = place(near, &if sheets.len() > 1 { format!("{name} - {n}") } else { name.into() }, "csv")?;
                write_csv(&p, rows)?;
                first.get_or_insert(p);
            }
            first.ok_or_else(|| AppError::new(ErrorCode::NotFound, "추출할 내용이 없습니다."))
        }
        Out::Docx => {
            let p = place(near, name, "docx")?;
            write_docx(&p, title, blocks)?;
            Ok(p)
        }
        Out::Markdown => {
            let p = place(near, name, "md")?;
            let mut f = std::fs::File::create_new(&p).map_err(|e| ol_file::output::io(&e))?;
            std::io::Write::write_all(&mut f, markdown(title, blocks).as_bytes())
                .map_err(|e| ol_file::output::io(&e))?;
            Ok(p)
        }
    }
}

impl Bureau {
    pub fn new(app: &Arc<App>) -> Self {
        let bus = app.clone();
        Self {
            app: app.clone(),
            native: crate::file_commands::native(),
            batch: Mutex::default(),
            papers: Mutex::default(),
            next: AtomicU64::new(1),
            queue: Queue::new(1, move |_| {
                bus.bus.publish("bureau.changed", None, Value::Null);
            }),
            made: Arc::default(),
            slots: Mutex::default(),
        }
    }

    fn state(&self) -> Value {
        let papers: Vec<Value> = lock(&self.papers)
            .iter()
            .map(|p| json!({ "id": p.id, "name": p.name, "format": p.format, "can": capability(p.format) }))
            .collect();
        let made = lock(&self.made);
        let jobs: Vec<Value> = self
            .queue
            .list()
            .into_iter()
            .map(|j| {
                let done = made.get(&j.id);
                let mut v = json!(j);
                v["file"] = json!(done.and_then(|(p, _)| p.file_name()).map(|n| n.to_string_lossy()));
                v["said"] = json!(done.map(|(_, s)| s));
                v
            })
            .collect();
        json!({ "papers": papers, "jobs": jobs })
    }

    pub fn add(&self, paths: &[PathBuf]) -> Value {
        let mut problems = Vec::new();
        for path in paths {
            let name = path.file_name().map(|s| ol_bureau::composed(&s.to_string_lossy())).unwrap_or_default();
            // The dialog may hand out a path through a link; the reader refuses links, so resolve it once here.
            let path = match path.canonicalize() {
                Ok(p) => p,
                Err(e) => {
                    problems.push(json!([name, ol_file::output::io(&e).message]));
                    continue;
                }
            };
            let mut papers = lock(&self.papers);
            if papers.iter().any(|p| p.path == path) {
                continue;
            }
            if papers.len() >= MOST_FILES {
                problems.push(json!([name, format!("한 번에 {MOST_FILES}개까지 추가할 수 있습니다.")]));
                break;
            }
            drop(papers);
            match detect(&path) {
                Ok(format) => {
                    papers = lock(&self.papers);
                    papers.push(Paper { id: self.next.fetch_add(1, Ordering::Relaxed), path, name, format });
                }
                Err(e) => problems.push(json!([name, e.message])),
            }
        }
        self.app.bus.publish("bureau.changed", None, Value::Null);
        json!({ "problems": problems })
    }

    fn chosen(&self, ids: &[u64]) -> AppResult<Vec<Paper>> {
        let papers = lock(&self.papers);
        let v: Vec<Paper> = ids.iter().filter_map(|i| papers.iter().find(|p| p.id == *i)).cloned().collect();
        if v.is_empty() || v.len() != ids.len() || ids.len() > MOST_FILES {
            return Err(AppError::invalid("문서를 먼저 선택하세요."));
        }
        if let Some(p) = v.iter().find(|p| !capability(p.format).extract) {
            let why = capability(p.format).why.unwrap_or_default();
            return Err(AppError::invalid(format!("{}: {why}", p.name)));
        }
        Ok(v)
    }

    fn submit(
        &self,
        kind: &str,
        title: &str,
        work: impl Fn(&dyn Progress) -> AppResult<(PathBuf, String)> + Send + Sync + 'static,
    ) -> u64 {
        // The number is known only after the job may have begun, so the result waits for it.
        let id = Arc::new(Mutex::new(0));
        let (slot, made) = (id.clone(), self.made.clone());
        let mut held = lock(&id);
        *held = self.queue.submit(kind, title, move |progress| {
            let done = work(progress)?;
            let id = *lock(&slot);
            lock(&made).insert(id, done);
            Ok(Finish::Done(Value::Null))
        });
        lock(&self.slots).insert(*held, id.clone());
        *held
    }
    fn retry(&self, job: u64) -> AppResult<u64> {
        let slot = lock(&self.slots).get(&job).cloned();
        let slot = slot.ok_or_else(|| AppError::new(ErrorCode::NotFound, "작업을 찾을 수 없습니다."))?;
        let mut held = lock(&slot);
        *held = self.queue.retry(job)?;
        lock(&self.slots).insert(*held, slot.clone());
        Ok(*held)
    }

    fn review(&self, request: Review) -> AppResult<Value> {
        let mut slot = lock(&self.batch);
        let file = request.file;
        if request.retry.is_some() != file.is_some() {
            return Err(AppError::invalid("다시 읽을 파일을 선택하세요."));
        }
        let mut batch = if let Some(ticket) = request.retry {
            if !slot
                .as_ref()
                .is_some_and(|b| b.ticket == ticket && file.is_some_and(|id| b.files.errors.contains_key(&id)))
            {
                return Err(AppError::invalid("다시 읽을 파일을 찾을 수 없습니다."));
            }
            slot.take().ok_or_else(|| AppError::invalid("파일이 바뀌었습니다. 미리보기를 다시 누르세요."))?
        } else {
            check_schema(&request.schema)?;
            Batch {
                draft: String::new(),
                ticket: self.next.fetch_add(1, Ordering::Relaxed),
                request,
                files: ol_bureau::ReadBatch::default(),
            }
        };
        let r = &batch.request;
        let papers = self.chosen(&r.ids)?;
        let mut states = vec![];
        let mut docs = vec![];
        for p in papers {
            batch
                .files
                .read(p.id, file, || extract_batch(&p.path, &*self.native, r.letters, &Silent, r.input.encoding));
            states.push(json!({"id":p.id,"name":p.name,"error":batch.files.errors.get(&p.id)}));
            if let Some(d) = batch.files.docs.get(&p.id) {
                docs.push((p.name, d.clone()))
            }
        }
        let m = merge_local(&docs, &r.schema, r.input.locale);
        batch.draft = markdown("보고서", &report(&m, &r.schema));
        let mut sheets = merged_sheets(&m, &r.schema);
        sheets.insert(0, report_sheet(&report(&m, &r.schema)));
        sheets.push(ol_bureau::sources(&m));
        let result = json!({"ticket":batch.ticket,"states":states,"sheets":sheets});
        *slot = Some(batch);
        Ok(result)
    }
    fn reviewed(&self, ids: &[u64], ticket: Option<u64>, schema: Schema, input: Input) -> AppResult<Reviewed> {
        let Some(ticket) = ticket else { return Ok((schema, input, None)) };
        let slot = lock(&self.batch);
        let b = slot
            .as_ref()
            .filter(|b| b.ticket == ticket && b.request.ids == ids && b.files.errors.is_empty())
            .ok_or_else(|| AppError::invalid("미리보기에서 모든 파일을 확인한 뒤 저장하세요."))?;
        let docs = self
            .chosen(ids)?
            .into_iter()
            .map(|p| {
                Ok((p.name, b.files.docs.get(&p.id).ok_or_else(|| AppError::invalid("읽지 못한 문서입니다."))?.clone()))
            })
            .collect::<AppResult<Vec<_>>>()?;
        Ok((b.request.schema.clone(), b.request.input, Some(docs)))
    }
    fn run(&self, ids: &[u64], work: Work, input: Input) -> AppResult<Vec<u64>> {
        let papers = match work {
            // Anything may go into a bundle, also what cannot be opened.
            Work::Evidence { .. } => lock(&self.papers).iter().filter(|p| ids.contains(&p.id)).cloned().collect(),
            _ => self.chosen(ids)?,
        };
        let Some(first) = papers.first().cloned() else {
            return Err(AppError::invalid("문서를 먼저 선택하세요."));
        };
        let title =
            if papers.len() == 1 { first.name.clone() } else { format!("{} 외 {}개", first.name, papers.len() - 1) };
        let native = self.native.clone();
        let read_all = move |papers: &[Paper], native: &dyn NativeMedia, letters: bool, progress: &dyn Progress| {
            let mut docs = Vec::new();
            for (n, p) in papers.iter().enumerate() {
                progress.check()?;
                progress.report(n as f64 / papers.len() as f64);
                let d = extract_batch(&p.path, native, letters, &Silent, input.encoding)
                    .map_err(|e| AppError::new(e.code, format!("{}: {}", p.name, e.message)))?;
                docs.push((p.name.clone(), d));
            }
            Ok::<_, AppError>(docs)
        };
        match work {
            Work::Take { out, letters } => Ok(papers
                .into_iter()
                .map(|p| {
                    let native = native.clone();
                    self.submit("take", &p.name.clone(), move |progress| {
                        let d = extract_batch(&p.path, &*native, letters, progress, input.encoding)?;
                        let name = format!("{} (추출)", stem(&p.path));
                        let made = write_out(out, &p.path, &name, &stem(&p.path), &d.blocks, Some(&d))?;
                        Ok((made, d.warnings.join(" ")))
                    })
                })
                .collect()),
            Work::Raster { areas, digest } => {
                if papers.len() != 1 {
                    return Err(AppError::invalid("PDF 파일 하나를 선택하세요."));
                }
                Ok(vec![self.submit("mask", &title, move |progress| {
                    if detect(&first.path)? != Format::Pdf || ol_file::output::sha256(&first.path)? != digest {
                        return Err(AppError::invalid("PDF가 바뀌었습니다. 다시 확인하세요."));
                    }
                    Ok((
                        ol_bureau::raster(&first.path, &*native, &areas, progress)?,
                        "선택한 영역을 가리고, 숨은 글자가 남지 않았는지 확인했습니다.".into(),
                    ))
                })])
            }
            Work::Mask { kinds, words, letters, choices } => {
                if !choices.is_empty() && papers.len() != 1 {
                    return Err(AppError::invalid("미리보기로 확인한 문서 하나만 선택하세요."));
                }
                let rules =
                    Rules { kinds, words: words.into_iter().filter(|w| w.trim().chars().count() > 1).collect() };
                if rules.kinds.is_empty() && rules.words.is_empty() {
                    return Err(AppError::invalid("가릴 개인정보를 선택하거나 두 글자 이상의 단어를 입력하세요."));
                }
                Ok(papers
                    .into_iter()
                    .map(|p| {
                        let choices = choices.clone();
                        let (native, rules) = (native.clone(), rules.clone());
                        self.submit("mask", &p.name.clone(), move |progress| {
                            let dir = p.path.parent().ok_or_else(|| AppError::invalid("폴더를 알 수 없습니다."))?;
                            let mut said = Vec::new();
                            let r = if !choices.is_empty() {
                                said.push("확인한 글과 표를 Word 파일로 만들었습니다.".into());
                                ol_bureau::selective(
                                    extract_batch(&p.path, &*native, letters, progress, input.encoding)?,
                                    dir,
                                    &rules,
                                    &choices,
                                )?
                            } else if capability(p.format).redact {
                                redact_encoded(&p.path, dir, &rules, input.encoding)?
                            } else {
                                let d = extract_batch(&p.path, &*native, letters, progress, input.encoding)?;
                                said.push("글과 표만 저장했습니다.".to_owned());
                                said.extend(d.warnings.iter().cloned());
                                redact_as_text(&d, &p.path, dir, &rules)?
                            };
                            let n: Vec<String> = r.counts.iter().map(|(k, n)| format!("{} {n}", k.label())).collect();
                            said.insert(
                                0,
                                if n.is_empty() {
                                    "가릴 개인정보를 찾지 못했습니다.".into()
                                } else {
                                    format!("{}곳을 가렸습니다: {}.", r.counts.values().sum::<usize>(), n.join(", "))
                                },
                            );
                            if r.dropped > 0 {
                                said.push(format!("이미지와 첨부 파일 {}개는 확인할 수 없어 제외했습니다.", r.dropped));
                            }
                            Ok((r.path, said.join(" ")))
                        })
                    })
                    .collect())
            }
            Work::Merge { schema, letters, ticket } => {
                check_schema(&schema)?;
                let (schema, input, snapshot) = self.reviewed(ids, ticket, schema, input)?;
                Ok(vec![self.submit("merge", &title, move |progress| {
                    let fresh;
                    let docs = if let Some(d) = &snapshot {
                        d
                    } else {
                        fresh = read_all(&papers, &*native, letters, progress)?;
                        &fresh
                    };
                    let m = merge_local(docs, &schema, input.locale);
                    let p = place(&first.path, "취합", "xlsx")?;
                    write_xlsx(&p, &merged_sheets(&m, &schema))?;
                    Ok((p, format!("{}행을 모았습니다. 확인할 것이 {}건 있습니다.", m.rows.len(), m.issues.len())))
                })])
            }
            Work::Report { schema, title: name, out, letters, ticket } => {
                check_schema(&schema)?;
                let (schema, input, snapshot) = self.reviewed(ids, ticket, schema, input)?;
                let name = if name.trim().is_empty() {
                    "보고서 초안".to_owned()
                } else {
                    name.trim().chars().take(80).collect()
                };
                if matches!(out, Out::Csv) {
                    return Err(AppError::invalid("보고서 형식은 Word, Excel, Markdown 중에서 선택하세요."));
                }
                Ok(vec![self.submit("report", &title, move |progress| {
                    let fresh;
                    let docs = if let Some(d) = &snapshot {
                        d
                    } else {
                        fresh = read_all(&papers, &*native, letters, progress)?;
                        &fresh
                    };
                    let m = merge_local(docs, &schema, input.locale);
                    let p = write_out(out, &first.path, &name, &name, &report(&m, &schema), None)?;
                    Ok((
                        p,
                        format!(
                            "{}행을 바탕으로 만든 초안입니다. 확인할 것이 {}건 있습니다.",
                            m.rows.len(),
                            m.issues.len()
                        ),
                    ))
                })])
            }
            Work::Compare { letters, normalize } => {
                if papers.len() != 2 {
                    return Err(AppError::invalid("비교할 문서 두 개를 선택하세요."));
                }
                Ok(vec![self.submit("compare", &title, move |progress| {
                    let docs = read_all(&papers, &*native, letters, progress)?;
                    let [(_, a), (_, b)] = docs.as_slice() else {
                        return Err(AppError::internal("문서를 읽지 못했습니다."));
                    };
                    let changes = compare_with(a, b, normalize);
                    let p = place(&first.path, "바뀐 곳", "xlsx")?;
                    let mut sheets = vec![changes_sheet(&changes)];
                    sheets.extend(summaries(&changes));
                    write_xlsx(&p, &sheets)?;
                    Ok((
                        p,
                        if changes.is_empty() {
                            "바뀐 곳이 없습니다.".into()
                        } else {
                            format!("바뀐 곳이 {}군데 있습니다.", changes.len())
                        },
                    ))
                })])
            }
            Work::Evidence { needs } => Ok(vec![self.submit("evidence", &title, move |progress| {
                progress.check()?;
                let paths: Vec<PathBuf> = papers.iter().map(|p| p.path.clone()).collect();
                let p = place(&first.path, "증빙", "zip")?;
                let m = ol_bureau::evidence_checked(&paths, &p, &needs)?;
                Ok((p, format!("파일 {}개와 목록을 ZIP 파일로 묶었습니다.", m.entries.len())))
            })]),
        }
    }

    pub fn path_of(&self, id: u64) -> AppResult<PathBuf> {
        Ok(self.chosen(&[id])?.remove(0).path)
    }

    fn look(&self, id: u64, letters: bool, rules: &Rules, input: Input) -> AppResult<Value> {
        let p = self.chosen(&[id])?.remove(0);
        let d = extract_batch(&p.path, &*self.native, letters, &Silent, input.encoding)?;
        let mut counts: BTreeMap<Kind, usize> = BTreeMap::new();
        let mut lines = Vec::new();
        let mut hits = Vec::new();
        let mut total = 0;
        let mut see = |text: &str, at: String| {
            let found = rules.find(text);
            for h in &found {
                *counts.entry(h.kind).or_default() += 1;
                if hits.len() < SHOWN {
                    hits.push(json!({ "kind": h.kind, "text": h.text, "at": at }));
                }
            }
            if !text.trim().is_empty() {
                total += 1;
                if lines.len() < SHOWN {
                    let text: String = text.chars().take(600).collect();
                    lines.push(json!({ "text": text, "at": at }));
                }
            }
        };
        for b in &d.blocks {
            match b {
                Block::Paragraph { text, at } => see(text, at.label()),
                Block::Table { rows, at } => {
                    for (i, r) in rows.iter().enumerate() {
                        let at = ol_bureau::Place { row: Some(at.row.unwrap_or(1) + i), ..at.clone() };
                        if rules.kinds.is_empty() && rules.words.is_empty() {
                            see(r.join("  ").trim_end(), at.label())
                        } else {
                            for cell in r {
                                see(cell, at.label())
                            }
                        }
                    }
                }
            }
        }
        let counts: Vec<Value> =
            counts.iter().map(|(k, n)| json!({ "kind": k, "label": k.label(), "count": n })).collect();
        Ok(
            json!({ "name": p.name, "lines": lines, "total": total, "warnings": d.warnings, "counts": counts, "hits": hits }),
        )
    }
}

fn check_schema(s: &Schema) -> AppResult<()> {
    if s.columns.is_empty() || s.columns.len() > 100 {
        return Err(AppError::invalid("합칠 항목을 하나 이상 선택하세요."));
    }
    if s.keys.iter().any(|k| !s.columns.iter().any(|c| c.name == *k)) {
        return Err(AppError::invalid("사람을 구분할 항목도 합칠 항목에 포함하세요."));
    }
    Ok(())
}

pub fn register(r: &mut Router, handle: &AppHandle) {
    let on = |spec: CommandSpec| CommandSpec { module: Some(ModuleId::Bureau), ..spec };
    let me = handle.state::<Arc<Bureau>>().inner().clone();
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Many {
        #[serde(default)]
        input: Input,
        ids: Vec<u64>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct JobId {
        job: u64,
    }

    let x = me.clone();
    r.register(on(read("bureau.state")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(x.state())
    });
    let x = me.clone();
    r.register(on(write("bureau.add")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        Ok(x.add(&rfd::FileDialog::new().set_title("문서 선택").pick_files().unwrap_or_default()))
    });
    let x = me.clone();
    r.register(on(write("bureau.remove")), move |_, args| {
        let ids = parse_args::<Many>(args)?.ids;
        *lock(&x.batch) = None;
        lock(&x.papers).retain(|p| !ids.contains(&p.id));
        x.app.bus.publish("bureau.changed", None, Value::Null);
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(read("bureau.page")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Page {
            id: u64,
            page: u32,
        }
        let a: Page = parse_args(args)?;
        let p = x.path_of(a.id)?;
        if detect(&p)? != Format::Pdf {
            return Err(AppError::invalid("PDF 파일 하나를 선택하세요."));
        }
        let count = x.native.pdf_pages(&p)?;
        if a.page == 0 || a.page > count {
            return Err(AppError::invalid("PDF에 없는 쪽입니다."));
        }
        let digest = ol_file::output::sha256(&p)?;
        let image = x.native.render_pdf_page(&p, a.page - 1, 720)?;
        let pixels: Vec<_> = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[r, g, b, _]| (u16::from(*r) + u16::from(*g) * 2 + u16::from(*b)) / 4)
            .collect();
        Ok(json!({"digest":digest,"count":count,"width":image.width,"height":image.height,"pixels":pixels}))
    });
    let x = me.clone();
    r.register(on(read("bureau.look")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            id: u64,
            letters: bool,
            kinds: Vec<Kind>,
            words: Vec<String>,
            #[serde(default)]
            input: Input,
        }
        let a: Args = parse_args(args)?;
        x.look(a.id, a.letters, &Rules { kinds: a.kinds, words: a.words }, a.input)
    });
    // Headings found in the chosen files, and in how many of them.
    let x = me.clone();
    r.register(on(read("bureau.headings")), move |_, args| {
        let a: Many = parse_args(args)?;
        let papers = x.chosen(&a.ids)?;
        let mut found: Vec<(String, usize)> = Vec::new();
        for p in papers.iter().filter(|p| capability(p.format).tables) {
            let Ok(doc) = extract_batch(&p.path, &*x.native, false, &Silent, a.input.encoding) else { continue };
            for h in headings(&doc) {
                match found.iter_mut().find(|(n, _)| *n == h) {
                    Some((_, n)) => *n += 1,
                    None => found.push((h, 1)),
                }
            }
        }
        Ok(json!(found.iter().take(100).collect::<Vec<_>>()))
    });
    let x = me.clone();
    let app = handle.clone();
    r.register(on(write("bureau.draft")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Draft {
            ticket: u64,
        }
        let a: Draft = parse_args(args)?;
        let slot = lock(&x.batch);
        let batch = slot
            .as_ref()
            .filter(|b| b.ticket == a.ticket && b.files.errors.is_empty())
            .ok_or_else(|| AppError::invalid("취합 결과가 바뀌었습니다. 미리보기를 다시 누르세요."))?;
        let ai = app.state::<Arc<crate::ai::Ai>>();
        if ai.provider() != crate::ai::Provider::Local {
            return Err(AppError::invalid("설정에서 이 컴퓨터의 AI를 선택하세요."));
        }
        ai.prepare(
            "아래 집계로 한국어 보고서 초안을 쓰세요. 수치와 출처를 유지하고 빠진 값은 표시하세요.",
            &batch.draft,
            &[],
        )
    });
    let x = me.clone();
    r.register(on(read("bureau.review")), move |_, args| x.review(parse_args(args)?));
    let x = me.clone();
    r.register(on(write("bureau.folder")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Filter {
            name: String,
            date: String,
            project: String,
        }
        let a: Filter = parse_args(args)?;
        let Some(dir) = rfd::FileDialog::new().set_title("증빙 폴더 선택").pick_folder() else {
            return Ok(json!({"problems":[]}));
        };
        let mut paths = vec![];
        for e in std::fs::read_dir(dir).map_err(|e| ol_file::output::io(&e))? {
            let entry = e.map_err(|e| ol_file::output::io(&e))?;
            let name = ol_bureau::composed(&entry.file_name().to_string_lossy());
            if entry.file_type().is_ok_and(|t| t.is_file()) && ol_bureau::candidate(&name, &a.name, &a.date, &a.project)
            {
                paths.push(entry.path());
                if paths.len() > MOST_FILES {
                    return Err(AppError::invalid("검색 결과가 500개를 넘습니다. 조건을 좁히세요."));
                }
            }
        }
        if paths.is_empty() {
            return Err(AppError::invalid("조건에 맞는 증빙을 찾지 못했습니다."));
        }
        Ok(x.add(&paths))
    });
    let x = me.clone();
    r.register(on(write("bureau.run")), move |_, args| {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            ids: Vec<u64>,
            work: Work,
            #[serde(default)]
            input: Input,
        }
        let a: Args = parse_args(args)?;
        Ok(json!(x.run(&a.ids, a.work, a.input)?))
    });
    let x = me.clone();
    r.register(on(write("bureau.cancel")), move |_, args| {
        x.queue.cancel(parse_args::<JobId>(args)?.job)?;
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(write("bureau.retry")), move |_, args| Ok(json!(x.retry(parse_args::<JobId>(args)?.job)?)));
    let x = me.clone();
    r.register(on(write("bureau.clear")), move |_, args| {
        parse_args::<NoArgs>(args)?;
        x.queue.clear_finished();
        x.app.bus.publish("bureau.changed", None, Value::Null);
        Ok(Value::Null)
    });
    let x = me.clone();
    r.register(on(write("bureau.reveal")), move |_, args| {
        let id = parse_args::<JobId>(args)?.job;
        let path = lock(&x.made).get(&id).map(|(p, _)| p.clone()).filter(|p| p.exists());
        let path = path.ok_or_else(|| {
            AppError::new(ErrorCode::NotFound, "결과 파일을 찾지 못했습니다. 옮겼거나 삭제했을 수 있습니다.")
        })?;
        x.app.platform.reveal(&path)?;
        Ok(Value::Null)
    });
}

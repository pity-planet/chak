//! File tools: look at what was dropped, say what would happen, then do it without ever touching the originals.

pub mod images;
pub mod output;
pub mod pdf;
pub mod sniff;
pub mod subtitle;

use images::{Edit, Encode, ImageFormat, Picture};
use ol_core::media::{AvInfo, AvJob, AvTarget, NativeMedia, Progress};
use ol_core::{AppError, AppResult};
use ol_jobs::Finish;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sniff::{Group, Kind};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use subtitle::TextFormat;

pub const MAX_INPUTS: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    #[serde(skip)]
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub mime: &'static str,
    pub group: Group,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtraTarget {
    Flac,
    Mp3,
    Webm,
}
fn default_quality() -> u8 {
    82
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Action {
    ConvertImage {
        format: ImageFormat,
        #[serde(default = "default_quality")]
        quality: u8,
        #[serde(default)]
        keep_metadata: bool,
    },
    ConvertPicture {
        format: ImageFormat,
        #[serde(default = "default_quality")]
        quality: u8,
        #[serde(default)]
        keep_metadata: bool,
        #[serde(default)]
        options: images::Options,
    },
    CompressImage {
        #[serde(default = "default_quality")]
        quality: u8,
        max_side: u32,
    },
    ExportMedia {
        target: ExtraTarget,
    },
    DocumentText,
    DocumentPdf,
    EditText {
        text: String,
    },
    EditSubtitle {
        cues: Vec<ol_core::media::Cue>,
        format: TextFormat,
    },
    EditImage {
        edit: Edit,
        #[serde(default)]
        options: images::Options,
        #[serde(default)]
        keep_metadata: bool,
    },
    Upscale {
        factor: u32,
    },
    ImagesToPdf,
    PdfToImages {
        format: ImageFormat,
        /// Longer side of each page in pixels.
        max_side: u32,
    },
    PdfSplit {
        ranges: String,
    },
    PdfMerge,
    Compress {
        #[serde(default = "default_quality")]
        quality: u8,
    },
    Zip,
    ConvertMedia {
        target: AvTarget,
    },
    TrimMedia {
        start: f64,
        end: f64,
    },
    Transcribe {
        locale: String,
        format: TextFormat,
    },
    ConvertSubtitle {
        format: TextFormat,
    },
}

/// Looks at dropped paths. Folders contribute the files directly inside them; the same file counts once.
pub fn inspect(paths: &[PathBuf]) -> (Vec<Input>, Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    let mut inputs = Vec::new();
    let mut problems = Vec::new();
    let mut queue = Vec::new();
    for p in paths {
        if p.is_dir() && !p.is_symlink() {
            let mut inside = Vec::new();
            let Ok(entries) = std::fs::read_dir(p) else {
                problems.push("폴더를 읽을 수 없습니다.".into());
                continue;
            };
            for entry in entries {
                match entry {
                    Ok(e) if e.file_name().to_string_lossy().starts_with('.') => {}
                    Ok(e) if e.file_type().is_ok_and(|t| t.is_dir()) => {
                        problems.push(format!("하위 폴더 제외: {}", e.file_name().to_string_lossy()))
                    }
                    Ok(e) => inside.push(e.path()),
                    Err(_) => problems.push("폴더 항목을 읽지 못했습니다.".into()),
                }
            }
            inside.sort();
            queue.extend(inside);
        } else {
            queue.push(p.clone());
        }
    }
    for p in queue {
        if inputs.len() >= MAX_INPUTS {
            problems.push(format!("한 번에 {MAX_INPUTS}개까지만 추가할 수 있습니다."));
            break;
        }
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match sniff::inspect_file(&p) {
            Ok((kind, bytes, mime)) => {
                if seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())) {
                    inputs.push(Input { path: p, name, kind, mime, group: kind.group(), bytes });
                }
            }
            Err(e) => problems.push(format!("{name}: {}", e.message)),
        }
    }
    (inputs, problems)
}

pub fn read_text(i: &Input) -> AppResult<String> {
    if i.kind != Kind::Text || i.bytes > 20 << 20 {
        return Err(AppError::invalid("20MB 이하의 UTF-8 텍스트 파일만 열 수 있습니다."));
    }
    let mut text = String::new();
    std::fs::File::open(&i.path)
        .and_then(|file| file.take((20 << 20) + 1).read_to_string(&mut text))
        .map_err(|_| AppError::invalid("UTF-8 텍스트 파일이 아니어서 읽을 수 없습니다."))?;
    if text.len() > 20 << 20 {
        return Err(AppError::invalid("20MB 이하의 텍스트 파일만 열 수 있습니다."));
    }
    Ok(text)
}
fn stem(i: &Input) -> String {
    i.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// Names the results will get, unless something with that name appears meanwhile.
    pub outputs: Vec<String>,
    pub notes: Vec<String>,
    pub local: bool,
    pub cost: u32,
    pub decoders: Vec<String>,
    pub encoders: Vec<String>,
}

fn only(inputs: &[Input], ok: impl Fn(&Input) -> bool, what: &str) -> AppResult<()> {
    if inputs.is_empty() || !inputs.iter().all(ok) {
        return Err(AppError::invalid(format!("{what}만 추가하세요.")));
    }
    Ok(())
}

/// Checks that the action fits and says what will be made. Writes nothing.
pub fn plan(inputs: &[Input], action: &Action, native: &dyn NativeMedia) -> AppResult<Plan> {
    let images = |i: &Input| i.group == Group::Image;
    let pdfs = |i: &Input| i.kind == Kind::Pdf;
    let media = |i: &Input| i.group == Group::Media;
    let named =
        |suffix: &str, ext: &str| inputs.iter().map(|i| format!("{}{suffix}.{ext}", stem(i))).collect::<Vec<_>>();
    let mut notes = vec![
        "이 컴퓨터 안에서만 처리하며 무료입니다.".to_owned(),
        "원본은 바꾸지 않고 같은 폴더에 새 파일을 만듭니다.".to_owned(),
    ];
    let outputs = match action {
        Action::ExportMedia { target } => {
            match target {
                ExtraTarget::Mp3 => return Err(AppError::unsupported("MP3로는 저장할 수 없습니다. M4A를 선택하세요.")),
                ExtraTarget::Webm => {
                    return Err(AppError::unsupported("WebM으로는 저장할 수 없습니다. MP4를 선택하세요."))
                }
                ExtraTarget::Flac if !native.flac_supported() => {
                    return Err(AppError::unsupported("이 컴퓨터에서는 FLAC을 만들 수 없습니다."))
                }
                _ => {}
            }
            only(inputs, media, "영상이나 오디오 파일")?;
            for i in inputs {
                fits(&native.av_info(&i.path)?, AvTarget::Wav)?;
            }
            notes.push("CD 음질로 저장합니다.".into());
            named("", "flac")
        }
        Action::DocumentPdf | Action::DocumentText => {
            only(inputs, |i| matches!(i.kind, Kind::Text | Kind::Zip | Kind::Pdf | Kind::Other), "문서")?;
            if matches!(action, Action::DocumentPdf) {
                if !native.text_pdf_supported() {
                    return Err(AppError::unsupported("이 컴퓨터에서는 텍스트를 PDF로 만들 수 없습니다."));
                }
                notes.push("서식과 이미지는 빼고 본문과 표의 글만 PDF로 만듭니다.".into());
                named("-본문", "pdf")
            } else {
                named("-본문", "txt")
            }
        }
        Action::EditSubtitle { format, cues } => {
            only(inputs, |i| inputs.len() == 1 && i.kind == Kind::Text, "자막 파일 하나")?;
            if subtitle::tidy(cues)?.is_empty() {
                return Err(AppError::invalid("자막을 입력하세요."));
            }
            named("-편집", format.ext())
        }
        Action::EditText { text } => {
            only(inputs, |i| inputs.len() == 1 && i.kind == Kind::Text, "텍스트 파일 하나")?;
            if text.trim().is_empty() || text.len() > 20 << 20 {
                return Err(AppError::invalid("20MB 이하로 입력하세요."));
            }
            named("-편집", "txt")
        }
        Action::ConvertPicture { format, keep_metadata, .. } | Action::ConvertImage { format, keep_metadata, .. } => {
            only(inputs, images, "이미지")?;
            if *format == ImageFormat::Jpeg
                && !matches!(
                    action,
                    Action::ConvertPicture { options: images::Options { background: Some(_), .. }, .. }
                )
            {
                notes.push("JPEG는 투명한 부분을 저장할 수 없어 흰색으로 채웁니다.".into());
            }
            if inputs.iter().any(|i| i.kind == Kind::Heic) {
                notes.push("HEIC와 AVIF의 촬영 정보와 색 정보는 유지되지 않습니다.".into());
            }
            if *format == ImageFormat::Webp {
                notes.push("촬영 정보를 유지하면 품질 설정이 적용되지 않고 파일이 커집니다.".into());
            } else if !keep_metadata {
                notes.push("촬영 위치 같은 정보는 삭제하고 저장합니다.".into());
            }
            if inputs.iter().any(|i| i.kind == Kind::Gif) {
                notes.push("움직이는 GIF는 첫 장면만 저장합니다.".into());
            }
            named("", format.ext())
        }
        Action::EditImage { .. } => {
            only(inputs, images, "이미지")?;
            named("-편집", "png")
        }
        Action::Upscale { factor } => {
            only(inputs, images, "이미지")?;
            notes.push("크기만 커지며 더 선명해지지는 않습니다.".into());
            named(&format!("-{factor}배"), "png")
        }
        Action::ImagesToPdf => {
            only(inputs, images, "이미지")?;
            vec![format!("{}.pdf", stem(&inputs[0]))]
        }
        Action::PdfToImages { format, .. } => {
            only(inputs, pdfs, "PDF")?;
            let mut v = Vec::new();
            for i in inputs {
                let n = native.pdf_pages(&i.path)?;
                v.extend((1..=n.min(500)).map(|p| format!("{}-{p}쪽.{}", stem(i), format.ext())));
            }
            v
        }
        Action::PdfSplit { ranges } => {
            only(inputs, pdfs, "PDF")?;
            let mut v = Vec::new();
            for i in inputs {
                let pages = u32::try_from(pdf::open(&i.path)?.get_pages().len()).unwrap_or(u32::MAX);
                v.extend(pdf::parse_ranges(ranges, pages)?.iter().map(|r| range_name(&stem(i), *r)));
            }
            v
        }
        Action::PdfMerge => {
            only(inputs, pdfs, "PDF")?;
            if inputs.len() < 2 {
                return Err(AppError::invalid("PDF를 두 개 이상 추가하세요."));
            }
            notes.push("책갈피와 입력 양식은 합친 문서에 포함되지 않습니다.".into());
            vec![format!("{}-합침.pdf", stem(&inputs[0]))]
        }
        Action::CompressImage { max_side, .. } if *max_side == 0 || !inputs.iter().all(images) => {
            return Err(AppError::invalid("이미지의 최대 길이를 1 이상으로 입력하세요."))
        }
        Action::CompressImage { .. } | Action::Compress { .. } => {
            only(inputs, |i| images(i) || pdfs(i) || i.kind == Kind::Mp4, "이미지, PDF, MP4 영상")?;
            notes.push("용량이 줄지 않으면 파일을 만들지 않습니다.".into());
            inputs
                .iter()
                .map(|i| match i.group {
                    Group::Image => format!("{}-압축.{}", stem(i), compressed_format(i.kind).ext()),
                    Group::Pdf => format!("{}-압축.pdf", stem(i)),
                    _ => format!("{}-압축.mp4", stem(i)),
                })
                .collect()
        }
        Action::Zip => {
            if inputs.is_empty() {
                return Err(AppError::invalid("파일을 추가하세요."));
            }
            vec![format!("{}.zip", if inputs.len() == 1 { stem(&inputs[0]) } else { "묶음".into() })]
        }
        Action::ConvertMedia { target } => {
            only(inputs, media, "영상이나 오디오 파일")?;
            for i in inputs {
                fits(&native.av_info(&i.path)?, *target)?;
            }
            named(if *target == AvTarget::Mp4Small { "-작게" } else { "" }, target_ext(*target))
        }
        Action::TrimMedia { start, end } => {
            only(inputs, media, "영상이나 오디오 파일")?;
            for i in inputs {
                let info = native.av_info(&i.path)?;
                if !(start.is_finite()
                    && end.is_finite()
                    && *start >= 0.0
                    && end > start
                    && *end <= info.seconds + 0.05)
                {
                    return Err(AppError::invalid(format!("구간은 0초에서 {:.1}초 사이여야 합니다.", info.seconds)));
                }
            }
            let ext = |i: &Input| {
                native.av_info(&i.path).ok().map_or("m4a", |a| if a.video.is_some() { "mp4" } else { "m4a" })
            };
            inputs.iter().map(|i| format!("{}-자름.{}", stem(i), ext(i))).collect()
        }
        Action::Transcribe { format, .. } => {
            only(inputs, media, "영상이나 오디오 파일")?;
            for i in inputs {
                if !native.av_info(&i.path)?.has_audio {
                    return Err(AppError::invalid("소리가 없는 파일입니다."));
                }
            }
            notes.push("이 컴퓨터 안에서만 처리하고, 밖으로 보내지 않습니다.".into());
            named("", format.ext())
        }
        Action::ConvertSubtitle { format } => {
            only(inputs, |i| i.kind == Kind::Text, "자막 파일")?;
            named("", format.ext())
        }
    };
    if outputs.iter().any(|s| s.ends_with(".heic")) && !native.heic_supported() {
        return Err(AppError::unsupported("이 컴퓨터에서는 HEIC를 만들 수 없습니다."));
    }
    let decoders = inputs
        .iter()
        .map(|i| {
            format!(
                "{} · {}",
                i.mime,
                match (action, i.group) {
                    (Action::Zip, _) => "원본 바이트",
                    (Action::DocumentText | Action::DocumentPdf, _) => "Bureau",
                    (_, Group::Image) if i.kind != Kind::Heic => "image",
                    (_, Group::Image) => "ImageIO",
                    (_, Group::Media) if cfg!(target_os = "macos") => "AVFoundation",
                    (_, Group::Media) => "시스템 미디어",
                    (Action::PdfToImages { .. }, Group::Pdf) if cfg!(target_os = "macos") => "Core Graphics PDF",
                    (Action::PdfToImages { .. }, Group::Pdf) => "시스템 PDF",
                    (_, Group::Pdf) => "lopdf",
                    _ => "UTF-8",
                }
            )
        })
        .collect();
    let encoders = outputs
        .iter()
        .map(|s| {
            match s.rsplit('.').next().unwrap_or_default() {
                "heic" => "ImageIO HEIC",
                "flac" => "AudioToolbox FLAC",
                "wav" => "PCM WAV",
                "mp4" if cfg!(target_os = "macos") => "AVFoundation MP4 (시스템 프리셋)",
                "mp4" => "시스템 MP4",
                "m4a" => "AAC M4A",
                "jpg" => "image JPEG",
                "png" => "image PNG",
                "webp" => "libwebp / image WebP",
                "pdf" if matches!(action, Action::DocumentPdf) => "CoreText PDF",
                "pdf" => "lopdf",
                "zip" => "ZIP",
                _ => "UTF-8",
            }
            .to_string()
        })
        .collect();
    Ok(Plan { outputs, notes, local: true, cost: 0, decoders, encoders })
}

fn range_name(stem: &str, (a, b): (u32, u32)) -> String {
    if a == b {
        format!("{stem}-{a}쪽.pdf")
    } else {
        format!("{stem}-{a}~{b}쪽.pdf")
    }
}

fn target_ext(t: AvTarget) -> &'static str {
    match t {
        AvTarget::Mp4 | AvTarget::Mp4Small => "mp4",
        AvTarget::M4a => "m4a",
        AvTarget::Wav => "wav",
    }
}

fn fits(info: &AvInfo, t: AvTarget) -> AppResult<()> {
    match t {
        AvTarget::Mp4 | AvTarget::Mp4Small if info.video.is_none() => {
            Err(AppError::invalid("영상이 없는 파일은 MP4로 바꿀 수 없습니다."))
        }
        AvTarget::M4a | AvTarget::Wav if !info.has_audio => Err(AppError::invalid("소리가 없는 파일입니다.")),
        _ => Ok(()),
    }
}

/// Lossless originals become WebP, which keeps transparency; photos stay JPEG.
fn compressed_format(k: Kind) -> ImageFormat {
    if matches!(k, Kind::Jpeg | Kind::Heic) {
        ImageFormat::Jpeg
    } else {
        ImageFormat::Webp
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    pub name: String,
    #[serde(skip)]
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
    pub size: Option<(u32, u32)>,
}

fn made(path: PathBuf, size: Option<(u32, u32)>) -> AppResult<Made> {
    Ok(Made {
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        bytes: path.metadata().map_err(|e| output::io(&e))?.len(),
        sha256: output::sha256(&path)?,
        size,
        path,
    })
}

pub type Reader = fn(&Path, &dyn NativeMedia, &dyn Progress) -> AppResult<String>;
struct Bench<'a> {
    reader: Reader,
    dir: PathBuf,
    native: &'a dyn NativeMedia,
    progress: &'a dyn Progress,
    /// A result has to be smaller than this, or it never gets a name.
    below: Option<u64>,
}

/// Shows the share of one step inside the whole job.
struct Part<'a> {
    whole: &'a dyn Progress,
    from: f64,
    width: f64,
}
impl Progress for Part<'_> {
    fn report(&self, done: f64) {
        self.whole.report(self.from + done.clamp(0.0, 1.0) * self.width);
    }
    fn cancelled(&self) -> bool {
        self.whole.cancelled()
    }
}

impl Bench<'_> {
    fn small_enough(&self, t: &tempfile::NamedTempFile) -> AppResult<()> {
        let bytes = t.as_file().metadata().map_err(|e| output::io(&e))?.len();
        if self.below.is_some_and(|b| bytes >= b) {
            return Err(AppError::invalid("더 줄일 수 없어 파일을 만들지 않았습니다."));
        }
        Ok(())
    }

    fn save_image(&self, p: &Picture, how: Encode, name: &str) -> AppResult<Made> {
        let mut t = output::temp_in(&self.dir, how.format.ext())?;

        let size = (p.image.width(), p.image.height());
        if how.format == ImageFormat::Heic {
            let mut png = output::temp_in(&self.dir, "png")?;
            images::encode(p, Encode { format: ImageFormat::Png, ..how }, png.as_file_mut())?;
            self.native.encode_heic(png.path(), t.path(), how.quality)?;
            let back = self.native.decode_image(t.path())?;
            if sniff::of_file(t.path())?.0 != Kind::Heic || (back.width, back.height) != size {
                return Err(AppError::internal("HEIC 파일을 제대로 저장하지 못했습니다. 다시 시도하세요."));
            }
        } else {
            let mut writer = std::io::BufWriter::new(t.as_file_mut());
            images::encode(p, how, &mut writer)?;
            writer.flush().map_err(|e| output::io(&e))?;
            drop(writer);
            images::verify(t.path(), how.format, size)?;
        }
        self.progress.check()?;
        self.small_enough(&t)?;
        made(output::keep(t, &self.dir, name, how.format.ext())?, Some(size))
    }

    fn save_pdf(&self, mut doc: lopdf::Document, pages: usize, name: &str) -> AppResult<Made> {
        let mut t = output::temp_in(&self.dir, "pdf")?;
        doc.save_to(&mut std::io::BufWriter::new(t.as_file_mut())).map_err(|e| output::io(&e))?;
        if pdf::open(t.path())?.get_pages().len() != pages {
            return Err(AppError::internal("PDF를 제대로 저장하지 못했습니다. 다시 시도하세요."));
        }
        self.progress.check()?;
        self.small_enough(&t)?;
        made(output::keep(t, &self.dir, name, "pdf")?, None)
    }

    fn save_text(&self, text: &str, name: &str, ext: &str) -> AppResult<Made> {
        let mut t = output::temp_in(&self.dir, ext)?;
        t.write_all(text.as_bytes()).map_err(|e| output::io(&e))?;
        let saved = std::fs::read_to_string(t.path()).map_err(|e| output::io(&e))?;
        if saved != text || saved.trim().is_empty() || (ext != "txt" && subtitle::parse(&saved)?.is_empty()) {
            return Err(AppError::internal("텍스트를 제대로 저장하지 못했습니다. 다시 시도하세요."));
        }
        self.progress.check()?;
        made(output::keep(t, &self.dir, name, ext)?, None)
    }

    fn save_media(&self, i: &Input, job: &AvJob, flac: bool, name: &str, p: &dyn Progress) -> AppResult<Made> {
        let ext = if flac { "flac" } else { target_ext(job.target) };
        // The engine wants a path that does not exist yet, so it writes inside a private folder of its own.
        let room =
            tempfile::Builder::new().prefix(".operating-layer-").tempdir_in(&self.dir).map_err(|e| output::io(&e))?;
        let raw = room.path().join(format!("out.{ext}"));
        if flac {
            self.native.export_flac(&i.path, &raw, p)?;
            if sniff::of_file(&raw)?.0 != Kind::Flac {
                return Err(AppError::internal("FLAC 파일을 제대로 저장하지 못했습니다. 다시 시도하세요."));
            }
        } else {
            self.native.av_export(&i.path, &raw, job, p)?;
        }
        let info = self.native.av_info(&raw)?;
        let wanted = match job.range {
            Some((a, b)) => b - a,
            None => self.native.av_info(&i.path)?.seconds,
        };
        if (flac && !info.has_audio) || (info.seconds - wanted).abs() > 1.0_f64.max(wanted * 0.02) {
            return Err(AppError::internal("파일을 제대로 저장하지 못했습니다. 다시 시도하세요."));
        }
        p.check()?;
        let mut t = output::temp_in(&self.dir, ext)?;
        let mut from = std::fs::File::open(&raw).map_err(|e| output::io(&e))?;
        std::io::copy(&mut from, t.as_file_mut()).map_err(|e| output::io(&e))?;
        self.small_enough(&t)?;
        made(output::keep(t, &self.dir, name, ext)?, info.video)
    }

    fn picture(&self, i: &Input) -> AppResult<Picture> {
        images::load(&i.path, i.kind, self.native)
    }

    fn one(&self, i: &Input, action: &Action, p: &dyn Progress) -> AppResult<Vec<Made>> {
        let stem = stem(i);
        let png = Encode { format: ImageFormat::Png, quality: 100, keep_metadata: false };
        Ok(match action {
            Action::ConvertImage { format, quality, keep_metadata } => {
                let how = Encode { format: *format, quality: *quality, keep_metadata: *keep_metadata };
                vec![self.save_image(&self.picture(i)?, how, &stem)?]
            }
            Action::DocumentPdf => {
                let text = (self.reader)(&i.path, self.native, p)?;
                if text.trim().is_empty() {
                    return Err(AppError::invalid("문서에 저장할 글이 없습니다."));
                }
                let t = output::temp_in(&self.dir, "pdf")?;
                let pages = self.native.text_pdf(&text, t.path(), p)?;
                if pages == 0 || self.native.pdf_pages(t.path())? != pages {
                    return Err(AppError::internal("PDF를 제대로 저장하지 못했습니다. 다시 시도하세요."));
                }
                p.check()?;
                vec![made(output::keep(t, &self.dir, &format!("{stem}-본문"), "pdf")?, None)?]
            }
            Action::DocumentText => {
                vec![self.save_text(&(self.reader)(&i.path, self.native, p)?, &format!("{stem}-본문"), "txt")?]
            }
            Action::ExportMedia { target: ExtraTarget::Flac } => {
                vec![self.save_media(i, &AvJob { target: AvTarget::Wav, range: None }, true, &stem, p)?]
            }
            Action::ExportMedia { .. } => {
                return Err(AppError::invalid("이 컴퓨터에서는 이 형식으로 저장할 수 없습니다."))
            }
            Action::EditText { text } => vec![self.save_text(text, &format!("{stem}-편집"), "txt")?],
            Action::EditSubtitle { cues, format } => {
                vec![self.save_text(&subtitle::write(cues, *format)?, &format!("{stem}-편집"), format.ext())?]
            }
            Action::ConvertPicture { format, quality, keep_metadata, options } => vec![self.save_image(
                &options.apply(self.picture(i)?),
                Encode { format: *format, quality: *quality, keep_metadata: *keep_metadata },
                &stem,
            )?],
            Action::EditImage { edit, options, keep_metadata } => {
                vec![self.save_image(
                    &options.apply(images::edit(self.picture(i)?, edit)?),
                    Encode { keep_metadata: *keep_metadata, ..png },
                    &format!("{stem}-편집"),
                )?]
            }
            Action::Upscale { factor } => {
                let big = images::upscale(self.picture(i)?, *factor)?;
                p.check()?;
                vec![self.save_image(&big, png, &format!("{stem}-{factor}배"))?]
            }
            Action::PdfToImages { format, max_side } => {
                pdf::open(&i.path)?;
                let n = self.native.pdf_pages(&i.path)?.min(500);
                let mut out = Vec::new();
                for page in 0..n {
                    p.check()?;
                    let b = self.native.render_pdf_page(&i.path, page, (*max_side).clamp(200, 8000))?;
                    let image = image::RgbaImage::from_raw(b.width, b.height, b.rgba)
                        .ok_or_else(|| AppError::internal("쪽을 그리지 못했습니다."))?;
                    // Pages are drawn on white, so there is no transparency to keep.
                    let image = image::DynamicImage::ImageRgba8(image).to_rgb8().into();
                    let how = Encode { format: *format, quality: 90, keep_metadata: false };
                    out.push(self.save_image(
                        &Picture { image, icc: None, exif: None },
                        how,
                        &format!("{stem}-{}쪽", page + 1),
                    )?);
                    p.report(f64::from(page + 1) / f64::from(n));
                }
                out
            }
            Action::PdfSplit { ranges } => {
                let doc = pdf::open(&i.path)?;
                let pages = u32::try_from(doc.get_pages().len()).unwrap_or(u32::MAX);
                let mut out = Vec::new();
                for r in pdf::parse_ranges(ranges, pages)? {
                    p.check()?;
                    let name = range_name(&stem, r);
                    out.push(self.save_pdf(
                        pdf::extract(&doc, r),
                        (r.1 - r.0 + 1) as usize,
                        name.trim_end_matches(".pdf"),
                    )?);
                }
                out
            }
            Action::CompressImage { quality, max_side } => {
                vec![self.compress(i, *quality, Some(*max_side), &stem, p)?]
            }
            Action::Compress { quality } => vec![self.compress(i, *quality, None, &stem, p)?],
            Action::ConvertMedia { target } => {
                let suffix = if *target == AvTarget::Mp4Small { "-작게" } else { "" };
                vec![self.save_media(
                    i,
                    &AvJob { target: *target, range: None },
                    false,
                    &format!("{stem}{suffix}"),
                    p,
                )?]
            }
            Action::TrimMedia { start, end } => {
                let target = if self.native.av_info(&i.path)?.video.is_some() { AvTarget::Mp4 } else { AvTarget::M4a };
                vec![self.save_media(
                    i,
                    &AvJob { target, range: Some((*start, *end)) },
                    false,
                    &format!("{stem}-자름"),
                    p,
                )?]
            }
            Action::Transcribe { locale, format } => {
                let cues = self.native.transcribe(&i.path, locale, p)?;
                if cues.is_empty() {
                    return Err(AppError::invalid("알아들을 수 있는 말을 찾지 못했습니다."));
                }
                p.check()?;
                vec![self.save_text(&subtitle::write(&cues, *format)?, &stem, format.ext())?]
            }
            Action::ConvertSubtitle { format } => {
                let text = read_text(i)?;
                vec![self.save_text(&subtitle::write(&subtitle::parse(&text)?, *format)?, &stem, format.ext())?]
            }
            Action::ImagesToPdf | Action::PdfMerge | Action::Zip => Vec::new(),
        })
    }

    fn compress(&self, i: &Input, quality: u8, max_side: Option<u32>, stem: &str, p: &dyn Progress) -> AppResult<Made> {
        let name = format!("{stem}-압축");
        let bench = Bench {
            reader: self.reader,
            dir: self.dir.clone(),
            native: self.native,
            progress: self.progress,
            below: Some(i.bytes),
        };
        match i.group {
            Group::Image => {
                let how = Encode { format: compressed_format(i.kind), quality, keep_metadata: false };
                let mut pic = self.picture(i)?;
                pic.icc = None;
                if let Some(n) = max_side.filter(|&n| n > 0 && n < pic.image.width().max(pic.image.height())) {
                    pic.image = pic.image.resize(n, n, image::imageops::FilterType::Lanczos3);
                }
                bench.save_image(&pic, how, &name)
            }
            Group::Pdf => {
                let mut doc = pdf::open(&i.path)?;
                let pages = doc.get_pages().len();
                pdf::shrink(&mut doc, quality.min(80), 2000);
                bench.save_pdf(doc, pages, &name)
            }
            _ => bench.save_media(i, &AvJob { target: AvTarget::Mp4Small, range: None }, false, &name, p),
        }
    }

    /// Actions that turn all inputs into one file.
    fn together(&self, inputs: &[Input], action: &Action) -> AppResult<Made> {
        let share = |n: usize| self.progress.report((n + 1) as f64 / inputs.len() as f64 * 0.9);
        match action {
            Action::ImagesToPdf => {
                let mut pages = Vec::new();
                for (n, i) in inputs.iter().enumerate() {
                    self.progress.check()?;
                    let p = self.picture(i)?;
                    let mut jpeg = Vec::new();
                    images::encode(
                        &Picture { icc: None, exif: None, ..p },
                        Encode { format: ImageFormat::Jpeg, quality: 92, keep_metadata: false },
                        &mut jpeg,
                    )?;
                    let size = image::ImageReader::with_format(std::io::Cursor::new(&jpeg), image::ImageFormat::Jpeg)
                        .into_dimensions()
                        .map_err(|_| AppError::internal("이미지를 저장하지 못했습니다."))?;
                    pages.push((jpeg, size.0, size.1));
                    share(n);
                }
                self.save_pdf(pdf::from_jpegs(&pages), pages.len(), &stem(&inputs[0]))
            }
            Action::PdfMerge => {
                let mut docs = Vec::new();
                for (n, i) in inputs.iter().enumerate() {
                    self.progress.check()?;
                    docs.push(pdf::open(&i.path)?);
                    share(n);
                }
                let pages = docs.iter().map(|d| d.get_pages().len()).sum();
                self.save_pdf(pdf::merge(docs)?, pages, &format!("{}-합침", stem(&inputs[0])))
            }
            _ => self.zip(inputs),
        }
    }

    fn zip(&self, inputs: &[Input]) -> AppResult<Made> {
        let failed = |_| AppError::internal("압축 파일을 만들지 못했습니다.");
        let mut t = output::temp_in(&self.dir, "zip")?;
        let mut used = std::collections::HashSet::new();
        {
            let mut w = zip::ZipWriter::new(std::io::BufWriter::new(t.as_file_mut()));
            for (n, i) in inputs.iter().enumerate() {
                let (base, ext) =
                    (stem(i), i.path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
                let mut name = i.name.clone();
                let mut count = 2;
                // Names differing only in case collide when unpacked on most systems.
                while !used.insert(name.to_lowercase()) {
                    name = format!("{base} {count}{ext}");
                    count += 1;
                }
                let options = zip::write::SimpleFileOptions::default().large_file(i.bytes >= u64::from(u32::MAX));
                w.start_file(&name, options).map_err(failed)?;
                let mut f = std::fs::File::open(&i.path).map_err(|e| output::io(&e))?;
                let mut buf = vec![0u8; 256 * 1024];
                loop {
                    self.progress.check()?;
                    let got = f.read(&mut buf).map_err(|e| output::io(&e))?;
                    if got == 0 {
                        break;
                    }
                    w.write_all(&buf[..got]).map_err(|e| output::io(&e))?;
                }
                self.progress.report((n + 1) as f64 / inputs.len() as f64 * 0.8);
            }
            w.finish().map_err(failed)?.flush().map_err(|e| output::io(&e))?;
        }
        // Reading every entry to its end also checks its stored checksum.
        let mut back =
            zip::ZipArchive::new(std::fs::File::open(t.path()).map_err(|e| output::io(&e))?).map_err(failed)?;
        for (n, i) in inputs.iter().enumerate() {
            let mut e = back.by_index(n).map_err(failed)?;
            if std::io::copy(&mut e, &mut std::io::sink()).map_err(|e| output::io(&e))? != i.bytes {
                return Err(AppError::internal("압축 파일을 제대로 만들지 못했습니다. 다시 시도하세요."));
            }
        }
        let name = if inputs.len() == 1 { stem(&inputs[0]) } else { "묶음".into() };
        made(output::keep(t, &self.dir, &name, "zip")?, None)
    }
}

pub struct Outcome {
    pub made: Vec<Made>,
    pub finish: Finish,
}

/// Does the work. Results go next to the first input, or into `dir`.
pub fn run(
    inputs: &[Input],
    action: &Action,
    dir: Option<&Path>,
    native: &dyn NativeMedia,
    progress: &dyn Progress,
) -> AppResult<Outcome> {
    run_with(inputs, action, dir, native, progress, |_, _, _| Err(AppError::invalid("이 문서를 읽을 수 없습니다.")))
}
pub fn run_with(
    inputs: &[Input],
    action: &Action,
    dir: Option<&Path>,
    native: &dyn NativeMedia,
    progress: &dyn Progress,
    reader: Reader,
) -> AppResult<Outcome> {
    let first = inputs.first().ok_or_else(|| AppError::invalid("파일을 추가하세요."))?;
    let dir =
        dir.or(first.path.parent()).ok_or_else(|| AppError::invalid("저장할 폴더를 찾지 못했습니다."))?.to_owned();
    progress.check()?;
    progress.step("원본 확인");
    let before: Vec<String> = inputs.iter().map(|i| output::fingerprint(&i.path)).collect::<AppResult<_>>()?;
    progress.check()?;
    let bench = Bench { reader, dir, native, progress, below: None };
    progress.step("변환");
    let mut all = Vec::new();
    let mut failures = Vec::new();
    if matches!(action, Action::ImagesToPdf | Action::PdfMerge | Action::Zip) {
        all.push(bench.together(inputs, action)?);
    } else {
        let width = 1.0 / inputs.len() as f64;
        for (n, i) in inputs.iter().enumerate() {
            progress.check()?;
            let part = Part { whole: progress, from: n as f64 * width, width };
            match bench.one(i, action, &part) {
                Ok(m) => all.extend(m),
                Err(e) if e.code == ol_core::ErrorCode::Cancelled => return Err(e),
                Err(e) => failures.push((i.name.clone(), e)),
            }
            part.report(1.0);
        }
    }
    progress.step("원본이 그대로인지 확인");
    let mut unchanged = true;
    for (i, sum) in inputs.iter().zip(&before) {
        if output::fingerprint(&i.path).as_ref().ok() != Some(sum) {
            unchanged = false;
            failures.push((
                i.name.clone(),
                AppError::internal("작업하는 동안 원본이 바뀌었습니다. 결과 파일을 확인하세요."),
            ));
        }
    }
    if all.is_empty() {
        if let Some((_, e)) = failures.into_iter().next() {
            return Err(e);
        }
        return Err(AppError::internal("만들어진 파일이 없습니다."));
    }
    progress.step("마무리");
    let value = json!({
        "made": all,
        "inputBytes": inputs.iter().map(|i| i.bytes).sum::<u64>(),
        "outputBytes": all.iter().map(|m| m.bytes).sum::<u64>(),
        "failures": failures.iter().map(|(n, e)| json!({ "name": n, "message": e.message })).collect::<Vec<_>>(),
        "sourcesUnchanged": unchanged,
    });
    let finish = if unchanged && failures.is_empty() { Finish::Done(value) } else { Finish::Partial(value) };
    Ok(Outcome { made: all, finish })
}

#[cfg(test)]
mod tests;

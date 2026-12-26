use crate::media_logic::{check, fit, video};
use ol_core::{media::*, AppError, AppResult, ErrorCode};
use std::{path::Path, thread, time::Duration};
use windows::{
    core::{Error, HSTRING},
    Data::Pdf::*,
    Foundation::*,
    Graphics::Imaging::*,
    Media::{Core::MediaSource, MediaProperties::*, Transcoding::MediaTranscoder},
    Storage::{Streams::*, *},
    Win32::System::WinRT::*,
};

pub struct WinMedia;

pub(crate) struct Failure(pub(crate) AppError);
pub(crate) type Result<T> = std::result::Result<T, Failure>;
impl From<AppError> for Failure {
    fn from(e: AppError) -> Self {
        Self(e)
    }
}
impl From<Error> for Failure {
    fn from(_: Error) -> Self {
        Self(AppError::internal("파일을 변환하지 못했습니다."))
    }
}

pub(crate) struct Apartment;
impl Apartment {
    pub fn enter() -> Result<Self> {
        // SAFETY: Called on a fresh worker thread and balanced by Drop on that thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: This worker successfully initialized WinRT before constructing the guard.
        unsafe { RoUninitialize() }
    }
}

pub(crate) fn run<T: Send>(work: impl FnOnce() -> Result<T> + Send) -> AppResult<T> {
    let failed = || AppError::internal("파일을 변환하지 못했습니다.");
    thread::scope(|s| {
        thread::Builder::new()
            .spawn_scoped(s, || {
                let _apt = Apartment::enter()?;
                work()
            })
            .map_err(|_| failed())?
            .join()
            .map_err(|_| failed())?
            .map_err(|e| e.0)
    })
}

fn file(path: &Path) -> Result<StorageFile> {
    Ok(StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?)
}

// Windows.Graphics.Imaging uses the installed WIC decoders.
fn decode(stream: &IRandomAccessStream) -> Result<Bitmap> {
    let d = BitmapDecoder::CreateAsync(stream)?.join()?;
    let (width, height) = (d.OrientedPixelWidth()?, d.OrientedPixelHeight()?);
    check(width, height)?;
    let bytes = d
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &BitmapTransform::new()?,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )?
        .join()?
        .DetachPixelData()?;
    if bytes.len() != width as usize * height as usize * 4 {
        return Err(AppError::invalid("이미지를 읽지 못했습니다.").into());
    }
    Ok(Bitmap { width, height, rgba: bytes.to_vec() })
}

fn pdf(path: &Path) -> Result<PdfDocument> {
    let denied = || Failure(AppError::new(ErrorCode::SecurityDenied, "암호로 보호된 PDF는 사용할 수 없습니다."));
    let doc =
        PdfDocument::LoadFromFileAsync(&file(path)?).and_then(|op| op.join()).map_err(|e| match e.code().0 as u32 {
            0x8007052b | 0x80070056 => denied(),
            _ => e.into(),
        })?;
    if doc.IsPasswordProtected()? {
        return Err(denied());
    }
    Ok(doc)
}

fn info(f: &StorageFile) -> Result<AvInfo> {
    let source = MediaSource::CreateFromStorageFile(f)?;
    source.OpenAsync()?.join()?;
    let seconds = source.Duration()?.Value()?.duration as f64 / 1e7;
    source.Close()?;
    let profile = MediaEncodingProfile::CreateFromFileAsync(f)?.join()?;
    let video = match profile.Video() {
        Ok(v) => Some((v.Width()?, v.Height()?)),
        Err(_) => None,
    };
    Ok(AvInfo { seconds, has_audio: profile.Audio().is_ok(), video })
}

fn export(input: &Path, output: &Path, job: &AvJob, p: &dyn Progress) -> Result<()> {
    p.check()?;
    let src = file(input)?;
    let meta = info(&src)?;
    let encoder = MediaTranscoder::new()?;
    encoder.SetAlwaysReencode(true)?;
    if let Some((a, b)) = job.range {
        let (start, end) = crate::media_logic::trim(a, b, meta.seconds)?;
        encoder.SetTrimStartTime(TimeSpan { duration: start })?;
        encoder.SetTrimStopTime(TimeSpan { duration: end })?;
    }
    let profile = match job.target {
        AvTarget::Mp4 | AvTarget::Mp4Small => {
            let (w, h) = meta.video.ok_or_else(|| AppError::invalid("영상이 없는 파일입니다."))?;
            let small = job.target == AvTarget::Mp4Small;
            let (w, h) = video(w, h, small)?;
            let profile = MediaEncodingProfile::CreateMp4(if small {
                VideoEncodingQuality::HD720p
            } else {
                VideoEncodingQuality::HD1080p
            })?;
            let v = profile.Video()?;
            v.SetWidth(w)?;
            v.SetHeight(h)?;
            if !meta.has_audio {
                profile.SetAudio(None)?;
            }
            profile
        }
        _ if !meta.has_audio => return Err(AppError::invalid("소리가 없는 파일입니다.").into()),
        AvTarget::M4a => MediaEncodingProfile::CreateM4a(AudioEncodingQuality::High)?,
        AvTarget::Wav => MediaEncodingProfile::CreateWav(AudioEncodingQuality::High)?,
    };
    p.check()?;
    let invalid = || AppError::invalid("저장할 위치가 올바르지 않습니다.");
    let parent = output.parent().ok_or_else(invalid)?;
    let name = output.file_name().ok_or_else(invalid)?;
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(parent.as_os_str()))?.join()?;
    let dest = folder.CreateFileAsync(&HSTRING::from(name), CreationCollisionOption::FailIfExists)?.join()?;
    let preparing = encoder.PrepareFileTranscodeAsync(&src, &dest, &profile)?;
    while matches!(preparing.Status(), Ok(AsyncStatus::Started)) {
        if p.cancelled() {
            let _ = preparing.Cancel();
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let prepared = preparing.join();
    p.check()?;
    let prep = prepared?;
    if !prep.CanTranscode()? {
        return Err(AppError::unsupported("이 형식으로 변환할 수 없습니다.").into());
    }
    let action = prep.TranscodeAsync()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let registered = action.SetProgress(&AsyncActionProgressHandler::<f64>::new(move |_, value| {
        let _ = tx.send(value);
        Ok(())
    }));
    while matches!(action.Status(), Ok(AsyncStatus::Started)) {
        if p.cancelled() || registered.is_err() {
            let _ = action.Cancel();
            break;
        }
        for value in rx.try_iter() {
            p.report((value / 100.).clamp(0., 1.));
        }
        thread::sleep(Duration::from_millis(50));
    }
    let result = action.join();
    p.check()?;
    registered?;
    result?;
    for value in rx.try_iter() {
        p.report((value / 100.).clamp(0., 1.));
    }
    Ok(())
}

impl NativeMedia for WinMedia {
    fn decode_image(&self, path: &Path) -> AppResult<Bitmap> {
        run(|| decode(&file(path)?.OpenAsync(FileAccessMode::Read)?.join()?))
    }
    fn pdf_pages(&self, path: &Path) -> AppResult<u32> {
        run(|| Ok(pdf(path)?.PageCount()?))
    }
    fn render_pdf_page(&self, path: &Path, index: u32, side: u32) -> AppResult<Bitmap> {
        run(|| {
            let doc = pdf(path)?;
            let page = doc.GetPage(index)?;
            let size = page.Size()?;
            let (w, h) = fit(size.Width.into(), size.Height.into(), side)?;
            let options = PdfPageRenderOptions::new()?;
            options.SetBackgroundColor(windows::UI::Color { A: 255, R: 255, G: 255, B: 255 })?;
            options.SetDestinationWidth(w)?;
            options.SetDestinationHeight(h)?;
            let stream = InMemoryRandomAccessStream::new()?;
            page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
            page.Close()?;
            stream.Seek(0)?;
            decode(&stream.into())
        })
    }
    fn av_info(&self, path: &Path) -> AppResult<AvInfo> {
        run(|| info(&file(path)?))
    }
    fn av_export(&self, input: &Path, output: &Path, job: &AvJob, p: &dyn Progress) -> AppResult<()> {
        run(|| export(input, output, job, p))
    }
    fn transcribe(&self, _: &Path, _: &str, _: &dyn Progress) -> AppResult<Vec<Cue>> {
        Err(AppError::unsupported("받아쓰기는 아직 Windows에서 사용할 수 없습니다."))
    }
}

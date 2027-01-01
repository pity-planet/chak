use crate::media_logic::{check, fit, video};
use ol_core::{media::*, AppError, AppResult, ErrorCode};
use std::{path::Path, thread, time::Duration};
use windows::{
    core::{Error, HSTRING},
    Data::Pdf::*,
    Foundation::*,
    Graphics::Imaging::*,
    Media::{
        Core::MediaSource,
        Editing::{MediaClip, MediaComposition, VideoFramePrecision},
        MediaProperties::*,
        Ocr::{OcrEngine, OcrResult},
        Transcoding::MediaTranscoder,
    },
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
    fn from(e: Error) -> Self {
        eprintln!("media: {:08x}", e.code().0);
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

/// The words of a picture, and the middle of each.
pub(crate) fn words(bgra: &[u8], w: i32, h: i32) -> windows::core::Result<Vec<(String, f64, f64)>> {
    let mut out = Vec::new();
    for l in read(bgra, w, h)?.Lines()? {
        for one in l.Words()? {
            let r = one.BoundingRect()?;
            out.push((one.Text()?.to_string_lossy(), f64::from(r.X + r.Width / 2.0), f64::from(r.Y + r.Height / 2.0)));
        }
    }
    Ok(out)
}
fn read(bgra: &[u8], w: i32, h: i32) -> windows::core::Result<OcrResult> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let writer = DataWriter::new()?;
    writer.WriteBytes(bgra)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, w, h)?;
    engine.RecognizeAsync(&bitmap)?.join()
}
/// The lines of a picture with four bytes for each point, blue first, and where each begins and has its middle.
pub(crate) fn lines(bgra: &[u8], w: i32, h: i32) -> windows::core::Result<Vec<(String, f64, f64)>> {
    let mut out = Vec::new();
    for l in read(bgra, w, h)?.Lines()? {
        let first = l.Words()?.GetAt(0)?.BoundingRect()?;
        let text = l.Text()?.to_string_lossy().replace(' ', "");
        out.push((text, f64::from(first.X), f64::from(first.Y + first.Height / 2.0)));
    }
    Ok(out)
}
/// The reader of the system, in the languages the person has set. It knows no pictures beyond a certain size.
fn letters(picture: &Bitmap) -> Result<String> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| AppError::unsupported("이 PC에 글자 인식 언어가 없습니다. Windows 설정의 언어에서 추가하세요."))?;
    let most = OcrEngine::MaxImageDimension()?;
    let k = (f64::from(most) / f64::from(picture.width.max(picture.height))).min(1.0);
    let small;
    let picture = if k < 1.0 {
        let whole = image::RgbaImage::from_raw(picture.width, picture.height, picture.rgba.clone())
            .ok_or_else(|| AppError::invalid("이미지를 읽지 못했습니다."))?;
        let (w, h) = ((f64::from(picture.width) * k) as u32, (f64::from(picture.height) * k) as u32);
        let less = image::imageops::thumbnail(&whole, w.max(1), h.max(1));
        small = Bitmap { width: less.width(), height: less.height(), rgba: less.into_raw() };
        &small
    } else {
        picture
    };
    let mut bgra = picture.rgba.clone();
    for p in bgra.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    let writer = DataWriter::new()?;
    writer.WriteBytes(&bgra)?;
    let (w, h) = (picture.width as i32, picture.height as i32);
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, w, h)?;
    let read = engine.RecognizeAsync(&bitmap)?.join()?;
    let lines: windows::core::Result<Vec<_>> = read.Lines()?.into_iter().map(|l| l.Text()).collect();
    Ok(lines?.iter().map(|l| l.to_string_lossy()).collect::<Vec<_>>().join("\n"))
}

/// HEIC can only be written where the person has the extension of the system for it.
fn heic() -> Result<bool> {
    let id = BitmapEncoder::HeifEncoderId()?;
    Ok(BitmapEncoder::GetEncoderInformationEnumerator()?.into_iter().any(|i| i.CodecId().is_ok_and(|c| c == id)))
}
fn made(output: &Path) -> Result<StorageFile> {
    let invalid = || AppError::invalid("저장할 위치가 올바르지 않습니다.");
    let (parent, name) = (output.parent().ok_or_else(invalid)?, output.file_name().ok_or_else(invalid)?);
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(parent.as_os_str()))?.join()?;
    Ok(folder.CreateFileAsync(&HSTRING::from(name), CreationCollisionOption::FailIfExists)?.join()?)
}
fn encode_heic(png: &Path, output: &Path, quality: u8) -> Result<()> {
    let from = BitmapDecoder::CreateAsync(&file(png)?.OpenAsync(FileAccessMode::Read)?.join()?)?.join()?;
    let bitmap = from.GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore)?.join()?;
    // The file it goes into is there already and open, which the system would not share.
    let to = InMemoryRandomAccessStream::new()?;
    let options = BitmapPropertySet::new()?;
    let value = PropertyValue::CreateSingle(f32::from(quality.min(100)) / 100.0)?;
    options.Insert(&HSTRING::from("ImageQuality"), &BitmapTypedValue::Create(&value, PropertyType::Single)?)?;
    let encoder =
        BitmapEncoder::CreateWithEncodingOptionsAsync(BitmapEncoder::HeifEncoderId()?, &to, &options)?.join()?;
    encoder.SetSoftwareBitmap(&bitmap)?;
    encoder.FlushAsync()?.join()?;
    let size = u32::try_from(to.Size()?).map_err(|_| AppError::invalid("결과 파일이 너무 큽니다."))?;
    let reader = DataReader::CreateDataReader(&to.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes)?;
    std::fs::write(output, bytes).map_err(|_| AppError::internal("결과 파일을 저장하지 못했습니다."))?;
    Ok(())
}
fn video_frame(path: &Path, side: u32) -> Result<Bitmap> {
    let clip = MediaClip::CreateFromFileAsync(&file(path)?)?.join()?;
    let film = MediaComposition::new()?;
    film.Clips()?.Append(&clip)?;
    let at = TimeSpan { duration: (clip.OriginalDuration()?.duration / 10).min(20_000_000) };
    let size = clip.GetVideoEncodingProperties()?;
    let (w, h) = fit(size.Width()?.into(), size.Height()?.into(), side)?;
    let stream = film.GetThumbnailAsync(at, w as i32, h as i32, VideoFramePrecision::NearestKeyFrame)?.join()?;
    decode(&windows::core::Interface::cast(&stream)?)
}

/// Three seconds of two colours, for the tests.
#[cfg(feature = "probe")]
pub fn film(output: &Path) -> AppResult<()> {
    run(|| {
        let film = MediaComposition::new()?;
        for (r, g, b) in [(200, 40, 40), (40, 90, 200)] {
            let color = windows::UI::Color { A: 255, R: r, G: g, B: b };
            film.Clips()?.Append(&MediaClip::CreateFromColor(color, TimeSpan { duration: 15_000_000 })?)?;
        }
        let profile = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD720p)?;
        let how = windows::Media::Editing::MediaTrimmingPreference::Fast;
        film.RenderToFileWithProfileAsync(&made(output)?, how, &profile)?.join()?;
        Ok(())
    })
}

fn export(input: &Path, output: &Path, job: &AvJob, p: &dyn Progress) -> Result<()> {
    transcode(input, output, job.range, Some(job.target), p)
}
/// Without a target it becomes FLAC.
fn transcode(
    input: &Path,
    output: &Path,
    range: Option<(f64, f64)>,
    target: Option<AvTarget>,
    p: &dyn Progress,
) -> Result<()> {
    p.check()?;
    let src = file(input)?;
    let meta = info(&src)?;
    let encoder = MediaTranscoder::new()?;
    encoder.SetAlwaysReencode(true)?;
    if let Some((a, b)) = range {
        let (start, end) = crate::media_logic::trim(a, b, meta.seconds)?;
        encoder.SetTrimStartTime(TimeSpan { duration: start })?;
        encoder.SetTrimStopTime(TimeSpan { duration: end })?;
    }
    let profile = match target {
        Some(target @ (AvTarget::Mp4 | AvTarget::Mp4Small)) => {
            let (w, h) = meta.video.ok_or_else(|| AppError::invalid("영상이 없는 파일입니다."))?;
            let small = target == AvTarget::Mp4Small;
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
        Some(AvTarget::M4a) => MediaEncodingProfile::CreateM4a(AudioEncodingQuality::High)?,
        Some(AvTarget::Wav) => MediaEncodingProfile::CreateWav(AudioEncodingQuality::High)?,
        None => MediaEncodingProfile::CreateFlac(AudioEncodingQuality::High)?,
    };
    p.check()?;
    let dest = made(output)?;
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
    fn letters(&self, picture: &Bitmap) -> AppResult<String> {
        run(|| letters(picture))
    }
    fn heic_supported(&self) -> bool {
        run(heic).unwrap_or(false)
    }
    fn encode_heic(&self, png: &Path, output: &Path, quality: u8) -> AppResult<()> {
        run(|| encode_heic(png, output, quality))
    }
    fn flac_supported(&self) -> bool {
        true
    }
    fn export_flac(&self, input: &Path, output: &Path, p: &dyn Progress) -> AppResult<()> {
        run(|| transcode(input, output, None, None, p))
    }
    fn video_frame(&self, path: &Path, side: u32) -> AppResult<Bitmap> {
        run(|| video_frame(path, side))
    }
    fn transcribe(&self, _: &Path, _: &str, _: &dyn Progress) -> AppResult<Vec<Cue>> {
        Err(AppError::unsupported("받아쓰기는 아직 Windows에서 사용할 수 없습니다."))
    }
}

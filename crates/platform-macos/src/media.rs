//! Pictures, PDF pages, audio and video, and on-device speech through Apple's own frameworks.
// The synchronous AVFoundation getters are marked deprecated in favour of async loading; on a worker thread with
// local files they do exactly what is needed.
#![allow(deprecated)]

use block2::RcBlock;
use objc2::rc::{autoreleasepool, Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send, AnyThread};
use objc2_av_foundation::{
    AVAsset, AVAssetExportPreset1280x720, AVAssetExportPresetAppleM4A, AVAssetExportPresetHighestQuality,
    AVAssetExportSession, AVAssetExportSessionStatus, AVAssetImageGenerator, AVAssetReader, AVAssetReaderStatus,
    AVAssetReaderTrackOutput, AVFileTypeAppleM4A, AVFileTypeMPEG4, AVMediaTypeAudio, AVMediaTypeVideo, AVURLAsset,
};
use objc2_core_foundation::{
    CFDictionary, CFNumber, CFRetained, CFString, CFURLPathStyle, CGPoint, CGRect, CGSize, CFURL,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, CGPDFBox,
    CGPDFDocument, CGPDFPage,
};
use objc2_core_media::{CMTime, CMTimeRange};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSLocale, NSNumber, NSString, NSURL};
use objc2_image_io::CGImageSource;
use objc2_speech::{
    SFSpeechRecognitionResult, SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus, SFSpeechURLRecognitionRequest,
};
use ol_core::media::{AvInfo, AvJob, AvTarget, Bitmap, Cue, NativeMedia, Progress};
use ol_core::{AppError, AppResult, ErrorCode};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const MAX_PIXELS: f64 = 100_000_000.0;

pub struct MacMedia;

// Two small calls each; the ready-made bindings would add two crates.
#[link(name = "PDFKit", kind = "framework")]
extern "C" {}
#[link(name = "Vision", kind = "framework")]
extern "C" {}

/// Pieces at the same height belong to one line, left to right. Heights count from the bottom.
fn in_rows(mut v: Vec<(CGRect, String)>) -> String {
    v.sort_by(|a, b| b.0.origin.y.total_cmp(&a.0.origin.y));
    let mut rows: Vec<Vec<(CGRect, String)>> = vec![];
    for (r, s) in v {
        let middle = r.origin.y + r.size.height / 2.0;
        match rows.last_mut().filter(|l| l.first().is_some_and(|(f, _)| middle > f.origin.y)) {
            Some(l) => l.push((r, s)),
            None => rows.push(vec![(r, s)]),
        }
    }
    let line = |l: &mut Vec<(CGRect, String)>| {
        l.sort_by(|a, b| a.0.origin.x.total_cmp(&b.0.origin.x));
        l.iter().map(|(_, s)| s.as_str()).collect::<Vec<_>>().join("  ")
    };
    rows.iter_mut().map(line).collect::<Vec<_>>().join("\n")
}

fn unreadable() -> AppError {
    AppError::invalid("파일을 읽지 못했습니다. 손상됐거나 지원하지 않는 형식입니다.")
}

fn cf_url(path: &Path) -> AppResult<CFRetained<CFURL>> {
    CFURL::with_file_system_path(
        None,
        Some(&CFString::from_str(&path.to_string_lossy())),
        CFURLPathStyle::CFURLPOSIXPathStyle,
        false,
    )
    .ok_or_else(unreadable)
}
fn ns_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

/// Draws into fresh RGBA memory and hands it back with straight alpha.
fn paint(w: usize, h: usize, white: bool, draw: impl FnOnce(&CGContext, CGRect)) -> AppResult<Bitmap> {
    if w == 0 || h == 0 || w as f64 * h as f64 > MAX_PIXELS {
        return Err(AppError::invalid("이미지가 너무 큽니다. 1억 화소까지 사용할 수 있습니다."));
    }
    let mut rgba = vec![if white { 255u8 } else { 0 }; w * h * 4];
    let space = CGColorSpace::new_device_rgb();
    // SAFETY: the buffer is exactly `h` rows of `w * 4` bytes and outlives the context, which is dropped below.
    let context = unsafe {
        CGBitmapContextCreate(
            rgba.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            space.as_deref(),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }
    .ok_or_else(|| AppError::internal("메모리가 부족해 이미지를 처리하지 못했습니다."))?;
    draw(&context, CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)));
    drop(context);
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Ok(Bitmap {
        width: u32::try_from(w).map_err(|_| unreadable())?,
        height: u32::try_from(h).map_err(|_| unreadable())?,
        rgba,
    })
}

fn open_pdf(path: &Path) -> AppResult<CFRetained<CGPDFDocument>> {
    let url = cf_url(path)?;
    let doc = CGPDFDocument::with_url(Some(&url)).ok_or_else(unreadable)?;
    if !CGPDFDocument::is_unlocked(Some(&doc)) {
        return Err(AppError::new(ErrorCode::SecurityDenied, "암호로 보호된 PDF는 사용할 수 없습니다."));
    }
    Ok(doc)
}

fn asset(path: &Path) -> Retained<AVURLAsset> {
    // SAFETY: a file URL and no options.
    unsafe { AVURLAsset::URLAssetWithURL_options(&ns_url(path), None) }
}

fn info(a: &AVAsset) -> AppResult<AvInfo> {
    // SAFETY: plain getters on a live asset; the media types are framework constants.
    unsafe {
        let seconds = a.duration().seconds();
        let (Some(audio), Some(video)) = (AVMediaTypeAudio, AVMediaTypeVideo) else { return Err(unreadable()) };
        let has_audio = !a.tracksWithMediaType(audio).is_empty();
        let video = a.tracksWithMediaType(video).firstObject().map(|t| {
            let (s, m) = (t.naturalSize(), t.preferredTransform());
            // Phones store portrait video turned; report it the way it is watched.
            let (w, h) = ((s.width * m.a + s.height * m.c).abs(), (s.width * m.b + s.height * m.d).abs());
            (w.round() as u32, h.round() as u32)
        });
        if !seconds.is_finite() || seconds <= 0.0 || (!has_audio && video.is_none()) {
            return Err(unreadable());
        }
        Ok(AvInfo { seconds, has_audio, video })
    }
}

fn time(seconds: f64) -> CMTime {
    // SAFETY: plain value conversion.
    unsafe { CMTime::with_seconds(seconds, 600) }
}
fn span((start, end): (f64, f64)) -> CMTimeRange {
    // SAFETY: plain value conversion.
    unsafe { CMTimeRange::new(time(start), time(end - start)) }
}

fn export(a: &AVAsset, output: &Path, job: &AvJob, progress: &dyn Progress) -> AppResult<()> {
    let failed = || AppError::internal("이 파일을 변환하지 못했습니다.");
    // SAFETY: framework constants; the session is configured before it starts and only polled afterwards.
    unsafe {
        let (preset, kind) = match job.target {
            AvTarget::Mp4 => (AVAssetExportPresetHighestQuality, AVFileTypeMPEG4),
            AvTarget::Mp4Small => (AVAssetExportPreset1280x720, AVFileTypeMPEG4),
            AvTarget::M4a | AvTarget::Wav => (AVAssetExportPresetAppleM4A, AVFileTypeAppleM4A),
        };
        let session = AVAssetExportSession::exportSessionWithAsset_presetName(a, preset).ok_or_else(failed)?;
        session.setOutputFileType(kind);
        session.setOutputURL(Some(&ns_url(output)));
        if let Some(r) = job.range {
            session.setTimeRange(span(r));
        }
        let (tx, rx) = channel();
        let done = RcBlock::new(move || {
            let _ = tx.send(());
        });
        session.exportAsynchronouslyWithCompletionHandler(&done);
        loop {
            match rx.recv_timeout(Duration::from_millis(120)) {
                Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    progress.report(f64::from(session.progress()));
                    if progress.cancelled() {
                        session.cancelExport();
                    }
                }
            }
        }
        progress.check()?;
        if session.status() == AVAssetExportSessionStatus::Completed {
            Ok(())
        } else {
            Err(failed())
        }
    }
}

const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;

// Both encoders receive interleaved signed 16-bit PCM.
fn read_pcm(
    a: &AVAsset,
    range: Option<(f64, f64)>,
    progress: &dyn Progress,
    mut write: impl FnMut(&[u8]) -> AppResult<()>,
) -> AppResult<u64> {
    let failed = || AppError::internal("파일의 소리를 읽지 못했습니다.");
    let total = range.map_or_else(|| info(a).map(|i| i.seconds), |(s, e)| Ok(e - s))?;
    let number = |v: u32| NSNumber::new_u32(v);
    let keys = [
        "AVFormatIDKey",
        "AVSampleRateKey",
        "AVNumberOfChannelsKey",
        "AVLinearPCMBitDepthKey",
        "AVLinearPCMIsFloatKey",
        "AVLinearPCMIsBigEndianKey",
        "AVLinearPCMIsNonInterleaved",
    ]
    .map(NSString::from_str);
    let values = [
        number(u32::from_be_bytes(*b"lpcm")),
        number(RATE),
        number(u32::from(CHANNELS)),
        number(16),
        number(0),
        number(0),
        number(0),
    ];
    let settings = NSDictionary::from_retained_objects(
        &keys.each_ref().map(|k| &**k),
        &values.map(Retained::into_super).map(Retained::into_super).map(Retained::into_super),
    );
    // SAFETY: the dictionary holds the documented PCM keys with NSNumber values; reader and output live through the loop.
    unsafe {
        let track = AVMediaTypeAudio.and_then(|t| a.tracksWithMediaType(t).firstObject()).ok_or_else(failed)?;
        let reader = AVAssetReader::assetReaderWithAsset_error(a).map_err(|_| failed())?;
        let settings: &NSDictionary<NSString, AnyObject> = &settings;
        let out = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(&track, Some(settings));
        if let Some(r) = range {
            reader.setTimeRange(span(r));
        }
        reader.addOutput(&out);
        if !reader.startReading() {
            return Err(failed());
        }
        let mut bytes: u64 = 0;
        let mut chunk = Vec::new();
        while let Some(sample) = out.copyNextSampleBuffer() {
            if progress.cancelled() {
                reader.cancelReading();
                progress.check()?;
            }
            let Some(block) = sample.data_buffer() else { continue };
            chunk.resize(block.data_length(), 0u8);
            if let Some(p) = std::ptr::NonNull::new(chunk.as_mut_ptr().cast()) {
                if block.copy_data_bytes(0, chunk.len(), p) != 0 {
                    return Err(failed());
                }
            }
            write(&chunk)?;
            bytes += chunk.len() as u64;
            progress.report(bytes as f64 / f64::from(RATE * u32::from(CHANNELS) * 2) / total);
        }
        if reader.status() != AVAssetReaderStatus::Completed || bytes == 0 {
            return Err(failed());
        }
        Ok(bytes)
    }
}
fn export_wav(a: &AVAsset, output: &Path, range: Option<(f64, f64)>, progress: &dyn Progress) -> AppResult<()> {
    let io = |_| AppError::internal("오디오 파일을 저장하지 못했습니다.");
    let mut file = std::io::BufWriter::new(std::fs::File::create_new(output).map_err(io)?);
    file.write_all(&[0u8; 44]).map_err(io)?;
    let bytes = read_pcm(a, range, progress, |chunk| file.write_all(chunk).map_err(io))?;
    let size = u32::try_from(bytes).ok().filter(|b| *b < u32::MAX - 36);
    let size = size.ok_or_else(|| AppError::invalid("너무 길어서 WAV로 저장할 수 없습니다."))?;
    let block = CHANNELS * 2;
    let mut head = Vec::with_capacity(44);
    head.extend(b"RIFF");
    head.extend((36 + size).to_le_bytes());
    head.extend(b"WAVEfmt ");
    head.extend(16u32.to_le_bytes());
    head.extend(1u16.to_le_bytes());
    head.extend(CHANNELS.to_le_bytes());
    head.extend(RATE.to_le_bytes());
    head.extend((RATE * u32::from(block)).to_le_bytes());
    head.extend(block.to_le_bytes());
    head.extend(16u16.to_le_bytes());
    head.extend(b"data");
    head.extend(size.to_le_bytes());
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    file.write_all(&head).map_err(io)?;
    file.flush().map_err(io)
}

// AudioStreamBasicDescription and a one-buffer AudioBufferList.
#[repr(C)]
#[derive(Default)]
struct AudioFormat {
    rate: f64,
    id: u32,
    flags: u32,
    packet_bytes: u32,
    packet_frames: u32,
    frame_bytes: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}
#[repr(C)]
struct AudioBuffers {
    count: u32,
    /// The buffer that follows holds a pointer and starts at a multiple of eight.
    gap: u32,
    channels: u32,
    bytes: u32,
    data: *const u8,
}
type AudioFile = *mut std::ffi::c_void;
#[link(name = "AudioToolbox", kind = "framework")]
extern "C" {
    fn ExtAudioFileCreateWithURL(
        url: &CFURL,
        kind: u32,
        format: &AudioFormat,
        layout: *const std::ffi::c_void,
        flags: u32,
        file: *mut AudioFile,
    ) -> i32;
    fn ExtAudioFileSetProperty(file: AudioFile, key: u32, size: u32, value: &AudioFormat) -> i32;
    fn ExtAudioFileWrite(file: AudioFile, frames: u32, buffers: &AudioBuffers) -> i32;
    fn ExtAudioFileDispose(file: AudioFile) -> i32;
}

fn write_flac(input: &Path, output: &Path, p: &dyn Progress) -> AppResult<()> {
    let url = cf_url(output)?;
    let rate = f64::from(RATE);
    let channels = u32::from(CHANNELS);
    let flac = AudioFormat { rate, channels, id: u32::from_be_bytes(*b"flac"), flags: 1, ..Default::default() };
    let pcm = AudioFormat {
        rate,
        channels,
        id: u32::from_be_bytes(*b"lpcm"),
        flags: 4 | 8,
        packet_bytes: 4,
        packet_frames: 1,
        frame_bytes: 4,
        bits: 16,
        reserved: 0,
    };
    let check = |status: i32| {
        if status == 0 {
            Ok(())
        } else {
            Err(AppError::internal(format!("FLAC 파일을 저장하지 못했습니다 ({status}).")))
        }
    };
    let mut file = std::ptr::null_mut();
    // SAFETY: no erase flag. The file stays open for synchronous writes and closes even after cancellation.
    unsafe {
        check(ExtAudioFileCreateWithURL(&url, flac.id, &flac, std::ptr::null(), 0, &mut file))?;
        let result = check(ExtAudioFileSetProperty(
            file,
            u32::from_be_bytes(*b"cfmt"),
            std::mem::size_of_val(&pcm) as u32,
            &pcm,
        ))
        .and_then(|()| {
            read_pcm(&asset(input), None, p, |chunk| {
                let bytes = u32::try_from(chunk.len()).map_err(|_| unreadable())?;
                if bytes % 4 != 0 {
                    return Err(unreadable());
                }
                let buffers = AudioBuffers { count: 1, gap: 0, channels, bytes, data: chunk.as_ptr() };
                check(ExtAudioFileWrite(file, bytes / 4, &buffers))
            })
        });
        let close = ExtAudioFileDispose(file);
        result?;
        check(close)
    }
}

/// Asks once. macOS shows its own question the first time.
fn allow_speech() -> AppResult<()> {
    // SAFETY: class methods without arguments besides a block that only sends on a channel.
    unsafe {
        let mut status = SFSpeechRecognizer::authorizationStatus();
        if status == SFSpeechRecognizerAuthorizationStatus::NotDetermined {
            let (tx, rx) = channel();
            let answer = RcBlock::new(move |s: SFSpeechRecognizerAuthorizationStatus| {
                let _ = tx.send(s);
            });
            SFSpeechRecognizer::requestAuthorization(&answer);
            status = rx.recv_timeout(Duration::from_secs(120)).unwrap_or(SFSpeechRecognizerAuthorizationStatus::Denied);
        }
        if status == SFSpeechRecognizerAuthorizationStatus::Authorized {
            Ok(())
        } else {
            Err(AppError::new(
                ErrorCode::PermissionDenied,
                "받아쓰려면 시스템 설정의 개인정보 보호에서 음성 인식을 허용해야 합니다.",
            ))
        }
    }
}

struct Word {
    start: f64,
    end: f64,
    text: String,
}

/// Groups words into readable lines: a pause, enough length or enough time ends a line.
fn lines(words: &[Word]) -> Vec<Cue> {
    let mut out: Vec<Cue> = Vec::new();
    for w in words {
        let end = w.end.max(w.start + 0.1);
        match out.last_mut() {
            Some(c)
                if w.start - c.end < 0.8
                    && c.text.chars().count() + w.text.chars().count() < 36
                    && end - c.start < 6.0 =>
            {
                c.text.push(' ');
                c.text.push_str(&w.text);
                c.end = end;
            }
            _ => out.push(Cue { start: w.start, end, text: w.text.clone() }),
        }
    }
    out
}

impl NativeMedia for MacMedia {
    fn text_pdf_supported(&self) -> bool {
        true
    }
    fn text_pdf(&self, text: &str, output: &Path, p: &dyn Progress) -> AppResult<u32> {
        use objc2_core_foundation::{CFAttributedString, CFRange, CFType};
        use objc2_core_graphics::{
            CGPDFContextBeginPage, CGPDFContextClose, CGPDFContextCreateWithURL, CGPDFContextEndPage, CGPath,
        };
        use std::ptr::{null, NonNull};
        #[link(name = "CoreText", kind = "framework")]
        extern "C" {
            fn CTFramesetterCreateWithAttributedString(s: &CFAttributedString) -> Option<NonNull<CFType>>;
            fn CTFramesetterCreateFrame(
                setter: &CFType,
                range: CFRange,
                path: &CGPath,
                options: *const CFDictionary,
            ) -> Option<NonNull<CFType>>;
            fn CTFrameGetVisibleStringRange(frame: &CFType) -> CFRange;
            fn CTFrameDraw(frame: &CFType, ctx: &CGContext);
        }
        let url = cf_url(output)?;
        let page = CGRect::new(CGPoint::new(0., 0.), CGSize::new(595., 842.));
        let body = CGRect::new(CGPoint::new(40., 40.), CGSize::new(515., 762.));
        // SAFETY: CoreText Create calls return owned objects. Ranges use its UTF-16 offsets.
        unsafe {
            let s = CFAttributedString::new(None, Some(&CFString::from_str(text)), None).ok_or_else(unreadable)?;
            let setter = CFRetained::from_raw(CTFramesetterCreateWithAttributedString(&s).ok_or_else(unreadable)?);
            let path = CGPath::with_rect(body, null());
            let ctx = CGPDFContextCreateWithURL(Some(&url), &page, None).ok_or_else(unreadable)?;
            let mut offset = 0;
            let mut pages = 0;
            while offset < s.length() {
                p.check()?;
                if pages >= 500 {
                    return Err(AppError::invalid("500쪽까지만 저장할 수 있습니다."));
                }
                let frame = CFRetained::from_raw(
                    CTFramesetterCreateFrame(&setter, CFRange::new(offset, 0), &path, null()).ok_or_else(unreadable)?,
                );
                let visible = CTFrameGetVisibleStringRange(&frame);
                if visible.length <= 0 {
                    return Err(unreadable());
                }
                CGPDFContextBeginPage(Some(&ctx), None);
                CTFrameDraw(&frame, &ctx);
                CGPDFContextEndPage(Some(&ctx));
                offset += visible.length;
                pages += 1;
            }
            CGPDFContextClose(Some(&ctx));
            Ok(pages)
        }
    }
    fn heic_supported(&self) -> bool {
        static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *OK.get_or_init(|| {
            // A listed encoder can still be unavailable to this process.
            let mut ok = false;
            let _ = paint(128, 128, true, |c, _| {
                // SAFETY: the destination and its memory live through finalize.
                unsafe {
                    let Some(data) = objc2_core_foundation::CFMutableData::new(None, 0) else { return };
                    let Some(image) = CGBitmapContextCreateImage(Some(c)) else { return };
                    let Some(dest) = objc2_image_io::CGImageDestination::with_data(
                        &data,
                        &CFString::from_str("public.heic"),
                        1,
                        None,
                    ) else {
                        return;
                    };
                    dest.add_image(&image, None);
                    ok = dest.finalize();
                }
            });
            ok
        })
    }
    fn encode_heic(&self, png: &Path, output: &Path, quality: u8) -> AppResult<()> {
        if !self.heic_supported() {
            return Err(AppError::unsupported("이 컴퓨터에서는 HEIC로 저장할 수 없습니다."));
        }
        let src = cf_url(png)?;
        let dst = cf_url(output)?;
        let q = CFNumber::new_f64(f64::from(quality.clamp(1, 100)) / 100.);
        // SAFETY: both URLs point to private temporary files. ImageIO borrows the options.
        unsafe {
            let source = CGImageSource::with_url(&src, None).ok_or_else(unreadable)?;
            let dest = objc2_image_io::CGImageDestination::with_url(&dst, &CFString::from_str("public.heic"), 1, None)
                .ok_or_else(unreadable)?;
            let props = CFDictionary::<CFString, CFNumber>::from_slices(
                &[objc2_image_io::kCGImageDestinationLossyCompressionQuality],
                &[&q],
            );
            dest.add_image_from_source(&source, 0, Some(props.as_opaque()));
            if !dest.finalize() {
                return Err(AppError::internal("HEIC 파일을 저장하지 못했습니다."));
            }
        }
        Ok(())
    }
    fn flac_supported(&self) -> bool {
        #[link(name = "AudioToolbox", kind = "framework")]
        extern "C" {
            fn AudioFormatGetPropertyInfo(id: u32, len: u32, spec: *const std::ffi::c_void, size: *mut u32) -> i32;
            fn AudioFormatGetProperty(
                id: u32,
                len: u32,
                spec: *const std::ffi::c_void,
                size: *mut u32,
                out: *mut u32,
            ) -> i32;
        }
        let encoders = u32::from_be_bytes(*b"acof");
        let mut size = 0;
        // SAFETY: acof returns AudioFormatIDs. It wants a buffer of exactly the size it names first and refuses any
        // other, a larger one as well.
        unsafe {
            if AudioFormatGetPropertyInfo(encoders, 0, std::ptr::null(), &mut size) != 0 {
                return false;
            }
            let mut ids = vec![0u32; size as usize / 4];
            AudioFormatGetProperty(encoders, 0, std::ptr::null(), &mut size, ids.as_mut_ptr()) == 0
                && ids.contains(&u32::from_be_bytes(*b"flac"))
        }
    }
    fn export_flac(&self, input: &Path, output: &Path, p: &dyn Progress) -> AppResult<()> {
        if !self.flac_supported() {
            return Err(AppError::unsupported("이 컴퓨터에서는 FLAC로 저장할 수 없습니다."));
        }
        write_flac(input, output, p)
    }

    fn decode_image(&self, path: &Path) -> AppResult<Bitmap> {
        let url = cf_url(path)?;
        let source = {
            // SAFETY: a file URL and no options.
            unsafe { CGImageSource::with_url(&url, None) }.ok_or_else(unreadable)?
        };
        // Read the size before any pixels, then let the framework apply the camera's rotation.
        // SAFETY: index 0 with no options; the result is a dictionary with string keys.
        let side = unsafe {
            let all = source.properties_at_index(0, None).ok_or_else(unreadable)?;
            let all: CFRetained<CFDictionary<CFString, objc2_core_foundation::CFType>> =
                CFRetained::cast_unchecked(all);
            let n = |k: &str| all.get(&CFString::from_str(k))?.downcast_ref::<CFNumber>()?.as_f64();
            let (w, h) = (n("PixelWidth").ok_or_else(unreadable)?, n("PixelHeight").ok_or_else(unreadable)?);
            if w * h > MAX_PIXELS {
                return Err(AppError::invalid("이미지가 너무 큽니다. 1억 화소까지 사용할 수 있습니다."));
            }
            w.max(h) as i64
        };
        let truth = objc2_core_foundation::CFBoolean::new(true);
        let max = CFNumber::new_i64(side);
        let options = CFDictionary::<CFString, objc2_core_foundation::CFType>::from_slices(
            &[
                &CFString::from_str("kCGImageSourceCreateThumbnailFromImageAlways"),
                &CFString::from_str("kCGImageSourceCreateThumbnailWithTransform"),
                &CFString::from_str("kCGImageSourceThumbnailMaxPixelSize"),
            ],
            &[truth.as_ref(), truth.as_ref(), max.as_ref()],
        );
        // SAFETY: documented option keys with the documented value types.
        let image = unsafe { source.thumbnail_at_index(0, Some(options.as_opaque())) }.ok_or_else(unreadable)?;
        paint(CGImage::width(Some(&image)), CGImage::height(Some(&image)), false, |c, r| {
            CGContext::draw_image(Some(c), r, Some(&image))
        })
    }

    fn pdf_pages(&self, path: &Path) -> AppResult<u32> {
        u32::try_from(CGPDFDocument::number_of_pages(Some(&*open_pdf(path)?)))
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(unreadable)
    }

    fn render_pdf_page(&self, path: &Path, page: u32, max_side: u32) -> AppResult<Bitmap> {
        let doc = open_pdf(path)?;
        let page = CGPDFDocument::page(Some(&doc), page as usize + 1).ok_or_else(unreadable)?;
        let b = CGPDFPage::box_rect(Some(&page), CGPDFBox::CropBox);
        let turned = CGPDFPage::rotation_angle(Some(&page)).rem_euclid(180) == 90;
        let (w, h) = if turned { (b.size.height, b.size.width) } else { (b.size.width, b.size.height) };
        if w < 1.0 || h < 1.0 {
            return Err(unreadable());
        }
        let scale = f64::from(max_side) / w.max(h);
        let (pw, ph) = ((w * scale).round().max(1.0), (h * scale).round().max(1.0));
        paint(pw as usize, ph as usize, true, |c, _| {
            // The page transform never enlarges, so scale first and draw at the page's own size.
            CGContext::scale_ctm(Some(c), pw / w, ph / h);
            let target = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w, h));
            CGContext::concat_ctm(
                Some(c),
                CGPDFPage::drawing_transform(Some(&page), CGPDFBox::CropBox, target, 0, true),
            );
            CGContext::draw_pdf_page(Some(c), Some(&page));
        })
    }

    fn pdf_text(&self, path: &Path, page: u32) -> AppResult<String> {
        let doc = open_pdf(path)?;
        if page as usize >= CGPDFDocument::number_of_pages(Some(&doc)) {
            return Err(unreadable());
        }
        // SAFETY: PDFKit's documented initialiser and getters; every result may be nil and is checked.
        autoreleasepool(|_| unsafe {
            let doc: Allocated<AnyObject> = msg_send![class!(PDFDocument), alloc];
            let doc: Option<Retained<AnyObject>> = msg_send![doc, initWithURL: &*ns_url(path)];
            let doc = doc.ok_or_else(unreadable)?;
            let page: Option<Retained<AnyObject>> = msg_send![&doc, pageAtIndex: page as usize];
            let text: Option<Retained<NSString>> = msg_send![&page.ok_or_else(unreadable)?, string];
            Ok(text.map(|t| t.to_string()).unwrap_or_default())
        })
    }

    fn letters(&self, picture: &Bitmap) -> AppResult<String> {
        let (w, h) = (picture.width as usize, picture.height as usize);
        if w == 0 || h == 0 || picture.rgba.len() != w * h * 4 {
            return Err(unreadable());
        }
        // On white paper: what is see-through would otherwise turn black, and black letters with it.
        let mut px = picture.rgba.clone();
        for p in px.as_chunks_mut::<4>().0 {
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * a + 255 * (255 - a)) / 255) as u8;
            }
            p[3] = 255;
        }
        let space = CGColorSpace::new_device_rgb().ok_or_else(unreadable)?;
        // SAFETY: the buffer is w*h*4 bytes and outlives the context; the image copies it. Vision is called with its
        // documented selectors, runs on this computer, and its results are read before the pool ends.
        autoreleasepool(|_| unsafe {
            let how = CGImageAlphaInfo::NoneSkipLast.0;
            let c = CGBitmapContextCreate(px.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), how)
                .ok_or_else(unreadable)?;
            let image = CGBitmapContextCreateImage(Some(&c)).ok_or_else(unreadable)?;
            let request: Retained<AnyObject> = msg_send![class!(VNRecognizeTextRequest), new];
            let languages = NSArray::from_retained_slice(&[NSString::from_str("ko-KR"), NSString::from_str("en-US")]);
            let _: () = msg_send![&request, setRecognitionLanguages: &*languages];
            let _: () = msg_send![&request, setUsesLanguageCorrection: true];
            let handler: Allocated<AnyObject> = msg_send![class!(VNImageRequestHandler), alloc];
            let options = NSDictionary::<NSString, AnyObject>::new();
            let handler: Retained<AnyObject> = msg_send![handler, initWithCGImage: &*image, options: &*options];
            let requests = NSArray::from_retained_slice(std::slice::from_ref(&request));
            let mut error: *mut NSError = std::ptr::null_mut();
            let ok: bool = msg_send![&handler, performRequests: &*requests, error: &mut error];
            if !ok {
                return Err(AppError::unsupported("이 Mac에서 글자를 인식하지 못했습니다."));
            }
            let found: Option<Retained<NSArray<AnyObject>>> = msg_send![&request, results];
            let mut lines: Vec<(CGRect, String)> = vec![];
            for o in found.iter().flat_map(|f| f.iter()) {
                let best: Retained<NSArray<AnyObject>> = msg_send![&o, topCandidates: 1usize];
                let Some(best) = best.firstObject() else { continue };
                let text: Retained<NSString> = msg_send![&best, string];
                lines.push((msg_send![&o, boundingBox], text.to_string()));
            }
            Ok(in_rows(lines))
        })
    }

    fn video_frame(&self, path: &Path, max_side: u32) -> AppResult<Bitmap> {
        let seconds = self.av_info(path)?.seconds;
        // SAFETY: documented calls on live objects; the generator reads a local file.
        let image = unsafe {
            let g = AVAssetImageGenerator::assetImageGeneratorWithAsset(&asset(path));
            g.setAppliesPreferredTrackTransform(true);
            g.setMaximumSize(CGSize::new(f64::from(max_side), f64::from(max_side)));
            // The very first picture is often black.
            let at = CMTime::with_seconds((seconds * 0.1).min(3.0), 600);
            g.copyCGImageAtTime_actualTime_error(at, std::ptr::null_mut()).map_err(|_| unreadable())?
        };
        paint(CGImage::width(Some(&image)), CGImage::height(Some(&image)), false, |c, r| {
            CGContext::draw_image(Some(c), r, Some(&image))
        })
    }

    fn av_info(&self, path: &Path) -> AppResult<AvInfo> {
        info(&asset(path))
    }

    fn av_export(&self, input: &Path, output: &Path, job: &AvJob, progress: &dyn Progress) -> AppResult<()> {
        let a = asset(input);
        if job.target == AvTarget::Wav {
            export_wav(&a, output, job.range, progress)
        } else {
            export(&a, output, job, progress)
        }
    }

    fn transcribe(&self, input: &Path, locale: &str, progress: &dyn Progress) -> AppResult<Vec<Cue>> {
        let total = self.av_info(input)?.seconds;
        allow_speech()?;
        // SAFETY: the recogniser, request and task live until the loop below ends; the block only touches the shared list
        // and the channel.
        unsafe {
            let locale = NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(locale));
            let recognizer = SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale)
                .ok_or_else(|| AppError::unsupported("받아쓰기를 지원하지 않는 언어입니다."))?;
            if !recognizer.supportsOnDeviceRecognition() {
                return Err(AppError::unsupported("이 언어의 받아쓰기가 설치되어 있지 않습니다. 시스템 설정 > 키보드 > 받아쓰기에서 언어를 추가하세요."));
            }
            let request =
                SFSpeechURLRecognitionRequest::initWithURL(SFSpeechURLRecognitionRequest::alloc(), &ns_url(input));
            request.setRequiresOnDeviceRecognition(true);
            request.setShouldReportPartialResults(true);
            request.setAddsPunctuation(true);
            let words: Arc<Mutex<(Vec<Word>, Vec<Word>)>> = Arc::default();
            let sink = words.clone();
            let (tx, rx) = channel::<Result<bool, isize>>();
            let handler = RcBlock::new(move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
                if let Some(r) = result.as_ref() {
                    let now: Vec<Word> = r
                        .bestTranscription()
                        .segments()
                        .iter()
                        .map(|s| Word {
                            start: s.timestamp(),
                            end: s.timestamp() + s.duration(),
                            text: s.substring().to_string(),
                        })
                        .filter(|w| !w.text.trim().is_empty())
                        .collect();
                    let mut held = sink.lock().unwrap_or_else(PoisonError::into_inner);
                    // After a pause the recogniser starts a new passage and drops the old one, so keep what it had.
                    let restarted = match (held.1.last(), now.first()) {
                        (Some(last), Some(first)) => first.start > last.start,
                        _ => false,
                    };
                    if restarted {
                        let done = std::mem::take(&mut held.1);
                        held.0.extend(done);
                    }
                    if !now.is_empty() {
                        held.1 = now;
                    }
                    let _ = tx.send(Ok(r.isFinal()));
                }
                if let Some(e) = error.as_ref() {
                    let _ = tx.send(Err(e.code()));
                }
            });
            let task = recognizer.recognitionTaskWithRequest_resultHandler(&request, &handler);
            let mut quiet = 0;
            loop {
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(Ok(true)) => break,
                    Ok(Ok(false)) => {
                        quiet = 0;
                        let at = words.lock().unwrap_or_else(PoisonError::into_inner).1.last().map_or(0.0, |w| w.end);
                        progress.report((at / total).min(0.99));
                    }
                    // 1110: nothing was said. Whatever was understood before it still counts.
                    Ok(Err(1110)) => break,
                    Ok(Err(_)) => return Err(AppError::internal("받아쓰기를 끝내지 못했습니다. 다시 시도하세요.")),
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        quiet += 1;
                        if quiet > 480 {
                            task.cancel();
                            return Err(AppError::new(
                                ErrorCode::Timeout,
                                "2분 동안 응답이 없어 받아쓰기를 중지했습니다.",
                            ));
                        }
                    }
                }
                if progress.cancelled() {
                    task.cancel();
                    progress.check()?;
                }
            }
            let mut held = words.lock().unwrap_or_else(PoisonError::into_inner);
            let last = std::mem::take(&mut held.1);
            held.0.extend(last);
            Ok(lines(&held.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(start: f64, end: f64, text: &str) -> Word {
        Word { start, end, text: text.into() }
    }

    #[test]
    fn words_become_lines_at_pauses_and_length() {
        let w = [word(0.0, 0.4, "안녕하세요"), word(0.5, 0.9, "여러분"), word(3.0, 3.5, "오늘은")];
        let l = lines(&w);
        assert_eq!(l.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["안녕하세요 여러분", "오늘은"]);
        assert_eq!((l[0].start, l[0].end), (0.0, 0.9));
        let long: Vec<_> = (0..40).map(|i| word(f64::from(i) * 0.3, f64::from(i) * 0.3 + 0.2, "단어")).collect();
        assert!(lines(&long).iter().all(|c| c.text.chars().count() <= 36 && c.end - c.start <= 6.0));
    }
}

#[cfg(test)]
mod file_exports {
    use super::*;
    use ol_file::output::temp_in;
    struct Quiet;
    impl Progress for Quiet {
        fn report(&self, _: f64) {}
        fn cancelled(&self) -> bool {
            false
        }
    }
    #[test]
    fn pdf_pages_reopen() {
        let file = temp_in(&std::env::temp_dir(), "pdf").unwrap();
        let pages = MacMedia.text_pdf(&"한글 본문\n".repeat(140), file.path(), &Quiet).unwrap();
        assert!(pages > 1);
        assert_eq!(MacMedia.pdf_pages(file.path()).unwrap(), pages);
    }
    #[test]
    fn heic_reopens() {
        let dir = std::env::temp_dir();
        let mut bmp = temp_in(&dir, "bmp").unwrap();
        let mut data = vec![0u8; 54 + 128 * 128 * 3];
        data[..2].copy_from_slice(b"BM");
        for (pos, v) in [(2, data.len() as u32), (10, 54), (14, 40), (18, 128), (22, 128), (26, 1 + 24 * 65536)] {
            data[pos..pos + 4].copy_from_slice(&v.to_le_bytes());
        }
        bmp.write_all(&data).unwrap();
        let out = temp_in(&dir, "heic").unwrap();
        let result = MacMedia.encode_heic(bmp.path(), out.path(), 80);
        if !MacMedia.heic_supported() {
            assert_eq!(result.unwrap_err().code, AppError::unsupported("").code);
            assert_eq!(out.as_file().metadata().unwrap().len(), 0);
            return;
        }
        result.unwrap();
        assert_eq!(MacMedia.decode_image(out.path()).unwrap().width, 128);
    }
    #[test]
    fn flac_reopens() {
        let dir = std::env::temp_dir();
        let mut wav = temp_in(&dir, "wav").unwrap();
        let mut data = b"RIFF".to_vec();
        data.extend(96036u32.to_le_bytes());
        data.extend(b"WAVEfmt ");
        for v in [16u32, 65537, 48000, 96000, 16 * 65536 + 2] {
            data.extend(v.to_le_bytes());
        }
        data.extend(b"data");
        data.extend(96000u32.to_le_bytes());
        data.resize(96044, 0);
        wav.write_all(&data).unwrap();
        let anchor = temp_in(&dir, "tmp").unwrap();
        let room = anchor.path().with_extension("job");
        std::fs::create_dir(&room).unwrap();
        let out = room.join("out.flac");
        let result = MacMedia.export_flac(wav.path(), &out, &Quiet).and_then(|()| MacMedia.av_info(&out));
        std::fs::remove_dir_all(room).unwrap();
        // Every macOS we run on has this encoder; "not there" would mean that the question was asked wrongly.
        assert!(MacMedia.flac_supported());
        let seconds = result.unwrap().seconds;
        // The system counts whole packets of 4608 frames, so up to a tenth of a second is added to the real length.
        assert!((0.99..1.1).contains(&seconds), "{seconds}");
    }
}

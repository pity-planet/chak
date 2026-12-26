//! Media work the operating system does itself: rare image formats, PDF drawing, audio and video, speech.

use crate::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::path::Path;

fn missing<T>() -> AppResult<T> {
    Err(AppError::unsupported("이 운영체제에서는 아직 지원하지 않는 형식입니다."))
}

/// Straight (not premultiplied) 8-bit RGBA, top row first.
#[derive(Clone, PartialEq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvInfo {
    pub seconds: f64,
    pub has_audio: bool,
    pub video: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AvTarget {
    Mp4,
    /// Smaller H.264 video, at most 1280 points wide.
    Mp4Small,
    M4a,
    Wav,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AvJob {
    pub target: AvTarget,
    /// Start and end in seconds; `None` for the whole recording.
    pub range: Option<(f64, f64)>,
}

/// One subtitle line, times in seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

pub trait Progress: Send + Sync {
    fn job_id(&self) -> Option<u64> {
        None
    }
    fn step(&self, _message: &'static str) {}
    /// 0.0 to 1.0. Only called with values the engine really reported.
    fn report(&self, done: f64);
    fn cancelled(&self) -> bool;
    fn check(&self) -> AppResult<()> {
        if self.cancelled() {
            Err(AppError::new(crate::ErrorCode::Cancelled, "취소했습니다."))
        } else {
            Ok(())
        }
    }
}

/// Inputs are only ever read. Exports write to the given new path and nowhere else.
pub trait NativeMedia: Send + Sync {
    fn text_pdf_supported(&self) -> bool {
        false
    }
    fn text_pdf(&self, _text: &str, _output: &Path, _p: &dyn Progress) -> AppResult<u32> {
        missing()
    }
    fn heic_supported(&self) -> bool {
        false
    }
    fn encode_heic(&self, _png: &Path, _output: &Path, _quality: u8) -> AppResult<()> {
        missing()
    }
    fn flac_supported(&self) -> bool {
        false
    }
    fn export_flac(&self, _input: &Path, _output: &Path, _p: &dyn Progress) -> AppResult<()> {
        missing()
    }
    fn decode_image(&self, _path: &Path) -> AppResult<Bitmap> {
        missing()
    }
    fn pdf_pages(&self, _path: &Path) -> AppResult<u32> {
        missing()
    }
    /// `page` counts from 0. The longer side becomes `max_side` pixels, on white.
    fn render_pdf_page(&self, _path: &Path, _page: u32, _max_side: u32) -> AppResult<Bitmap> {
        missing()
    }
    /// The text a PDF page carries, not what is drawn on it.
    fn pdf_text(&self, _path: &Path, _page: u32) -> AppResult<String> {
        missing()
    }
    /// Letters seen in a picture, read on this computer.
    fn letters(&self, _picture: &Bitmap) -> AppResult<String> {
        missing()
    }
    /// A picture from near the start of a video.
    fn video_frame(&self, _path: &Path, _max_side: u32) -> AppResult<Bitmap> {
        missing()
    }
    fn av_info(&self, _path: &Path) -> AppResult<AvInfo> {
        missing()
    }
    fn av_export(&self, _input: &Path, _output: &Path, _job: &AvJob, _progress: &dyn Progress) -> AppResult<()> {
        missing()
    }
    /// On this computer only; refuses when the language would need a server.
    fn transcribe(&self, _input: &Path, _locale: &str, _progress: &dyn Progress) -> AppResult<Vec<Cue>> {
        missing()
    }
}

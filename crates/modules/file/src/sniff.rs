//! What a file really is, by its first bytes. The name only decides between look-alikes inside a ZIP.

use ol_core::{AppError, AppResult, ErrorCode};
use serde::Serialize;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Png,
    Jpeg,
    Webp,
    Gif,
    Bmp,
    Tiff,
    Heic,
    Pdf,
    Zip,
    /// MP4, MOV or M4A container.
    Mp4,
    Wav,
    Mp3,
    Flac,
    Ogg,
    Matroska,
    Aiff,
    Text,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Image,
    Pdf,
    Media,
    Text,
    Other,
}

impl Kind {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
            Self::Bmp => "image/bmp",
            Self::Tiff => "image/tiff",
            Self::Heic => "image/heic",
            Self::Pdf => "application/pdf",
            Self::Zip => "application/zip",
            Self::Mp4 => "application/mp4",
            Self::Wav => "audio/wav",
            Self::Mp3 => "audio/mpeg",
            Self::Flac => "audio/flac",
            Self::Ogg => "application/ogg",
            Self::Matroska => "video/x-matroska",
            Self::Aiff => "audio/aiff",
            Self::Text => "text/plain",
            Self::Other => "application/octet-stream",
        }
    }
    pub fn group(self) -> Group {
        match self {
            Self::Png | Self::Jpeg | Self::Webp | Self::Gif | Self::Bmp | Self::Tiff | Self::Heic => Group::Image,
            Self::Pdf => Group::Pdf,
            Self::Mp4 | Self::Wav | Self::Mp3 | Self::Flac | Self::Ogg | Self::Matroska | Self::Aiff => Group::Media,
            Self::Text => Group::Text,
            Self::Zip | Self::Other => Group::Other,
        }
    }
}

pub fn of_bytes(b: &[u8]) -> Kind {
    let at = |i: usize, s: &[u8]| b.get(i..i + s.len()) == Some(s);
    if at(0, b"\x89PNG\r\n\x1a\n") {
        Kind::Png
    } else if at(0, b"\xff\xd8\xff") {
        Kind::Jpeg
    } else if at(0, b"RIFF") && at(8, b"WEBP") {
        Kind::Webp
    } else if at(0, b"RIFF") && at(8, b"WAVE") {
        Kind::Wav
    } else if at(0, b"GIF87a") || at(0, b"GIF89a") {
        Kind::Gif
    } else if at(0, b"BM") && b.len() > 26 && at(6, &[0, 0, 0, 0]) {
        Kind::Bmp
    } else if at(0, b"II*\0") || at(0, b"MM\0*") {
        Kind::Tiff
    } else if at(4, b"ftyp") {
        match b.get(8..12) {
            Some(b"heic" | b"heix" | b"hevc" | b"mif1" | b"msf1" | b"heim" | b"heis" | b"avif") => Kind::Heic,
            _ => Kind::Mp4,
        }
    } else if b.get(..1024.min(b.len())).is_some_and(|h| h.windows(5).any(|w| w == b"%PDF-")) {
        Kind::Pdf
    } else if at(0, b"PK\x03\x04") || at(0, b"PK\x05\x06") {
        Kind::Zip
    } else if at(0, b"fLaC") {
        Kind::Flac
    } else if at(0, b"OggS") {
        Kind::Ogg
    } else if at(0, b"\x1a\x45\xdf\xa3") {
        Kind::Matroska
    } else if at(0, b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC")) {
        Kind::Aiff
    } else if at(0, b"ID3") || (b.len() > 2 && b[0] == 0xff && b[1] & 0xe6 == 0xe2) {
        Kind::Mp3
    } else if !b.is_empty() && !b.contains(&0) && std::str::from_utf8(trim_partial(b)).is_ok() {
        Kind::Text
    } else {
        Kind::Other
    }
}

/// The sample may end in the middle of a character.
fn trim_partial(b: &[u8]) -> &[u8] {
    match std::str::from_utf8(b) {
        Err(e) if e.error_len().is_none() => &b[..e.valid_up_to()],
        _ => b,
    }
}

/// Follows no links: a link could point anywhere, outside of what the user dropped.
pub fn of_file(path: &Path) -> AppResult<(Kind, u64)> {
    inspect_file(path).map(|(kind, size, _)| (kind, size))
}

pub fn inspect_file(path: &Path) -> AppResult<(Kind, u64, &'static str)> {
    let unreadable = |_| AppError::new(ErrorCode::NotFound, "파일을 읽을 수 없습니다.");
    let meta = path.symlink_metadata().map_err(unreadable)?;
    if meta.file_type().is_symlink() {
        return Err(AppError::new(
            ErrorCode::SecurityDenied,
            "바로가기 파일은 사용할 수 없습니다. 원본 파일을 추가하세요.",
        ));
    }
    if !meta.is_file() {
        return Err(AppError::invalid("파일만 추가할 수 있습니다."));
    }
    let mut head = Vec::new();
    std::fs::File::open(path).map_err(unreadable)?.take(4096).read_to_end(&mut head).map_err(unreadable)?;
    if meta.len() == 0 || head.len() as u64 != meta.len().min(4096) {
        return Err(AppError::invalid("파일이 비어 있거나 다른 앱이 바꾸는 중입니다."));
    }
    let kind = of_bytes(&head);
    let mime = match (kind, head.get(8..12)) {
        (Kind::Mp4, Some(b"M4A ")) => "audio/mp4",
        (Kind::Mp4, Some(b"qt  ")) => "video/quicktime",
        (Kind::Heic, Some(b"avif")) => "image/avif",
        (Kind::Matroska, _) if head.windows(4).any(|w| w == b"webm") => "video/webm",
        (Kind::Text, _) if head.starts_with(b"WEBVTT") => "text/vtt",
        _ => kind.mime(),
    };
    Ok((kind, meta.len(), mime))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn content_decides_not_the_name() {
        assert_eq!(of_bytes(b"\x89PNG\r\n\x1a\n...."), Kind::Png);
        assert_eq!(of_bytes(b"\0\0\0\x18ftypheic...."), Kind::Heic);
        assert_eq!(of_bytes(b"\0\0\0\x18ftypisom...."), Kind::Mp4);
        assert_eq!(of_bytes(b"RIFF\0\0\0\0WAVEfmt "), Kind::Wav);
        assert_eq!(of_bytes("한글 메모".as_bytes()), Kind::Text);
        assert_eq!(of_bytes(&"가나다".as_bytes()[..8]), Kind::Text);
        assert_eq!(of_bytes(b"MZ\x90\0\x03"), Kind::Other);
        assert_eq!(of_bytes(b""), Kind::Other);
    }
}

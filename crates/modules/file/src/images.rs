//! Decode, change and encode still images. Common formats in Rust, the rest through the operating system.

use crate::output;
use crate::sniff::Kind;
use image::codecs::{jpeg::JpegEncoder, png::PngEncoder};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Limits, RgbaImage};
use ol_core::media::{Bitmap, NativeMedia};
use ol_core::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::io::{BufReader, Write};
use std::path::Path;

/// About ten photos of 10 megapixels; larger ones are refused before any memory is taken.
pub const MAX_PIXELS: u64 = 100_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Heic,
}

impl ImageFormat {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Heic => "heic",
        }
    }
    pub fn kind(self) -> Kind {
        match self {
            Self::Png => Kind::Png,
            Self::Jpeg => Kind::Jpeg,
            Self::Webp => Kind::Webp,
            Self::Heic => Kind::Heic,
        }
    }
}

pub struct Picture {
    pub image: DynamicImage,
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
}

fn broken() -> AppError {
    AppError::invalid("이미지를 읽지 못했습니다. 파일이 손상됐거나 지원하지 않는 형식입니다.")
}

pub fn check_size(w: u32, h: u32) -> AppResult<()> {
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(AppError::invalid("이미지가 너무 큽니다. 1억 화소까지 사용할 수 있습니다."));
    }
    Ok(())
}

fn from_bitmap(b: Bitmap) -> AppResult<DynamicImage> {
    RgbaImage::from_raw(b.width, b.height, b.rgba).map(DynamicImage::ImageRgba8).ok_or_else(broken)
}

/// Loads the picture the way it is meant to be seen, with the camera's rotation applied.
pub fn load(path: &Path, kind: Kind, native: &dyn NativeMedia) -> AppResult<Picture> {
    if kind == Kind::Heic {
        let image = from_bitmap(native.decode_image(path)?)?;
        check_size(image.width(), image.height())?;
        return Ok(Picture { image, icc: None, exif: None });
    }
    let file = std::fs::File::open(path).map_err(|e| output::io(&e))?;
    let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format().map_err(|e| output::io(&e))?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 4 + (64 << 20));
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| broken())?;
    let (w, h) = decoder.dimensions();
    check_size(w, h)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let icc = decoder.icc_profile().ok().flatten();
    let exif = decoder.exif_metadata().ok().flatten();
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| broken())?;
    image.apply_orientation(orientation);
    Ok(Picture { image, icc, exif })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Encode {
    pub format: ImageFormat,
    /// 1 to 100; ignored by PNG.
    pub quality: u8,
    pub keep_metadata: bool,
}

/// JPEG has no transparency, so transparent parts become white.
fn flattened(image: &DynamicImage, bg: [u8; 3]) -> image::RgbImage {
    let rgba = image.to_rgba8();
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let over =
            |c: u8, b: u8| ((u32::from(c) * u32::from(a) + u32::from(b) * (255 - u32::from(a)) + 127) / 255) as u8;
        image::Rgb([over(r, bg[0]), over(g, bg[1]), over(b, bg[2])])
    })
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Options {
    pub background: Option<[u8; 3]>,
    pub keep_profile: Option<bool>,
}
impl Options {
    pub fn apply(&self, mut p: Picture) -> Picture {
        if let Some(bg) = self.background {
            p.image = flattened(&p.image, bg).into();
        }
        if self.keep_profile == Some(false) {
            p.icc = None;
        }
        p
    }
}
pub fn encode(p: &Picture, how: Encode, out: &mut impl Write) -> AppResult<()> {
    let failed = |_| AppError::internal("이미지를 저장하지 못했습니다.");
    let quality = how.quality.clamp(1, 100);
    match how.format {
        ImageFormat::Png => {
            let mut e = PngEncoder::new(out);
            if let Some(icc) = &p.icc {
                let _ = e.set_icc_profile(icc.clone());
            }
            if let Some(exif) = p.exif.as_ref().filter(|_| how.keep_metadata) {
                let _ = e.set_exif_metadata(without_rotation(exif));
            }
            let image = if p.image.color().has_alpha() {
                DynamicImage::ImageRgba8(p.image.to_rgba8())
            } else {
                DynamicImage::ImageRgb8(p.image.to_rgb8())
            };
            image.write_with_encoder(e).map_err(failed)
        }
        ImageFormat::Jpeg => {
            let mut e = JpegEncoder::new_with_quality(out, quality);
            if let Some(icc) = &p.icc {
                let _ = e.set_icc_profile(icc.clone());
            }
            if let Some(exif) = p.exif.as_ref().filter(|_| how.keep_metadata) {
                let _ = e.set_exif_metadata(without_rotation(exif));
            }
            flattened(&p.image, [255; 3]).write_with_encoder(e).map_err(failed)
        }
        ImageFormat::Heic => Err(AppError::invalid("이 컴퓨터에서는 HEIC로 저장할 수 없습니다.")),
        ImageFormat::Webp => {
            if p.icc.is_some() || (how.keep_metadata && p.exif.is_some()) {
                let mut encoder = image::codecs::webp::WebPEncoder::new_lossless(out);
                if let Some(v) = &p.icc {
                    encoder.set_icc_profile(v.clone()).map_err(|_| broken())?;
                }
                if let Some(v) = p.exif.as_ref().filter(|_| how.keep_metadata) {
                    encoder.set_exif_metadata(without_rotation(v)).map_err(|_| broken())?;
                }
                return DynamicImage::ImageRgba8(p.image.to_rgba8()).write_with_encoder(encoder).map_err(failed);
            }
            if p.image.width() > 16383 || p.image.height() > 16383 {
                return Err(AppError::invalid("WebP는 가로세로 16,383픽셀까지만 저장할 수 있습니다."));
            }
            let bytes = if p.image.color().has_alpha() {
                let i = p.image.to_rgba8();
                webp::Encoder::from_rgba(&i, i.width(), i.height()).encode(f32::from(quality)).to_vec()
            } else {
                let i = p.image.to_rgb8();
                webp::Encoder::from_rgb(&i, i.width(), i.height()).encode(f32::from(quality)).to_vec()
            };
            out.write_all(&bytes).map_err(|e| output::io(&e))
        }
    }
}

/// The pixels are already upright; a leftover rotation tag would turn them a second time.
fn without_rotation(exif: &[u8]) -> Vec<u8> {
    let mut copy = exif.to_vec();
    let _ = Orientation::remove_from_exif_chunk(&mut copy);
    copy
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Edit {
    pub crop: Option<Crop>,
    /// Quarter turns clockwise.
    pub turns: u8,
    pub mirror: bool,
    /// Longer side in pixels.
    pub max_side: Option<u32>,
}

/// Crop, then turn, then mirror, then shrink: the order in which the editor shows them.
pub fn edit(p: Picture, e: &Edit) -> AppResult<Picture> {
    let mut image = p.image;
    if let Some(c) = e.crop {
        let fits = c.w > 0
            && c.h > 0
            && c.x.checked_add(c.w).is_some_and(|r| r <= image.width())
            && c.y.checked_add(c.h).is_some_and(|b| b <= image.height());
        if !fits {
            return Err(AppError::invalid("자를 영역이 이미지 밖에 있습니다."));
        }
        image = image.crop_imm(c.x, c.y, c.w, c.h);
    }
    image = match e.turns % 4 {
        1 => image.rotate90(),
        2 => image.rotate180(),
        3 => image.rotate270(),
        _ => image,
    };
    if e.mirror {
        image = image.fliph();
    }
    if let Some(side) = e.max_side.filter(|s| *s > 0 && *s < image.width().max(image.height())) {
        image = image.resize(side, side, image::imageops::FilterType::Lanczos3);
    }
    Ok(Picture { image, ..p })
}

pub fn upscale(p: Picture, factor: u32) -> AppResult<Picture> {
    if !matches!(factor, 2 | 4) {
        return Err(AppError::invalid("2배와 4배로만 확대할 수 있습니다."));
    }
    let (w, h) = (p.image.width().saturating_mul(factor), p.image.height().saturating_mul(factor));
    check_size(w, h)?;
    Ok(Picture { image: p.image.resize_exact(w, h, image::imageops::FilterType::Lanczos3), ..p })
}

/// Opens a finished file again and makes sure it is what it claims to be.
pub fn verify(path: &Path, format: ImageFormat, size: (u32, u32)) -> AppResult<()> {
    let wrong = || AppError::internal("이미지를 제대로 저장하지 못했습니다. 다시 시도하세요.");
    if crate::sniff::of_file(path)?.0 != format.kind() {
        return Err(wrong());
    }
    let reader = ImageReader::open(path).and_then(ImageReader::with_guessed_format).map_err(|e| output::io(&e))?;
    if reader.into_dimensions().map_err(|_| wrong())? != size {
        return Err(wrong());
    }
    Ok(())
}

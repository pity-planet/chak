use super::*;
use image::{DynamicImage, Rgb, RgbImage};
use ol_file::images::{self, Encode, ImageFormat, Picture};
fn invalid() -> AppError {
    AppError::invalid("미리보기를 만들지 못했습니다.")
}
fn guard(w: u32, h: u32) -> AppResult<()> {
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 50_000_000 {
        return Err(invalid());
    }
    Ok(())
}
pub(crate) fn jpeg(b: &[u8]) -> AppResult<DynamicImage> {
    if !b.ends_with(&[255, 217]) {
        return Err(invalid());
    }
    let r = image::ImageReader::with_format(std::io::Cursor::new(b), image::ImageFormat::Jpeg);
    let (w, h) = r.into_dimensions().map_err(|_| invalid())?;
    guard(w, h)?;
    image::load_from_memory_with_format(b, image::ImageFormat::Jpeg).map_err(|_| invalid())
}
pub fn thumbnail(p: &Path, kind: Kind, side: u32, n: &dyn NativeMedia) -> AppResult<Vec<u8>> {
    guard(side, side)?;
    let (actual, _) = sniff::of_file(p)?;
    let img = match (kind, actual.group()) {
        (Kind::Image, Group::Image) => {
            if actual != sniff::Kind::Heic {
                let (w, h) = dimensions(p)?;
                guard(w, h)?
            }
            images::load(p, actual, n)?.image
        }
        (Kind::Pdf, Group::Pdf) => {
            let b = n.render_pdf_page(p, 0, side)?;
            guard(b.width, b.height)?;
            DynamicImage::ImageRgba8(image::RgbaImage::from_raw(b.width, b.height, b.rgba).ok_or_else(invalid)?)
        }
        (Kind::Video, Group::Media) => {
            let b = n.video_frame(p, side)?;
            guard(b.width, b.height)?;
            DynamicImage::ImageRgba8(image::RgbaImage::from_raw(b.width, b.height, b.rgba).ok_or_else(invalid)?)
        }
        (Kind::Text, Group::Text) => {
            let mut b = vec![];
            File::open(p).map_err(io)?.take(4096).read_to_end(&mut b).map_err(io)?;
            DynamicImage::ImageRgb8(text_page(&String::from_utf8_lossy(&b)))
        }
        _ => return Err(AppError::unsupported("미리보기를 지원하지 않는 형식입니다.")),
    };
    guard(img.width(), img.height())?;
    let mut out = vec![];
    images::encode(
        &Picture { image: img.thumbnail(side, side), icc: None, exif: None },
        Encode { format: ImageFormat::Jpeg, quality: 85, keep_metadata: false },
        &mut out,
    )?;
    Ok(out)
}
pub fn contact_sheet(items: &[(String, Vec<u8>)], columns: u32) -> AppResult<RgbImage> {
    if columns == 0 {
        return Err(invalid());
    }
    let count = u32::try_from(items.len()).map_err(|_| invalid())?;
    let cols = columns.min(count);
    if cols == 0 {
        return Err(invalid());
    }
    let w = cols.checked_mul(192).ok_or_else(invalid)?;
    let h = count.div_ceil(cols).checked_mul(192).ok_or_else(invalid)?;
    guard(w, h)?;
    let mut sheet = RgbImage::from_pixel(w, h, Rgb([255; 3]));
    for (i, (_, b)) in items.iter().enumerate() {
        let img = jpeg(b)?.thumbnail(184, 184).into_rgb8();
        let x = i as u32 % cols * 192 + (192 - img.width()) / 2;
        let y = i as u32 / cols * 192 + (192 - img.height()) / 2;
        image::imageops::replace(&mut sheet, &img, x.into(), y.into());
    }
    Ok(sheet)
}

// Compact 3 by 5 glyphs, one octal digit per row.
fn glyph(c: char) -> u16 {
    let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,:-!?/()";
    let rows = [
        0o25755, 0o65656, 0o34443, 0o65556, 0o74647, 0o74644, 0o34553, 0o55755, 0o72227, 0o11152, 0o55655, 0o44447,
        0o57755, 0o57775, 0o25552, 0o65644, 0o25573, 0o65655, 0o34216, 0o72222, 0o55557, 0o55552, 0o55775, 0o55255,
        0o55222, 0o71247, 0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71111, 0o75757, 0o75717,
        0o00002, 0o00024, 0o02020, 0o00700, 0o22202, 0o71202, 0o11244, 0o24442, 0o12221,
    ];
    alphabet.find(c.to_ascii_uppercase()).and_then(|i| rows.get(i)).copied().unwrap_or(0o75557)
}
fn text_page(s: &str) -> RgbImage {
    let mut page = RgbImage::from_pixel(512, 512, Rgb([250; 3]));
    let (mut x, mut y) = (16, 16);
    for c in s.chars() {
        if x > 476 || c == '\n' {
            x = 16;
            y += 32
        }
        if y > 476 {
            break;
        }
        if c == '\n' || c == '\r' {
            continue;
        }
        if c.is_whitespace() {
            x += 12;
            continue;
        }
        let mut draw = |bits: u16, dx: u32, dy: u32, sx: u32, sy: u32| {
            for i in 0..15 {
                if bits & (1 << (14 - i)) != 0 {
                    for a in 0..sx {
                        for b in 0..sy {
                            page.put_pixel(x + dx + i % 3 * sx + a, y + dy + i / 3 * sy + b, Rgb([30, 40, 55]));
                        }
                    }
                }
            }
        };
        if ('가'..='힣').contains(&c) {
            let jamo = [
                0o71111, 0o75555, 0o44447, 0o74447, 0o76667, 0o71747, 0o75557, 0o55757, 0o77777, 0o22255, 0o22755,
                0o25552, 0o72255, 0o77255, 0o27255, 0o71711, 0o74747, 0o75557, 0o27252,
            ];
            let vowels = [
                0o44744, 0o55755, 0o47474, 0o57575, 0o11711, 0o55755, 0o17171, 0o57575, 0o00227, 0o11357, 0o55757,
                0o11557, 0o00557, 0o72200, 0o75311, 0o75755, 0o75511, 0o75500, 0o00700, 0o11117, 0o22222,
            ];
            let finals = [0, 0, 1, 0, 2, 2, 2, 3, 5, 5, 5, 5, 5, 5, 5, 5, 6, 7, 7, 9, 10, 11, 12, 14, 15, 16, 17, 18];
            let code = c as usize - 0xac00;
            let v = code / 28 % 21;
            let t = code % 28;
            if matches!(v, 8 | 12 | 13 | 17 | 18) {
                draw(jamo[code / 588], 3, 0, 5, 2);
                draw(vowels[v], 3, 10, 5, 1)
            } else {
                draw(jamo[code / 588], 0, 0, 4, 3);
                draw(vowels[v], 14, 0, 3, 3)
            }
            if t != 0 {
                draw(jamo[finals[t]], 3, 17, 5, 2)
            }
            x += 28;
        } else {
            draw(glyph(c), 0, 2, 4, 4);
            x += 16;
        }
    }
    page
}

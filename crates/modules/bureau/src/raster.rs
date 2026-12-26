use super::*;
use ol_core::media::Bitmap;

// Page starts at one. Coordinates are thousandths of the page from the top left: a line of text is about fourteen high.
const WHOLE: u32 = 1000;
fn erase(image: &mut Bitmap, area: [u32; 5]) -> AppResult<()> {
    let [_, x, y, right, bottom] = area;
    if x >= right || y >= bottom || right > WHOLE || bottom > WHOLE {
        return Err(AppError::invalid("가릴 영역이 비어 있거나 쪽 밖에 있습니다."));
    }
    let (w, h) = (image.width, image.height);
    if w == 0 || h == 0 || w > 3000 || h > 3000 || image.rgba.len() != (w * h * 4) as usize {
        return Err(bad());
    }
    for row in y * h / WHOLE..(bottom * h).div_ceil(WHOLE) {
        let start = ((row * w + x * w / WHOLE) * 4) as usize;
        let end = ((row * w + (right * w).div_ceil(WHOLE)) * 4) as usize;
        image.rgba.get_mut(start..end).ok_or_else(bad)?.fill(255);
    }
    Ok(())
}
pub fn raster(
    path: &Path,
    native: &dyn NativeMedia,
    areas: &[[u32; 5]],
    progress: &dyn Progress,
) -> AppResult<PathBuf> {
    if detect(path)? != Pdf {
        return Err(AppError::invalid("암호로 보호된 PDF는 사용할 수 없습니다."));
    }
    let count = native.pdf_pages(path)?;
    if count == 0
        || count > 500
        || areas.is_empty()
        || areas.len() > 1000
        || areas.iter().any(|a| a[0] == 0 || a[0] > count)
    {
        return Err(AppError::invalid("500쪽 이하의 PDF에서 가릴 영역을 지정하세요."));
    }
    let mut pages = vec![];
    let mut size = 0;
    for page in 1..=count {
        progress.check()?;
        let mut image = native.render_pdf_page(path, page - 1, 2400)?;
        for area in areas.iter().filter(|a| a[0] == page) {
            erase(&mut image, *area)?
        }
        let mut encoder = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
        let rgb: Vec<_> = image.rgba.as_chunks::<4>().0.iter().flat_map(|c| c.iter().take(3).copied()).collect();
        check(encoder.write_all(&rgb))?;
        let bytes = check(encoder.finish())?;
        size += bytes.len();
        if size > 100_000_000 {
            return Err(AppError::invalid("만든 PDF가 너무 커서 저장할 수 없습니다."));
        }
        pages.push((bytes, image.width, image.height));
        progress.report(f64::from(page) / f64::from(count));
    }
    let mut doc = pdf::from_jpegs(&pages);
    for obj in doc.objects.values_mut() {
        if let Ok(s) = obj.as_stream_mut()
            && s.dict.has(b"Filter")
        {
            s.dict.set("Filter", "FlateDecode");
        }
    }
    let dir = path.parent().ok_or_else(bad)?;
    let mut tmp = output::temp_in(dir, "pdf")?;
    check(doc.save_to(&mut tmp))?;
    check(tmp.flush())?;
    let saved = pdf::open(tmp.path())?;
    let fail = || AppError::invalid("PDF에 글자나 다른 정보가 남았는지 확인하지 못했습니다.");
    if saved.get_pages().len() != pages.len()
        || saved.trailer.has(b"Info")
        || saved.catalog().map_err(|_| fail())?.has(b"Metadata")
    {
        return Err(fail());
    }
    for (i, (n, id)) in saved.get_pages().into_iter().enumerate() {
        progress.check()?;
        let (bytes, w, h) = pages.get(i).ok_or_else(fail)?;
        let command = format!("q {} 0 0 {} 0 0 cm /I Do Q", f64::from(*w) / 2., f64::from(*h) / 2.);
        if saved.get_page_content(id).trim_ascii_end() != command.as_bytes()
            || !native.pdf_text(tmp.path(), n - 1)?.trim().is_empty()
        {
            return Err(fail());
        }
        let obj = saved
            .get_dictionary(id)
            .and_then(|d| d.get(b"Resources")?.as_dict()?.get(b"XObject")?.as_dict()?.get(b"I")?.as_reference())
            .map_err(|_| fail())?;
        if &saved.get_object(obj).and_then(|o| o.as_stream()).map_err(|_| fail())?.content != bytes {
            return Err(fail());
        }
    }
    output::keep(tmp, dir, "가린 문서", "pdf")
}
#[test]
fn bounds() {
    let mut b = Bitmap { width: 2, height: 1, rgba: vec![1; 8] };
    assert!(erase(&mut b, [1, 500, 0, 1000, 1000]).is_ok());
    assert_eq!(b.rgba, [1, 1, 1, 1, 255, 255, 255, 255]);
    assert!(erase(&mut b, [1, 0, 0, 1001, 50]).is_err());
}

#[test]
fn fractional_redaction_covers_every_touched_pixel_including_alpha() {
    let mut b = Bitmap { width: 4, height: 4, rgba: vec![0; 64] };
    erase(&mut b, [1, 499, 499, 501, 501]).unwrap();
    let mut expected = vec![0; 64];
    expected[20..28].fill(255);
    expected[36..44].fill(255);
    assert_eq!(b.rgba, expected);
}

#[test]
fn invalid_redactions_never_partially_modify_the_page() {
    let mut b = Bitmap { width: 2, height: 2, rgba: vec![7; 16] };
    for area in [[1, 1, 0, 1, 1000], [1, 0, 900, 1000, 899], [1, 0, 0, 1000, u32::MAX]] {
        assert!(erase(&mut b, area).is_err());
        assert_eq!(b.rgba, [7; 16]);
    }
    b.rgba.pop();
    assert!(erase(&mut b, [1, 0, 0, 1000, 1000]).is_err());
    assert_eq!(b.rgba, [7; 15]);
}

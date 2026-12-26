//! PDF building, splitting, merging and shrinking. Protected files are refused, never unlocked.

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use ol_core::{AppError, AppResult, ErrorCode};
use std::collections::BTreeMap;
use std::path::Path;

fn broken() -> AppError {
    AppError::invalid("PDF를 읽지 못했습니다. 파일이 손상됐을 수 있습니다.")
}

pub fn open(path: &Path) -> AppResult<Document> {
    let doc = Document::load(path).map_err(|_| broken())?;
    if doc.is_encrypted() || doc.was_encrypted() {
        return Err(AppError::new(ErrorCode::SecurityDenied, "암호나 권한으로 보호된 PDF는 사용할 수 없습니다."));
    }
    if doc.get_pages().is_empty() {
        return Err(broken());
    }
    Ok(doc)
}

/// One page per JPEG, at 144 pixels per inch.
pub fn from_jpegs(pages: &[(Vec<u8>, u32, u32)]) -> Document {
    let mut doc = Document::with_version("1.5");
    let tree = doc.new_object_id();
    let mut kids = Vec::new();
    for (jpeg, w, h) in pages {
        let (pw, ph) = (f64::from(*w) / 2.0, f64::from(*h) / 2.0);
        let image = doc.add_object(
            Stream::new(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(*w), "Height" => i64::from(*h),
                    "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode",
                },
                jpeg.clone(),
            )
            .with_compression(false),
        );
        let content =
            doc.add_object(Stream::new(Dictionary::new(), format!("q {pw} 0 0 {ph} 0 0 cm /I Do Q").into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => tree, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(pw), Object::Real(ph)],
            "Resources" => dictionary! { "XObject" => dictionary! { "I" => image } },
        });
        kids.push(Object::from(page));
    }
    let count = kids.len() as i64;
    doc.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    doc
}

/// "1-3, 5" as a list of ranges, each becoming its own file.
pub fn parse_ranges(text: &str, pages: u32) -> AppResult<Vec<(u32, u32)>> {
    let wrong = || AppError::invalid(format!("쪽 범위를 ‘1-3, 5’처럼 입력하세요. 이 문서는 {pages}쪽입니다."));
    let mut out = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let (a, b): (u32, u32) = (a.trim().parse().map_err(|_| wrong())?, b.trim().parse().map_err(|_| wrong())?);
        if a == 0 || a > b || b > pages {
            return Err(wrong());
        }
        out.push((a, b));
    }
    if out.is_empty() || out.len() > 200 {
        return Err(wrong());
    }
    Ok(out)
}

pub fn extract(doc: &Document, (first, last): (u32, u32)) -> Document {
    let mut part = doc.clone();
    let others: Vec<u32> = doc.get_pages().keys().copied().filter(|p| *p < first || *p > last).collect();
    part.delete_pages(&others);
    part.prune_objects();
    part
}

type PageValues = Vec<(&'static [u8], Object)>;

/// Joins documents in order. Bookmarks and forms of the parts are not carried over.
pub fn merge(parts: Vec<Document>) -> AppResult<Document> {
    let mut objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut pages: Vec<ObjectId> = Vec::new();
    let mut next = 1;
    for mut d in parts {
        // Page attributes may be inherited from the tree that is about to go away.
        let inherited: Vec<(ObjectId, PageValues)> = d
            .get_pages()
            .values()
            .map(|id| {
                (
                    *id,
                    [&b"MediaBox"[..], b"CropBox", b"Resources", b"Rotate"]
                        .iter()
                        .filter_map(|k| Some((*k, inherited(&d, *id, k)?)))
                        .collect(),
                )
            })
            .collect();
        for (id, values) in inherited {
            if let Ok(page) = d.get_object_mut(id).and_then(Object::as_dict_mut) {
                for (k, v) in values {
                    page.set(k, v);
                }
            }
        }
        d.renumber_objects_with(next);
        next = d.max_id + 1;
        pages.extend(d.get_pages().into_values());
        objects.extend(d.objects);
    }
    let mut doc = Document::with_version("1.7");
    doc.objects = objects;
    doc.max_id = next;
    let tree = doc.new_object_id();
    for id in &pages {
        doc.get_object_mut(*id).and_then(Object::as_dict_mut).map_err(|_| broken())?.set("Parent", tree);
    }
    let kids: Vec<Object> = pages.iter().map(|p| (*p).into()).collect();
    let count = kids.len() as i64;
    doc.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    doc.prune_objects();
    doc.renumber_objects();
    Ok(doc)
}

fn inherited(d: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut at = page;
    for _ in 0..32 {
        let dict = d.get_dictionary(at).ok()?;
        if let Ok(v) = dict.get(key) {
            return Some(v.clone());
        }
        at = dict.get(b"Parent").and_then(Object::as_reference).ok()?;
    }
    None
}

/// Re-encodes embedded photos and packs the rest. Text and vector drawings are untouched.
pub fn shrink(doc: &mut Document, quality: u8, max_side: u32) -> usize {
    let mut changed = 0;
    for object in doc.objects.values_mut() {
        let Object::Stream(s) = object else { continue };
        let name = |k: &[u8]| s.dict.get(k).and_then(Object::as_name).ok();
        let plain_photo = name(b"Subtype") == Some(b"Image")
            && name(b"Filter") == Some(b"DCTDecode")
            && name(b"ColorSpace") == Some(b"DeviceRGB")
            && s.dict.get(b"Decode").is_err();
        if !plain_photo {
            continue;
        }
        let Ok(photo) = image::load_from_memory_with_format(&s.content, image::ImageFormat::Jpeg) else { continue };
        let side = photo.width().max(photo.height());
        let photo = if side > max_side {
            photo.resize(max_side, max_side, image::imageops::FilterType::Lanczos3)
        } else {
            photo
        };
        let mut out = Vec::new();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
        if photo.to_rgb8().write_with_encoder(encoder).is_err() || out.len() >= s.content.len() {
            continue;
        }
        s.dict.set("Width", i64::from(photo.width()));
        s.dict.set("Height", i64::from(photo.height()));
        s.set_content(out);
        changed += 1;
    }
    doc.prune_objects();
    doc.compress();
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_ranges() {
        assert_eq!(parse_ranges("1-3, 5", 9).unwrap(), [(1, 3), (5, 5)]);
        for bad in ["", "0", "3-1", "1-10", "a", "1-", ","] {
            assert!(parse_ranges(bad, 9).is_err(), "{bad}");
        }
    }
}

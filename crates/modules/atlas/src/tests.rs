#![allow(clippy::unwrap_used)]
use super::*;
use tempfile::tempdir;
struct Native;
impl NativeMedia for Native {}
fn asset(p: &Path) -> Asset {
    let (kind, facts, seen) = inspect(p, &Native).unwrap();
    Asset {
        original: None,
        id: "one".into(),
        title: "한글 사진".into(),
        target: Target::File(p.into()),
        kind,
        tags: ["산".into()].into(),
        collections: ["여행".into()].into(),
        rating: 4,
        note: "메모".into(),
        project_ids: ["A".into(), "B".into()].into(),
        added_at: "2026-01-01".into(),
        facts,
        seen,
    }
}
#[test]
fn roots() {
    let d = tempdir().unwrap();
    let p = d.path().join("a.txt");
    fs::write(&p, "one").unwrap();
    let mut a = asset(&p);
    let old = d.path().join("old");
    a.target = Target::File(old.join("a.txt"));
    assert!(remap(&a, &old, d.path()).unwrap().is_some());
    assert!(remap(&a, &d.path().join("ol"), d.path()).unwrap().is_none());
    fs::write(&p, "two").unwrap();
    assert!(remap(&a, &old, d.path()).is_err());
    a.kind = Kind::Folder;
    a.target = Target::File(d.path().into());
    assert!(check(&a).is_ok());
    assert_eq!(state(&a), State::Unchanged);
}
#[test]
fn mixed() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("a.jpg");
    fs::write(&p, "한글ABC").unwrap();
    let time = p.metadata().unwrap().modified().unwrap();
    let a = asset(&p);
    check(&a).unwrap();
    assert_eq!(a.kind, Kind::Text);
    assert_eq!(a.facts.characters, Some(5));
    let jpg = thumbnail(&p, a.kind, 100, &Native).unwrap();
    assert_eq!(p.metadata().unwrap().modified().unwrap(), time);
    assert_eq!(fs::read(&p).unwrap(), "한글ABC".as_bytes());
    let img = dir.path().join("b.txt");
    fs::write(&img, &jpg).unwrap();
    let b = asset(&img);
    assert_eq!(b.kind, Kind::Image);
    assert_eq!(b.facts.width, Some(100));
    let thumb = thumbnail(&img, b.kind, 50, &Native).unwrap();
    let sheet = contact_sheet(&[("a".into(), jpg), ("b".into(), thumb)], 2).unwrap();
    assert_eq!(sheet.dimensions(), (384, 192));
    let link = Asset {
        kind: Kind::Link,
        target: Target::Link("https://example.org".into()),
        seen: Seen::default(),
        facts: Facts::default(),
        ..a.clone()
    };
    check(&link).unwrap();
    let mut json = serde_json::to_value(&a).unwrap();
    json["seen"]["extra"] = true.into();
    assert!(serde_json::from_value::<Asset>(json).is_err());
    let items = [a, b, link];
    assert_eq!(same_target(&items, &items[2].target), Some(2));
    assert_eq!(
        search(
            &items,
            &Query {
                text: "ㅎㄱ".into(),
                kinds: [Kind::Image].into(),
                project: Some("B".into()),
                ..Default::default()
            }
        ),
        [1]
    );
}
#[test]
fn moved() {
    let d = tempdir().unwrap();
    let p = d.path().join("p");
    fs::write(&p, "abcd").unwrap();
    let a = asset(&p);
    assert_eq!(state(&a), State::Unchanged);
    fs::write(&p, "abce").unwrap();
    assert_eq!(state(&a), State::Changed);
    assert_eq!(relink(&a, &p).unwrap_err().code, ErrorCode::Conflict);
    fs::remove_file(&p).unwrap();
    assert_eq!(state(&a), State::Missing);
    let sub = d.path().join("1/2/3/4");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("deep"), "abcd").unwrap();
    let new = d.path().join("1/2/3/new");
    fs::write(&new, "abcd").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&new, d.path().join("link")).unwrap();
    assert_eq!(find_moved(std::slice::from_ref(&a), d.path()), [(a.id.clone(), new.clone())]);
    assert_eq!(state(&relink(&a, &new).unwrap()), State::Unchanged)
}
#[test]
fn cache_limit() {
    let d = tempdir().unwrap();
    let p = d.path().join("src");
    fs::write(&p, "abc").unwrap();
    let jpg = thumbnail(&p, Kind::Text, 80, &Native).unwrap();
    let s = seen(&p).unwrap();
    let dir = d.path().join("cache");
    let mut c = Cache::open(&dir, 2 * jpg.len() as u64).unwrap();
    c.put("a", &s, 80, &jpg).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(15));
    c.put("b", &s, 80, &jpg).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(15));
    assert!(c.get("a", &s, 80).is_some());
    c.put("../c", &s, 80, &jpg).unwrap();
    assert!(c.get("b", &s, 80).is_none());
    assert!(c.get("a", &s, 80).is_some());
    for e in dir.read_dir().unwrap() {
        fs::write(e.unwrap().path(), "bad").unwrap()
    }
    assert!(c.get("a", &s, 80).is_none());
    #[cfg(unix)]
    {
        fs::rename(&dir, d.path().join("old")).unwrap();
        std::os::unix::fs::symlink(d.path(), &dir).unwrap();
        assert!(c.put("a", &s, 80, &jpg).is_err());
    }
    assert_eq!(fs::read(p).unwrap(), b"abc")
}
#[cfg(unix)]
#[test]
fn denied() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempdir().unwrap();
    let p = d.path().join("private");
    fs::write(&p, "private").unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o000)).unwrap();
    let result = inspect(&p, &Native);
    fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(result.unwrap_err().code, ErrorCode::PermissionDenied)
}
#[test]
fn csv() {
    let d = tempdir().unwrap();
    let p = d.path().join("p");
    fs::write(&p, "abc").unwrap();
    let mut a = asset(&p);
    for prefix in ["=", "+", "-", "@"] {
        a.title = format!("{prefix}a,\"b");
        assert!(manifest_csv(&[&a]).contains(&format!("\"'{prefix}a,\"\"b\"")))
    }
    a.rating = 6;
    assert!(check(&a).is_err())
}
#[test]
fn oversized() {
    let d = tempdir().unwrap();
    let p = d.path().join("large");
    let mut b = b"GIF89a".to_vec();
    b.extend(10000u16.to_le_bytes());
    b.extend(5001u16.to_le_bytes());
    b.extend([128, 0, 0, 0, 0, 0, 255, 255, 255, 44, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 68, 1, 0, 59]);
    fs::write(&p, b).unwrap();
    assert_eq!(dimensions(&p).unwrap(), (10000, 5001));
    assert!(thumbnail(&p, Kind::Image, 100, &Native).is_err())
}
#[test]
fn wav() {
    let d = tempdir().unwrap();
    let p = d.path().join("wav");
    for (code, width, data) in [
        (1u16, 1u16, vec![128, 0]),
        (1, 2, vec![0, 0, 0, 128]),
        (1, 3, vec![0, 0, 0, 0, 0, 128]),
        (1, 4, vec![0, 0, 0, 0, 0, 0, 0, 128]),
        (3, 4, vec![0, 0, 0, 0, 0, 0, 128, 191]),
    ] {
        let mut b = b"RIFF".to_vec();
        let len = data.len() as u32;
        b.extend((36 + len).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0");
        b.extend(code.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(8000u32.to_le_bytes());
        b.extend((8000 * u32::from(width)).to_le_bytes());
        b.extend(width.to_le_bytes());
        b.extend((width * 8).to_le_bytes());
        b.extend(b"data");
        b.extend(len.to_le_bytes());
        b.extend(data);
        fs::write(&p, &b).unwrap();
        assert_eq!(waveform(&p, 2).unwrap(), [0., 1.]);
        assert_eq!(fs::read(&p).unwrap(), b);
        assert_eq!(asset(&p).facts.seconds, None);
    }
}
#[test]
fn native_media() {
    use ol_core::media::{AvInfo, Bitmap};
    struct Mock;
    impl NativeMedia for Mock {
        fn av_info(&self, _: &Path) -> AppResult<AvInfo> {
            Ok(AvInfo { seconds: 2.5, has_audio: true, video: Some((40, 30)) })
        }
        fn render_pdf_page(&self, _: &Path, page: u32, side: u32) -> AppResult<Bitmap> {
            assert_eq!((page, side), (0, 64));
            Ok(Bitmap { width: 64, height: 32, rgba: vec![255; 64 * 32 * 4] })
        }
    }
    let d = tempdir().unwrap();
    let p = d.path().join("media");
    fs::write(&p, b"\0\0\0\x18ftypisom").unwrap();
    let (k, f, _) = inspect(&p, &Mock).unwrap();
    assert_eq!((k, f.seconds, f.width, f.height), (Kind::Video, Some(2.5), Some(40), Some(30)));
    assert!(matches!(thumbnail(&p,k,64,&Mock),Err(e) if e.code==ErrorCode::Unsupported));
    let mut b = vec![];
    image::codecs::jpeg::JpegEncoder::new(&mut b).encode(&[255; 12], 2, 2, image::ExtendedColorType::Rgb8).unwrap();
    ol_file::pdf::from_jpegs(&[(b, 2, 2)]).save(&p).unwrap();
    let (k, f, _) = inspect(&p, &Mock).unwrap();
    assert_eq!((k, f.pages), (Kind::Pdf, Some(1)));
    assert!(preview::jpeg(&thumbnail(&p, k, 64, &Mock).unwrap()).is_ok());
}
#[test]
fn split_utf8_and_audio_brand() {
    let d = tempdir().unwrap();
    let p = d.path().join("file");
    fs::write(&p, format!("{}한글", "a".repeat(16383))).unwrap();
    assert_eq!(asset(&p).facts.characters, Some(16385));
    fs::write(&p, b"\0\0\0\x18ftypM4A ").unwrap();
    assert_eq!(asset(&p).kind, Kind::Audio);
}

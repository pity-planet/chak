#![allow(clippy::unwrap_used)]
use super::*;
struct Nothing;
impl NativeMedia for Nothing {}
fn put(p: &Path, data: &[u8]) {
    fs::write(p, data).unwrap();
    File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(SystemTime::now() - std::time::Duration::from_secs(10))
        .unwrap();
}
fn setup() -> (tempfile::TempDir, Rule) {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path().join("in");
    fs::create_dir(&folder).unwrap();
    put(&folder.join("a.txt"), b"hello");
    (
        d,
        Rule {
            id: "id".into(),
            name: "rule".into(),
            folder,
            on: true,
            conditions: vec![Condition::Extension(vec!["txt".into()])],
            action: Action::Rename { template: "new.txt".into() },
        },
    )
}
fn steps(r: &Rule) -> Vec<Step> {
    plan(r, &scan(r).unwrap())
}
fn apply(s: &[Step], r: &Rule) -> Result {
    run(s, &r.action, &mut |_| Ok(()), &Nothing, &|| false).remove(0)
}
#[test]
fn content_conditions() {
    let (_d, mut r) = setup();
    r.conditions = vec![Condition::Mime("text/plain".into()), Condition::LargerThan(4), Condition::SmallerThan(6)];
    assert_eq!(steps(&r).len(), 1);
    r.conditions.push(Condition::SmallerThan(5));
    assert!(steps(&r).is_empty());
    put(&r.folder.join("a.txt"), b"\x89PNG\r\n\x1a\n");
    r.conditions = vec![Condition::Mime("image/png".into()), Condition::OcrContains("계약".into())];
    assert_eq!(scan_with(&r, |_| Ok("계약서".into())).unwrap().len(), 1);
    assert!(scan_with(&r, |_| Ok("사진".into())).unwrap().is_empty());
}
#[test]
fn archive_and_tag() {
    let (_d, mut r) = setup();
    for action in [Action::Archive, Action::Tag { label: "회계".into() }] {
        r.action = action;
        let e = apply(&steps(&r), &r).unwrap();
        let bytes = fs::read(&e.to).unwrap();
        if r.action == Action::Archive {
            assert_eq!(&bytes[512..517], b"hello");
            assert_eq!(bytes.len(), 2048);
            assert_eq!(&bytes[257..262], b"ustar")
        } else {
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["tag"], "회계")
        }
        assert!(matches!(undo(&[e]).first(), Some(Ok(Undo::TrashCandidate(_)))));
        assert_eq!(fs::read(r.folder.join("a.txt")).unwrap(), b"hello");
    }
}
#[test]
fn named_copy_preserves_original() {
    let (_d, r) = setup();
    let mut list = steps(&r);
    list[0].keep_original();
    let e = apply(&list, &r).unwrap();
    assert!(e.copy);
    assert_eq!(fs::read(&e.from).unwrap(), fs::read(&e.to).unwrap());
    assert!(matches!(undo(&[e]).first(), Some(Ok(Undo::TrashCandidate(_)))));
}
#[test]
fn plan_changes_with_file_or_destination() {
    let (_d, r) = setup();
    let view = || serde_json::to_string(&steps(&r)[0].state()).unwrap();
    let first = view();
    put(&r.folder.join("a.txt"), b"different");
    let second = view();
    assert_ne!(first, second);
    put(&r.folder.join("new.txt"), b"exists");
    assert_ne!(second, view());
}
#[test]
fn collisions() {
    let (_d, r) = setup();
    put(&r.folder.join("new.txt"), b"x");
    let s = steps(&r);
    assert!(s[0].to.ends_with("new (2).txt"));
    assert!(s[1].to.ends_with("new (3).txt"));
    fs::write(&s[0].to, "other").unwrap();
    let res = run(&s, &r.action, &mut |_| Ok(()), &Nothing, &|| false);
    assert!(res[0].is_err() && res[1].is_ok());
    assert_eq!(fs::read(&s[0].to).unwrap(), b"other");
}
#[test]
fn journal_and_change() {
    let (_d, r) = setup();
    let s = steps(&r);
    assert!(run(&s, &r.action, &mut |_| Err(err()), &Nothing, &|| false)[0].is_err());
    fs::write(&s[0].from, "different").unwrap();
    assert!(apply(&s, &r).is_err());
    assert!(!s[0].to.exists());
}
#[cfg(unix)]
#[test]
fn swapped() {
    let (d, r) = setup();
    let s = steps(&r);
    let p = &s[0].from;
    let other = d.path().join("other");
    fs::rename(p, &other).unwrap();
    std::os::unix::fs::symlink(other, p).unwrap();
    assert!(apply(&s, &r).is_err());
}
#[test]
fn reverse() {
    let (_d, r) = setup();
    let e = apply(&steps(&r), &r).unwrap();
    fs::write(&e.from, "occupied").unwrap();
    assert!(undo(std::slice::from_ref(&e))[0].is_err());
    fs::remove_file(&e.from).unwrap();
    assert!(undo(&[e])[0].is_ok());
    let e = apply(&steps(&r), &r).unwrap();
    fs::write(&e.to, "edited").unwrap();
    assert!(undo(&[e])[0].is_err());
}
#[test]
fn copy() {
    let (d, mut r) = setup();
    r.action = Action::CopyTo { folder: d.path().into() };
    let e = apply(&steps(&r), &r).unwrap();
    assert!(matches!(undo(std::slice::from_ref(&e))[0], Ok(Undo::TrashCandidate(_))));
    assert!(e.to.exists() && e.from.exists());
}
#[test]
fn filters() {
    let (_d, mut r) = setup();
    r.conditions = vec![Condition::WrongExtension];
    for n in ["a.jpg", "~$x.jpg", ".hidden.jpg", "x.part", "x.download", "x.tmp", "x.crdownload"] {
        put(&r.folder.join(n), b"%PDF-1.4")
    }
    fs::write(r.folder.join("fresh.jpg"), b"%PDF-").unwrap();
    assert_eq!(scan(&r).unwrap().len(), 1);
}
#[test]
fn duplicate() {
    let (_d, r) = setup();
    fs::hard_link(r.folder.join("a.txt"), r.folder.join("b")).unwrap();
    put(&r.folder.join("c"), b"hello");
    let g = duplicates(&[r.folder], &|| false).unwrap();
    assert_eq!(g[0].files.len(), 2);
}
#[cfg(unix)]
#[test]
fn permission() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, r) = setup();
    fs::set_permissions(&r.folder, fs::Permissions::from_mode(0o0)).unwrap();
    let result = scan(&r);
    fs::set_permissions(&r.folder, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result.is_err());
}
#[test]
fn names() {
    assert_eq!(suggest_name("한글?", "2026-01-01".into(), "txt"), "2026-01-01 한글.txt");
    assert!(!valid("CON.txt"));
    assert_eq!(date(UNIX_EPOCH), "1970-01-01");
    let (_d, mut r) = setup();
    r.action = Action::MoveTo { folder: r.folder.clone() };
    assert!(check(&r).is_err());
}

#[test]
fn system_folders_are_off_limits() {
    for p in ["/", "/System/Library/Fonts", "/Library/Fonts", "/Applications", "/usr/bin", "/Users"] {
        assert!(folder(Path::new(p)).is_err(), "{p}");
    }
    assert!(!within("/libraryx", "/library") && within("/library", "/library"));
    let home = std::env::home_dir().unwrap();
    assert!(folder(&home).is_err());
}

#[test]
fn days_are_the_users_own() {
    // The same wall clock time gives the same day, wherever the test runs.
    let noon = UNIX_EPOCH + std::time::Duration::from_secs(1_798_156_800);
    let shift = ahead(1_798_156_800);
    let same_wall_time = noon - std::time::Duration::from_secs(shift.max(0).unsigned_abs());
    assert_eq!(local_day(same_wall_time), "2026-12-25");
}

#[test]
fn pictures_get_another_format() {
    let (_d, mut r) = setup();
    let from = r.folder.join("그림.png");
    let picture = images::Picture { image: image::DynamicImage::new_rgb8(9, 7), icc: None, exif: None };
    let mut png = vec![];
    images::encode(
        &picture,
        images::Encode { format: images::ImageFormat::Png, quality: 90, keep_metadata: false },
        &mut png,
    )
    .unwrap();
    put(&from, &png);
    put(&r.folder.join("글.png"), b"not a picture");
    r.conditions = vec![Condition::Extension(vec!["png".into(), "webp".into()])];
    r.action = Action::ConvertTo { format: images::ImageFormat::Webp };
    let s = steps(&r);
    assert_eq!(s.len(), 1);
    let e = apply(&s, &r).unwrap();
    assert!(e.to.ends_with("그림.webp") && e.made && !e.copy);
    assert_eq!(fs::read(&from).unwrap(), png);
    assert_eq!(sniff::of_file(&e.to).unwrap().0, sniff::Kind::Webp);
    assert!(matches!(undo(std::slice::from_ref(&e))[0], Ok(Undo::TrashCandidate(_))));
    // Without the original, the new one stays.
    fs::remove_file(&from).unwrap();
    assert!(undo(std::slice::from_ref(&e))[0].is_err());
}

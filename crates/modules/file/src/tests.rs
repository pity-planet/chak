use super::*;
use image::{DynamicImage, GenericImageView, Rgba, RgbaImage};

struct Quiet;
impl Progress for Quiet {
    fn report(&self, _: f64) {}
    fn cancelled(&self) -> bool {
        false
    }
}
struct Stopped;
impl Progress for Stopped {
    fn report(&self, _: f64) {}
    fn cancelled(&self) -> bool {
        true
    }
}
/// No operating system help: these tests cover the parts written in Rust.
struct NoNative;
impl NativeMedia for NoNative {}

fn photo(w: u32, h: u32) -> DynamicImage {
    DynamicImage::ImageRgba8(RgbaImage::from_fn(w, h, |x, y| {
        Rgba([(x * 7 % 256) as u8, (y * 5 % 256) as u8, ((x ^ y) % 256) as u8, if x < w / 4 { 0 } else { 255 }])
    }))
}

struct Room {
    dir: tempfile::TempDir,
}
impl Room {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().unwrap() }
    }
    fn png(&self, name: &str, w: u32, h: u32) -> PathBuf {
        let p = self.dir.path().join(name);
        photo(w, h).save_with_format(&p, image::ImageFormat::Png).unwrap();
        p
    }
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
    fn names(&self) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(self.dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }
}

fn go(paths: &[PathBuf], a: &Action) -> AppResult<Outcome> {
    let (inputs, problems) = inspect(paths);
    assert!(problems.is_empty(), "{problems:?}");
    plan(&inputs, a, &NoNative)?;
    run(&inputs, a, None, &NoNative, &Quiet)
}

#[test]
fn image_formats_keep_size_and_originals() {
    let r = Room::new();
    let src = r.png("사진.png", 320, 200);
    let sum = output::sha256(&src).unwrap();
    for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Webp] {
        let o = go(std::slice::from_ref(&src), &Action::ConvertImage { format, quality: 80, keep_metadata: false })
            .unwrap();
        let m = &o.made[0];
        assert_eq!((m.size, sniff::of_file(&m.path).unwrap().0), (Some((320, 200)), format.kind()));
        let back = image::open(&m.path).unwrap();
        let corner = back.get_pixel(2, 100).0;
        // The left quarter is transparent: kept by PNG and WebP, white in JPEG.
        match format {
            ImageFormat::Jpeg => assert!(corner[..3].iter().all(|c| *c > 245), "{corner:?}"),
            _ => assert_eq!(corner[3], 0),
        }
    }
    assert_eq!(output::sha256(&src).unwrap(), sum);
    assert_eq!(r.names(), ["사진 2.png", "사진.jpg", "사진.png", "사진.webp"]);
}

#[test]
fn upscale_and_edit_have_the_promised_dimensions() {
    let r = Room::new();
    let src = r.png("a.png", 100, 60);
    let o = go(std::slice::from_ref(&src), &Action::Upscale { factor: 4 }).unwrap();
    assert_eq!(o.made[0].size, Some((400, 240)));
    let edit =
        Edit { crop: Some(images::Crop { x: 10, y: 10, w: 50, h: 20 }), turns: 1, mirror: false, max_side: Some(25) };
    let o =
        go(std::slice::from_ref(&src), &Action::EditImage { edit, options: Default::default(), keep_metadata: false })
            .unwrap();
    assert_eq!(o.made[0].size, Some((10, 25)));
    let outside = Edit { crop: Some(images::Crop { x: 90, y: 0, w: 50, h: 20 }), ..Edit::default() };
    assert!(
        go(&[src], &Action::EditImage { edit: outside, options: Default::default(), keep_metadata: false }).is_err()
    );
}

#[test]
fn a_turned_crop_shows_the_right_corner() {
    let mut i = RgbaImage::from_pixel(4, 2, Rgba([0, 0, 0, 255]));
    i.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
    let p = Picture { image: i.into(), icc: None, exif: None };
    let e = images::edit(p, &Edit { turns: 1, ..Edit::default() }).unwrap();
    assert_eq!((e.image.dimensions(), e.image.get_pixel(1, 0).0[0]), ((2, 4), 255));
}

#[test]
fn pdf_round_trip_split_and_merge() {
    let r = Room::new();
    let pages: Vec<_> = (1..=4).map(|n| r.png(&format!("p{n}.png"), 200, 100 + n * 10)).collect();
    let pdf = go(&pages, &Action::ImagesToPdf).unwrap().made.remove(0).path;
    assert_eq!(pdf::open(&pdf).unwrap().get_pages().len(), 4);
    let parts = go(std::slice::from_ref(&pdf), &Action::PdfSplit { ranges: "1-3, 4".into() }).unwrap().made;
    let count = |p: &Path| pdf::open(p).unwrap().get_pages().len();
    assert_eq!(parts.iter().map(|m| count(&m.path)).collect::<Vec<_>>(), [3, 1]);
    assert_eq!(parts[0].name, "p1-1~3쪽.pdf");
    let both: Vec<_> = parts.iter().rev().map(|m| m.path.clone()).collect();
    let merged = go(&both, &Action::PdfMerge).unwrap().made.remove(0).path;
    let doc = pdf::open(&merged).unwrap();
    assert_eq!(doc.get_pages().len(), 4);
    // Page 4 (140 pixels, 70 points high) now comes first.
    let first = doc.get_pages()[&1];
    let height =
        doc.get_dictionary(first).unwrap().get(b"MediaBox").unwrap().as_array().unwrap()[3].as_float().unwrap();
    assert!((height - 70.0).abs() < 0.1, "{height}");
    assert!(go(&[pdf], &Action::PdfSplit { ranges: "9".into() }).is_err());
}

#[test]
fn compress_reports_real_bytes_and_makes_nothing_when_useless() {
    let r = Room::new();
    let src = r.dir.path().join("big.jpg");
    let mut f = std::fs::File::create(&src).unwrap();
    photo(900, 700)
        .to_rgb8()
        .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 100))
        .unwrap();
    let o = go(std::slice::from_ref(&src), &Action::Compress { quality: 60 }).unwrap();
    assert!(o.made[0].bytes < src.metadata().unwrap().len());
    let small = o.made[0].path.clone();
    let before = r.names();
    assert!(go(&[small], &Action::Compress { quality: 100 }).is_err());
    assert_eq!(r.names(), before);
}

#[test]
fn zip_holds_every_byte_and_separates_equal_names() {
    let r = Room::new();
    let other = Room::new();
    let a = r.write("같은 이름.txt", "하나".as_bytes());
    let b = other.write("같은 이름.txt", &vec![b'x'; 300_000]);
    let made = go(&[a, b], &Action::Zip).unwrap().made.remove(0);
    let mut z = zip::ZipArchive::new(std::fs::File::open(&made.path).unwrap()).unwrap();
    let mut names: Vec<_> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["같은 이름 2.txt", "같은 이름.txt"]);
    let mut text = String::new();
    z.by_name("같은 이름.txt").unwrap().read_to_string(&mut text).unwrap();
    assert_eq!(text, "하나");
}

#[test]
fn a_broken_file_fails_alone_and_leaves_no_debris() {
    let r = Room::new();
    let good = r.png("good.png", 40, 40);
    let bad = r.write("bad.png", b"\x89PNG\r\n\x1a\nnot really a picture");
    let a = Action::ConvertImage { format: ImageFormat::Webp, quality: 80, keep_metadata: false };
    let o = go(&[good, bad.clone()], &a).unwrap();
    assert!(matches!(o.finish, Finish::Partial(_)));
    assert_eq!(o.made.len(), 1);
    assert!(go(&[bad], &a).is_err());
    assert_eq!(r.names(), ["bad.png", "good.png", "good.webp"]);
}

#[test]
fn wrong_kinds_are_refused_before_anything_is_written() {
    let r = Room::new();
    // A script that calls itself a picture.
    let fake = r.write("photo.png", b"#!/bin/sh\necho hi\n");
    let a = Action::ConvertImage { format: ImageFormat::Webp, quality: 80, keep_metadata: false };
    assert!(go(std::slice::from_ref(&fake), &a).is_err());
    assert!(go(&[fake], &Action::PdfMerge).is_err());
    assert_eq!(r.names(), ["photo.png"]);
}

#[test]
fn cancelled_work_leaves_the_folder_as_it_was() {
    let r = Room::new();
    let (inputs, _) = inspect(&[r.png("a.png", 50, 50)]);
    for a in [Action::Zip, Action::Upscale { factor: 2 }, Action::ImagesToPdf] {
        let e = run(&inputs, &a, None, &NoNative, &Stopped).err().unwrap();
        assert_eq!(e.code, ol_core::ErrorCode::Cancelled);
    }
    assert_eq!(r.names(), ["a.png"]);
}

#[test]
fn inspect_opens_folders_once_and_skips_links_and_doubles() {
    let r = Room::new();
    let a = r.png("a.png", 10, 10);
    r.write(".hidden", b"x");
    let (inputs, problems) = inspect(&[r.dir.path().to_owned(), a.clone()]);
    assert_eq!((inputs.len(), problems.len()), (1, 0));
    #[cfg(unix)]
    {
        let link = r.dir.path().join("link.png");
        std::os::unix::fs::symlink(&a, &link).unwrap();
        let (inputs, problems) = inspect(&[link]);
        assert_eq!((inputs.len(), problems.len()), (0, 1));
    }
}

#[test]
fn a_picture_that_claims_to_be_huge_is_refused() {
    assert!(images::check_size(60_000, 60_000).is_err());
    assert!(images::check_size(0, 5).is_err());
    assert!(images::check_size(10_000, 10_000).is_ok());
}

#[test]
fn subtitles_convert() {
    let r = Room::new();
    let s = r.write("말.srt", "1\n00:00:00,000 --> 00:00:01,000\n안녕\n".as_bytes());
    let m = go(&[s], &Action::ConvertSubtitle { format: TextFormat::Vtt }).unwrap().made.remove(0);
    assert_eq!(std::fs::read_to_string(m.path).unwrap(), "WEBVTT\n\n00:00:00.000 --> 00:00:01.000\n안녕\n\n");
}

#[test]
fn folder_scope_and_mime_follow_content() {
    let r = Room::new();
    r.write("empty", &[]);
    r.png("wrong.txt", 16, 16);
    std::fs::create_dir(r.dir.path().join("sub")).unwrap();
    let (inputs, errors) = inspect(&[r.dir.path().to_owned()]);
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].mime, "image/png");
    assert!(errors.iter().any(|e| e.contains("하위")));
    assert!(errors.iter().any(|e| e.contains("비어")));
}

#[test]
fn plan_names_engines_and_rejects_missing_encoders() {
    let r = Room::new();
    let inputs = inspect(&[r.png("a.png", 8, 8)]).0;
    let plan_for =
        |format| plan(&inputs, &Action::ConvertImage { format, quality: 70, keep_metadata: false }, &NoNative);
    let p = plan_for(ImageFormat::Jpeg).unwrap();
    assert!(p.local && p.cost == 0 && p.decoders[0].contains("image/png") && p.encoders[0].contains("JPEG"));
    assert!(plan_for(ImageFormat::Heic).is_err());
    for (target, name) in [(ExtraTarget::Mp3, "MP3"), (ExtraTarget::Webm, "WebM"), (ExtraTarget::Flac, "FLAC")] {
        let err = plan(&inputs, &Action::ExportMedia { target }, &NoNative).unwrap_err();
        assert!(err.message.contains(name));
    }
}

#[test]
fn webp_profile_and_exif_are_optional() {
    let r = Room::new();
    let mut pic = Picture {
        image: photo(20, 16),
        icc: Some(b"test profile".to_vec()),
        exif: Some(b"II*\0\x08\0\0\0\0\0\0\0\0\0".to_vec()),
    };
    for keep in [true, false] {
        let opts = images::Options { background: Some([12, 34, 56]), keep_profile: Some(keep) };
        pic = opts.apply(pic);
        assert_eq!(pic.image.get_pixel(0, 0).0, [12, 34, 56, 255]);
        let mut bytes = Vec::new();
        images::encode(&pic, Encode { format: ImageFormat::Webp, quality: 80, keep_metadata: keep }, &mut bytes)
            .unwrap();
        let path = r.write(if keep { "yes.webp" } else { "no.webp" }, &bytes);
        let back = images::load(&path, Kind::Webp, &NoNative).unwrap();
        assert_eq!(back.icc, pic.icc);
        assert_eq!(back.exif.is_some(), keep);
    }
}

#[test]
fn compress_caps_long_side_without_enlarging() {
    let r = Room::new();
    let out = go(&[r.png("src.png", 400, 200)], &Action::CompressImage { quality: 80, max_side: 50 }).unwrap();
    assert_eq!(out.made[0].size, Some((50, 25)));
}

#[test]
fn edited_subtitles_round_trip_and_invalid_transcripts_stay_private() {
    let r = Room::new();
    let source = r.write("old.srt", b"1\n00:00:00,000 --> 00:00:01,000\nold\n");
    let cues = vec![ol_core::media::Cue { start: 2.25, end: 3., text: "새 글".into() }];
    let out = go(&[source], &Action::EditSubtitle { cues: cues.clone(), format: TextFormat::Vtt }).unwrap();
    assert_eq!(subtitle::parse(&std::fs::read_to_string(&out.made[0].path).unwrap()).unwrap(), cues);
    let bench = Bench {
        dir: r.dir.path().into(),
        native: &NoNative,
        progress: &Quiet,
        below: None,
        reader: |_, _, _| unreachable!(),
    };
    assert!(bench.save_text("WEBVTT\n\n", "bad", "vtt").is_err());
    assert!(bench.save_text("oops", "bad", "srt").is_err());
    assert!(bench.save_text(" ", "bad", "txt").is_err());
    assert_eq!(r.names().len(), 2);
}

#[test]
fn text_edit_preserves_original_and_verifies_source() {
    let r = Room::new();
    let path = r.write("note.txt", b"before");
    let out = go(std::slice::from_ref(&path), &Action::EditText { text: "after".into() }).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"before");
    assert_eq!(std::fs::read(&out.made[0].path).unwrap(), b"after");
    let Finish::Done(v) = out.finish else { panic!() };
    assert_eq!(v["sourcesUnchanged"], true);
    assert_eq!(output::fingerprint(&path).unwrap(), output::sha256(&path).unwrap());
}

#[test]
fn large_fingerprint_includes_both_ends() {
    use std::io::{Seek, SeekFrom};
    let r = Room::new();
    let sample = |name: &str, first: u8, last: u8| {
        let path = r.dir.path().join(name);
        let mut f = std::fs::File::create_new(&path).unwrap();
        f.write_all(&[first]).unwrap();
        f.seek(SeekFrom::Start(65 << 20)).unwrap();
        f.write_all(&[last]).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000)).unwrap();
        output::fingerprint(&path).unwrap()
    };
    let a = sample("a", 0, 0);
    assert_ne!(a, sample("b", 0, 1));
    assert_ne!(a, sample("c", 1, 0));
    assert_eq!(a, sample("d", 0, 0));
}

#[test]
fn subtitle_conversion_keeps_source_and_previous_exports_byte_for_byte() {
    let r = Room::new();
    let bytes = "1\r\n00:59:59,999 --> 01:00:00,001\r\n첫 줄\r\n둘째 줄\r\n".as_bytes();
    let src = r.write("방송.srt", bytes);
    let old = r.write("방송.vtt", b"old");
    let convert = || {
        go(std::slice::from_ref(&src), &Action::ConvertSubtitle { format: TextFormat::Vtt })
            .unwrap()
            .made
            .remove(0)
            .path
    };
    let first = convert();
    let second = convert();
    assert_ne!(first, second);
    for path in [first, second] {
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "WEBVTT\n\n00:59:59.999 --> 01:00:00.001\n첫 줄\n둘째 줄\n\n"
        );
    }
    assert_eq!(std::fs::read(src).unwrap(), bytes);
    assert_eq!(std::fs::read(old).unwrap(), b"old");
    assert_eq!(r.names().len(), 4);
}

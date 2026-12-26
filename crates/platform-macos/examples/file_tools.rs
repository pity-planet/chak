//! Runs every file tool on real files with the real operating system. Usage: file_tools <folder with fixtures>
//! Prints one JSON line per check. The fixtures are made by tests/platform/macos/media.sh.
#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    use ol_core::media::{AvTarget, NativeMedia, Progress};
    use ol_file::images::ImageFormat;
    use ol_file::subtitle::TextFormat;
    use ol_file::{inspect, output, plan, run, Action};
    use ol_platform_macos::MacMedia;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Instant;

    #[derive(Default)]
    struct Seen(Mutex<Vec<f64>>);
    impl Progress for Seen {
        fn report(&self, d: f64) {
            if let Ok(mut v) = self.0.lock() {
                v.push(d);
            }
        }
        fn cancelled(&self) -> bool {
            false
        }
    }

    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_default());
    let native = MacMedia;
    let speech = std::env::args().any(|a| a == "--speech");
    let png = |max_side| Action::PdfToImages { format: ImageFormat::Png, max_side };
    let mut cases: Vec<(&str, Vec<&str>, Action)> = vec![
        (
            "HEIC to JPEG",
            vec!["photo.heic"],
            Action::ConvertImage { format: ImageFormat::Jpeg, quality: 85, keep_metadata: false },
        ),
        (
            "HEIC to WebP",
            vec!["photo.heic"],
            Action::ConvertImage { format: ImageFormat::Webp, quality: 80, keep_metadata: false },
        ),
        (
            "PNG to WebP",
            vec!["photo.png"],
            Action::ConvertImage { format: ImageFormat::Webp, quality: 80, keep_metadata: false },
        ),
        ("PNG compress", vec!["photo.png"], Action::Compress { quality: 75 }),
        ("upscale 2x", vec!["photo.png"], Action::Upscale { factor: 2 }),
        ("images to PDF", vec!["photo.png", "photo.heic"], Action::ImagesToPdf),
        ("PDF to PNG", vec!["doc.pdf"], png(1200)),
        ("PDF split", vec!["doc.pdf"], Action::PdfSplit { ranges: "2".into() }),
        ("PDF merge", vec!["doc.pdf", "doc2.pdf"], Action::PdfMerge),
        ("video to small MP4", vec!["clip.mp4"], Action::ConvertMedia { target: AvTarget::Mp4Small }),
        ("video trim", vec!["clip.mp4"], Action::TrimMedia { start: 2.0, end: 5.0 }),
        ("speech to WAV", vec!["korean.aiff"], Action::ConvertMedia { target: AvTarget::Wav }),
        ("speech to M4A", vec!["korean.aiff"], Action::ConvertMedia { target: AvTarget::M4a }),
        ("speech trim", vec!["korean.aiff"], Action::TrimMedia { start: 1.0, end: 3.0 }),
        ("ZIP", vec!["photo.png", "doc.pdf"], Action::Zip),
    ];
    if speech {
        cases = vec![
            (
                "Korean speech to SRT",
                vec!["korean.aiff"],
                Action::Transcribe { locale: "ko-KR".into(), format: TextFormat::Srt },
            ),
            (
                "English speech to VTT",
                vec!["english.aiff"],
                Action::Transcribe { locale: "en-US".into(), format: TextFormat::Vtt },
            ),
        ];
    }
    for (name, files, action) in cases {
        let paths: Vec<_> = files.iter().map(|f| dir.join(f)).collect();
        let before: Vec<_> = paths.iter().map(|p| output::sha256(p)).collect();
        let (inputs, problems) = inspect(&paths);
        let seen = Seen::default();
        let started = Instant::now();
        let result = plan(&inputs, &action, &native).and_then(|_| run(&inputs, &action, None, &native, &seen));
        let same = paths.iter().map(|p| output::sha256(p)).collect::<Vec<_>>() == before;
        let line = match &result {
            Ok(o) => {
                let made: Vec<_> = o
                    .made
                    .iter()
                    .map(|m| {
                        let av =
                            native.av_info(&m.path).ok().filter(|_| inputs[0].group == ol_file::sniff::Group::Media);
                        serde_json::json!({ "name": m.name, "bytes": m.bytes, "size": m.size, "av": av })
                    })
                    .collect();
                serde_json::json!({ "check": name, "ok": same && problems.is_empty(), "inputBytes": inputs.iter().map(|i| i.bytes).sum::<u64>(),
                    "made": made, "sourceSame": same, "ms": started.elapsed().as_millis(), "reports": seen.0.lock().map_or(0, |v| v.len()) })
            }
            Err(e) => serde_json::json!({ "check": name, "ok": false, "error": e.to_string(), "sourceSame": same }),
        };
        println!("{line}");
    }
}

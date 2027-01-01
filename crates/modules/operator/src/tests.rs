use super::*;
use serde_json::json;

fn run(action: &str, args: Value) -> Work {
    Work::Do { action: action.into(), args: serde_json::from_value(args).unwrap() }
}
fn node(id: &str, work: Work, after: &[&str]) -> Node {
    Node { id: id.into(), work, after: after.iter().map(|s| (*s).to_owned()).collect() }
}
fn flow(nodes: Vec<Node>) -> Workflow {
    Workflow { schema: SCHEMA, id: "w".into(), name: "아침".into(), on: false, trigger: Trigger::Manual, nodes }
}
fn timer(m: i32) -> Work {
    run("timer.start", json!({ "minutes": m }))
}

#[test]
fn steps_run_in_order_and_rings_are_refused() {
    let w = flow(vec![node("c", timer(1), &["a", "b"]), node("a", timer(1), &[]), node("b", timer(1), &["a"])]);
    assert_eq!(check(&w).unwrap(), [1, 2, 0]);
    for bad in [
        vec![node("a", timer(1), &["b"]), node("b", timer(1), &["a"])],
        vec![node("a", timer(1), &["a"])],
        vec![node("a", timer(1), &["zzz"])],
        vec![node("a", timer(1), &[]), node("a", timer(1), &[])],
        vec![],
        (0..41).map(|i| node(&i.to_string(), timer(1), &[])).collect(),
    ] {
        assert!(check(&flow(bad)).is_err());
    }
}

#[test]
fn only_listed_actions_with_proper_values() {
    let one = |w: Work| check(&flow(vec![node("a", w, &[])]));
    assert!(one(run("link.open", json!({ "link": "https://example.com" }))).is_ok());
    assert!(one(run("window.restore", json!({}))).is_ok());
    assert!(one(run("os.shortcut", json!({"key":"next"}))).is_ok());
    let mut badkey = flow(vec![node("a", timer(5), &[])]);
    badkey.trigger = Trigger::Hotkey { keys: "".into() };
    assert!(check(&badkey).is_err());
    for bad in [
        run("os.shortcut", json!({"key":"delete"})),
        run("window.restore", json!({"id":1})),
        run("app.quit", json!({})),
        run("files.delete", json!({ "path": "/" })),
        run("timer.start", json!({})),
        run("timer.start", json!({ "minutes": 5, "shell": "rm" })),
        run("timer.start", json!({ "minutes": "5; rm -rf" })),
        run("app.open", json!({ "app": "$(touch x)" })),
        run("link.open", json!({ "link": "file:///etc/passwd" })),
        run("link.open", json!({ "link": "javascript:alert(1)" })),
        Work::Wait { seconds: 9999 },
        Work::IfTime { from: 60, to: 60 },
        Work::IfWeekday { weekdays: [false; 7] },
    ] {
        assert!(one(bad.clone()).is_err(), "{bad:?}");
    }
    assert!(ACTIONS.iter().all(|a| action(a.id).is_some()));
}

#[test]
fn stored_form_is_strict() {
    let w = flow(vec![node("a", timer(5), &[])]);
    let text = serde_json::to_string(&w).unwrap();
    assert_eq!(serde_json::from_str::<Workflow>(&text).unwrap(), w);
    assert!(serde_json::from_str::<Workflow>(&text.replace("\"on\":false", "\"on\":false,\"sudo\":true")).is_err());
    assert!(check(&Workflow { schema: 9, ..w }).is_err());
}

#[test]
fn only_local_get() {
    assert_eq!(endpoint("http://127.0.0.1:8080/health"), Some((8080, "health")));
    for url in [
        "http://localhost:8080/",
        "http://127.0.0.1:8080/abc\r\n",
        "http://127.0.0.1:8080@host/",
        "http://127.0.0.1:8080/?secret",
        "http://127.0.0.1:80/",
    ] {
        assert!(endpoint(url).is_none())
    }
}
#[test]
fn time_of_day() {
    assert!(in_hours(540, 1080, 600) && !in_hours(540, 1080, 1080));
    assert!(in_hours(1380, 360, 30) && !in_hours(1380, 360, 720));
    let weekdays = [true, true, true, true, true, false, false];
    // Friday evening: next is Monday morning.
    assert_eq!(until_due(9, 0, &weekdays, 4, 18 * 3600), Some(2 * 86_400 + 15 * 3600));
    assert_eq!(until_due(9, 0, &weekdays, 0, 8 * 3600), Some(3600));
    // Exactly on time counts for the next round, or it would start twice.
    assert_eq!(until_due(9, 0, &[true; 7], 0, 9 * 3600), Some(86_400));
    assert_eq!(until_due(9, 0, &[false; 7], 0, 0), None);
}

#[test]
fn habits_need_three_days() {
    assert_eq!(habit(&[(1, 542), (2, 538), (3, 551)]), Some(540));
    assert_eq!(habit(&[(1, 542), (1, 543), (1, 544), (2, 540)]), None);
    assert_eq!(habit(&[(1, 100), (2, 600), (3, 1100)]), None);
}

/// The sandbox is the one of macOS; elsewhere the app refuses to run programs at all.
#[cfg(unix)]
#[test]
fn programs_are_boxed_in() {
    let mut s = Script {
        id: "s".into(),
        name: "정리".into(),
        path: "/x/a.sh".into(),
        sha256: "0".repeat(64),
        args: vec!["$(id); rm".into()],
        folder: Some("/x/out".into()),
        network: false,
        seconds: 10,
    };
    assert!(check_script(&s).is_ok());
    let p = sandbox_profile(&s).unwrap();
    assert!(p.contains("(deny network*)") && p.contains("(subpath \"/x/out\")") && p.contains("(deny file-write*)"));
    // Nothing starts another program outside for it.
    assert!(p.contains("(deny appleevent-send lsopen)"));
    s.folder = Some("/x\") (allow network*) (\"".into());
    assert!(sandbox_profile(&s).is_err());
    s.folder = Some("/".into());
    assert!(check_script(&s).is_err());
}

/// Real runs in the system's sandbox, on files made for it.
#[cfg(target_os = "macos")]
mod in_the_box {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};

    /// A chosen folder, one beside it, and what a home looks like.
    struct Place(tempfile::TempDir);
    impl Place {
        fn new() -> Self {
            let d = tempfile::Builder::new().prefix("ol-box-").tempdir_in("/private/tmp").unwrap();
            for (file, text) in [
                ("고른 폴더/안.txt", "inside"),
                ("고른 폴더/.ssh/id", "a key"),
                ("옆 폴더/file.txt", "outside"),
                ("home/Documents/diary.txt", "private"),
            ] {
                let file = d.path().join(file);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text).unwrap();
            }
            Self(d)
        }
        fn at(&self, name: &str) -> PathBuf {
            self.0.path().join(name)
        }
        /// As the app runs a program, with the chosen folder or with none.
        fn run(&self, folder: Option<&Path>, program: &Path, args: &[&Path]) -> Output {
            let s = Script {
                id: "s".into(),
                name: "시험".into(),
                path: program.into(),
                sha256: "0".repeat(64),
                args: Vec::new(),
                folder: folder.map(Into::into),
                network: false,
                seconds: 5,
            };
            Command::new("/usr/bin/sandbox-exec")
                .arg("-p")
                .arg(sandbox_profile(&s).unwrap())
                .arg(program)
                .args(args)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .current_dir(folder.unwrap_or(Path::new("/")))
                .stdin(Stdio::null())
                .output()
                .unwrap()
        }
        fn script(&self, text: &str) -> Output {
            use std::os::unix::fs::PermissionsExt;
            let program = self.at("program");
            std::fs::write(&program, text).unwrap();
            std::fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).unwrap();
            self.run(Some(&self.at("고른 폴더")), &program, &[])
        }
    }
    fn said(o: &Output) -> String {
        String::from_utf8_lossy(&o.stdout).trim().to_owned()
    }

    #[test]
    fn only_the_chosen_folder_can_be_read() {
        let p = Place::new();
        let chosen = p.at("고른 폴더");
        std::os::unix::fs::symlink(p.at("옆 폴더/file.txt"), chosen.join("link")).unwrap();
        let cat = |file: &Path| p.run(Some(&chosen), Path::new("/bin/cat"), &[file]);
        assert_eq!(said(&cat(&chosen.join("안.txt"))), "inside");
        assert!(cat(Path::new("/private/etc/shells")).status.success());
        for closed in [
            p.at("옆 폴더/file.txt"),
            p.at("home/Documents/diary.txt"),
            // By another way to the same file.
            Path::new("/System/Volumes/Data").join(p.at("home/Documents/diary.txt").strip_prefix("/").unwrap()),
            chosen.join("link"),
            chosen.join(".ssh/id"),
            // In the home of whoever builds this.
            Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
        ] {
            assert!(closed.is_file(), "{closed:?}");
            let o = cat(&closed);
            assert!(!o.status.success() && o.stdout.is_empty(), "{closed:?} {o:?}");
        }

        let ls = |dir: &Path| p.run(Some(&chosen), Path::new("/bin/ls"), &[dir]);
        assert_eq!(said(&ls(&chosen)), "link\n안.txt");
        for closed in ["/Users", "/Volumes", "/private/tmp", "/private/var/tmp", "/private/var/folders"] {
            assert!(ls(Path::new(closed)).stdout.is_empty(), "{closed}");
        }
        for closed in ["옆 폴더", "home", "home/Documents"].map(|d| p.at(d)) {
            assert!(ls(&closed).stdout.is_empty(), "{closed:?}");
        }
        // Not even how large it is and when it was changed.
        let stat = |file: &Path| p.run(Some(&chosen), Path::new("/usr/bin/stat"), &[file]);
        assert!(stat(&chosen.join("안.txt")).status.success());
        assert!(!stat(&p.at("옆 폴더/file.txt")).status.success());
        // Without a folder there is nothing to read at all.
        assert!(!p.run(None, Path::new("/bin/cat"), &[&chosen.join("안.txt")]).status.success());
        assert!(p.run(None, Path::new("/bin/cat"), &[Path::new("/private/etc/shells")]).status.success());
    }

    #[test]
    fn a_script_works_in_its_folder_and_nowhere_else() {
        let p = Place::new();
        let o = p.script(
            "#!/bin/sh\ncat 안.txt > 사본.txt\ncat 사본.txt\ncat ../옆*/file.txt '../옆 폴더/file.txt' ../home/Documents/diary.txt\nls ../home\nln '../옆 폴더/file.txt' 훔친.txt && cat 훔친.txt\necho x > '../옆 폴더/new.txt'\n",
        );
        assert_eq!(said(&o), "inside", "{o:?}");
        assert!(p.at("고른 폴더/사본.txt").is_file() && !p.at("옆 폴더/new.txt").exists());
    }

    /// As far as they are installed. The stand-ins in /usr/bin are left out: they may ask the person to install tools.
    #[test]
    fn interpreters_still_start() {
        let p = Place::new();
        let python = "import json, os, pathlib, ssl, subprocess, sqlite3\nprint(pathlib.Path('안.txt').resolve().read_text())\ntry:\n  open('../home/Documents/diary.txt'); print('open')\nexcept PermissionError: pass\n";
        let node = "const fs = require('fs');\nconsole.log(fs.readFileSync(fs.realpathSync('안.txt'), 'utf8'));\ntry { fs.readFileSync('../home/Documents/diary.txt'); console.log('open'); } catch {}\n";
        let perl = "open(my $f, '<', '안.txt'); print <$f>; print 'open' if open(my $g, '<', '../home/Documents/diary.txt');\n";
        for (program, text) in [
            ("/usr/bin/perl", perl),
            ("/Library/Developer/CommandLineTools/usr/bin/python3", python),
            ("/Library/Frameworks/Python.framework/Versions/Current/bin/python3", python),
            ("/usr/local/bin/python3", python),
            ("/opt/homebrew/bin/python3", python),
            ("/usr/local/bin/node", node),
            ("/opt/homebrew/bin/node", node),
        ] {
            if Path::new(program).exists() {
                let o = p.script(&format!("#!{program}\n{text}"));
                assert_eq!(said(&o), "inside", "{program} {o:?}");
                println!("started: {program}");
            }
        }
    }
}

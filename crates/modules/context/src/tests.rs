use super::*;
use ol_core::window::Rect;

fn target(os: &str, t: &str) -> BTreeMap<String, String> {
    BTreeMap::from([(os.to_owned(), t.to_owned())])
}
fn reference(kind: RefKind, label: &str, os: &str, t: &str) -> Ref {
    Ref { snapshot_app: None, kind, label: label.into(), targets: target(os, t) }
}
fn project() -> Project {
    Project {
        tags: Vec::new(),
        preferred: false,
        auto_save: false,
        include_tabs: false,
        id: "p".into(),
        name: "보고서".into(),
        color: "#ff8800".into(),
        note: String::new(),
        archived: false,
        refs: vec![
            reference(RefKind::App, "편집기", "macOS", "a.editor"),
            reference(RefKind::App, "없는 앱", "macOS", "a.gone"),
            reference(RefKind::File, "초안", "macOS", "/x/draft.txt"),
            reference(RefKind::File, "자료", "Windows", "C:\\x\\data.csv"),
            reference(RefKind::Link, "참고", "any", "https://example.com"),
        ],
        windows: BTreeMap::new(),
        snapshot_at: None,
        rev: 1,
        shared_rev: 0,
    }
}
fn window(app: &str) -> LayoutWindow {
    LayoutWindow {
        app_id: app.into(),
        app_name: app.into(),
        index: 0,
        display_id: "d".into(),
        on_primary: true,
        bounds: Rect::new(0.0, 0.0, 0.5, 1.0),
        minimized: false,
    }
}

#[test]
fn the_plan_says_what_is_missing() {
    let apps = BTreeMap::from([("a.editor".to_owned(), true)]);
    let here = Here { os: "macOS", apps: &apps, exists: &|p| p == "/x/draft.txt" };
    let states: Vec<_> = plan(&project(), &here).into_iter().map(|s| s.state).collect();
    use StepState::*;
    assert_eq!(states, [Open, Missing, Ready, NeedsMapping, Ready]);
}

#[test]
fn a_snapshot_adds_only_new_apps() {
    let mut p = project();
    absorb(&mut p, "macOS", vec![window("a.editor"), window("b.new")], "t".into());
    absorb(&mut p, "macOS", vec![window("b.new")], "u".into());
    assert_eq!(p.refs.iter().filter(|r| r.kind == RefKind::App).count(), 3);
    assert_eq!((p.windows["macOS"].len(), p.snapshot_at.as_deref()), (1, Some("u")));
}

#[test]
fn exchange_between_two_computers() {
    let mac = project();
    let there = import(&export(std::slice::from_ref(&mac)).unwrap()).unwrap().remove(0);
    assert_eq!(compare(None, &there), Merge::New);
    // The Windows side maps the draft to a path of its own.
    let mut win = take(None, there.clone(), "Windows");
    win.refs[2].targets.insert("Windows".into(), "D:\\draft.txt".into());
    win.rev += 1;
    // Nothing changed here meanwhile, so theirs is simply newer.
    let mut mine = mac.clone();
    mine.shared_rev = 1;
    assert_eq!(compare(Some(&mine), &win), Merge::Update);
    let merged = take(Some(&mine), win.clone(), "macOS");
    assert_eq!(merged.refs[2].targets.len(), 2);
    assert_eq!(compare(Some(&merged), &win), Merge::Same);
    // Changed on both sides: nobody guesses.
    let mut a = merged.clone();
    a.note = "맥에서 고침".into();
    a.rev += 1;
    let mut b = win.clone();
    b.shared_rev = win.rev;
    b.note = "윈도에서 고침".into();
    b.rev += 1;
    assert_eq!(compare(Some(&a), &b), Merge::Conflict);
    assert_eq!(
        compare(Some(&a), &Project { note: String::new(), rev: win.rev, shared_rev: win.rev, ..win }),
        Merge::Older
    );
}

#[test]
fn foreign_and_broken_files_are_refused() {
    for bad in ["", "{}", "[]", r#"{"format":"x","version":1,"projects":[]}"#] {
        assert!(import(bad).is_err(), "{bad}");
    }
    let newer = import(&format!(r#"{{"format":"{FORMAT}","version":9,"projects":[]}}"#)).unwrap_err();
    assert!(newer.message.contains("새로운"));
    let mut p = project();
    p.refs[4].targets = target("any", "file:///etc/passwd");
    assert!(import(&export(&[p]).unwrap()).is_err());
}

#[test]
fn habits_are_noticed_and_a_no_is_a_no() {
    let day = |apps: &[(&str, i64)]| apps.iter().map(|(a, m)| ((*a).to_owned(), m * 60)).collect::<Vec<_>>();
    let history = vec![
        day(&[("edit", 60), ("browser", 40), ("music", 5)]),
        day(&[("edit", 30), ("browser", 20)]),
        day(&[("edit", 90), ("browser", 15), ("chat", 30)]),
        day(&[("chat", 30)]),
    ];
    let s = suggest(&history, &[], "macOS", &BTreeSet::new());
    assert_eq!((s.len(), s[0].days, s[0].apps.len()), (1, 3, 2));
    assert!(suggest(&history, &[], "macOS", &BTreeSet::from([s[0].id.clone()])).is_empty());
    let mut p = project();
    p.refs = vec![reference(RefKind::App, "e", "macOS", "edit"), reference(RefKind::App, "b", "macOS", "browser")];
    assert!(suggest(&history, &[p], "macOS", &BTreeSet::new()).is_empty());
    assert!(suggest(&history[..2], &[], "macOS", &BTreeSet::new()).is_empty());
}

#[test]
fn a_project_is_only_sensed_when_it_is_clear() {
    let make = |id: &str, apps: &[&str]| Project {
        refs: apps
            .iter()
            .map(|a| Ref {
                snapshot_app: None,
                kind: RefKind::App,
                label: (*a).into(),
                targets: BTreeMap::from([("macOS".to_owned(), (*a).to_owned())]),
            })
            .collect(),
        ..serde_json::from_value(serde_json::json!({ "id": id, "name": id })).unwrap()
    };
    let all = [make("film", &["cut", "music", "files"]), make("book", &["write", "files", "music"])];
    let used = |l: &[(&str, i64)]| l.iter().map(|(a, t)| ((*a).to_owned(), *t)).collect::<Vec<_>>();
    let at = |l: &[(&str, i64)]| sense(&used(l), &all, "macOS", 1000).map(|p| p.id.clone());
    assert_eq!(at(&[("cut", 990), ("music", 950)]).as_deref(), Some("film"));
    // Both projects have these two.
    assert_eq!(at(&[("files", 990), ("music", 950)]), None);
    // One app alone, or one that was used too long ago, says nothing.
    assert_eq!(at(&[("cut", 990)]), None);
    assert_eq!(at(&[("cut", 990), ("music", 100)]), None);
    // Lost among other things.
    assert_eq!(at(&[("cut", 990), ("music", 950), ("a", 900), ("b", 900)]), None);
    assert_eq!(sense(&used(&[("cut", 990), ("music", 950)]), &all, "Windows", 1000), None);
    let hidden = [Project { archived: true, ..all[0].clone() }];
    assert!(sense(&used(&[("cut", 990), ("music", 950)]), &hidden, "macOS", 1000).is_none());
}

#[test]
fn tags_are_checked_and_older_files_still_open() {
    let mut p: Project = serde_json::from_value(serde_json::json!({ "id": "a", "name": "a" })).unwrap();
    assert!(p.tags.is_empty() && !p.preferred && !serde_json::to_string(&p).unwrap().contains("preferred"));
    p.tags = vec!["영상".into(), "급함".into()];
    check(&p).unwrap();
    for bad in [vec!["a".to_owned(), "a".to_owned()], vec![" ".to_owned()], vec!["x".repeat(25)]] {
        p.tags = bad;
        assert!(check(&p).is_err());
    }
}

#[test]
fn snapshot_files_use_the_same_plan_and_survive_exchange() {
    let mut p = project();
    let mut doc = reference(RefKind::File, "문서", "macOS", "/example");
    doc.snapshot_app = Some("a.editor".into());
    p.refs.push(doc);
    p.include_tabs = true;
    let restored = import(&export(&[p.clone()]).unwrap()).unwrap();
    assert_eq!(restored[0], p);
    let here = Here { os: "macOS", apps: &BTreeMap::new(), exists: &|_| false };
    assert_eq!(plan(&p, &here).last().unwrap().state, StepState::Missing);
}

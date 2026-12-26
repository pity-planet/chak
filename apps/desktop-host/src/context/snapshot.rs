use super::*;
use ol_core::PlatformAdapter;
use tauri::Url;

pub(super) struct Review {
    pub token: String,
    pub project: Project,
    pub tabs: Vec<Ref>,
}

const SAFARI: &str = "com.apple.Safari";
/// The browsers that can be asked, and what people call them.
const BROWSERS: [(&str, &str); 7] = [
    (SAFARI, "Safari"),
    ("com.google.Chrome", "Chrome"),
    ("com.google.Chrome.beta", "Chrome Beta"),
    ("com.microsoft.edgemac", "Edge"),
    ("com.brave.Browser", "Brave"),
    ("org.chromium.Chromium", "Chromium"),
    ("com.vivaldi.Vivaldi", "Vivaldi"),
];
fn called(id: &str) -> Option<&'static str> {
    BROWSERS.iter().find(|(b, _)| *b == id).map(|(_, name)| *name)
}
fn browser(id: &str) -> bool {
    called(id).is_some()
}

fn clean(raw: &str) -> Option<String> {
    let mut url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    url.set_fragment(None);
    let pairs: Vec<_> = url
        .query_pairs()
        .filter(|(key, _)| {
            let k = key.to_ascii_lowercase();
            !["token", "key", "code", "password", "session", "auth"].iter().any(|s| k.contains(s))
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    url.set_query(None);
    if !pairs.is_empty() {
        url.query_pairs_mut().extend_pairs(pairs);
    }
    (url.as_str().len() <= 4000).then(|| url.to_string())
}

fn parse(app: &str, text: &str) -> AppResult<Vec<Ref>> {
    let rows: Vec<Value> =
        serde_json::from_str(text).map_err(|_| AppError::invalid("브라우저의 탭을 불러오지 못했습니다."))?;
    Ok(rows
        .into_iter()
        .filter(|r| r["mode"] == "normal")
        .filter_map(|r| {
            let url = clean(r["url"].as_str()?)?;
            let title = r["title"].as_str().unwrap_or("").trim();
            let title = if title.is_empty() || title.contains("://") { &url } else { title };
            Some(Ref {
                snapshot_app: Some(app.into()),
                kind: RefKind::Link,
                label: title.chars().take(200).collect(),
                targets: BTreeMap::from([("any".into(), url)]),
            })
        })
        .collect())
}

pub(super) fn preview(os: &dyn PlatformAdapter, apps: BTreeSet<String>) -> (Vec<Ref>, Vec<String>) {
    let mut tabs = vec![];
    let mut warnings = vec![];
    for app in apps.into_iter().filter(|a| browser(a)) {
        match os.browser_tabs(&app, &[]).and_then(|s| parse(&app, &s)) {
            Ok(rows) => tabs.extend(rows),
            // Safari does not say which of its windows are private, so none is taken.
            Err(_) if app == SAFARI => warnings.push("Safari의 개인정보 보호 창은 구분할 수 없어 제외했습니다".into()),
            Err(e) => warnings.push(format!("{}: {}", called(&app).unwrap_or_default(), e.message)),
        }
    }
    (tabs, warnings)
}

fn path(os: &dyn PlatformAdapter, id: &str) -> Option<String> {
    let url = Url::parse(&os.document_url(id).ok()??).ok()?;
    if url.scheme() != "file" || url.host_str().is_some() {
        return None;
    }
    let p = url.to_file_path().ok()?;
    let s = p.to_str()?;
    (!s.contains('\0') && s.len() <= 4000).then(|| s.into())
}
pub(super) fn document(os: &dyn PlatformAdapter, app: &str, id: &str) -> Option<Ref> {
    if browser(app) {
        return None;
    }
    let file = path(os, id)?;
    Some(Ref {
        snapshot_app: Some(app.into()),
        kind: RefKind::File,
        label: Path::new(&file).file_name()?.to_str()?.chars().take(200).collect(),
        targets: BTreeMap::from([(os.os_name().into(), file)]),
    })
}

pub(super) fn approve(mut review: Review, chosen: BTreeSet<usize>) -> AppResult<Project> {
    if chosen.iter().any(|i| *i >= review.tabs.len()) {
        return Err(AppError::invalid("탭이 바뀌었습니다. 다시 선택하세요."));
    }
    review
        .project
        .refs
        .extend(review.tabs.into_iter().enumerate().filter_map(|(i, r)| chosen.contains(&i).then_some(r)));
    check(&review.project)?;
    Ok(review.project)
}

pub(super) fn reopen(os: &dyn PlatformAdapter, app: &str, file: &str) -> &'static str {
    if !Path::new(file).is_file() {
        return "missing";
    }
    if os.windows_of(app).is_ok_and(|ws| ws.iter().any(|w| path(os, &w.id).as_deref() == Some(file))) {
        return "already_open";
    }
    if os.open_document(app, file).is_ok() {
        "opened"
    } else {
        "failed"
    }
}

pub(super) fn restore_tabs(
    os: &dyn PlatformAdapter,
    refs: &[Ref],
    chosen: &BTreeSet<usize>,
) -> BTreeMap<usize, &'static str> {
    let mut results = BTreeMap::new();
    let mut groups: BTreeMap<&str, Vec<(usize, String)>> = BTreeMap::new();
    for (i, r) in refs.iter().enumerate() {
        if !chosen.contains(&i) || r.kind != RefKind::Link {
            continue;
        }
        let Some(app) = r.snapshot_app.as_deref() else { continue };
        results.insert(i, "failed");
        if browser(app) && os.snapshot_support().is_ok() {
            if let Some(url) = r.target("").and_then(clean) {
                groups.entry(app).or_default().push((i, url));
            }
        }
    }
    for (app, items) in groups {
        let Ok(current) = os.browser_tabs(app, &[]).and_then(|s| parse(app, &s)) else { continue };
        let mut urls = vec![];
        let mut indices = vec![];
        for (i, url) in items {
            if current.iter().any(|r| r.target("") == Some(url.as_str())) {
                results.insert(i, "already_open");
            } else {
                indices.push(i);
                urls.push(url);
            }
        }
        if !urls.is_empty() && os.browser_tabs(app, &urls).is_ok() {
            for i in indices {
                results.insert(i, "opened");
            }
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use ol_core::window::{Rect, WindowInfo};
    const CHROME: &str = "com.google.Chrome";
    #[derive(Default)]
    struct Fake(Mutex<Vec<String>>);
    impl PlatformAdapter for Fake {
        fn os_name(&self) -> &'static str {
            "macOS"
        }
        fn capabilities(&self) -> Vec<ol_core::CapabilityInfo> {
            vec![]
        }
        fn snapshot_support(&self) -> AppResult<()> {
            Ok(())
        }
        fn document_url(&self, id: &str) -> AppResult<Option<String>> {
            Ok(Some(id.into()))
        }
        fn windows_of(&self, _: &str) -> AppResult<Vec<WindowInfo>> {
            Ok(vec![WindowInfo {
                id: fixture("snapshot.rs"),
                app_id: "editor".into(),
                app_name: "Editor".into(),
                title: None,
                bounds: Rect { x: 0., y: 0., w: 1., h: 1. },
                display_id: None,
                minimized: false,
                focused: false,
                movable: true,
                resizable: true,
                fullscreen: false,
            }])
        }
        fn open_document(&self, _: &str, path: &str) -> AppResult<()> {
            self.0.lock().unwrap().push(path.into());
            Ok(())
        }
        fn browser_tabs(&self, app: &str, urls: &[String]) -> AppResult<String> {
            if app != CHROME {
                return Err(AppError::unsupported("거부"));
            }
            self.0.lock().unwrap().extend_from_slice(urls);
            Ok(json!([
                {"mode":"normal","title":"줄\n\"旅\" 🌙","url":"https://x.org/?%74oken=a&api_key=b&Code=1&password=d&SESSION=e&auth=f&q=ok#token"},
                {"mode":"normal","title":"둘","url":"http://b.org"},
                {"mode":"incognito","url":"https://private.org"},
                {"mode":"normal","url":"file:///tmp/a"},
                {"mode":"normal","url":"javascript:alert(1)"}
            ]).to_string())
        }
    }
    fn fixture(name: &str) -> String {
        Url::from_file_path(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/context").join(name)).unwrap().to_string()
    }
    #[test]
    fn preview_and_approval() {
        let os = Fake::default();
        let (tabs, warnings) =
            preview(&os, BTreeSet::from([CHROME.into(), "com.apple.Safari".into(), "editor".into()]));
        assert_eq!(warnings.len(), 1);
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].label, "줄\n\"旅\" 🌙");
        assert_eq!(tabs[0].target(""), Some("https://x.org/?q=ok"));
        let project: Project = serde_json::from_value(json!({"id":"p","name":"test"})).unwrap();
        assert!(!project.include_tabs && project.refs.is_empty());
        let review = Review { token: "t".into(), project, tabs };
        let mut saved = approve(review, BTreeSet::from([0])).unwrap();
        assert_eq!(saved.refs.len(), 1);
        saved.refs.extend(parse(CHROME, r#"[{"mode":"normal","url":"https://new.org"}]"#).unwrap());
        let report = restore_tabs(&os, &saved.refs, &BTreeSet::from([0, 1]));
        assert_eq!(report[&0], "already_open");
        assert_eq!(report[&1], "opened");
        assert_eq!(*os.0.lock().unwrap(), ["https://new.org/"]);
    }
    #[test]
    fn files_in_their_app() {
        let os = Fake::default();
        for (name, status) in
            [("snapshot.rs", "already_open"), ("../context.rs", "opened"), ("no-such-file", "missing")]
        {
            let doc = document(&os, "editor", &fixture(name)).unwrap();
            assert_eq!(doc.kind, RefKind::File);
            assert_eq!(reopen(&os, doc.snapshot_app.as_deref().unwrap(), doc.target("macOS").unwrap()), status);
        }
        assert_eq!(os.0.lock().unwrap().len(), 1);
        assert!(document(&os, "editor", "https://example.org").is_none());
    }
}

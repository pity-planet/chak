//! Which file a window shows. Windows does not say it, but the title has the name of the file, and what was opened lately
//! lies as a shortcut in a folder of the system. Only a file that both agree on is taken.

use std::path::{Path, PathBuf};
use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    STGM_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Recent, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT, SLGP_RAWPATH,
};

/// Parts of a title that may be a name, the most likely one first. Marks of what is not saved are left out.
fn parts(title: &str) -> Vec<String> {
    let mut t = title.replace([' ', '\u{200e}'], " ");
    for dash in [" — ", " – ", " | "] {
        t = t.replace(dash, " - ");
    }
    let mut all: Vec<String> = Vec::new();
    // A name may have the dash in it, so the longest piece from the front comes first.
    let pieces: Vec<&str> = t.split(" - ").collect();
    for n in (1..=pieces.len()).rev() {
        all.push(pieces[..n].join(" - "));
    }
    all.extend(pieces.iter().skip(1).map(|p| (*p).to_owned()));
    let clean = |p: String| {
        let p = p.trim().trim_start_matches(['*', '●', '•']).trim_end_matches('*');
        // Such as "[읽기 전용]", "(보호된 보기)" or the folder in brackets.
        let p = p.split(" [").next().unwrap_or(p).split(" (").next().unwrap_or(p);
        p.trim().to_owned()
    };
    let whole: Vec<String> =
        all.iter().map(|p| p.trim().trim_start_matches(['*', '●', '•']).trim().to_owned()).collect();
    let mut out: Vec<String> = Vec::new();
    for p in whole.into_iter().chain(all.into_iter().map(clean)) {
        if !p.is_empty() && p.len() < 300 && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}
/// A folder that stands in the title: "이름.hwp [C:\일\] - 한글".
fn spelled(title: &str) -> Option<PathBuf> {
    let at = title.char_indices().find(|(i, c)| c.is_ascii_alphabetic() && title[*i + 1..].starts_with(":\\"))?.0;
    let rest = &title[at..];
    let end = rest.find([']', '|', '"', '<', '>', '*', '?']).unwrap_or(rest.len());
    let place = rest[..end].trim();
    let whole = PathBuf::from(place);
    if whole.is_file() {
        return Some(whole);
    }
    let short = place.rsplit_once(" - ").map(|(p, _)| PathBuf::from(p.trim())).filter(|p| p.is_file());
    let named = title[..at].trim_end_matches(['[', '(', ' ']).trim().trim_start_matches(['*', '●']).trim();
    short.or_else(|| Some(whole.join(named)).filter(|p| !named.is_empty() && p.is_file()))
}

struct Com(bool);
impl Com {
    fn new() -> Self {
        // SAFETY: balanced below. Another mode on this thread is as good.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: only what was begun here.
            unsafe { CoUninitialize() };
        }
    }
}
fn target(link: &Path) -> Option<PathBuf> {
    // SAFETY: a buffer of the size that is told; the file is only read.
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link), STGM_READ).ok()?;
        let mut path = [0u16; 1024];
        l.GetPath(&mut path, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
        let n = path.iter().position(|c| *c == 0)?;
        (n > 0).then(|| PathBuf::from(String::from_utf16_lossy(&path[..n])))
    }
}
fn recent() -> Option<PathBuf> {
    // SAFETY: the text is given back once it was read.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Recent, KF_FLAG_DEFAULT, None).ok()?;
        let text = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0.cast()));
        text.map(PathBuf::from)
    }
}
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}
fn among(title: &str, dir: &Path) -> Option<PathBuf> {
    let links: Vec<(String, PathBuf)> = dir
        .read_dir()
        .ok()?
        .flatten()
        .filter_map(|e| Some((e.file_name().to_str()?.strip_suffix(".lnk")?.to_owned(), e.path())))
        .take(5000)
        .collect();
    let _com = Com::new();
    for p in parts(title) {
        // The system numbers shortcuts with the same name: "표.xlsx (2)".
        let base = |name: &str| {
            name.rsplit_once(" (").filter(|(_, n)| n.ends_with(')')).map_or(name.to_owned(), |(b, _)| b.to_owned())
        };
        let stem =
            |name: &str| Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        for whole in [true, false] {
            let named = |n: &str| if whole { same(n, &p) } else { same(&stem(n), &p) };
            let mut found: Vec<PathBuf> = links
                .iter()
                .filter(|(n, _)| named(n) || named(&base(n)))
                .filter_map(|(_, l)| target(l))
                .filter(|t| t.is_file() && t.file_name().is_some_and(|n| named(&n.to_string_lossy())))
                .collect();
            found.sort();
            found.dedup();
            // Two files of one name: nobody can tell which one it is.
            match found.len() {
                0 => {}
                1 => return found.pop(),
                _ => return None,
            }
        }
    }
    None
}
pub fn shown(title: &str) -> Option<PathBuf> {
    spelled(title).or_else(|| among(title, &recent()?))
}
/// The file as an address. Nothing for one that lies on another computer.
pub fn address(file: &Path) -> Option<String> {
    let s = file.to_str().filter(|s| s.as_bytes().get(1) == Some(&b':'))?;
    let mut out = String::from("file:///");
    for b in s.bytes() {
        match b {
            b'\\' => out.push('/'),
            b':' | b'/' | b'-' | b'.' | b'_' | b'~' => out.push(b.into()),
            b if b.is_ascii_alphanumeric() => out.push(b.into()),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(dir: &Path, name: &str, to: &Path) {
        // SAFETY: as above; writes into the folder of the test.
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(&HSTRING::from(to)).unwrap();
            l.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(dir.join(name).as_path()), true).unwrap();
        }
    }
    #[test]
    fn the_file_is_found_by_the_title_and_what_was_opened() {
        let d = std::env::temp_dir().join(format!("chak-papers-{}", std::process::id()));
        let (work, other, recent) = (d.join("일"), d.join("딴 데"), d.join("recent"));
        for p in [&work, &other, &recent] {
            std::fs::create_dir_all(p).unwrap();
        }
        let file = |dir: &Path, n: &str| {
            std::fs::write(dir.join(n), "x").unwrap();
            dir.join(n)
        };
        let _com = Com::new();
        let plan = file(&work, "계획 - 최종.docx");
        link(&recent, "계획 - 최종.docx.lnk", &plan);
        link(&recent, "표.xlsx.lnk", &file(&work, "표.xlsx"));
        link(&recent, "표.xlsx (2).lnk", &file(&other, "표.xlsx"));
        link(&recent, "없음.pdf.lnk", &work.join("없음.pdf"));
        let find = |t: &str| among(t, &recent);
        assert_eq!(find("계획 - 최종.docx - Word").as_deref(), Some(plan.as_path()));
        // Where Windows hides the ends of names, and with a mark behind it.
        assert_eq!(find("*계획 - 최종 [읽기 전용] - Word").as_deref(), Some(plan.as_path()));
        // Two of one name, one that is gone, and none at all.
        assert_eq!((find("표.xlsx - Excel"), find("없음.pdf - 뷰어"), find("받은 편지함 - 메일")), (None, None, None));
        // The folder in the title says which one.
        let title = format!("표.xlsx [{}\\] - 한글", other.display());
        assert_eq!(spelled(&title).as_deref(), Some(other.join("표.xlsx").as_path()));
        assert_eq!(spelled(&format!("{} - 편집기", plan.display())).as_deref(), Some(plan.as_path()));
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(address(Path::new(r"C:\a b#1\가.txt")).as_deref(), Some("file:///C:/a%20b%231/%EA%B0%80.txt"));
        assert_eq!(address(Path::new(r"\\server\a.txt")), None);
    }
}

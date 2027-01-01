//! What a program is called, as its maker wrote it into the file: "Microsoft Edge" and not "msedge".

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Storage::FileSystem::*;

/// The name of the program at a path. It is read once for every path.
pub fn of(path: &str) -> String {
    static KNOWN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let known = |f: &mut dyn FnMut(&mut HashMap<String, String>)| {
        f(KNOWN.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default());
    };
    let mut name = None;
    known(&mut |k| name = k.get(path).cloned());
    name.unwrap_or_else(|| {
        let name = chosen(written(path), path);
        known(&mut |k| drop(k.insert(path.to_owned(), name.clone())));
        name
    })
}
fn stem(path: &str) -> String {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}
/// Some makers write a whole sentence there, or leave it empty. Then the name of the file says more.
fn chosen(written: Option<String>, path: &str) -> String {
    let stem = stem(path);
    let short = written.map(|w| w.trim().trim_end_matches(".exe").to_owned());
    match short.filter(|w| !w.is_empty() && w.chars().count() <= 32) {
        // Only capitals were added: "claude" and "Claude" are the same, and the maker knows better.
        Some(w) => w,
        None => {
            let mut c = stem.chars();
            c.next().map(|first| first.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}
/// The description in the language of the system.
fn written(path: &str) -> Option<String> {
    let file = HSTRING::from(path);
    let mut other = 0;
    // SAFETY: the buffer is as large as the system asks for, and the text it points into is read while it is alive.
    unsafe {
        let n = GetFileVersionInfoSizeExW(FILE_VER_GET_LOCALISED, &file, &mut other);
        if n == 0 {
            return None;
        }
        // Aligned for the numbers in it.
        let mut all = vec![0u32; n as usize / 4 + 1];
        GetFileVersionInfoExW(FILE_VER_GET_LOCALISED, &file, None, n, all.as_mut_ptr().cast()).ok()?;
        let value = |what: &str| {
            let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
            let what = HSTRING::from(what);
            (VerQueryValueW(all.as_ptr().cast(), PCWSTR(what.as_ptr()), &mut at, &mut len).as_bool()
                && !at.is_null()
                && len > 0)
                .then_some((at, len))
        };
        let (at, len) = value("\\VarFileInfo\\Translation").filter(|v| v.1 >= 4)?;
        let pairs = std::slice::from_raw_parts(at.cast::<[u16; 2]>(), len as usize / 4);
        pairs.iter().find_map(|[language, page]| {
            let (at, len) = value(&format!("\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"))?;
            let text = std::slice::from_raw_parts(at.cast::<u16>(), len as usize);
            let text = String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default());
            (!text.trim().is_empty()).then_some(text)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_name_the_maker_gave_or_that_of_the_file() {
        let name = |w: Option<&str>| chosen(w.map(Into::into), r"C:\Programs\editor.exe");
        assert_eq!(name(Some("Microsoft Edge ")), "Microsoft Edge");
        assert_eq!(name(Some("Setup.exe")), "Setup");
        for nothing in [None, Some(" "), Some("A program that does this and that and also something else")] {
            assert_eq!(name(nothing), "Editor");
        }
    }
    #[test]
    fn reads_it_from_a_program_of_the_system() {
        let notepad = std::env::var("WINDIR").unwrap() + r"\System32\cmd.exe";
        let name = of(&notepad);
        assert!(!name.is_empty() && name != "Cmd", "{name}");
        assert_eq!(of(r"C:\not\there\tool.exe"), "Tool");
    }
}

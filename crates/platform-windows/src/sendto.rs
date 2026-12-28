//! The computers of the user in the Explorer's "Send to" menu. An entry is a shortcut to this app in a folder of the user;
//! the Explorer starts it with all chosen files at once.

use ol_core::{AppError, AppResult};
use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{FOLDERID_SendTo, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT};

/// Ours are known by the end of their name; nothing else in the folder is touched.
const END: &str = " (기기 함께 쓰기).lnk";

pub fn set(places: &[(String, String)]) -> AppResult<()> {
    let places = places.to_vec();
    // The shell wants a single-threaded apartment of its own.
    let done = std::thread::spawn(move || {
        // SAFETY: paired with the call below on this very thread.
        if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
            return None;
        }
        let r = write(&places);
        // SAFETY: the shell objects are gone.
        unsafe { CoUninitialize() };
        r
    });
    done.join().ok().flatten().ok_or_else(|| AppError::internal("‘보내기’ 메뉴에 기기를 넣지 못했습니다."))
}

fn write(places: &[(String, String)]) -> Option<()> {
    // SAFETY: the text belongs to the caller and is given back once it has been read.
    let dir = unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_SendTo, KF_FLAG_DEFAULT, None).ok()?;
        let text = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        std::path::PathBuf::from(text.ok()?)
    };
    let name = |place: &str| {
        let clean: String =
            place.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) || c.is_control() { '_' } else { c }).collect();
        format!("{}{END}", clean.trim())
    };
    let wanted: Vec<String> = places.iter().map(|(n, _)| name(n)).collect();
    for e in dir.read_dir().ok()?.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.ends_with(END) && !wanted.contains(&n) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let app = HSTRING::from(std::env::current_exe().ok()?.as_path());
    for ((_, arguments), file) in places.iter().zip(&wanted) {
        // SAFETY: every text lives through the call it is given to.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            link.SetPath(&app).ok()?;
            link.SetArguments(&HSTRING::from(arguments.as_str())).ok()?;
            link.SetIconLocation(&app, 0).ok()?;
            link.cast::<IPersistFile>().ok()?.Save(&HSTRING::from(dir.join(file).as_path()), true).ok()?;
        }
    }
    Some(())
}

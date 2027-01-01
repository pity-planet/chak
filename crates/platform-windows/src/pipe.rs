//! A way for the short-lived helper of this app to tell the running one something: a named pipe that only takes words from
//! this computer. The system lets nobody but this user and administrators write into it.

use ol_core::{AppError, AppResult};
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_NO_DATA, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Pipes::*;

/// More than this is nothing of ours.
const MOST: u64 = 4096;
fn path(name: &str) -> String {
    format!(r"\\.\pipe\{name}")
}
fn open(name: &str, first: bool) -> Option<OwnedHandle> {
    let mut access = PIPE_ACCESS_INBOUND;
    if first {
        // Somebody else who sits at this name is noticed instead of listened to.
        access |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let how = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    // SAFETY: a terminated name and plain numbers; the handle belongs to us alone.
    unsafe {
        let h = CreateNamedPipeW(&HSTRING::from(path(name)), access, how, 4, 0, MOST as u32, 0, None);
        (h != INVALID_HANDLE_VALUE).then(|| OwnedHandle::from_raw_handle(h.0))
    }
}
/// Hears what is said into the pipe, one speaker after the other, until `on` says no. `tell` with nothing wakes it.
pub fn listen(
    name: &str,
    on: impl Fn() -> bool + Send + 'static,
    hear: impl Fn(&str) + Send + 'static,
) -> AppResult<()> {
    // The one before may still be on its way out.
    let first = (0..20).find_map(|_| {
        let h = open(name, true);
        if h.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        h
    });
    let mut next = Some(first.ok_or_else(|| AppError::internal("AI 작업 알림을 시작하지 못했습니다."))?);
    let name = name.to_owned();
    std::thread::spawn(move || {
        while let Some(h) = next.take() {
            // SAFETY: our own pipe, which waits here for somebody to speak.
            let came = unsafe { ConnectNamedPipe(HANDLE(h.as_raw_handle()), None) };
            if !on() {
                return;
            }
            // Another one waits while this one is heard, so that nobody finds the door closed.
            next = open(&name, false);
            // Somebody who was quick has spoken and gone before we asked. What was said is still there.
            let spoke = |e: &windows::core::Error| {
                [ERROR_PIPE_CONNECTED, ERROR_NO_DATA].iter().any(|k| e.code() == k.to_hresult())
            };
            if came.as_ref().err().is_none_or(spoke) {
                let mut text = String::new();
                if std::fs::File::from(h).take(MOST).read_to_string(&mut text).is_ok() && !text.is_empty() {
                    hear(&text);
                }
            }
        }
    });
    Ok(())
}
pub fn tell(name: &str, line: &[u8]) -> std::io::Result<()> {
    std::fs::OpenOptions::new().write(true).open(path(name))?.write_all(line)
}
/// The programs this one was started by, the nearest first.
pub fn parents(most: usize) -> Vec<i32> {
    let mut all = std::collections::HashMap::new();
    // SAFETY: a sized record that the system fills, and a snapshot that is given back.
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
        let _end = windows::core::Owned::new(s);
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut p).is_ok();
        while more {
            all.insert(p.th32ProcessID, p.th32ParentProcessID);
            more = Process32NextW(s, &mut p).is_ok();
        }
    }
    let mut out = Vec::new();
    let mut at = std::process::id();
    while let Some(&up) = all.get(&at).filter(|_| out.len() < most) {
        if up == 0 || out.contains(&(up as i32)) {
            break;
        }
        out.push(up as i32);
        at = up;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc::channel, Arc};
    use std::time::Duration;
    #[test]
    fn words_arrive_and_a_new_listener_takes_over() {
        let name = format!("ol-test-{}", std::process::id());
        let (tx, rx) = channel();
        let on = Arc::new(AtomicBool::new(true));
        let (still, tell_on) = (on.clone(), tx.clone());
        listen(&name, move || still.load(Ordering::SeqCst), move |t| tell_on.send(t.to_owned()).unwrap()).unwrap();
        for i in 0..60 {
            let word = format!("{i} 번째");
            tell(&name, word.as_bytes()).unwrap();
            assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), word);
        }
        on.store(false, Ordering::SeqCst);
        tell(&name, b"").unwrap();
        listen(&name, || true, move |t| tx.send(format!("new {t}")).unwrap()).unwrap();
        tell(&name, b"four").unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), "new four");
    }
    #[test]
    fn somebody_started_this() {
        let all = parents(12);
        assert!(!all.is_empty() && !all.contains(&(std::process::id() as i32)));
    }
}

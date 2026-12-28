use crate::{desktop, logic, selection};
use ol_core::{
    platform::{TrashListener, TrashOutcome},
    AppError, AppResult,
};
use std::{
    cell::{Cell, RefCell},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::*,
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::*,
        Storage::FileSystem::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{
            Accessibility::*,
            Input::{Ime::ImmGetDefaultIMEWnd, KeyboardAndMouse::VK_BACK},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
};

#[derive(Default)]
pub struct Backspace(Mutex<Option<Running>>);
struct Running {
    enabled: Arc<AtomicBool>,
    thread_id: u32,
    hook: thread::JoinHandle<()>,
}
// Paths and COM objects never reach the keyboard thread.
struct Hint {
    front: usize,
    focus: usize,
    checked: Instant,
}
type Cache = Arc<Mutex<Option<Hint>>>;
struct Tap {
    enabled: Arc<AtomicBool>,
    cache: Cache,
    work: SyncSender<Instant>,
    held: bool,
}
struct Snapshot {
    front: usize,
    focus: usize,
    files: Vec<FileIdentity>,
    checked: Instant,
}
thread_local! {
    static TAP: RefCell<Option<Tap>> = const { RefCell::new(None) };
    static DIRTY: Cell<bool> = const { Cell::new(true) };
    static CACHE: RefCell<Option<Cache>> = const { RefCell::new(None) };
}
fn fail() -> AppError {
    AppError::internal("‘Backspace로 삭제’를 시작하지 못했습니다.")
}
impl Backspace {
    pub fn start(&self, listener: TrashListener) -> AppResult<()> {
        let mut slot = self.0.lock().map_err(|_| fail())?;
        if slot.as_ref().is_some_and(|r| r.enabled.load(SeqCst)) {
            return Ok(());
        }
        let enabled = Arc::new(AtomicBool::new(true));
        let cache = Arc::new(Mutex::new(None));
        let (work, rx) = sync_channel(1);
        let (ready, status) = channel();
        let worker_enabled = enabled.clone();
        let shared = cache.clone();
        thread::Builder::new()
            .spawn(move || worker(shared, worker_enabled, rx, listener, ready))
            .map_err(|_| fail())?;
        if status.recv_timeout(Duration::from_secs(2)) != Ok(true) {
            enabled.store(false, SeqCst);
            return Err(fail());
        }
        let state = Tap { enabled: enabled.clone(), cache, work, held: true };
        let (ready, status) = channel();
        let hook = thread::Builder::new().spawn(move || hook_loop(state, ready)).map_err(|_| {
            enabled.store(false, SeqCst);
            fail()
        })?;
        let Ok(thread_id) = status.recv_timeout(Duration::from_secs(2)) else {
            enabled.store(false, SeqCst);
            return Err(fail());
        };
        *slot = Some(Running { enabled, thread_id, hook });
        Ok(())
    }
    pub fn on(&self) -> bool {
        self.0.lock().is_ok_and(|slot| slot.as_ref().is_some_and(|r| r.enabled.load(SeqCst) && !r.hook.is_finished()))
    }
    pub fn stop(&self) {
        if let Ok(mut slot) = self.0.lock() {
            if let Some(r) = slot.take() {
                r.enabled.store(false, SeqCst);
                // SAFETY: private thread queue exists before startup acknowledgement.
                if unsafe { PostThreadMessageW(r.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok() {
                    let _ = r.hook.join();
                }
            }
        }
    }
}
impl Drop for Backspace {
    fn drop(&mut self) {
        self.stop()
    }
}
fn hook_loop(mut state: Tap, ready: Sender<u32>) {
    // SAFETY: low level hook callback runs on this pumping thread with initialized TLS.
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let Ok(module) = GetModuleHandleW(None) else { return };
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), Some(module.into()), 0) else { return };
        state.held = desktop::down(VK_BACK);
        let enabled = state.enabled.clone();
        TAP.with(|slot| slot.replace(Some(state)));
        if ready.send(GetCurrentThreadId()).is_ok() {
            while enabled.load(SeqCst) && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                DispatchMessageW(&msg);
            }
        }
        enabled.store(false, SeqCst);
        let _ = UnhookWindowsHookEx(hook);
    }
}
extern "system" fn keyboard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: WH_KEYBOARD_LL provides a valid record for HC_ACTION only.
    unsafe {
        if code == 0 {
            let event = &*(l.0 as *const KBDLLHOOKSTRUCT);
            let injected = event.flags.0 & (LLKHF_INJECTED.0 | LLKHF_LOWER_IL_INJECTED.0) != 0;
            // A test has no hand to press a real key with.
            #[cfg(feature = "probe")]
            let injected = injected && std::env::var_os("OL_TEST_KEYS").is_none();
            if event.vkCode == u32::from(VK_BACK.0)
                && !injected
                && TAP.with(|slot| {
                    let Ok(mut slot) = slot.try_borrow_mut() else { return false };
                    let Some(tap) = slot.as_mut() else { return false };
                    let repeat = tap.held;
                    tap.held = event.flags.0 & LLKHF_UP.0 == 0;
                    if !tap.held || repeat || w.0 != WM_KEYDOWN as usize || !tap.enabled.load(SeqCst) {
                        return false;
                    }
                    let Ok(mut cache) = tap.cache.try_lock() else { return false };
                    let Some(s) = cache.as_ref() else { return false };
                    let front = GetForegroundWindow();
                    let matches = front.0 as usize == s.front && focus(front).is_some_and(|f| f.0 as usize == s.focus);
                    if !logic::plain_backspace(
                        event.vkCode,
                        injected,
                        repeat,
                        desktop::modified(),
                        s.checked.elapsed().as_millis(),
                        matches,
                    ) {
                        return false;
                    }
                    let sent = tap.work.try_send(s.checked).is_ok();
                    *cache = None;
                    sent
                })
            {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}
fn focus(h: HWND) -> Option<HWND> {
    let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as _, ..Default::default() };
    // SAFETY: sized record for current foreground queue, no cross-process messages.
    unsafe { GetGUIThreadInfo(0, &mut gui) }.ok()?;
    (gui.hwndActive == h && !gui.hwndFocus.is_invalid() && gui.hwndCaret.is_invalid() && gui.flags.0 == 0)
        .then_some(gui.hwndFocus)
}
extern "system" fn changed(_: HWINEVENTHOOK, event: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    // SAFETY: filter to the active frame and its children.
    unsafe {
        let front = GetForegroundWindow();
        if event != EVENT_SYSTEM_FOREGROUND && front != h && !IsChild(front, h).as_bool() {
            return;
        }
    }
    DIRTY.set(true);
    CACHE.with(|c| {
        if let Some(cache) = c.borrow().as_ref() {
            if let Ok(mut slot) = cache.lock() {
                *slot = None
            }
        }
    })
}
fn worker(cache: Cache, enabled: Arc<AtomicBool>, rx: Receiver<Instant>, listener: TrashListener, ready: Sender<bool>) {
    // SAFETY: out-of-context events execute here. All Shell and UIA objects drop before COM shutdown.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return;
        }
        CACHE.with(|c| c.replace(Some(cache.clone())));
        let hooks = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_OBJECT_FOCUS, EVENT_OBJECT_SELECTIONWITHIN),
            (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_VALUECHANGE),
        ]
        .map(|(a, b)| {
            SetWinEventHook(a, b, None, Some(changed), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
        });
        let ok = hooks.iter().all(|h| !h.is_invalid());
        if ready.send(ok).is_ok() && ok {
            let mut last: Option<Snapshot> = None;
            // The one before it. A key pressed while a new one is taken still means this one.
            let mut older: Option<Snapshot> = None;
            while enabled.load(SeqCst) {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                if let Ok(token) = rx.try_recv() {
                    let meant = [last.take(), older.take()].into_iter().flatten().find(|s| s.checked == token);
                    if let Some(expected) = meant {
                        // Looks at everything anew before it moves anything.
                        let result = execute(expected, enabled.clone());
                        if enabled.load(SeqCst) {
                            listener(result)
                        }
                    }
                }
                if last.as_ref().is_some_and(|s| s.checked.elapsed().as_millis() >= 450) {
                    last = None;
                    if let Ok(mut slot) = cache.lock() {
                        *slot = None
                    }
                }
                // A selection the user leaves alone sends no more events, so look again before the hint gets too old.
                if last.as_ref().is_some_and(|s| s.checked.elapsed().as_millis() >= 200) {
                    DIRTY.set(true);
                }
                if DIRTY.replace(false) {
                    older = last.take();
                    last = snapshot();
                    if !DIRTY.get() {
                        if let Ok(mut slot) = cache.lock() {
                            *slot = last.as_ref().map(|s| Hint { front: s.front, focus: s.focus, checked: s.checked })
                        }
                    }
                }
                // Window events end the wait at once. Key presses only matter while a selection is known.
                let wait = if last.is_some() { 12 } else { 250 };
                MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
        for hook in hooks {
            if !hook.is_invalid() {
                let _ = UnhookWinEvent(hook);
            }
        }
        CoUninitialize();
    }
}
#[derive(Clone, PartialEq)]
struct FileIdentity(PathBuf, u32, u32, u32, u64, u64);
fn validate(path: &Path) -> Option<FileIdentity> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    let s = path.to_str()?;
    if !logic::safe_path(s) {
        return None;
    }
    let root = HSTRING::from(&s[..3]);
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as _, ..Default::default() };
    // SAFETY: validated drive root, initialized recycle bin query.
    let drive_type = unsafe {
        let drive_type = GetDriveTypeW(&root);
        if !logic::local_item(drive_type, 0) {
            return None;
        }
        SHQueryRecycleBinW(&root, &mut info).ok()?;
        drive_type
    };
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part);
        if current.parent().is_none() {
            continue;
        }
        let attr = std::fs::symlink_metadata(&current).ok()?.file_attributes();
        if !logic::local_item(drive_type, attr) {
            return None;
        }
    }
    let m = std::fs::symlink_metadata(path).ok()?;
    if !m.is_file() || !logic::local_item(drive_type, m.file_attributes()) {
        return None;
    }
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let mut id = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the borrowed file handle remains open for the entire query.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut id) }.ok()?;
    if !logic::local_item(drive_type, id.dwFileAttributes) || id.nNumberOfLinks != 1 {
        return None;
    }
    Some(FileIdentity(
        path.to_owned(),
        id.dwVolumeSerialNumber,
        id.nFileIndexHigh,
        id.nFileIndexLow,
        m.last_write_time(),
        m.file_size(),
    ))
}
fn snapshot() -> Option<Snapshot> {
    let checked = Instant::now();
    // SAFETY: inspect only the foreground Explorer process and visible file view, on the worker.
    unsafe {
        let h = GetForegroundWindow();
        if !selection::explorer(h) {
            return None;
        }
        let mut pid = 0;
        let mut shell = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
        // Folders may have a process of their own beside the one of the desktop, but it is the same program.
        if !logic::explorer_pid(pid, shell) && !crate::windows::same_program(pid, shell) {
            return None;
        }
        let f = focus(h)?;
        let mut class = [0; 64];
        GetClassNameW(f, &mut class);
        let ime = ImmGetDefaultIMEWnd(f);
        const IMC_GETOPENSTATUS: usize = 5;
        let mut open = 0;
        if ime.is_invalid()
            || SendMessageTimeoutW(
                ime,
                WM_IME_CONTROL,
                WPARAM(IMC_GETOPENSTATUS),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                40,
                Some(&mut open),
            )
            .0 == 0
        {
            return None;
        }
        let element = selection::focused(h)?;
        let item: IUIAutomationSelectionItemPattern = element.GetCurrentPatternAs(UIA_SelectionItemPatternId).ok()?;
        if !logic::file_focus(
            &crate::displays::wide(&class),
            element.CurrentControlType().ok()?.0,
            item.CurrentIsSelected().ok()?.as_bool(),
            open != 0,
        ) {
            return None;
        }
        let (view, paths) = selection::files(h, true)?;
        if !logic::view_selection(f == view || IsChild(view, f).as_bool(), paths.len()) {
            return None;
        }

        let files = paths.iter().map(|p| validate(p)).collect::<Option<Vec<_>>>()?;
        crate::recycle::Target::prepare(paths.first()?)?;
        if GetForegroundWindow() != h || focus(h)? != f || checked.elapsed().as_millis() >= 450 {
            return None;
        }
        Some(Snapshot { front: h.0 as usize, focus: f.0 as usize, files, checked })
    }
}
fn execute(expected: Snapshot, enabled: Arc<AtomicBool>) -> TrashOutcome {
    let total = expected.files.len();
    let Some(targets) =
        expected.files.iter().map(|file| crate::recycle::Target::prepare(&file.0)).collect::<Option<Vec<_>>>()
    else {
        return TrashOutcome::Left("unsupported");
    };
    if !snapshot()
        .is_some_and(|now| now.front == expected.front && now.focus == expected.focus && now.files == expected.files)
        || expected.checked.elapsed().as_millis() >= 900
    {
        return TrashOutcome::Left("changed");
    }
    for (index, (file, target)) in expected.files.iter().zip(targets).enumerate() {
        // SAFETY: no ownership is taken of the foreground window.
        let front = unsafe { GetForegroundWindow() };
        if validate(&file.0).as_ref() != Some(file)
            || expected.checked.elapsed().as_millis() >= 900
            || !enabled.load(SeqCst)
            || desktop::modified()
            || front.0 as usize != expected.front
            || focus(front).map(|f| f.0 as usize) != Some(expected.focus)
            || !target.recycle()
        {
            return TrashOutcome::Unconfirmed { left: total - index };
        }
    }
    TrashOutcome::Moved { count: total }
}

use crate::window::{AppInfo, Display, Rect, WindowInfo};
use crate::{AppError, AppResult, CapabilityInfo};

fn missing<T>() -> AppResult<T> {
    Err(AppError::unsupported("이 운영체제에서는 아직 지원하지 않습니다."))
}

/// What came of one Backspace in the file manager. Counts and fixed reason codes only, never names or paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrashOutcome {
    Moved {
        count: usize,
    },
    /// The command was given, but this many items are still in the list; the OS may be asking something.
    Unconfirmed {
        left: usize,
    },
    /// Nothing was done and the key kept its normal meaning.
    Left(&'static str),
    /// The feature switched itself off.
    Stopped,
}
pub type TrashListener = std::sync::Arc<dyn Fn(TrashOutcome) + Send + Sync>;

/// The current default output device. Levels are 0.0 to 1.0 and always read back from the OS.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Audio {
    pub device: String,
    /// `None` when the device has no software volume, as with many HDMI outputs.
    pub level: Option<f64>,
    pub muted: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Locked,
    Unlocked,
    Asleep,
    Awake,
    /// Somebody set the system clock.
    ClockSet,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Load {
    /// Share of all cores in use, 0 to 1.
    pub cpu: f64,
    pub memory_used: u64,
    pub memory_total: u64,
    /// Bytes per second from and to the network.
    pub down: f64,
    pub up: f64,
    /// How hard the system holds back because of heat: 0 not at all, 3 as hard as it can.
    pub heat: u8,
    /// The three busiest apps with a window of their own.
    pub apps: Vec<BusyApp>,
}
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BusyApp {
    pub id: String,
    pub name: String,
    /// Share of one core.
    pub cpu: f64,
    pub memory: u64,
}
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    /// 0 to 100.
    pub percent: u8,
    pub charging: bool,
    /// Runs from the wall, whether or not it charges.
    pub plugged: bool,
    /// The system's own estimate, when it has one.
    pub minutes_left: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Brightness {
    pub display_id: String,
    pub name: String,
    /// Read back from the hardware or driver; `None` with a reason when that is impossible.
    pub level: Option<f64>,
    pub reason: Option<String>,
}

/// What the user has selected in the front app. Stays inside the host: the UI only gets kinds and counts.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Selected {
    #[default]
    Nothing,
    Files(Vec<std::path::PathBuf>),
    Text(String),
}

/// Lowest brightness this app ever sets, so that nobody ends up in front of a black screen.
pub const MIN_BRIGHTNESS: f64 = 0.05;

/// OS access. Defaults are the safe answer; an adapter overrides only what it really implements.
///
/// Every method may be called from any thread. An adapter that needs the main thread or a COM apartment arranges
/// that itself. Calls into other apps must time out instead of hanging with them.
pub trait PlatformAdapter: Send + Sync {
    /// The calendar and the reminders of the system. `None` where they cannot be reached.
    fn agenda(&self) -> Option<std::sync::Arc<dyn crate::agenda::Agenda>> {
        None
    }
    fn snapshot_support(&self) -> AppResult<()> {
        Err(AppError::unsupported("열린 문서와 탭 저장은 macOS에서만 사용할 수 있습니다."))
    }
    fn document_url(&self, _id: &str) -> AppResult<Option<String>> {
        missing()
    }
    fn open_document(&self, _app: &str, _path: &str) -> AppResult<()> {
        missing()
    }
    fn browser_tabs(&self, _app: &str, _open: &[String]) -> AppResult<String> {
        missing()
    }
    fn os_name(&self) -> &'static str;
    /// Reads current permission and capability state. Must never show a permission prompt.
    fn capabilities(&self) -> Vec<CapabilityInfo>;
    /// Opens the OS settings page for a capability from the registry.
    fn open_settings(&self, _capability_id: &str) -> AppResult<()> {
        Err(AppError::unsupported("시스템 설정에서 열 수 없는 항목입니다."))
    }

    fn list_displays(&self) -> AppResult<Vec<Display>> {
        missing()
    }
    /// Ordinary top-level windows of other apps, front to back where the OS reports an order.
    /// The app's own windows, system surfaces and windows of higher privilege are left out.
    fn list_windows(&self) -> AppResult<Vec<WindowInfo>> {
        missing()
    }
    /// The window that has keyboard focus in the active app, if it is one `list_windows` would return.
    fn foreground_window(&self) -> AppResult<Option<WindowInfo>> {
        missing()
    }
    /// Current state of one window. `NotFound` once it is closed, even if the OS reuses its handle.
    fn window(&self, _id: &str) -> AppResult<WindowInfo> {
        missing()
    }
    #[cfg(windows)]
    fn restore_topmost(&self, _id: &str, _on: bool) -> AppResult<()> {
        missing()
    }
    /// Asks the OS to move and resize, then returns the position read back afterwards.
    fn place_window(&self, _id: &str, _rect: Rect) -> AppResult<Rect> {
        missing()
    }
    fn set_minimized(&self, _id: &str, _minimized: bool) -> AppResult<()> {
        missing()
    }
    /// Unminimizes if needed, brings the window forward and focuses it.
    /// Lets a window step out of full screen, or into it.
    fn set_full_screen(&self, _id: &str, _on: bool) -> AppResult<()> {
        missing()
    }
    fn activate_window(&self, _id: &str) -> AppResult<()> {
        missing()
    }
    /// Hides or shows the whole app a window belongs to, without bringing it to the front.
    fn hide_app(&self, _id: &str, _hidden: bool) -> AppResult<()> {
        missing()
    }
    /// Moves a window without resizing it and without waiting for the result. It may end up outside the screen.
    fn shift_window(&self, _id: &str, _x: f64, _y: f64) -> AppResult<()> {
        missing()
    }
    /// When this app is in front without a visible window, hands the front to the app the user sees.
    fn yield_front(&self, _pid: i32) -> AppResult<()> {
        Ok(())
    }
    /// Before this app is hidden: hands the front to an app on the desktop that is seen. Otherwise the system picks the one
    /// used before, and takes the person to its desktop.
    fn make_way(&self, _pid: i32) {}
    /// Windows of one app, on every desktop as far as the system tells.
    fn windows_of(&self, _app_id: &str) -> AppResult<Vec<WindowInfo>> {
        missing()
    }
    /// Starts an app, or asks a running one for a window, without bringing it to the front.
    fn open_behind(&self, _app_id: &str) -> AppResult<()> {
        missing()
    }
    /// Whether a window is hidden with its app or lies in the Dock.
    fn is_away(&self, _id: &str) -> bool {
        false
    }
    /// Whether a window is on the desktop the user sees now.
    fn is_here(&self, _id: &str) -> bool {
        true
    }
    /// Makes a window the one of its app that gets the keys, without bringing the app forward.
    fn make_main(&self, _id: &str) -> AppResult<()> {
        Ok(())
    }
    /// Puts a window before all others while the app that has the keyboard keeps it.
    fn lift(&self, _id: &str) -> bool {
        false
    }
    /// Puts the windows of an app on every desktop, or back where they were. False where that cannot be.
    fn everywhere(&self, _pid: i32, _on: bool) -> bool {
        false
    }
    /// Shows an app again that was hidden as a whole. False when there was nothing to show.
    fn unhide(&self, _app_id: &str) -> bool {
        false
    }
    /// Presses what is at a point of the screen inside this window, without bringing its app forward.
    fn press_at(&self, _id: &str, _x: f64, _y: f64) -> AppResult<()> {
        missing()
    }
    /// Waits until a window has the keyboard. False when it did not get it in time.
    fn wait_for_focus(&self, _id: &str, _within_ms: u64) -> bool {
        false
    }
    /// A short sound that something is ready or waits for the user.
    fn chime(&self) -> AppResult<()> {
        missing()
    }
    /// The first of these processes that is an ordinary app, as its identifier.
    fn app_of(&self, _pids: &[i32]) -> Option<String> {
        None
    }
    /// The app in front, also when it has no window open.
    fn front_app(&self) -> Option<String> {
        self.foreground_window().ok().flatten().map(|w| w.app_id)
    }
    /// Name other computers on the network find this one by.
    fn host_name(&self) -> String {
        String::new()
    }
    /// The screen is locked, so nobody who controls the computer sits in front of it.
    fn is_locked(&self) -> bool {
        // Not knowing counts as locked.
        true
    }
    /// Seconds since the last key or pointer movement. Only the time, never what was pressed.
    fn idle_seconds(&self) -> Option<f64> {
        None
    }
    /// Reports locking, unlocking, sleep and waking.
    fn watch_presence(&self, _listener: std::sync::Arc<dyn Fn(Presence) + Send + Sync>) -> AppResult<()> {
        missing()
    }
    /// Screens were connected, removed or arranged differently.
    fn watch_displays(&self, _listener: std::sync::Arc<dyn Fn() + Send + Sync>) -> AppResult<()> {
        missing()
    }
    /// Another output took over, or the volume was changed somewhere else.
    fn watch_audio(&self, _listener: std::sync::Arc<dyn Fn() + Send + Sync>) -> AppResult<()> {
        missing()
    }
    /// `None` for computers without a battery.
    fn battery(&self) -> Option<Battery> {
        None
    }
    /// How busy the computer is right now. Rates cover the time since the last call.
    fn load(&self) -> Option<Load> {
        None
    }
    /// Minutes the local time is ahead of UTC at a moment in Unix seconds.
    fn local_offset(&self, _at: i64) -> i32 {
        0
    }
    /// Gets a small https answer. Used only for services the user has switched on.
    fn fetch(&self, _url: &str) -> AppResult<Vec<u8>> {
        missing()
    }
    /// The same for an answer that may be longer, up to a size.
    fn fetch_long(&self, url: &str, _largest: usize) -> AppResult<Vec<u8>> {
        self.fetch(url)
    }
    /// Sends one https request and gives back the status and a small answer. Used only for what the user has agreed to send.
    fn post(
        &self,
        _url: &str,
        _headers: &[(&str, &str)],
        _body: &[u8],
        _wait: std::time::Duration,
    ) -> AppResult<(u16, Vec<u8>)> {
        missing()
    }
    /// Opens a file or folder with the app the user has chosen for it.
    fn open_path(&self, _path: &std::path::Path) -> AppResult<()> {
        missing()
    }
    /// Changes with every copy. `None` where that cannot be told.
    fn clipboard_count(&self) -> Option<i64> {
        None
    }
    /// Text on the clipboard, unless the app that put it there marked it as secret, passing or made by a machine.
    fn clipboard_text(&self) -> Option<String> {
        None
    }
    /// A picture on the clipboard as PNG, under the same conditions as the text, and only when there are no files.
    fn clipboard_picture(&self) -> Option<Vec<u8>> {
        None
    }
    /// Puts a PNG on the clipboard.
    fn set_clipboard_picture(&self, _png: &[u8]) -> AppResult<()> {
        missing()
    }
    /// All files on the clipboard, under the same conditions as the text. None of them when there are very many.
    fn clipboard_files(&self) -> Vec<std::path::PathBuf> {
        Vec::new()
    }
    /// Puts files on the clipboard, as the file manager does.
    fn set_clipboard_files(&self, _paths: &[std::path::PathBuf]) -> AppResult<()> {
        missing()
    }
    /// Whether `set_clipboard_files` works here.
    fn copies_files(&self) -> bool {
        false
    }
    /// How large the disk is that holds this folder, and how much of it is free, in bytes.
    fn disk(&self, _path: &std::path::Path) -> AppResult<(u64, u64)> {
        missing()
    }
    /// Whether the sizes of what belongs to other apps can be read. Never asks the user.
    fn sees_whole_disk(&self) -> bool {
        true
    }
    /// Places files can be sent to from the menu of the file manager: a name, and what this app is started with. Those of
    /// before that are not among them any more go away.
    fn offer_in_menu(&self, _places: &[(String, String)]) -> AppResult<()> {
        Ok(())
    }
    /// Shows what is in the trash.
    fn open_trash(&self) -> AppResult<()> {
        missing()
    }
    /// Moves one file to the trash, from where the user can put it back.
    fn trash(&self, _path: &std::path::Path) -> AppResult<()> {
        missing()
    }
    /// Process that owns a window.
    fn owner(&self, _id: &str) -> AppResult<i32> {
        missing()
    }
    /// Reports the process of every app that comes to the front. Event driven.
    fn watch_front(&self, _listener: std::sync::Arc<dyn Fn(i32) + Send + Sync>) -> AppResult<()> {
        missing()
    }
    /// Same as the user pressing the close button; the app may still ask to save. Never kills a process.
    fn close_window(&self, _id: &str) -> AppResult<()> {
        missing()
    }

    /// Shows an outline at `rect`, or removes it. It never takes focus or mouse events.
    fn preview(&self, _rect: Option<Rect>) -> AppResult<()> {
        missing()
    }
    /// Presses the OS's own "previous/next desktop" shortcut. `Ok` only after the OS reported the switch.
    fn step_desktop(&self, _forward: bool) -> AppResult<()> {
        missing()
    }

    fn audio(&self) -> AppResult<Audio> {
        missing()
    }
    /// Sets the default output device and returns its state read back afterwards.
    fn set_volume(&self, _level: f64) -> AppResult<Audio> {
        missing()
    }
    fn set_muted(&self, _muted: bool) -> AppResult<Audio> {
        missing()
    }
    /// One entry per connected display, including those that cannot be controlled.
    fn brightness(&self) -> AppResult<Vec<Brightness>> {
        missing()
    }
    /// Clamps to `MIN_BRIGHTNESS`; returns the level read back. Never dims with an overlay or gamma instead.
    fn set_brightness(&self, _display_id: &str, _level: f64) -> AppResult<f64> {
        missing()
    }
    /// Reads the selection once, when the user asks for it. Never polls. Text is cut at 100,000 characters.
    fn selection(&self) -> AppResult<Selected> {
        missing()
    }

    /// Turns plain Backspace on selected files into the file manager's own move to Trash, or stops doing so.
    fn start_backspace(&self, _listener: TrashListener) -> AppResult<()> {
        missing()
    }
    fn stop_backspace(&self) {}
    fn backspace_on(&self) -> bool {
        false
    }

    /// Installed apps the user can start, sorted by name.
    fn list_apps(&self) -> AppResult<Vec<AppInfo>> {
        missing()
    }
    /// Starts or activates an app by an identifier from `list_apps`. Never takes a command line.
    fn launch_app(&self, _app_id: &str) -> AppResult<()> {
        missing()
    }
    /// Shows a file or folder in the file manager.
    fn reveal(&self, _path: &std::path::Path) -> AppResult<()> {
        missing()
    }
    /// Opens an http(s) address in the default browser. The caller has already checked the scheme.
    fn open_url(&self, _url: &str) -> AppResult<()> {
        missing()
    }
    /// Square PNG icon of about `size` pixels, read from the installed app.
    fn app_icon(&self, _app_id: &str, _size: u32) -> AppResult<Vec<u8>> {
        missing()
    }
}

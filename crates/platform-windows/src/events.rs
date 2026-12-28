//! What the system tells about itself: that the screen is locked, that the computer sleeps, that screens or the sound have
//! changed. One hidden window and one thread that sleep in between.

use ol_core::{platform::Presence, AppError, AppResult};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use windows::core::{implement, w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::UI::WindowsAndMessaging::*;

type OnPresence = Arc<dyn Fn(Presence) + Send + Sync>;
type OnChange = Arc<dyn Fn() + Send + Sync>;
static PRESENCE: Mutex<Option<OnPresence>> = Mutex::new(None);
static DISPLAYS: Mutex<Option<OnChange>> = Mutex::new(None);

fn of<T: Clone>(m: &Mutex<Option<T>>) -> Option<T> {
    m.lock().unwrap_or_else(PoisonError::into_inner).clone()
}
fn failed() -> AppError {
    AppError::internal("시스템의 변화를 확인할 수 없습니다.")
}

extern "system" fn heard(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    const LOCK: usize = 7;
    const UNLOCK: usize = 8;
    let presence = match (m, w.0) {
        (WM_WTSSESSION_CHANGE, LOCK) => Some(Presence::Locked),
        (WM_WTSSESSION_CHANGE, UNLOCK) => Some(Presence::Unlocked),
        (WM_POWERBROADCAST, p) if p == PBT_APMSUSPEND as usize => Some(Presence::Asleep),
        (WM_POWERBROADCAST, p) if p == PBT_APMRESUMEAUTOMATIC as usize => Some(Presence::Awake),
        (WM_TIMECHANGE, _) => Some(Presence::ClockSet),
        _ => None,
    };
    if let (Some(p), Some(tell)) = (presence, of(&PRESENCE)) {
        tell(p);
    }
    // The taskbar moving or hiding changes the room there is as well.
    let room = m == WM_SETTINGCHANGE && w.0 == SPI_SETWORKAREA.0 as usize;
    if m == WM_DISPLAYCHANGE || room {
        if let Some(tell) = of(&DISPLAYS) {
            tell();
        }
    }
    // SAFETY: handed on as it came.
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// The window lives as long as the app. It is an ordinary one, since others are not told of screens and the clock.
fn listen() -> AppResult<()> {
    static STARTED: Mutex<bool> = Mutex::new(false);
    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    if *started {
        return Ok(());
    }
    let (tell, ready) = mpsc::channel();
    std::thread::Builder::new()
        .name("events".into())
        .spawn(move || {
            const NAME: PCWSTR = w!("ChakEvents");
            // SAFETY: a class and a window of this thread, which hands out its messages until the app ends.
            unsafe {
                let module = GetModuleHandleW(None).unwrap_or_default();
                let class = WNDCLASSW {
                    lpfnWndProc: Some(heard),
                    hInstance: module.into(),
                    lpszClassName: NAME,
                    ..Default::default()
                };
                RegisterClassW(&class);
                let style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                let made =
                    CreateWindowExW(style, NAME, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None);
                let Ok(h) = made else {
                    let _ = tell.send(false);
                    return;
                };
                let locks = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION).is_ok();
                let _ = tell.send(locks);
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                    DispatchMessageW(&m);
                }
            }
        })
        .map_err(|_| failed())?;
    *started = ready.recv().unwrap_or(false);
    if *started {
        Ok(())
    } else {
        Err(failed())
    }
}
pub fn presence(listener: OnPresence) -> AppResult<()> {
    *PRESENCE.lock().unwrap_or_else(PoisonError::into_inner) = Some(listener);
    listen()
}
pub fn displays(listener: OnChange) -> AppResult<()> {
    *DISPLAYS.lock().unwrap_or_else(PoisonError::into_inner) = Some(listener);
    listen()
}

// ---- sound

enum Sound {
    Level,
    Device,
}
#[implement(IAudioEndpointVolumeCallback)]
struct Level(mpsc::Sender<Sound>);
impl IAudioEndpointVolumeCallback_Impl for Level_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        let _ = self.0.send(Sound::Level);
        Ok(())
    }
}
#[implement(IMMNotificationClient)]
struct Devices(mpsc::Sender<Sound>);
impl IMMNotificationClient_Impl for Devices_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> windows::core::Result<()> {
        if flow == eRender && role == eMultimedia {
            let _ = self.0.send(Sound::Device);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}
pub fn audio(listener: OnChange) -> AppResult<()> {
    let (ready, started) = mpsc::channel();
    std::thread::Builder::new()
        .name("sound".into())
        .spawn(move || {
            let (tx, rx) = mpsc::channel();
            // SAFETY: all objects stay on this thread, which lives as long as the app; the system only calls the two above.
            unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                let volume: IAudioEndpointVolumeCallback = Level(tx.clone()).into();
                let client: IMMNotificationClient = Devices(tx).into();
                let all: windows::core::Result<IMMDeviceEnumerator> =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
                let Ok(all) = all.and_then(|a| a.RegisterEndpointNotificationCallback(&client).map(|()| a)) else {
                    let _ = ready.send(false);
                    return;
                };
                let bind = || -> Option<IAudioEndpointVolume> {
                    let e: IAudioEndpointVolume =
                        all.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?.Activate(CLSCTX_ALL, None).ok()?;
                    e.RegisterControlChangeNotify(&volume).ok().map(|()| e)
                };
                let mut now = bind();
                let _ = ready.send(true);
                while let Ok(first) = rx.recv() {
                    let mut device = matches!(first, Sound::Device);
                    // Many steps of one turn are told as one.
                    while let Ok(more) = rx.recv_timeout(std::time::Duration::from_millis(40)) {
                        device |= matches!(more, Sound::Device);
                    }
                    if device {
                        if let Some(old) = now.take() {
                            let _ = old.UnregisterControlChangeNotify(&volume);
                        }
                        now = bind();
                    }
                    listener();
                }
            }
        })
        .map_err(|_| failed())?;
    if started.recv().unwrap_or(false) {
        Ok(())
    } else {
        Err(failed())
    }
}

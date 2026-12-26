use ol_core::{AppError, AppResult};
use windows::Win32::{
    System::Com::*,
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
pub fn down(k: VIRTUAL_KEY) -> bool {
    // SAFETY: virtual key state query only.
    unsafe { GetAsyncKeyState(k.0.into()) < 0 }
}
pub fn modified() -> bool {
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(down)
}
fn key(k: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { Default::default() };
    if k != VK_CONTROL {
        flags |= KEYEVENTF_EXTENDEDKEY
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: flags, ..Default::default() } },
    }
}
pub fn step(forward: bool) -> AppResult<()> {
    crate::apps::shell(move |deadline| {
        // SAFETY: local COM interface, borrowed window handles and sized input arrays.
        unsafe {
            let fail = || AppError::internal("현재 데스크톱을 확인하지 못했습니다.");
            let manager: IVirtualDesktopManager =
                CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).map_err(|_| fail())?;
            let h = GetForegroundWindow();
            let id = manager.GetWindowDesktopId(h).map_err(|_| fail())?;
            if !manager.IsWindowOnCurrentVirtualDesktop(h).map_err(|_| fail())?.as_bool() {
                return Err(fail());
            }
            let arrow = if forward { VK_RIGHT } else { VK_LEFT };
            if modified() || down(arrow) || GetForegroundWindow() != h || std::time::Instant::now() >= deadline {
                return Err(AppError::internal(
                    "데스크톱을 전환하지 못했습니다. 누르고 있는 키를 떼고 다시 시도하세요.",
                ));
            }
            let keys = [
                key(VK_CONTROL, false),
                key(VK_LWIN, false),
                key(arrow, false),
                key(arrow, true),
                key(VK_LWIN, true),
                key(VK_CONTROL, true),
            ];
            let sent = SendInput(&keys, size_of::<INPUT>() as i32) as usize;
            if sent != 6 {
                if (1..6).contains(&sent) {
                    SendInput(&keys[6 - sent.min(6 - sent)..], size_of::<INPUT>() as i32);
                }
                return Err(AppError::internal("데스크톱을 전환하지 못했습니다."));
            }
            for _ in 0..30 {
                std::thread::sleep(std::time::Duration::from_millis(40));
                if !manager.IsWindowOnCurrentVirtualDesktop(h).map_err(|_| fail())?.as_bool()
                    && manager.GetWindowDesktopId(h).ok() == Some(id)
                {
                    return Ok(());
                }
            }
            Err(AppError::internal("데스크톱이 전환되지 않았습니다. 그쪽에 데스크톱이 있는지 확인하세요."))
        }
    })
}

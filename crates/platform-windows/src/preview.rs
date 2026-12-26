use ol_core::{window::Rect, AppError, AppResult};
use std::{
    sync::{mpsc::*, Mutex},
    time::Duration,
};
use windows::{
    core::w,
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
};
type Request = (Option<Rect>, Sender<bool>);
#[derive(Default)]
pub struct Preview(Mutex<Option<Sender<Request>>>);
impl Preview {
    pub fn show(&self, r: Option<Rect>) -> AppResult<()> {
        let fail = || AppError::internal("미리보기 테두리를 표시하지 못했습니다.");
        let mut slot = self.0.lock().map_err(|_| fail())?;
        if slot.is_none() {
            if r.is_none() {
                return Ok(());
            }
            let (tx, rx) = channel();
            std::thread::Builder::new().spawn(move || run(rx)).map_err(|_| fail())?;
            *slot = Some(tx);
        }
        let (tx, rx) = channel();
        slot.as_ref().ok_or_else(fail)?.send((r, tx)).map_err(|_| fail())?;
        if rx.recv_timeout(Duration::from_secs(1)) != Ok(true) {
            *slot = None;
            return Err(fail());
        }
        if r.is_none() {
            *slot = None
        }
        Ok(())
    }
}
fn run(rx: Receiver<Request>) {
    const SS_WHITERECT: WINDOW_STYLE = WINDOW_STYLE(6);
    let mut edges = Vec::new();
    // SAFETY: this thread creates, pumps and destroys its own nonactivating static windows.
    unsafe {
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            match rx.recv_timeout(Duration::from_millis(12)) {
                Ok((r, reply)) => {
                    for h in edges.drain(..) {
                        let _ = DestroyWindow(h);
                    }
                    let Some(r) = r else {
                        let _ = reply.send(true);
                        break;
                    };
                    let Some([x, y, width, height]) = crate::logic::adjust(r, r, r) else { break };
                    let t = 3.min(width).min(height);
                    for (a, b, c, d) in [
                        (x, y, width, t),
                        (x, y + (height - t), width, t),
                        (x, y, t, height),
                        (x + (width - t), y, t, height),
                    ] {
                        let Ok(h) = CreateWindowExW(
                            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                            w!("STATIC"),
                            None,
                            WS_POPUP | SS_WHITERECT,
                            a,
                            b,
                            c,
                            d,
                            None,
                            None,
                            None,
                            None,
                        ) else {
                            break;
                        };
                        edges.push(h);
                        if SetLayeredWindowAttributes(h, COLORREF(0), 226, LWA_ALPHA).is_err() {
                            edges.pop();
                            let _ = DestroyWindow(h);
                            break;
                        }
                        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                    }
                    if edges.len() != 4 || reply.send(true).is_err() {
                        break;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        for h in edges {
            let _ = DestroyWindow(h);
        }
    }
}

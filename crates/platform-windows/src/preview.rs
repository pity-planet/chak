use ol_core::{window::Rect, AppError, AppResult};
use std::{
    sync::{mpsc::*, Mutex},
    time::Duration,
};
use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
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
    let mut edge = None;
    // SAFETY: this thread creates, pumps and destroys its own nonactivating static windows.
    unsafe {
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            match rx.recv_timeout(Duration::from_millis(12)) {
                Ok((r, reply)) => {
                    drop(edge.take());
                    let Some(r) = r else {
                        let _ = reply.send(true);
                        break;
                    };
                    let Ok(line) = crate::overlay::popup(r, 6, 0, true, "") else { break };
                    let k = f64::from(windows::Win32::UI::HiDpi::GetDpiForWindow(line.0)) / 96.;
                    crate::typography::outline(line.0, r.w as i32, r.h as i32, k, 3);
                    if SetLayeredWindowAttributes(line.0, COLORREF(0), 226, LWA_ALPHA).is_err() {
                        break;
                    }
                    edge = Some(line);
                    if reply.send(true).is_err() {
                        break;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

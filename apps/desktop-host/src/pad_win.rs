//! A screen of this computer on a tablet: switched on for the moment, and off again with the app. The address with its
//! number is shown as a QR code, so nobody types it.

use crate::app::App;
use crate::commands::{read, write, NoArgs};
use ol_core::{parse_args, AppError, AppResult, ErrorCode, Router};
use ol_platform_windows::pad::Pad;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Manager};

static NOW: Mutex<Option<Pad>> = Mutex::new(None);

fn view(app: &AppHandle) -> AppResult<Value> {
    let n = NOW.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(p) = n.as_ref() else { return Ok(json!({ "on": false, "seen": false, "address": "", "svg": "" })) };
    let demo = app.state::<Arc<App>>().demo;
    let own = if demo { vec!["127.0.0.1".to_owned()] } else { ol_remote::host::own_addresses() };
    let own = own.first().ok_or_else(|| {
        AppError::new(ErrorCode::NotFound, "이 PC가 네트워크에 연결되어 있지 않습니다. Wi-Fi에 연결하세요.")
    })?;
    let address = p.address(own);
    Ok(json!({ "on": true, "seen": p.watched(), "address": address, "svg": crate::remote::qr(&address)? }))
}
fn changed(app: &AppHandle) {
    if let Ok(v) = view(app) {
        app.state::<Arc<App>>().bus.publish("pad.changed", None, v);
    }
}
pub fn register(r: &mut Router, handle: &AppHandle) {
    let h = handle.clone();
    r.register(read("pad.get"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        view(&h)
    });
    let h = handle.clone();
    r.register(write("pad.start"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let tell = h.clone();
        // Told from the thread that sends the pictures, which must not wait for this one.
        let new = Pad::new(h.state::<Arc<App>>().demo, move || {
            let app = tell.clone();
            std::thread::spawn(move || changed(&app));
        })?;
        *NOW.lock().unwrap_or_else(PoisonError::into_inner) = Some(new);
        changed(&h);
        view(&h)
    });
    let h = handle.clone();
    r.register(write("pad.stop"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        let old = NOW.lock().unwrap_or_else(PoisonError::into_inner).take();
        drop(old);
        changed(&h);
        view(&h)
    });
    r.register(write("pad.next"), move |_, args| {
        parse_args::<NoArgs>(args)?;
        if let Some(p) = NOW.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            p.next();
        }
        Ok(Value::Null)
    });
}

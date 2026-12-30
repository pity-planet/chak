//! Once over the cable, for phones that do not look for a computer by themselves: the phone asks its person whether it is to
//! trust this computer, and with that the two agree on the keys for the air. Afterwards the cable is not needed any more.
//!
//! On Windows the driver of Apple only opens the line for it while a program of Apple runs, and then that program has the
//! cable; it is asked first. Where it is not there the phone is spoken to directly.

use crate::pair::{Keys, Phone};
use futures_util::StreamExt;
use idevice::pairing_file::PairingFile;
use idevice::provider::IdeviceProvider;
use idevice::remote_pairing::RemotePairingLockdownService;
use idevice::services::lockdown::LockdownClient;
use idevice::usbmuxd::{Connection, UsbmuxdAddr};
use idevice::{IdeviceError, IdeviceService};
use ol_core::{AppError, AppResult, ErrorCode};
use rusbmux::device::Device;
use rusbmux::provider::RusbmuxProvider;
use rusbmux::watcher::{watch_usb, UsbEvent};
use std::time::Duration;

/// Where it stands, for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The phone is at the cable and asks whether it is to trust this computer.
    Trust,
    /// It is locked.
    Unlock,
    /// It does, and the two agree on their keys.
    Keys,
}
fn text(v: Option<plist::Value>) -> String {
    v.and_then(|v| v.as_string().map(str::to_owned)).unwrap_or_default()
}
/// Keep the identifiers inside the pairing worker.
pub fn attached() -> Option<Vec<String>> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), async {
            let mut mux = UsbmuxdAddr::default().connect(1).await.ok()?;
            Some(
                mux.get_devices()
                    .await
                    .ok()?
                    .into_iter()
                    .filter(|d| d.connection_type == Connection::Usb)
                    .map(|d| d.udid)
                    .collect(),
            )
        })
        .await
        .ok()
        .flatten()
    })
}
/// Waits so long for a phone at the cable, and pairs with it for the air.
pub fn once(keys: &mut Keys, name: &str, time: Duration, step: impl Fn(Step)) -> AppResult<Phone> {
    wait_for(keys, name, time, step, false)
}
/// Explicit tablet path. Never replace the phone's pairing record.
pub fn tablet(keys: &mut Keys, name: &str, time: Duration, step: impl Fn(Step)) -> AppResult<Phone> {
    wait_for(keys, name, time, step, true)
}
fn eligible(model: &str, version: &str, tablet: bool) -> bool {
    if tablet {
        model.starts_with("iPad") && version.split('.').next() == Some("27")
    } else {
        model.starts_with("iPhone")
    }
}
fn wait_for(keys: &mut Keys, name: &str, time: Duration, step: impl Fn(Step), tablet: bool) -> AppResult<Phone> {
    matching_kind(keys, name, &std::sync::atomic::AtomicBool::new(false), time, step, tablet, |_| true)
}
/// Pair only devices accepted by the caller. Keep the USB identity local.
pub fn matching(
    keys: &mut Keys,
    name: &str,
    finished: &std::sync::atomic::AtomicBool,
    time: Duration,
    step: impl Fn(Step),
    accept: impl Fn(&str) -> bool,
) -> AppResult<Phone> {
    matching_kind(keys, name, finished, time, step, false, accept)
}
fn matching_kind(
    keys: &mut Keys,
    name: &str,
    finished: &std::sync::atomic::AtomicBool,
    time: Duration,
    step: impl Fn(Step),
    tablet: bool,
    accept: impl Fn(&str) -> bool,
) -> AppResult<Phone> {
    let no = |_: String| {
        AppError::new(ErrorCode::Internal, "케이블로 아이폰을 페어링하지 못했습니다. 케이블을 뺐다가 다시 꽂으세요.")
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| no(e.to_string()))?;
    rt.block_on(async {
        let all = async {
            // The program of Apple comes and goes; the direct way is only tried when it is not there.
            loop {
                match asked(keys, name, tablet, &step, &accept).await {
                    Ok(Some(p)) => return Some(p),
                    Ok(None) => {}
                    Err(IdeviceError::DeviceLocked | IdeviceError::PasswordProtected) => step(Step::Unlock),
                    Err(IdeviceError::Socket(_)) => break,
                    Err(_) => {}
                }
                tokio::time::sleep(Duration::from_millis(1500)).await;
            }
            let mut plugged = watch_usb(&rusbmux::usb_backend::DEFAULT_BACKEND);
            while let Some(e) = plugged.next().await {
                let device = match e {
                    Ok(UsbEvent::Connected { device: Device::Usb(d), .. }) => d,
                    _ => continue,
                };
                eprintln!("near: something is at the cable");
                if !accept(device.udid().unwrap_or_default()) {
                    continue;
                }
                match one(&device, keys, name, &step, tablet).await {
                    Ok(Some(p)) => return Some(p),
                    Ok(None) => eprintln!("near: no phone"),
                    Err(IdeviceError::DeviceLocked | IdeviceError::PasswordProtected) => step(Step::Unlock),
                    Err(_) => {}
                }
            }
            None
        };
        let result = tokio::select! {
            r = tokio::time::timeout(time, all) => r,
            _ = crate::pair::cancelled(finished) => return Err(no(String::new())),
        };
        match result {
            Ok(Some(p)) => Ok(p),
            Ok(None) => Err(no("nothing more comes".into())),
            Err(_) => Err(AppError::new(ErrorCode::NotFound, "페어링 시간이 지났습니다. 케이블을 다시 연결하세요.")),
        }
    })
}
/// By the program of Apple, while it runs.
async fn asked(
    keys: &mut Keys,
    name: &str,
    tablet: bool,
    step: &impl Fn(Step),
    accept: &impl Fn(&str) -> bool,
) -> Result<Option<Phone>, IdeviceError> {
    let at = UsbmuxdAddr::default();
    let mut mux = at.connect(1).await?;
    for d in mux.get_devices().await? {
        if d.connection_type != Connection::Usb || !accept(&d.udid) {
            continue;
        }
        let way = d.to_provider(at.clone(), "chak");
        let mut lock = LockdownClient::connect(&way).await?;
        let model = text(Some(lock.get_value(Some("ProductType"), None).await?));
        let version = text(lock.get_value(Some("ProductVersion"), None).await.ok());
        if !eligible(&model, &version, tablet) {
            continue;
        }
        eprintln!("near: {model} at the cable, with {version}");
        if way.get_pairing_file().await.is_err() {
            let file = trusted(&way, name, step).await?;
            let bytes = file.serialize()?;
            mux.save_pair_record(&d.udid, bytes).await?;
        }
        step(Step::Keys);
        return agree(&way, keys, name, model).await.map(Some);
    }
    Ok(None)
}
/// Until its person has answered whether it is to trust this computer.
async fn trusted(way: &dyn IdeviceProvider, name: &str, step: &impl Fn(Step)) -> Result<PairingFile, IdeviceError> {
    let id = crate::link::number().to_string().to_uppercase();
    let mut told = None;
    loop {
        let mut lock = LockdownClient::connect(way).await?;
        let now = match lock.pair_once(id.clone(), id.clone(), Some(name)).await {
            Ok(f) => return Ok(f),
            Err(IdeviceError::PairingDialogResponsePending) => Step::Trust,
            Err(IdeviceError::PasswordProtected | IdeviceError::DeviceLocked) => Step::Unlock,
            Err(e) => return Err(e),
        };
        if told != Some(now) {
            told = Some(now);
            eprintln!("near: {now:?}");
            step(now);
        }
        tokio::time::sleep(Duration::from_millis(900)).await;
    }
}
/// The keys for the air.
async fn agree(way: &dyn IdeviceProvider, keys: &mut Keys, name: &str, model: String) -> Result<Phone, IdeviceError> {
    let line = RemotePairingLockdownService::connect(way).await?;
    let mut pair = line.into_client(name)?;
    // The phone trusts this computer already: it asks for no digits here.
    pair.connect(keys.file_mut(), || std::future::ready("000000".to_owned())).await?;
    let who = pair.paired_peer_device().map(|p| p.name.clone()).unwrap_or_default();
    Ok(Phone { name: who, model })
}
async fn one(
    device: &rusbmux::device::usb::UsbDevice,
    keys: &mut Keys,
    name: &str,
    step: &impl Fn(Step),
    tablet: bool,
) -> Result<Option<Phone>, IdeviceError> {
    let mut way = RusbmuxProvider::new(device, "chak", None);
    let mut lock = LockdownClient::connect(&way).await?;
    let model = text(Some(lock.get_value(Some("ProductType"), None).await?));
    let version = text(lock.get_value(Some("ProductVersion"), None).await.ok());
    eprintln!("near: {model} with {version}");
    if !eligible(&model, &version, tablet) {
        return Ok(None);
    }
    let file = trusted(&way, name, step).await?;
    step(Step::Keys);
    way.set_pairing_file(file);
    agree(&way, keys, name, model).await.map(Some)
}
/// Once, now, for whoever looks how it goes.
pub fn try_now(keys: &mut Keys, name: &str) -> bool {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return false };
    match rt.block_on(asked(keys, name, false, &|s| eprintln!("near: {s:?}"), &|_| true)) {
        Ok(p) => {
            eprintln!("near: paired {:?}", p.as_ref().map(|p| &p.model));
            p.is_some()
        }
        Err(_) => false,
    }
}

#[test]
fn tablet_cable_never_selects_a_phone() {
    assert!(eligible("iPad14,2", "27.1", true));
    assert!(!eligible("iPad14,2", "26.1", true));
    assert!(!eligible("iPhone14,2", "27.1", true));
    assert!(!eligible("iPad14,2", "27.1", false));
    assert!(eligible("iPhone14,2", "26", false));
}

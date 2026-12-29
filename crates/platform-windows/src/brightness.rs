use crate::steps::{Act, Steps};
use crate::{displays, logic::*, panel};
use ol_core::{platform::Brightness, AppResult};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::{
    core::{w, BSTR, PCWSTR},
    Win32::{
        Devices::Display::*,
        Graphics::Gdi::*,
        System::{Com::*, Variant::VARIANT, Wmi::*},
    },
};
pub fn read(change: Option<(String, f64)>) -> AppResult<Vec<Brightness>> {
    let screens = displays::list()?;
    let mut result = Vec::new();
    for screen in screens {
        if change.as_ref().is_some_and(|(id, _)| *id != screen.id) {
            continue;
        }
        let value = change.as_ref().map(|(_, v)| *v);
        let display_id = screen.id.clone();
        let name = screen.name.clone();
        if let Some(level) = quick(&screen.id, value) {
            result.push(Brightness { display_id, name, level: Some(level), reason: None });
            continue;
        }
        let _ours = value.is_some().then(Ours::begin);
        // A timeout on one driver must not discard the other displays.
        let response = crate::apps::shell(move |deadline| {
            let service = connect();
            let panel = service.as_ref().and_then(|s| query(s, "WmiMonitorBrightness", &screen.id).map(|row| (s, row)));
            if std::time::Instant::now() >= deadline {
                return Ok(None);
            }
            Ok(if let Some((s, row)) = panel {
                internal(s, row, &screen.id, value, deadline)
            } else {
                external(&screen, value, deadline)
            })
        });
        let (level, reason) = match response {
            Ok(Some(v)) => (Some(v), None),
            Ok(None) => (None, Some("이 화면의 밝기는 조절할 수 없습니다.".into())),
            Err(error) if value.is_some() => return Err(error),
            Err(_) => (None, Some("화면이 응답하지 않아 밝기를 조절할 수 없습니다.".into())),
        };
        result.push(Brightness { display_id, name, level, reason });
    }
    Ok(result)
}
/// The built-in screen, once it is known which of them that is.
static INNER: Mutex<Option<String>> = Mutex::new(None);
/// The last level that was set here on the short way.
static MINE: AtomicU32 = AtomicU32::new(u32::MAX);
/// On the short way, where there is one.
fn quick(id: &str, value: Option<f64>) -> Option<f64> {
    if INNER.lock().unwrap_or_else(PoisonError::into_inner).as_deref() != Some(id) {
        return None;
    }
    let now = panel::level()?;
    let Some(v) = value else { return Some(f64::from(now) / 100.0) };
    let to = hardware_level(v, 0, 100)?;
    if to != now {
        MINE.store(to, Ordering::SeqCst);
        if panel::set(to).is_none() {
            MINE.store(u32::MAX, Ordering::SeqCst);
            return None;
        }
    }
    Some(f64::from(to) / 100.0)
}
fn external(d: &ol_core::window::Display, value: Option<f64>, deadline: std::time::Instant) -> Option<f64> {
    // SAFETY: confirm display identity and require exactly one physical handle. Always release it.
    unsafe {
        let m = MonitorFromPoint(
            windows::Win32::Foundation::POINT { x: d.frame.x as _, y: d.frame.y as _ },
            MONITOR_DEFAULTTONULL,
        );
        let mut n = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).ok()?;
        if n != 1 || displays::info(m)?.id != d.id {
            return None;
        }
        let mut handles = [PHYSICAL_MONITOR::default()];
        GetPhysicalMonitorsFromHMONITOR(m, &mut handles).ok()?;
        let h = handles[0].hPhysicalMonitor;
        let result = (|| {
            let (mut low, mut current, mut high) = (0, 0, 0);
            if GetMonitorBrightness(h, &mut low, &mut current, &mut high) == 0 {
                return None;
            }
            if let Some(v) = value {
                let target = hardware_level(v, low, high)?;
                for step in ramp(current, target, high - low) {
                    if std::time::Instant::now() >= deadline || SetMonitorBrightness(h, step) == 0 {
                        return None;
                    }
                    if step != target {
                        std::thread::sleep(std::time::Duration::from_millis(22));
                    }
                }
                if GetMonitorBrightness(h, &mut low, &mut current, &mut high) == 0 {
                    return None;
                }
            }
            (low < high && (low..=high).contains(&current)).then(|| f64::from(current - low) / f64::from(high - low))
        })();
        DestroyPhysicalMonitors(&handles).ok()?;
        result
    }
}
fn connect() -> Option<IWbemServices> {
    // SAFETY: local namespace with current user credentials in the worker apartment.
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let empty = BSTR::new();
        let service =
            locator.ConnectServer(&BSTR::from(r"ROOT\WMI"), &empty, &empty, &empty, 128, &empty, None).ok()?;
        CoSetProxyBlanket(&service, 10, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)
            .ok()?;
        Some(service)
    }
}
fn property(row: &IWbemClassObject, key: PCWSTR) -> Option<VARIANT> {
    let mut result = VARIANT::default();
    // SAFETY: keys are static terminated strings and result owns the returned variant.
    unsafe { row.Get(key, 0, &mut result, None, None) }.ok()?;
    Some(result)
}
fn query(s: &IWbemServices, class: &str, id: &str) -> Option<IWbemClassObject> {
    // SAFETY: fixed class names and one initialized output slot per bounded Next.
    unsafe {
        let rows = s
            .ExecQuery(
                &"WQL".into(),
                &BSTR::from(format!("SELECT * FROM {class} WHERE Active=TRUE").as_str()),
                WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_FORWARD_ONLY,
                None,
            )
            .ok()?;
        let mut found = None;
        loop {
            let mut row = [None];
            let mut n = 0;
            let status = rows.Next(400, &mut row, &mut n);
            if status == windows::Win32::Foundation::S_FALSE {
                return found;
            }
            if status.0 != 0 || n != 1 {
                return None;
            }
            let row = row[0].take()?;
            let name = BSTR::try_from(&property(&row, w!("InstanceName"))?).ok()?;
            if panel_id(&String::from_utf16(&name).ok()?)?.as_str() == id && found.replace(row).is_some() {
                return None;
            }
        }
    }
}
fn internal(
    s: &IWbemServices,
    mut row: IWbemClassObject,
    id: &str,
    value: Option<f64>,
    deadline: std::time::Instant,
) -> Option<f64> {
    if let Some(v) = value {
        let target = hardware_level(v, 0, 100)?;
        let current = u32::try_from(&property(&row, w!("CurrentBrightness"))?).ok()?;
        if current > 100 {
            return None;
        }
        let methods = query(s, "WmiMonitorBrightnessMethods", id)?;
        let path = BSTR::try_from(&property(&methods, w!("__PATH"))?).ok()?;
        // SAFETY: obtain the method signature before supplying typed WMI parameters.
        unsafe {
            let mut class = None;
            s.GetObject(&"WmiMonitorBrightnessMethods".into(), Default::default(), None, Some(&mut class), None)
                .ok()?;
            let mut signature = None;
            class?.GetMethod(w!("WmiSetBrightness"), 0, &mut signature, std::ptr::null_mut()).ok()?;
            let input = signature?.SpawnInstance(0).ok()?;
            input.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0).ok()?;
            for step in ramp(current, target, 100) {
                input.Put(w!("Brightness"), 0, &VARIANT::from(step as u8), 0).ok()?;
                if std::time::Instant::now() >= deadline {
                    return None;
                }
                let mut out = None;
                s.ExecMethod(&path, &"WmiSetBrightness".into(), Default::default(), None, &input, Some(&mut out), None)
                    .ok()?;
                // Many drivers answer nothing at all when it went well; what counts is read back below.
                let said = out.and_then(|o| property(&o, w!("ReturnValue"))).and_then(|v| u32::try_from(&v).ok());
                if said.is_some_and(|v| v != 0) {
                    return None;
                }
                if step != target {
                    std::thread::sleep(std::time::Duration::from_millis(22));
                }
            }
        }
        row = query(s, "WmiMonitorBrightness", id)?;
    }
    let percent = u32::try_from(&property(&row, w!("CurrentBrightness"))?).ok()?;
    (percent <= 100).then_some(f64::from(percent) / 100.)
}

/// While this app changes a level, and a moment longer: what is told then is known already.
struct Ours;
static OURS: Mutex<Option<Instant>> = Mutex::new(None);
const AFTER: Duration = Duration::from_millis(1200);
impl Ours {
    fn begin() -> Self {
        *OURS.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now() + Duration::from_secs(8));
        Self
    }
}
impl Drop for Ours {
    fn drop(&mut self) {
        *OURS.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now() + AFTER);
    }
}
fn is_ours() -> bool {
    OURS.lock().unwrap_or_else(PoisonError::into_inner).is_some_and(|until| Instant::now() < until)
}
/// Tells when somebody else has changed the brightness of the built-in screen: the keys for it are not given to apps, but
/// what they did is. `tell` hears the level, and whether a key did it, and whether that could do no more. Answers how to
/// end it.
pub fn watch(tell: impl Fn(&str, f64, Option<bool>) + Send + 'static) -> Arc<AtomicBool> {
    let on = Arc::new(AtomicBool::new(true));
    let still = on.clone();
    std::thread::spawn(move || {
        crate::level::urgent();
        // SAFETY: a thread of its own, whose interfaces all end before it does.
        unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                return;
            }
            let _ = listen(&still, &tell);
            CoUninitialize();
        }
    });
    on
}
enum Heard {
    Level(Option<u32>, u32, Instant),
    Sign(Instant),
}
static EAR: Mutex<Option<std::sync::mpsc::Sender<Heard>>> = Mutex::new(None);
/// The sign of Windows has come up, for whatever reason.
pub(crate) fn sign() {
    if let Some(ear) = EAR.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        let _ = ear.send(Heard::Sign(Instant::now()));
    }
}
fn listen(on: &AtomicBool, tell: &impl Fn(&str, f64, Option<bool>)) -> Option<()> {
    let (to, news) = std::sync::mpsc::channel();
    *EAR.lock().unwrap_or_else(PoisonError::into_inner) = Some(to.clone());
    panel::listen(Some(Box::new(move |before, now| {
        let _ = to.send(Heard::Level(before, now, Instant::now()));
    })));
    let (mut inner, mut steps) = (None::<String>, Steps::default());
    // For finding out what the keys of another computer do: levels and times, nothing else.
    let log = std::env::var_os("OL_LIGHT_LOG").map(|_| Instant::now());
    while on.load(Ordering::SeqCst) {
        if inner.is_none() {
            // The service for it may not be there yet right after the start.
            let service = connect();
            let all = displays::list().unwrap_or_default();
            let has = |id: &str| service.as_ref().is_some_and(|s| query(s, "WmiMonitorBrightness", id).is_some());
            inner = all.into_iter().find(|d| has(&d.id)).map(|d| d.id);
            INNER.lock().unwrap_or_else(PoisonError::into_inner).clone_from(&inner);
        }
        let most = Duration::from_secs(if inner.is_some() { 2 } else { 10 });
        let next = news.recv_timeout(steps.wait(Instant::now()).unwrap_or(most));
        if let Some(began) = log {
            match &next {
                Ok(Heard::Sign(at)) => eprintln!("light {} sign", at.duration_since(began).as_millis()),
                Ok(Heard::Level(b, n, at)) => eprintln!("light {} {b:?} -> {n}", at.duration_since(began).as_millis()),
                Err(_) => {}
            }
        }
        let acts = match next {
            Ok(Heard::Sign(at)) => steps.sign(at),
            Ok(Heard::Level(_, now, _))
                if MINE.compare_exchange(now, u32::MAX, Ordering::SeqCst, Ordering::SeqCst).is_ok() || is_ours() =>
            {
                steps.forget();
                continue;
            }
            Ok(Heard::Level(Some(before), now, at)) => steps.level(before, now, at),
            Ok(Heard::Level(None, ..)) => continue,
            Err(_) => steps.late(Instant::now()),
        };
        let Some(id) = inner.as_deref() else { continue };
        for a in acts {
            if let Some(began) = log {
                eprintln!("light {} {a:?}", began.elapsed().as_millis());
            }
            match a {
                Act::Set(l) => panel::put(l),
                Act::Show { level, end } => tell(id, f64::from(level) / 100.0, Some(end)),
                Act::Other(l) => tell(id, f64::from(l) / 100.0, None),
            }
        }
    }
    panel::listen(None);
    Some(())
}

/// Sets the level of one display. Answers what it is then.
pub fn set_direct(id: &str, level: f64) -> AppResult<f64> {
    Ok(read(Some((id.to_owned(), level)))?.into_iter().find_map(|b| b.level).unwrap_or(level))
}
/// Every display that has a level here can be told one.
pub fn is_direct(_: &str) -> bool {
    true
}
pub fn actual(id: &str) -> Option<f64> {
    read(None).ok()?.into_iter().find(|b| b.display_id == id)?.level
}
pub fn system_key(_up: bool, _fine: bool) -> AppResult<()> {
    Err(ol_core::AppError::unsupported("이 화면의 밝기는 조절할 수 없습니다."))
}
/// A change that fails is told to who asked for it, at once.
pub fn on_failure(_: impl Fn(String) + Send + Sync + 'static) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "only says how long things take here"]
    fn how_long_things_take() {
        use ol_core::PlatformAdapter;
        let os = crate::WinAdapter::default();
        let on = watch(|_, _, _| {});
        std::thread::sleep(Duration::from_millis(1500));
        for _ in 0..3 {
            let time = |name: &str, f: &dyn Fn()| {
                let t = Instant::now();
                f();
                print!("{name} {:.1?}  ", t.elapsed());
            };
            time("displays", &|| drop(os.list_displays()));
            time("audio", &|| drop(os.audio()));
            let level = os.audio().ok().and_then(|a| a.level);
            time("set volume", &|| drop(level.map(|l| os.set_volume(l))));
            time("brightness", &|| drop(os.brightness()));
            println!();
        }
        println!("inner known {}", INNER.lock().unwrap().is_some());
        on.store(false, Ordering::SeqCst);
    }
    #[test]
    fn what_this_app_does_the_long_way_is_known() {
        let ours = Ours::begin();
        assert!(is_ours());
        drop(ours);
        // It is told a moment after it was done.
        assert!(is_ours());
    }
}

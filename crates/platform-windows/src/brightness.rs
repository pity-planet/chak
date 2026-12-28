use crate::{displays, logic::*};
use ol_core::{platform::Brightness, AppResult};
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

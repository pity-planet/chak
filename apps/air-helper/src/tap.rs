//! tap.txt selects the interface for the radio. Only tap.owned authorizes changes.
use crate::card::{at, home, tool, Card, Done};
use std::{fs, thread, time::Duration};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::DEVPKEY_Device_Driver;
use windows::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusDown, MediaConnectStateDisconnected};
use windows::Win32::System::{Com::CLSIDFromString, Registry::*, Services::*};

struct Tap {
    guid: String,
    device: String,
    row: Option<MIB_IF_ROW2>,
}
impl Tap {
    fn alias(&self) -> String {
        self.row
            .as_ref()
            .map(|r| String::from_utf16_lossy(&r.Alias).trim_end_matches('\0').to_owned())
            .unwrap_or_default()
    }
    fn protected(&self) -> bool {
        self.alias().eq_ignore_ascii_case("nekodrop")
    }
    fn idle(&self) -> bool {
        self.row.as_ref().is_some_and(|r| {
            r.OperStatus == IfOperStatusDown
                && r.MediaConnectState == MediaConnectStateDisconnected
                && r.AdminStatus.0 == 1
        })
    }
}

fn value(path: &HSTRING, name: PCWSTR) -> Done<String> {
    let mut buf = [0u16; 260];
    let mut bytes = size_of_val(&buf) as u32;
    // SAFETY: byte count covers the writable UTF-16 buffer.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            path,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .ok()
        .map_err(at("TAP registry"))?;
    }
    Ok(String::from_utf16_lossy(&buf).trim_end_matches('\0').to_owned())
}

fn enumerate() -> Done<Vec<Tap>> {
    let class = w!("{4d36e972-e325-11ce-bfc1-08002be10318}");
    let flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
    let mut len = 0;
    // SAFETY: CM takes the length of the slice in UTF-16 code units.
    let ids = unsafe {
        if CM_Get_Device_ID_List_SizeW(&mut len, class, flags) != CR_SUCCESS {
            return Err("TAP device count".into());
        }
        let mut buf = vec![0; len as usize];
        if CM_Get_Device_ID_ListW(class, &mut buf, flags) != CR_SUCCESS {
            return Err("TAP device list".into());
        }
        String::from_utf16_lossy(&buf)
    };
    let mut taps = Vec::new();
    for device in ids.split('\0').filter(|s| !s.is_empty()) {
        let driver = Card::property(device, &DEVPKEY_Device_Driver);
        if driver.is_empty() {
            continue;
        }
        let path = HSTRING::from(format!(r"SYSTEM\CurrentControlSet\Control\Class\{driver}"));
        if !value(&path, w!("ComponentId")).is_ok_and(|v| v.eq_ignore_ascii_case("tap0901")) {
            continue;
        }
        let id = value(&path, w!("NetCfgInstanceId"))?;
        // SAFETY: input is a terminated GUID. The initialized row lives through both calls.
        let (guid, row) = unsafe {
            let guid = CLSIDFromString(&HSTRING::from(id)).map_err(at("TAP GUID"))?;
            let mut row = MIB_IF_ROW2::default();
            let ready =
                ConvertInterfaceGuidToLuid(&guid, &mut row.InterfaceLuid).is_ok() && GetIfEntry2(&mut row).is_ok();
            (format!("{{{guid:?}}}"), ready.then_some(row))
        };
        taps.push(Tap { guid, device: device.into(), row });
    }
    Ok(taps)
}

fn service_idle() -> bool {
    // SAFETY: query only, closing each successful open exactly once.
    unsafe {
        let Ok(manager) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) else { return false };
        let service = OpenServiceW(manager, w!("NekoDropService"), SERVICE_QUERY_STATUS);
        let _ = CloseServiceHandle(manager);
        match service {
            Err(e) => e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult(),
            Ok(handle) => {
                let mut status = SERVICE_STATUS::default();
                let ok = QueryServiceStatus(handle, &mut status).is_ok();
                let _ = CloseServiceHandle(handle);
                ok && status.dwCurrentState == SERVICE_STOPPED
            }
        }
    }
}

fn owned(taps: &[Tap]) -> Done<Option<&Tap>> {
    let path = home().join("tap.owned");
    if !path.try_exists().map_err(at("TAP ownership"))? {
        return Ok(None);
    }
    let id = fs::read_to_string(path).map_err(at("TAP ownership"))?;
    Ok(taps.iter().find(|t| {
        t.guid.eq_ignore_ascii_case(id.trim())
            && !t.protected()
            && t.device.to_ascii_uppercase().starts_with("ROOT\\CHAKTAP\\")
    }))
}

fn configure(t: &Tap) -> Done {
    let alias = t.alias();
    if alias.is_empty() || t.protected() {
        return Err("TAP interface unavailable".into());
    }
    let name = format!("name={alias}");
    if alias != "Chak Wi-Fi" {
        tool("netsh.exe", &["interface", "set", "interface", &name, "newname=Chak Wi-Fi"])?;
    }
    // A new one has it so already, which netsh calls a failure.
    let _ = tool("netsh.exe", &["interface", "ipv4", "set", "address", "name=Chak Wi-Fi", "source=dhcp"]);
    fs::write(home().join("tap.txt"), &t.guid).map_err(at("TAP selection"))
}

// A hardware-ID-wide driver update could also rebind another application's TAP.
// Register a distinct root node and install the best staged driver on just that node.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Inf,
    Store,
}

fn select<T>(mut attempt: impl FnMut(Source) -> Done<T>) -> Done<T> {
    attempt(Source::Inf).or_else(|first| attempt(Source::Store).map_err(|last| format!("{last}; {first}")))
}

fn install(set: HDEVINFO, info: &mut SP_DEVINFO_DATA) -> Done {
    // SAFETY: create owns the registered device and set until this call returns.
    // Keep the compatible list alive through DiInstallDevice.
    unsafe {
        let mut params =
            SP_DEVINSTALL_PARAMS_W { cbSize: size_of::<SP_DEVINSTALL_PARAMS_W>() as u32, ..Default::default() };
        SetupDiGetDeviceInstallParamsW(set, Some(info), &mut params).map_err(at("TAP parameters"))?;
        let driver = select(|source| {
            let mut options = params;
            options.Flags &= !DI_ENUMSINGLEINF;
            options.DriverPath.fill(0);
            if source == Source::Inf {
                let inf = HSTRING::from(home().join(r"tap\OemVista.inf").as_path());
                if inf.len() >= options.DriverPath.len() {
                    return Err("TAP INF path".into());
                }
                options.DriverPath[..inf.len()].copy_from_slice(&inf);
                options.Flags |= DI_ENUMSINGLEINF;
            }
            SetupDiSetDeviceInstallParamsW(set, Some(info), &options).map_err(at("TAP parameters"))?;
            let selected = (|| {
                SetupDiBuildDriverInfoList(set, Some(info), SPDIT_COMPATDRIVER).map_err(at("TAP list"))?;
                SetupDiCallClassInstaller(DIF_SELECTBESTCOMPATDRV, set, Some(info)).map_err(at("TAP select"))?;
                let mut driver =
                    SP_DRVINFO_DATA_V2_W { cbSize: size_of::<SP_DRVINFO_DATA_V2_W>() as u32, ..Default::default() };
                SetupDiGetSelectedDriverW(set, Some(info), &mut driver).map_err(at("TAP selected"))?;
                Ok(driver)
            })();
            if selected.is_err() {
                let _ = SetupDiDestroyDriverInfoList(set, Some(info), SPDIT_COMPATDRIVER);
            }
            selected
        })?;
        let result = DiInstallDevice(None, set, info, Some(&driver), DIINSTALLDEVICE_FLAGS(0), None);
        let _ = SetupDiDestroyDriverInfoList(set, Some(info), SPDIT_COMPATDRIVER);
        result.map_err(at("TAP install"))
    }
}

#[test]
fn tap_selection_order() {
    use Source::*;
    for (success, expected) in [(Some(Inf), vec![Inf]), (Some(Store), vec![Inf, Store]), (None, vec![Inf, Store])] {
        let mut seen = Vec::new();
        let result = select(|source| {
            seen.push(source);
            if Some(source) == success {
                Ok(source)
            } else {
                Err("TAP select".into())
            }
        });
        assert_eq!(seen, expected);
        assert_eq!(result.ok(), success);
    }
}

fn discard_pending(id: &str) -> Done {
    let suffix = id.to_ascii_uppercase();
    if suffix.strip_prefix("ROOT\\CHAKTAP\\").is_some_and(|n| n.len() == 4 && n.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        // SAFETY: only open the recorded Chak instance, even if it has no network interface.
        unsafe {
            let set = SetupDiCreateDeviceInfoList(Some(&GUID_DEVCLASS_NET), None).map_err(at("TAP set"))?;
            let mut info = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            let result = match SetupDiOpenDeviceInfoW(set, &HSTRING::from(id), None, 0, Some(&mut info)) {
                Ok(()) => SetupDiCallClassInstaller(DIF_REMOVE, set, Some(&info)).map_err(at("TAP cleanup")),
                Err(e) if matches!(e.code().0 as u32, 0x800F020B | 0xE000020B) => Ok(()),
                Err(e) => Err(at("TAP reopen")(e)),
            };
            let _ = SetupDiDestroyDeviceInfoList(set);
            result?;
        }
    }
    fs::remove_file(home().join("tap.pending")).map_err(at("TAP pending"))
}

fn create() -> Done<String> {
    // SAFETY: the set owns the device info until destroyed. All buffers live through
    // their calls, including the double-NUL-terminated REG_MULTI_SZ hardware ID.
    unsafe {
        let set = SetupDiCreateDeviceInfoList(Some(&GUID_DEVCLASS_NET), None).map_err(at("TAP set"))?;
        let result = (|| -> Done<String> {
            let mut info = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            SetupDiCreateDeviceInfoW(
                set,
                w!("CHAKTAP"),
                &GUID_DEVCLASS_NET,
                None,
                None,
                DICD_GENERATE_ID,
                Some(&mut info),
            )
            .map_err(at("TAP create"))?;
            let hardware: Vec<u8> = "tap0901\0\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
            SetupDiSetDeviceRegistryPropertyW(set, &mut info, SPDRP_HARDWAREID, Some(&hardware))
                .map_err(at("TAP hardware"))?;
            let mut id = [0u16; 260];
            SetupDiGetDeviceInstanceIdW(set, &info, Some(&mut id), None).map_err(at("TAP instance"))?;
            let device = String::from_utf16_lossy(&id).trim_end_matches('\0').to_owned();
            fs::write(home().join("tap.pending"), &device).map_err(at("TAP pending"))?;
            SetupDiCallClassInstaller(DIF_REGISTERDEVICE, set, Some(&info)).map_err(at("TAP register"))?;
            install(set, &mut info)?;
            Ok(device)
        })();
        let _ = SetupDiDestroyDeviceInfoList(set);
        result
    }
}

fn finish(t: &Tap) -> Done {
    if t.protected() || !t.device.to_ascii_uppercase().starts_with("ROOT\\CHAKTAP\\") {
        return Err("TAP identity mismatch".into());
    }
    fs::write(home().join("tap.owned"), &t.guid).map_err(at("TAP ownership"))?;
    let _ = fs::remove_file(home().join("tap.pending"));
    configure(t)
}

pub fn ensure() -> Done {
    let before = enumerate()?;
    if let Ok(id) = fs::read_to_string(home().join("tap.pending")) {
        if let Some(t) = before.iter().find(|t| t.device.eq_ignore_ascii_case(&id)) {
            if t.row.is_some() || t.protected() {
                return finish(t);
            }
        }
        discard_pending(&id)?;
    }
    if let Some(t) = owned(&before)? {
        return configure(t);
    }
    if before.is_empty() {
        let inf = home().join(r"tap\OemVista.inf");
        tool("pnputil.exe", &["/add-driver", &inf.to_string_lossy()])?;
    }
    let failure = match create() {
        Ok(id) => {
            for _ in 0..30 {
                thread::sleep(Duration::from_millis(500));
                let current = enumerate()?;
                if let Some(t) = current.iter().find(|t| t.device.eq_ignore_ascii_case(&id) && t.row.is_some()) {
                    return finish(t);
                }
            }
            "TAP interface unavailable".to_owned()
        }
        Err(e) => e,
    };
    let current = enumerate()?;
    if service_idle() {
        if let Some(t) = current.iter().find(|t| t.idle() && before.iter().any(|old| old.guid == t.guid)) {
            clear_owner()?;
            return fs::write(home().join("tap.txt"), &t.guid).map_err(at("TAP selection"));
        }
    }
    Err(failure)
}

// A borrowed interface may have become busy since setup.
pub fn check_selected() -> Done {
    let id = fs::read_to_string(home().join("tap.txt")).map_err(at("TAP selection"))?;
    let taps = enumerate()?;
    let selected = taps.iter().find(|t| t.guid.eq_ignore_ascii_case(id.trim())).ok_or("TAP missing")?;
    if owned(&taps)?.is_some_and(|t| t.guid == selected.guid) || (selected.idle() && service_idle()) {
        Ok(())
    } else {
        Err("TAP busy".into())
    }
}

fn clear_owner() -> Done {
    match fs::remove_file(home().join("tap.owned")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(at("TAP ownership")(e)),
        _ => Ok(()),
    }
}
pub fn remove() -> Done {
    if let Some(t) = owned(&enumerate()?)? {
        if t.row.is_none() {
            return Err("TAP interface unavailable".into());
        }
        tool("pnputil.exe", &["/remove-device", &t.device])?;
    }
    clear_owner()
}

#[test]
fn enumerate_without_admin() {
    for t in enumerate().unwrap() {
        assert_eq!(t.guid.len(), 38);
        assert!(!t.device.is_empty());
    }
}

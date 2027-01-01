//! Keep the protected profiles across a change of interface, and lend just one key to the radio.
use crate::card::{at, home, Card, Done};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::{w, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Devices::Properties::DEVPKEY_Device_Driver;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::System::Com::CLSIDFromString;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};

pub fn file() -> PathBuf {
    home().join(r"key\station")
}
pub fn clear() -> Done {
    match fs::remove_file(file()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(at("station")(e)),
        _ => Ok(()),
    }
}

fn channel(khz: u32) -> Option<u32> {
    match khz {
        2_484_000 => Some(14),
        2_412_000..=2_472_000 if (khz - 2_407_000).is_multiple_of(5000) => Some((khz - 2_407_000) / 5000),
        5_180_000..=5_825_000 if khz.is_multiple_of(5000) => Some((khz - 5_000_000) / 5000),
        _ => None,
    }
}

fn tag(xml: &str, name: &str) -> Option<String> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) if e.local_name().as_ref() == name => {
                let value = reader.read_text(e.name()).ok()?;
                return Some(quick_xml::escape::unescape(&value).ok()?.into_owned());
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

fn config(ssid: &[u8], mac: [u8; 6], ch: u32, tap: &str, xml: &str, live: DOT11_AUTH_ALGORITHM) -> Option<Vec<u8>> {
    let auth = tag(xml, "authentication")?;
    let key = match auth.as_str() {
        "open" if tag(xml, "encryption")? == "none" => "open=1".to_owned(),
        "WPAPSK" | "WPA2PSK" | "WPA3SAE" => {
            if tag(xml, "protected")? != "false" {
                return None;
            }
            let value = tag(xml, "keyMaterial")?;
            match tag(xml, "keyType")?.as_str() {
                "networkKey" if value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()) => {
                    format!("psk={value}")
                }
                "passPhrase" if (8..=63).contains(&value.len()) => format!("passphrase={value}"),
                _ => return None,
            }
        }
        _ => return None,
    };
    if ssid.is_empty()
        || ssid.len() > 32
        || ssid.iter().any(|b| matches!(b, 0 | 10 | 13))
        || key.contains(['\r', '\n', '\0'])
        || tap.contains(['\r', '\n', '\0'])
    {
        return None;
    }
    let [a, b, c, d, e, f] = mac;
    let sae = if live == DOT11_AUTH_ALGO_WPA3_SAE { "require_sae=1\n" } else { "" };
    let rest = format!("\nbssid={a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}\nchannel={ch}\ntap={tap}\nba=1\ntap_writers=1\nhe=0\n{key}\n{sae}");
    Some([b"ssid=", ssid, rest.as_bytes()].concat())
}

struct Wlan(HANDLE, GUID);
impl Drop for Wlan {
    fn drop(&mut self) {
        // SAFETY: this is the handle opened below.
        unsafe {
            WlanCloseHandle(self.0, None);
        }
    }
}
fn check(code: u32) -> Done {
    if code == 0 {
        Ok(())
    } else {
        Err(format!("WLAN {code}"))
    }
}
fn name(buf: &[u16]) -> String {
    String::from_utf16_lossy(buf.split(|c| *c == 0).next().unwrap_or_default())
}
impl Wlan {
    fn open(card: &Card) -> Done<(Self, Vec<(String, u32)>)> {
        let driver = card.says(&DEVPKEY_Device_Driver);
        let path = HSTRING::from(format!(r"SYSTEM\CurrentControlSet\Control\Class\{driver}"));
        let mut id = [0u16; 40];
        let mut bytes = size_of_val(&id) as u32;
        let mut h = HANDLE::default();
        let mut list = std::ptr::null_mut();
        // SAFETY: the GUID buffer is sized in bytes. Windows supplies the list length and owns it until freed.
        unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                &path,
                w!("NetCfgInstanceId"),
                RRF_RT_REG_SZ,
                None,
                Some(id.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
            .ok()
            .map_err(at("interface"))?;
            let guid = CLSIDFromString(PCWSTR(id.as_ptr())).map_err(at("interface"))?;
            check(WlanOpenHandle(2, None, &mut 0, &mut h))?;
            let wlan = Self(h, guid);
            check(WlanGetProfileList(h, &guid, None, &mut list))?;
            let rows = std::slice::from_raw_parts((*list).ProfileInfo.as_ptr(), (*list).dwNumberOfItems as usize);
            let names = rows.iter().map(|r| (name(&r.strProfileName), r.dwFlags)).collect();
            WlanFreeMemory(list.cast());
            Ok((wlan, names))
        }
    }
    fn profile(&self, n: &str, mut flags: u32) -> Done<String> {
        let mut xml = PWSTR::null();
        // SAFETY: Windows supplies a terminated string, copied before release.
        unsafe {
            check(WlanGetProfile(self.0, &self.1, &HSTRING::from(n), None, &mut xml, Some(&mut flags), None))?;
            let text = xml.to_string().map_err(at("profile"));
            WlanFreeMemory(xml.0.cast());
            text
        }
    }
    fn current(&self) -> Option<WLAN_CONNECTION_ATTRIBUTES> {
        let mut p = std::ptr::null_mut();
        // SAFETY: this opcode returns a complete connection record on success.
        unsafe {
            check(WlanQueryInterface(self.0, &self.1, wlan_intf_opcode_current_connection, None, &mut 0, &mut p, None))
                .ok()?;
            let result = *p.cast::<WLAN_CONNECTION_ATTRIBUTES>();
            WlanFreeMemory(p);
            Some(result)
        }
    }
    fn station(&self, c: &WLAN_CONNECTION_ATTRIBUTES, profile: &str) -> Option<Vec<u8>> {
        let a = &c.wlanAssociationAttributes;
        let wanted = a.dot11Ssid.ucSSID.get(..a.dot11Ssid.uSSIDLength as usize)?;
        let mut list = std::ptr::null_mut();
        // SAFETY: the entries are copied before freeing the variable-length list.
        let rows = unsafe {
            check(WlanGetNetworkBssList(self.0, &self.1, None, dot11_BSS_type_any, false, None, &mut list)).ok()?;
            let rows =
                std::slice::from_raw_parts((*list).wlanBssEntries.as_ptr(), (*list).dwNumberOfItems as usize).to_vec();
            WlanFreeMemory(list.cast());
            rows
        };
        let same = rows.iter().filter(|r| r.dot11Ssid.ucSSID.get(..r.dot11Ssid.uSSIDLength as usize) == Some(wanted));
        let current = same.clone().find(|r| r.dot11Bssid == a.dot11Bssid)?;
        let chosen = if current.ulChCenterFrequency >= 5_925_000 {
            same.filter(|r| channel(r.ulChCenterFrequency).is_some()).max_by_key(|r| r.lRssi)?
        } else {
            current
        };
        let tap = fs::read_to_string(home().join("tap.txt")).ok()?;
        let xml = self.profile(profile, WLAN_PROFILE_GET_PLAINTEXT_KEY).ok()?;
        config(
            wanted,
            chosen.dot11Bssid,
            channel(chosen.ulChCenterFrequency)?,
            &tap,
            &xml,
            c.wlanSecurityAttributes.dot11AuthAlgorithm,
        )
    }
}

type Saved = (Option<String>, Vec<(String, String)>);
fn saved() -> PathBuf {
    home().join(r"key\saved")
}

// The service can restore only all-user profiles. Never widen a user's profile
// to all users or guess a password from another profile with a similar SSID.
fn connected_profile(names: &[(String, u32)], active: &str) -> Done<String> {
    if names.iter().any(|(_, flags)| flags & (WLAN_PROFILE_USER | WLAN_PROFILE_GROUP_POLICY) != 0) {
        return Err("net-save-scope".into());
    }
    let mut matches = names.iter().filter(|(n, _)| !n.is_empty() && n.eq_ignore_ascii_case(active));
    let Some((n, _)) = matches.next() else { return Err("net-save-profile".into()) };
    if matches.next().is_some() {
        return Err("net-save-profile".into());
    }
    Ok(n.clone())
}

pub fn save(card: &Card) -> Done {
    let (w, names) = Wlan::open(card).map_err(|_| "net-save")?;
    let c = w.current().ok_or("net-save-offline")?;
    let former = connected_profile(&names, &name(&c.strProfileName))?;
    let text = w.station(&c, &former).ok_or("net-save-station")?;
    let mut profiles = Vec::new();
    for (n, _) in names {
        let xml = w.profile(&n, 0).map_err(|_| "net-save")?;
        profiles.push((n, xml));
    }
    if !profiles.is_empty() {
        let bytes = serde_json::to_vec(&(Some(former), profiles)).map_err(|_| "net-save")?;
        // Publish the complete set without replacing a pending recovery.
        let tmp = saved().with_extension("tmp");
        fs::write(&tmp, bytes).map_err(|_| "net-save")?;
        let result = fs::hard_link(&tmp, saved());
        let _ = fs::remove_file(tmp);
        result.map_err(|_| "net-save")?;
    }
    if fs::write(file(), text).is_err() {
        clear()?;
        fs::remove_file(saved()).map_err(at("profiles"))?;
        return Err("net-save".into());
    }
    Ok(())
}

pub fn restore(card: &Card) -> Done {
    let path = saved();
    if !path.try_exists().map_err(at("profiles"))? {
        return Ok(());
    }
    let (former, profiles): Saved =
        serde_json::from_slice(&fs::read(&path).map_err(at("profiles"))?).map_err(|_| "bad profile backup")?;
    let start = Instant::now();
    loop {
        let last = start.elapsed() >= Duration::from_secs(30);
        match put_back(card, former.as_deref(), &profiles, last) {
            Ok(()) => return fs::remove_file(&path).map_err(at("profiles")),
            Err(e) if !retry(&e) || last => return Err(e),
            _ => std::thread::sleep(Duration::from_millis(250)),
        }
    }
}

fn retry(e: &str) -> bool {
    matches!(e, "WLAN 5023" | "WLAN 2" | "WLAN 1168" | "WLAN 21" | "not all profiles are back")
        || e.starts_with("interface:")
}

fn put_back(card: &Card, former: Option<&str>, profiles: &[(String, String)], last: bool) -> Done {
    let (w, entries) = Wlan::open(card)?;
    let existing: Vec<_> = entries.into_iter().map(|(name, _)| name).collect();
    let mut order = Vec::new();
    let mut pending = None;
    let mut remember = |code| {
        if let Err(e) = check(code) {
            if retry(&e) {
                pending = Some(e);
            }
        }
    };
    // SAFETY: the strings live through each call, including every pointer in the order array.
    unsafe {
        for (n, xml) in profiles {
            if !existing.contains(n) {
                let code = WlanSetProfile(w.0, &w.1, 0, &HSTRING::from(xml), PCWSTR::null(), true, None, &mut 0);
                remember(code);
            }
            order.push(n.clone());
        }
        for n in existing {
            if !order.contains(&n) {
                order.push(n);
            }
        }
        let wide: Vec<_> = order.iter().map(HSTRING::from).collect();
        let names: Vec<_> = wide.iter().map(|s| PCWSTR(s.as_ptr())).collect();
        // That all are there matters. Windows may well move the one it connects to.
        remember(WlanSetProfileList(w.0, &w.1, &names, None));
        if let Some(n) = former.filter(|n| !w.current().is_some_and(|c| name(&c.strProfileName) == *n)) {
            let profile = HSTRING::from(n);
            let params = WLAN_CONNECTION_PARAMETERS {
                wlanConnectionMode: wlan_connection_mode_profile,
                strProfile: PCWSTR(profile.as_ptr()),
                dot11BssType: dot11_BSS_type_infrastructure,
                ..Default::default()
            };
            remember(WlanConnect(w.0, &w.1, &params, None));
        }
    }
    // On the final pass the profile list decides, even if Windows is still busy reordering it.
    if !last {
        if let Some(e) = pending {
            return Err(e);
        }
    }
    let now = Wlan::open(card)?.1;
    if profiles.iter().any(|(n, _)| !now.iter().any(|(name, _)| name == n)) {
        return Err("not all profiles are back".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connected_profile_must_be_restorable() {
        let all = [("Home 2".to_string(), 0)];
        assert_eq!(connected_profile(&all, "home 2").unwrap(), "Home 2");
        assert!(connected_profile(&all, "Home").is_err());
        assert!(connected_profile(&all, "").is_err());
        assert!(connected_profile(&[], "Home").is_err());
        let user = [("Home".to_string(), WLAN_PROFILE_USER)];
        assert_eq!(connected_profile(&user, "Home").unwrap_err(), "net-save-scope");
    }
    #[test]
    fn interface_not_ready() {
        for code in [5023, 2, 1168, 21] {
            assert!(retry(&check(code).unwrap_err()));
        }
        assert!(!retry(&check(5).unwrap_err()));
    }
    #[test]
    fn channels() {
        for (khz, ch) in [(2412000, 1), (2472000, 13), (2484000, 14), (5220000, 44), (5745000, 149), (5825000, 165)] {
            assert_eq!(channel(khz), Some(ch));
        }
        for khz in [0, 2412, 2412001, 5000000, 5955000, 7115000] {
            assert_eq!(channel(khz), None)
        }
    }
    #[test]
    fn tags() {
        assert_eq!(tag("<a><x:b> &amp;&#61; </x:b></a>", "b").as_deref(), Some(" &= "));
        assert!(tag("<aa>1</aa>", "a").is_none());
        assert!(tag("<a>", "a").is_none());
    }
    #[test]
    fn station_text() {
        let make = |xml: &str| config(&[255], [0, 1, 2, 3, 4, 255], 44, "{id}", xml, DOT11_AUTH_ALGO_RSNA_PSK);
        let open = "<authentication>open</authentication><encryption>none</encryption>";
        assert!(
            make(open).unwrap()
                == b"ssid=\xff\nbssid=00:01:02:03:04:ff\nchannel=44\ntap={id}\nba=1\ntap_writers=1\nhe=0\nopen=1\n"
        );
        let xml="<authentication>WPA3SAE</authentication><protected>false</protected><keyType>passPhrase</keyType><keyMaterial>1234&amp;678</keyMaterial>";
        assert!(make(xml).unwrap().ends_with(b"passphrase=1234&678\n"));
        assert!(config(&[255], [0; 6], 7, "{id}", xml, DOT11_AUTH_ALGO_WPA3_SAE)
            .unwrap()
            .ends_with(b"passphrase=1234&678\nrequire_sae=1\n"));
        let raw = xml.replace("WPA3SAE", "WPA2PSK").replace("passPhrase", "networkKey");
        assert!(make(&raw).is_none());
        assert!(make(&raw.replace("1234&amp;678", &"a".repeat(64)))
            .unwrap()
            .ends_with(format!("psk={}\n", "a".repeat(64)).as_bytes()));
        assert!(make(&xml.replace("WPA3SAE", "WPA2")).is_none());
        assert!(make(&xml.replace("1234", "&#10;1234")).is_none());
        for c in [0, 10, 13] {
            assert!(config(&[c], [0; 6], 1, "{id}", open, DOT11_AUTH_ALGO_80211_OPEN).is_none())
        }
    }
}

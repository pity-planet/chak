//! This computer as a mouse and a keyboard over Bluetooth, for a phone that lies beside it. Only there while it is used:
//! a phone with a keyboard hides its own.

use windows::core::GUID;
use windows::Devices::Bluetooth::BluetoothError;
use windows::Devices::Bluetooth::GenericAttributeProfile::*;

const fn short(id: u128) -> GUID {
    GUID::from_u128((id << 96) | 0x0000_1000_8000_0080_5F9B_34FB)
}
const HID: GUID = short(0x1812);
const INFO: GUID = short(0x2A4A);
const MAP: GUID = short(0x2A4B);
const CONTROL: GUID = short(0x2A4C);
const REPORT: GUID = short(0x2A4D);
const MODE: GUID = short(0x2A4E);
const REFERENCE: GUID = short(0x2908);

const MOUSE: u8 = 1;
const KEYS: u8 = 2;
const MEDIA: u8 = 3;
#[rustfmt::skip]
const MOUSE_MAP: &[u8] = &[
    0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, MOUSE, 0x09, 0x01, 0xA1, 0x00,
    // Three buttons.
    0x05, 0x09, 0x19, 0x01, 0x29, 0x03, 0x15, 0x00, 0x25, 0x01, 0x95, 0x03, 0x75, 0x01, 0x81, 0x02,
    0x95, 0x01, 0x75, 0x05, 0x81, 0x03,
    // How far it went, in sixteen bits each.
    0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x16, 0x01, 0x80, 0x26, 0xFF, 0x7F, 0x75, 0x10, 0x95, 0x02, 0x81, 0x06,
    // The wheel.
    0x09, 0x38, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x01, 0x81, 0x06,
    0xC0, 0xC0,
];
#[rustfmt::skip]
const KEYS_MAP: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x85, KEYS,
    0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02,
    0x95, 0x01, 0x75, 0x08, 0x81, 0x01,
    0x95, 0x06, 0x75, 0x08, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x05, 0x07, 0x19, 0x00, 0x2A, 0xFF, 0x00, 0x81, 0x00,
    0xC0,
];
#[rustfmt::skip]
const MEDIA_MAP: &[u8] = &[
    0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x85, MEDIA,
    0x15, 0x00, 0x26, 0xFF, 0x03, 0x19, 0x00, 0x2A, 0xFF, 0x03, 0x75, 0x10, 0x95, 0x01, 0x81, 0x00,
    0xC0,
];

pub struct Hid {
    /// The one device they are for; others that are paired see them as well, but hear nothing.
    only: String,
    provider: GattServiceProvider,
    mouse: GattLocalCharacteristic,
    keys: Option<(GattLocalCharacteristic, GattLocalCharacteristic)>,
}
impl Drop for Hid {
    fn drop(&mut self) {
        let _ = self.provider.StopAdvertising();
    }
}

fn fixed(
    p: &GattLocalCharacteristicParameters,
    value: Option<&[u8]>,
    how: GattCharacteristicProperties,
) -> windows::core::Result<()> {
    p.SetCharacteristicProperties(how)?;
    p.SetReadProtectionLevel(GattProtectionLevel::EncryptionRequired)?;
    p.SetWriteProtectionLevel(GattProtectionLevel::EncryptionRequired)?;
    if let Some(v) = value {
        p.SetStaticValue(&super::buffer(v)?)?;
    }
    Ok(())
}
impl Hid {
    pub fn new(only: &str, with_keys: bool) -> windows::core::Result<Self> {
        let made = GattServiceProvider::CreateAsync(HID)?.join()?;
        if made.Error()? != BluetoothError::Success {
            return Err(windows::core::Error::from(windows::Win32::Foundation::E_ACCESSDENIED));
        }
        let provider = made.ServiceProvider()?;
        let service = provider.Service()?;
        let add = |id: GUID, value: Option<&[u8]>, how: GattCharacteristicProperties| {
            let p = GattLocalCharacteristicParameters::new()?;
            fixed(&p, value, how)?;
            let r = service.CreateCharacteristicAsync(id, &p)?.join()?;
            if r.Error()? == BluetoothError::Success {
                r.Characteristic()
            } else {
                Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
            }
        };
        let read = GattCharacteristicProperties::Read;
        // Version 1.11, the keys of the United States, may wake the phone and connects again by itself. Without a country
        // a phone from Korea takes the letters for Korean ones even while it writes English.
        add(INFO, Some(&[0x11, 0x01, 0x21, 0x03]), read)?;
        let map = if with_keys { [MOUSE_MAP, KEYS_MAP, MEDIA_MAP].concat() } else { MOUSE_MAP.to_vec() };
        add(MAP, Some(&map), read)?;
        add(CONTROL, None, GattCharacteristicProperties::WriteWithoutResponse)?;
        add(MODE, Some(&[1]), read)?;
        let report = |id: u8| {
            let c = add(REPORT, None, read | GattCharacteristicProperties::Notify)?;
            let p = GattLocalDescriptorParameters::new()?;
            p.SetReadProtectionLevel(GattProtectionLevel::EncryptionRequired)?;
            p.SetStaticValue(&super::buffer(&[id, 1])?)?;
            let r = c.CreateDescriptorAsync(REFERENCE, &p)?.join()?;
            if r.Error()? == BluetoothError::Success {
                Ok(c)
            } else {
                Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
            }
        };
        let mouse = report(MOUSE)?;
        let keys = if with_keys { Some((report(KEYS)?, report(MEDIA)?)) } else { None };
        let how = GattServiceProviderAdvertisingParameters::new()?;
        how.SetIsConnectable(true)?;
        how.SetIsDiscoverable(true)?;
        provider.StartAdvertisingWithParameters(&how)?;
        Ok(Self { only: only.to_owned(), provider, mouse, keys })
    }
    /// How many listen to the mouse and to the keys.
    pub fn heard_by(&self) -> (u32, u32) {
        let n = |c: &GattLocalCharacteristic| u32::from(self.client(c).is_some());
        (n(&self.mouse), self.keys.as_ref().map_or(0, |k| n(&k.0)))
    }
    fn client(&self, c: &GattLocalCharacteristic) -> Option<GattSubscribedClient> {
        let id = |s: &GattSubscribedClient| Some(s.Session().ok()?.DeviceId().ok()?.Id().ok()?.to_string_lossy());
        c.SubscribedClients().ok()?.into_iter().find(|s| id(s).is_some_and(|i| i == self.only))
    }
    fn tell(&self, c: &GattLocalCharacteristic, report: &[u8]) -> bool {
        let Some(to) = self.client(c) else { return false };
        let sent = super::buffer(report).and_then(|b| c.NotifyValueForSubscribedClientAsync(&b, &to)?.join());
        sent.is_ok_and(|r| r.Status().is_ok_and(|s| s == GattCommunicationStatus::Success))
    }
    pub fn mouse(&self, buttons: u8, dx: i32, dy: i32, wheel: i32) -> bool {
        let far = |v: i32| (v.clamp(-32_767, 32_767) as i16).to_le_bytes();
        let ([a, b], [c, d]) = (far(dx), far(dy));
        self.tell(&self.mouse, &[buttons, a, b, c, d, (wheel.clamp(-127, 127) as i8).to_le_bytes()[0]])
    }
    pub fn keys(&self, report: &[u8; 8]) -> bool {
        self.keys.as_ref().is_some_and(|k| self.tell(&k.0, report))
    }
    pub fn media(&self, what: u16) -> bool {
        self.keys.as_ref().is_some_and(|k| self.tell(&k.1, &what.to_le_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Offers both for a moment, and moves the pointer by one point and back.
    #[test]
    #[ignore = "needs an iPhone that is paired with this computer"]
    fn a_paired_phone_takes_the_mouse() {
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        // SAFETY: this thread is the test's own.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let (device, _phone) = super::super::find(None).unwrap().unwrap();
        let h = Hid::new(&device.id, true).map_err(|e| e.message()).unwrap();
        let began = std::time::Instant::now();
        while h.heard_by().0 == 0 && began.elapsed().as_secs() < 15 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let all = h.mouse.SubscribedClients().and_then(|l| l.Size()).unwrap_or(0);
        println!("{}: taken by {:?} after {:?}, by all {all}", device.model, h.heard_by(), began.elapsed());
        std::thread::sleep(std::time::Duration::from_millis(400));
        println!("then by {:?}", h.heard_by());
        for dx in [1, -1, 1, -1] {
            let at = std::time::Instant::now();
            println!("moved {} in {:?}", h.mouse(0, dx, 0, 0), at.elapsed());
        }
        assert!(h.heard_by().0 > 0);
    }
    /// Says to the phone what stands in OL_SAY: `k08:2C` keys with what is held beside them, `m029D` one of the other keys,
    /// `k` and `m` alone let go, `w300` waits, `p5,5,20` moves so often, `b1` and `b0` press and let go.
    #[test]
    #[ignore = "needs an iPhone that is paired with this computer, and does what it is told there"]
    fn says_what_it_is_told() {
        use std::time::Duration;
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        let Ok(all) = std::env::var("OL_SAY") else { return };
        // SAFETY: this thread is the test's own.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let (device, _phone) = super::super::find(None).unwrap().unwrap();
        let h = Hid::new(&device.id, true).map_err(|e| e.message()).unwrap();
        let began = std::time::Instant::now();
        while h.heard_by().1 == 0 && began.elapsed().as_secs() < 12 {
            std::thread::sleep(Duration::from_millis(50));
        }
        println!("taken by {:?} after {:.1?}", h.heard_by(), began.elapsed());
        std::thread::sleep(Duration::from_millis(400));
        let hex = |t: &str| u16::from_str_radix(t, 16).unwrap_or(0);
        let mut buttons = 0;
        for one in all.split_whitespace() {
            let (what, rest) = one.split_at(1);
            let mut wait = 30;
            match what {
                "k" => {
                    let (with, key) = rest.split_once(':').unwrap_or(("0", "0"));
                    // Two at once stand one after the other, as in `k00:2B0B`.
                    let (first, second) = key.split_at(key.len().min(2));
                    h.keys(&[hex(with) as u8, 0, hex(first) as u8, hex(second) as u8, 0, 0, 0, 0]);
                }
                "m" => drop(h.media(hex(rest))),
                "w" => wait = rest.parse().unwrap_or(100),
                "b" => {
                    buttons = hex(rest) as u8;
                    h.mouse(buttons, 0, 0, 0);
                }
                "p" => {
                    let n: Vec<i32> = rest.split(',').filter_map(|n| n.parse().ok()).collect();
                    for _ in 0..n[2] {
                        h.mouse(buttons, n[0], n[1], 0);
                        std::thread::sleep(Duration::from_millis(8));
                    }
                }
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(wait));
        }
        h.keys(&[0; 8]);
        h.media(0);
        h.mouse(0, 0, 0, 0);
    }

    /// How often this computer and the phone speak to each other, before and after more was asked for.
    #[test]
    #[ignore = "needs a paired iPhone nearby"]
    fn how_often_the_two_speak() {
        use windows::Devices::Bluetooth::*;
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        // SAFETY: this thread is the test's own.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let (_device, phone) = super::super::find(None).unwrap().unwrap();
        let tell = |what: &str| {
            let p = phone.GetConnectionParameters().unwrap();
            let ms = f64::from(p.ConnectionInterval().unwrap()) * 1.25;
            println!("{what}: every {ms} ms, may be silent for {:?}", p.ConnectionLatency());
        };
        tell("before");
        for kind in [
            BluetoothLEPreferredConnectionParameters::ThroughputOptimized().unwrap(),
            BluetoothLEPreferredConnectionParameters::Balanced().unwrap(),
        ] {
            let asked = phone.RequestPreferredConnectionParameters(&kind).unwrap();
            println!("asked: {:?}", asked.Status());
            for _ in 0..3 {
                std::thread::sleep(std::time::Duration::from_millis(900));
                tell("after");
            }
        }
    }
}

//! An iPhone at a cable. What it offers is read from the hub it hangs on, which needs no driver for it and changes nothing.

use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Usb::*;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;

const APPLE: u16 = 0x05AC;
/// What one of its interfaces is: class, subclass, protocol, and its ways in and out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    pub number: u8,
    pub what: (u8, u8, u8),
    pub ends: Vec<u8>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    pub value: u8,
    pub faces: Vec<Face>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone {
    pub product: u16,
    pub now: u8,
    pub setups: Vec<Setup>,
}
impl Setup {
    /// The one that carries the screen.
    pub fn has_screen(&self) -> bool {
        self.faces.iter().any(|f| f.what.0 == 0xFF && f.what.1 == 0x2A)
    }
}

/// A list of descriptors, as a device gives it for one of its setups.
fn read(b: &[u8]) -> Option<Setup> {
    let mut s = Setup { value: *b.get(5)?, faces: Vec::new() };
    let mut at = 0;
    while let Some(&[len, kind]) = b.get(at..at + 2).and_then(|x| <&[u8; 2]>::try_from(x).ok()) {
        if len < 2 {
            break;
        }
        let d = b.get(at..at + len as usize)?;
        match (kind, d) {
            (4, [_, _, number, _, _, class, sub, protocol, ..]) => {
                s.faces.push(Face { number: *number, what: (*class, *sub, *protocol), ends: Vec::new() });
            }
            (5, [_, _, address, ..]) => s.faces.last_mut()?.ends.push(*address),
            _ => {}
        }
        at += len as usize;
    }
    Some(s)
}

struct Open(HANDLE);
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
fn hubs() -> Vec<Vec<u16>> {
    let mut all = Vec::new();
    // SAFETY: buffers of the size the system asked for; the list is given back.
    unsafe {
        let how = DIGCF_PRESENT | DIGCF_DEVICEINTERFACE;
        let Ok(list) = SetupDiGetClassDevsW(Some(&GUID_DEVINTERFACE_USB_HUB), None, None, how) else { return all };
        for i in 0..64 {
            let mut one =
                SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(list, None, &GUID_DEVINTERFACE_USB_HUB, i, &mut one).is_err() {
                break;
            }
            let mut need = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(list, &one, None, 0, Some(&mut need), None);
            let mut room = vec![0u32; (need as usize).div_ceil(4) + 2];
            let d = room.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*d).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(list, &one, Some(d), need, None, None).is_ok() {
                let from = (&raw const (*d).DevicePath).cast::<u16>();
                let mut path: Vec<u16> = (0..).map(|i| *from.add(i)).take_while(|c| *c != 0).collect();
                path.push(0);
                all.push(path);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(list);
    }
    all
}
/// Asks the hub for what the device at that place says of itself.
fn describe(hub: HANDLE, port: u32, index: u8, len: usize) -> Option<Vec<u8>> {
    const HEAD: usize = 12;
    let mut b = vec![0u8; HEAD + len];
    b[..4].copy_from_slice(&port.to_le_bytes());
    // The value is the kind, which is a setup, and which of them; then the length. The hub fills in the rest.
    b[4..12].copy_from_slice(&[0x80, 6, index, 2, 0, 0, (len & 0xFF) as u8, (len >> 8) as u8]);
    let (size, mut got) = (b.len() as u32, 0);
    let p = b.as_mut_ptr();
    // SAFETY: one buffer of the size that is told, for both ways.
    unsafe {
        let code = IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION;
        DeviceIoControl(hub, code, Some(p.cast()), size, Some(p.cast()), size, Some(&mut got), None).ok()?;
    }
    b.truncate(got as usize);
    (b.len() > HEAD).then(|| b.split_off(HEAD))
}
/// Every device of Apple that hangs on a cable and has more than one setup, as phones do.
pub fn phones() -> Vec<Phone> {
    let mut all = Vec::new();
    for path in hubs() {
        // SAFETY: a path from the system, ended by a zero.
        let opened = unsafe {
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
            CreateFileW(
                PCWSTR(path.as_ptr()),
                FILE_GENERIC_WRITE.0,
                share,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        let Ok(hub) = opened.map(Open) else { continue };
        for port in 1..=32u32 {
            // The start of what the hub says of a place: its number, 18 bytes of the device, and the setup in use.
            let mut b = [0u8; 35 + 30 * 24];
            b[..4].copy_from_slice(&port.to_le_bytes());
            let (p, size, mut got) = (b.as_mut_ptr(), b.len() as u32, 0);
            // SAFETY: as in `describe`.
            let fine = unsafe {
                let code = IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX;
                DeviceIoControl(hub.0, code, Some(p.cast()), size, Some(p.cast()), size, Some(&mut got), None)
            };
            if fine.is_err() {
                break;
            }
            let d = &b[4..22];
            let (vendor, product) = (u16::from_le_bytes([d[8], d[9]]), u16::from_le_bytes([d[10], d[11]]));
            if vendor != APPLE || d[17] < 2 {
                continue;
            }
            let setups = (0..d[17]).filter_map(|i| {
                let head = describe(hub.0, port, i, 9)?;
                let len = usize::from(u16::from_le_bytes([*head.get(2)?, *head.get(3)?]));
                read(&describe(hub.0, port, i, len)?)
            });
            all.push(Phone { product, now: b[22], setups: setups.collect() });
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_with_the_screen_is_known() {
        #[rustfmt::skip]
        let b = [
            9, 2, 48, 0, 2, 5, 0, 0xC0, 250,
            9, 4, 0, 0, 1, 6, 1, 1, 0, 7, 5, 0x81, 2, 0, 2, 0,
            9, 4, 1, 0, 2, 0xFF, 0x2A, 0xFF, 0, 7, 5, 0x86, 2, 0, 2, 0, 7, 5, 0x05, 2, 0, 2, 0,
        ];
        let s = read(&b).unwrap();
        assert_eq!((s.value, s.faces.len(), s.has_screen()), (5, 2, true));
        assert_eq!(s.faces[1].ends, [0x86, 0x05]);
        assert!(!read(&b[..25]).unwrap().has_screen());
    }
    /// Waits for a phone at a cable and says what it offers.
    #[test]
    #[ignore = "needs an iPhone at a cable"]
    fn what_a_phone_offers() {
        println!("{} hubs", hubs().len());
        for _ in 0..550 {
            let all = phones();
            if !all.is_empty() {
                std::thread::sleep(std::time::Duration::from_secs(3));
                for p in phones() {
                    println!("product {:04x}, setup {} in use", p.product, p.now);
                    for s in &p.setups {
                        println!("  {} screen {}: {:02x?}", s.value, s.has_screen(), s.faces);
                    }
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        println!("none came");
    }
}

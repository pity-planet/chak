//! A wireless network this computer makes itself, so that a phone or a tablet speaks to it without a router in between. It
//! is on 5 GHz where the radio can do that, beside whatever network the computer is in, and passes the internet on.

use ol_core::{AppError, AppResult, ErrorCode};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::*;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

/// Name and password as the person has set them in Windows, and how many are in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Direct {
    pub on: bool,
    pub guests: u32,
    pub name: String,
    pub word: String,
}
impl Direct {
    /// What a camera of a phone reads to join.
    pub fn code(&self) -> String {
        let plain = |s: &str| {
            s.chars().fold(String::new(), |a, c| {
                if "\\;,:\"".contains(c) {
                    a + "\\" + &c.to_string()
                } else {
                    a + &c.to_string()
                }
            })
        };
        format!("WIFI:T:WPA;S:{};P:{};;", plain(&self.name), plain(&self.word))
    }
}
/// Every call has a thread of its own: the system answers late, and wants to be asked in its own way.
fn there<T: Send + 'static>(
    f: impl FnOnce(&NetworkOperatorTetheringManager) -> windows::core::Result<T> + Send + 'static,
) -> AppResult<T> {
    let no = |_: windows::core::Error| {
        AppError::new(ErrorCode::Unsupported, "이 PC에서 직접 연결을 만들 수 없습니다. Wi-Fi가 켜져 있는지 확인하세요.")
    };
    std::thread::spawn(move || {
        // SAFETY: this thread is ours and ends with its work.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let p = NetworkInformation::GetInternetConnectionProfile()?;
        f(&NetworkOperatorTetheringManager::CreateFromConnectionProfile(&p)?)
    })
    .join()
    .map_err(|_| AppError::internal("직접 연결을 확인하지 못했습니다."))?
    .map_err(no)
}
pub fn now() -> AppResult<Direct> {
    there(|m| {
        let c = m.GetCurrentAccessPointConfiguration()?;
        Ok(Direct {
            on: m.TetheringOperationalState()? == TetheringOperationalState::On,
            guests: m.ClientCount()?,
            name: c.Ssid()?.to_string_lossy(),
            word: c.Passphrase()?.to_string_lossy(),
        })
    })
}
/// On or off. It stays on although nobody is in it yet, as Windows itself would not let it.
pub fn set(on: bool) -> AppResult<()> {
    let went = there(move |m| {
        if m.TetheringOperationalState()? == TetheringOperationalState::On && on {
            return Ok(true);
        }
        if !on {
            let _ = NetworkOperatorTetheringManager::EnableNoConnectionsTimeout();
            return Ok(m.StopTetheringAsync()?.join()?.Status()? == TetheringOperationStatus::Success);
        }
        let _ = NetworkOperatorTetheringManager::DisableNoConnectionsTimeout();
        // 5 GHz is the better one. A computer that sees no other network there may not send there; then what it may.
        for band in [TetheringWiFiBand::FiveGigahertz, TetheringWiFiBand::Auto] {
            let c = m.GetCurrentAccessPointConfiguration()?;
            if !c.IsBandSupported(band)? {
                continue;
            }
            if c.Band()? != band {
                c.SetBand(band)?;
                m.ConfigureAccessPointAsync(&c)?.join()?;
            }
            let mut went = m.StartTetheringAsync()?.join()?.Status()? == TetheringOperationStatus::Success;
            // It may still be on its way when it is said to have failed.
            for _ in 0..8 {
                if went || m.TetheringOperationalState()? != TetheringOperationalState::InTransition {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(400));
                went = m.TetheringOperationalState()? == TetheringOperationalState::On;
            }
            if went {
                eprintln!("direct: on, 5 GHz: {}", band == TetheringWiFiBand::FiveGigahertz);
                return Ok(true);
            }
        }
        Ok(false)
    })?;
    if went {
        Ok(())
    } else {
        Err(AppError::new(
            ErrorCode::Conflict,
            "직접 연결을 켜지 못했습니다. Windows 설정의 모바일 핫스팟을 확인하세요.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_with_signs_can_be_read() {
        let d = Direct { on: true, guests: 0, name: "a;b".into(), word: "c:\\d".into() };
        assert_eq!(d.code(), "WIFI:T:WPA;S:a\\;b;P:c\\:\\\\d;;");
    }
}

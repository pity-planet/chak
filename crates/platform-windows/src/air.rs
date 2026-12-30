//! The Wi-Fi card lent to AirDrop: asking the helper for it (apps/air-helper), and the sign over Bluetooth that wakes the
//! AirDrop of the devices nearby.
use ol_core::{AppError, AppResult, ErrorCode};
use std::net::Ipv6Addr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Devices::Bluetooth::Advertisement::{BluetoothLEAdvertisementPublisher, BluetoothLEManufacturerData};
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::NetworkManagement::IpHelper::{
    ConvertInterfaceAliasToLuid, ConvertInterfaceLuidToIndex, FreeMibTable, GetUnicastIpAddressTable,
};
use windows::Win32::NetworkManagement::Ndis::NET_LUID_LH;
use windows::Win32::Networking::WinSock::{IpDadStatePreferred, AF_INET6};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenEventW, SetEvent, WaitForSingleObject, CREATE_NO_WINDOW, EVENT_MODIFY_STATE,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

const HOME: &str = r"C:\Program Files\Chak AirDrop";
/// Whether an administrator has set it up.
pub fn ready() -> bool {
    Path::new(HOME).join("print.txt").is_file() && Path::new(HOME).join("tap.txt").is_file()
}
/// Whether a newer helper came with this app. The older one goes on working until the person changes it.
pub fn is_old() -> bool {
    let of = |p: &Path| p.metadata().ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
    ready() && parts().is_some_and(|new| of(&new) != of(&Path::new(HOME).join("chak-air.exe")))
}
/// Where it can be set up from, when it lies beside this app.
pub fn parts() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join("airdrop").join("chak-air.exe");
    p.is_file().then_some(p)
}
/// Distinguish a quick failure from the previous run's final state.
pub fn changed() -> Option<std::time::SystemTime> {
    Path::new(HOME).join("state.txt").metadata().ok()?.modified().ok()
}
/// What the helper says it does: `taking`, `on`, `returning`, `off`, or `failed: ` and why.
pub fn state() -> String {
    std::fs::read_to_string(Path::new(HOME).join("state.txt")).unwrap_or_default()
}
fn task(name: &str) -> AppResult<()> {
    let mut o = Command::new(r"C:\Windows\System32\schtasks.exe");
    o.args(["/run", "/tn", name]).creation_flags(CREATE_NO_WINDOW.0);
    if o.output().is_ok_and(|o| o.status.success()) {
        Ok(())
    } else {
        Err(AppError::new(ErrorCode::Unsupported, "에어드롭 도우미를 시작하지 못했습니다. 다시 준비해 주세요."))
    }
}
pub fn begin() -> AppResult<()> {
    if is_old() {
        return Err(AppError::invalid("설정에서 에어드롭 도우미를 먼저 업데이트하세요."));
    }
    check_card(&Path::new(HOME).join("chak-air.exe"))?;
    task("Chak AirDrop")
}
/// For when it could not give the card back by itself.
pub fn rescue() -> AppResult<()> {
    task("Chak AirDrop back")
}
fn raise(name: PCWSTR) -> bool {
    // SAFETY: the handle is closed right after its only use.
    unsafe {
        if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, name) {
            let sent = SetEvent(h).is_ok();
            let _ = CloseHandle(h);
            return sent;
        }
    }
    false
}
/// Without this now and then the helper gives the card back by itself.
pub fn keep() -> bool {
    raise(w!(r"Global\ChakAirAlive"))
}
pub fn end() -> bool {
    raise(w!(r"Global\ChakAirStop"))
}
/// The link, once it is there: its number, and this computer's address on it.
pub fn link() -> Option<(u32, Ipv6Addr)> {
    let (mut id, mut index, mut all) = (NET_LUID_LH::default(), 0, std::ptr::null_mut());
    // SAFETY: the table is read only as far as it says it goes, and freed once.
    unsafe {
        if ConvertInterfaceAliasToLuid(w!("awdl0"), &mut id).0 != 0
            || ConvertInterfaceLuidToIndex(&id, &mut index).0 != 0
            || GetUnicastIpAddressTable(AF_INET6, &mut all).0 != 0
        {
            return None;
        }
        let rows = std::slice::from_raw_parts((*all).Table.as_ptr(), (*all).NumEntries as usize);
        let own = rows.iter().filter(|r| r.InterfaceIndex == index && r.DadState == IpDadStatePreferred);
        let own = own.map(|r| Ipv6Addr::from(r.Address.Ipv6.sin6_addr.u.Byte)).find(Ipv6Addr::is_unicast_link_local);
        FreeMibTable(all.cast());
        own.map(|a| (index, a))
    }
}
/// Asks for an administrator once and waits until all is done.
fn check_card(exe: &Path) -> AppResult<()> {
    use std::os::windows::process::CommandExt;
    let result = std::process::Command::new(exe).arg("check").creation_flags(0x08000000).status();
    match result.ok().and_then(|s| s.code()) {
        Some(0 | 10) => {}
        Some(20) => {
            return Err(AppError::invalid(
                "이 Wi-Fi 카드는 에어드롭을 지원하지 않습니다. 기기 함께 쓰기나 케이블로 파일을 보내세요.",
            ))
        }
        Some(21) => return Err(AppError::invalid("이 카드의 펌웨어가 없습니다. 에어드롭 부품을 다시 설치하세요.")),
        _ => return Err(AppError::invalid("Wi-Fi 카드를 확인할 수 없습니다.")),
    }
    Ok(())
}
pub fn setup(exe: &Path) -> AppResult<()> {
    check_card(exe)?;
    let (exe, what) = (HSTRING::from(exe), w!("setup"));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: what,
        ..Default::default()
    };
    // SAFETY: all strings live through the call; the process handle is closed once.
    let fine = unsafe {
        ShellExecuteExW(&mut i).map_err(|_| AppError::new(ErrorCode::PermissionDenied, "관리자 허용이 필요합니다."))?;
        let mut code = 1;
        WaitForSingleObject(i.hProcess, 180_000);
        let known = GetExitCodeProcess(i.hProcess, &mut code).is_ok();
        let _ = CloseHandle(i.hProcess);
        known && code == 0
    };
    if fine && ready() {
        Ok(())
    } else {
        let failure = state().to_ascii_lowercase();
        let reason = if failure.starts_with("failed: tap ") {
            let stage = failure.split(':').nth(1).unwrap_or("").trim();
            let step = match stage {
                "tap register" => "가상 어댑터 등록",
                "tap parameters" => "드라이버 경로 설정",
                "tap list" => "호환 드라이버 검색",
                "tap select" | "tap selected" => "호환 드라이버 선택",
                "tap install" => "가상 어댑터 드라이버 설치",
                "tap cleanup" | "tap reopen" => "이전 가상 어댑터 정리",
                "tap interface" | "tap interface unavailable" => "가상 어댑터 연결 확인",
                _ => "가상 어댑터 준비",
            };
            let code = failure.split_once("0x").and_then(|(_, rest)| {
                let digits = rest.split(|c: char| !c.is_ascii_hexdigit()).next()?;
                (!digits.is_empty()).then(|| format!("0x{}", digits.to_ascii_uppercase()))
            });
            let detail = code.map_or_else(|| stage.to_owned(), |n| format!("{stage} · {n}"));
            return Err(AppError::new(ErrorCode::Internal, format!("{step} 단계에서 실패했습니다.\n{detail}")));
        } else if failure.contains("tap") {
            "가상 네트워크 어댑터를 준비하지 못했습니다."
        } else if failure.contains("cert") || failure.contains("print") {
            "드라이버 인증서를 확인하지 못했습니다."
        } else if failure.contains("card") {
            "무선 네트워크 카드를 확인하지 못했습니다."
        } else if failure.contains("pnputil") || failure.contains("driver") {
            "네트워크 드라이버를 설치하지 못했습니다."
        } else if failure.contains("task") {
            "에어드롭 작업을 등록하지 못했습니다."
        } else if failure.contains("netsh") {
            "네트워크 설정을 적용하지 못했습니다."
        } else if failure.contains("missing") || failure.contains("copy") {
            "설치 파일을 확인해 주세요."
        } else {
            "에어드롭 도우미 설치에 실패했습니다."
        };
        Err(AppError::new(ErrorCode::Internal, reason))
    }
}
/// What an Apple device says over Bluetooth before an AirDrop. It names nobody, so only those answer that are there for all.
pub struct Beacon(BluetoothLEAdvertisementPublisher);
pub fn wifi_connected() -> bool {
    use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};
    NetworkInformation::GetConnectionProfiles().is_ok_and(|profiles| {
        profiles.into_iter().any(|p| {
            p.IsWlanConnectionProfile().unwrap_or(false)
                && p.GetNetworkConnectivityLevel().is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess)
        })
    })
}
impl Beacon {
    pub fn started(&self) -> Option<bool> {
        use windows::Devices::Bluetooth::Advertisement::BluetoothLEAdvertisementPublisherStatus as Status;
        match self.0.Status().ok()? {
            Status::Started => Some(true),
            Status::Waiting | Status::Created => Some(false),
            _ => None,
        }
    }

    pub fn new() -> Option<Self> {
        let make = || {
            let (p, w) = (BluetoothLEAdvertisementPublisher::new()?, DataWriter::new()?);
            // AirDrop, eighteen bytes: eight of nothing, the version, four short prints of who one is, and an end.
            let mut b = [0u8; 20];
            (b[0], b[1], b[10]) = (5, 18, 1);
            for (i, x) in b[11..19].iter_mut().enumerate() {
                use std::hash::{BuildHasher, Hasher};
                *x = (std::hash::RandomState::new().build_hasher().finish() >> (i * 7)) as u8;
            }
            w.WriteBytes(&b)?;
            p.Advertisement()?
                .ManufacturerData()?
                .Append(&BluetoothLEManufacturerData::Create(0x004c, &w.DetachBuffer()?)?)?;
            p.Start()?;
            windows::core::Result::Ok(p)
        };
        make().ok().map(Self)
    }
}
impl Drop for Beacon {
    fn drop(&mut self) {
        let _ = self.0.Stop();
    }
}

pub fn internet() -> Option<bool> {
    use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};
    let profiles = NetworkInformation::GetConnectionProfiles().ok()?;
    let mut complete = true;
    for p in profiles {
        match p.GetNetworkConnectivityLevel() {
            Ok(NetworkConnectivityLevel::InternetAccess) => return Some(true),
            Err(_) => complete = false,
            _ => {}
        }
    }
    complete.then_some(false)
}

pub fn saving() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: Windows writes one structure into local storage.
    unsafe { GetSystemPowerStatus(&mut status) }.is_ok() && (status.ACLineStatus == 0 || status.SystemStatusFlag == 1)
}

pub fn rest() -> bool {
    raise(w!(r"Global\ChakAirRest"))
}
pub fn wake() {
    raise(w!(r"Global\ChakAirWake"));
}

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use windows::Devices::Bluetooth::Advertisement::BluetoothLEAdvertisementReceivedEventArgs as Received;
use windows::Devices::Bluetooth::Advertisement::{
    BluetoothLEAdvertisementWatcher as Watcher, BluetoothLEAdvertisementWatcherStatus as Status,
    BluetoothLEScanningMode,
};

// Ignore unrelated Apple advertisements. An unfamiliar AirDrop layout means
// this session cannot rely on the scanner to wake us.
fn sharing_signal(bytes: &[u8]) -> Option<bool> {
    if bytes.first() != Some(&5) {
        return Some(false);
    }
    (bytes.len() == 20 && bytes[1] == 18 && bytes[10] == 1).then_some(true)
}

#[test]
fn sharing_filter() {
    assert_eq!(sharing_signal(&[0x10, 4]), Some(false));
    assert_eq!(sharing_signal(&[5, 18]), None);
    let mut valid = [0; 20];
    valid[..2].copy_from_slice(&[5, 18]);
    valid[10] = 1;
    assert_eq!(sharing_signal(&valid), Some(true));
    valid[10] = 2;
    assert_eq!(sharing_signal(&valid), None);
}

pub struct Sharing(Watcher, i64, Arc<AtomicBool>, Arc<AtomicBool>);
impl Sharing {
    pub fn listen() -> Option<Self> {
        use windows::Foundation::TypedEventHandler;
        use windows::Storage::Streams::DataReader;
        let watcher = Watcher::new().ok()?;
        watcher.SetScanningMode(BluetoothLEScanningMode::Passive).ok()?;
        let seen = Arc::new(AtomicBool::new(false));
        let signal = seen.clone();
        let reliable = Arc::new(AtomicBool::new(true));
        let trusted = reliable.clone();
        let worker = std::thread::current();
        let token = watcher
            .Received(&TypedEventHandler::<Watcher, Received>::new(move |_, args| {
                let Some(args) = args.as_ref() else { return Ok(()) };
                for item in args.Advertisement()?.GetManufacturerDataByCompanyId(0x004c)? {
                    let data = item.Data()?;
                    let mut bytes = [0; 20];
                    let size = data.Length()? as usize;
                    let len = size.min(bytes.len());
                    DataReader::FromBuffer(&data)?.ReadBytes(&mut bytes[..len])?;
                    match sharing_signal(&bytes[..len]).filter(|_| size == len || bytes[0] != 5) {
                        Some(true) => {
                            if !signal.swap(true, Ordering::AcqRel) {
                                worker.unpark();
                            }
                        }
                        None => {
                            if trusted.swap(false, Ordering::AcqRel) {
                                worker.unpark();
                            }
                        }
                        Some(false) => {}
                    }
                }
                Ok(())
            }))
            .ok()?;
        let scan = Self(watcher, token, seen, reliable);
        scan.0.Start().ok()?;
        Some(scan)
    }
    pub fn reliable(&self) -> bool {
        self.3.load(Ordering::Acquire)
    }
    pub fn sharing(&self) -> Option<bool> {
        (self.0.Status().ok()? == Status::Started).then(|| self.2.swap(false, Ordering::AcqRel))
    }
}
impl Drop for Sharing {
    fn drop(&mut self) {
        let _ = self.0.RemoveReceived(self.1);
        let _ = self.0.Stop();
    }
}

pub fn offline() {
    raise(w!(r"Global\ChakAirOffline"));
}

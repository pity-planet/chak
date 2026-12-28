//! An iPhone that is paired with this computer over Bluetooth: its notices, over the service Apple has for watches and
//! cars. No app on the phone is needed. What comes from there is only handed on, never written down or logged.

pub mod ancs;
pub mod drive;
pub mod hid;
pub mod keys;

use ancs::{Event, Line};
use ol_core::{AppError, AppResult, ErrorCode};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::GUID;
use windows::Devices::Bluetooth::GenericAttributeProfile::*;
use windows::Devices::Bluetooth::{BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter, IBuffer};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

const NOTICES: GUID = GUID::from_u128(0x7905F431_B5CE_4E99_A40F_4B1E122D00D0);
const SOURCE: GUID = GUID::from_u128(0x9FBF120D_6301_42D9_8C58_25E699A21DBD);
const CONTROL: GUID = GUID::from_u128(0x69D1D8F3_45E1_49A8_9821_9BBDFDAAD9D9);
const DATA: GUID = GUID::from_u128(0x22EAC6E9_24D6_4BB5_BE44_B36ACE7C7BFB);
const BATTERY: GUID = GUID::from_u128(0x0000180F_0000_1000_8000_00805F9B34FB);
const LEVEL: GUID = GUID::from_u128(0x00002A19_0000_1000_8000_00805F9B34FB);

/// How long an answer of the phone may take.
const PATIENCE: Duration = Duration::from_secs(8);
const MOST: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Off,
    /// None is paired with this computer.
    Missing,
    /// Paired, but not near or with Bluetooth off.
    Away,
    /// The phone does not hand its notices to this computer.
    Refused,
    On,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub uid: u32,
    pub app: String,
    pub name: String,
    pub title: String,
    pub text: String,
    /// "20261228T231500", in the time of the phone.
    pub date: String,
    pub rings: bool,
    #[serde(skip)]
    pub silent: bool,
    /// It was there before, or only its words have changed.
    #[serde(skip)]
    pub old: bool,
    /// What the phone calls its two actions, where it has them.
    pub yes: Option<String>,
    pub no: Option<String>,
}
#[derive(Debug, Clone)]
pub enum News {
    Status(Status),
    Notice(Box<Notice>),
    Gone(u32),
    Battery(u8),
}
type Say = Arc<dyn Fn(News) + Send + Sync>;

enum Sign {
    Source(Vec<u8>),
    Data(Vec<u8>),
    Battery(u8),
    Line(bool),
    Act(u32, bool),
    Stop,
}
struct Run {
    tell: Sender<Sign>,
    thread: std::thread::JoinHandle<()>,
}
static RUN: Mutex<Option<Run>> = Mutex::new(None);

pub fn watch(say: Say) {
    let mut run = RUN.lock().unwrap_or_else(PoisonError::into_inner);
    if run.as_ref().is_some_and(|r| !r.thread.is_finished()) {
        return;
    }
    let (tell, hear) = channel();
    let me = tell.clone();
    let thread = std::thread::spawn(move || {
        // SAFETY: this thread is ours and ends with its work.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        go(&me, &hear, &say);
    });
    *run = Some(Run { tell, thread });
}
pub fn stop() {
    // Not waited for: a call to a phone that is gone may take a while to come back.
    if let Some(r) = RUN.lock().unwrap_or_else(PoisonError::into_inner).take() {
        let _ = r.tell.send(Sign::Stop);
    }
}
/// The first or the second action of a notice, such as taking a call or putting the notice away.
pub fn act(uid: u32, yes: bool) -> AppResult<()> {
    let run = RUN.lock().unwrap_or_else(PoisonError::into_inner);
    let sent = run.as_ref().is_some_and(|r| r.tell.send(Sign::Act(uid, yes)).is_ok());
    sent.then_some(()).ok_or_else(|| AppError::new(ErrorCode::Conflict, "아이폰이 연결되어 있지 않습니다."))
}

fn bytes(b: &IBuffer) -> windows::core::Result<Vec<u8>> {
    let r = DataReader::FromBuffer(b)?;
    let mut v = vec![0; r.UnconsumedBufferLength()? as usize];
    r.ReadBytes(&mut v)?;
    Ok(v)
}
fn buffer(b: &[u8]) -> windows::core::Result<IBuffer> {
    let w = DataWriter::new()?;
    w.WriteBytes(b)?;
    w.DetachBuffer()
}

/// The paired device that has the service. Asking those that are not connected takes long, so what the system still
/// knows of them comes first.
fn find() -> windows::core::Result<Option<BluetoothLEDevice>> {
    let all = DeviceInformation::FindAllAsyncAqsFilter(&BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?)?;
    let mut others = Vec::new();
    for info in all.join()? {
        let Ok(d) = BluetoothLEDevice::FromIdAsync(&info.Id()?).and_then(|op| op.join()) else { continue };
        if has(&d, BluetoothCacheMode::Cached) {
            return Ok(Some(d));
        }
        let name = info.Name().unwrap_or_default().to_string_lossy();
        let near = d.ConnectionStatus()? == BluetoothConnectionStatus::Connected;
        if near || name.contains("iPhone") || name.contains("아이폰") {
            others.push(d);
        }
    }
    Ok(others.into_iter().find(|d| has(d, BluetoothCacheMode::Uncached)))
}
fn has(d: &BluetoothLEDevice, how: BluetoothCacheMode) -> bool {
    service(d, NOTICES, how).is_ok_and(|s| s.is_some())
}
fn service(
    d: &BluetoothLEDevice,
    id: GUID,
    how: BluetoothCacheMode,
) -> windows::core::Result<Option<GattDeviceService>> {
    let r = d.GetGattServicesForUuidWithCacheModeAsync(id, how)?.join()?;
    let l = r.Services()?;
    Ok(if r.Status()? == GattCommunicationStatus::Success && l.Size()? > 0 { Some(l.GetAt(0)?) } else { None })
}
fn part(s: &GattDeviceService, id: GUID) -> windows::core::Result<Option<GattCharacteristic>> {
    let l =
        s.GetCharacteristicsForUuidWithCacheModeAsync(id, BluetoothCacheMode::Uncached)?.join()?.Characteristics()?;
    Ok(if l.Size()? > 0 { Some(l.GetAt(0)?) } else { None })
}
/// One that tells of changes, for as long as it is held.
struct Heard(GattCharacteristic, i64);
impl Drop for Heard {
    fn drop(&mut self) {
        let _ = self.0.RemoveValueChanged(self.1);
    }
}
fn listen(
    c: GattCharacteristic,
    tell: &Sender<Sign>,
    as_sign: impl Fn(Vec<u8>) -> Option<Sign> + Send + Sync + 'static,
) -> windows::core::Result<Option<Heard>> {
    let tell = Mutex::new(tell.clone());
    let token = c.ValueChanged(&TypedEventHandler::<GattCharacteristic, GattValueChangedEventArgs>::new(
        move |_, args: windows::core::Ref<GattValueChangedEventArgs>| {
            let value = bytes(&args.ok()?.CharacteristicValue()?)?;
            if let Some(s) = as_sign(value) {
                let _ = tell.lock().unwrap_or_else(PoisonError::into_inner).send(s);
            }
            Ok(())
        },
    ))?;
    let heard = Heard(c, token);
    let how = GattClientCharacteristicConfigurationDescriptorValue::Notify;
    let said = heard.0.WriteClientCharacteristicConfigurationDescriptorAsync(how)?.join()?;
    Ok((said == GattCommunicationStatus::Success).then_some(heard))
}

enum End {
    Stop,
    Lost,
    Refused,
}
fn go(tell: &Sender<Sign>, hear: &Receiver<Sign>, say: &Say) {
    let mut told = None;
    let mut status = |s: Status| {
        if told != Some(s) {
            told = Some(s);
            say(News::Status(s));
        }
    };
    /// Waits, and says whether it is over.
    fn rest(hear: &Receiver<Sign>, most: Duration, until: impl Fn(&Sign) -> bool) -> bool {
        let end = Instant::now() + most;
        loop {
            match hear.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(Sign::Stop) | Err(RecvTimeoutError::Disconnected) => return true,
                Ok(s) if until(&s) => return false,
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => return false,
            }
        }
    }
    loop {
        let Ok(Some(phone)) = find() else {
            status(Status::Missing);
            if rest(hear, Duration::from_secs(60), |_| false) {
                return;
            }
            continue;
        };
        // From here on the system itself connects whenever the phone comes near.
        let kept = phone.BluetoothDeviceId().and_then(|id| GattSession::FromDeviceIdAsync(&id)?.join());
        if let Ok(s) = &kept {
            let _ = s.SetMaintainConnection(true);
        }
        let tell2 = Mutex::new(tell.clone());
        let seen = phone.ConnectionStatusChanged(&TypedEventHandler::new(
            move |d: windows::core::Ref<BluetoothLEDevice>, _| {
                let near = d.ok()?.ConnectionStatus()? == BluetoothConnectionStatus::Connected;
                let _ = tell2.lock().unwrap_or_else(PoisonError::into_inner).send(Sign::Line(near));
                Ok(())
            },
        ));
        let mut fails = 0;
        let over = loop {
            let near = phone.ConnectionStatus().is_ok_and(|s| s == BluetoothConnectionStatus::Connected);
            if !near {
                status(Status::Away);
                if rest(hear, Duration::from_secs(600), |s| matches!(s, Sign::Line(true))) {
                    break true;
                }
                // Unpaired in the meantime, maybe.
                if !phone.ConnectionStatus().is_ok_and(|s| s == BluetoothConnectionStatus::Connected) {
                    break false;
                }
            }
            let began = Instant::now();
            let end = serve(&phone, tell, hear, say, &mut status).unwrap_or(End::Lost);
            fails = if began.elapsed() > Duration::from_secs(60) { 0 } else { fails + 1 };
            match end {
                End::Stop => break true,
                End::Refused => {
                    status(Status::Refused);
                    if rest(hear, Duration::from_secs(60), |s| matches!(s, Sign::Line(true))) {
                        break true;
                    }
                }
                End::Lost => {
                    if rest(hear, Duration::from_secs(2 << fails.min(5)), |_| false) {
                        break true;
                    }
                }
            }
        };
        if let Ok(t) = seen {
            let _ = phone.RemoveConnectionStatusChanged(t);
        }
        if let Ok(s) = kept {
            let _ = s.SetMaintainConnection(false);
            let _ = s.Close();
        }
        let _ = phone.Close();
        if over {
            return;
        }
    }
}

/// What is asked of the phone, one after the other.
enum Ask {
    Notice(Line),
    App(Box<Notice>),
}
fn serve(
    phone: &BluetoothLEDevice,
    tell: &Sender<Sign>,
    hear: &Receiver<Sign>,
    say: &Say,
    status: &mut impl FnMut(Status),
) -> windows::core::Result<End> {
    let Some(notices) = service(phone, NOTICES, BluetoothCacheMode::Uncached)? else { return Ok(End::Refused) };
    notices.OpenAsync(GattSharingMode::SharedReadAndWrite)?.join()?;
    let (Some(source), Some(control), Some(data)) =
        (part(&notices, SOURCE)?, part(&notices, CONTROL)?, part(&notices, DATA)?)
    else {
        return Ok(End::Refused);
    };
    // First the ear for the answers: everything that is there comes at once with the second.
    let Some(_data) = listen(data, tell, |b| Some(Sign::Data(b)))? else { return Ok(End::Refused) };
    let Some(_source) = listen(source, tell, |b| Some(Sign::Source(b)))? else { return Ok(End::Refused) };
    status(Status::On);
    let power = service(phone, BATTERY, BluetoothCacheMode::Uncached)?;
    let _power = match power.as_ref().map(|s| part(s, LEVEL)) {
        Some(Ok(Some(level))) => {
            if let Ok(b) = level.ReadValueAsync().and_then(|op| op.join()).and_then(|r| bytes(&r.Value()?)) {
                b.first().filter(|&&n| n <= 100).inspect(|&&n| say(News::Battery(n)));
            }
            listen(level, tell, |b| b.first().filter(|&&n| n <= 100).map(|&n| Sign::Battery(n))).ok().flatten()
        }
        _ => None,
    };
    let write = |b: &[u8]| -> windows::core::Result<bool> {
        let r = control.WriteValueWithResultAndOptionAsync(&buffer(b)?, GattWriteOption::WriteWithResponse)?.join()?;
        Ok(r.Status()? == GattCommunicationStatus::Success)
    };
    let mut names: HashMap<String, String> = HashMap::new();
    let mut asks: VecDeque<Ask> = VecDeque::new();
    let mut now: Option<(Ask, Vec<u8>, Instant)> = None;
    loop {
        while now.is_none() {
            let Some(next) = asks.pop_front() else { break };
            let sent = match &next {
                Ask::Notice(l) => write(&ancs::ask_notice(l.uid))?,
                Ask::App(n) => write(&ancs::ask_app(&n.app))?,
            };
            match next {
                next if sent => now = Some((next, Vec::new(), Instant::now())),
                // Without its name it is still a notice; without its words it is gone by now.
                Ask::App(n) => say(News::Notice(n)),
                Ask::Notice(_) => {}
            }
        }
        let most = now.as_ref().map_or(Duration::from_secs(3600), |n| PATIENCE.saturating_sub(n.2.elapsed()));
        match hear.recv_timeout(most) {
            Ok(Sign::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(End::Stop),
            Ok(Sign::Line(false)) => return Ok(End::Lost),
            Ok(Sign::Line(true)) => {}
            Ok(Sign::Battery(n)) => say(News::Battery(n)),
            Ok(Sign::Act(uid, yes)) => {
                write(&ancs::act(uid, yes))?;
            }
            Ok(Sign::Source(b)) => {
                let Some(l) = Line::read(&b) else { continue };
                asks.retain(|a| !matches!(a, Ask::Notice(o) if o.uid == l.uid));
                if l.event == Event::Gone {
                    asks.retain(|a| !matches!(a, Ask::App(n) if n.uid == l.uid));
                    say(News::Gone(l.uid));
                } else if l.rings() {
                    asks.push_front(Ask::Notice(l));
                } else {
                    asks.push_back(Ask::Notice(l));
                    // Of very many the newest count.
                    if asks.len() > MOST {
                        asks.pop_front();
                    }
                }
            }
            Ok(Sign::Data(b)) => {
                let Some((ask, mut got, at)) = now.take() else { continue };
                got.extend(b);
                match ask {
                    Ask::Notice(l) => match ancs::words(&got, l.uid) {
                        None => now = Some((Ask::Notice(l), got, at)),
                        Some(Err(())) => {}
                        Some(Ok(w)) => {
                            let n = Box::new(notice(l, w));
                            match names.get(&n.app) {
                                Some(name) => say(News::Notice(Box::new(Notice { name: name.clone(), ..*n }))),
                                None if n.app.is_empty() => say(News::Notice(n)),
                                None => asks.push_front(Ask::App(n)),
                            }
                        }
                    },
                    Ask::App(n) => match ancs::app_name(&got, &n.app) {
                        None => now = Some((Ask::App(n), got, at)),
                        Some(r) => {
                            let name = r.unwrap_or_default();
                            names.insert(n.app.clone(), name.clone());
                            say(News::Notice(Box::new(Notice { name, ..*n })));
                        }
                    },
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                // The phone has forgotten the question.
                if let Some((Ask::App(n), ..)) = now.take_if(|n| n.2.elapsed() >= PATIENCE) {
                    say(News::Notice(n));
                }
            }
        }
    }
}
fn notice(l: Line, w: ancs::Words) -> Notice {
    let text = [w.subtitle, w.text].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
    let label = |there: bool, name: String| there.then_some(name).filter(|n| !n.is_empty());
    Notice {
        uid: l.uid,
        app: w.app,
        name: String::new(),
        title: w.title,
        text,
        date: w.date,
        rings: l.rings(),
        silent: l.silent(),
        old: l.old() || l.event == Event::Changed,
        yes: label(l.yes(), w.yes),
        no: label(l.no(), w.no),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the phone of whoever runs it. Says how many notices came, never what they are.
    #[test]
    #[ignore = "needs an iPhone that is paired with this computer"]
    fn a_paired_phone_hands_over_its_notices() {
        let all = Arc::new(Mutex::new((Vec::new(), 0, 0, 0, None)));
        let to = all.clone();
        watch(Arc::new(move |n| {
            let mut a = to.lock().unwrap();
            match n {
                News::Status(s) => a.0.push(s),
                News::Notice(n) => {
                    a.1 += 1;
                    a.2 += usize::from(!n.name.is_empty());
                    a.3 += usize::from(n.no.is_some());
                }
                News::Battery(b) => a.4 = Some(b),
                News::Gone(_) => {}
            }
        }));
        std::thread::sleep(Duration::from_secs(25));
        stop();
        let a = all.lock().unwrap();
        let power = a.4.is_some();
        println!("states {:?}, notices {}, with a name {}, to put away {}, battery {power}", a.0, a.1, a.2, a.3);
        assert!(a.0.contains(&Status::On));
    }
}

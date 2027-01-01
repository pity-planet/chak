//! The card: whose it is, lending it and taking it back.
use crate::wlan;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW, CM_Locate_DevNodeW,
    UpdateDriverForPlugAndPlayDevicesW, CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT,
    CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS, INSTALLFLAG_FORCE, INSTALLFLAG_NONINTERACTIVE,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_DriverInfPath, DEVPKEY_Device_Service, DEVPROPTYPE};
use windows::Win32::Foundation::{DEVPROPKEY, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, CREATE_NO_WINDOW};

pub type Done<T = ()> = Result<T, String>;
pub fn at<E: std::fmt::Display>(what: &'static str) -> impl FnOnce(E) -> String {
    move |e| format!("{what}: {e}")
}
/// The cards that were tried, and how the radio is begun on them.
struct Profile {
    pci: &'static str,
    subsystems: &'static [&'static str],
    args: &'static str,
    firmware: &'static str,
    tested: bool,
}
const CARDS: &[Profile] = &[
    Profile {
        pci: "VEN_8086&DEV_2723",
        subsystems: &[],
        args: "149 --width 80",
        firmware: "iwlwifi-cc-a0-68.ucode",
        tested: false,
    },
    Profile {
        pci: "VEN_8086&DEV_A840",
        subsystems: &["00E0", "00E4", "00E8", "00EC"],
        args: "149 --width 80 --he80 --aggregate --bz-block-ack",
        firmware: "iwlwifi-bz-b0-fm-c0-c107.ucode",
        tested: true,
    },
];
fn profile(id: &str) -> Option<&'static Profile> {
    let hardware = id.split('\\').nth(1)?;
    let (pci, tail) = hardware.split_once("&SUBSYS_").unwrap_or((hardware, ""));
    CARDS.iter().find(|c| {
        pci.eq_ignore_ascii_case(c.pci) && (c.subsystems.is_empty() || c.subsystems.iter().any(|s| tail.starts_with(s)))
    })
}

/// How long the app may be silent before the card goes back.
const SILENT: Duration = Duration::from_secs(90);
/// Where all of it lies. Never taken from outside.
pub fn home() -> PathBuf {
    PathBuf::from(r"C:\Program Files\Chak AirDrop")
}
/// What is going on, for the app to read.
pub fn note(text: &str) {
    let _ = std::fs::write(home().join("state.txt"), text);
}
pub fn tool(name: &str, with: &[&str]) -> Done<String> {
    let exe = PathBuf::from(r"C:\Windows\System32").join(name);
    let o = Command::new(exe).args(with).creation_flags(CREATE_NO_WINDOW.0).output().map_err(at("tool"))?;
    let said = decode(&o.stdout);
    if o.status.success() {
        Ok(said)
    } else {
        let stderr = decode(&o.stderr);
        let detail = diagnostic(&stderr, &said).unwrap_or_default();
        Err(format!("{name}: {} {detail}", o.status))
    }
}

fn decode(bytes: &[u8]) -> String {
    std::str::from_utf8(bytes).map(str::to_owned).unwrap_or_else(|_| encoding_rs::EUC_KR.decode(bytes).0.into_owned())
}

// Only installation tools go through tool(). Never log arguments or radio/profile output.
fn diagnostic(stderr: &str, stdout: &str) -> Option<String> {
    stderr
        .lines()
        .rev()
        .chain(stdout.lines().rev())
        .map(str::trim)
        .find(|line| {
            let lower = line.to_lowercase();
            !line.is_empty()
                && !line.starts_with('+')
                && ![
                    "ssid",
                    "password",
                    "passphrase",
                    "key=",
                    "psk",
                    "암호",
                    "비밀번호",
                    "프로필",
                    "profile",
                    "키 콘텐츠",
                ]
                .iter()
                .any(|word| lower.contains(word))
        })
        .map(|line| line.chars().take(240).collect())
}

pub struct Card {
    pub id: String,
    profile: &'static Profile,
}
impl Card {
    pub fn trial_code(&self) -> i32 {
        if self.profile.tested {
            0
        } else {
            10
        }
    }
    pub fn check(&self, root: &std::path::Path) -> Done {
        let file = root.join("firmware").join(self.profile.firmware);
        if !file.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Err("missing firmware".into());
        }
        Ok(())
    }
    pub fn find() -> Done<Self> {
        let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
        let mut long = 0;
        // SAFETY: the sizes are those of the buffers handed over.
        let ids = unsafe {
            if CM_Get_Device_ID_List_SizeW(&mut long, w!("PCI"), flags) != CR_SUCCESS {
                return Err("no list of devices".into());
            }
            let mut b = vec![0u16; long as usize];
            if CM_Get_Device_ID_ListW(w!("PCI"), &mut b, flags) != CR_SUCCESS {
                return Err("no list of devices".into());
            }
            String::from_utf16_lossy(&b)
        };
        ids.split('\0')
            .find_map(|id| profile(id).map(|profile| Self { id: id.to_owned(), profile }))
            .ok_or_else(|| "unsupported card".into())
    }
    /// What Windows calls exactly this kind of card.
    fn kind(&self) -> HSTRING {
        let whole = self.id.rsplit_once('\\').map_or(self.id.as_str(), |s| s.0);
        HSTRING::from(whole.split("&REV_").next().unwrap_or(whole))
    }
    /// The way by which our driver knows it.
    fn plain(&self) -> HSTRING {
        HSTRING::from(self.id.split("&SUBSYS").next().unwrap_or(&self.id))
    }
    pub(crate) fn says(&self, key: &DEVPROPKEY) -> String {
        Self::property(&self.id, key)
    }
    pub(crate) fn property(id: &str, key: &DEVPROPKEY) -> String {
        let (mut node, mut kind) = (0, DEVPROPTYPE::default());
        let mut b = [0u16; 260];
        let mut long = size_of_val(&b) as u32;
        // SAFETY: `long` is the size of `b` in bytes, and all of them live through the call.
        unsafe {
            if CM_Locate_DevNodeW(&mut node, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS
                || CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(b.as_mut_ptr().cast()), &mut long, 0)
                    != CR_SUCCESS
            {
                return String::new();
            }
        }
        String::from_utf16_lossy(&b[..(long as usize / 2).min(b.len())]).trim_end_matches('\0').to_owned()
    }
    pub fn is_lent(&self) -> bool {
        self.says(&DEVPKEY_Device_Service).eq_ignore_ascii_case("WUDFRd")
    }
    fn is_home(&self) -> bool {
        self.says(&DEVPKEY_Device_Service).to_ascii_lowercase().starts_with("netw")
    }
    fn give(&self, kind: &HSTRING, inf: &str) -> Done {
        let how = INSTALLFLAG_FORCE | INSTALLFLAG_NONINTERACTIVE;
        // SAFETY: both strings live through the call.
        unsafe { UpdateDriverForPlugAndPlayDevicesW(None, kind, &HSTRING::from(inf), how, None) }.map_err(at("driver"))
    }
    fn lend(&self) -> Done {
        let own = self.says(&DEVPKEY_Device_DriverInfPath);
        if !self.is_home() || !own.starts_with("oem") {
            return Err("the card is not as Windows has it".into());
        }
        // Known before anything changes, so that the way back is known whatever comes.
        std::fs::write(home().join("own.txt"), &own).map_err(at("own"))?;
        let inf = home().join(r"driver\winawdl_regproxy.inf");
        let inf = inf.to_string_lossy();
        if self.give(&self.plain(), &inf).is_err() {
            // Windows wants to trust who signed it at this moment too. Not a moment longer than that.
            let trusted = crate::setup::trust(true).and_then(|()| self.give(&self.plain(), &inf));
            let gone = crate::setup::trust(false);
            trusted.and(gone)?;
        }
        if self.is_lent() {
            Ok(())
        } else {
            Err("the card did not come".into())
        }
    }
    pub fn take_back(&self) -> Done {
        for turn in 0..3 {
            if self.is_home() {
                return Ok(());
            }
            let own = std::fs::read_to_string(home().join("own.txt")).unwrap_or_default();
            let known = own.starts_with("oem") && own.ends_with(".inf") && !own.contains(['\\', '/']);
            if turn == 0 && known {
                let _ = self.give(&self.kind(), &format!(r"C:\Windows\INF\{own}"));
            } else {
                // Without our driver Windows takes its own by itself.
                crate::setup::forget_driver();
                let _ = tool("pnputil.exe", &["/scan-devices"]);
            }
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(8) && !self.is_home() {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        if self.is_home() {
            Ok(())
        } else {
            Err("the card did not go back".into())
        }
    }
}

struct Flag(HANDLE);
impl Drop for Flag {
    fn drop(&mut self) {
        // SAFETY: CreateEventW gives us exactly one owned handle.
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
impl Flag {
    /// One the person at the computer may raise, and nothing else.
    fn new(name: PCWSTR) -> Done<Self> {
        let mut who = PSECURITY_DESCRIPTOR::default();
        let rule = w!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x100002;;;IU)");
        // SAFETY: the descriptor stays until the program ends; the rest lives through the calls.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(rule, SDDL_REVISION_1, &mut who, None)
                .map_err(at("flag"))?;
            let a = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: who.0,
                ..Default::default()
            };
            CreateEventW(Some(&a), false, false, name).map(Self).map_err(at("flag"))
        }
    }
    fn is_up(&self) -> bool {
        // SAFETY: the handle is ours and stays open.
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}
fn part(exe: &str, with: &[&str]) -> Command {
    let mut c = Command::new(home().join(format!("{exe}.exe")));
    c.args(with).current_dir(home()).creation_flags(CREATE_NO_WINDOW.0);

    // Never spool the radio's raw output (including network identifiers) to disk.
    c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}
fn start_radio(with: &[&str], station: Shared, begun: Instant) -> Done<Child> {
    let mut c = part("winawdl_radio", with);
    let (mut reader, writer) = std::io::pipe().map_err(at("pipe"))?;
    c.stdout(writer.try_clone().map_err(at("pipe"))?).stderr(writer);
    let mut child = c.spawn().map_err(at("part"))?;
    let result = std::thread::Builder::new().spawn(move || {
        let mut buf = [0; 8192];
        let mut line = Vec::new();
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            for &byte in &buf[..n] {
                if byte == b'\n' {
                    station.lock().unwrap_or_else(std::sync::PoisonError::into_inner).line(&line, begun.elapsed());
                    line.clear();
                } else if line.len() < 65536 {
                    line.push(byte);
                }
            }
        }
    });
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("pipe".into());
    }
    Ok(child)
}
fn ended(c: &mut Child) -> bool {
    !matches!(c.try_wait(), Ok(None))
}
type Shared = std::sync::Arc<std::sync::Mutex<Station>>;
#[derive(Default)]
struct Station {
    joined: bool,
    lost: Option<Duration>,
}

impl Station {
    fn line(&mut self, line: &[u8], now: Duration) {
        let text = String::from_utf8_lossy(line).to_ascii_lowercase();
        let (station, state) = if let Some((_, s)) = text.rsplit_once("station:") {
            (true, s)
        } else if let Some((_, s)) = text.rsplit_once("event: wifi ") {
            (false, s)
        } else {
            return;
        };
        match state.split_whitespace().next().unwrap_or("").trim_end_matches([':', ',']) {
            "connected" | "up" => {
                self.joined |= station && state.trim_start().starts_with("connected");
                self.lost = None;
            }
            "disconnected" | "disconnect" | "down" | "lost" | "failed" | "connecting" | "reconnecting"
            | "deauthenticated" | "deauth" | "disassociated" | "disassoc" | "retrying"
                if self.joined =>
            {
                self.lost.get_or_insert(now);
            }
            _ => {}
        }
    }
    fn expired(&self, now: Duration) -> bool {
        (!self.joined && now >= Duration::from_secs(25))
            || self.lost.is_some_and(|t| now.saturating_sub(t) > Duration::from_secs(40))
    }
}

#[test]
fn station_deadlines() {
    let sec = Duration::from_secs;
    let mut s = Station::default();
    s.line(b"event: wifi connected", sec(1));
    assert!(!s.expired(sec(24)) && s.expired(sec(25)));
    s.line(b"station: connected", sec(2));
    s.line(b"event: wifi disconnected", sec(10));
    s.line(b"station: reconnecting", sec(30));
    assert!(!s.expired(sec(50)) && s.expired(sec(51)));
    s.line(b"event: wifi connected", sec(52));
    assert!(!s.expired(sec(100)));
    s.line(b"station: disconnected", sec(101));
    assert!(s.expired(sec(142)));
}

#[derive(Default)]
struct LinkPolicy {
    failures: Vec<Duration>,
    retry: Duration,
    pending: bool,
}
#[derive(PartialEq, Eq, Debug)]
enum Action {
    Rest,
    Wait,
    Start,
    Restore,
}

impl LinkPolicy {
    fn step(&mut self, now: Duration, rest: bool, running: bool) -> Action {
        if running {
            self.pending = !rest;
            return if rest { Action::Rest } else { Action::Wait };
        }
        if self.pending {
            self.pending = false;
            self.failures.retain(|at| now.saturating_sub(*at) < Duration::from_secs(600));
            self.failures.push(now);
            if self.failures.len() >= 3 {
                return Action::Restore;
            }
            self.retry = now + Duration::from_secs(5 << self.failures.len());
        }
        if rest {
            return Action::Rest;
        }
        if now < self.retry {
            return Action::Wait;
        }
        self.pending = true;
        Action::Start
    }
}

#[test]
fn link_retries_and_planned_rest() {
    use Action::*;
    let mut p = LinkPolicy::default();
    let s = Duration::from_secs;
    assert_eq!(p.step(s(0), false, false), Start);
    assert_eq!(p.step(s(1), true, true), Rest);
    assert_eq!(p.step(s(2), false, false), Start);
    assert_eq!(p.step(s(3), false, false), Wait);
    assert_eq!(p.step(s(4), true, false), Rest);
    assert_eq!(p.step(s(5), false, false), Wait);
    assert_eq!(p.step(s(13), false, false), Start);
    assert_eq!(p.step(s(14), false, false), Wait);
    assert_eq!(p.step(s(34), false, false), Start);
    assert_eq!(p.step(s(35), false, false), Restore);
}

fn stop_link(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn speak(card: &Card, stop: &Flag, alive: &Flag) -> Done {
    let firmware = home().join("firmware").to_string_lossy().into_owned();
    let mut how: Vec<&str> = card.profile.args.split(' ').collect();
    how.extend(["--firmware", &firmware]);
    let config = wlan::file();
    how.extend(["--sta-config", config.to_str().ok_or("station path")?]);
    let rest = Flag::new(w!(r"Global\ChakAirRest"))?;
    let wake = Flag::new(w!(r"Global\ChakAirWake"))?;
    let outage = Flag::new(w!(r"Global\ChakAirOffline"))?;
    let station = Shared::default();
    let begun = Instant::now();
    let mut radio = start_radio(&how, station.clone(), begun).map_err(|_| "radio")?;
    std::thread::sleep(Duration::from_millis(1000));
    let mut link: Option<Child> = None;
    let mut resting = None;
    let mut asleep = false;
    let mut policy = LinkPolicy::default();
    let mut heard = begun;

    let mut joined = false;
    let mut lost = false;
    let mut announced = false;
    let mut meter = crate::meter::Meter::default();
    let mut end = Ok(());
    let mut offline = None;
    let mut last_tick = Duration::ZERO;
    let mut wall = std::time::SystemTime::now();

    while !stop.is_up() {
        let now = begun.elapsed();
        let current = std::time::SystemTime::now();
        let gap = (now - last_tick).max(current.duration_since(wall).unwrap_or_default());
        wall = current;
        let resumed = gap >= Duration::from_secs(15);
        last_tick = now;
        if resumed {
            heard = Instant::now();
            offline = None;
            resting = None;
        }
        let (connected, disconnected, expired) = {
            let mut s = station.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if resumed && s.lost.is_some() {
                s.lost = Some(now);
            }
            (s.joined, s.lost.is_some(), s.expired(now))
        };
        if outage.is_up() {
            offline = Some(now);
        }
        let down = offline.is_some_and(|t| now - t < Duration::from_secs(7));
        meter.sample(&radio, link.as_ref(), now, !connected || disconnected || down);
        if ended(&mut radio) {
            end = Err("radio".into());
            break;
        }
        if expired {
            end = Err("net-wait".into());
            break;
        }
        if !joined && connected {
            joined = true;
            let _ = wlan::clear();
        }
        if lost != disconnected || (connected && !lost && !disconnected && !announced) {
            lost = disconnected;
            announced = true;
            note(if lost { "rejoining" } else { "on net" });
        }
        if alive.is_up() {
            heard = Instant::now();
        }
        if heard.elapsed() > SILENT {
            break;
        }
        if rest.is_up() {
            resting = Some(now);
        }
        if wake.is_up() {
            resting = None;
        }
        // Lost control or an older app must default to discoverable.
        if resting.is_some_and(|at| now - at >= Duration::from_secs(18)) {
            resting = None;
        }
        let running = link.as_mut().is_some_and(|child| !ended(child));
        if !running {
            if let Some(child) = link.take() {
                meter.finish_link(&child);
            }
        }
        match policy.step(now, resting.is_some(), running) {
            Action::Rest => {
                if let Some(mut child) = link.take() {
                    stop_link(&mut child);
                    meter.finish_link(&child);
                    asleep = true;
                }
            }
            Action::Start => {
                link = part("awdld", &["-c", "149", "-r"]).spawn().ok();
                if asleep && link.is_some() {
                    meter.woke();
                    asleep = false;
                }
            }
            Action::Wait => {}
            Action::Restore => {
                end = Err("link".into());
                break;
            }
        }
        // Auto-reset wake event. Process it here so a cold link starts without a polling delay.
        if resting.is_some() {
            // SAFETY: this event is owned by the helper for the entire loop.
            if unsafe { WaitForSingleObject(wake.0, 1500) } == WAIT_OBJECT_0 {
                let _ = rest.is_up();
                resting = None;
            }
        } else {
            std::thread::sleep(Duration::from_millis(750));
        }
    }
    if let Some(l) = &mut link {
        stop_link(l);
    }
    meter.flush(&radio, link.as_ref());
    // It lays the card down properly when it is told so, which it cannot when it is killed.
    if let Some(mut i) = radio.stdin.take() {
        let _ = i.write_all(b"quit\n").and_then(|()| i.flush());
    }
    let t = Instant::now();
    while !ended(&mut radio) && t.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = radio.kill();
    let _ = radio.wait();
    end
}
/// Lends the card for as long as the app wants it, and gives it back however that ends.
pub fn run() -> Done {
    let card = Card::find()?;
    if !card.is_lent() {
        card.check(&home())?;
    }
    wlan::clear()?;
    let (stop, alive) = (Flag::new(w!(r"Global\ChakAirStop"))?, Flag::new(w!(r"Global\ChakAirAlive"))?);
    note("taking");
    if card.is_lent() {
        card.take_back()?;
    }
    wlan::restore(&card)?;
    card.check(&home())?;
    crate::tap::check_selected()?;
    // No driver change or reconnect when the snapshot could not be made.
    wlan::save(&card)?;
    let went = if stop.is_up() {
        Ok(())
    } else {
        card.lend().and_then(|()| speak(&card, &stop, &alive))
    };
    note("returning");
    let cleared = wlan::clear();
    card.take_back()?;
    wlan::restore(&card)?;
    cleared?;
    went?;
    note("off");
    Ok(())
}
/// When the computer starts, and when the app sees that something went wrong.
pub fn back() -> Done {
    for exe in ["awdld.exe", "winawdl_radio.exe"] {
        let _ = tool("taskkill.exe", &["/f", "/im", exe]);
    }
    let cleared = wlan::clear();
    let card = Card::find()?;
    card.take_back()?;
    wlan::restore(&card)?;
    cleared?;
    note("off");
    Ok(())
}

#[test]
fn tool_diagnostics() {
    assert_eq!(diagnostic("reason\n\n", "other").as_deref(), Some("reason"));
    assert_eq!(diagnostic("password=redacted", "detail\n").as_deref(), Some("detail"));
    assert_eq!(diagnostic("", "SSID: redacted"), None);
}

#[test]
fn card_families_are_distinct() {
    let ax = profile(r"PCI\VEN_8086&DEV_2723&SUBSYS_00848086").unwrap();
    assert!(!ax.tested && !ax.args.contains("--bz") && ax.firmware.ends_with("cc-a0-68.ucode"));
    assert!(profile(r"PCI\VEN_8086&DEV_A840&SUBSYS_00948086").is_none());
    assert!(profile(r"PCI\VEN_8086&DEV_A840&SUBSYS_00E48086").unwrap().tested);
    assert!(profile(r"PCI\VEN_8086&DEV_2725").is_none());
    assert!(Card { id: String::new(), profile: ax }.check(std::path::Path::new("missing-test-folder")).is_err());
}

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
fn part(exe: &str, with: &[&str]) -> Done<Child> {
    let log = std::fs::File::create(home().join(format!("{exe}.log"))).map_err(at("log"))?;
    let too = log.try_clone().map_err(at("log"))?;
    let mut c = Command::new(home().join(format!("{exe}.exe")));
    c.args(with).current_dir(home()).creation_flags(CREATE_NO_WINDOW.0);
    c.stdin(Stdio::piped()).stdout(log).stderr(too).spawn().map_err(at("part"))
}
fn ended(c: &mut Child) -> bool {
    !matches!(c.try_wait(), Ok(None))
}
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
        (!self.joined && now >= Duration::from_secs(25)) || self.lost.is_some_and(|t| now - t > Duration::from_secs(40))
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

fn speak(card: &Card, stop: &Flag, alive: &Flag) -> Done {
    let firmware = home().join("firmware").to_string_lossy().into_owned();
    let mut how: Vec<&str> = card.profile.args.split(' ').collect();
    how.extend(["--firmware", &firmware]);
    let config = wlan::file();
    how.extend(["--sta-config", config.to_str().ok_or("station path")?]);
    let mut radio = part("winawdl_radio", &how).map_err(|_| "net")?;
    let begun = Instant::now();
    std::thread::sleep(Duration::from_millis(1000));
    let mut link = part("awdld", &["-c", "149", "-r"]);
    let mut heard = begun;
    let mut next_link = begun;
    let mut log = std::fs::File::open(home().join("winawdl_radio.log"));
    let mut station = Station::default();
    let mut tail = Vec::new();
    let mut end = Ok(());
    while !stop.is_up() {
        let now = begun.elapsed();
        let joined = station.joined;
        if let Ok(f) = &mut log {
            let _ = f.take(65536).read_to_end(&mut tail);
            if let Some(i) = tail.iter().rposition(|b| *b == b'\n') {
                for line in tail[..i].split(|b| *b == b'\n') {
                    station.line(line, now);
                }
                tail.drain(..=i);
            }
            if tail.len() > 65536 {
                tail.clear();
            }
        }
        if station.expired(now) || ended(&mut radio) {
            end = Err("net".into());
            break;
        }
        if !joined && station.joined {
            note("on net");
            let _ = wlan::clear();
        }
        if alive.is_up() {
            heard = Instant::now();
        }
        if heard.elapsed() > SILENT {
            break;
        }
        // A broken AirDrop link must not tear down a working station.
        if Instant::now() >= next_link && link.as_mut().map_or(true, ended) {
            link = part("awdld", &["-c", "149", "-r"]);
            next_link = Instant::now() + Duration::from_secs(5);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if let Ok(l) = &mut link {
        let _ = l.kill();
        let _ = l.wait();
    }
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
    let went = if !wlan::save(&card)? {
        Err("net".into())
    } else if stop.is_up() {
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

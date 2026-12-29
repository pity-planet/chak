//! What an administrator allows once, and how all of it goes away again.
use crate::card::{at, back, home, tool, Card, Done};
use std::path::Path;

const SIGNER: &str = "winairdrop-signing.cer";
/// What must lie beside this program for it to be set up.
const PARTS: &[&str] = &[
    "winawdl_radio.exe",
    "awdld.exe",
    "wintun.dll",
    r"tap\tapinstall.exe",
    r"tap\OemVista.inf",
    r"tap\tap0901.sys",
    r"tap\tap0901.cat",
    r"driver\winawdl_regproxy.inf",
    r"driver\winawdl_regproxy.dll",
    r"driver\winawdl_regproxy.cat",
];

fn copy(from: &Path, to: &Path) -> Done {
    std::fs::create_dir_all(to).map_err(at("folder"))?;
    for e in std::fs::read_dir(from).map_err(at("folder"))?.flatten() {
        let (a, b) = (e.path(), to.join(e.file_name()));
        if to == home()
            && ["key", "tap.txt"].iter().any(|n| e.file_name().eq_ignore_ascii_case(std::ffi::OsStr::new(n)))
        {
            continue;
        }
        if a.is_dir() {
            copy(&a, &b)?;
        } else {
            std::fs::copy(&a, &b).map_err(at("copy"))?;
        }
    }
    Ok(())
}
/// Whether Windows takes the driver as signed by somebody. The key that signed it was thrown away right after.
pub fn trust(on: bool) -> Done {
    let file = home().join("driver").join(SIGNER);
    let file = file.to_string_lossy().into_owned();
    let mut done = Ok(());
    for store in ["Root", "TrustedPublisher"] {
        let one = if on {
            tool("certutil.exe", &["-f", "-addstore", store, &file])
        } else {
            let print = std::fs::read_to_string(home().join("print.txt")).unwrap_or_default();
            if print.trim().len() != 40 {
                return Err("whom to trust no more is not known".into());
            }
            tool("certutil.exe", &["-delstore", store, print.trim()])
        };
        done = done.and(one.map(drop));
    }
    done
}
/// The names under which Windows keeps our driver.
pub fn forget_driver() {
    let Ok(all) = std::fs::read_dir(r"C:\Windows\INF") else { return };
    for e in all.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("oem") && name.ends_with(".inf")) {
            continue;
        }
        let Ok(b) = std::fs::read(e.path()) else { continue };
        let text = String::from_utf8_lossy(&b).replace('\0', "");
        if text.contains("winawdl_regproxy.cat") && text.contains("winairdrop project") {
            let _ = tool("pnputil.exe", &["/delete-driver", &name, "/uninstall", "/force"]);
        }
    }
}
fn task(name: &str, what: &str, begins: &str) -> Done {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><SecurityDescriptor>D:(A;;FA;;;BA)(A;;FA;;;SY)(A;;GRGX;;;IU)</SecurityDescriptor></RegistrationInfo>
<Triggers>{begins}</Triggers>
<Principals><Principal id="A"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><AllowHardTerminate>false</AllowHardTerminate><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings>
<Actions Context="A"><Exec><Command>"{}"</Command><Arguments>{what}</Arguments></Exec></Actions>
</Task>"#,
        home().join("chak-air.exe").display()
    );
    let file = home().join("task.xml");
    let wide: Vec<u8> = std::iter::once(0xfeff).chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    std::fs::write(&file, wide).map_err(at("task"))?;
    let done = tool("schtasks.exe", &["/create", "/f", "/tn", name, "/xml", &file.to_string_lossy()]);
    let _ = std::fs::remove_file(file);
    done.map(drop)
}
/// Match a present adapter by its driver and recorded instance, never by its editable name.
fn tap(remove: bool) -> Done {
    let script = r"
$ErrorActionPreference = 'Stop'
Set-Location 'C:\Program Files\Chak AirDrop'
function Get-ChakTapIds {
    $class = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}'
    Get-ItemProperty ($class + '\????') | Where-Object { $_.ComponentId -eq 'tap0901' -and $_.NetCfgInstanceId } |
        ForEach-Object { [guid]$_.NetCfgInstanceId }
}
function Find-ChakTap($ids) {
    Get-NetAdapter -IncludeHidden | Where-Object { $_.Status -ne 'Not Present' -and $ids -contains [guid]$_.InterfaceGuid }
}
$before = @(Get-ChakTapIds)
$adapter = $null
if (Test-Path tap.txt) {
    $id = [guid](Get-Content tap.txt -Raw).Trim()
    if ($before -contains $id) { $adapter = Find-ChakTap @($id) }
}
if ($remove) {
    if ($adapter) {
        if (!$adapter.PnPDeviceID) { throw 'missing device id' }
        & C:\Windows\System32\pnputil.exe /remove-device $adapter.PnPDeviceID
        if ($LASTEXITCODE) { exit 1 }
    }
    exit 0
}
if (!$adapter) {
    Push-Location tap
    & .\tapinstall.exe install OemVista.inf tap0901
    if ($LASTEXITCODE) { exit 1 }
    Pop-Location
    for ($i = 0; $i -lt 30; $i++) {
        $added = @(Get-ChakTapIds | Where-Object { $before -notcontains $_ })
        if ($added.Count -gt 1) { throw 'ambiguous TAP' }
        $adapter = Find-ChakTap $added
        if ($adapter) { break }
        Start-Sleep -Milliseconds 500
    }
    if (!$adapter) { throw 'missing TAP' }
    Set-Content tap.txt -Encoding Ascii -NoNewline -Value (([guid]$adapter.InterfaceGuid).ToString('B'))
}
if ($adapter.Name -ne 'Chak Wi-Fi') { Rename-NetAdapter -InputObject $adapter -NewName 'Chak Wi-Fi' }
Set-NetIPInterface -InterfaceIndex $adapter.ifIndex -AddressFamily IPv4 -Dhcp Enabled -ErrorAction SilentlyContinue
exit 0
";
    let mode = if remove { "$remove=$true" } else { "$remove=$false" };
    tool(
        r"WindowsPowerShell\v1.0\powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", &format!("{mode}\n{script}")],
    )
    .map(drop)
}
pub fn setup() -> Done {
    let own = std::env::current_exe().map_err(at("own"))?;
    let from = own.parent().ok_or("own")?.to_owned();
    if let Some(p) = PARTS.iter().find(|p| !from.join(p).is_file()) {
        return Err(format!("{p} is missing"));
    }
    Card::find()?;
    let to = home();
    let marker = to.join("tap.txt");
    let old =
        if marker.try_exists().map_err(at("tap"))? { Some(std::fs::read(&marker).map_err(at("tap"))?) } else { None };
    if from != to {
        if to.exists() {
            back()?;
            std::fs::remove_dir_all(&to).map_err(at("old"))?;
        }
        std::fs::create_dir_all(&to).map_err(at("folder"))?;
        if let Some(id) = old {
            std::fs::write(&marker, id).map_err(at("tap"))?;
        }
        copy(&from, &to)?;
    }
    let key = to.join("key");
    std::fs::create_dir_all(&key).map_err(at("key"))?;
    tool(
        "icacls.exe",
        &[&key.to_string_lossy(), "/inheritance:r", "/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F"],
    )?;
    // By its print the one that is trusted for a moment is found again.
    let cer = to.join("driver").join(SIGNER);
    let said = tool("certutil.exe", &["-dump", &cer.to_string_lossy()])?;
    let print = said
        .lines()
        .filter_map(|l| l.rsplit_once(": "))
        .map(|l| l.1.trim().replace(' ', ""))
        .rfind(|p| p.len() == 40 && p.chars().all(|c| c.is_ascii_hexdigit()));
    std::fs::write(to.join("print.txt"), print.ok_or("the certificate has no print")?).map_err(at("print"))?;
    forget_driver();
    let inf = to.join(r"driver\winawdl_regproxy.inf");
    let staged = trust(true).and_then(|()| tool("pnputil.exe", &["/add-driver", &inf.to_string_lossy()]));
    let gone = trust(false);
    staged.and(gone.map(|()| String::new()))?;
    wall();
    for (kind, port) in [("TCP", "localport=8771"), ("UDP", "localport=5353")] {
        let (name, kind) = (format!("name={WALL}"), format!("protocol={kind}"));
        let how = ["advfirewall", "firewall", "add", "rule", &name, "dir=in", "action=allow", "remoteip=fe80::/64"];
        tool("netsh.exe", &[&how[..], &[&kind, port]].concat())?;
    }
    task("Chak AirDrop", "run", "")?;
    // Whatever happens, a computer that starts has its network.
    task("Chak AirDrop back", "back", "<BootTrigger><Enabled>true</Enabled></BootTrigger>")?;
    tap(false)?;
    crate::card::note("off");
    Ok(())
}
const WALL: &str = "Chak AirDrop";
fn wall() {
    let _ = tool("netsh.exe", &["advfirewall", "firewall", "delete", "rule", &format!("name={WALL}")]);
}
pub fn remove() -> Done {
    back()?;
    tap(true)?;
    let _ = std::fs::remove_file(home().join("tap.txt"));
    forget_driver();
    let _ = trust(false);
    wall();
    for t in ["Chak AirDrop", "Chak AirDrop back"] {
        let _ = tool("schtasks.exe", &["/delete", "/f", "/tn", t]);
    }
    // This program itself lies there, so the rest goes when Windows starts again.
    for p in ["winawdl_radio.exe", "awdld.exe", "wintun.dll", "state.txt"] {
        let _ = std::fs::remove_file(home().join(p));
    }
    Ok(())
}

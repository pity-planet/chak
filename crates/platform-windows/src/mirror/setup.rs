//! Only fixed actions. Never pass a package name, URL or script from a webview to Windows.
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const APPLE: &str = r"
$ErrorActionPreference = 'Stop'
$p = Get-AppxPackage -Name AppleInc.AppleDevices
if (!$p) { exit 10 }
$app = (Get-AppxPackageManifest -Package $p.PackageFullName).Package.Applications.Application |
    Where-Object { $_.Executable -match '(^|\\)AppleDevices\.exe$' } | Select-Object -First 1
if (!$app -or !$app.Id) { exit 13 }
$exe = Join-Path $p.InstallLocation $app.Executable
if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { exit 13 }
if (Get-Process -Name AppleDevices -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) {
    $listeners = [Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties().GetActiveTcpListeners()
    if ($listeners | Where-Object { $_.Port -eq 27015 -and ($_.Address.Equals([Net.IPAddress]::Loopback) -or $_.Address.Equals([Net.IPAddress]::Any)) }) { exit 12 }
    exit 14
}
";

fn system_dir() -> Option<std::path::PathBuf> {
    let mut system = [0u16; 512];
    // SAFETY: the slice includes room for the terminating zero.
    let len = unsafe { GetSystemDirectoryW(Some(&mut system)) } as usize;
    if len == 0 || len >= system.len() {
        return None;
    }
    Some(std::path::PathBuf::from(String::from_utf16(&system[..len]).ok()?))
}

pub fn has_winget() -> bool {
    winget().is_some_and(|path| path.is_file())
}

fn winget() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\winget.exe"))
}

fn apple_command(launch: bool) -> Option<i32> {
    let exe = system_dir()?.join(r"WindowsPowerShell\v1.0\powershell.exe");
    let action = if launch {
        r"$folder = 'shell:AppsFolder\' + $p.PackageFamilyName + '!' + $app.Id
Start-Process -FilePath (Join-Path ([Environment]::GetFolderPath('Windows')) 'explorer.exe') -ArgumentList $folder
exit 11"
    } else {
        "exit 11"
    };
    let mut child = Command::new(exe)
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("{APPLE}{action}")])
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        if let Ok(Some(status)) = child.try_wait() {
            return status.code();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

fn status(code: Option<i32>) -> &'static str {
    match code {
        Some(10) => "missing",
        Some(11) => "closed",
        Some(12) => "running",
        Some(13) => "broken",
        Some(14) => "starting",
        _ => "unknown",
    }
}

pub fn apple() -> &'static str {
    status(apple_command(false))
}

pub fn start_apple() -> bool {
    matches!(apple_command(true), Some(11 | 12 | 14))
}

/// WinGet shows its own prompts. Absence of the alias and a failed install are different outcomes.
pub fn install_receiver() -> std::io::Result<bool> {
    let winget = winget().ok_or(std::io::ErrorKind::NotFound)?;
    let result = Command::new(winget)
        .args(["install", "--source", "winget", "--id", "leapbtw.uxplay", "--exact", "--interactive"])
        .creation_flags(windows::Win32::System::Threading::CREATE_NEW_CONSOLE.0)
        .status()?;
    Ok(result.success())
}

pub enum Product {
    Features,
    Installer,
    Apple,
    Hevc,
}

pub fn open(product: Product) -> bool {
    let url = match product {
        Product::Features => w!("ms-settings:optionalfeatures"),
        Product::Installer => w!("ms-windows-store://pdp/?ProductId=9NBLGGH4NNS1"),
        Product::Apple => w!("ms-windows-store://pdp/?ProductId=9NP83LWLPZ9K"),
        Product::Hevc => w!("ms-windows-store://pdp/?ProductId=9NMZLZ57R3T7"),
    };
    // SAFETY: only the fixed, terminated links above can reach the shell.
    unsafe { ShellExecuteW(None, w!("open"), url, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL).0 as isize > 32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_query_is_never_an_offer_to_install() {
        for code in [None, Some(0), Some(1), Some(-1)] {
            assert_eq!(status(code), "unknown");
        }
        assert_eq!(status(Some(10)), "missing");
        assert_eq!(status(Some(11)), "closed");
        assert_eq!(status(Some(12)), "running");
        assert_eq!(status(Some(13)), "broken");
        assert_eq!(status(Some(14)), "starting");
    }
}

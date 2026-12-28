# Backspace in the Explorer, with files made for it in a new folder. Keys are only pressed while the Explorer window of that
# folder is in front. What goes to the recycle bin is put back from there and checked. The app has to run already, built
# with `selftest`, started with OL_TEST_KEYS=1, and with "Backspace로 삭제" switched on. usage: backspace.ps1 <new folder>
param([Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class K {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern void keybd_event(byte v, byte s, uint f, UIntPtr e); }'
New-Item -ItemType Directory -Path $Folder | Out-Null
$Folder = (Resolve-Path $Folder).Path
1..18 | ForEach-Object { Set-Content (Join-Path $Folder "시험 $_.txt") "시험 $_" -Encoding utf8 }
$shell = New-Object -ComObject Shell.Application
function Get-View { $shell.Windows() | Where-Object { try { $_.Document.Folder.Self.Path -eq $Folder } catch { $false } } | Select-Object -First 1 }
Start-Process explorer.exe "`"$Folder`""
for ($i = 0; $i -lt 50 -and -not ($view = Get-View); $i++) { Start-Sleep -Milliseconds 200 }
$h = [IntPtr]$view.HWND
Start-Sleep -Milliseconds 800
function Send-Key([byte]$V) {
    if ([K]::GetForegroundWindow() -ne $h) { [K]::keybd_event(0, 0, 2, [UIntPtr]::Zero); $null = [K]::SetForegroundWindow($h); Start-Sleep -Milliseconds 300 }
    if ([K]::GetForegroundWindow() -ne $h) { throw 'the window of the test is not in front' }
    [K]::keybd_event($V, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40; [K]::keybd_event($V, 0, 2, [UIntPtr]::Zero)
}
function Select-Files([int[]]$Which) {
    $first = $true
    foreach ($n in $Which) { $view.Document.SelectItem($view.Document.Folder.ParseName("시험 $n.txt"), $(if ($first) { 1 + 4 + 8 + 16 } else { 1 })); $first = $false }
    $null = [K]::SetForegroundWindow($h); Start-Sleep -Milliseconds 900
}
function Test-Here([int]$N) { Test-Path (Join-Path $Folder "시험 $N.txt") }
function Write-Row([string]$What, [bool]$Ok) { "$(if ($Ok) { 'o' } else { 'X' }) $What" }
try {
    # The first look at a new window takes longer; until then the key keeps its own meaning.
    Select-Files 1; Start-Sleep -Milliseconds 1500; Send-Key 8; Start-Sleep -Milliseconds 1500
    Write-Row '파일 하나를 휴지통으로' (-not (Test-Here 1) -and (Test-Here 2))
    Select-Files 2, 3; Send-Key 8; Start-Sleep -Milliseconds 1800
    Write-Row '파일 두 개를 휴지통으로' (-not (Test-Here 2) -and -not (Test-Here 3) -and (Test-Here 4))
    # Again and again, at any moment of the time between two looks.
    $moved = 0; foreach ($n in 7..18) { Select-Files $n; Start-Sleep -Milliseconds (17 * ($n - 7)); Send-Key 8; Start-Sleep -Milliseconds 900; if (-not (Test-Here $n)) { $moved++ } }
    Write-Row "열두 번 눌러 $moved 번 옮김" ($moved -eq 12)
    Select-Files 4; Send-Key 0x71; Start-Sleep -Milliseconds 500; Send-Key 8; Start-Sleep -Milliseconds 1200
    Write-Row '이름을 바꾸는 중에는 글자만 지움' (Test-Here 4)
    Send-Key 0x1B; Start-Sleep -Milliseconds 400
    Select-Files 5; [K]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero); Send-Key 8; [K]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 1200
    Write-Row 'Ctrl과 함께 누르면 옮기지 않음' (Test-Here 5)
    # Nothing is chosen: the key keeps its own meaning and goes to the folder above.
    $view.Document.SelectItem($view.Document.Folder.ParseName('시험 6.txt'), 0); foreach ($i in $view.Document.SelectedItems()) { $view.Document.SelectItem($i, 0) }
    $null = [K]::SetForegroundWindow($h); Start-Sleep -Milliseconds 900
    if ($view.Document.SelectedItems().Count -eq 0) { Send-Key 8; Start-Sleep -Milliseconds 1500; Write-Row '고른 것이 없으면 원래대로 위 폴더로' ((Test-Here 6) -and -not (Get-View)) }
    # Only what came from this folder is looked at and put back.
    $bin = $shell.Namespace(10); $ours = @($bin.Items() | Where-Object { $_.ExtendedProperty('System.Recycle.DeletedFrom') -eq $Folder })
    Write-Row '열다섯 개가 휴지통에 있음' ($ours.Count -eq 15)
    foreach ($i in $ours) { $i.InvokeVerb('undelete') }
    Start-Sleep -Milliseconds 1500
    Write-Row '휴지통에서 모두 되돌림' ((Test-Here 1) -and (Test-Here 2) -and (Test-Here 3))
} finally {
    $shell.Windows() | Where-Object { $_.HWND -eq $h.ToInt64() } | ForEach-Object { $_.Quit() }
}

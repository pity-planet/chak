# Runs one of the tests that operate the real pages, with a store of its own. The app has to be built with the feature
# `selftest`. usage: run.ps1 <operating-layer.exe> <today|find|system|convert> <new folder for the results>
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][ValidateSet('today', 'find', 'system', 'convert')][string]$Test, [Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Path $Folder | Out-Null
$Folder = (Resolve-Path $Folder).Path
$env:OL_TEST_DATA = Join-Path $Folder 'data'
function Invoke-Part([string]$Name, [string[]]$More) {
    $out = Join-Path $Folder "$Name.json"
    $p = Start-Process -FilePath $Exe -ArgumentList (@('--demo', "--$Test-test", "`"$out`"", "`"$Folder`"") + $More) -PassThru -RedirectStandardError (Join-Path $Folder "$Name.err")
    if (-not $p.WaitForExit(420000)) { Stop-Process -Id $p.Id; "$Name : time is over"; return }
    $r = Get-Content $out -Raw -Encoding UTF8 | ConvertFrom-Json
    "$Name : passed $($r.passed), failed $($r.failed)"
    foreach ($x in $r.results) { if ($x.ok -ne $true) { "  X $($x.part) / $($x.what) : $(($x.detail | ConvertTo-Json -Compress -Depth 5) -replace '(.{260}).*', '$1')" } }
}
if ($Test -eq 'find') {
    $env:OL_FIND_HOME = Join-Path $Folder 'home'
    $env:OL_TEST_TRASH = Join-Path $Folder 'trash'
    New-Item -ItemType Directory -Path $env:OL_TEST_TRASH | Out-Null
    node (Join-Path $PSScriptRoot 'make-home.mjs') $env:OL_FIND_HOME
    Invoke-Part 'find' @()
} elseif ($Test -in 'system', 'convert') {
    $media = Join-Path $Folder 'media'
    & (Join-Path $PSScriptRoot 'make-media.ps1') $media | Out-Null
    $out = Join-Path $Folder "$Test.json"
    $p = Start-Process -FilePath $Exe -ArgumentList '--demo', "--$Test-test", "`"$out`"", "`"$media`"" -PassThru -RedirectStandardError (Join-Path $Folder "$Test.err")
    if (-not $p.WaitForExit(150000)) { Stop-Process -Id $p.Id; "$Test : time is over"; exit 1 }
    $r = Get-Content $out -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($Test -eq 'system') {
        "system : passed $($r.passed), failed $($r.failed)"
        foreach ($x in $r.results) { "  $(if ($x.ok) { 'o' } else { 'X' }) $($x.what) : $($x.detail | ConvertTo-Json -Compress -Depth 5)" }
    } else {
        foreach ($x in $r) { "  $($x.status) $($x.file) $($x.action.action) $($x.action.format)$($x.action.target) $($x.refused) $($x.error.message) -> $($x.made | ConvertTo-Json -Compress -Depth 5)" }
    }
} else {
    Invoke-Part 'first' @('first')
    Invoke-Part 'again' @('again')
}

param([string]$Parts, [string]$Target = 'target', [string]$Mirror)
$ErrorActionPreference = 'Stop'

function New-WindowsUpdate([string]$version, [string]$notes, [string]$name, [string]$sig) {
    if (!$sig) { throw 'Missing updater signature' }
    [ordered]@{
        version = $version
        notes = $notes
        pub_date = [DateTime]::UtcNow.ToString('o')
        platforms = @{ 'windows-x86_64' = @{
            signature = $sig
            url = "https://github.com/pity-planet/chak/releases/download/v$version-windows.1/$name"
        } }
    }
}

$root = (Get-Item "$PSScriptRoot\..").FullName
$Target = (New-Item -ItemType Directory -Force -Path $Target).FullName
function Test-TapPackage([string]$Dir) {
    foreach ($file in Get-ChildItem -LiteralPath $Dir -File -ErrorAction Stop) {
        if ($file.Extension -eq '.inf') {
            if (!(Select-String -LiteralPath $file.FullName -Pattern '^[^;]*NTamd64' -Quiet)) {
                throw "Missing NTamd64 in $file"
            }
        } elseif ($file.Extension -in '.sys','.exe') {
            $bytes = [IO.File]::ReadAllBytes($file.FullName)
            if ($bytes.Length -lt 64 -or [BitConverter]::ToUInt16($bytes,0) -ne 0x5a4d) { throw "Invalid TAP PE $file" }
            $offset = [BitConverter]::ToUInt32($bytes,60)
            if ($offset -lt 64 -or $offset -gt ($bytes.Length - 6) -or [BitConverter]::ToUInt32($bytes,$offset) -ne 0x4550) {
                throw "Invalid TAP PE $file"
            }
            $machine = [BitConverter]::ToUInt16($bytes,($offset + 4))
            if ($machine -ne 0x8664) { throw ("TAP {0} expected x64 0x8664, got 0x{1:X4}" -f $file,$machine) }
        }
    }
}
if ($Parts) {
    $Parts = (Get-Item $Parts).FullName
    Test-TapPackage "$Parts/tap"
}
if ($Mirror) { $Mirror = (Get-Item -LiteralPath $Mirror).FullName }
$previous = @{}
foreach ($key in 'CARGO_TARGET_DIR','CARGO_NET_OFFLINE','npm_config_offline','CI','RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','TAURI_SIGNING_PRIVATE_KEY') {
    $previous[$key] = [Environment]::GetEnvironmentVariable($key)
}
$env:CARGO_TARGET_DIR = $Target
$env:CARGO_NET_OFFLINE = 'true'
$env:npm_config_offline = 'true'
$env:CI = 'true'
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$rustHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { "$env:USERPROFILE\.rustup" }
$maps = [ordered]@{ cargo=$cargoHome; rustup=$rustHome; repo=$root; target=$Target }
$flags = foreach ($key in $maps.Keys) {
    $path = (Get-Item $maps[$key]).FullName
    "--remap-path-prefix=$path=/$key"
    "--remap-path-prefix=$($path.Replace('\','/'))=/$key"
}
$env:RUSTFLAGS = $flags -join ' '
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
$stage = $null
Push-Location $root
try {
    # The helper brings its C runtime along; a new computer may have none.
    $env:CARGO_ENCODED_RUSTFLAGS = (@($flags) + '-Ctarget-feature=+crt-static') -join [char]31
    cargo build --release -p chak-air
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    if ($LASTEXITCODE) { throw 'Helper build failed' }
    $hostDir = "$root\apps\desktop-host"
    $version = (Get-Content "$hostDir\tauri.conf.json" -Raw | ConvertFrom-Json).version
    $out = (New-Item -ItemType Directory -Force "$root\dist-win").FullName
    $stage = (New-Item -ItemType Directory "$Target\chak-stage").FullName
    $air = "$stage\airdrop"
    $options = @()
    $resources = @{}
    if ($Mirror) {
        # Only a separately reviewed portable distribution with its notices and corresponding source.
        $receiver = "$stage\mirror"
        foreach ($file in 'uxplay-windows.exe','LICENSE','NOTICE','SOURCE.zip') {
            if (!(Test-Path -LiteralPath "$Mirror\$file" -PathType Leaf)) { throw "Missing mirror/$file" }
        }
        $files = Get-ChildItem -LiteralPath $Mirror -Recurse -Force
        foreach ($item in $files) {
            if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
                $item.Name -match '(?i)AppleDevices|HEVCVideoExtension|\.(appx|msix)(bundle)?$') {
                throw "Unexpected mirror resource: $($item.Name)"
            }
        }
        Copy-Item -LiteralPath $Mirror -Destination $receiver -Recurse
        $resources["$receiver/"] = "mirror/"
    }
    if ($Parts) {
        $cards = Get-Content -Raw -Encoding UTF8 "$root/apps/air-helper/src/card.rs"
        $files = [regex]::Matches($cards, 'firmware:\s*"([^"]+\.ucode)"')
        if (!$files.Count) { throw "Missing card table" }
        foreach ($entry in $files) {
            $file = Join-Path "$Parts/firmware" $entry.Groups[1].Value
            if (!(Test-Path -LiteralPath $file -PathType Leaf) -or !(Get-Item -LiteralPath $file).Length) { throw "Missing $file" }
        }
        New-Item -ItemType Directory $air | Out-Null
        foreach ($item in 'winawdl_radio.exe','awdld.exe','wintun.dll','driver','firmware','tap','licenses') {
            Copy-Item -LiteralPath "$Parts\$item" -Destination $air -Recurse
        }
        foreach ($file in 'driver/winawdl_regproxy.inf','driver/winawdl_regproxy.cat',
            'driver/winawdl_regproxy.dll','driver/winairdrop-signing.cer','firmware/LICENCE.iwlwifi_firmware',
            'firmware/*.ucode','tap/OemVista.inf','tap/tap0901.cat','tap/tap0901.sys','tap/tapinstall.exe',
            'licenses/iwxradio-GPL-2.0.txt','licenses/tap-windows.txt','licenses/winawdl.txt','licenses/wintun.txt') {
            if (!(Test-Path "$air/$file" -PathType Leaf)) { throw "Missing $file" }
        }
        Test-TapPackage "$air/tap"
        Copy-Item "$Target\release\chak-air.exe" $air
        Copy-Item "$PSScriptRoot\NOTICE.txt","$PSScriptRoot\OWL-COPYING.txt" "$air\licenses"
        $resources["$air/"] = "airdrop/"
    }
    $signed = [bool]$env:TAURI_SIGNING_PRIVATE_KEY_PATH
    if ($resources.Count -or $signed) {
        $config = @{ bundle = @{} }
        if ($resources.Count) { $config.bundle.resources = $resources }
        if ($signed) {
            $config.bundle.createUpdaterArtifacts = $true
            # The CLI accepts a file path. Never expand the key into arguments or JSON.
            $env:TAURI_SIGNING_PRIVATE_KEY = $env:TAURI_SIGNING_PRIVATE_KEY_PATH
        }
        [IO.File]::WriteAllText("$stage\bundle.json", ($config | ConvertTo-Json -Depth 5))
        $options = @('--config', "$stage\bundle.json")
    }
    Set-Location $hostDir
    & "$root\apps\desktop-ui\node_modules\.bin\tauri.cmd" build --bundles nsis @options
    if ($LASTEXITCODE) { throw 'Tauri build failed' }

    if ($resources.Count -or $signed) {
        # The transient config contains local build paths and is never shipped.
        Remove-Item -LiteralPath "$stage\bundle.json"
        $manifest = [IO.File]::ReadAllText("$Target\release\nsis\x64\installer.nsi")
        foreach ($file in Get-ChildItem -LiteralPath $stage -Recurse -File) {
            $dest = $file.FullName.Substring($stage.Length + 1)
            if (!$manifest.Contains('/oname=' + $dest + '"')) { throw "Missing NSIS resource: $dest" }
        }
    }
    $setup = Get-Item "$Target\release\bundle\nsis\Chak_${version}_x64-setup.exe"
    $name = "Chak-$version-setup.exe"
    $notes = [IO.File]::ReadAllText("$PSScriptRoot\RELEASE.ko.md").Replace('<version>', $version)
    [IO.File]::WriteAllText("$stage\RELEASE.md", $notes)
    node "$PSScriptRoot\scan-win.cjs" "$Target\release\operating-layer.exe" `
        "$hostDir\icons\icon.ico" "$root\apps\desktop-ui\dist" $stage $setup.FullName
    if ($LASTEXITCODE) { throw 'Privacy scan failed' }
    Copy-Item $setup.FullName "$out\$name" -Force
    Copy-Item "$stage\RELEASE.md" $out -Force
    $hash = (Get-FileHash "$out\$name" -Algorithm SHA256).Hash
    "$hash  $name" | Set-Content "$out\$name.sha256" -Encoding ascii
    if ($signed) {
        $sig = [IO.File]::ReadAllText($setup.FullName + '.sig').Trim()
        $update = New-WindowsUpdate $version $notes $name $sig
        [IO.File]::WriteAllText("$out\$name.sig", $sig)
        [IO.File]::WriteAllText("$PSScriptRoot\update-windows.json", ($update | ConvertTo-Json -Depth 5))
    }
    Write-Output "$name $hash"
} finally {
    Pop-Location
    foreach ($key in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($key, $previous[$key], 'Process')
    }
    if ($stage -and $stage -eq "$Target\chak-stage") {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}

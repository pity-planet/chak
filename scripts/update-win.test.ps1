# Exercise the release metadata without running a build, accessing a key or contacting GitHub.
$ErrorActionPreference = 'Stop'
$errors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile("$PSScriptRoot\release-win.ps1", [ref]$null, [ref]$errors)
if ($errors) { throw $errors[0] }
$function = $ast.Find({ param($node)
    $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'New-WindowsUpdate'
}, $true)
. ([scriptblock]::Create($function.Extent.Text))
$sample = New-WindowsUpdate '1.2.3' 'test notes' 'Chak-1.2.3-setup.exe' 'test-signature'
$json = $sample | ConvertTo-Json -Depth 5 | ConvertFrom-Json
$asset = $json.platforms.'windows-x86_64'
if ($json.version -ne '1.2.3' -or $json.notes -ne 'test notes' -or !$json.pub_date -or
    $asset.signature -ne 'test-signature' -or
    $asset.url -ne 'https://github.com/pity-planet/chak/releases/download/v1.2.3-windows.1/Chak-1.2.3-setup.exe') {
    throw 'Unexpected Windows release metadata'
}
try {
    New-WindowsUpdate '1.2.3' 'notes' 'setup.exe' ''
    throw 'Accepted an unsigned release'
} catch {
    if ($_.Exception.Message -ne 'Missing updater signature') { throw }
}
Write-Output 'Windows update metadata OK'


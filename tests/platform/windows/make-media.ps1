# Pictures, a sound and a document made for the tests. usage: make-media.ps1 <new folder>
param([Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Path $Folder | Out-Null
$Folder = (Resolve-Path $Folder).Path
Add-Type -AssemblyName System.Drawing, System.IO.Compression, System.IO.Compression.FileSystem
function New-Picture([string]$Name, [int]$W, [int]$H, [string]$Text) {
    $b = New-Object System.Drawing.Bitmap $W, $H
    $g = [System.Drawing.Graphics]::FromImage($b); $g.Clear([System.Drawing.Color]::White); $g.TextRenderingHint = 'AntiAliasGridFit'
    if ($Text) { $g.DrawString($Text, (New-Object System.Drawing.Font 'Malgun Gothic', 44), [System.Drawing.Brushes]::Black, 40, 40) }
    else { for ($i = 0; $i -lt $W; $i += 20) { $g.FillRectangle((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(($i * 3) % 256, 90, 200 - $i % 200))), $i, 0, 20, $H) } }
    $b.Save((Join-Path $Folder $Name)); $g.Dispose(); $b.Dispose()
}
New-Picture '그림.png' 900 600 ''
New-Picture '글자.png' 1100 320 "한글 글자 인식 시험`n2026 Chak"
# Two seconds of a tone, 44100 Hz, 16 bits, one channel.
$n = 88200; $m = New-Object System.IO.MemoryStream; $w = New-Object System.IO.BinaryWriter $m
$w.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $w.Write([int](36 + $n * 2)); $w.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt ')); $w.Write(16); $w.Write([int16]1); $w.Write([int16]1); $w.Write(44100); $w.Write(88200); $w.Write([int16]2); $w.Write([int16]16); $w.Write([Text.Encoding]::ASCII.GetBytes('data')); $w.Write([int]($n * 2))
for ($i = 0; $i -lt $n; $i++) { $w.Write([int16](3000 * [Math]::Sin($i * 0.0627))) }
[System.IO.File]::WriteAllBytes((Join-Path $Folder '소리.wav'), $m.ToArray())
# The smallest document Word would open.
$zip = [System.IO.Compression.ZipFile]::Open((Join-Path $Folder '글.docx'), 'Create')
function Add-Part([string]$Name, [string]$Text) { $s = $zip.CreateEntry($Name).Open(); $b = [Text.Encoding]::UTF8.GetBytes($Text); $s.Write($b, 0, $b.Length); $s.Dispose() }
Add-Part '[Content_Types].xml' '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'
Add-Part '_rels/.rels' '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>'
Add-Part 'word/document.xml' '<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>시험용 문서입니다.</w:t></w:r></w:p></w:body></w:document>'
$zip.Dispose()
Get-ChildItem $Folder | ForEach-Object { "$($_.Name) $($_.Length)" }

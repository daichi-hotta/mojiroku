# Packs a finished Windows build as an MSIX for the Microsoft Store (ADR-0087).
#
#   powershell -File scripts/pack-msix.ps1 -Programs <folder with the four .exe files> -Out mojiroku.msix
#
# The package is not signed: the Store signs it.

param(
  [Parameter(Mandatory)] [string] $Programs,
  [Parameter(Mandatory)] [string] $Out
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot

# The Store refuses a version that starts with 0 and keeps the last number for itself: 0.13.0 is 1.13.0.0
# there, and 1.0.0 will be 2.0.0.0. So a later version always has the higher number.
$app = [version](Get-Content "$repo/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json).version
$version = "$($app.Major + 1).$($app.Minor).$($app.Build).0"

$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64" |
  Where-Object { Test-Path "$($_.FullName)\makeappx.exe" } |
  Sort-Object { [version]$_.Parent.Name } | Select-Object -Last 1
if (-not $sdk) { throw 'makeappx.exe is missing: install the Windows SDK' }

$stage = Join-Path ([IO.Path]::GetTempPath()) "mojiroku-msix-$PID"
New-Item -ItemType Directory "$stage/icons" -Force | Out-Null
try {
  foreach ($exe in 'mojiroku', 'mojiroku-llm', 'mojiroku-mcp', 'mojiroku-stt') {
    Copy-Item "$Programs/$exe.exe" $stage
  }
  Copy-Item "$repo/LICENSE", "$repo/NOTICE" $stage
  foreach ($icon in 'StoreLogo', 'Square44x44Logo', 'Square150x150Logo') {
    Copy-Item "$repo/src-tauri/icons/$icon.png" "$stage/icons"
  }
  $manifest = [IO.File]::ReadAllText("$repo/src-tauri/windows/AppxManifest.xml")
  [IO.File]::WriteAllText("$stage/AppxManifest.xml", $manifest.Replace('{Version}', $version))

  # The taskbar draws a plate in the colour of the system behind an icon, unless there is one of the right
  # size that is marked "unplated". icon.ico holds a PNG for every size, and resources.pri lists the marks.
  $ico = [IO.File]::ReadAllBytes("$repo/src-tauri/icons/icon.ico")
  for ($entry = 6; $entry -lt 6 + 16 * $ico[4]; $entry += 16) {
    $size = if ($ico[$entry]) { $ico[$entry] } else { 256 }
    $start = [BitConverter]::ToInt32($ico, $entry + 12)
    $png = $ico[$start..($start + [BitConverter]::ToInt32($ico, $entry + 8) - 1)]
    foreach ($mark in '', '_altform-unplated', '_altform-lightunplated') {
      [IO.File]::WriteAllBytes("$stage/icons/Square44x44Logo.targetsize-$size$mark.png", $png)
    }
  }
  $config = "$stage.xml"
  & "$($sdk.FullName)\makepri.exe" createconfig /cf $config /dq ja-JP /o
  if ($LASTEXITCODE -ne 0) { throw "makepri createconfig ended with $LASTEXITCODE" }
  & "$($sdk.FullName)\makepri.exe" new /pr $stage /cf $config /of "$stage/resources.pri" /o
  if ($LASTEXITCODE -ne 0) { throw "makepri new ended with $LASTEXITCODE" }

  & "$($sdk.FullName)\makeappx.exe" pack /o /d $stage /p $Out
  if ($LASTEXITCODE -ne 0) { throw "makeappx ended with $LASTEXITCODE" }
  "Packed $Out, version $version"
} finally {
  Remove-Item $stage, "$stage.xml" -Recurse -Force -ErrorAction SilentlyContinue
}

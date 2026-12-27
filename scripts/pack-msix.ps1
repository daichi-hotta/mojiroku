# Packs a finished Windows build as an MSIX for the Microsoft Store (ADR-0087).
#
#   powershell -File scripts/pack-msix.ps1 -Programs <folder with the four .exe files> -Out mojiroku.msix
#
# The package is not signed: the Store signs it. The defaults for the identity are placeholders for
# tests. The Store gives the real ones when the name of the app is reserved, and shows them in public.

param(
  [Parameter(Mandatory)] [string] $Programs,
  [Parameter(Mandatory)] [string] $Out,
  [string] $Name = 'mojiroku-test',
  [string] $Publisher = 'CN=mojiroku-test',
  [string] $PublisherDisplayName = 'mojiroku-test'
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot

# The Store refuses a version that starts with 0 and keeps the last number for itself: 0.13.0 is 1.13.0.0
# there, and 1.0.0 will be 2.0.0.0. So a later version always has the higher number.
$app = [version](Get-Content "$repo/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json).version
$version = "$($app.Major + 1).$($app.Minor).$($app.Build).0"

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
  $values = @{ Name = $Name; Publisher = $Publisher; PublisherDisplayName = $PublisherDisplayName; Version = $version }
  foreach ($key in $values.Keys) {
    $manifest = $manifest.Replace("{$key}", [Security.SecurityElement]::Escape($values[$key]))
  }
  [IO.File]::WriteAllText("$stage/AppxManifest.xml", $manifest)

  $makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
  if (-not $makeappx) { throw 'makeappx.exe is missing: install the Windows SDK' }
  & $makeappx.FullName pack /o /d $stage /p $Out
  if ($LASTEXITCODE -ne 0) { throw "makeappx ended with $LASTEXITCODE" }
  "Packed $Out, version $version"
} finally {
  Remove-Item $stage -Recurse -Force
}

# Installs the package from scripts/pack-msix.ps1 on a CI machine and starts what is in it (ADR-0087).
# Only for a machine that is thrown away: it trusts a new certificate for the whole computer.

param([Parameter(Mandatory)] [string] $Package)
$ErrorActionPreference = 'Stop'
# .NET does not follow Set-Location, so it would look for a relative path elsewhere.
$Package = (Resolve-Path $Package).ProviderPath
$installer = "$env:LOCALAPPDATA\com.daichihotta.mojiroku"
if (Test-Path $installer) { throw "$installer exists: the app would go on with the history of the installer" }
$data = "$env:USERPROFILE\mojiroku\com.daichihotta.mojiroku"
if (Test-Path $data) { throw "$data exists already" }

# Who the package says it is from.
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead($Package)
$reader = New-Object IO.StreamReader $zip.GetEntry('AppxManifest.xml').Open()
$identity = ([xml]$reader.ReadToEnd()).Package.Identity
$zip.Dispose()

# The Store signs the package. Here a certificate of this machine with the same name stands in.
$signed = Join-Path ([IO.Path]::GetTempPath()) 'mojiroku-signed.msix'
$cer = Join-Path ([IO.Path]::GetTempPath()) 'mojiroku-test.cer'
Copy-Item $Package $signed -Force
$cert = New-SelfSignedCertificate -Type Custom -Subject $identity.Publisher -KeyUsage DigitalSignature `
  -CertStoreLocation Cert:\CurrentUser\My -TextExtension '2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}'
Export-Certificate -Cert $cert -FilePath $cer | Out-Null
Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" |
  Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
& $signtool.FullName sign /fd SHA256 /sha1 $cert.Thumbprint $signed
if ($LASTEXITCODE -ne 0) { throw "signtool ended with $LASTEXITCODE" }
Add-AppxPackage $signed
$family = (Get-AppxPackage $identity.Name).PackageFamilyName
$private = "$env:LOCALAPPDATA\Packages\$family\LocalCache\Local\com.daichihotta.mojiroku"

# As the start menu does it.
Start-Process "shell:AppsFolder\$family!App"
Start-Sleep -Seconds 30
$app = Get-Process mojiroku
"Window: '$($app.MainWindowTitle)', from $($app.Path)"
if ($app.MainWindowHandle -eq 0) { throw 'The app shows no window' }
if ($app.Path -notlike '*\WindowsApps\*') { throw 'This is not the app of the package' }
"Kept: $((Get-ChildItem $data).Name -join ', ')"
# Without models only the web view writes there, so the folder may be missing.
if (Test-Path $private) { "Goes with the app: $((Get-ChildItem $private).Name -join ', ')" }
if (-not (Test-Path "$data\mojiroku.db")) { throw "The app has no database in $data" }

# Claude starts the server through the alias, from outside of the package. It has to find the same history.
$start = New-Object Diagnostics.ProcessStartInfo "$env:LOCALAPPDATA\Microsoft\WindowsApps\mojiroku-mcp.exe"
$start.UseShellExecute = $false
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$mcp = [Diagnostics.Process]::Start($start)
function Ask([string] $message) {
  $mcp.StandardInput.WriteLine($message)
  $mcp.StandardInput.Flush()
}
function Answer {
  $line = $mcp.StandardOutput.ReadLineAsync()
  if (-not $line.Wait(20000)) { throw 'mojiroku-mcp does not answer' }
  Write-Host $line.Result
  $line.Result | ConvertFrom-Json
}
Ask '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"ci","version":"1"}}}'
if (-not (Answer).result.serverInfo) { throw 'mojiroku-mcp did not start a session' }
Ask '{"jsonrpc":"2.0","method":"notifications/initialized"}'
Ask '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_recent_meetings","arguments":{}}}'
$answer = (Answer).result
if (-not $answer -or $answer.isError) { throw 'mojiroku-mcp cannot read the history' }
$mcp.StandardInput.Close()
if (-not $mcp.WaitForExit(10000)) { $mcp.Kill() }

Stop-Process $app
Start-Sleep -Seconds 3
Get-AppxPackage $identity.Name | Remove-AppxPackage
if (-not (Test-Path "$data\mojiroku.db")) { throw 'The history went with the app' }
if (Test-Path $private) { throw 'Windows kept the folder of the package' }
'The app is gone, the history is still there'

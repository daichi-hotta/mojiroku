# Installs the package from scripts/pack-msix.ps1 on a CI machine and starts what is in it (ADR-0087).
# Only for a machine that is thrown away: it trusts a new certificate for the whole computer.

param([Parameter(Mandatory)] [string] $Package)
$ErrorActionPreference = 'Stop'
$data = "$env:LOCALAPPDATA\com.daichihotta.mojiroku"
if (Test-Path $data) { throw "$data exists: the app would use that folder and not the one of the package" }

# The Store signs the package. Here a certificate with the placeholder of pack-msix.ps1 stands in.
$signed = Join-Path ([IO.Path]::GetTempPath()) 'mojiroku-signed.msix'
$cer = Join-Path ([IO.Path]::GetTempPath()) 'mojiroku-test.cer'
Copy-Item $Package $signed -Force
$cert = New-SelfSignedCertificate -Type Custom -Subject 'CN=mojiroku-test' -KeyUsage DigitalSignature `
  -CertStoreLocation Cert:\CurrentUser\My -TextExtension '2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}'
Export-Certificate -Cert $cert -FilePath $cer | Out-Null
Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" |
  Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
& $signtool.FullName sign /fd SHA256 /sha1 $cert.Thumbprint $signed
if ($LASTEXITCODE -ne 0) { throw "signtool ended with $LASTEXITCODE" }
Add-AppxPackage $signed
$family = (Get-AppxPackage mojiroku-test).PackageFamilyName
$private = "$env:LOCALAPPDATA\Packages\$family\LocalCache\Local\com.daichihotta.mojiroku"

# As the start menu does it.
Start-Process "shell:AppsFolder\$family!App"
Start-Sleep -Seconds 30
$app = Get-Process mojiroku
"Window: '$($app.MainWindowTitle)', from $($app.Path)"
if ($app.MainWindowHandle -eq 0) { throw 'The app shows no window' }
if ($app.Path -notlike '*\WindowsApps\*') { throw 'This is not the app of the package' }
Get-ChildItem $private | Format-Table Name, Length
if (-not (Test-Path "$private\mojiroku.db")) { throw 'The app has no database in the folder of the package' }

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
Get-AppxPackage mojiroku-test | Remove-AppxPackage
"Data after the removal: $(Test-Path $private)"

# Installiert eine Kopie des Store-Pakets mit einem Wegwerf-Zertifikat und startet sie (ADR-0054).
# Nur für Wegwerf-Rechner wie GitHub-Runner: Das Zertifikat gilt danach auf dem ganzen Rechner.
param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = "Stop"
$work = Join-Path $env:RUNNER_TEMP "store"
New-Item -ItemType Directory -Force $work | Out-Null
$copy = Join-Path $work "test.msix"
Copy-Item $Package $copy

Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path $copy))
$reader = [IO.StreamReader]::new($zip.GetEntry("AppxManifest.xml").Open())
$identity = ([xml]$reader.ReadToEnd()).Package.Identity
$reader.Dispose(); $zip.Dispose()

$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $identity.Publisher -CertStoreLocation Cert:\CurrentUser\My
Export-Certificate -Cert $cert -FilePath "$work\test.cer" | Out-Null
Import-Certificate "$work\test.cer" -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
$signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\10.*\x64\signtool.exe" | Sort-Object FullName | Select-Object -Last 1
& $signtool.FullName sign /fd SHA256 /sha1 $cert.Thumbprint $copy
if ($LASTEXITCODE) { throw "Signieren des Testpakets fehlgeschlagen" }

Add-AppxPackage $copy
$installed = Get-AppxPackage $identity.Name
if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer; Start-Sleep 5 }
Start-Process "shell:AppsFolder\$($installed.PackageFamilyName)!App"
Start-Sleep 15
$running = Get-Process devwerft -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$($installed.InstallLocation)*" }
if (-not $running) { throw "DEVwerft läuft nach dem Start aus dem Paket nicht" }
if (-not $running.MainWindowHandle) { throw "DEVwerft läuft, zeigt aber kein Fenster" }
Write-Host "DEVwerft $($identity.Version) läuft aus dem Store-Paket."
$running | Stop-Process

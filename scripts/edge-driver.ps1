# Legt den Treiber bereit, mit dem `npm run e2e` die App unter Windows bedient (ADR-0106).
# Er muss zur installierten Fassung von WebView2 passen. Die auf GitHub-Runnern vorinstallierte
# passt oft nicht, weil sie zu Edge gehört und nicht zu WebView2.
param([Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference = "Stop"
$client = "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
$version = "HKLM:\SOFTWARE\WOW6432Node\$client", "HKCU:\Software\$client" |
  ForEach-Object { (Get-ItemProperty $_ -ErrorAction SilentlyContinue).pv } |
  Where-Object { $_ -and $_ -ne "0.0.0.0" } | Select-Object -First 1
if (-not $version) { throw "WebView2 ist nicht installiert" }

New-Item -ItemType Directory -Force $Folder | Out-Null
$zip = Join-Path $Folder "treiber.zip"
Invoke-WebRequest "https://msedgedriver.microsoft.com/$version/edgedriver_win64.zip" -OutFile $zip -MaximumRetryCount 5 -RetryIntervalSec 5
Expand-Archive $zip $Folder -Force
$driver = Join-Path (Resolve-Path $Folder) "msedgedriver.exe"
$signature = Get-AuthenticodeSignature $driver
if ($signature.Status -ne "Valid" -or $signature.SignerCertificate.Subject -notmatch "O=Microsoft Corporation") {
  throw "Der Treiber ist nicht von Microsoft unterschrieben: $($signature.Status)"
}
Write-Host "Treiber für WebView2 ${version}: $driver"
if ($env:GITHUB_ENV) { "DEVWERFT_EDGE_DRIVER=$driver" >> $env:GITHUB_ENV }

# Als Administrator, wie auf GitHub-Runnern, überhört WebView2 die Umgebungsvariable, über die der
# Treiber den Anschluss zum Steuern öffnet. Dann gilt nur diese Richtlinie. Sie bliebe auf dem
# Rechner, deshalb nur auf Wegwerf-Rechnern.
$user = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if ($user.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
  if (-not $env:GITHUB_ACTIONS) { throw "Bitte in einer Konsole ohne Administratorrechte ausführen" }
  $policy = "HKLM:\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments"
  New-Item $policy -Force | Out-Null
  Set-ItemProperty $policy "devwerft.exe" "--remote-debugging-port=0 --disable-background-timer-throttling --disable-backgrounding-occluded-windows"
}

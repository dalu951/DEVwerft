$app = (Resolve-Path target/debug/devwerft.exe).Path
function Look($name) {
  Write-Host "=== $name"
  Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' or Name='devwerft.exe'" | Where-Object { $_.CommandLine -notmatch '--type=' } | ForEach-Object { Write-Host $_.ProcessId $_.ParentProcessId $_.CommandLine }
  Get-ChildItem C:\Users\runneradmin\AppData\Local, $env:RUNNER_TEMP -Recurse -Filter DevToolsActivePort -ErrorAction SilentlyContinue | ForEach-Object { Write-Host $_.FullName; Get-Content $_.FullName }
  Get-NetTCPConnection -State Listen | Where-Object LocalPort -in 9333,9334 | Out-String | Write-Host
  Get-Process devwerft,msedgewebview2 -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Sleep 2
}
whoami /groups | Select-String "Mandatory|Administrators"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9333"
$env:WEBVIEW2_USER_DATA_FOLDER = "$env:RUNNER_TEMP\udf1"
Start-Process $app; Start-Sleep 12; Look "direkt mit Umgebung"
runas /trustlevel:0x20000 "$app"; Start-Sleep 12; Look "runas basic"
Remove-Item env:WEBVIEW2_*
$k = "HKCU:\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments"
New-Item $k -Force | Out-Null; Set-ItemProperty $k "devwerft.exe" "--remote-debugging-port=9334"
Start-Process $app; Start-Sleep 12; Look "Registry HKCU"
$k = "HKLM:\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments"
New-Item $k -Force | Out-Null; Set-ItemProperty $k "devwerft.exe" "--remote-debugging-port=9334"
Start-Process $app; Start-Sleep 12; Look "Registry HKLM"
exit 0

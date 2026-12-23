$ErrorActionPreference = "Stop"
$here = $PSScriptRoot
$project = Join-Path $env:USERPROFILE "probe-projekt"; New-Item -ItemType Directory -Force $project | Out-Null
git -C $project init -q
npm install -g --no-audit --no-fund @anthropic-ai/claude-code | Out-Host
Write-Host "claude: $(claude --version)"
$node = Start-Process node -ArgumentList "`"$here\modell.mjs`"", 8123, "`"$project\hallo.txt`"", "`"$env:RUNNER_TEMP\modell.log`"" -PassThru -WindowStyle Hidden
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Threading; using System.Drawing;
public static class Watch {
  delegate bool Cb(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Cb c, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  public static List<string> Seen = new List<string>(); static HashSet<IntPtr> known = new HashSet<IntPtr>();
  public static volatile bool Stop;
  static void Look(bool report) {
    EnumWindows((h, l) => { if (!IsWindowVisible(h)) return true;
      var c = new StringBuilder(200); GetClassName(h, c, 200); var n = c.ToString();
      if (n != "ConsoleWindowClass" && !n.StartsWith("CASCADIA")) return true;
      if (known.Add(h) && report) { var t = new StringBuilder(300); GetWindowText(h, t, 300); lock (Seen) Seen.Add(n + " | " + t); }
      return true; }, IntPtr.Zero);
  }
  public static void Start() { Look(false); new Thread(() => { while (!Stop) { Look(true); Thread.Sleep(5); } }) { IsBackground = true }.Start(); }
}
"@ -ReferencedAssemblies System.Drawing, System.Collections, System.Threading.Thread, System.Drawing.Primitives, System.Runtime.InteropServices
[Watch]::Start()
Start-Process "target\release\devwerft.exe"
node "$here\probe.mjs" $project 8123
[Watch]::Stop = $true
Write-Host "FENSTER: $([Watch]::Seen.Count)"
[Watch]::Seen | Group-Object | ForEach-Object { Write-Host "FENSTER $($_.Count)x $($_.Name)" }
Write-Host "DATEI: $(Test-Path "$project\hallo.txt")"
Get-Process devwerft -ErrorAction SilentlyContinue | Stop-Process
Stop-Process -Id $node.Id
exit 0

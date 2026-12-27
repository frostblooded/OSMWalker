# Drives one normal-mode app session. The window opens on the desktop this runs on:
# the visible one, or the hidden one inside hidden.ps1.
#
# Usage (from the repo root):
#   powershell -NoProfile -ExecutionPolicy Bypass -File .claude\skills\verify-osm-walker\scripts\hidden.ps1 `
#     -Log target\verify\<run>\session.log `
#     -Cmd "powershell -NoProfile -ExecutionPolicy Bypass -File .claude\skills\verify-osm-walker\scripts\session.ps1 -Out target\verify\<run> -Steps `"click:path;files`""
#
# The steps start once the app has printed `map opened`: until then it takes no input.
# Steps, separated by ';': wait:<seconds>
#   click:<name in $places below> or click:<x>,<y> (logical pixels in the 800x600 window, at any display scale)
#   files (prints settings.json, debug_config.json and save.json from -Out)
# It posts no keys and kills the app at the end, so nothing is saved then: the window tests do those.
# No screenshot step: PrintWindow returns black for the OpenGL window on a hidden desktop. Pixel
# evidence comes from smoke and bench mode, which save PNGs from the GPU themselves.
# The app runs with -Out as its working directory, so settings.json, debug_config.json and save.json land there
# and the repo's own copies are untouched. It kills only the process it started, and exits 1 if
# the app died before the steps finished.
param([Parameter(Mandatory)][string]$Out, [Parameter(Mandatory)][string]$Steps,
      [string]$Exe = "target\debug\osm_walker.exe")

$ErrorActionPreference = "Stop"
# The same places as in tests/live.rs. show is the first switch of the Graph, Tiles and Areas pages.
$places = @{
    path = "656,36"; follow = "616,36"; goal = "300,28"; map = "400,300"
    debug = "766,16"; close = "762,118"; show = "638,198"
    graph = "537,156"; pathfind = "604,156"; tiles = "672,156"; areas = "739,156"
}
$Out = [IO.Path]::GetFullPath($Out)
$Exe = [IO.Path]::GetFullPath($Exe)
New-Item -ItemType Directory -Force $Out | Out-Null
# The app reads tiles from cache/tiles under its working directory; share the repo's cache.
$repoCache = [IO.Path]::GetFullPath("cache")
if ((Test-Path $repoCache) -and -not (Test-Path "$Out\cache")) {
    New-Item -ItemType Junction -Path "$Out\cache" -Target $repoCache | Out-Null
}

Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W {
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  public static IntPtr Find(uint pid) {
    IntPtr r = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      var t = new System.Text.StringBuilder(64); GetWindowText(h, t, 64);
      if (p == pid && t.ToString() == "OSM Walker") { r = h; return false; } return true; }, IntPtr.Zero);
    return r;
  }
  public static void Click(IntPtr h, int x, int y) {
    // From a DPI unaware thread (-1) Windows scales the logical x,y to the app's real pixels.
    SetThreadDpiAwarenessContext((IntPtr)(-1));
    IntPtr l = (IntPtr)((y << 16) | x);
    PostMessage(h, 0x200, IntPtr.Zero, l); System.Threading.Thread.Sleep(200);
    PostMessage(h, 0x201, (IntPtr)1, l); System.Threading.Thread.Sleep(200);
    PostMessage(h, 0x202, IntPtr.Zero, l); System.Threading.Thread.Sleep(500);
  }
}
"@

$env:OSM_WALKER_SMOKE_SCREENSHOT = $null
$env:OSM_WALKER_BENCH = $null
$log = "$Out\app.log"
$proc = Start-Process -FilePath $Exe -WorkingDirectory $Out -PassThru -RedirectStandardError $log
Write-Output "started pid $($proc.Id)"
$code = 0
try {
    $hwnd = [IntPtr]::Zero
    foreach ($i in 1..50) {
        $hwnd = [W]::Find([uint32]$proc.Id)
        if ($hwnd -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 200
    }
    if ($hwnd -eq [IntPtr]::Zero) { throw "no OSM Walker window for pid $($proc.Id)" }
    $deadline = (Get-Date).AddSeconds(120)
    while (-not (Select-String -Path $log -Pattern "^map opened" -Quiet)) {
        if ($proc.HasExited) { throw "app exited with $($proc.ExitCode) before the map opened" }
        if ((Get-Date) -gt $deadline) { throw "the map did not open within 120 s" }
        Start-Sleep -Milliseconds 100
    }
    Write-Output "map opened"
    foreach ($step in $Steps -split ";") {
        $kind, $arg = $step.Trim() -split ":", 2
        if ($proc.HasExited) { throw "app exited with $($proc.ExitCode) before step '$step'" }
        switch ($kind) {
            "wait" { Start-Sleep -Seconds ([double]$arg) }
            "click" {
                $at = if ($places[$arg]) { $places[$arg] } else { $arg }
                if ($at -notmatch '^\d+,\d+$') { throw "no place '$arg'; there are: $($places.Keys -join ', ')" }
                $x, $y = $at -split ","
                [W]::Click($hwnd, [int]$x, [int]$y)
                Write-Output "clicked $arg ($at)"
            }
            "files" {
                foreach ($f in "settings.json", "debug_config.json", "save.json") {
                    $p = Join-Path $Out $f
                    if (Test-Path $p) { Write-Output "--- $f"; Get-Content $p } else { Write-Output "--- $f (absent)" }
                }
            }
            default { throw "unknown step '$step'" }
        }
    }
    if ($proc.HasExited) { throw "app exited with $($proc.ExitCode)" }
    Write-Output "app still running after all steps"
} catch {
    Write-Output "FAILED: $_"
    $code = 1
} finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
    Write-Output "stopped pid $($proc.Id)"
    # rmdir drops only the junction, never the repo cache it points at.
    if (Test-Path "$Out\cache") { cmd /c rmdir "$Out\cache" }
}
exit $code

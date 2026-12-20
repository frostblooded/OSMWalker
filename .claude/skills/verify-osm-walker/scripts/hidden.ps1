# Runs a command on a separate, invisible Windows desktop so its windows never show or take focus.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File hidden.ps1 -Cmd "<cmd.exe command>" -Log <file> [-Cwd <dir>]
# Prints the log and exits with the command's exit code.
param([Parameter(Mandatory)][string]$Cmd, [Parameter(Mandatory)][string]$Log, [string]$Cwd = (Get-Location).Path)

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class HiddenDesk {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct SI { public int cb; public string r; public string desk; public string title;
    public int x, y, w, h, cx, cy, fill, flags; public short show, r2; public IntPtr r3, i, o, e; }
  [StructLayout(LayoutKind.Sequential)]
  public struct PI { public IntPtr proc, thread; public int pid, tid; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  public static extern IntPtr CreateDesktopW(string name, IntPtr d, IntPtr m, int f, uint access, IntPtr sa);
  [DllImport("user32.dll")] public static extern bool CloseDesktop(IntPtr h);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  public static extern bool CreateProcessW(string app, string cmd, IntPtr pa, IntPtr ta, bool inherit,
    uint flags, IntPtr env, string cwd, ref SI si, out PI pi);
  [DllImport("kernel32.dll")] public static extern uint WaitForSingleObject(IntPtr h, uint ms);
  [DllImport("kernel32.dll")] public static extern bool GetExitCodeProcess(IntPtr h, out uint code);
  public static int Run(string desk, string cmd, string cwd) {
    IntPtr d = CreateDesktopW(desk, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000u, IntPtr.Zero);
    if (d == IntPtr.Zero) throw new Exception("CreateDesktop failed " + Marshal.GetLastWin32Error());
    SI si = new SI(); si.cb = Marshal.SizeOf(typeof(SI)); si.desk = desk;
    PI pi;
    // CREATE_NO_WINDOW: no console window either
    if (!CreateProcessW(null, cmd, IntPtr.Zero, IntPtr.Zero, false, 0x08000000u, IntPtr.Zero, cwd, ref si, out pi))
      throw new Exception("CreateProcess failed " + Marshal.GetLastWin32Error());
    WaitForSingleObject(pi.proc, 0xFFFFFFFFu);
    uint code; GetExitCodeProcess(pi.proc, out code);
    CloseDesktop(d);
    return (int)code;
  }
}
"@

$Log = [IO.Path]::GetFullPath($Log)
New-Item -ItemType Directory -Force (Split-Path $Log) | Out-Null
$full = "cmd.exe /c `"$Cmd > `"$Log`" 2>&1`""
$code = [HiddenDesk]::Run("osm-walker-verify", $full, $Cwd)
Get-Content $Log
exit $code

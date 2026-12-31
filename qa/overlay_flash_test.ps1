# Overlay flash QA: as soon as the overlay is visible it must already be above the
# taskbar, and it must stay above it (no over/under blinking while it is open).
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Collections.Generic;
public class WF {
  public delegate bool Cb(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(Cb cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint flags);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  public static IntPtr Overlay(uint target) {
    IntPtr best = IntPtr.Zero; long bestArea = 0; bool bestVis = false;
    EnumWindows((h, l) => {
      uint pid; GetWindowThreadProcessId(h, out pid);
      if (pid != target) return true;
      RECT r; if (!GetWindowRect(h, out r)) return true;
      // Ignore the tiny always-there helper window: the overlay is the big one.
      if ((r.R - r.L) < 200 || (r.B - r.T) < 200) return true;
      long area = (long)(r.R - r.L) * (r.B - r.T);
      bool vis = IsWindowVisible(h);
      if (vis && !bestVis) { best = h; bestArea = area; bestVis = true; }
      else if (vis == bestVis && area > bestArea) { best = h; bestArea = area; bestVis = vis; }
      return true;
    }, IntPtr.Zero);
    return best;
  }
}
"@

Get-Process yoink -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 400
$p = Start-Process -FilePath "$PSScriptRoot\..\target\release\yoink.exe" -ArgumentList "--capture" -PassThru

$seen = 0; $trayOver = 0; $probeOver = 0; $fail = 0; $idx = 0; $badIdx = @()
$deadline = (Get-Date).AddSeconds(3)
while ((Get-Date) -lt $deadline) {
  $idx = $idx + 1
  $ov = [WF]::Overlay([uint32]$p.Id)
  if ($ov -ne [IntPtr]::Zero -and [WF]::IsWindowVisible($ov)) {
    $seen++
    foreach ($pt in @(@(640, 795), @(60, 790))) {
      $q = New-Object WF+POINT; $q.X = $pt[0]; $q.Y = $pt[1]
      $hit = [WF]::GetAncestor([WF]::WindowFromPoint($q), 2)
      if ($hit -ne $ov) {
        $badIdx += $idx
        if ($idx -le 12) { $tw = [WF]::FindWindowW("Shell_TrayWnd", $null); $r = New-Object WF+RECT; [void][WF]::GetWindowRect($ov, [ref]$r); "  tick $idx hit=$hit ov=$ov rect=($($r.L),$($r.T)) $($r.R-$r.L)x$($r.B-$r.T)" }
        $trayOver++
      } else { $probeOver++ }
    }
  }
  Start-Sleep -Milliseconds 15
}
"FLASH bad sample ticks: " + ($badIdx -join ",")
"FLASH samples=$seen taskbar_on_top=$trayOver overlay_on_top=$probeOver"
if ($seen -lt 10) { "FLASH_FAIL overlay never became visible"; $fail++ }
if ($trayOver -gt 0) { "FLASH_FAIL taskbar covered the overlay in $trayOver samples"; $fail++ }

Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 400
foreach ($q in Get-Process yoink -ErrorAction SilentlyContinue) { Stop-Process -Id $q.Id -Force -ErrorAction SilentlyContinue }
"remaining yoink processes: " + ((Get-Process yoink -ErrorAction SilentlyContinue | Measure-Object).Count)
if ($fail -eq 0) { "FLASH_TEST PASS" } else { "FLASH_TEST FAIL ($fail)"; exit 1 }

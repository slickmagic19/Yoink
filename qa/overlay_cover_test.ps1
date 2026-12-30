# Overlay coverage QA: the capture overlay must cover every pixel of the screen.
# Verifies the overlay window's client area starts at the screen origin and that
# the top pixel row is painted (no uncovered bright line).
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Collections.Generic;
public class WC {
  public delegate bool Cb(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(Cb cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint flags);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  public static List<IntPtr> ForPid(uint target) {
    var list = new List<IntPtr>();
    EnumWindows((h, l) => { uint pid; GetWindowThreadProcessId(h, out pid); if (pid == target && IsWindowVisible(h)) list.Add(h); return true; }, IntPtr.Zero);
    return list;
  }
}
"@

Get-Process yoink -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 400
$p = Start-Process -FilePath "$PSScriptRoot\..\target\release\yoink.exe" -ArgumentList "--capture" -PassThru
Start-Sleep -Seconds 3

$fail = 0
$overlay = $null
foreach ($h in [WC]::ForPid([uint32]$p.Id)) {
  $cr = New-Object WC+RECT; [void][WC]::GetClientRect($h, [ref]$cr)
  $cw = $cr.R - $cr.L; $ch = $cr.B - $cr.T
  if ($cw -gt 100 -and $ch -gt 100) { $overlay = $h }
}
if (-not $overlay) { "COVER_FAIL no overlay window"; $fail++ }
else {
  $wr = New-Object WC+RECT; [void][WC]::GetWindowRect($overlay, [ref]$wr)
  $cr = New-Object WC+RECT; [void][WC]::GetClientRect($overlay, [ref]$cr)
  $pt = New-Object WC+POINT; [void][WC]::ClientToScreen($overlay, [ref]$pt)
  $cw = $cr.R - $cr.L; $ch = $cr.B - $cr.T
  "COVER overlay outer=($($wr.L),$($wr.T)) $($wr.R-$wr.L)x$($wr.B-$wr.T) client_origin=($($pt.X),$($pt.Y)) client=${cw}x${ch}"
  if ($pt.X -ne 0 -or $pt.Y -ne 0) { "COVER_FAIL client area does not start at screen origin"; $fail++ }
  if ($cw -lt 1280 -or $ch -lt 800) { "COVER_FAIL client area smaller than the screen"; $fail++ }
  if ($wr.L -gt 0 -or $wr.T -gt 0) { "COVER_FAIL window rect does not start at screen origin"; $fail++ }

  $bmp = New-Object System.Drawing.Bitmap 1280, 800
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen(0, 0, 0, 0, $bmp.Size)
  $g.Dispose()
  $bmp.Save((Join-Path $PSScriptRoot "renders\overlay_cover.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  foreach ($x in 3, 320, 640, 960, 1276) {
    foreach ($y in 0, 1) {
      $c = $bmp.GetPixel($x, $y)
      if ($c.R -gt 90 -or $c.G -gt 90 -or $c.B -gt 90) { "COVER_FAIL uncovered pixel at ($x,$y) = $($c.R),$($c.G),$($c.B)"; $fail++ }
    }
  }
  $bmp.Dispose()

  # The overlay must sit above the taskbar (Shell_TrayWnd is topmost too), so a
  # point over the taskbar must resolve to the overlay window, not the shell.
  foreach ($pt in @(@(640, 795), @(60, 790), @(1200, 780))) {
    $q = New-Object WC+POINT; $q.X = $pt[0]; $q.Y = $pt[1]
    $hit = [WC]::GetAncestor([WC]::WindowFromPoint($q), 2)
    if ($hit -ne $overlay) { "COVER_FAIL ($($pt[0]),$($pt[1])) resolves to hwnd $hit, not the overlay (taskbar is on top)"; $fail++ }
  }
}

Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500
foreach ($q in Get-Process yoink -ErrorAction SilentlyContinue) { Stop-Process -Id $q.Id -Force -ErrorAction SilentlyContinue }
"remaining yoink processes: " + ((Get-Process yoink -ErrorAction SilentlyContinue | Measure-Object).Count)
if ($fail -eq 0) { "COVER_TEST PASS" } else { "COVER_TEST FAIL ($fail)"; exit 1 }

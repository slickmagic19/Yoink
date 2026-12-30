# Verifies the capture overlay is a pure popup window: no caption/border/resize
# frame (so edges/corners can't move or resize it), and a drag from the top edge
# leaves the window rect untouched.
$ErrorActionPreference = "Stop"
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public class YoinkFrame {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder sb, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtr(IntPtr h, int idx);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
  public struct RECT { public int L, T, R, B; }
  public static IntPtr FindOverlay(uint pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p != pid || !IsWindowVisible(h)) return true;
      var sb = new StringBuilder(64); GetWindowText(h, sb, 64);
      if (sb.ToString() == "Yoink") { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
  public static void Drag(int x1, int y1, int x2, int y2) {
    SetCursorPos(x1, y1); System.Threading.Thread.Sleep(120);
    mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero); // LEFTDOWN
    for (int i = 1; i <= 12; i++) {
      SetCursorPos(x1 + (x2 - x1) * i / 12, y1 + (y2 - y1) * i / 12);
      System.Threading.Thread.Sleep(20);
    }
    mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero); // LEFTUP
    System.Threading.Thread.Sleep(150);
  }
}
"@
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$p = Start-Process -FilePath (Join-Path $root "target\release\yoink.exe") -ArgumentList "--capture" -PassThru
try {
  Start-Sleep -Milliseconds 1600
  $h = [YoinkFrame]::FindOverlay([uint32]$p.Id)
  if ($h -eq [IntPtr]::Zero) { Write-Output "FRAME_TEST FAIL: overlay not found"; exit 1 }
  Start-Sleep -Milliseconds 400
  $style = [int64][YoinkFrame]::GetWindowLongPtr($h, -16)
  $bad = @(0x00040000, 0x00C00000, 0x00080000, 0x00020000, 0x00010000) | Where-Object { ($style -band $_) -ne 0 }
  $r0 = New-Object YoinkFrame+RECT
  [void][YoinkFrame]::GetWindowRect($h, [ref]$r0)
  Write-Output ("FRAME_TEST style=0x{0:X} bad_bits={1} rect_before={2},{3} {4}x{5}" -f $style, $bad.Count, $r0.L, $r0.T, ($r0.R - $r0.L), ($r0.B - $r0.T))

  # Try dragging from the top-left corner and top-middle edge; the window must not move.
  [YoinkFrame]::Drag(2, 2, 260, 240)
  [YoinkFrame]::Drag(640, 1, 640, 220)
  $r1 = New-Object YoinkFrame+RECT
  [void][YoinkFrame]::GetWindowRect($h, [ref]$r1)
  $moved = ($r1.L -ne $r0.L) -or ($r1.T -ne $r0.T) -or ($r1.R -ne $r0.R) -or ($r1.B -ne $r0.B)
  Write-Output ("FRAME_TEST after_drags rect={0},{1} {2}x{3} moved={4} bad_bits={5}" -f $r1.L, $r1.T, ($r1.R - $r1.L), ($r1.B - $r1.T), $moved, $bad.Count)
  if ($moved -or $bad.Count -gt 0) { Write-Output "FRAME_TEST FAIL"; exit 1 }
  Write-Output "FRAME_TEST PASS"
}
finally {
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
}

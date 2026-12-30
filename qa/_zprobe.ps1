Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Collections.Generic; using System.Text;
public class Z {
  public delegate bool Cb(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(Cb cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint flags);
  [DllImport("user32.dll")] public static extern int GetClassName(IntPtr h, StringBuilder sb, int n);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  public static List<IntPtr> ForPid(uint target) {
    var list = new List<IntPtr>();
    EnumWindows((h, l) => { uint pid; GetWindowThreadProcessId(h, out pid); if (pid == target && IsWindowVisible(h)) list.Add(h); return true; }, IntPtr.Zero);
    return list;
  }
  public static string Info(IntPtr h) {
    uint pid; GetWindowThreadProcessId(h, out pid);
    var sb = new StringBuilder(256); GetClassName(h, sb, 256);
    return "hwnd=" + h + " pid=" + pid + " class=" + sb + " style=0x" + GetWindowLong(h, -16).ToString("X8") + " ex=0x" + GetWindowLong(h, -20).ToString("X8");
  }
}
"@
Get-Process yoink -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 400
$p = Start-Process -FilePath "$PWD\target\release\yoink.exe" -ArgumentList "--capture" -PassThru
Start-Sleep -Seconds 3
foreach ($pt in @(@(640,795), @(640,780), @(60,790), @(640,400))) {
  $q = New-Object Z+POINT; $q.X = $pt[0]; $q.Y = $pt[1]
  $h = [Z]::WindowFromPoint($q)
  $root = [Z]::GetAncestor($h, 2)
  "point ($($pt[0]),$($pt[1])) -> " + [Z]::Info($root)
}
$bmp = New-Object System.Drawing.Bitmap 1280,800
$g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen(0,0,0,0,$bmp.Size); $g.Dispose()
$bmp.Save("$PWD\qa\renders\zprobe.png", [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue

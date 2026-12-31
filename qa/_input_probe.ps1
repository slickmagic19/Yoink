Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Inp {
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  public struct RECT { public int L, T, R, B; }
  public static void Key(byte vk, bool down) { keybd_event(vk, 0, down ? 0u : 2u, UIntPtr.Zero); }
}
"@
Get-Process yoink -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300
[System.Windows.Forms.Clipboard]::Clear()
$p = Start-Process -FilePath "$PWD\target\release\yoink.exe" -ArgumentList "--capture" -PassThru
Start-Sleep -Seconds 3
$p.Refresh(); $ov = [IntPtr]$p.MainWindowHandle
$r = New-Object Inp+RECT; [void][Inp]::GetWindowRect($ov, [ref]$r)
"overlay hwnd=$ov rect=$($r.L),$($r.T) $($r.R-$r.L)x$($r.B-$r.T) fg=" + [Inp]::GetForegroundWindow()
[Inp]::Key(0x11, $true); Start-Sleep -Milliseconds 40
[Inp]::Key(0x43, $true); Start-Sleep -Milliseconds 40
[Inp]::Key(0x43, $false); [Inp]::Key(0x11, $false)
Start-Sleep -Milliseconds 500
$still = [Inp]::IsWindowVisible($ov)
$img = [System.Windows.Forms.Clipboard]::GetImage()
"visible_after=$still clipboard_image=" + ($null -ne $img)
if ($still) { [Inp]::Key(0x1B, $true); Start-Sleep -Milliseconds 40; [Inp]::Key(0x1B, $false); Start-Sleep -Milliseconds 400; "visible_after_esc=" + [Inp]::IsWindowVisible($ov) }
if ($null -ne $img) { "clipboard size: $($img.Width)x$($img.Height)" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue

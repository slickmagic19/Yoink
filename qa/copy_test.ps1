# Copy shortcut QA: launches the overlay, posts Ctrl+C (optionally after a drag
# selection) and checks the Windows clipboard actually holds an image.
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public class YoinkCopy {
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint code, uint mapType);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
function KeyMsg($p, [int]$vk, [int]$scan, [int]$flag) { [void][YoinkCopy]::PostMessage([IntPtr]$p, 0x0100, [IntPtr]$vk, [IntPtr]($flag -bor ($scan -shl 16))) }
function Find-Overlay($proc) {
  $proc.Refresh(); $h = [IntPtr]$proc.MainWindowHandle
  if ($h -eq [IntPtr]::Zero) { return [IntPtr]::Zero }
  $r = New-Object YoinkCopy+RECT; [void][YoinkCopy]::GetWindowRect($h, [ref]$r)
  if (($r.Right - $r.Left) -ge 1000) { return $h } else { return [IntPtr]::Zero }
}
function Has-Image {
  try { $img = [System.Windows.Forms.Clipboard]::GetImage(); return ($null -ne $img) } catch { return $false }
}

Get-Process yoink -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300
[System.Windows.Forms.Clipboard]::Clear()
$p = Start-Process -FilePath "$PSScriptRoot\..\target\release\yoink.exe" -ArgumentList "--capture" -PassThru
Start-Sleep -Seconds 3
$ov = Find-Overlay $p
if ($ov -eq [IntPtr]::Zero) { "COPY_FAIL overlay window not found"; Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; exit 1 }

$mode = if ($args.Count -gt 0) { $args[0] } else { "noselect" }
if ($mode -eq "select") {
  # drag a selection: client coords (200,200) -> (600,500)
  $down = [IntPtr]((200) -bor (200 -shl 16)); $up = [IntPtr]((600) -bor (500 -shl 16))
  [void][YoinkCopy]::PostMessage($ov, 0x0201, [IntPtr]1, $down)
  Start-Sleep -Milliseconds 60
  [void][YoinkCopy]::PostMessage($ov, 0x0200, [IntPtr]1, $up)
  Start-Sleep -Milliseconds 60
  [void][YoinkCopy]::PostMessage($ov, 0x0202, [IntPtr]0, $up)
  Start-Sleep -Milliseconds 150
}

$scanCtrl = [YoinkCopy]::MapVirtualKey(0x11, 0); $scanC = [YoinkCopy]::MapVirtualKey(0x43, 0)
KeyMsg $ov 0x11 $scanCtrl 0
Start-Sleep -Milliseconds 30
KeyMsg $ov 0x43 $scanC 0
Start-Sleep -Milliseconds 30
KeyMsg $ov 0x43 $scanC 2
KeyMsg $ov 0x11 $scanCtrl 2
Start-Sleep -Milliseconds 400

$ok = Has-Image
$still = [YoinkCopy]::IsWindowVisible($ov)
"COPY mode=$mode clipboard_image=$ok overlay_visible_after=$still"
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300
foreach ($q in Get-Process yoink -ErrorAction SilentlyContinue) { Stop-Process -Id $q.Id -Force -ErrorAction SilentlyContinue }
if ($ok) { "COPY_TEST PASS" } else { "COPY_TEST FAIL"; exit 1 }

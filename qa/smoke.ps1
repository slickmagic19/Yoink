# Smoke test for the built Yoink release exe:
#   A. tray launch leaves no overlay window on screen
#   B. a second instance is refused (single-instance mutex)
#   C. --capture opens the 1280x800 overlay; Esc dismisses it back to the tray
#   D. a global-hotkey WM_HOTKEY for the registered hotkey opens the overlay; Esc returns to tray
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File qa\smoke.ps1
#
# The script always stops the processes it starts. (Synthetic keybd_event input is
# filtered by this remote-desktop session, so the hotkey check posts WM_HOTKEY to
# the hotkey window directly — the same message Windows sends for a real key.)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root "target\release\yoink.exe"
if (-not (Test-Path $exe)) { throw "Build first: $exe not found" }

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class YoinkWin {
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr w, IntPtr l);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

function Describe($p, $label) {
    $p.Refresh()
    $hwnd = [IntPtr]::Zero
    if ($null -ne $p.MainWindowHandle) { $hwnd = [IntPtr]$p.MainWindowHandle }
    $vis = $false
    $rect = New-Object YoinkWin+RECT
    if ($hwnd -ne [IntPtr]::Zero) {
        try {
            $vis = [YoinkWin]::IsWindowVisible($hwnd)
            [void][YoinkWin]::GetWindowRect($hwnd, [ref]$rect)
        } catch { }
    }
    $w = $rect.Right - $rect.Left
    $h = $rect.Bottom - $rect.Top
    "{0}: pid={1} exited={2} hwnd={3} visible={4} rect={5},{6} {7}x{8} overlay={9}" -f $label, $p.Id, $p.HasExited, $hwnd, $vis, $rect.Left, $rect.Top, $w, $h, (($w -ge 1280) -and ($h -ge 800))
}

"== A. launch to tray =="
$tray = Start-Process -FilePath $exe -PassThru
Start-Sleep -Seconds 3
Describe $tray "tray"

"== B. second instance is refused =="
$second = Start-Process -FilePath $exe -PassThru -Wait
"second instance exit code: $($second.ExitCode)"
"yoink processes after second launch: $(@(Get-Process yoink -ErrorAction SilentlyContinue).Count)"

"== C. --capture opens the overlay; Esc dismisses it =="
Stop-Process -Id $tray.Id -Force
Start-Sleep -Milliseconds 500
$cap = Start-Process -FilePath $exe -ArgumentList "--capture" -PassThru
Start-Sleep -Seconds 3
Describe $cap "overlay"
$ws = New-Object -ComObject WScript.Shell
[void]$ws.AppActivate($cap.Id)
Start-Sleep -Milliseconds 400
$ws.SendKeys("{ESC}")
Start-Sleep -Seconds 1
Describe $cap "after Esc"
Stop-Process -Id $cap.Id -Force
Start-Sleep -Milliseconds 500

"== D. global hotkey (WM_HOTKEY) opens the overlay; Esc returns to tray =="
$tray2 = Start-Process -FilePath $exe -PassThru
Start-Sleep -Seconds 3
Describe $tray2 "tray"
$hkHwnd = [YoinkWin]::FindWindow("global_hotkey_app", $null)
"hotkey message window: $hkHwnd"
if ($hkHwnd -ne [IntPtr]::Zero) {
    [void][YoinkWin]::PostMessage($hkHwnd, 0x0312, [IntPtr]1, [IntPtr]::Zero)  # WM_HOTKEY, hotkey id 1
    Start-Sleep -Seconds 2
    Describe $tray2 "after WM_HOTKEY"
    [void]$ws.AppActivate($tray2.Id)
    Start-Sleep -Milliseconds 400
    $ws.SendKeys("{ESC}")
    Start-Sleep -Seconds 1
    Describe $tray2 "after Esc"
}
Stop-Process -Id $tray2.Id -Force
Start-Sleep -Milliseconds 500
"remaining yoink processes: $(@(Get-Process yoink -ErrorAction SilentlyContinue).Count)"

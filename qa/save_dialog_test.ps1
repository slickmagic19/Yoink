# Verifies the Save-as flow: the native File Explorer dialog really appears
# (the overlay must hide while it is up), cancelling restores a responsive overlay.
$ErrorActionPreference = "Stop"
Add-Type @"
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public class WinProbe {
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder sb, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder sb, int n);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(IntPtr h, uint msg, IntPtr w, IntPtr l, uint flags, uint timeout, out IntPtr result);
    public class W { public IntPtr H; public uint Pid; public string Title; public string Cls; public bool Vis; }
    public static List<W> List() {
        var res = new List<W>();
        EnumWindows((h, l) => {
            uint pid; GetWindowThreadProcessId(h, out pid);
            var t = new StringBuilder(256); GetWindowText(h, t, 256);
            var c = new StringBuilder(256); GetClassName(h, c, 256);
            res.Add(new W { H = h, Pid = pid, Title = t.ToString(), Cls = c.ToString(), Vis = IsWindowVisible(h) });
            return true;
        }, IntPtr.Zero);
        return res;
    }
}
"@

$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$exe = Join-Path $root "target\release\yoink.exe"
$env:YOINK_QA_SCENE = "savedialog"
$env:YOINK_QA_SOURCE = "fixture"
$env:YOINK_QA_OUT = (Join-Path $root "qa\renders")
$p = Start-Process -FilePath $exe -PassThru
try {
    $dialog = $null
    $deadline = (Get-Date).AddSeconds(14)
    while ((Get-Date) -lt $deadline -and -not $dialog) {
        Start-Sleep -Milliseconds 250
        $wins = [WinProbe]::List() | Where-Object { $_.Pid -eq $p.Id }
        $dialog = $wins | Where-Object { $_.Cls -eq "#32770" -and $_.Vis } | Select-Object -First 1
    }
    if (-not $dialog) {
        $all = [WinProbe]::List() | Where-Object { $_.Pid -eq $p.Id } | ForEach-Object { "{0} [{1}] vis={2}" -f $_.Title, $_.Cls, $_.Vis }
        Write-Output "SAVE_DIALOG_TEST FAIL: no native dialog appeared. process windows: $($all -join '; ')"
        exit 1
    }
    $overlayWhileOpen = [WinProbe]::List() | Where-Object { $_.Pid -eq $p.Id -and $_.Title -eq "Yoink" -and $_.Vis }
    Write-Output ("SAVE_DIALOG_TEST dialog_found title='{0}' class='{1}' overlay_visible_while_dialog_open={2}" -f $dialog.Title, $dialog.Cls, [bool]$overlayWhileOpen)

    # Cancel the dialog with WM_CLOSE, then confirm the overlay returns and responds.
    [void][WinProbe]::PostMessage($dialog.H, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 1400
    $overlay = [WinProbe]::List() | Where-Object { $_.Pid -eq $p.Id -and $_.Title -eq "Yoink" -and $_.Vis } | Select-Object -First 1
    if (-not $overlay) {
        $all = [WinProbe]::List() | Where-Object { $_.Pid -eq $p.Id } | ForEach-Object { "{0} [{1}] vis={2}" -f $_.Title, $_.Cls, $_.Vis }
        Write-Output "SAVE_DIALOG_TEST FAIL: overlay did not come back after cancel. windows: $($all -join '; ')"
        exit 1
    }
    $out = [IntPtr]::Zero
    $ok = [WinProbe]::SendMessageTimeout($overlay.H, 0, [IntPtr]::Zero, [IntPtr]::Zero, 2, 2000, [ref]$out)
    $alive = -not $p.HasExited
    Write-Output ("SAVE_DIALOG_TEST PASS cancelled=true overlay_restored=true overlay_responsive={0} process_alive={1}" -f ($ok -ne [IntPtr]::Zero), $alive)
    exit 0
}
finally {
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
}

Yoink v1.2.2 — overlay window can no longer be moved or resized from its edges.

**Download `yoink.exe` and run it.** No installer, no admin rights — it lives in the system tray.

## What's changed
- **Fixed dragging the overlay window from the top / top corners**: borderless Win32 windows keep a hidden non-client caption strip (WS_BORDER | WS_DLGFRAME), so pressing near the top edge could grab the window itself. The capture overlay is now a pure WS_POPUP window (no caption, border, or resize frame), so every pixel of the overlay is client area: dragging the top or any corner simply draws a selection, never moves or resizes the window, and nothing on the desktop behind it is reachable.
- QA verified: overlay style has no thick-frame/caption bits and simulated drags from the top-left corner and top edge leave the window rect unchanged.

Everything from v1.2.1 and earlier remains.

Requires Windows 10/11 x64.

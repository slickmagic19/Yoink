Yoink v1.2.0 — faster overlay, sturdier drag selection.

**Download `yoink.exe` and run it.** No installer, no admin rights — it lives in the system tray.

## What's changed
- **Fixed: clicks falling through to windows behind the overlay during a drag.** The overlay now captures the mouse (`SetCapture`) for the whole selection/annotation drag, and re-asserts foreground + always-on-top if another window steals focus mid-capture. Dragging can no longer leak clicks to apps behind it.
- **The "Drag to select an area" hint hides itself as soon as you press and drag**, and the coach hint stays out of the way while you drag.
- **Speed pass**: single-monitor capture takes a zero-copy fast path, the screenshot is converted to an egui texture directly without an extra un-multiply pass, the magnifier lens texture is cached (rebuilt only when the cursor moves to a new pixel), and the release profile uses `panic=abort`. Capture on the test machine now measures ~50 ms.

Everything from v1.1.0 remains: full-page selection overlay, annotations, copy/save, imgbb upload with automatic compression and API key in Windows Credential Manager, cursor capture, launch-at-startup, custom hotkey, grouped Settings, automatic updates.

Requires Windows 10/11 x64.

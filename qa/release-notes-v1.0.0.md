Yoink v1.0.0 — a Lightshot-style screenshot tool for Windows, written in pure Rust with egui.

**Download `yoink.exe` and run it.** No installer and no admin rights needed — it starts in the system tray.

- Press **PrtSc** (or `Ctrl+Shift+Y`) or use the tray icon to open the capture overlay. Drag a region, resize or move it, and annotate with pencil, line, arrow, rectangle, and text in 8 colors (undo/redo included).
- Copy to the clipboard, save as PNG, or upload to imgbb. Your imgbb API key is asked once and stored in Windows Credential Manager (DPAPI-encrypted file fallback).
- Uploads are compressed automatically so they stay under imgbb's 32 MB limit, with progress shown while compressing and uploading. On success the link is copied and a Windows notification confirms it.
- Settings: hotkey presets or a custom recorded hotkey, pixel magnifier (off by default), include mouse cursor in screenshots (off by default), launch at Windows startup (off by default), upload notification toggle, light/dark theme, imgbb key.

Requires Windows 10/11 x64.

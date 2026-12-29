Yoink v1.1.0 — automatic version checker and seamless one-click updates.

**Download `yoink.exe` and run it.** No installer, no admin rights — it lives in the system tray.

## What's new
- **Update checker** — Yoink checks GitHub Releases shortly after launch and every 6 hours. When a newer version exists, the tray menu shows **Update to vX…** (and the tooltip names it), and Settings has a new **Updates** card with the current version, status, and Check for updates / Install buttons.
- **Seamless self-update** — the update dialog shows the release notes, then downloads the new `yoink.exe` with a real progress bar. When it finishes, Yoink swaps the binary in place, reopens into the new version automatically, and cleans up the old file. Cancel is safe; failures leave your current install untouched and show a clear error.
- Everything from v1.0.0: PrtSc / Ctrl+Shift+Y capture overlay, annotations, copy/save/upload to imgbb with automatic compression, one-time API key stored in Windows Credential Manager, cursor capture, launch-at-startup, custom hotkey, light/dark themes.

Requires Windows 10/11 x64.

Yoink v1.2.11 — Check for updates no longer takes a screenshot.

## What's changed
- **“Check for updates…” from the tray now opens its own small dialog window** instead of starting a capture and covering the screen with the overlay. Same for the tray's Settings item — it shows a normal window, no screenshot behind it.
- Closing the dialog (Esc or the X/Close button) hides the window again; the tray stays running as before.
- New `yoink --update-dialog` flag opens that dialog directly (used to verify this).

QA: 64 tests, selftest and smoke pass.

Requires Windows 10/11 x64.

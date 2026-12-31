Yoink v1.2.5 — no more flash when the overlay opens.

## What's changed
- **Fixed the overlay flicker**: the overlay window used to be shown at its small idle size for a frame or two before it snapped to full screen, so the desktop and taskbar flashed through on open. The window is now placed at the exact screen rect first and only then shown, so the first visible frame is already the full-screen overlay.
- The always-on-top ordering now uses a 4 ms watchdog that only re-raises the overlay when the shell taskbar actually got above it, instead of re-raising every tick.
- The taskbar is untouched: it is never hidden, and the captured screenshot still includes it.

QA: `qa/overlay_flash_test.ps1` (new) samples the screen point over the taskbar every ~15 ms from the moment the overlay appears and requires zero samples with the taskbar on top; `qa/overlay_cover_test.ps1`, `qa/window_frame_test.ps1`, the smoke test and 60 unit tests all pass.

Requires Windows 10/11 x64.

Yoink v1.2.4 — the capture overlay now covers the Windows taskbar too.

## What's changed
- **Fixed the taskbar sitting on top of the overlay**: the shell taskbar is an always-on-top window as well, so it stayed above the overlay in z-order and the bottom of the screen couldn't be selected. The overlay is now raised to the top of the always-on-top band, so the whole screen — including the taskbar — is selectable and captured.
- `qa/overlay_cover_test.ps1` now also checks that points over the taskbar resolve to the overlay window.

Everything from v1.2.3 remains (overlay client area pinned to the exact screen bounds, pure WS_POPUP window).

Requires Windows 10/11 x64.

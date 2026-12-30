Yoink v1.2.3 — the capture overlay now covers every pixel of the screen.

**Download `yoink.exe` and run it.** No installer, no admin rights — it lives in the system tray.

## What's changed
- **Fixed the uncovered white line at the top of the overlay**: the borderless overlay still carried a 1px non-client top edge, so the window started at y=0 while its client area (the part you can click and drag on) started at y=1. The top row therefore showed the desktop behind it, unpainted and unclickable.
- The overlay now measures its own non-client margins and re-places the window so the client area matches the physical screen bounds exactly — the selection canvas starts at the screen's (0,0) pixel and runs to the last row and column, with no dead strip for clicks or drags.
- New automated coverage check (`qa/overlay_cover_test.ps1`) confirms the overlay client area starts at the screen origin, is at least screen-sized, and that the top pixel rows are painted by the overlay.

Everything from v1.2.2 and earlier remains (pure WS_POPUP window so edges/corners never drag the window, no resize arrows, 60 tests).

Requires Windows 10/11 x64.

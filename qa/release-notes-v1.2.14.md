Yoink v1.2.14 — closing a dialog no longer quits Yoink.

## What's changed
- **Fixed: checking/installing an update from the tray closed the app.** The Settings and Software update windows are normal windows now, and their X button (or Alt+F4) ended the whole process because the close request was never intercepted. Yoink now cancels those close requests, closes the dialog and stays in the tray — only the tray's Quit menu (or the update's own restart) actually exits.

QA: 64 tests, selftest and smoke pass. Verified by closing the dialog window with WM_CLOSE: the process stays alive and the window just hides.

Requires Windows 10/11 x64.

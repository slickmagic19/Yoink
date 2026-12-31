Yoink v1.2.13 — dialog window polish.

## What's changed
- Removed the duplicate in-content close “×” from the Settings and Software update windows — the native Windows title bar already has one (the in-dialog × stays only when a dialog is shown inside the capture overlay, where there is no title bar).
- Dialog windows now carry their own titles: “Settings — Yoink” and “Software update — Yoink”, reset back to “Yoink” when they close.

QA: 64 tests, selftest and smoke pass.

Requires Windows 10/11 x64.

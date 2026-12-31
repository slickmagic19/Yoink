Yoink v1.2.12 — Settings and Update are proper dialog windows now.

## What's changed
- **Window-native dialog design**: the Settings and Update windows no longer show a floating card inside a bigger empty window. Each dialog now fills its window edge to edge (no card border, shadow or rounded corners) and the window sizes itself to the content:
  - Update check: a snug window (~506×202) with the status, buttons and notes.
  - Settings: 606×754 with a scrollable body that keeps a comfortable height.
- New launch flags for QA: `yoink --settings-dialog` and `yoink --update-dialog`.

QA: 64 tests, selftest and smoke pass.

Requires Windows 10/11 x64.

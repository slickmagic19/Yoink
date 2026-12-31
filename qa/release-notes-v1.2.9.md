Yoink v1.2.9 — Ctrl+C fixed for real, and the text tool types the moment you click.

## What's changed
- **Ctrl+C now works** — it was read from egui's global modifier state, which only updates on a separate modifier event and could still be false when Ctrl and C arrive together. Shortcuts are now read straight from each key event's own modifiers (Ctrl or Command), so Ctrl+C copies whether or not a selection exists, and Ctrl+S / Ctrl+U / Ctrl+Z / Ctrl+Y behave the same way. Added unit tests that feed real key events through the shortcut reader.
- **Text tool types immediately**: pick the text tool, click on the screenshot, and the caret is in the text box right at that spot — the focus request is retried until the editor really holds focus (the placing click used to surrender it again). Picking the text tool no longer opens a stray box on its own.
- Uploads stay WebP-only (lossless when it fits, otherwise q92 → 44 at full resolution, 2 MB target, 5 MB hard cap).

QA: 64 tests, selftest and smoke pass.

Requires Windows 10/11 x64.

# Yoink

A fast, Lightshot-style screenshot tool for Windows — pure Rust, egui, and the Astryx design
system. Press **PrtSc**, drag a region, mark it up, then copy, save, or upload to
[imgbb](https://imgbb.com) and get the link on your clipboard.

![Annotation overlay](qa/renders/annotate.png)

## Features (v1)

- **Instant overlay** — `PrtSc` (or `Ctrl+Shift+Y` when Windows' Snipping Tool owns PrtSc, or
  click the tray icon, or run `yoink --capture`) freezes the desktop, dims it, and lets you drag a
  selection across every monitor.
- **Precision selection** — live `612x271` size badge, 8 resize handles, drag-inside to move (grab
  cursor; annotations travel along). An optional pixel **magnifier** lens with crosshair can be
  switched on in Settings (it is **off by default** — the overlay just shows the crosshair cursor
  and the size badge).
- **Annotation toolbar** (right side) — pencil, line, arrow, rectangle, text, color swatch
  (red, orange, yellow, green, blue, purple, black, white), undo and redo. Clicking the active
  tool again returns to Move mode. Shortcuts: `1`–`5` pick tools, `Ctrl+Z` / `Ctrl+Y`.
- **Text tool** — click inside the selection, type inline, `Enter` commits, `Esc` cancels.
- **Action bar** (bottom) — copy to clipboard (`Ctrl+C` or `Enter`), upload to imgbb (`Ctrl+U`),
  save as PNG (`Ctrl+S`), settings, close (`Esc`). Every control is a hover-target with a
  pointing-hand cursor and a tooltip that names its shortcut; handles use resize cursors, the
  selection body uses grab/grabbing, the canvas uses a crosshair.
- **A coach hint after your first selection** — tells you where the tools and actions are, then
  fades out on its own.
- **imgbb upload with a first-run key flow** — asks for your API key the first time, validates it
  with imgbb, and stores it in **Windows Credential Manager** (DPAPI-encrypted file in
  `%APPDATA%\Yoink\credentials.bin` as the fallback). The key never touches a plain-text file and
  is never logged.
- **Upload finishes the job** — when imgbb accepts the image, Yoink copies the link, closes the
  snipping overlay and returns to the tray, then shows a native Windows notification
  *"Link copied to clipboard"* with the URL (toggle in Settings; on by default). If the clipboard
  can't be written, the link is shown in the overlay instead so it is never lost. Upload failures
  stay in the overlay with a *Try again* card.
- **Compression before upload** — screenshots stay lossless PNG up to 24 MB; anything larger walks
  the JPEG quality ladder (93 → 85 → 75 → 65 → 55 → 45) at full resolution and then downscales
  (~×0.82 per step) until the payload lands under a 30 MB safety cap — well below imgbb's 32 MB
  limit.
- **Clear progress UX** — "Optimizing image…" → "Uploading to imgbb…" with a real byte-level
  progress bar and percentage (cancellable at any point); failures show an error card with
  *Try again* / *Dismiss*.
- **Settings** — tray menu → *Settings…* or the gear button in the action bar: a grouped dialog
  with the capture hotkey (segmented control: PrtSc, Ctrl+Shift+Y, F9, Ctrl+Shift+P), **Pixel
  magnifier** switch (default off), **Show Windows notification after upload** switch (default on),
  an imgbb API-key status card with *Add/Replace key…* and *Remove key*, and appearance
  (System / Light / Dark, following the Windows theme by default). Tab + Space/Enter work on the
  controls, Esc closes, every control shows a focus ring and a pointer cursor.
- **Single instance** — a second launch exits quietly instead of stacking tray icons.
- **Astryx design tokens** — palette, 4px spacing grid, radii, elevation shadows, type ramp and
  motion constants from `meta/astryx` ported to egui (`src/theme.rs`).

## Run

```powershell
cd C:\Users\Achi\Desktop\Projects\Yoink
cargo run --release
```

Yoink starts in the system tray (it has no main window until you capture):

| Action | How |
| --- | --- |
| Capture | `PrtSc`, `Ctrl+Shift+Y`, left-click the tray icon, or tray menu → *Capture region* |
| Settings | tray menu → *Settings…*, or the gear button in the action bar |
| Cancel selection / close overlay | `Esc` |
| Move the selection | drag inside it while no draw tool is active (Move mode) |
| Resize | drag any of the 8 handles |
| Draw | pick a tool from the right rail, then drag inside the selection |
| Pick a tool | click it on the right rail, or `1`–`5`; click the active tool again for Move mode |
| Copy region | `Ctrl+C`, `Enter`, or the copy button |
| Save region as PNG | `Ctrl+S` or the save button (`Yoink_YYYY-MM-DD_HH-MM-SS.png`) |
| Upload to imgbb | `Ctrl+U` or the blue upload button — on success the link is copied, the overlay closes and a Windows notification appears |
| Undo / redo | `Ctrl+Z` / `Ctrl+Y` (or `Ctrl+Shift+Z`) |
| Forget the stored API key | tray menu → *Forget saved imgbb key*, or Settings |
| Quit | tray menu → *Quit Yoink* |

You can also capture immediately with `yoink --capture`.

> Windows 11 reserves `PrtSc` for the Snipping Tool when *Settings → Accessibility → Keyboard →
> "Use the Print screen key to open Snipping Tool"* is on. Yoink registers `PrtSc` and
> `Ctrl+Shift+Y` side by side and uses whichever the OS grants; Settings shows exactly which
> hotkeys are active, and you can pick `F9` or `Ctrl+Shift+P` instead.

### Getting an imgbb API key

1. Sign in at <https://api.imgbb.com> and copy your key.
2. Click **Upload** in Yoink's action bar; the *Connect imgbb* dialog appears on first use.
3. Paste the key and press **Save & upload**. Yoink validates it, stores it in Credential
   Manager, and uploads right away.

## Build

```powershell
cargo build --release    # output: target\release\yoink.exe
cargo test               # unit tests (compression, imgbb client vs local mock, DPAPI, rasterizer…)
cargo clippy --all-targets
```

`rust-toolchain.toml` pins `stable-x86_64-pc-windows-gnu` because this machine has MinGW-w64 and
no Visual Studio C++ build tools. On a machine with the MSVC workload, switch the channel to
`stable-x86_64-pc-windows-msvc`.

Where things live on disk:

| What | Where |
| --- | --- |
| imgbb API key | Windows Credential Manager, target `Yoink/imgbb-api-key`; fallback `%APPDATA%\Yoink\credentials.bin` (DPAPI) |
| Settings | `%APPDATA%\Yoink\settings.json` |
| Saves | wherever you pick in the Save dialog |
| QA renders | `qa/renders/`, selftest artifacts in `qa/selftest/` |

## Project layout

| File | Responsibility |
| --- | --- |
| `src/main.rs` | Entry point, CLI flags, single-instance mutex, hidden viewport |
| `src/app.rs` | Overlay state machine, selection / tools / pointer handling, chrome, upload flow |
| `src/theme.rs` | Astryx tokens → egui (palette, spacing, radii, shadows, fonts, type ramp) |
| `src/capture.rs` | Multi-monitor capture composited into one virtual-screen image |
| `src/selection.rs` | `SelRect`, 8 handles, resize math, hit-testing |
| `src/annotate.rs` | Annotation model + software rasterizer (AA capsules, arrows, rects, text) |
| `src/icons.rs` | Hand-drawn vector icons and the tray icon |
| `src/imgbb.rs` | Size-safe compression + imgbb request/response + cancellable worker thread |
| `src/secrets.rs` | Credential Manager + DPAPI fallback |
| `src/settings.rs` | Hotkey, appearance and UX toggles; Windows theme detection |
| `src/notify.rs` | Post-upload Windows toast (pure gating logic + WinRT call) |
| `src/hotkey.rs` | Global hotkeys (presets) and tray icon/menu |
| `src/qa.rs` | Scripted QA scenes (`YOINK_QA_SCENE=…`) and the desktop fixture |
| `src/selftest.rs` | `--selftest` non-interactive end-to-end pipeline check |

## QA

The QA harness renders scripted states of the real overlay and screenshots the physical desktop,
so every image in `qa/renders/` is an actual screenshot of the running app. See
[`qa/README.md`](qa/README.md) for the exact commands and recorded results.

## Known limits (v1)

- Windows only (hotkeys, Credential Manager, DPAPI, tray).
- The overlay assumes one DPI scale across monitors (the primary monitor's scale); mixed-DPI
  multi-monitor desktops may show the overlay slightly misaligned on the secondary monitor.
- Live uploads to imgbb need the user's own API key; the API contract is verified against a local
  mock server (same request shape, same response parsing).
- Only imgbb is supported as an upload target.
- No installer or code signing yet (out of scope for v1).

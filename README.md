# Yoink

A fast, Lightshot-style screenshot tool for Windows — pure Rust, egui, and the Astryx design
system. Press **PrtSc**, drag a region, mark it up, then copy, save, or upload to
[imgbb](https://imgbb.com) and get the link on your clipboard.

![Annotation overlay](qa/renders/annotate.png)

## Features (v1)

- **Instant overlay** — `PrtSc` (or `Ctrl+Shift+Y` when Windows' Snipping Tool owns PrtSc, or
  click the tray icon, or run `yoink --capture`) freezes the desktop, dims it, and lets you drag a
  selection across every monitor.
- **Precision selection** — live `612x271` size badge, 8 resize handles, drag-inside to move (with
  annotations travelling along), pixel magnifier with crosshair that follows the cursor while
  selecting or resizing.
- **Annotation toolbar** (right side) — pencil, line, arrow, rectangle, text, color swatch
  (red, orange, yellow, green, blue, purple, black, white), undo and redo. Clicking the active
  tool again returns to Move mode. Shortcuts: `Ctrl+Z` / `Ctrl+Y`.
- **Text tool** — click inside the selection, type inline, `Enter` commits, `Esc` cancels.
- **Action bar** (bottom) — copy to clipboard (`Ctrl+C` or `Enter`), upload to imgbb (`Ctrl+U`),
  save as PNG (`Ctrl+S`), copy link, settings, close (`Esc`).
- **imgbb upload with a first-run key flow** — asks for your API key the first time, validates it
  with imgbb, and stores it in **Windows Credential Manager** (DPAPI-encrypted file in
  `%APPDATA%\Yoink\credentials.bin` as the fallback). The key never touches a plain-text file and
  is never logged.
- **Compression before upload** — screenshots stay lossless PNG up to 24 MB; anything larger walks
  the JPEG quality ladder (93 → 85 → 75 → 65 → 55 → 45) at full resolution and then downscales
  (~×0.82 per step) until the payload lands under a 30 MB safety cap — well below imgbb's 32 MB
  limit.
- **Clear progress UX** — "Optimizing image…" → "Uploading to imgbb…" with a real byte-level
  progress bar and percentage (cancellable at any point) → success card with thumbnail, size,
  dimensions, savings, and the link (auto-copied to the clipboard) or an actionable error card
  with *Try again*.
- **Settings** — tray menu → *Settings…* or the gear button: capture hotkey preset (PrtSc,
  Ctrl+Shift+Y, F9, Ctrl+Shift+P), replace/remove the stored imgbb key, and appearance
  (System / Light / Dark, following the Windows theme by default).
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
| Copy region | `Ctrl+C`, `Enter`, or the copy button |
| Save region as PNG | `Ctrl+S` or the save button (`Yoink_YYYY-MM-DD_HH-MM-SS.png`) |
| Upload to imgbb | `Ctrl+U` or the blue upload button |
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
| `src/settings.rs` | Hotkey + appearance preferences, Windows theme detection |
| `src/hotkey.rs` | Global hotkeys and tray icon/menu |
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

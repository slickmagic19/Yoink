# Yoink

A fast, Lightshot-style screenshot tool for Windows — pure Rust, egui, and the Astryx design
system. Press **PrtSc**, drag a region, mark it up, then copy, save, or upload to
[imgbb](https://imgbb.com) and put the link on your clipboard.

![Annotation overlay](qa/renders/annotate.png)

## Features (v1)

- **Instant overlay** — `PrtSc` (or `Ctrl+Shift+Y` when Windows' Snipping Tool owns PrtSc, or
  click the tray icon, or run `yoink --capture`) freezes the desktop, dims it, and lets you drag a
  selection across every monitor.
- **Precision selection** — live `612x271` size badge, 8 resize handles, pixel magnifier with
  crosshair that follows the cursor while selecting or resizing.
- **Annotation toolbar** (right side) — pencil, line, arrow, rectangle, text, color swatch
  (red / amber / green / blue / black / white), undo. Shortcuts: `Ctrl+Z`.
- **Action bar** (bottom) — copy to clipboard (`Ctrl+C`), upload to imgbb (`Ctrl+U`), save as PNG
  (`Ctrl+S`), copy link, close (`Esc`).
- **imgbb upload with a first-run key flow** — asks for your API key the first time, validates it
  with imgbb, and stores it in **Windows Credential Manager** (DPAPI-encrypted file in
  `%APPDATA%\Yoink\credentials.bin` as the fallback). The key never touches a plain-text file.
- **Compression before upload** — screenshots stay lossless PNG up to 24 MB; anything larger is
  re-encoded as JPEG (q92, stepping down quality and then scale only as needed) so the payload
  always lands under a 30 MB safety cap — well below imgbb's 32 MB limit.
- **Clear progress UX** — "Optimizing image…" → "Uploading to imgbb…" with a real byte-level
  progress bar and percentage → success card with size, dimensions, and the link (auto-copied to
  the clipboard) or an actionable error card with *Try again*.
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
| Capture | `PrtSc`, `Ctrl+Shift+Y`, left-click the tray icon, or tray menu → *Capture screen* |
| Cancel selection / close overlay | `Esc` |
| Copy region | `Ctrl+C` or the copy button |
| Save region as PNG | `Ctrl+S` or the save button |
| Upload to imgbb | `Ctrl+U` or the blue upload button |
| Undo last annotation | `Ctrl+Z` or the undo button |
| Forget the stored API key | tray menu → *Forget saved imgbb key* |
| Quit | tray menu → *Quit Yoink* |

You can also capture immediately with `yoink --capture`.

> Windows 11 reserves `PrtSc` for the Snipping Tool when *Settings → Accessibility → Keyboard →
> "Use the Print screen key to open Snipping Tool"* is on. Yoink registers `PrtSc` and
> `Ctrl+Shift+Y` side by side and uses whichever the OS grants.

### Getting an imgbb API key

1. Sign in at <https://api.imgbb.com> and copy your key.
2. Click **Upload** in Yoink's action bar; the *Connect imgbb* dialog appears on first use.
3. Paste the key and press **Save & upload**. Yoink validates it, stores it in Credential
   Manager, and uploads right away.

## Build

```powershell
cargo build --release    # output: target\release\yoink.exe
cargo test               # unit tests (compression, imgbb client vs local mock, DPAPI, rasterizer…)
```

`rust-toolchain.toml` pins `stable-x86_64-pc-windows-gnu` because this machine has MinGW-w64 and
no Visual Studio C++ build tools. On a machine with the MSVC workload, switch the channel to
`stable-x86_64-pc-windows-msvc`.

## Project layout

| File | Responsibility |
| --- | --- |
| `src/main.rs` | Entry point, CLI flags, hidden viewport, window options |
| `src/app.rs` | Overlay state machine, selection / tools / pointer handling, chrome, upload flow |
| `src/theme.rs` | Astryx tokens → egui (palette, spacing, radii, shadows, fonts, type ramp) |
| `src/capture.rs` | Multi-monitor capture composited into one virtual-screen image |
| `src/selection.rs` | `SelRect`, 8 handles, resize math, hit-testing |
| `src/annotate.rs` | Annotation model + software rasterizer (AA capsules, arrows, rects, text) |
| `src/icons.rs` | Hand-drawn vector icons and the tray icon |
| `src/imgbb.rs` | Size-safe compression + imgbb request/response + worker thread |
| `src/secrets.rs` | Credential Manager + DPAPI fallback |
| `src/hotkey.rs` | Global hotkeys and tray icon/menu |
| `src/qa.rs` | Scripted QA scenes (`YOINK_QA_SCENE=…`) and the desktop fixture |

## QA

The QA harness renders scripted states of the real overlay and screenshots the physical desktop,
so every image in `qa/renders/` is an actual screenshot of the running app.

```powershell
$env:YOINK_QA_SCENE="annotate"; $env:YOINK_QA_OUT="qa\renders"; cargo run --release
```

Scenes: `hint`, `select`, `annotate`, `palette`, `optimizing`, `uploading`, `uploaded`, `apikey`,
`keyerror`, `error`, and `live` (uses a real desktop capture instead of the fixture). Add
`YOINK_QA_AUTOUPLOAD=1` with `YOINK_IMGBB_ENDPOINT` pointing at a local mock server to run a
real upload end-to-end. See [`qa/README.md`](qa/README.md) for the exact commands and results.

## Known limits (v1)

- Windows only (hotkeys, Credential Manager, DPAPI, tray).
- The overlay assumes one DPI scale across monitors (the primary monitor's scale); mixed-DPI
  multi-monitor desktops may show the overlay slightly misaligned on the secondary monitor.
- The selection can be resized until the first annotation is drawn; after that it is locked
  (matching Lightshot's "annotate then share" flow).
- Only imgbb is supported as an upload target.

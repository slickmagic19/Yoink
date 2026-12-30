# Yoink v1.1.0

A fast, Lightshot-style screenshot tool for Windows — pure Rust, egui, and the Astryx design
system. Press **PrtSc**, drag a region, mark it up, then copy, save, or upload to
[imgbb](https://imgbb.com) and get the link on your clipboard.

**Requirements:** Windows 10 / 11 x64. No installer or admin rights needed — download and run
`yoink.exe`; it lives in the system tray.

![Annotation overlay](qa/renders/annotate.png)

## Features (v1.1.0)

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
- **Text tool** — click inside the selection and start typing right away (the inline editor
  takes keyboard focus immediately, caret at the end). `Enter` commits, `Esc` cancels only the
  text edit, clicking elsewhere commits. Typing never triggers tool shortcuts.
- **Action bar** (bottom) — copy to clipboard (`Ctrl+C` or `Enter`), upload to imgbb (`Ctrl+U`),
  save as PNG (`Ctrl+S`), settings, close (`Esc`). Every control is a hover-target with a
  pointing-hand cursor and a tooltip that names its shortcut; handles use resize cursors, the
  selection body uses grab/grabbing, the canvas uses a crosshair.
- **`Esc` always exits** — once no text edit is active (and no dialog is open), pressing `Esc`
  cancels the whole capture and returns the overlay to the tray; it never falls back to the
  "drag to select" state. While a text edit is active, the first `Esc` cancels only the edit.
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
- **Settings** — tray menu → *Settings…* or the gear button in the action bar: grouped cards
  (CAPTURE · UPLOAD · APPEARANCE · UPDATES) in a scrollable body with a max height so every option
  fits on small screens: a grouped dialog
  with the capture hotkey (quick presets PrtSc, Ctrl+Shift+Y, F9, Ctrl+Shift+P **plus a
  “Change hotkey…” recorder**: press any modifier+key combo or a function key to bind it; bare
  typing keys, reserved Windows combos and combos already taken by another app are rejected with
  an inline message and the old binding stays active), **Pixel magnifier** switch (default off),
  **Include mouse cursor in screenshots** switch (default off — the pointer is drawn into the
  frozen image at its on-screen position so copies, saves and uploads all include it),
  **Launch Yoink when Windows starts** switch (default off — writes/removes
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Yoink` = the quoted exe path, no admin
  rights; the real registry state is read every time the dialog opens, and a failed registry call
  shows an inline error), **Show Windows notification after upload** switch (default on), an
  imgbb API-key status card with *Add/Replace key…* and *Remove key* (helper text and actions
  never overlap — the buttons sit on their own row), and appearance (System / Light / Dark,
  following the Windows theme by default). Tab + Space/Enter work on the controls, Esc closes,
  every control shows a focus ring and a pointer cursor.
- **Version checker & seamless updates** — Yoink checks GitHub Releases quietly ~3 s after launch
  and every 6 hours (plus **Check for updates** in Settings → UPDATES and in the tray menu). When a
  newer release exists the tray tooltip and menu show *“Update to vX…”*, and Settings shows the
  current version, the update status and the release notes. **Install update** downloads the new
  `yoink.exe` with a live progress bar (cancellable), verifies it, swaps it in place (the running
  exe is renamed aside, the new one moved in, and on any failure the old one is restored), then
  restarts into the new version automatically — no installer, no manual download.
- **Save as PNG never blocks** — the native Save dialog opens on a worker thread while the
  overlay hides behind it, so it always comes to the foreground; cancelling restores the overlay
  with your selection and annotations intact.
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
| Capture | `PrtSc`, `Ctrl+Shift+Y`, your custom hotkey, left-click the tray icon, or tray menu → *Capture region* |
| Settings | tray menu → *Settings…*, or the gear button in the action bar |
| Cancel capture / close overlay | `Esc` (cancels the whole capture and returns to the tray) |
| Move the selection | drag inside it while no draw tool is active (Move mode) |
| Resize | drag any of the 8 handles |
| Draw | pick a tool from the right rail, then drag inside the selection |
| Pick a tool | click it on the right rail, or `1`–`5`; click the active tool again for Move mode |
| Copy region | `Ctrl+C`, `Enter`, or the copy button |
| Save region as PNG | `Ctrl+S` or the save button (`Yoink_YYYY-MM-DD_HH-MM-SS.png`) |
| Upload to imgbb | `Ctrl+U` or the blue upload button — on success the link is copied, the overlay closes and a Windows notification appears |
| Undo / redo | `Ctrl+Z` / `Ctrl+Y` (or `Ctrl+Shift+Z`) |
| Forget the stored API key | tray menu → *Forget saved imgbb key*, or Settings |
| Change hotkey | Settings → *Change hotkey…* → press the new combo (Esc cancels recording) |
| Include cursor in the image | Settings → *Include mouse cursor in screenshots* (default off) |
| Start with Windows | Settings → *Launch Yoink when Windows starts* (default off; per-user registry) |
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
| Start with Windows | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` → value `Yoink` (only when the switch is on) |
| Saves | wherever you pick in the Save dialog |
| QA renders | `qa/renders/`, selftest artifacts in `qa/selftest/` |

## Chrome extension — full-page screenshot (v1.1.0)

`chrome-extension/` is a companion Manifest V3 extension for Chrome / Edge (the basic form of a
full-page screenshot tool, same Astryx look as the desktop app). Click the toolbar icon, press
**Capture full page**, and Yoink scrolls the page tile by tile, stitches one image, and opens a
result tab where you can **Copy image**, **Save PNG**, or **Upload to imgbb** (the link is copied
to your clipboard). **Capture visible area** skips the stitching for just the current viewport.
On the result page, **Crop** lets you drag the area to keep, adjust it with the eight handles, then
**Apply crop** (Enter) or **Esc** to cancel — Copy, Save and Upload use the cropped image and
**Reset crop** restores the full screenshot.

**Install (unpacked, no build step)**

1. Open `chrome://extensions` and switch on **Developer mode**.
2. Click **Load unpacked** and pick the `chrome-extension/` folder in this repo.
3. Pin **Yoink — Full Page Screenshot** to the toolbar.
   (Or download `Yoink-FullPage-Chrome-v1.1.0.zip` from the `extension-v1.1.0` GitHub release,
   unzip it, and load the unzipped folder the same way.)

**Uploading to imgbb**

The first upload opens a **Connect imgbb** dialog; paste your API key from
<https://api.imgbb.com/>. The key is stored only in `chrome.storage.local` in your own Chrome
profile (it never leaves the browser except as the `key` field of your own request to imgbb). The
gear icon in the popup or the result page lets you replace or remove it. Before uploading, the
screenshot is compressed so it stays under imgbb's 32 MB limit (PNG while it fits, then a JPEG
quality ladder 93 → 45, then progressive downscaling).

**Permissions**

- `activeTab` — read the page you clicked on only, when you click the toolbar icon.
- `scripting` — inject the measuring / scrolling helper into that tab.
- `storage` — remember your imgbb key (and nothing else).
- Host permission `https://api.imgbb.com/*` — the only network destination.

Restricted pages (`chrome://`, the Chrome Web Store, the PDF viewer) can't be scripted; the popup
shows a friendly inline message instead.

**Extension QA**

```bash
cd chrome-extension/qa && npm install   # playwright-core only
node e2e.mjs                            # real Chromium, both themes, mock imgbb
```

The e2e loads the extension, captures a 1000×5100 test page, checks every band's colour at the
right offset, exercises Cancel, Copy, Save, the key dialog, Compressing / Uploading / success and
invalid-key / Remove-key flows, and writes screenshots to `chrome-extension/qa/renders/`.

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
| `src/hotkey.rs` | Global hotkeys (presets + custom combos, rollback on failure) and tray icon/menu |
| `src/keycombo.rs` | Hotkey combo parsing, normalization and validation |
| `src/cursor.rs` | Mouse-pointer capture (GetCursorInfo/GetIconInfo) and compositing into the frozen image |
| `src/startup.rs` | Per-user Windows Run-key registration for “Launch Yoink when Windows starts” |
| `src/qa.rs` | Scripted QA scenes (`YOINK_QA_SCENE=…`) and the desktop fixture |
| `src/update.rs` | GitHub release check, exe download with progress, verification and in-place swap/relaunch |
| `src/selftest.rs` | `--selftest` non-interactive end-to-end pipeline check |

## QA

The QA harness renders scripted states of the real overlay and screenshots the physical desktop,
so every image in `qa/renders/` is an actual screenshot of the running app. See
[`qa/README.md`](qa/README.md) for the exact commands and recorded results.

## Updates

Yoink checks GitHub Releases in the background (shortly after launch and every 6 hours). When a
newer version is out, the tray menu shows "Update to vX…" and Settings → Updates offers an install
button: the new `yoink.exe` downloads with progress, replaces the old binary in place and Yoink
reopens in the new version without any manual steps.

## Release

`v1.0.0` — the Windows x64 build ships directly as `yoink.exe` on the GitHub Releases page. No
installer or code signing yet; download and run `yoink.exe`.

The Chrome extension is released separately as the prerelease `extension-v1.0.0` (asset
`Yoink-FullPage-Chrome-v1.0.0.zip`) so the desktop app's `releases/latest` update check keeps
pointing at the desktop build.

## Known limits

- Windows only (hotkeys, Credential Manager, DPAPI, tray).
- The overlay assumes one DPI scale across monitors (the primary monitor's scale); mixed-DPI
  multi-monitor desktops may show the overlay slightly misaligned on the secondary monitor.
- Live uploads to imgbb need the user's own API key; the API contract is verified against a local
  mock server (same request shape, same response parsing).
- Only imgbb is supported as an upload target.
- No installer or code signing yet (out of scope for v1).

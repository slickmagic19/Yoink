# Yoink QA

Every image in `qa/renders/` is a real screenshot of the running Yoink overlay: the QA harness
starts the app straight into a scripted state, lets it paint on the physical desktop for ~1.6 s,
then grabs the monitor with the same capture path Yoink itself uses. Machine: Windows 11 x84_64
(Intel N100), 1280×800 primary display, scale 1.0.

## 1. Build, tests, lints

```powershell
cargo build --release
cargo test
cargo clippy --all-targets
```

## 2. Scripted overlay scenes

```powershell
$env:YOINK_QA_SCENE="annotate"; $env:YOINK_QA_OUT="qa\renders"; .\target\release\yoink.exe
```

| Scene | Render | What it shows |
| --- | --- | --- |
| `hint` | `renders/hint.png` | Dimmed full-screen overlay before a selection, hint chip |
| `select` | `renders/select.png` | Default selection UX: 612×271 badge, 8 handles, **no magnifier lens** (off by default), tool rail in Move mode |
| `magnifier` | `renders/magnifier.png` | Same frame with Settings → Pixel magnifier switched on |
| `coach` | `renders/coach.png` | First-selection coach hint (fades out after ~5 s) |
| `annotate` | `renders/annotate.png` | Rectangle, arrow, pencil and text annotations clipped to the selection |
| `palette` | `renders/palette.png` | 8-color swatch popover (red, orange, yellow, green, blue, purple, black, white) |
| `textedit` | `renders/textedit.png` | Inline text editor (click to place, type, Enter commits) |
| `optimizing` | `renders/optimizing.png` | "Optimizing image…" progress card with Cancel |
| `uploading` | `renders/uploading.png` | "Uploading to imgbb…" progress bar, percent + bytes, spinner ring on the upload button, Cancel |
| `apikey` | `renders/apikey.png` | First-run "Connect imgbb" dialog (masked field, Show, helper copy, Get a free API key) |
| `keyerror` | `renders/keyerror.png` | Rejected key → inline error state, dialog re-opened |
| `error` | `renders/error.png` | Network failure card with Try again / Dismiss |
| `settings` | `renders/settings.png` | Settings dialog (dark): segmented hotkey + theme, switches (magnifier **off**, notification **on**), API key card |
| `settings-light` | `renders/settings-light.png` | Settings dialog (light) with the toggles flipped: magnifier **on**, notification **off** |
| `settings-dark-nokey`, `settings-light-nokey` | `renders/settings-*-nokey.png` | Settings dialog, no API key saved (dark / light) |
| `settings-dark-saved`, `settings-light-saved` | `renders/settings-*-saved.png` | Settings dialog with a saved API key — fixed key card: wrapped helper text, buttons on their own row (dark / light) |
| `settings-narrow-saved`, `settings-narrow-nokey` | `renders/settings-narrow-*.png` | Settings dialog at the narrow (~468 px) width, key saved / no key |
| `settings-startup` | `renders/settings-startup.png` | Settings with **Include mouse cursor** and **Launch Yoink when Windows starts** switched on |
| `settings-hotkey-record` | `renders/settings-hotkey-record.png` | “Change hotkey…” recorder active (waiting for the combo, Esc cancels) |
| `settings-hotkey-error` | `renders/settings-hotkey-error.png` | Inline error after a custom hotkey failed to register (old binding kept) |
| `cursor-off` | `renders/cursor-off.png` | Default capture: pointer not drawn into the frozen image |
| `cursor-on` | `renders/cursor-on.png` | **Include mouse cursor** on: the arrow is composited into the capture at its on-screen position (preview = export) |
| `textfocus` | `renders/textfocus.png` | Text tool just placed by a click: inline editor focused immediately, caret at the end |
| `esc-tray` | `renders/esc-tray.png` | Selection → `Esc` → overlay exits to the tray (desktop only, no overlay) |
| `postupload` | `renders/postupload.png` | After the upload finishes: link copied, overlay closed — just the desktop, no snipping UI |
| `live` | `renders/live.png` | `YOINK_QA_SOURCE=live`: a real desktop capture with annotations on top |
| `e2e` | `renders/e2e.png` | Desktop after a real mock upload finished (overlay closed) — see section 3 |

## 3. End-to-end upload against a local imgbb mock

```powershell
python qa\mock_imgbb.py --port 8791 --log qa\selftest\mock_e2e.log
# other terminal:
$env:YOINK_QA_SCENE="e2e"; $env:YOINK_QA_AUTOUPLOAD="1"
$env:YOINK_QA_API_KEY="0123456789abcdef0123456789abcdef"
$env:YOINK_IMGBB_ENDPOINT="http://127.0.0.1:8791/1/upload"
$env:YOINK_QA_OUT="qa\renders"
.\target\release\yoink.exe
```

The console prints the finish decision (`YOINK_QA_UPLOAD ok url=… copied=true overlay_closed=true
notify=shown` and `YOINK_QA_NOTIFY shown title="Link copied to clipboard" body=…`); QA records the
notification instead of popping a real toast. `renders/e2e.png` is the physical desktop after the
overlay closed, and `selftest/mock_e2e.log` records the received request: form-encoded body,
32-char key, base64 PNG payload (`iVBORw0K`), `name=yoink-YYYYMMDD-HHMMSS`.

## 4. Non-interactive pipeline selftest

```powershell
.\target\release\yoink.exe --selftest --out qa\selftest
```

Runs capture → programmatic 612×271 selection → annotations → PNG export → compression ladder
(incl. a synthetic noisy 1400×900 image) → upload to an in-process mock imgbb → cancellation path →
Credential Manager + DPAPI roundtrips → settings defaults/toggles → settings layout metrics →
notification gating through a mock backend → one real WinRT toast → cursor compositing (pointer
stamped into the capture and present in the exported crop) → startup Run-key write/read/remove
with cleanup → hotkey parsing/normalization/validation → Esc state machine. Artifacts:
`selftest/summary.txt`, `selftest/export.png`, `selftest/upload-result.json`.

## 5. Release-exe smoke test

See the report (`reports/YOIN-2.md`) for the recorded results of: launching to tray, `--capture`,
a second-instance launch being refused, and process cleanup.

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
| `select` | `renders/select.png` | Dragging a 612×271 region: size badge, 8 handles, magnifier with crosshair, toolbar + action bar |
| `annotate` | `renders/annotate.png` | Rectangle, arrow, pencil and text annotations clipped to the selection |
| `palette` | `renders/palette.png` | 8-color swatch popover (red, orange, yellow, green, blue, purple, black, white) |
| `textedit` | `renders/textedit.png` | Inline text editor (click to place, type, Enter commits) |
| `optimizing` | `renders/optimizing.png` | "Optimizing image…" progress card with Cancel |
| `uploading` | `renders/uploading.png` | "Uploading to imgbb…" progress bar, percent + bytes, spinner ring on the upload button, Cancel |
| `uploaded` | `renders/uploaded.png` | Result card: thumbnail, size/dimensions/savings, full link + open button, "Link copied to clipboard" |
| `apikey` | `renders/apikey.png` | First-run "Connect imgbb" dialog (masked field, Show, helper copy, Get a free API key) |
| `keyerror` | `renders/keyerror.png` | Rejected key → inline error state, dialog re-opened |
| `error` | `renders/error.png` | Network failure card with Try again / Dismiss |
| `settings` | `renders/settings.png` | Settings dialog (hotkey preset, API-key management, appearance) in dark |
| `settings-light` | `renders/settings-light.png` | Same dialog with Appearance = Light (Astryx light tokens) |
| `live` | `renders/live.png` | `YOINK_QA_SOURCE=live`: a real desktop capture with annotations on top |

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

`renders/e2e.png` is the success card produced by the real worker thread (compression → request →
response parsing → clipboard → texture thumbnail). `selftest/mock_e2e.log` records the received
request: form-encoded body, 32-char key, base64 PNG payload (`iVBORw0K`), `name=yoink-YYYYMMDD-HHMMSS`.

## 4. Non-interactive pipeline selftest

```powershell
.\target\release\yoink.exe --selftest --out qa\selftest
```

Runs capture → programmatic 612×271 selection → annotations → PNG export → compression ladder
(incl. a synthetic noisy 1400×900 image) → upload to an in-process mock imgbb → cancellation path →
Credential Manager + DPAPI roundtrips → settings roundtrip. Artifacts: `selftest/summary.txt`,
`selftest/export.png`, `selftest/upload-result.json`.

## 5. Release-exe smoke test

See the report (`reports/YOIN-2.md`) for the recorded results of: launching to tray, `--capture`,
a second-instance launch being refused, and process cleanup.

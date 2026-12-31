Yoink v1.2.8 — WebP is the upload format, plus two shortcut/text fixes.

## What's changed
- **Uploads are always WebP now** — PNG is gone from the upload path.
  - Lossless WebP first (identical pixels); if it fits the 2 MB web target, that is what goes out.
  - Otherwise lossy WebP at the highest quality that fits the target (92 → 84 → 76 → 68 → 60 → 52 → 44, full resolution), downscaling only when needed. 5 MB hard ceiling.
  - AVIF was dropped: WebP q92 came out **smaller** (1.1 MB vs 1.5 MB on the same fixture) and encodes in 0.85 s instead of 3.3 s.
- **Ctrl+C now works without a selection**: it copies the whole screen instead of silently doing nothing. Ctrl+S and Ctrl+U behave the same way.
- **Text tool focuses immediately**: picking the text tool opens a caret-ready text box (inside the selection, or centre screen) so you can type straight away.

QA: 61 tests, selftest, smoke and the overlay checks pass.

Requires Windows 10/11 x64.

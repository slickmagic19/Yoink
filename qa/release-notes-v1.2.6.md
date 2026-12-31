Yoink v1.2.6 — screenshots are compressed for the web, so uploads and links are fast.

## What's changed
- **Web-optimized compression** (desktop + Chrome extension): a full-page screenshot that used to upload at 20 MB as a raw PNG now goes out at a couple of megabytes.
  - Small captures (≤ 1 MB PNG) stay lossless PNG.
  - Anything bigger is encoded as JPEG at the highest quality that fits the **2 MB web target** (q92 → 86 → 80 → 72 → 64 → 56 → 48 at full resolution).
  - If the target can't be met at full resolution, the image is downscaled step by step until it fits. Nothing is ever uploaded above a **5 MB hard ceiling**.
- The upload dialog now says what it's doing: “Compressing the screenshot for the web (2 MB target, 5 MB max)”.

QA: 61 unit tests (including a new one that a large screenshot compresses under the 2 MB target at full resolution), selftest, smoke, overlay cover/flash and window-frame checks pass.

Requires Windows 10/11 x64.

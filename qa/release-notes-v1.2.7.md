Yoink v1.2.7 — AVIF and lossless WebP: much smaller uploads at the same quality.

## What's changed
- **AVIF encoding** in the upload pipeline: a screenshot that used to go out as a 4 MB PNG now uploads as a ~1.5 MB AVIF at full resolution and visually the same. imgbb keeps AVIF as-is instead of re-encoding it.
- **Lossless WebP pass**: before any lossy step, a large PNG is re-encoded as lossless WebP (identical pixels, usually about a third of the size). If it fits the 2 MB web target, that lossless file is what gets uploaded.
- Order of preference: PNG (≤ 1 MB, lossless) → lossless WebP (fits 2 MB) → AVIF q80 → JPEG ladder → downscale only if needed. Hard ceiling stays 5 MB.

QA: 61 tests (large-screenshot compression now lands as AVIF under the 2 MB target at full resolution), selftest, smoke, overlay cover/flash and frame checks pass.

Requires Windows 10/11 x64.

Yoink for Chrome v1.1.2 — WebP-first compression.

- Screenshots are now encoded as WebP (Chrome's native encoder, about half the size of JPEG at the same visual quality) before falling back to JPEG; PNG stays only while it is ≤ 1 MB.
- Same rules as the desktop app: 2 MB web target, 5 MB hard ceiling, downscale only if the target can't be met at full resolution.
- (Chrome's canvas cannot encode AVIF — `toBlob('image/avif')` returns a PNG — so the extension uses WebP, which imgbb serves as-is.)

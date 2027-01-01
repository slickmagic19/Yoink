Yoink for Chrome v1.1.4 — no more scrollbars in the screenshot.

- **Fixed the scrollbars baked into stitched captures**: the browser's scrollbars (vertical gutter on every tile, and a horizontal track on tiles below the fold) were being captured. They are now hidden for the duration of the capture and restored afterwards — the stitched image is page content only, like GoFullPage.
- Added a QA check on the stitched image's right edge and tile corner to catch a grey scrollbar gutter.

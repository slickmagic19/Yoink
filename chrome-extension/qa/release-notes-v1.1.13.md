Yoink for Chrome v1.1.13 — annotation tools on the result page.

- The full-page screenshot page now carries the desktop capture app's tools: Pen, Line, Arrow, Rectangle and Text, plus the 8-ink colour picker (Red, Orange, Yellow, Green, Blue, Purple, Black, White) and Undo. They live in the sticky toolbar and in the floating side rail.
- Draw directly on the preview: strokes map to the image's real pixels (CSS scale + devicePixelRatio), and text stays in the selected ink, committed with Enter or on blur (Esc cancels).
- Everything drawn is baked into the pixels used by Copy image, Save PNG and Upload to imgbb. Cropping keeps annotations applied to the cropped result, and drawing is disabled while the crop overlay is active.
- Shortcuts: 1–5 pick a tool, Ctrl+Z undoes the last mark; C still starts Crop.
- e2e draws a rectangle, an arrow and a text label, checks the overlay and the exported PNG pixels, checks Undo/Ctrl+Z, and checks annotations survive a crop.

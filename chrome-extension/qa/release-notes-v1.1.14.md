Yoink for Chrome v1.1.14 — the floating side rail is gone.

- The sticky top toolbar now carries every action on its own: Crop, Copy image, Save PNG, Upload to imgbb, plus Pen, Line, Arrow, Rectangle, Text, the ink picker and Undo. The redundant right-edge rail (markup, styles, listeners and its `refreshSideRail` logic) has been removed.
- Nothing was dropped: every rail button was a duplicate of a toolbar button, and the ink palette now always opens next to its toolbar swatch.
- e2e keeps the sticky-toolbar check on a tall screenshot and adds one that scrolls 1400 px down and verifies all 13 toolbar controls stay in view, enabled (Undo waiting for its first mark) and hit-testable, plus a guard that no fixed right-edge rail element exists. The `result-rail` renders were removed and the rest were regenerated.

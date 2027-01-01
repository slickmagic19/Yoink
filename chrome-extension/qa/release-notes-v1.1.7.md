Yoink for Chrome v1.1.7 — update check runs every time the popup opens.

- The check was throttled for 6 hours, so a "no update yet" answer cached right before a release could hide the banner for hours. The popup now asks GitHub every time it opens (still a tiny feed request).

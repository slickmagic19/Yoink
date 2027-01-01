Yoink for Chrome v1.1.11 — the update download actually goes through now.

- "Update failed: Failed to fetch" came from the release download: GitHub redirects the zip to `release-assets.githubusercontent.com`, and the extension had no host permission for that host, so the request was blocked. Added `https://*.githubusercontent.com/*` to the host permissions.
- If a download ever fails, the update page now names the release page so you can grab the zip manually.

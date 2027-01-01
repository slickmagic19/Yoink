Yoink for Chrome v1.1.5 — in-extension updates.

- **Update banner in the popup**: Yoink checks the GitHub releases feed (cached for 6 hours) and, when a newer extension build exists, shows "Update vX is available" with an **Update** button.
- **One-click update**: the first time you click Update, Chrome asks you to pick the extension folder once. From then on Yoink downloads the release zip itself, unpacks it and writes the files straight into that folder, then reloads the extension — no more manual zip downloads.
- Chrome does not auto-update extensions loaded unpacked, which is why the extension does this itself.

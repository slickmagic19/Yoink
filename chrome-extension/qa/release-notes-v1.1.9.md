Yoink for Chrome v1.1.9 — updates run in their own tab (folder picker fixed).

- The Update button now opens a small "Yoink update" tab instead of doing the work inside the popup. Chrome closes a popup as soon as the folder picker takes focus, which aborted the picker ("The user aborted a request") — in a tab it works.
- The update tab shows current → new version, asks for the extension folder the first time, downloads, writes the files and reloads the extension.

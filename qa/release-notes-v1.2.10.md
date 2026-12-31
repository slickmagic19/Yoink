Yoink v1.2.10 — the update check no longer hits GitHub's 403.

## What's changed
- **Fixed “Update check failed — GitHub returned HTTP 403”**: the check was calling the GitHub REST API, which allows only 60 anonymous requests per hour per address, so it kept running out. It now reads the version from GitHub's web `releases/latest` redirect (no API quota) and builds the `yoink.exe` download link from the tag.
- Release notes are fetched from the REST API only when there is actually a newer version to install, and the API stays as a fallback if the web endpoint changes shape.
- New `yoink --update-check` CLI prints the result of a real check, used to verify this release.

QA: 64 tests (including a new redirect/ tag parse test), a live check against GitHub (`latest 1.2.9`, correct download URL), selftest and smoke pass.

Requires Windows 10/11 x64.

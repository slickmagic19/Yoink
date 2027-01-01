Yoink for Chrome v1.1.6 — the popup footer shows the real version.

- The footer used to be a hardcoded "v1.0.0 · Yoink"; it now reads the shipped manifest, so it always shows the version you're running (v1.1.6 today).
- e2e asserts the footer matches the manifest version.

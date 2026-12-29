//! Post-upload Windows toast notification.
//!
//! The decision logic is pure (and unit-tested); the platform call is a thin
//! wrapper over the WinRT toast API (`winrt-notification`). Delivery is
//! best-effort: a failure never affects the upload or the clipboard.

/// What happened when Yoink tried to notify the user after a successful upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifyOutcome {
    SkippedBySetting,
    SkippedNoLink,
    Shown,
    Failed(String),
}

impl NotifyOutcome {
    pub fn label(&self) -> String {
        match self {
            NotifyOutcome::SkippedBySetting => "skipped-by-setting".to_owned(),
            NotifyOutcome::SkippedNoLink => "skipped-no-link".to_owned(),
            NotifyOutcome::Shown => "shown".to_owned(),
            NotifyOutcome::Failed(e) => format!("failed: {e}"),
        }
    }
}

/// Title and body for the post-upload toast. The body is the link.
pub fn toast_text(copied: bool, url: &str) -> (&'static str, &str) {
    if copied {
        ("Link copied to clipboard", url)
    } else {
        ("Screenshot uploaded to imgbb", url)
    }
}

/// Pure gate: only notify when the user enabled it and there is a link to show.
pub fn should_notify(enabled: bool, url: &str) -> bool {
    enabled && !url.trim().is_empty()
}

/// Something that can deliver a toast (real WinRT toast, or a recorder in QA).
pub trait ToastBackend: Send + Sync {
    fn show(&self, title: &str, body: &str) -> Result<(), String>;
}

/// The real Windows toast notification.
pub struct WindowsToast;

impl ToastBackend for WindowsToast {
    fn show(&self, title: &str, body: &str) -> Result<(), String> {
        show_windows_toast(title, body)
    }
}

/// Decides whether to notify and delivers through `backend`. Never panics.
pub fn deliver(enabled: bool, copied: bool, url: &str, backend: &dyn ToastBackend) -> NotifyOutcome {
    if !should_notify(enabled, url) {
        return if enabled && url.trim().is_empty() {
            NotifyOutcome::SkippedNoLink
        } else {
            NotifyOutcome::SkippedBySetting
        };
    }
    let (title, body) = toast_text(copied, url);
    match backend.show(title, body) {
        Ok(()) => NotifyOutcome::Shown,
        Err(e) => NotifyOutcome::Failed(e),
    }
}

#[cfg(windows)]
pub fn show_windows_toast(title: &str, body: &str) -> Result<(), String> {
    use winrt_notification::{Duration, Toast};
    Toast::new(Toast::POWERSHELL_APP_ID)
        .title(title)
        .text1(body)
        .duration(Duration::Short)
        .show()
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub fn show_windows_toast(_title: &str, _body: &str) -> Result<(), String> {
    Err("Windows notifications are only available on Windows".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        calls: Mutex<Vec<(String, String)>>,
        fail: bool,
    }

    impl ToastBackend for Recorder {
        fn show(&self, title: &str, body: &str) -> Result<(), String> {
            self.calls.lock().unwrap().push((title.to_owned(), body.to_owned()));
            if self.fail {
                Err("toast unavailable".to_owned())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn gating_respects_setting_and_empty_link() {
        assert!(!should_notify(false, "https://i.ibb.co/x/y.png"));
        assert!(!should_notify(true, "   "));
        assert!(should_notify(true, "https://i.ibb.co/x/y.png"));
    }

    #[test]
    fn delivers_title_and_link_when_enabled() {
        let rec = Recorder::default();
        let out = deliver(true, true, "https://i.ibb.co/abc/yoink.png", &rec);
        assert_eq!(out, NotifyOutcome::Shown);
        let calls = rec.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "Link copied to clipboard");
        assert_eq!(calls[0].1, "https://i.ibb.co/abc/yoink.png");
    }

    #[test]
    fn disabled_setting_never_calls_backend() {
        let rec = Recorder::default();
        let out = deliver(false, true, "https://i.ibb.co/abc/yoink.png", &rec);
        assert_eq!(out, NotifyOutcome::SkippedBySetting);
        assert!(rec.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn copy_failure_changes_title_but_still_shares_link() {
        let rec = Recorder::default();
        let out = deliver(true, false, "https://i.ibb.co/abc/yoink.png", &rec);
        assert_eq!(out, NotifyOutcome::Shown);
        assert_eq!(rec.calls.lock().unwrap()[0].0, "Screenshot uploaded to imgbb");
        assert_eq!(toast_text(false, "u").0, "Screenshot uploaded to imgbb");
        assert_eq!(toast_text(true, "u").0, "Link copied to clipboard");
    }

    #[test]
    fn backend_failure_is_reported_not_panicked() {
        let rec = Recorder { calls: Mutex::new(Vec::new()), fail: true };
        let out = deliver(true, true, "https://i.ibb.co/abc/yoink.png", &rec);
        assert_eq!(out, NotifyOutcome::Failed("toast unavailable".to_owned()));
        assert_eq!(out.label(), "failed: toast unavailable");
    }
}

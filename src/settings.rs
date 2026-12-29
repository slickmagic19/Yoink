//! User settings stored at `%APPDATA%\Yoink\settings.json`.
//! Holds the capture hotkey choice, appearance and the UX toggles.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Pixel magnifier lens while selecting / resizing. Off by default.
    #[serde(default = "default_magnifier")]
    pub magnifier: bool,
    /// Show a native Windows notification once the upload link is on the clipboard.
    #[serde(default = "default_notify_on_upload")]
    pub notify_on_upload: bool,
    /// Draw the mouse pointer into the frozen screenshot (copies/saves/uploads include it).
    #[serde(default = "default_capture_cursor")]
    pub capture_cursor: bool,
}

fn default_hotkey() -> String {
    "prtsc".to_owned()
}

fn default_theme() -> String {
    "system".to_owned()
}

fn default_magnifier() -> bool {
    false
}

fn default_notify_on_upload() -> bool {
    true
}

fn default_capture_cursor() -> bool {
    false
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: default_hotkey(),
            theme: default_theme(),
            magnifier: default_magnifier(),
            notify_on_upload: default_notify_on_upload(),
            capture_cursor: default_capture_cursor(),
        }
    }
}

/// (id, label) for the capture hotkey choices in Settings.
pub const HOTKEY_PRESETS: [(&str, &str); 4] = [
    ("prtsc", "PrtSc"),
    ("ctrl_shift_y", "Ctrl+Shift+Y"),
    ("f9", "F9"),
    ("ctrl_shift_p", "Ctrl+Shift+P"),
];

pub const THEME_PRESETS: [(&str, &str); 3] = [("system", "System"), ("light", "Light"), ("dark", "Dark")];

pub fn dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Yoink")
}

pub fn path() -> PathBuf {
    dir().join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
        .unwrap_or_default()
}

pub fn save(settings: &Settings) -> Result<(), String> {
    let path = path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| format!("could not write {}: {e}", path.display()))
}

/// Reads Windows' `AppsUseLightTheme` preference. Falls back to dark.
pub fn system_prefers_light() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "/v",
                "AppsUseLightTheme",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Ok(o) = output {
            let text = String::from_utf8_lossy(&o.stdout);
            if let Some(pos) = text.find("0x") {
                let rest = &text[pos..];
                return !rest.starts_with("0x0");
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Resolves the `theme` setting ("system" | "light" | "dark") to "light" or "dark".
pub fn resolve_theme(setting: &str) -> &'static str {
    match setting {
        "light" => "light",
        "dark" => "dark",
        _ => {
            if system_prefers_light() {
                "light"
            } else {
                "dark"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_ux_decisions() {
        let s = Settings::default();
        assert_eq!(s.hotkey, "prtsc");
        assert_eq!(s.theme, "system");
        assert!(!s.magnifier, "pixel magnifier is off by default");
        assert!(s.notify_on_upload, "upload notification is on by default");
        assert!(!s.capture_cursor, "cursor capture is off by default");
    }

    #[test]
    fn older_settings_files_get_new_defaults() {
        let legacy = r#"{"hotkey":"f9","theme":"light"}"#;
        let s: Settings = serde_json::from_str(legacy).unwrap();
        assert_eq!(s.hotkey, "f9");
        assert_eq!(s.theme, "light");
        assert!(!s.magnifier);
        assert!(s.notify_on_upload);
        assert!(!s.capture_cursor);
    }

    #[test]
    fn toggles_roundtrip_through_json() {
        let s = Settings { magnifier: true, notify_on_upload: false, capture_cursor: true, ..Settings::default() };
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
        assert!(back.magnifier);
        assert!(!back.notify_on_upload);
        assert!(back.capture_cursor);
    }

    #[test]
    fn theme_setting_resolves_explicit_values() {
        assert_eq!(resolve_theme("light"), "light");
        assert_eq!(resolve_theme("dark"), "dark");
        assert!(matches!(resolve_theme("system"), "light" | "dark"));
    }
}

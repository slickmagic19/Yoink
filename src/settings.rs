//! User settings stored at `%APPDATA%\Yoink\settings.json`.
//! Holds the capture hotkey choice and the appearance preference.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    #[serde(default = "default_theme")]
    pub theme: String,
}

fn default_hotkey() -> String {
    "prtsc".to_owned()
}

fn default_theme() -> String {
    "system".to_owned()
}

impl Default for Settings {
    fn default() -> Self {
        Self { hotkey: default_hotkey(), theme: default_theme() }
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

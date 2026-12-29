//! Keyboard combo parsing, normalization and validation for the custom
//! capture hotkey. Pure logic (no OS calls) so it can be unit-tested.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComboKey {
    Letter(char),
    Digit(u8),
    Function(u8),
    PrintScreen,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Space,
    Tab,
    Enter,
    Backspace,
    Up,
    Down,
    Left,
    Right,
}

impl ComboKey {
    pub fn label(&self) -> String {
        match self {
            ComboKey::Letter(c) => c.to_string(),
            ComboKey::Digit(d) => d.to_string(),
            ComboKey::Function(n) => format!("F{n}"),
            ComboKey::PrintScreen => "PrtSc".to_owned(),
            ComboKey::Insert => "Insert".to_owned(),
            ComboKey::Delete => "Delete".to_owned(),
            ComboKey::Home => "Home".to_owned(),
            ComboKey::End => "End".to_owned(),
            ComboKey::PageUp => "PageUp".to_owned(),
            ComboKey::PageDown => "PageDown".to_owned(),
            ComboKey::Space => "Space".to_owned(),
            ComboKey::Tab => "Tab".to_owned(),
            ComboKey::Enter => "Enter".to_owned(),
            ComboKey::Backspace => "Backspace".to_owned(),
            ComboKey::Up => "Up".to_owned(),
            ComboKey::Down => "Down".to_owned(),
            ComboKey::Left => "Left".to_owned(),
            ComboKey::Right => "Right".to_owned(),
        }
    }

    /// Keys that are acceptable without a modifier (function keys and PrtSc).
    pub fn is_bare_allowed(&self) -> bool {
        matches!(self, ComboKey::Function(_) | ComboKey::PrintScreen)
    }

    pub fn from_label(raw: &str) -> Option<Self> {
        let token = raw.trim();
        if token.is_empty() {
            return None;
        }
        let upper = token.to_ascii_uppercase();
        let mut chars = upper.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            if c.is_ascii_alphabetic() {
                return Some(ComboKey::Letter(c));
            }
            if c.is_ascii_digit() {
                return Some(ComboKey::Digit(c as u8 - b'0'));
            }
        }
        if let Some(rest) = upper.strip_prefix('F') {
            if let Ok(n) = rest.parse::<u8>() {
                if (1..=24).contains(&n) {
                    return Some(ComboKey::Function(n));
                }
            }
        }
        match upper.as_str() {
            "PRTSC" | "PRINTSCREEN" | "PRTSCREEN" | "PRINT" => Some(ComboKey::PrintScreen),
            "INSERT" | "INS" => Some(ComboKey::Insert),
            "DELETE" | "DEL" => Some(ComboKey::Delete),
            "HOME" => Some(ComboKey::Home),
            "END" => Some(ComboKey::End),
            "PAGEUP" | "PGUP" => Some(ComboKey::PageUp),
            "PAGEDOWN" | "PGDN" => Some(ComboKey::PageDown),
            "SPACE" | "SPACEBAR" => Some(ComboKey::Space),
            "TAB" => Some(ComboKey::Tab),
            "ENTER" | "RETURN" => Some(ComboKey::Enter),
            "BACKSPACE" | "BACK" => Some(ComboKey::Backspace),
            "UP" | "ARROWUP" => Some(ComboKey::Up),
            "DOWN" | "ARROWDOWN" => Some(ComboKey::Down),
            "LEFT" | "ARROWLEFT" => Some(ComboKey::Left),
            "RIGHT" | "ARROWRIGHT" => Some(ComboKey::Right),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: ComboKey,
}

impl KeyCombo {
    pub fn new(key: ComboKey, ctrl: bool, alt: bool, shift: bool, win: bool) -> Self {
        Self { ctrl, alt, shift, win, key }
    }

    pub fn has_modifier(&self) -> bool {
        self.ctrl || self.alt || self.shift || self.win
    }

    /// Canonical storage/display form: `Ctrl+Alt+Shift+Win+Key`.
    pub fn canonical(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_owned());
        }
        if self.alt {
            parts.push("Alt".to_owned());
        }
        if self.shift {
            parts.push("Shift".to_owned());
        }
        if self.win {
            parts.push("Win".to_owned());
        }
        parts.push(self.key.label());
        parts.join("+")
    }

    /// Parses a loose combo like `shift + ctrl + y` into a canonical order.
    pub fn parse(spec: &str) -> Result<Self, String> {
        let mut combo = KeyCombo { ctrl: false, alt: false, shift: false, win: false, key: ComboKey::Space };
        let mut key: Option<ComboKey> = None;
        for raw in spec.split('+') {
            let token = raw.trim();
            if token.is_empty() {
                return Err(format!("\"{spec}\" isn't a valid hotkey"));
            }
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "ctl" => combo.ctrl = true,
                "alt" => combo.alt = true,
                "shift" => combo.shift = true,
                "win" | "windows" | "super" | "meta" => combo.win = true,
                _ => {
                    let Some(k) = ComboKey::from_label(token) else {
                        return Err(format!("\"{token}\" isn't a supported key"));
                    };
                    if key.replace(k).is_some() {
                        return Err(format!("\"{spec}\" has more than one key"));
                    }
                }
            }
        }
        let Some(k) = key else {
            return Err("A hotkey needs a key in addition to modifiers".to_owned());
        };
        combo.key = k;
        Ok(combo)
    }

    /// Rejects bare typing keys and shortcuts Windows has reserved.
    pub fn validate(&self) -> Result<(), String> {
        if !self.has_modifier() && !self.key.is_bare_allowed() {
            return Err("Add Ctrl, Alt, Shift or Win — or pick a function key like F9.".to_owned());
        }
        let canonical = self.canonical();
        const RESERVED: [&str; 4] = ["Alt+F4", "Win+L", "Alt+Tab", "Ctrl+Alt+Delete"];
        if RESERVED.iter().any(|r| *r == canonical) {
            return Err(format!("{canonical} is reserved by Windows. Pick another combo."));
        }
        Ok(())
    }
}

impl fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.canonical())
    }
}

/// The canonical combos bound by a Settings preset id.
pub fn preset_combos(preset: &str) -> Option<Vec<&'static str>> {
    match preset {
        "prtsc" => Some(vec!["PrtSc", "Ctrl+Shift+Y"]),
        "ctrl_shift_y" => Some(vec!["Ctrl+Shift+Y"]),
        "f9" => Some(vec!["F9"]),
        "ctrl_shift_p" => Some(vec!["Ctrl+Shift+P"]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes_modifier_order() {
        let c = KeyCombo::parse("shift + ctrl + y").unwrap();
        assert_eq!(c.canonical(), "Ctrl+Shift+Y");
        assert!(c.ctrl && c.shift && !c.alt && !c.win);
        assert_eq!(c.key, ComboKey::Letter('Y'));
    }

    #[test]
    fn canonical_roundtrips() {
        for spec in ["Ctrl+Shift+Y", "F9", "PrtSc", "Ctrl+Alt+Shift+Win+K", "Alt+8"] {
            let c = KeyCombo::parse(spec).unwrap();
            let again = KeyCombo::parse(&c.canonical()).unwrap();
            assert_eq!(c, again, "roundtrip failed for {spec}");
        }
        assert_eq!(KeyCombo::parse("PrintScreen").unwrap().canonical(), "PrtSc");
        assert_eq!(KeyCombo::parse("ctrl+5").unwrap().canonical(), "Ctrl+5");
    }

    #[test]
    fn parses_function_keys_and_rejects_unknown() {
        assert_eq!(KeyCombo::parse("F12").unwrap().key, ComboKey::Function(12));
        assert_eq!(KeyCombo::parse("f24").unwrap().canonical(), "F24");
        assert!(KeyCombo::parse("F25").is_err());
        assert!(KeyCombo::parse("Ctrl+Nope").is_err());
        assert!(KeyCombo::parse("Ctrl+Shift").is_err(), "bare modifiers are rejected");
        assert!(KeyCombo::parse("").is_err());
    }

    #[test]
    fn validation_requires_modifier_unless_function_key() {
        assert!(KeyCombo::parse("A").unwrap().validate().is_err());
        assert!(KeyCombo::parse("5").unwrap().validate().is_err());
        assert!(KeyCombo::parse("Space").unwrap().validate().is_err());
        assert!(KeyCombo::parse("F9").unwrap().validate().is_ok());
        assert!(KeyCombo::parse("F1").unwrap().validate().is_ok());
        assert!(KeyCombo::parse("PrtSc").unwrap().validate().is_ok());
        assert!(KeyCombo::parse("Ctrl+Shift+A").unwrap().validate().is_ok());
        assert!(KeyCombo::parse("Alt+X").unwrap().validate().is_ok());
    }

    #[test]
    fn validation_rejects_reserved_windows_combos() {
        assert!(KeyCombo::parse("Alt+F4").unwrap().validate().is_err());
        assert!(KeyCombo::parse("Win+L").unwrap().validate().is_err());
        assert!(KeyCombo::parse("Ctrl+Alt+Shift+Q").unwrap().validate().is_ok());
    }

    #[test]
    fn parse_then_validate_returns_canonical_form() {
        let combo = KeyCombo::parse("shift+ctrl+x").unwrap();
        combo.validate().unwrap();
        assert_eq!(combo.canonical(), "Ctrl+Shift+X");
        assert!(KeyCombo::parse("x").unwrap().validate().is_err());
    }

    #[test]
    fn presets_resolve_to_their_bindings() {
        assert_eq!(preset_combos("prtsc").unwrap(), vec!["PrtSc", "Ctrl+Shift+Y"]);
        assert_eq!(preset_combos("f9").unwrap(), vec!["F9"]);
        assert!(preset_combos("custom").is_none());
    }
}

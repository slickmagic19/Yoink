//! Global hotkeys + system tray icon.
//!
//! Yoink lives in the tray. The capture hotkey (a built-in preset or a custom
//! combo recorded in Settings) opens the overlay; the tray menu can capture,
//! open Settings, forget the saved imgbb key, or quit.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::Context;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::keycombo::{self, ComboKey, KeyCombo};

pub const MENU_CAPTURE: &str = "yoink.capture";
pub const MENU_SETTINGS: &str = "yoink.settings";
pub const MENU_FORGET_KEY: &str = "yoink.forget-key";
pub const MENU_UPDATE: &str = "yoink.update";
pub const MENU_QUIT: &str = "yoink.quit";

fn key_code(key: ComboKey) -> Code {
    match key {
        ComboKey::Letter(c) => match c {
            'A' => Code::KeyA,
            'B' => Code::KeyB,
            'C' => Code::KeyC,
            'D' => Code::KeyD,
            'E' => Code::KeyE,
            'F' => Code::KeyF,
            'G' => Code::KeyG,
            'H' => Code::KeyH,
            'I' => Code::KeyI,
            'J' => Code::KeyJ,
            'K' => Code::KeyK,
            'L' => Code::KeyL,
            'M' => Code::KeyM,
            'N' => Code::KeyN,
            'O' => Code::KeyO,
            'P' => Code::KeyP,
            'Q' => Code::KeyQ,
            'R' => Code::KeyR,
            'S' => Code::KeyS,
            'T' => Code::KeyT,
            'U' => Code::KeyU,
            'V' => Code::KeyV,
            'W' => Code::KeyW,
            'X' => Code::KeyX,
            'Y' => Code::KeyY,
            _ => Code::KeyZ,
        },
        ComboKey::Digit(d) => match d {
            0 => Code::Digit0,
            1 => Code::Digit1,
            2 => Code::Digit2,
            3 => Code::Digit3,
            4 => Code::Digit4,
            5 => Code::Digit5,
            6 => Code::Digit6,
            7 => Code::Digit7,
            8 => Code::Digit8,
            _ => Code::Digit9,
        },
        ComboKey::Function(n) => match n {
            1 => Code::F1,
            2 => Code::F2,
            3 => Code::F3,
            4 => Code::F4,
            5 => Code::F5,
            6 => Code::F6,
            7 => Code::F7,
            8 => Code::F8,
            9 => Code::F9,
            10 => Code::F10,
            11 => Code::F11,
            12 => Code::F12,
            13 => Code::F13,
            14 => Code::F14,
            15 => Code::F15,
            16 => Code::F16,
            17 => Code::F17,
            18 => Code::F18,
            19 => Code::F19,
            20 => Code::F20,
            21 => Code::F21,
            22 => Code::F22,
            23 => Code::F23,
            _ => Code::F24,
        },
        ComboKey::PrintScreen => Code::PrintScreen,
        ComboKey::Insert => Code::Insert,
        ComboKey::Delete => Code::Delete,
        ComboKey::Home => Code::Home,
        ComboKey::End => Code::End,
        ComboKey::PageUp => Code::PageUp,
        ComboKey::PageDown => Code::PageDown,
        ComboKey::Space => Code::Space,
        ComboKey::Tab => Code::Tab,
        ComboKey::Enter => Code::Enter,
        ComboKey::Backspace => Code::Backspace,
        ComboKey::Up => Code::ArrowUp,
        ComboKey::Down => Code::ArrowDown,
        ComboKey::Left => Code::ArrowLeft,
        ComboKey::Right => Code::ArrowRight,
    }
}

pub fn hotkey_for_combo(combo: &KeyCombo) -> HotKey {
    let mut mods = Modifiers::empty();
    if combo.ctrl {
        mods |= Modifiers::CONTROL;
    }
    if combo.alt {
        mods |= Modifiers::ALT;
    }
    if combo.shift {
        mods |= Modifiers::SHIFT;
    }
    if combo.win {
        mods |= Modifiers::META;
    }
    HotKey::new(if mods.is_empty() { None } else { Some(mods) }, key_code(combo.key))
}

/// Resolves a Settings hotkey spec — a preset id (`prtsc`, `ctrl_shift_y`, `f9`,
/// `ctrl_shift_p`) or a canonical custom combo like `Ctrl+Shift+X` — to the
/// concrete global hotkeys and their display labels.
pub fn bindings_for(spec: &str) -> Result<Vec<(HotKey, String)>, String> {
    if let Some(combos) = keycombo::preset_combos(spec) {
        let mut out = Vec::new();
        for c in combos {
            let kc = KeyCombo::parse(c).map_err(|e| e.to_string())?;
            out.push((hotkey_for_combo(&kc), kc.canonical()));
        }
        return Ok(out);
    }
    let kc = KeyCombo::parse(spec)?;
    kc.validate()?;
    Ok(vec![(hotkey_for_combo(&kc), kc.canonical())])
}

/// Replaces `current` bindings with `next` using the injected register/unregister
/// calls. On a failure:
/// - in `strict` mode (custom hotkeys) everything new is removed and the old
///   bindings are restored before returning `Err(message)`;
/// - otherwise (presets) successful bindings are kept, and if nothing at all
///   registered the old bindings are restored and `Err` is returned.
///
/// On success returns `Ok(failed_labels)` (partial failures only happen for presets).
pub fn swap_hotkeys<B: Clone>(
    current: &mut Vec<(B, String)>,
    next: Vec<(B, String)>,
    strict: bool,
    register: &mut dyn FnMut(&B) -> Result<(), String>,
    unregister: &mut dyn FnMut(&B),
) -> Result<Vec<String>, String> {
    let old = std::mem::take(current);
    for (b, _) in &old {
        unregister(b);
    }
    let mut added: Vec<(B, String)> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    let mut failed_labels: Vec<String> = Vec::new();
    for (b, label) in next {
        match register(&b) {
            Ok(()) => added.push((b, label)),
            Err(e) => {
                let text = e.to_string();
                if text.to_ascii_lowercase().contains("already") {
                    failures.push(format!("{label} is already in use by another app"));
                } else {
                    failures.push(format!("{label} ({text})"));
                }
                failed_labels.push(label);
            }
        }
    }
    if !failures.is_empty() && (strict || added.is_empty()) {
        for (b, _) in &added {
            unregister(b);
        }
        let mut restored = Vec::new();
        for (b, label) in old {
            if register(&b).is_ok() {
                restored.push((b, label));
            }
        }
        *current = restored;
        return Err(failures.join(", "));
    }
    *current = added;
    Ok(failed_labels)
}

type TrayParts = (TrayIcon, Menu, Vec<MenuItem>, MenuItem);

pub struct Hooks {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    tray: Option<TrayIcon>,
    _menu: Option<Menu>,
    _items: Vec<MenuItem>,
    update_item: Option<MenuItem>,
    update_version: Option<String>,
    pub capture_flag: Arc<AtomicBool>,
    pub hotkeys: Vec<String>,
    pub last_error: Option<String>,
}

impl Hooks {
    pub fn init(ctx: &Context, hotkey_spec: &str) -> Self {
        let capture_flag = Arc::new(AtomicBool::new(false));
        let mut manager = None;
        let mut last_error = None;

        match GlobalHotKeyManager::new() {
            Ok(m) => {
                let flag = capture_flag.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let rx = GlobalHotKeyEvent::receiver();
                    while let Ok(event) = rx.recv() {
                        if event.state() == HotKeyState::Pressed {
                            flag.store(true, Ordering::SeqCst);
                            ctx.request_repaint();
                        }
                    }
                });
                manager = Some(m);
            }
            Err(e) => last_error = Some(format!("Global hotkeys unavailable: {e}")),
        }

        let mut hooks = Hooks {
            manager,
            registered: Vec::new(),
            tray: None,
            _menu: None,
            _items: Vec::new(),
            update_item: None,
            update_version: None,
            capture_flag,
            hotkeys: Vec::new(),
            last_error,
        };
        hooks.apply_hotkey(hotkey_spec);

        match Self::build_tray(&hooks.hotkeys) {
            Ok((t, m, i, u)) => {
                hooks.tray = Some(t);
                hooks._menu = Some(m);
                hooks._items = i;
                hooks.update_item = Some(u);
            }
            Err(e) => eprintln!("yoink: tray icon unavailable: {e}"),
        }
        hooks
    }

    /// (Re)registers the hotkeys for a Settings preset id, keeping whatever
    /// registered (PrtSc may be owned by Windows' Snipping Tool while the
    /// Ctrl+Shift+Y fallback still works).
    pub fn apply_hotkey(&mut self, spec: &str) -> Vec<String> {
        match self.try_apply(spec, false) {
            Ok(active) => active,
            Err(_) => self.hotkeys.clone(),
        }
    }

    /// Tries to switch to a new spec. `strict` (custom hotkeys) rolls back to
    /// the previous binding on any failure and returns the error.
    pub fn try_apply(&mut self, spec: &str, strict: bool) -> Result<Vec<String>, String> {
        self.last_error = None;
        let next = bindings_for(spec)?;
        let Some(manager) = &self.manager else {
            let msg = "Global hotkeys are unavailable on this system".to_owned();
            self.last_error = Some(msg.clone());
            return Err(msg);
        };
        let mut current: Vec<(HotKey, String)> = self
            .registered
            .drain(..)
            .zip(self.hotkeys.drain(..))
            .collect();
        let mut register = |hk: &HotKey| manager.register(*hk).map_err(|e| e.to_string());
        let mut unregister = |hk: &HotKey| {
            let _ = manager.unregister(*hk);
        };
        let outcome = swap_hotkeys(&mut current, next, strict, &mut register, &mut unregister);
        self.registered = current.iter().map(|(hk, _)| *hk).collect();
        self.hotkeys = current.into_iter().map(|(_, label)| label).collect();
        self.update_tray_tooltip();
        match outcome {
            Ok(failed) => {
                if !failed.is_empty() {
                    self.last_error = Some(format!("Couldn't register {}", failed.join(", ")));
                }
                Ok(self.hotkeys.clone())
            }
            Err(msg) => {
                self.last_error = Some(format!("Couldn't register {msg}"));
                Err(msg)
            }
        }
    }

    /// Shows (or clears) the "update available" state in the tray: the menu item
    /// becomes "Update to vX…" and the tooltip names the new version.
    pub fn set_update_available(&mut self, version: Option<&str>) {
        if self.update_version.as_deref() == version {
            return;
        }
        self.update_version = version.map(str::to_owned);
        if let Some(item) = &self.update_item {
            let label = match version {
                Some(v) => format!("Update to v{v}…"),
                None => "Check for updates…".to_owned(),
            };
            item.set_text(label);
        }
        self.update_tray_tooltip();
    }

    fn update_tray_tooltip(&self) {
        if let Some(t) = &self.tray {
            let capture = if self.hotkeys.is_empty() {
                "click the tray icon to capture".to_owned()
            } else {
                format!("{} to capture", self.hotkeys.join(" / "))
            };
            let tip = match &self.update_version {
                Some(v) => format!("Yoink — update v{v} available · {capture}"),
                None => format!("Yoink — {capture}"),
            };
            let _ = t.set_tooltip(Some(tip));
        }
    }

    fn build_tray(hotkeys: &[String]) -> Result<TrayParts, Box<dyn std::error::Error>> {
        let rgba = crate::icons::tray_icon(32);
        let icon = Icon::from_rgba(rgba, 32, 32)?;
        let menu = Menu::new();
        let capture_item = MenuItem::with_id(MENU_CAPTURE, "Capture region", true, None);
        let settings_item = MenuItem::with_id(MENU_SETTINGS, "Settings…", true, None);
        let update_item = MenuItem::with_id(MENU_UPDATE, "Check for updates…", true, None);
        let forget_item = MenuItem::with_id(MENU_FORGET_KEY, "Forget saved imgbb key", true, None);
        let quit_item = MenuItem::with_id(MENU_QUIT, "Quit Yoink", true, None);
        menu.append_items(&[
            &capture_item,
            &settings_item,
            &update_item,
            &PredefinedMenuItem::separator(),
            &forget_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ])?;
        let tooltip = if hotkeys.is_empty() {
            "Yoink — click the tray icon to capture".to_owned()
        } else {
            format!("Yoink — {} to capture", hotkeys.join(" / "))
        };
        let tray = TrayIconBuilder::new()
            .with_tooltip(tooltip)
            .with_icon(icon)
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(false)
            .build()?;
        Ok((tray, menu, vec![capture_item, settings_item, forget_item, quit_item], update_item))
    }

    /// Drains tray/menu events; returns menu actions for the app to apply.
    pub fn poll(&self) -> Vec<String> {
        let mut actions = Vec::new();
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            actions.push(ev.id.0.clone());
        }
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            match ev {
                TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } => actions.push(MENU_CAPTURE.to_owned()),
                TrayIconEvent::DoubleClick { .. } => actions.push(MENU_CAPTURE.to_owned()),
                _ => {}
            }
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bind(spec: &str) -> Vec<(String, String)> {
        bindings_for(spec)
            .unwrap()
            .into_iter()
            .map(|(hk, label)| (format!("{hk:?}"), label))
            .collect()
    }

    #[test]
    fn preset_bindings_keep_fallback_for_prtsc() {
        let labels: Vec<String> = bind("prtsc").into_iter().map(|(_, l)| l).collect();
        assert_eq!(labels, vec!["PrtSc", "Ctrl+Shift+Y"]);
        assert_eq!(bind("f9").len(), 1);
        assert_eq!(bind("f9")[0].1, "F9");
        assert_eq!(bind("ctrl_shift_p")[0].1, "Ctrl+Shift+P");
    }

    #[test]
    fn custom_spec_resolves_to_a_single_binding() {
        let b = bind("Ctrl+Shift+X");
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].1, "Ctrl+Shift+X");
        assert!(bindings_for("X").is_err(), "bare typing keys are rejected");
        assert!(bindings_for("Alt+F4").is_err(), "reserved combos are rejected");
    }

    #[test]
    fn strict_swap_rolls_back_and_restores_old_binding_on_failure() {
        let mut current: Vec<(String, String)> = vec![("old".to_owned(), "Ctrl+Shift+Y".to_owned())];
        let active = std::cell::RefCell::new(vec!["old".to_owned()]);
        let mut register = |b: &String| -> Result<(), String> {
            if b == "taken" {
                Err("hotkey already registered".to_owned())
            } else {
                active.borrow_mut().push(b.clone());
                Ok(())
            }
        };
        let mut unregister = |b: &String| active.borrow_mut().retain(|a| a != b);
        let next = vec![("taken".to_owned(), "Ctrl+Shift+T".to_owned())];
        let err = swap_hotkeys(&mut current, next, true, &mut register, &mut unregister).unwrap_err();
        assert!(err.contains("already in use by another app"), "got: {err}");
        assert_eq!(current, vec![("old".to_owned(), "Ctrl+Shift+Y".to_owned())]);
        assert_eq!(*active.borrow(), vec!["old".to_owned()], "old binding must be active again");
    }

    #[test]
    fn strict_swap_succeeds_and_replaces_binding() {
        let mut current: Vec<(String, String)> = vec![("old".to_owned(), "PrtSc".to_owned())];
        let active = std::cell::RefCell::new(vec!["old".to_owned()]);
        let mut register = |b: &String| -> Result<(), String> {
            active.borrow_mut().push(b.clone());
            Ok(())
        };
        let mut unregister = |b: &String| active.borrow_mut().retain(|a| a != b);
        let next = vec![("new".to_owned(), "Ctrl+Alt+Q".to_owned())];
        let failed = swap_hotkeys(&mut current, next, true, &mut register, &mut unregister).unwrap();
        assert!(failed.is_empty());
        assert_eq!(current, vec![("new".to_owned(), "Ctrl+Alt+Q".to_owned())]);
        assert_eq!(*active.borrow(), vec!["new".to_owned()]);
    }

    #[test]
    fn preset_swap_keeps_the_working_fallback() {
        let mut current: Vec<(String, String)> = vec![("old".to_owned(), "F9".to_owned())];
        let mut register = |b: &String| -> Result<(), String> {
            if b == "prtsc" {
                Err("already registered".to_owned())
            } else {
                Ok(())
            }
        };
        let mut unregister = |_b: &String| {};
        let next = vec![
            ("prtsc".to_owned(), "PrtSc".to_owned()),
            ("fallback".to_owned(), "Ctrl+Shift+Y".to_owned()),
        ];
        let failed = swap_hotkeys(&mut current, next, false, &mut register, &mut unregister).unwrap();
        assert_eq!(failed, vec!["PrtSc".to_owned()]);
        assert_eq!(current, vec![("fallback".to_owned(), "Ctrl+Shift+Y".to_owned())]);
    }

    #[test]
    fn preset_swap_restores_old_when_nothing_registers() {
        let mut current: Vec<(String, String)> = vec![("old".to_owned(), "F9".to_owned())];
        let mut register = |b: &String| -> Result<(), String> {
            if b == "old" {
                Ok(())
            } else {
                Err("nope".to_owned())
            }
        };
        let mut unregister = |_b: &String| {};
        let next = vec![("new".to_owned(), "Ctrl+Shift+Y".to_owned())];
        let err = swap_hotkeys(&mut current, next, false, &mut register, &mut unregister).unwrap_err();
        assert!(err.contains("Ctrl+Shift+Y"));
        assert_eq!(current, vec![("old".to_owned(), "F9".to_owned())]);
    }
}

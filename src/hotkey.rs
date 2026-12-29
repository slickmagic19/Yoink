//! Global hotkeys + system tray icon.
//!
//! Yoink lives in the tray. `PrtSc` (with `Ctrl+Shift+Y` registered as a fallback
//! for when Windows' Snipping Tool owns PrtSc) starts a capture; the tray menu
//! can capture, open Settings, forget the saved imgbb key, or quit.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::Context;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub const MENU_CAPTURE: &str = "yoink.capture";
pub const MENU_SETTINGS: &str = "yoink.settings";
pub const MENU_FORGET_KEY: &str = "yoink.forget-key";
pub const MENU_QUIT: &str = "yoink.quit";

/// Hotkeys bound to each Settings preset. `prtsc` also binds Ctrl+Shift+Y.
pub fn hotkeys_for(preset: &str) -> Vec<(HotKey, &'static str)> {
    match preset {
        "ctrl_shift_y" => vec![(
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyY),
            "Ctrl+Shift+Y",
        )],
        "f9" => vec![(HotKey::new(None, Code::F9), "F9")],
        "ctrl_shift_p" => vec![(
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyP),
            "Ctrl+Shift+P",
        )],
        _ => vec![
            (HotKey::new(None, Code::PrintScreen), "PrtSc"),
            (
                HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyY),
                "Ctrl+Shift+Y",
            ),
        ],
    }
}

pub struct Hooks {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    tray: Option<TrayIcon>,
    _menu: Option<Menu>,
    _items: Vec<MenuItem>,
    pub capture_flag: Arc<AtomicBool>,
    pub hotkeys: Vec<&'static str>,
    pub last_error: Option<String>,
}

impl Hooks {
    pub fn init(ctx: &Context, hotkey_preset: &str) -> Self {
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
            capture_flag,
            hotkeys: Vec::new(),
            last_error,
        };
        hooks.apply_hotkey(hotkey_preset);

        match Self::build_tray(&hooks.hotkeys) {
            Ok((t, m, i)) => {
                hooks.tray = Some(t);
                hooks._menu = Some(m);
                hooks._items = i;
            }
            Err(e) => eprintln!("yoink: tray icon unavailable: {e}"),
        }
        hooks
    }

    /// (Re)registers the global hotkeys for a Settings preset.
    pub fn apply_hotkey(&mut self, preset: &str) -> Vec<&'static str> {
        self.hotkeys.clear();
        self.last_error = None;
        let Some(manager) = &self.manager else {
            self.last_error = Some("Global hotkeys are unavailable on this system".to_owned());
            return self.hotkeys.clone();
        };
        for hk in self.registered.drain(..) {
            let _ = manager.unregister(hk);
        }
        let mut failures = Vec::new();
        for (hk, label) in hotkeys_for(preset) {
            match manager.register(hk) {
                Ok(()) => {
                    self.registered.push(hk);
                    self.hotkeys.push(label);
                }
                Err(e) => {
                    let text = e.to_string();
                    if text.to_ascii_lowercase().contains("already") {
                        failures.push(format!("{label} (already in use by another app)"));
                    } else {
                        failures.push(format!("{label} ({text})"));
                    }
                }
            }
        }
        if let Some(t) = &self.tray {
            let tip = if self.hotkeys.is_empty() {
                "Yoink — click the tray icon to capture".to_owned()
            } else {
                format!("Yoink — {} to capture", self.hotkeys.join(" / "))
            };
            let _ = t.set_tooltip(Some(tip));
        }
        if !failures.is_empty() {
            self.last_error = Some(format!("Couldn't register {}", failures.join(", ")));
        }
        self.hotkeys.clone()
    }

    fn build_tray(
        hotkeys: &[&'static str],
    ) -> Result<(TrayIcon, Menu, Vec<MenuItem>), Box<dyn std::error::Error>> {
        let rgba = crate::icons::tray_icon(32);
        let icon = Icon::from_rgba(rgba, 32, 32)?;
        let menu = Menu::new();
        let capture_item = MenuItem::with_id(MENU_CAPTURE, "Capture region", true, None);
        let settings_item = MenuItem::with_id(MENU_SETTINGS, "Settings…", true, None);
        let forget_item = MenuItem::with_id(MENU_FORGET_KEY, "Forget saved imgbb key", true, None);
        let quit_item = MenuItem::with_id(MENU_QUIT, "Quit Yoink", true, None);
        menu.append_items(&[
            &capture_item,
            &settings_item,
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
        Ok((tray, menu, vec![capture_item, settings_item, forget_item, quit_item]))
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

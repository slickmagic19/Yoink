#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod annotate;
mod app;
mod capture;
mod cursor;
mod hotkey;
mod icons;
mod imgbb;
mod keycombo;
mod notify;
mod qa;
mod secrets;
mod selection;
mod selftest;
mod settings;
mod startup;
mod theme;
mod update;

use std::sync::Arc;

use eframe::egui;

const HELP: &str = "\
Yoink — Lightshot-style screenshot tool for Windows

USAGE:
    yoink                 Run in the system tray (PrtSc or Ctrl+Shift+Y to capture)
    yoink --capture       Start a capture immediately
    yoink --selftest      Run the non-interactive end-to-end pipeline check (writes qa/selftest/)
    yoink --help          Show this help
    yoink --version       Show the version

ENVIRONMENT (QA / testing):
    YOINK_IMGBB_ENDPOINT  Override the imgbb upload endpoint (default https://api.imgbb.com/1/upload)
    YOINK_QA_SCENE        Render a scripted scene and save a screenshot (see qa/README.md)
    YOINK_QA_OUT          Output folder for QA screenshots
    YOINK_QA_SOURCE       fixture | live
";

/// Keeps a second launch from stacking a second tray icon (named kernel mutex).
#[cfg(windows)]
fn acquire_single_instance() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = r"Local\Yoink.SingleInstance".encode_utf16().chain(std::iter::once(0)).collect();
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return true;
    }
    let err = unsafe { GetLastError() };
    err != ERROR_ALREADY_EXISTS
}

#[cfg(not(windows))]
fn acquire_single_instance() -> bool {
    true
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(());
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("Yoink {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--update-check") {
        match update::check_latest() {
            Ok(r) => println!(
                "latest {} ({}) download={} notes={} chars",
                r.version,
                r.tag,
                r.download_url.unwrap_or_default(),
                r.notes.len()
            ),
            Err(e) => println!("update check failed: {e}"),
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--clipboard-selftest") {
        let code = selftest::clipboard_check();
        std::process::exit(code);
    }
    if args.iter().any(|a| a == "--selftest") {
        let out = args
            .iter()
            .position(|a| a == "--out")
            .and_then(|i| args.get(i + 1))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("qa/selftest"));
        let code = selftest::run(&out);
        std::process::exit(code);
    }

    let auto_capture = args.iter().any(|a| a == "--capture" || a == "-c");
    // Opens the update check dialog on its own window (the tray menu path) so
    // the dialog-only launch can be checked without clicking the tray.
    let open_update_dialog = args.iter().any(|a| a == "--update-dialog");
    // Same for the Settings dialog window.
    let open_settings_dialog = args.iter().any(|a| a == "--settings-dialog");
    let qa = qa::QaRuntime::from_env();

    if qa.is_none() && !acquire_single_instance() {
        eprintln!("Yoink is already running in the system tray.");
        return Ok(());
    }

    let icon = Arc::new(egui::IconData { rgba: icons::tray_icon(64), width: 64, height: 64 });
    // Start at the full screen size: winit shows the window with its builder
    // size for a frame or two before the capture commands are applied, and a
    // small default made the overlay flash over the desktop/taskbar first.
    let screen_size = capture::virtual_screen_logical_size().unwrap_or((1280.0, 800.0));

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Yoink")
            .with_app_id("yoink")
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_visible(false)
            .with_taskbar(false)
            .with_inner_size([screen_size.0, screen_size.1])
            .with_min_inner_size([320.0, 200.0])
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "Yoink",
        native_options,
        Box::new(move |cc| Ok(Box::new(app::YoinkApp::new(cc, auto_capture, qa, open_update_dialog, open_settings_dialog)))),
    )
}

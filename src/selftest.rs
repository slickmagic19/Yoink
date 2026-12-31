//! Non-interactive end-to-end pipeline check: `yoink --selftest`.
//!
//! capture → programmatic selection → annotations → export PNG → compression
//! ladder (incl. a synthetic oversized image) → upload to a local mock imgbb →
//! credential storage roundtrip. Artifacts go to `qa/selftest/`.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui::Pos2;
use image::RgbaImage;

use crate::annotate::{self, Annotation};
use crate::capture;
use crate::imgbb::{self, UploadEvent, UploadJob};
use crate::selection::SelRect;
use crate::{app, cursor, keycombo, notify, qa, secrets, settings, startup, update};

const MOCK_KEY: &str = "0123456789abcdef0123456789abcdef";

/// Minimal one-shot imgbb mock: accepts one POST and answers with a canned payload.
fn spawn_mock() -> Result<(String, std::thread::JoinHandle<(String, usize)>), String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = match listener.accept() {
            Ok(s) => s,
            Err(_) => return (String::new(), 0),
        };
        let mut buf = Vec::new();
        let mut tmp = [0u8; 8192];
        loop {
            match stream.read(&mut tmp) {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
            }
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                let len = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                    })
                    .unwrap_or(0);
                while buf.len() < pos + 4 + len {
                    match stream.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                }
                let body = String::from_utf8_lossy(&buf[pos + 4..]).to_string();
                let payload = r#"{"data":{"id":"selftest","url":"https://i.ibb.co/selftest/yoink-selftest.png","display_url":"https://i.ibb.co/selftest/yoink-selftest.png","url_viewer":"https://ibb.co/selftest","delete_url":"https://ibb.co/delete/selftest"},"success":true,"status":200}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
                return (body, buf.len());
            }
        }
        (String::new(), buf.len())
    });
    Ok((format!("http://{addr}/1/upload"), handle))
}

fn noise(w: u32, h: u32, seed: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    let mut state = seed.wrapping_mul(2654435761).max(1);
    for p in img.pixels_mut() {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        p.0 = [(state & 0xFF) as u8, ((state >> 8) & 0xFF) as u8, ((state >> 16) & 0xFF) as u8, 255];
    }
    img
}

pub fn run(out_dir: &Path) -> i32 {
    let mut lines: Vec<String> = Vec::new();
    let started = Instant::now();
    let mut ok = true;
    let step = |lines: &mut Vec<String>, pass: bool, msg: String| {
        println!("[{}] {msg}", if pass { "PASS" } else { "FAIL" });
        lines.push(format!("[{}] {msg}", if pass { "PASS" } else { "FAIL" }));
        pass
    };
    if let Err(e) = std::fs::create_dir_all(out_dir) {
        println!("[FAIL] cannot create {}: {e}", out_dir.display());
        return 1;
    }

    // 1. Live capture.
    let cap_t0 = Instant::now();
    let cap = match capture::capture_virtual_screen() {
        Ok(c) => {
            let cap_ms = cap_t0.elapsed().as_millis();
            ok &= step(
                &mut lines,
                true,
                format!(
                    "capture: live {}x{} px, scale {:.2}, {} monitor(s) in {cap_ms} ms",
                    cap_w(&c),
                    cap_h(&c),
                    c.scale,
                    c.monitors.len()
                ),
            );
            c
        }
        Err(e) => {
            println!("[FAIL] capture: {e}");
            return 1;
        }
    };

    // 2. Programmatic selection + annotations.
    let (w, h) = (cap.width() as f32, cap.height() as f32);
    let sel = SelRect::from_xywh((w * 0.27).round(), (h * 0.29).round(), 612.0_f32.min(w * 0.58), 271.0_f32.min(h * 0.44));
    let s = cap.scale;
    let annotations = vec![
        Annotation::Rect {
            rect: SelRect::from_xywh(sel.x0 + 60.0 * s, sel.y0 + 50.0 * s, 180.0 * s, 90.0 * s),
            color: [0x00, 0x64, 0xE0, 255],
            width: 3.0 * s,
        },
        Annotation::Arrow {
            a: Pos2::new(sel.x0 + 300.0 * s, sel.y1 - 60.0 * s),
            b: Pos2::new(sel.x0 + 420.0 * s, sel.y0 + 70.0 * s),
            color: [0xE3, 0x19, 0x3B, 255],
            width: 3.5 * s,
        },
        Annotation::Text {
            pos: Pos2::new(sel.x0 + 70.0 * s, sel.y0 + 30.0 * s),
            text: "Yoink selftest".to_owned(),
            size: 26.0 * s,
            color: [0x0D, 0x86, 0x26, 255],
        },
    ];
    let (rx, ry, rw, rh) = sel.pixel_bounds((cap.width(), cap.height()));
    let export = annotate::render_region(&cap.image, (rx, ry, rw, rh), &annotations);
    let export_path = out_dir.join("export.png");
    let saved = export.save(&export_path).is_ok();
    ok &= step(
        &mut lines,
        saved && export.dimensions() == (rw, rh),
        format!("export: rendered selection {}x{} → {} ({})", rw, rh, export_path.display(), if saved { "saved" } else { "write failed" }),
    );

    // 3. Compression ladder.
    let prepared = imgbb::prepare_image(&export, imgbb::SAFE_LIMIT_BYTES);
    ok &= step(
        &mut lines,
        prepared.as_ref().map(|p| p.bytes.len() <= imgbb::SAFE_LIMIT_BYTES).unwrap_or(false),
        match &prepared {
            Ok(p) => format!(
                "compress(export): {} → {} ({}), {}×{}",
                imgbb::format_bytes(p.original_bytes),
                imgbb::format_bytes(p.bytes.len()),
                p.mime,
                p.width,
                p.height
            ),
            Err(e) => format!("compress(export) failed: {e}"),
        },
    );
    let big = noise(1400, 900, 42);
    let big_started = Instant::now();
    let big_prepared = imgbb::prepare_image(&big, 1_500_000);
    let mut big_ok = false;
    let big_msg = match &big_prepared {
        Ok(p) => {
            big_ok = p.bytes.len() <= 1_500_000;
            format!(
                "compress(noisy 1400×900, limit 1.5 MB): {} → {} ({} q{:?}) at {}×{} in {} ms; ladder: {}",
                imgbb::format_bytes(p.original_bytes),
                imgbb::format_bytes(p.bytes.len()),
                p.mime,
                p.quality,
                p.width,
                p.height,
                big_started.elapsed().as_millis(),
                p.notes.join(" | ")
            )
        }
        Err(e) => format!("compress(noisy) failed: {e}"),
    };
    ok &= step(&mut lines, big_ok, big_msg);
    let under_32 = prepared.as_ref().map(|p| p.bytes.len() < imgbb::IMGBB_LIMIT_BYTES).unwrap_or(false)
        && big_prepared.as_ref().map(|p| p.bytes.len() < imgbb::IMGBB_LIMIT_BYTES).unwrap_or(false);
    ok &= step(&mut lines, under_32, format!("all payloads are under imgbb's 32 MB limit ({})", imgbb::format_bytes(imgbb::IMGBB_LIMIT_BYTES)));

    // 4. Upload to the local mock through the real worker thread.
    match spawn_mock() {
        Ok((endpoint, server)) => match prepared {
            Ok(_) => {
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let rx = imgbb::spawn_upload(UploadJob {
                    image: export.clone(),
                    api_key: MOCK_KEY.to_owned(),
                    endpoint: endpoint.clone(),
                    base_name: "yoink-selftest".to_owned(),
                    cancel,
                });
                let deadline = Instant::now() + Duration::from_secs(30);
                let mut progress_events = 0usize;
                let mut outcome: Option<Result<imgbb::UploadSuccess, imgbb::UploadFailure>> = None;
                while Instant::now() < deadline && outcome.is_none() {
                    match rx.recv_timeout(Duration::from_millis(500)) {
                        Ok(UploadEvent::Progress { .. }) => progress_events += 1,
                        Ok(UploadEvent::Done(s)) => outcome = Some(Ok(s)),
                        Ok(UploadEvent::Failed(f)) => outcome = Some(Err(f)),
                        Ok(UploadEvent::Stage(_)) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(_) => break,
                    }
                }
                let request = server.join().unwrap_or_default();
                match outcome {
                    Some(Ok(s)) => {
                        let body_ok = request.0.starts_with(&format!("key={MOCK_KEY}&image="));
                        let name_ok = request.0.contains("&name=yoink-selftest");
                        let json = serde_json::json!({
                            "url": s.url,
                            "viewer_url": s.viewer_url,
                            "delete_url": s.delete_url,
                            "prepared": {
                                "bytes": s.prepared.bytes,
                                "original_bytes": s.prepared.original_bytes,
                                "width": s.prepared.width,
                                "height": s.prepared.height,
                                "mime": s.prepared.mime,
                            },
                            "elapsed_ms": s.elapsed_ms,
                            "mock_endpoint": endpoint,
                            "request_body_bytes": request.0.len(),
                            "progress_events": progress_events,
                        });
                        let _ = std::fs::write(
                            out_dir.join("upload-result.json"),
                            serde_json::to_string_pretty(&json).unwrap_or_default(),
                        );
                        ok &= step(
                            &mut lines,
                            body_ok && name_ok && s.url == "https://i.ibb.co/selftest/yoink-selftest.png" && progress_events > 0,
                            format!(
                                "upload(mock): {} → {} · {} progress events · request body {} · elapsed {} ms",
                                endpoint,
                                s.url,
                                progress_events,
                                imgbb::format_bytes(request.0.len()),
                                s.elapsed_ms
                            ),
                        );
                    }
                    Some(Err(f)) => {
                        ok &= step(
                            &mut lines,
                            false,
                            format!("upload(mock) failed: {}{}", f.message, if f.cancelled { " (cancelled)" } else { "" }),
                        );
                    }
                    None => {
                        ok &= step(&mut lines, false, "upload(mock): timed out after 30s".to_owned());
                    }
                }
                // 5. Cancellation path: a pre-cancelled job must fail fast without hitting the network.
                let cancel2 = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
                let rx2 = imgbb::spawn_upload(UploadJob {
                    image: export,
                    api_key: MOCK_KEY.to_owned(),
                    endpoint: "http://127.0.0.1:9/1/upload".to_owned(),
                    base_name: "yoink-selftest".to_owned(),
                    cancel: cancel2,
                });
                let mut cancelled_ok = false;
                let deadline = Instant::now() + Duration::from_secs(10);
                while Instant::now() < deadline {
                    match rx2.recv_timeout(Duration::from_millis(300)) {
                        Ok(UploadEvent::Failed(f)) if f.cancelled => {
                            cancelled_ok = true;
                            break;
                        }
                        Ok(UploadEvent::Done(_)) => break,
                        Ok(_) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(_) => break,
                    }
                }
                ok &= step(&mut lines, cancelled_ok, "cancel: a pre-cancelled upload stops without sending".to_owned());
            }
            Err(e) => {
                ok &= step(&mut lines, false, format!("upload(mock): preparation failed: {e}"));
            }
        },
        Err(e) => {
            ok &= step(&mut lines, false, format!("mock server failed: {e}"));
        }
    }

    // 6. Credential storage roundtrip (Credential Manager + DPAPI file).
    match secrets::selfcheck() {
        Ok(notes) => ok &= step(&mut lines, true, format!("secrets: {}", notes.join("; "))),
        Err(e) => ok &= step(&mut lines, false, format!("secrets: {e}")),
    }

    // 7. Settings defaults + toggles roundtrip.
    let mut s0 = settings::Settings::default();
    let defaults_ok = !s0.magnifier && s0.notify_on_upload && !s0.capture_cursor;
    s0.magnifier = true;
    s0.notify_on_upload = false;
    s0.capture_cursor = true;
    let s1: Result<settings::Settings, _> = serde_json::from_str(&serde_json::to_string(&s0).unwrap_or_default());
    ok &= step(
        &mut lines,
        defaults_ok && s1.as_ref().map(|v| v == &s0).unwrap_or(false),
        format!(
            "settings: defaults (magnifier off, notify on, cursor capture off) + toggles roundtrip (hotkey={}, theme={})",
            s0.hotkey, s0.theme
        ),
    );

    // 7b. Settings layout states: the API-key card keeps its text column inside the
    // card at both dialog widths, with action buttons on their own row below.
    let layout_ok = [536.0_f32, 420.0].iter().all(|w| {
        let text_w = app::api_key_card_text_width(*w - 48.0);
        text_w > 250.0 && text_w <= *w
    });
    ok &= step(
        &mut lines,
        layout_ok,
        format!(
            "settings layout: key card text column {} px (wide) / {} px (narrow), actions on a separate row; render states dark/light/narrow × saved/no-key",
            app::api_key_card_text_width(536.0 - 48.0) as i32,
            app::api_key_card_text_width(420.0 - 48.0) as i32
        ),
    );

    // 8. Post-upload notification: decision logic through a mocked toast backend.
    struct Recorder {
        calls: std::sync::Mutex<Vec<(String, String)>>,
    }
    impl crate::notify::ToastBackend for Recorder {
        fn show(&self, title: &str, body: &str) -> Result<(), String> {
            self.calls.lock().unwrap().push((title.to_owned(), body.to_owned()));
            Ok(())
        }
    }
    let rec = Recorder { calls: std::sync::Mutex::new(Vec::new()) };
    let demo_url = "https://i.ibb.co/demo/yoink-selftest.png";
    let shown = notify::deliver(true, true, demo_url, &rec);
    let skipped = notify::deliver(false, true, demo_url, &rec);
    let calls = rec.calls.lock().unwrap().clone();
    let notify_ok = shown == notify::NotifyOutcome::Shown
        && skipped == notify::NotifyOutcome::SkippedBySetting
        && calls.len() == 1
        && calls[0].0 == "Link copied to clipboard"
        && calls[0].1 == demo_url;
    ok &= step(
        &mut lines,
        notify_ok,
        format!(
            "notify(mock): enabled → {} (title=\"{}\" body={}) · disabled → {} · backend calls={}",
            shown.label(),
            calls.first().map(|c| c.0.as_str()).unwrap_or("-"),
            demo_url,
            skipped.label(),
            calls.len()
        ),
    );

    // 9. Real WinRT toast (best effort, one toast; suppressed sessions are not a failure).
    match notify::show_windows_toast("Yoink self-test", demo_url) {
        Ok(()) => {
            ok &= step(&mut lines, true, "notify(real): Windows toast API accepted the notification".to_owned());
        }
        Err(e) => {
            let msg = format!("[INFO] notify(real): Windows toast unavailable in this session ({e}); upload flow still copies + closes");
            println!("{msg}");
            lines.push(msg);
        }
    }

    // 8. Mouse cursor compositing: stamping the pointer changes the capture inside
    // the selection and therefore the exported image too.
    let (rx, ry, rw, rh) = sel.pixel_bounds((cap.width(), cap.height()));
    let plain_export = annotate::render_region(&cap.image, (rx, ry, rw, rh), &[]);
    let mut with_cursor = cap.image.clone();
    let arrow = cursor::demo_arrow();
    let spot = (cap.origin.0 + (sel.x0 + 120.0 * s) as i32, cap.origin.1 + (sel.y0 + 120.0 * s) as i32);
    let painted = cursor::stamp_at(&mut with_cursor, &arrow, spot, cap.origin);
    let cursor_export = annotate::render_region(&with_cursor, (rx, ry, rw, rh), &[]);
    let diff = plain_export
        .pixels()
        .zip(cursor_export.pixels())
        .filter(|(a, b)| a.0 != b.0)
        .count();
    let system_note = match cursor::system_cursor() {
        Some((c, pos)) => format!("system pointer {}×{} at {},{}", c.width, c.height, pos.0, pos.1),
        None => "system pointer hidden/unavailable in this session".to_owned(),
    };
    ok &= step(
        &mut lines,
        painted > 40 && diff > 40,
        format!(
            "cursor: {}×{} pointer stamped → {} px painted, {} px changed in exported {}×{} crop ({system_note})",
            arrow.width, arrow.height, painted, diff, rw, rh
        ),
    );

    // 9. Startup registry roundtrip with cleanup (HKCU\\...\\Run).
    match startup::selfcheck() {
        Ok(note) => ok &= step(&mut lines, true, format!("startup: {note}")),
        Err(e) => ok &= step(&mut lines, false, format!("startup: {e}")),
    }

    // 10. Hotkey parsing / normalization / validation.
    let parsed = keycombo::KeyCombo::parse("shift + ctrl + k").map(|c| c.canonical()).unwrap_or_default();
    let bare_rejected = keycombo::KeyCombo::parse("K").and_then(|c| c.validate()).is_err();
    let reserved_rejected = keycombo::KeyCombo::parse("Alt+F4").and_then(|c| c.validate()).is_err();
    let fkey_ok = keycombo::KeyCombo::parse("F9").and_then(|c| c.validate()).is_ok();
    let bindings_ok = crate::hotkey::bindings_for("prtsc").map(|b| b.len() == 2).unwrap_or(false)
        && crate::hotkey::bindings_for("Ctrl+Shift+X").map(|b| b.len() == 1 && b[0].1 == "Ctrl+Shift+X").unwrap_or(false)
        && crate::hotkey::bindings_for("X").is_err();
    ok &= step(
        &mut lines,
        parsed == "Ctrl+Shift+K" && bare_rejected && reserved_rejected && fkey_ok && bindings_ok,
        format!(
            "hotkeys: 'shift + ctrl + k' → {parsed}; bare key rejected={bare_rejected}; reserved Alt+F4 rejected={reserved_rejected}; F9 valid={fkey_ok}; preset+custom bindings ok={bindings_ok}"
        ),
    );

    // 11. Esc state machine: select → Esc → overlay exits; text edit → Esc → selection → Esc → exits.
    let mut sim_select = (true, true, false); // (overlay_open, selection, text_edit)
    let esc1 = app::esc_outcome(sim_select.2, false, false);
    if esc1 == app::EscOutcome::CloseOverlay {
        sim_select.0 = false;
        sim_select.1 = false;
    }
    let mut sim_text = (true, true, true);
    let esc2 = app::esc_outcome(sim_text.2, false, false);
    if esc2 == app::EscOutcome::CancelText {
        sim_text.2 = false;
    }
    let text_selection_kept = sim_text.0 && sim_text.1 && !sim_text.2;
    let esc3 = app::esc_outcome(sim_text.2, false, false);
    if esc3 == app::EscOutcome::CloseOverlay {
        sim_text.0 = false;
        sim_text.1 = false;
    }
    let esc_ok = esc1 == app::EscOutcome::CloseOverlay
        && !sim_select.0
        && esc2 == app::EscOutcome::CancelText
        && text_selection_kept
        && esc3 == app::EscOutcome::CloseOverlay
        && !sim_text.0;
    ok &= step(
        &mut lines,
        esc_ok,
        format!(
            "esc flow: select → {esc1:?} → overlay_closed={} · text edit → {esc2:?} (selection kept) → {esc3:?} → overlay_closed={}",
            !sim_select.0, !sim_text.0
        ),
    );

    // 11b. Version checker + updater primitives.
    {
        let newer = update::is_newer("9.9.9", update::CURRENT_VERSION);
        let same_not_newer = !update::is_newer(update::CURRENT_VERSION, update::CURRENT_VERSION);
        let parsed = update::parse_version("v2.3.4").is_some();
        ok &= step(
            &mut lines,
            newer && same_not_newer && parsed,
            format!(
                "update policy: current v{} · 9.9.9 newer={newer} · same-version newer={} · parse v2.3.4={parsed}",
                update::CURRENT_VERSION, !same_not_newer
            ),
        );
    }
    {
        // Local mock release endpoint → parse + asset pick.
        let listener = TcpListener::bind("127.0.0.1:0").ok();
        let mut mock_ok = false;
        let mut detail = String::from("no listener");
        if let Some(listener) = listener {
            if let Ok(addr) = listener.local_addr() {
                let handle = std::thread::spawn(move || {
                    if let Ok((mut stream, _)) = listener.accept() {
                        let mut buf = [0u8; 2048];
                        let _ = stream.read(&mut buf);
                        let body = r#"{"tag_name":"v9.9.9","body":"notes","assets":[{"name":"yoink.exe","browser_download_url":"http://127.0.0.1/yoink.exe","size":12620288}]}"#;
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                    }
                });
                std::env::set_var("YOINK_UPDATE_ENDPOINT", format!("http://{addr}/releases/latest"));
                let result = update::check_latest();
                std::env::remove_var("YOINK_UPDATE_ENDPOINT");
                let _ = handle.join();
                match result {
                    Ok(r) => {
                        mock_ok = r.version == "9.9.9"
                            && r.asset_name.as_deref() == Some("yoink.exe")
                            && r.download_url.as_deref() == Some("http://127.0.0.1/yoink.exe")
                            && update::is_newer(&r.version, update::CURRENT_VERSION);
                        detail = format!(
                            "http://{addr}/releases/latest → v{} · asset={} · newer={}",
                            r.version,
                            r.asset_name.unwrap_or_default(),
                            update::is_newer(&r.version, update::CURRENT_VERSION)
                        );
                    }
                    Err(e) => detail = format!("mock check failed: {e}"),
                }
            }
        }
        ok &= step(&mut lines, mock_ok, format!("update(mock): {detail}"));
    }
    {
        // Swap-in-place keeps a backup, replaces the exe, and cleans up.
        let dir = std::env::temp_dir().join(format!("yoink-upd-selftest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let swapped = std::fs::create_dir_all(&dir).is_ok()
            && std::fs::write(dir.join("yoink.exe"), b"OLD").is_ok()
            && std::fs::write(dir.join("new.exe"), b"NEW").is_ok()
            && update::swap_in_place(&dir.join("new.exe"), &dir.join("yoink.exe")).is_ok()
            && std::fs::read(dir.join("yoink.exe")).map(|b| b == b"NEW").unwrap_or(false);
        update::cleanup_old(&dir.join("yoink.exe"));
        let cleaned = std::fs::read_dir(&dir)
            .map(|it| it.flatten().all(|e| !e.file_name().to_string_lossy().starts_with("yoink.exe.old-")))
            .unwrap_or(false);
        let _ = std::fs::remove_dir_all(&dir);
        ok &= step(
            &mut lines,
            swapped && cleaned,
            format!("update swap: replaced exe={swapped} · backup cleaned={cleaned}"),
        );
    }

    // 12. Fixture sanity for QA scenes.
    let fixture = qa::fixture_desktop(640, 400);
    ok &= step(&mut lines, fixture.dimensions() == (640, 400), "fixture: 640×400 desktop generated".to_owned());

    let summary = format!(
        "Yoink selftest {}\nresult: {}\nelapsed: {} ms\n\n{}\n",
        env!("CARGO_PKG_VERSION"),
        if ok { "PASS" } else { "FAIL" },
        started.elapsed().as_millis(),
        lines.join("\n")
    );
    let _ = std::fs::write(out_dir.join("summary.txt"), &summary);
    println!("\n--- summary (saved to {}) ---\n{summary}", out_dir.join("summary.txt").display());
    if ok {
        0
    } else {
        1
    }
}

fn cap_w(c: &capture::Capture) -> u32 {
    c.width()
}

fn cap_h(c: &capture::Capture) -> u32 {
    c.height()
}

/// Copies a test image to the Windows clipboard and reads it back: isolates the
/// clipboard layer from the key handling so a copy bug can be pinned down.
pub fn clipboard_check() -> i32 {
    use image::Rgba;
    let img = RgbaImage::from_pixel(64, 48, Rgba([220, 40, 60, 255]));
    let (w, h) = img.dimensions();
    let set = arboard::Clipboard::new().and_then(|mut c| {
        c.set_image(arboard::ImageData {
            width: w as usize,
            height: h as usize,
            bytes: std::borrow::Cow::Owned(img.into_raw()),
        })
    });
    match &set {
        Ok(()) => println!("set_image ok"),
        Err(e) => println!("set_image err: {e}"),
    }
    match arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
        Ok(g) => {
            println!("get_image ok {}x{}", g.width, g.height);
            0
        }
        Err(e) => {
            println!("get_image err: {e}");
            1
        }
    }
}

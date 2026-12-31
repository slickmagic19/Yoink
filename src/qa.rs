//! QA harness.
//!
//! `YOINK_QA_SCENE=<scene>` launches the overlay straight into a scripted state
//! (optionally over a generated desktop fixture via `YOINK_QA_SOURCE=fixture`,
//! or over the real desktop via `YOINK_QA_SOURCE=live`), waits for it to settle,
//! screenshots the real monitor (so the capture includes the live window), saves
//! it to `YOINK_QA_OUT/<scene>.png`, and exits.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{Context, ViewportCommand};
use image::RgbaImage;

use crate::annotate::{draw_text, fill_round_rect, stroke_rect, stroke_segment};
use crate::capture::{self, Capture, MonitorInfo};

pub struct QaRuntime {
    pub scene: String,
    pub out_dir: PathBuf,
    pub live: bool,
    /// Drive a real upload through the local mock as soon as the scene is painted.
    pub autoupload: bool,
    /// Simulate the post-upload finish (scene `postupload`).
    pub autofinish: bool,
    /// Open the native Save-as dialog after the overlay settles (scene `savedialog`).
    pub autosave: bool,
    pub triggered: bool,
    /// When the overlay was closed by a finished upload (QA then captures the desktop).
    pub finish_at: Option<Instant>,
    pub started: Instant,
    pub frames: u32,
    pub done: bool,
}

impl QaRuntime {
    pub fn from_env() -> Option<Self> {
        let scene = std::env::var("YOINK_QA_SCENE").ok()?.trim().to_owned();
        if scene.is_empty() {
            return None;
        }
        let out_dir = std::env::var("YOINK_QA_OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("qa/renders"));
        let live = std::env::var("YOINK_QA_SOURCE")
            .map(|s| s.eq_ignore_ascii_case("live"))
            .unwrap_or(false);
        let autoupload = std::env::var("YOINK_QA_AUTOUPLOAD")
            .map(|s| s == "1" || s.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let autofinish = scene == "postupload" || scene == "esc-tray";
        let autosave = scene == "savedialog";
        Some(Self {
            scene,
            out_dir,
            live,
            autoupload,
            autofinish,
            autosave,
            triggered: false,
            finish_at: None,
            started: Instant::now(),
            frames: 0,
            done: false,
        })
    }

    pub fn build_capture(&self) -> Result<Capture, String> {
        if self.live {
            return capture::capture_virtual_screen();
        }
        let screens = screenshots::Screen::all().map_err(|e| e.to_string())?;
        let primary = screens
            .iter()
            .find(|s| s.display_info.is_primary)
            .or_else(|| screens.first())
            .ok_or_else(|| "No displays found".to_owned())?;
        let d = &primary.display_info;
        let scale = if d.scale_factor > 0.0 { d.scale_factor } else { 1.0 };
        let image = fixture_desktop(d.width, d.height);
        Ok(Capture {
            image,
            origin: (d.x, d.y),
            scale,
            monitors: vec![MonitorInfo {
                x: d.x,
                y: d.y,
                width: d.width,
                height: d.height,
                scale,
                primary: true,
            }],
        })
    }

    /// Whether the scripted scene is ready to be screenshotted yet.
    pub fn ready(&self, overlay_present: bool) -> bool {
        if self.autosave {
            // Scene stays up until an external QA script closes the native dialog.
            return false;
        }
        if self.autoupload || self.autofinish {
            self.finish_at
                .map(|t| t.elapsed() >= Duration::from_millis(900))
                .unwrap_or(false)
        } else {
            overlay_present && self.frames >= 12 && self.started.elapsed() >= Duration::from_millis(1600)
        }
    }

    /// Grabs the physical monitor (the scene or the post-upload desktop), saves it, and exits.
    pub fn capture_and_finish(&mut self, ctx: &Context) {
        if self.done {
            return;
        }
        self.done = true;
        let result = (|| -> Result<String, String> {
            let screens = screenshots::Screen::all().map_err(|e| e.to_string())?;
            let primary = screens
                .iter()
                .find(|s| s.display_info.is_primary)
                .or_else(|| screens.first())
                .ok_or_else(|| "No displays found".to_owned())?;
            let shot = primary.capture().map_err(|e| e.to_string())?;
            let (w, h) = (shot.width(), shot.height());
            let img = RgbaImage::from_raw(w, h, shot.into_raw())
                .ok_or_else(|| "Capture buffer had an unexpected size".to_owned())?;
            std::fs::create_dir_all(&self.out_dir).map_err(|e| e.to_string())?;
            let path = self.out_dir.join(format!("{}.png", self.scene));
            img.save(&path).map_err(|e| e.to_string())?;
            Ok(path.display().to_string())
        })();
        match result {
            Ok(path) => println!("YOINK_QA_RENDER {path}"),
            Err(e) => eprintln!("YOINK_QA_RENDER_ERROR {e}"),
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

/// A calm, believable desktop: soft gradient, a light "browser" window with a
/// headline, sidebar and content cards, desktop icons, and a taskbar.
pub fn fixture_desktop(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    let wf = w as f32;
    let hf = h as f32;

    // Wallpaper gradient (top #DCE9FA -> bottom #B9CFF0) with soft blobs.
    for y in 0..h {
        let t = y as f32 / hf;
        let r = lerp(0xE6, 0xB4, t);
        let g = lerp(0xEF, 0xCB, t);
        let b = lerp(0xFB, 0xEE, t);
        for x in 0..w {
            img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }
    fill_round_rect(&mut img, (-120.0, -160.0, 520.0, 420.0), 210.0, [0x7C, 0x5C, 0xFA, 40]);
    fill_round_rect(&mut img, (wf - 460.0, hf - 420.0, wf + 140.0, hf + 120.0), 280.0, [0x00, 0x82, 0xFB, 34]);
    fill_round_rect(&mut img, (wf - 380.0, -180.0, wf + 100.0, 260.0), 200.0, [0x24, 0xBB, 0x5E, 26]);

    // Desktop icons (left rail).
    let mut icon = |y: f32, label: &str, color: [u8; 4]| {
        fill_round_rect(&mut img, (24.0, y, 64.0, y + 40.0), 9.0, color);
        let (tw, _) = crate::annotate::measure_text(label, 11.0);
        draw_text(&mut img, (44.0 - tw * 0.5, y + 45.0), label, 11.0, [0x0A, 0x13, 0x17, 230]);
    };
    icon(26.0, "This PC", [0x01, 0x71, 0xE3, 255]);
    icon(104.0, "Projects", [0xF0, 0x9A, 0x0C, 255]);
    icon(182.0, "Yoink", [0xE3, 0x19, 0x3B, 255]);
    icon(260.0, "Notes", [0x0D, 0x86, 0x26, 255]);

    // Main "browser" window.
    let win = (110.0, 64.0, wf - 150.0, hf - 168.0);
    fill_round_rect(&mut img, (win.0 + 6.0, win.1 + 14.0, win.2 + 6.0, win.3 + 14.0), 18.0, [0x05, 0x36, 0x59, 28]);
    fill_round_rect(&mut img, win, 16.0, [255, 255, 255, 255]);
    stroke_rect(&mut img, win, 1.2, [0x05, 0x36, 0x59, 30]);

    // Tab strip.
    fill_round_rect(&mut img, (win.0, win.1, win.2, win.1 + 44.0), 16.0, [0xF1, 0xF4, 0xF7, 255]);
    fill_round_rect(&mut img, (win.0, win.1 + 28.0, win.2, win.1 + 44.0), 0.0, [0xF1, 0xF4, 0xF7, 255]);
    for (i, c) in [[0xE3, 0x19, 0x3B, 255], [0xF0, 0x9A, 0x0C, 255], [0x0D, 0x86, 0x26, 255]].iter().enumerate() {
        let cx = win.0 + 22.0 + i as f32 * 18.0;
        fill_round_rect(&mut img, (cx - 5.0, win.1 + 17.0, cx + 5.0, win.1 + 27.0), 5.0, *c);
    }
    fill_round_rect(&mut img, (win.0 + 86.0, win.1 + 9.0, win.0 + 330.0, win.1 + 35.0), 8.0, [255, 255, 255, 255]);
    draw_text(&mut img, (win.0 + 100.0, win.1 + 14.0), "yoink.app  —  capture, annotate, share", 12.5, [0x44, 0x55, 0x64, 255]);
    let (st, _) = crate::annotate::measure_text("PrtSc to capture", 12.0);
    fill_round_rect(&mut img, (win.2 - st - 40.0, win.1 + 10.0, win.2 - 14.0, win.1 + 34.0), 8.0, [0x01, 0x71, 0xE3, 255]);
    draw_text(&mut img, (win.2 - st - 27.0, win.1 + 15.0), "PrtSc to capture", 12.0, [255, 255, 255, 255]);

    // Sidebar.
    let sx = win.0 + 24.0;
    let sy = win.1 + 70.0;
    draw_text(&mut img, (sx, sy), "WORKSPACE", 10.5, [0x87, 0x8D, 0x95, 255]);
    for (i, item) in ["Overview", "Screenshots", "Shared links", "API keys", "Settings"].iter().enumerate() {
        let y = sy + 22.0 + i as f32 * 30.0;
        if i == 1 {
            fill_round_rect(&mut img, (sx - 10.0, y - 5.0, sx + 150.0, y + 21.0), 8.0, [0x00, 0x82, 0xFB, 36]);
            fill_round_rect(&mut img, (sx - 2.0, y + 2.0, sx + 10.0, y + 14.0), 3.0, [0x00, 0x64, 0xE0, 255]);
        }
        draw_text(&mut img, (sx + 18.0, y), item, 13.0, if i == 1 { [0x00, 0x64, 0xE0, 255] } else { [0x44, 0x55, 0x64, 255] });
    }

    // Headline + body.
    let cx = win.0 + 196.0;
    draw_text(&mut img, (cx, win.1 + 78.0), "Capture anything.", 34.0, [0x0A, 0x13, 0x17, 255]);
    draw_text(&mut img, (cx, win.1 + 124.0), "Select a region, mark it up, then copy, save or upload in one keystroke.", 14.5, [0x44, 0x55, 0x64, 255]);

    // Feature cards.
    let cards = [
        ("Select & annotate", "Pencil, line, arrow, box and text with a magnifier.", [0x00, 0x82, 0xFB, 255]),
        ("Upload to imgbb", "Compressed for the web: 2 MB target, 5 MB max.", [0x0D, 0x86, 0x26, 255]),
        ("Copy the link", "The link lands on your clipboard the moment it's ready.", [0xF0, 0x9A, 0x0C, 255]),
    ];
    for (i, (title, body, dot)) in cards.iter().enumerate() {
        let x = cx + i as f32 * 208.0;
        let y = win.1 + 176.0;
        fill_round_rect(&mut img, (x, y, x + 192.0, y + 124.0), 12.0, [0xF1, 0xF4, 0xF7, 255]);
        stroke_rect(&mut img, (x, y, x + 192.0, y + 124.0), 1.2, [0x05, 0x36, 0x59, 24]);
        fill_round_rect(&mut img, (x + 16.0, y + 18.0, x + 32.0, y + 34.0), 8.0, *dot);
        draw_text(&mut img, (x + 16.0, y + 46.0), title, 15.0, [0x0A, 0x13, 0x17, 255]);
        // wrapped body text
        let words: Vec<&str> = body.split(' ').collect();
        let mut line = String::new();
        let mut ly = y + 74.0;
        for wd in words {
            let trial = if line.is_empty() { wd.to_owned() } else { format!("{line} {wd}") };
            let (tw, _) = crate::annotate::measure_text(&trial, 12.5);
            if tw > 160.0 {
                draw_text(&mut img, (x + 16.0, ly), &line, 12.5, [0x44, 0x55, 0x64, 255]);
                ly += 18.0;
                line = wd.to_owned();
            } else {
                line = trial;
            }
        }
        if !line.is_empty() {
            draw_text(&mut img, (x + 16.0, ly), &line, 12.5, [0x44, 0x55, 0x64, 255]);
        }
    }

    // A highlighted "quote" row beneath the cards.
    let qy = win.1 + 326.0;
    fill_round_rect(&mut img, (cx, qy, win.2 - 28.0, qy + 92.0), 12.0, [0x0A, 0x13, 0x17, 255]);
    fill_round_rect(&mut img, (cx + 16.0, qy + 18.0, cx + 20.0, qy + 74.0), 2.0, [0x00, 0x82, 0xFB, 255]);
    draw_text(&mut img, (cx + 34.0, qy + 18.0), "$ yoink --capture", 15.0, [0xA5, 0xF6, 0x90, 255]);
    draw_text(&mut img, (cx + 34.0, qy + 44.0), "Ready in 40 ms · full-resolution overlay · zero config", 13.0, [0xB0, 0xB5, 0xBB, 255]);

    // Taskbar.
    let tb = hf - 48.0;
    fill_round_rect(&mut img, (0.0, tb, wf, hf), 0.0, [0x1F, 0x1F, 0x22, 245]);
    fill_round_rect(&mut img, (wf * 0.5 - 190.0, tb + 8.0, wf * 0.5 + 190.0, tb + 40.0), 10.0, [0x2C, 0x2D, 0x31, 255]);
    for (i, c) in [[0x01, 0x71, 0xE3, 255], [0xF0, 0x9A, 0x0C, 255], [0x0D, 0x86, 0x26, 255], [0xE3, 0x19, 0x3B, 255]].iter().enumerate() {
        let x = wf * 0.5 - 150.0 + i as f32 * 56.0;
        fill_round_rect(&mut img, (x, tb + 12.0, x + 24.0, tb + 36.0), 7.0, *c);
    }
    let clock = "17:42";
    let (cw, _) = crate::annotate::measure_text(clock, 12.5);
    draw_text(&mut img, (wf - cw - 22.0, tb + 16.0), clock, 12.5, [0xDF, 0xE2, 0xE5, 255]);
    draw_text(&mut img, (22.0, tb + 16.0), "Yoink", 13.0, [0xDF, 0xE2, 0xE5, 255]);

    // A tiny selection hint arrow drawn on the wallpaper so the fixture has detail everywhere.
    for i in 0..40 {
        let x = wf - 220.0 + i as f32 * 2.0;
        let y = 34.0 + (i as f32 * 0.12).sin() * 4.0;
        stroke_segment(&mut img, (x, y), (x + 3.0, y), 2.0, [0x01, 0x71, 0xE3, 120]);
    }

    img
}

fn lerp(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)).round() as u8
}

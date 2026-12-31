//! Screen capture: grabs every monitor and composites them into one virtual-screen image.

use image::RgbaImage;

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct MonitorInfo {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub primary: bool,
}

#[derive(Clone)]
pub struct Capture {
    pub image: RgbaImage,
    /// Physical desktop coordinate of the capture's top-left corner.
    pub origin: (i32, i32),
    /// Logical-to-physical scale used to place the overlay window.
    pub scale: f32,
    pub monitors: Vec<MonitorInfo>,
}

impl Capture {
    pub fn width(&self) -> u32 {
        self.image.width()
    }
    pub fn height(&self) -> u32 {
        self.image.height()
    }
}

/// Captures the union of all monitors.
/// Logical size of the whole virtual screen. The window builder uses this as its
/// default size so the overlay never flashes at a small default size before the
/// per-capture sizing commands land.
pub fn virtual_screen_logical_size() -> Option<(f32, f32)> {
    let screens = screenshots::Screen::all().ok()?;
    if screens.is_empty() {
        return None;
    }
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    let mut scale: f32 = 1.0;
    for s in &screens {
        let d = &s.display_info;
        min_x = min_x.min(d.x);
        min_y = min_y.min(d.y);
        max_x = max_x.max(d.x + d.width as i32);
        max_y = max_y.max(d.y + d.height as i32);
        if d.scale_factor > scale {
            scale = d.scale_factor;
        }
    }
    Some((
        (max_x - min_x) as f32 / scale,
        (max_y - min_y) as f32 / scale,
    ))
}

pub fn capture_virtual_screen() -> Result<Capture, String> {
    let screens = screenshots::Screen::all().map_err(|e| format!("Could not enumerate displays: {e}"))?;
    if screens.is_empty() {
        return Err("No displays found".to_owned());
    }

    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    let mut monitors = Vec::with_capacity(screens.len());
    for s in &screens {
        let d = &s.display_info;
        min_x = min_x.min(d.x);
        min_y = min_y.min(d.y);
        max_x = max_x.max(d.x + d.width as i32);
        max_y = max_y.max(d.y + d.height as i32);
        let scale = if d.scale_factor > 0.0 { d.scale_factor } else { 1.0 };
        monitors.push(MonitorInfo {
            x: d.x,
            y: d.y,
            width: d.width,
            height: d.height,
            scale,
            primary: d.is_primary,
        });
    }

    let width = (max_x - min_x).max(1) as u32;
    let height = (max_y - min_y).max(1) as u32;

    // Fast path: a single monitor needs no canvas allocation or copy at all.
    if screens.len() == 1 {
        let shot = screens[0].capture().map_err(|e| format!("Screen capture failed: {e}"))?;
        let (sw, sh) = (shot.width(), shot.height());
        let rgba = image::RgbaImage::from_raw(sw, sh, shot.into_raw())
            .ok_or_else(|| "Capture buffer had an unexpected size".to_owned())?;
        let scale = if monitors[0].scale > 0.0 { monitors[0].scale } else { 1.0 };
        return Ok(Capture { image: rgba, origin: (min_x, min_y), scale, monitors });
    }

    let mut canvas = RgbaImage::from_pixel(width, height, image::Rgba([0, 0, 0, 255]));

    for (s, m) in screens.iter().zip(monitors.iter()) {
        let shot = s.capture().map_err(|e| format!("Screen capture failed: {e}"))?;
        let (sw, sh) = (shot.width(), shot.height());
        let rgba = image::RgbaImage::from_raw(sw, sh, shot.into_raw())
            .ok_or_else(|| "Capture buffer had an unexpected size".to_owned())?;
        let dx = (m.x - min_x) as i64;
        let dy = (m.y - min_y) as i64;
        image::imageops::overlay(&mut canvas, &rgba, dx, dy);
    }

    let scale = monitors
        .iter()
        .find(|m| m.primary)
        .map(|m| m.scale)
        .unwrap_or(monitors[0].scale)
        .max(0.5);

    Ok(Capture { image: canvas, origin: (min_x, min_y), scale, monitors })
}

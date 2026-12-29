//! Annotation model + a small software rasterizer.
//!
//! Shapes are stored in physical capture pixels, previewed live with egui in the
//! overlay, and flattened into the image by this module before copy / save /
//! upload. Public drawing primitives are also reused to build the QA fixture.

use std::sync::OnceLock;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use eframe::egui::{Pos2, Vec2};
use image::RgbaImage;

use crate::selection::SelRect;

#[derive(Clone, Debug, PartialEq)]
pub enum Annotation {
    Stroke { points: Vec<Pos2>, color: [u8; 4], width: f32 },
    Line { a: Pos2, b: Pos2, color: [u8; 4], width: f32 },
    Arrow { a: Pos2, b: Pos2, color: [u8; 4], width: f32 },
    Rect { rect: SelRect, color: [u8; 4], width: f32 },
    Text { pos: Pos2, text: String, size: f32, color: [u8; 4] },
}

impl Annotation {
    pub fn translate(&mut self, d: Vec2) {
        match self {
            Annotation::Stroke { points, .. } => points.iter_mut().for_each(|p| *p += d),
            Annotation::Line { a, b, .. } | Annotation::Arrow { a, b, .. } => {
                *a += d;
                *b += d;
            }
            Annotation::Rect { rect, .. } => {
                rect.x0 += d.x;
                rect.x1 += d.x;
                rect.y0 += d.y;
                rect.y1 += d.y;
            }
            Annotation::Text { pos, .. } => *pos += d,
        }
    }

    pub fn draw(&self, img: &mut RgbaImage, off_x: f32, off_y: f32) {
        match self {
            Annotation::Stroke { points, color, width } => {
                for pair in points.windows(2) {
                    stroke_segment(
                        img,
                        (pair[0].x - off_x, pair[0].y - off_y),
                        (pair[1].x - off_x, pair[1].y - off_y),
                        *width,
                        *color,
                    );
                }
                if points.len() == 1 {
                    stroke_segment(
                        img,
                        (points[0].x - off_x, points[0].y - off_y),
                        (points[0].x - off_x, points[0].y - off_y),
                        *width,
                        *color,
                    );
                }
            }
            Annotation::Line { a, b, color, width } => stroke_segment(
                img,
                (a.x - off_x, a.y - off_y),
                (b.x - off_x, b.y - off_y),
                *width,
                *color,
            ),
            Annotation::Arrow { a, b, color, width } => stroke_arrow(
                img,
                (a.x - off_x, a.y - off_y),
                (b.x - off_x, b.y - off_y),
                *width,
                *color,
            ),
            Annotation::Rect { rect, color, width } => stroke_rect(
                img,
                (rect.x0 - off_x, rect.y0 - off_y, rect.x1 - off_x, rect.y1 - off_y),
                *width,
                *color,
            ),
            Annotation::Text { pos, text, size, color } => {
                draw_text(img, (pos.x - off_x, pos.y - off_y), text, *size, *color)
            }
        }
    }
}

/// Flatten `annotations` onto a crop of `base` (physical pixel region).
pub fn render_region(
    base: &RgbaImage,
    region: (u32, u32, u32, u32),
    annotations: &[Annotation],
) -> RgbaImage {
    let (rx, ry, rw, rh) = region;
    let rw = rw.min(base.width().saturating_sub(rx)).max(1);
    let rh = rh.min(base.height().saturating_sub(ry)).max(1);
    let mut out = image::imageops::crop_imm(base, rx, ry, rw, rh).to_image();
    let (ox, oy) = (rx as f32, ry as f32);
    for a in annotations {
        a.draw(&mut out, ox, oy);
    }
    out
}

#[inline]
pub fn blend_px(img: &mut RgbaImage, x: i32, y: i32, color: [u8; 4], coverage: f32) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
        return;
    }
    let a = (coverage * (color[3] as f32 / 255.0)).clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let p = img.get_pixel_mut(x as u32, y as u32);
    let inv = 1.0 - a;
    for i in 0..3 {
        p.0[i] = (color[i] as f32 * a + p.0[i] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    }
    p.0[3] = 255;
}

#[inline]
fn dist_point_segment(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let wx = px - a.0;
    let wy = py - a.1;
    let len2 = vx * vx + vy * vy;
    let t = if len2 <= f32::EPSILON { 0.0 } else { ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0) };
    let dx = wx - vx * t;
    let dy = wy - vy * t;
    (dx * dx + dy * dy).sqrt()
}

/// Anti-aliased round-capped line segment.
pub fn stroke_segment(img: &mut RgbaImage, a: (f32, f32), b: (f32, f32), width: f32, color: [u8; 4]) {
    let r = (width * 0.5).max(0.5);
    let min_x = ((a.0.min(b.0)) - r - 1.0).floor().max(0.0) as i32;
    let min_y = ((a.1.min(b.1)) - r - 1.0).floor().max(0.0) as i32;
    let max_x = ((a.0.max(b.0)) + r + 1.0).ceil().min(img.width() as f32) as i32;
    let max_y = ((a.1.max(b.1)) + r + 1.0).ceil().min(img.height() as f32) as i32;
    for y in min_y..max_y {
        for x in min_x..max_x {
            let d = dist_point_segment(x as f32 + 0.5, y as f32 + 0.5, a, b);
            let cov = (r + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_px(img, x, y, color, cov);
            }
        }
    }
}

pub fn arrow_head_len(width: f32) -> f32 {
    (width * 4.6).max(11.0)
}

/// The two arrow-head wing tips for an arrow from `a` to `b`.
pub fn arrow_head_points(a: (f32, f32), b: (f32, f32), width: f32) -> Option<((f32, f32), (f32, f32))> {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.5 {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    let head = arrow_head_len(width).min(len * 0.85);
    let angle = 0.48_f32; // ~27.5 degrees each side
    let (s, c) = angle.sin_cos();
    let h1 = (b.0 + (ux * c - uy * s) * head, b.1 + (ux * s + uy * c) * head);
    let h2 = (b.0 + (ux * c + uy * s) * head, b.1 + (-ux * s + uy * c) * head);
    Some((h1, h2))
}

/// Line with a two-stroke arrow head at `b`.
pub fn stroke_arrow(img: &mut RgbaImage, a: (f32, f32), b: (f32, f32), width: f32, color: [u8; 4]) {
    stroke_segment(img, a, b, width, color);
    if let Some((h1, h2)) = arrow_head_points(a, b, width) {
        stroke_segment(img, b, h1, width, color);
        stroke_segment(img, b, h2, width, color);
    }
}

fn sdf_round_rect(px: f32, py: f32, rect: (f32, f32, f32, f32), radius: f32) -> f32 {
    let cx = (rect.0 + rect.2) * 0.5;
    let cy = (rect.1 + rect.3) * 0.5;
    let hx = (rect.2 - rect.0) * 0.5 - radius;
    let hy = (rect.3 - rect.1) * 0.5 - radius;
    let qx = (px - cx).abs() - hx.max(0.0);
    let qy = (py - cy).abs() - hy.max(0.0);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
}

/// Anti-aliased rounded rectangle outline.
pub fn stroke_rect(img: &mut RgbaImage, rect: (f32, f32, f32, f32), width: f32, color: [u8; 4]) {
    let half = (width * 0.5).max(0.5);
    let radius = (half + 1.5).min((rect.2 - rect.0) * 0.5).min((rect.3 - rect.1) * 0.5);
    let min_x = ((rect.0.min(rect.2)) - half - 2.0).floor().max(0.0) as i32;
    let min_y = ((rect.1.min(rect.3)) - half - 2.0).floor().max(0.0) as i32;
    let max_x = ((rect.0.max(rect.2)) + half + 2.0).ceil().min(img.width() as f32) as i32;
    let max_y = ((rect.1.max(rect.3)) + half + 2.0).ceil().min(img.height() as f32) as i32;
    for y in min_y..max_y {
        for x in min_x..max_x {
            let d = sdf_round_rect(x as f32 + 0.5, y as f32 + 0.5, rect, radius).abs();
            let cov = (half + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_px(img, x, y, color, cov);
            }
        }
    }
}

/// Anti-aliased rounded rectangle fill (used for the QA fixture and vignettes).
pub fn fill_round_rect(img: &mut RgbaImage, rect: (f32, f32, f32, f32), radius: f32, color: [u8; 4]) {
    let min_x = rect.0.floor().max(0.0) as i32;
    let min_y = rect.1.floor().max(0.0) as i32;
    let max_x = rect.2.ceil().min(img.width() as f32) as i32;
    let max_y = rect.3.ceil().min(img.height() as f32) as i32;
    for y in min_y..max_y {
        for x in min_x..max_x {
            let d = sdf_round_rect(x as f32 + 0.5, y as f32 + 0.5, rect, radius);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_px(img, x, y, color, cov);
            }
        }
    }
}

fn font_bytes() -> Option<&'static [u8]> {
    static BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    BYTES
        .get_or_init(|| {
            let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_owned());
            for name in ["segoeuib.ttf", "segoeui.ttf", "arialbd.ttf", "arial.ttf"] {
                if let Ok(bytes) = std::fs::read(format!("{dir}\\Fonts\\{name}")) {
                    return Some(bytes);
                }
            }
            None
        })
        .as_deref()
}

fn font_ref() -> Option<FontRef<'static>> {
    FontRef::try_from_slice(font_bytes()?).ok()
}

/// Returns (width, height) in pixels for a single line of text.
pub fn measure_text(text: &str, size: f32) -> (f32, f32) {
    let Some(font) = font_ref() else {
        return (text.chars().count() as f32 * size * 0.56, size * 1.3);
    };
    let scaled = font.as_scaled(PxScale::from(size));
    let mut width = 0.0;
    let mut prev = None;
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        if let Some(p) = prev {
            width += scaled.kern(p, id);
        }
        width += scaled.h_advance(id);
        prev = Some(id);
    }
    (width, scaled.ascent() - scaled.descent())
}

/// Draws a single line of text; `origin` is the top-left corner.
pub fn draw_text(img: &mut RgbaImage, origin: (f32, f32), text: &str, size: f32, color: [u8; 4]) {
    let Some(font) = font_ref() else {
        return;
    };
    let scaled = font.as_scaled(PxScale::from(size));
    let baseline = origin.1 + scaled.ascent();
    let mut caret = origin.0;
    let mut prev = None;
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        if let Some(p) = prev {
            caret += scaled.kern(p, id);
        }
        let glyph = id.with_scale_and_position(size, ab_glyph::point(caret, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                blend_px(img, px, py, color, coverage);
            });
        }
        caret += scaled.h_advance(id);
        prev = Some(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn white(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]))
    }

    fn red() -> [u8; 4] {
        [0xE3, 0x19, 0x3B, 0xFF]
    }

    #[test]
    fn line_draws_between_endpoints() {
        let mut img = white(100, 40);
        let a = Pos2::new(10.0, 20.0);
        let b = Pos2::new(90.0, 20.0);
        Annotation::Line { a, b, color: red(), width: 4.0 }.draw(&mut img, 0.0, 0.0);
        let mid = img.get_pixel(50, 20);
        assert_eq!(mid.0[0..3], [0xE3, 0x19, 0x3B]);
        assert_eq!(img.get_pixel(50, 5).0[0..3], [255, 255, 255]);
    }

    #[test]
    fn arrow_has_head_and_shaft() {
        let mut img = white(120, 120);
        Annotation::Arrow {
            a: Pos2::new(20.0, 100.0),
            b: Pos2::new(100.0, 20.0),
            color: red(),
            width: 4.0,
        }
        .draw(&mut img, 0.0, 0.0);
        assert_eq!(img.get_pixel(60, 60).0[0..3], [0xE3, 0x19, 0x3B]);
        // midpoints of both arrowhead wings
        assert_eq!(img.get_pixel(91, 23).0[0..3], [0xE3, 0x19, 0x3B]);
        assert_eq!(img.get_pixel(97, 29).0[0..3], [0xE3, 0x19, 0x3B]);
        // and outside the head the canvas stays white
        assert_eq!(img.get_pixel(80, 45).0[0..3], [255, 255, 255]);
    }

    #[test]
    fn rect_is_hollow() {
        let mut img = white(80, 80);
        Annotation::Rect {
            rect: SelRect { x0: 10.0, y0: 10.0, x1: 70.0, y1: 70.0 },
            color: red(),
            width: 4.0,
        }
        .draw(&mut img, 0.0, 0.0);
        assert_eq!(img.get_pixel(10, 40).0[0..3], [0xE3, 0x19, 0x3B]);
        assert_eq!(img.get_pixel(40, 10).0[0..3], [0xE3, 0x19, 0x3B]);
        assert_eq!(img.get_pixel(40, 40).0[0..3], [255, 255, 255]);
    }

    #[test]
    fn text_renders_ink() {
        let mut img = white(200, 60);
        draw_text(&mut img, (8.0, 8.0), "Yoink", 28.0, red());
        let ink = img.pixels().filter(|p| p.0[0..3] != [255, 255, 255]).count();
        assert!(ink > 80, "expected visible glyph ink, got {ink}");
        let (w, _h) = measure_text("Yoink", 28.0);
        assert!(w > 40.0 && w < 140.0, "unexpected width {w}");
    }

    #[test]
    fn render_region_crops_and_offsets() {
        let mut base = white(200, 100);
        base.put_pixel(120, 60, Rgba([0, 0, 255, 255]));
        let ann = vec![Annotation::Stroke {
            points: vec![Pos2::new(110.0, 40.0), Pos2::new(110.0, 40.0)],
            color: red(),
            width: 4.0,
        }];
        let out = render_region(&base, (100, 30, 60, 40), &ann);
        assert_eq!(out.dimensions(), (60, 40));
        assert_eq!(out.get_pixel(20, 30).0[0..3], [0, 0, 255]);
        assert_eq!(out.get_pixel(10, 10).0[0..3], [0xE3, 0x19, 0x3B]);
    }
}

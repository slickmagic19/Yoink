//! Hand-drawn vector icons for the overlay chrome (24×24 design grid).

use std::f32::consts::PI;

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Pen,
    Line,
    Arrow,
    Rect,
    Text,
    Undo,
    Copy,
    Upload,
    Save,
    Link,
    Close,
    Check,
    Warn,
    External,
    Redo,
    Settings,
}

fn grid(rect: Rect) -> impl Fn(f32, f32) -> Pos2 {
    let s = rect.width().min(rect.height()) / 24.0;
    let ox = rect.center().x - 12.0 * s;
    let oy = rect.center().y - 12.0 * s;
    move |x, y| Pos2::new(ox + x * s, oy + y * s)
}

fn stroke_w(rect: Rect) -> f32 {
    (rect.width().min(rect.height()) / 24.0 * 1.75).max(1.35)
}

fn poly(p: &Painter, pts: Vec<Pos2>, w: f32, color: Color32, closed: bool) {
    if pts.len() < 2 {
        return;
    }
    if closed {
        p.add(Shape::closed_line(pts, Stroke::new(w, color)));
    } else {
        p.add(Shape::line(pts, Stroke::new(w, color)));
    }
}

fn capsule_outline(c: Pos2, half_len: f32, radius: f32, angle: f32) -> Vec<Pos2> {
    let dir = Vec2::new(angle.cos(), angle.sin());
    let nrm = Vec2::new(-dir.y, dir.x);
    let mut pts = Vec::new();
    let steps = 9;
    // cap around c + dir*half_len: from +nrm through dir to -nrm
    for i in 0..=steps {
        let a = PI * (i as f32 / steps as f32) - PI * 0.5;
        pts.push(c + dir * half_len + (nrm * a.cos() + dir * a.sin()) * radius);
    }
    // cap around c - dir*half_len: from -nrm through -dir to +nrm
    for i in 0..=steps {
        let a = PI * (i as f32 / steps as f32) + PI * 0.5;
        pts.push(c - dir * half_len + (nrm * a.cos() + dir * a.sin()) * radius);
    }
    pts.push(pts[0]);
    pts
}

pub fn paint(p: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let m = grid(rect);
    let w = stroke_w(rect);
    match icon {
        Icon::Pen => {
            // pencil outline along the 45° diagonal, tip pointing bottom-left
            poly(
                p,
                vec![m(4.2, 19.8), m(6.1, 13.8), m(15.6, 4.3), m(19.7, 8.4), m(10.2, 17.9)],
                w,
                color,
                true,
            );
            poly(p, vec![m(6.1, 13.8), m(10.2, 17.9)], w * 0.85, color, false);
            poly(p, vec![m(13.7, 6.2), m(17.8, 10.3)], w * 0.85, color, false);
        }
        Icon::Line => {
            poly(p, vec![m(5.2, 18.8), m(18.8, 5.2)], w, color, false);
            p.circle_filled(m(5.2, 18.8), w * 1.05, color);
            p.circle_filled(m(18.8, 5.2), w * 1.05, color);
        }
        Icon::Arrow => {
            poly(p, vec![m(5.0, 19.0), m(18.4, 5.6)], w, color, false);
            poly(p, vec![m(11.4, 5.2), m(19.0, 5.0), m(18.8, 12.6)], w, color, false);
        }
        Icon::Rect => {
            let r = Rect::from_min_max(m(4.6, 5.6), m(19.4, 18.4));
            p.rect_stroke(r, 2.6, Stroke::new(w, color), eframe::egui::StrokeKind::Middle);
        }
        Icon::Text => {
            let font = FontId::new(rect.height() * 0.98, theme::semibold());
            p.text(rect.center() + Vec2::new(0.0, -0.5), Align2::CENTER_CENTER, "T", font, color);
        }
        Icon::Undo => {
            // Classic counter-clockwise undo: top bar curving down the right, head pointing left.
            let mut pts = vec![m(3.8, 8.8)];
            let (cx, cy, r) = (14.2, 14.2, 5.4);
            for i in 0..=14 {
                let a = -PI * 0.5 + PI * (i as f32 / 14.0);
                pts.push(m(cx + a.cos() * r, cy + a.sin() * r));
            }
            pts.push(m(11.0, 19.6));
            poly(p, pts, w, color, false);
            poly(p, vec![m(8.6, 3.8), m(3.8, 8.8), m(8.6, 13.8)], w, color, false);
        }
        Icon::Copy => {
            let back = Rect::from_min_max(m(8.8, 4.2), m(19.6, 15.2));
            let front = Rect::from_min_max(m(4.4, 8.8), m(15.2, 19.8));
            let s = rect.width().min(rect.height()) / 24.0;
            p.rect_filled(front.expand(0.0), 2.2 * s, theme::DARK.popover);
            p.rect_stroke(back, 2.2 * s, Stroke::new(w, color), eframe::egui::StrokeKind::Middle);
            p.rect_stroke(front, 2.2 * s, Stroke::new(w, color), eframe::egui::StrokeKind::Middle);
        }
        Icon::Upload => {
            poly(p, vec![m(5.0, 14.6), m(5.0, 19.2), m(19.0, 19.2), m(19.0, 14.6)], w, color, false);
            poly(p, vec![m(12.0, 15.2), m(12.0, 4.8)], w, color, false);
            poly(p, vec![m(7.4, 9.4), m(12.0, 4.8), m(16.6, 9.4)], w, color, false);
        }
        Icon::Save => {
            let outer = Rect::from_min_max(m(4.4, 4.4), m(19.6, 19.6));
            p.rect_stroke(outer, 2.4, Stroke::new(w, color), eframe::egui::StrokeKind::Middle);
            let top = Rect::from_min_max(m(8.0, 4.4), m(16.0, 9.4));
            poly(
                p,
                vec![top.left_bottom(), top.left_top(), top.right_top(), top.right_bottom()],
                w * 0.9,
                color,
                false,
            );
            let label = Rect::from_min_max(m(7.8, 13.4), m(16.2, 19.6));
            p.rect_stroke(label, 1.6, Stroke::new(w * 0.9, color), eframe::egui::StrokeKind::Middle);
        }
        Icon::Link => {
            let s = rect.width().min(rect.height()) / 24.0;
            let a = m(8.7, 15.3);
            let b = m(15.3, 8.7);
            let angle = -PI * 0.25;
            let pts_a: Vec<Pos2> = capsule_outline(a, 2.4 * s, 3.7 * s, angle);
            let pts_b: Vec<Pos2> = capsule_outline(b, 2.4 * s, 3.7 * s, angle);
            poly(p, pts_a, w, color, false);
            poly(p, pts_b, w, color, false);
        }
        Icon::Close => {
            poly(p, vec![m(6.0, 6.0), m(18.0, 18.0)], w * 1.1, color, false);
            poly(p, vec![m(18.0, 6.0), m(6.0, 18.0)], w * 1.1, color, false);
        }
        Icon::Check => {
            poly(p, vec![m(4.8, 12.6), m(10.0, 17.8), m(19.2, 6.6)], w * 1.15, color, false);
        }
        Icon::Warn => {
            poly(p, vec![m(12.0, 4.2), m(21.0, 19.6), m(3.0, 19.6)], w, color, true);
            poly(p, vec![m(12.0, 9.8), m(12.0, 14.4)], w, color, false);
            p.circle_filled(m(12.0, 17.0), w * 0.62, color);
        }
        Icon::External => {
            poly(p, vec![m(9.4, 5.0), m(5.0, 5.0), m(5.0, 19.0), m(19.0, 19.0), m(19.0, 14.6)], w, color, false);
            poly(p, vec![m(11.4, 12.6), m(18.8, 5.2)], w, color, false);
            poly(p, vec![m(13.2, 5.0), m(19.0, 5.0), m(19.0, 10.8)], w, color, false);
        }
        Icon::Redo => {
            // Mirror of the undo glyph: head on the left pointing right, tail curving down the left.
            let mut pts = vec![m(20.2, 8.8)];
            let (cx, cy, r) = (9.8, 14.2, 5.4);
            for i in 0..=14 {
                let a = -PI * 0.5 + PI * (i as f32 / 14.0);
                pts.push(m(cx - a.cos() * r, cy + a.sin() * r));
            }
            pts.push(m(13.0, 19.6));
            poly(p, pts, w, color, false);
            poly(p, vec![m(15.4, 3.8), m(20.2, 8.8), m(15.4, 13.8)], w, color, false);
        }
        Icon::Settings => {
            let c = m(12.0, 12.0);
            let s = rect.width().min(rect.height()) / 24.0;
            p.circle_stroke(c, 3.3 * s, Stroke::new(w, color));
            for i in 0..8 {
                let a = i as f32 * PI * 0.25;
                let (sin, cos) = a.sin_cos();
                poly(
                    p,
                    vec![
                        Pos2::new(c.x + cos * 5.6 * s, c.y + sin * 5.6 * s),
                        Pos2::new(c.x + cos * 8.2 * s, c.y + sin * 8.2 * s),
                    ],
                    w * 1.15,
                    color,
                    false,
                );
            }
        }
    }
}

/// Current-ink swatch: a filled dot with a subtle inner highlight ring.
pub fn paint_swatch(p: &Painter, rect: Rect, ink: Color32) {
    let r = rect.width().min(rect.height()) * 0.30;
    p.circle_filled(rect.center(), r, ink);
    let ring = if ink.r() as u32 + ink.g() as u32 + ink.b() as u32 > 600 {
        Color32::from_black_alpha(80)
    } else {
        Color32::from_white_alpha(80)
    };
    p.circle_stroke(rect.center(), r, Stroke::new(1.2, ring));
}

/// Rotating progress arc with an explicit center/radius (caller passes elapsed seconds).
pub fn paint_spinner_at(p: &Painter, center: Pos2, radius: f32, width: f32, color: Color32, elapsed: f32) {
    let start = elapsed * 5.2;
    let sweep = 2.2f32;
    let steps = 28;
    let mut pts = Vec::new();
    for i in 0..=steps {
        let a = start + sweep * (i as f32 / steps as f32);
        pts.push(Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius));
    }
    p.add(Shape::line(pts, Stroke::new(width, color)));
    // faint track
    let mut track = Vec::new();
    for i in 0..=40 {
        let a = (i as f32 / 40.0) * std::f32::consts::TAU;
        track.push(Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius));
    }
    p.add(Shape::line(track, Stroke::new(width, color.gamma_multiply(0.22))));
}

/// 32×32 tray icon: accent rounded square with white capture-corner brackets.
pub fn tray_icon(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut img = image::RgbaImage::from_pixel(size, size, image::Rgba([0, 0, 0, 0]));
    crate::annotate::fill_round_rect(&mut img, (0.0, 0.0, s, s), s * 0.24, [0x01, 0x71, 0xE3, 255]);
    let m = s * 0.27;
    let l = s * 0.17;
    let far = s - m;
    let w = (s * 0.088).max(1.8);
    let white = [255, 255, 255, 255];
    let seg = |img: &mut image::RgbaImage, a: (f32, f32), b: (f32, f32)| {
        crate::annotate::stroke_segment(img, a, b, w, white);
    };
    seg(&mut img, (m, m + l), (m, m));
    seg(&mut img, (m, m), (m + l, m));
    seg(&mut img, (far - l, m), (far, m));
    seg(&mut img, (far, m), (far, m + l));
    seg(&mut img, (m, far - l), (m, far));
    seg(&mut img, (m, far), (m + l, far));
    seg(&mut img, (far - l, far), (far, far));
    seg(&mut img, (far, far), (far, far - l));
    img.into_raw()
}

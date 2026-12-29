//! Selection geometry and the 8 Lightshot-style resize handles.
//! All coordinates are physical capture pixels unless a name says `logical`.

use eframe::egui::{CursorIcon, Pos2, Rect, Vec2};

pub const MIN_SELECTION_PX: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

#[allow(dead_code)]
impl SelRect {
    pub fn from_points(a: Pos2, b: Pos2) -> Self {
        Self { x0: a.x.min(b.x), y0: a.y.min(b.y), x1: a.x.max(b.x), y1: a.y.max(b.y) }
    }

    pub fn from_min_size(min: Pos2, size: Vec2) -> Self {
        Self { x0: min.x, y0: min.y, x1: min.x + size.x, y1: min.y + size.y }
    }

    pub fn x(&self) -> f32 {
        self.x0
    }
    pub fn y(&self) -> f32 {
        self.y0
    }
    pub fn width(&self) -> f32 {
        (self.x1 - self.x0).max(0.0)
    }
    pub fn height(&self) -> f32 {
        (self.y1 - self.y0).max(0.0)
    }
    pub fn center(&self) -> Pos2 {
        Pos2::new((self.x0 + self.x1) * 0.5, (self.y0 + self.y1) * 0.5)
    }
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width(), self.height())
    }
    pub fn rect(self) -> Rect {
        Rect::from_min_max(Pos2::new(self.x0, self.y0), Pos2::new(self.x1, self.y1))
    }
    pub fn from_rect(r: Rect) -> Self {
        Self { x0: r.min.x, y0: r.min.y, x1: r.max.x, y1: r.max.y }
    }
    pub fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x0: x, y0: y, x1: x + w, y1: y + h }
    }
    pub fn contains(&self, p: Pos2) -> bool {
        p.x >= self.x0 && p.x <= self.x1 && p.y >= self.y0 && p.y <= self.y1
    }
    pub fn width_px(&self) -> u32 {
        self.width().round().max(1.0) as u32
    }
    pub fn height_px(&self) -> u32 {
        self.height().round().max(1.0) as u32
    }

    /// Integer pixel bounds clipped to the capture, for exporting.
    pub fn pixel_bounds(&self, bounds_px: (u32, u32)) -> (u32, u32, u32, u32) {
        let x = self.x0.round().clamp(0.0, bounds_px.0 as f32) as u32;
        let y = self.y0.round().clamp(0.0, bounds_px.1 as f32) as u32;
        let x1 = self.x1.round().clamp(0.0, bounds_px.0 as f32) as u32;
        let y1 = self.y1.round().clamp(0.0, bounds_px.1 as f32) as u32;
        (x, y, x1.saturating_sub(x).max(1), y1.saturating_sub(y).max(1))
    }

    pub fn translate(&self, d: Vec2, bounds: Rect) -> Self {
        let w = self.width();
        let h = self.height();
        let nx = (self.x0 + d.x).clamp(bounds.min.x, (bounds.max.x - w).max(bounds.min.x));
        let ny = (self.y0 + d.y).clamp(bounds.min.y, (bounds.max.y - h).max(bounds.min.y));
        Self { x0: nx, y0: ny, x1: nx + w, y1: ny + h }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

impl Handle {
    pub const ALL: [Handle; 8] = [
        Handle::Nw,
        Handle::N,
        Handle::Ne,
        Handle::E,
        Handle::Se,
        Handle::S,
        Handle::Sw,
        Handle::W,
    ];

    pub fn position(&self, r: SelRect) -> Pos2 {
        let cx = (r.x0 + r.x1) * 0.5;
        let cy = (r.y0 + r.y1) * 0.5;
        match self {
            Handle::Nw => Pos2::new(r.x0, r.y0),
            Handle::N => Pos2::new(cx, r.y0),
            Handle::Ne => Pos2::new(r.x1, r.y0),
            Handle::E => Pos2::new(r.x1, cy),
            Handle::Se => Pos2::new(r.x1, r.y1),
            Handle::S => Pos2::new(cx, r.y1),
            Handle::Sw => Pos2::new(r.x0, r.y1),
            Handle::W => Pos2::new(r.x0, cy),
        }
    }

    pub fn cursor(&self) -> CursorIcon {
        match self {
            Handle::Nw | Handle::Se => CursorIcon::ResizeNwSe,
            Handle::Ne | Handle::Sw => CursorIcon::ResizeNeSw,
            Handle::N | Handle::S => CursorIcon::ResizeVertical,
            Handle::E | Handle::W => CursorIcon::ResizeHorizontal,
        }
    }
}

/// Hit-test the 8 handles. `radius` is the hit radius in physical pixels.
pub fn handle_at(r: SelRect, p: Pos2, radius: f32) -> Option<Handle> {
    Handle::ALL
        .iter()
        .copied()
        .min_by(|a, b| {
            let da = a.position(r).distance(p);
            let db = b.position(r).distance(p);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .filter(|h| h.position(r).distance(p) <= radius)
}

/// Drag a handle: the opposite edge/corner stays pinned, the dragged edges follow the pointer.
pub fn resize(r: SelRect, handle: Handle, p: Pos2, bounds: Rect) -> SelRect {
    let px = p.x.clamp(bounds.min.x, bounds.max.x);
    let py = p.y.clamp(bounds.min.y, bounds.max.y);
    let mut out = r;
    match handle {
        Handle::Nw | Handle::W | Handle::Sw => out.x0 = px.min(r.x1 - MIN_SELECTION_PX),
        Handle::Ne | Handle::E | Handle::Se => out.x1 = px.max(r.x0 + MIN_SELECTION_PX),
        _ => {}
    }
    match handle {
        Handle::Nw | Handle::N | Handle::Ne => out.y0 = py.min(r.y1 - MIN_SELECTION_PX),
        Handle::Sw | Handle::S | Handle::Se => out.y1 = py.max(r.y0 + MIN_SELECTION_PX),
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_points_normalizes() {
        let r = SelRect::from_points(Pos2::new(100.0, 80.0), Pos2::new(40.0, 20.0));
        assert_eq!(r, SelRect { x0: 40.0, y0: 20.0, x1: 100.0, y1: 80.0 });
        assert_eq!((r.width_px(), r.height_px()), (60, 60));
    }

    #[test]
    fn handles_hit_and_resize() {
        let r = SelRect::from_xywh(340.0, 210.0, 612.0, 271.0);
        assert_eq!(handle_at(r, Pos2::new(341.0, 212.0), 9.0), Some(Handle::Nw));
        assert_eq!(handle_at(r, Pos2::new(340.0 + 306.0, 481.0), 9.0), Some(Handle::S));
        assert_eq!(handle_at(r, Pos2::new(600.0, 350.0), 9.0), None);
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let out = resize(r, Handle::Se, Pos2::new(1000.0, 520.0), bounds);
        assert_eq!(out, SelRect { x0: 340.0, y0: 210.0, x1: 1000.0, y1: 520.0 });
        // never collapses past the minimum size
        let tiny = resize(r, Handle::Nw, Pos2::new(2000.0, 2000.0), bounds);
        assert!(tiny.width() >= MIN_SELECTION_PX && tiny.height() >= MIN_SELECTION_PX);
    }

    #[test]
    fn translate_clamps_inside_bounds() {
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let r = SelRect::from_xywh(10.0, 10.0, 100.0, 100.0);
        let moved = r.translate(Vec2::new(-50.0, -50.0), bounds);
        assert_eq!((moved.x0, moved.y0), (0.0, 0.0));
        let far = r.translate(Vec2::new(5000.0, 5000.0), bounds);
        assert_eq!((far.x1, far.y1), (1280.0, 800.0));
    }

    #[test]
    fn pixel_bounds_round_and_clip() {
        let r = SelRect { x0: 10.4, y0: 20.6, x1: 110.5, y1: 60.4 };
        assert_eq!(r.pixel_bounds((1280, 800)), (10, 21, 101, 39));
    }
}

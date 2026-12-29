#![allow(dead_code)]
//! Astryx design tokens translated to egui.
//!
//! Source of truth: meta/astryx `packages/core/src/theme/tokens.stylex.ts`.
//! Astryx is a React/StyleX system, so Yoink ports its palette, spacing grid,
//! radii, elevation shadows, type ramp and motion curve into egui primitives
//! instead of importing the JS tokens.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin,
    Shadow, Stroke, TextStyle, Visuals,
};

/// Astryx spacing grid (4px base unit).
pub mod space {
    pub const X1: f32 = 4.0;
    pub const X2: f32 = 8.0;
    pub const X3: f32 = 12.0;
    pub const X4: f32 = 16.0;
    pub const X5: f32 = 20.0;
    pub const X6: f32 = 24.0;
    pub const X8: f32 = 32.0;
    pub const X12: f32 = 48.0;
}

/// Astryx corner radii.
pub mod radius {
    pub const INNER: u8 = 4;
    pub const ELEMENT: u8 = 8;
    pub const CONTAINER: u8 = 12;
    pub const PAGE: u8 = 28;
    pub const FULL: u8 = 255;
}

/// Astryx motion: fast = 175ms, ease cubic-bezier(0.24, 1, 0.4, 1).
pub const MOTION_FAST: f32 = 0.175;

/// Astryx type ramp sizes.
pub const FS_CAPTION: f32 = 10.0;
pub const FS_SMALL: f32 = 12.0;
pub const FS_BODY: f32 = 14.0;
pub const FS_LEAD: f32 = 17.0;
pub const FS_H2: f32 = 20.0;
pub const FS_H1: f32 = 24.0;

/// The `FontFamily::Name` handle for the semibold (600) face.
pub fn semibold() -> FontFamily {
    FontFamily::Name(Arc::from("yoink-semibold"))
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub surface: Color32,
    pub body: Color32,
    pub popover: Color32,
    pub muted: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_disabled: Color32,
    pub border: Color32,
    pub border_emphasized: Color32,
    pub border_control: Color32,
    pub accent: Color32,
    pub accent_muted: Color32,
    pub text_accent: Color32,
    pub error_bg: Color32,
    pub error_border: Color32,
    pub error_text: Color32,
    pub success_bg: Color32,
    pub success_border: Color32,
    pub success_text: Color32,
}

/// Light theme tokens (from tokens.stylex.ts).
pub const LIGHT: Palette = Palette {
    surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    body: Color32::from_rgb(0xF1, 0xF4, 0xF7),
    popover: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    muted: Color32::from_rgba_premultiplied(0x01, 0x0D, 0x16, 0x0C),
    text_primary: Color32::from_rgb(0x0A, 0x13, 0x17),
    text_secondary: Color32::from_rgb(0x44, 0x55, 0x64),
    text_disabled: Color32::from_rgb(0xA4, 0xB0, 0xBC),
    border: Color32::from_rgba_premultiplied(0x04, 0x0D, 0x16, 0x19),
    border_emphasized: Color32::from_rgb(0xCC, 0xD3, 0xDB),
    border_control: Color32::from_rgb(0x87, 0x8D, 0x95),
    accent: Color32::from_rgb(0x00, 0x64, 0xE0),
    accent_muted: Color32::from_rgba_premultiplied(0x00, 0x1A, 0x32, 0x33),
    text_accent: Color32::from_rgb(0x00, 0x64, 0xE0),
    error_bg: Color32::from_rgba_premultiplied(0x2D, 0x05, 0x0C, 0x33),
    error_border: Color32::from_rgb(0xE3, 0x19, 0x3B),
    error_text: Color32::from_rgb(0x7B, 0x02, 0x10),
    success_bg: Color32::from_rgba_premultiplied(0x07, 0x25, 0x13, 0x33),
    success_border: Color32::from_rgb(0x0D, 0x86, 0x26),
    success_text: Color32::from_rgb(0x09, 0x44, 0x1F),
};

/// Dark theme tokens (from tokens.stylex.ts).
pub const DARK: Palette = Palette {
    surface: Color32::from_rgb(0x1F, 0x1F, 0x22),
    body: Color32::from_rgb(0x11, 0x11, 0x12),
    popover: Color32::from_rgb(0x28, 0x29, 0x2C),
    muted: Color32::from_rgba_premultiplied(0x08, 0x08, 0x09, 0x7F),
    text_primary: Color32::from_rgb(0xDF, 0xE2, 0xE5),
    text_secondary: Color32::from_rgb(0xB0, 0xB5, 0xBB),
    text_disabled: Color32::from_rgb(0x6F, 0x74, 0x7C),
    border: Color32::from_rgba_premultiplied(0x17, 0x17, 0x17, 0x19),
    border_emphasized: Color32::from_rgb(0x49, 0x4D, 0x53),
    border_control: Color32::from_rgb(0x66, 0x6A, 0x70),
    accent: Color32::from_rgb(0x01, 0x71, 0xE3),
    accent_muted: Color32::from_rgba_premultiplied(0x00, 0x20, 0x3E, 0x3F),
    text_accent: Color32::from_rgb(0x3E, 0x9E, 0xFB),
    error_bg: Color32::from_rgba_premultiplied(0x38, 0x06, 0x0F, 0x33),
    error_border: Color32::from_rgb(0xF5, 0x39, 0x4F),
    error_text: Color32::from_rgb(0xFF, 0xB2, 0xB8),
    success_bg: Color32::from_rgba_premultiplied(0x05, 0x20, 0x10, 0x33),
    success_border: Color32::from_rgb(0x0B, 0x99, 0x1F),
    success_text: Color32::from_rgb(0xA5, 0xF6, 0x90),
};

/// Annotation ink palette (Lightshot-style: red default, then the full ring).
pub const INKS: [(&str, Color32); 8] = [
    ("Red", Color32::from_rgb(0xE3, 0x19, 0x3B)),
    ("Orange", Color32::from_rgb(0xF9, 0x73, 0x16)),
    ("Yellow", Color32::from_rgb(0xF5, 0xC4, 0x00)),
    ("Green", Color32::from_rgb(0x0D, 0x86, 0x26)),
    ("Blue", Color32::from_rgb(0x00, 0x64, 0xE0)),
    ("Purple", Color32::from_rgb(0x7C, 0x3A, 0xED)),
    ("Black", Color32::from_rgb(0x0A, 0x13, 0x17)),
    ("White", Color32::from_rgb(0xFF, 0xFF, 0xFF)),
];

/// Elevation shadows (light factor = 0.1; dark raises alpha to .2 / .3).
pub mod elevation {
    use super::*;

    pub const LOW_OFFSET: [i8; 2] = [0, 1];
    pub const HIGH_OFFSET: [i8; 2] = [0, 8];

    pub fn low_dark() -> Shadow {
        Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(56) }
    }

    pub fn high_dark() -> Shadow {
        Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(80) }
    }

    pub fn high_light() -> Shadow {
        Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(28) }
    }
}

fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_owned());
    let read = |name: &str| std::fs::read(format!("{dir}\\Fonts\\{name}")).ok();
    let regular = read("segoeui.ttf");
    let semibold_bytes = read("segoeuib.ttf").or_else(|| regular.clone());
    let mono = read("consola.ttf");

    if let Some(bytes) = regular.clone() {
        fonts.font_data.insert("segoe".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".to_owned());
    }
    if let Some(bytes) = semibold_bytes {
        fonts.font_data.insert("segoe-semibold".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(semibold())
            .or_default()
            .push("segoe-semibold".to_owned());
        let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        fonts.families.entry(semibold()).or_default().extend(fallback);
    }
    if let Some(bytes) = mono {
        fonts.font_data.insert("consolas".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "consolas".to_owned());
    }
    ctx.set_fonts(fonts);
}

/// Install the Astryx type ramp and a calm dark base for the overlay chrome.
pub fn apply(ctx: &Context) {
    install_fonts(ctx);
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(TextStyle::Small, FontId::new(FS_SMALL, FontFamily::Proportional));
        style.text_styles.insert(TextStyle::Body, FontId::new(FS_BODY, FontFamily::Proportional));
        style.text_styles.insert(TextStyle::Button, FontId::new(FS_BODY, FontFamily::Proportional));
        style.text_styles.insert(TextStyle::Heading, FontId::new(FS_LEAD, semibold()));
        style.text_styles.insert(TextStyle::Monospace, FontId::new(FS_SMALL, FontFamily::Monospace));
        style.spacing.item_spacing = egui::vec2(space::X2, space::X2);
        style.spacing.button_padding = egui::vec2(space::X3, space::X2);
        style.visuals = Visuals::dark();
        style.visuals.override_text_color = Some(DARK.text_primary);
        style.visuals.window_fill = DARK.popover;
        style.visuals.panel_fill = DARK.body;
        style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, DARK.border_emphasized);
        style.visuals.selection.bg_fill = DARK.accent_muted;
        style.visuals.selection.stroke = Stroke::new(1.0, DARK.text_accent);
    });
}

/// A floating Astryx "popover" surface: background-popover, 1px border, container radius, high shadow.
pub fn popover_frame(pad: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(DARK.popover)
        .stroke(Stroke::new(1.0, DARK.border_emphasized))
        .corner_radius(CornerRadius::same(radius::CONTAINER))
        .shadow(elevation::high_dark())
        .inner_margin(Margin::same(pad))
}

/// Rounded pill (radius full) for badges and hint chips.
pub fn chip_frame(pad_x: i8, pad_y: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgba_premultiplied(0x1F, 0x1F, 0x22, 0xF0))
        .stroke(Stroke::new(1.0, DARK.border_emphasized))
        .corner_radius(CornerRadius::same(radius::ELEMENT))
        .shadow(elevation::low_dark())
        .inner_margin(Margin::symmetric(pad_x, pad_y))
}

pub fn accent_button_frame(radius_px: u8, pad_x: i8, pad_y: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(DARK.accent)
        .corner_radius(CornerRadius::same(radius_px))
        .inner_margin(Margin::symmetric(pad_x, pad_y))
}

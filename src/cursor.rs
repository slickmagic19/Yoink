//! "Include mouse cursor" — stamps the live mouse pointer into the frozen
//! screenshot. Because the pointer is composited into the captured image
//! itself, the overlay preview, copies, saves and uploads all contain it 1:1.

use image::RgbaImage;

#[derive(Clone, Debug)]
pub struct CursorImage {
    pub width: u32,
    pub height: u32,
    /// Hotspot inside the bitmap (where the pointer tip actually is).
    pub hotspot: (i32, i32),
    /// Non-premultiplied RGBA pixels, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

impl CursorImage {
    pub fn new(width: u32, height: u32, hotspot: (i32, i32), rgba: Vec<u8>) -> Self {
        Self { width, height, hotspot, rgba }
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y * self.width + x) * 4) as usize;
        self.rgba.get(i..i + 4).map(|p| [p[0], p[1], p[2], p[3]])
    }
}

/// Alpha-composites `cursor` onto `dst` with its top-left corner at (`left`, `top`).
/// Pixels outside the image are clipped. Returns the number of pixels painted.
pub fn composite(dst: &mut RgbaImage, cursor: &CursorImage, left: i64, top: i64) -> u32 {
    let mut painted = 0;
    let (dw, dh) = (dst.width() as i64, dst.height() as i64);
    for cy in 0..cursor.height {
        let y = top + cy as i64;
        if y < 0 || y >= dh {
            continue;
        }
        for cx in 0..cursor.width {
            let x = left + cx as i64;
            if x < 0 || x >= dw {
                continue;
            }
            let Some(src) = cursor.pixel(cx, cy) else { continue };
            let a = src[3] as f32 / 255.0;
            if a <= 0.0 {
                continue;
            }
            let p = dst.get_pixel_mut(x as u32, y as u32);
            for i in 0..3 {
                p.0[i] = (src[i] as f32 * a + p.0[i] as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
            }
            p.0[3] = 255;
            painted += 1;
        }
    }
    painted
}

/// Composites the cursor so that its hotspot lands on `screen_pos` in desktop
/// coordinates. `origin` is the physical desktop coordinate of the capture's
/// top-left pixel.
pub fn stamp_at(dst: &mut RgbaImage, cursor: &CursorImage, screen_pos: (i32, i32), origin: (i32, i32)) -> u32 {
    let left = screen_pos.0 as i64 - origin.0 as i64 - cursor.hotspot.0 as i64;
    let top = screen_pos.1 as i64 - origin.1 as i64 - cursor.hotspot.1 as i64;
    composite(dst, cursor, left, top)
}

/// Stamps the current system pointer (if visible) into a fresh capture.
pub fn stamp_system_cursor(dst: &mut RgbaImage, origin: (i32, i32)) -> Option<(i32, i32)> {
    let (cursor, pos) = system_cursor()?;
    stamp_at(dst, &cursor, pos, origin);
    Some(pos)
}

/// A classic arrow pointer bitmap for QA renders and tests.
pub fn demo_arrow() -> CursorImage {
    const W: u32 = 22;
    const H: u32 = 30;
    // Outline polygon of the Windows-style arrow, in cursor pixels.
    let outline: [(f32, f32); 7] = [
        (0.0, 0.0),
        (0.0, 21.0),
        (5.2, 16.2),
        (8.6, 24.0),
        (12.0, 22.4),
        (8.7, 14.8),
        (15.0, 14.8),
    ];
    let inside = |px: f32, py: f32| -> bool {
        let mut c = false;
        let mut j = outline.len() - 1;
        for i in 0..outline.len() {
            let (xi, yi) = outline[i];
            let (xj, yj) = outline[j];
            if ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi) {
                c = !c;
            }
            j = i;
        }
        c
    };
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        for x in 0..W {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let fill = inside(fx, fy);
            let border = fill
                && !(inside(fx - 1.0, fy) && inside(fx + 1.0, fy) && inside(fx, fy - 1.0) && inside(fx, fy + 1.0));
            let i = ((y * W + x) * 4) as usize;
            if border {
                rgba[i..i + 4].copy_from_slice(&[0x0A, 0x13, 0x17, 255]);
            } else if fill {
                rgba[i..i + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 255]);
            }
        }
    }
    CursorImage::new(W, H, (0, 0), rgba)
}

#[cfg(windows)]
mod imp {
    use super::CursorImage;
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
        DIB_RGB_COLORS, HBITMAP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorInfo, GetIconInfo, CURSORINFO, CURSOR_SHOWING, ICONINFO,
    };

    fn read_color_bitmap(hbm: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
        let mut bmp: BITMAP = unsafe { std::mem::zeroed() };
        let got = unsafe {
            GetObjectW(hbm, std::mem::size_of::<BITMAP>() as i32, &mut bmp as *mut BITMAP as *mut c_void)
        };
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            return None;
        }
        let (w, h) = (bmp.bmWidth as u32, bmp.bmHeight as u32);
        let hdc = unsafe { GetDC(std::ptr::null_mut()) };
        if hdc.is_null() {
            return None;
        }
        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0, // BI_RGB
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let lines = unsafe {
            GetDIBits(hdc, hbm, 0, h, buf.as_mut_ptr() as *mut c_void, &mut bmi, DIB_RGB_COLORS)
        };
        unsafe { ReleaseDC(std::ptr::null_mut(), hdc) };
        if lines == 0 {
            return None;
        }
        // BGRA -> RGBA; if the source has no alpha channel at all, treat any
        // non-black pixel as opaque (legacy color cursors).
        let has_alpha = buf.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for i in 0..(w * h) as usize {
            let b = buf[i * 4];
            let g = buf[i * 4 + 1];
            let r = buf[i * 4 + 2];
            let a = if has_alpha {
                buf[i * 4 + 3]
            } else if r != 0 || g != 0 || b != 0 {
                255
            } else {
                0
            };
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, a]);
        }
        Some((w, h, rgba))
    }

    fn read_mono_mask(hbm: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
        let mut bmp: BITMAP = unsafe { std::mem::zeroed() };
        let got = unsafe {
            GetObjectW(hbm, std::mem::size_of::<BITMAP>() as i32, &mut bmp as *mut BITMAP as *mut c_void)
        };
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            return None;
        }
        let w = bmp.bmWidth as u32;
        let h = (bmp.bmHeight as u32) / 2;
        if h == 0 {
            return None;
        }
        let hdc = unsafe { GetDC(std::ptr::null_mut()) };
        if hdc.is_null() {
            return None;
        }
        let stride = w.div_ceil(32) * 4;
        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32 * 2),
            biPlanes: 1,
            biBitCount: 1,
            biCompression: 0,
            ..Default::default()
        };
        let mut buf = vec![0u8; (stride * h * 2) as usize];
        let lines = unsafe {
            GetDIBits(hdc, hbm, 0, h * 2, buf.as_mut_ptr() as *mut c_void, &mut bmi, DIB_RGB_COLORS)
        };
        unsafe { ReleaseDC(std::ptr::null_mut(), hdc) };
        if lines == 0 {
            return None;
        }
        let bit = |row: u32, col: u32| -> bool {
            let idx = (row * stride + col / 8) as usize;
            (buf[idx] >> (7 - (col % 8))) & 1 == 1
        };
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let and = bit(y, x);
                let xor = bit(y + h, x);
                let px: [u8; 4] = match (and, xor) {
                    (true, false) => [0, 0, 0, 0],
                    (true, true) => [255, 255, 255, 255],
                    (false, true) => [255, 255, 255, 255],
                    (false, false) => [10, 19, 23, 255],
                };
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&px);
            }
        }
        Some((w, h, rgba))
    }

    /// Reads the current pointer bitmap and its physical screen position.
    pub fn system_cursor() -> Option<(CursorImage, (i32, i32))> {
        unsafe {
            let mut ci: CURSORINFO = std::mem::zeroed();
            ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
            if GetCursorInfo(&mut ci) == 0 || ci.flags & CURSOR_SHOWING == 0 || ci.hCursor.is_null() {
                return None;
            }
            let mut ii: ICONINFO = std::mem::zeroed();
            if GetIconInfo(ci.hCursor, &mut ii) == 0 {
                return None;
            }
            let color = if !ii.hbmColor.is_null() {
                read_color_bitmap(ii.hbmColor)
            } else {
                None
            };
            let data = color.or_else(|| {
                if !ii.hbmMask.is_null() {
                    read_mono_mask(ii.hbmMask)
                } else {
                    None
                }
            });
            if !ii.hbmColor.is_null() {
                DeleteObject(ii.hbmColor);
            }
            if !ii.hbmMask.is_null() {
                DeleteObject(ii.hbmMask);
            }
            let (w, h, rgba) = data?;
            let pos = POINT { x: ci.ptScreenPos.x, y: ci.ptScreenPos.y };
            Some((CursorImage::new(w, h, (ii.xHotspot as i32, ii.yHotspot as i32), rgba), (pos.x, pos.y)))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::CursorImage;
    pub fn system_cursor() -> Option<(CursorImage, (i32, i32))> {
        None
    }
}

pub use imp::system_cursor;

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn solid(w: u32, h: u32, px: [u8; 4]) -> CursorImage {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            v.extend_from_slice(&px);
        }
        CursorImage::new(w, h, (0, 0), v)
    }

    #[test]
    fn composite_alpha_blends_and_clips() {
        let mut dst = RgbaImage::from_pixel(10, 10, Rgba([0, 0, 0, 255]));
        let cur = solid(3, 3, [255, 0, 0, 128]);
        let painted = composite(&mut dst, &cur, 8, -1);
        // rows -1..=1, so 2 rows x 3 cols clipped to 2 cols x 2 rows = 4
        assert_eq!(painted, 4);
        let p = dst.get_pixel(8, 0);
        assert!(p.0[0] > 120 && p.0[0] < 135, "blended red channel: {}", p.0[0]);
        assert_eq!(p.0[1], 0);
        assert_eq!(dst.get_pixel(0, 0).0, [0, 0, 0, 255]);
    }

    #[test]
    fn fully_transparent_pixels_are_skipped() {
        let mut dst = RgbaImage::from_pixel(4, 4, Rgba([10, 20, 30, 255]));
        let cur = solid(2, 2, [255, 255, 255, 0]);
        assert_eq!(composite(&mut dst, &cur, 0, 0), 0);
        assert_eq!(dst.get_pixel(1, 1).0, [10, 20, 30, 255]);
    }

    #[test]
    fn stamp_honours_hotspot_origin_and_scale() {
        let mut dst = RgbaImage::from_pixel(20, 20, Rgba([0, 0, 0, 255]));
        let mut cur = solid(3, 3, [0, 255, 0, 255]);
        cur.hotspot = (1, 1);
        // Capture origin at desktop (100, 200); pointer at (105, 204) => image pixel (5, 4)
        let painted = stamp_at(&mut dst, &cur, (105, 204), (100, 200));
        assert_eq!(painted, 9);
        assert_eq!(dst.get_pixel(5, 4).0, [0, 255, 0, 255]);
        assert_eq!(dst.get_pixel(4, 3).0, [0, 255, 0, 255]);
        assert_eq!(dst.get_pixel(6, 5).0, [0, 255, 0, 255]);
        assert_eq!(dst.get_pixel(3, 3).0, [0, 0, 0, 255]);
    }

    #[test]
    fn cursor_outside_capture_is_a_noop() {
        let mut dst = RgbaImage::from_pixel(8, 8, Rgba([0, 0, 0, 255]));
        let cur = solid(4, 4, [255, 255, 255, 255]);
        assert_eq!(stamp_at(&mut dst, &cur, (100, 100), (0, 0)), 0);
        assert!(dst.pixels().all(|p| p.0 == [0, 0, 0, 255]));
    }

    #[test]
    fn demo_arrow_has_ink_and_is_anchored_at_tip() {
        let arrow = demo_arrow();
        assert!(arrow.width > 10 && arrow.height > 10);
        assert_eq!(arrow.hotspot, (0, 0));
        let opaque = arrow.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
        assert!(opaque > 100, "arrow should have visible pixels, got {opaque}");
        // Tip is ink, far corner is transparent.
        assert_eq!(arrow.pixel(1, 1).unwrap()[3], 255);
        assert_eq!(arrow.pixel(arrow.width - 1, arrow.height - 1).unwrap()[3], 0);
    }
}

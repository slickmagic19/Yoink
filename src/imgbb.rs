//! imgbb upload pipeline: size-safe compression first, then a form-encoded upload
//! with byte-level progress. The endpoint can be redirected with
//! `YOINK_IMGBB_ENDPOINT` (used by QA and tests against a local mock).

use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, RgbaImage};
use serde::Deserialize;

pub const IMGBB_ENDPOINT: &str = "https://api.imgbb.com/1/upload";
/// imgbb's hard per-file cap.
pub const IMGBB_LIMIT_BYTES: usize = 32 * 1024 * 1024;
/// Yoink keeps a safety margin below the cap so an upload can never be rejected for size.
pub const SAFE_LIMIT_BYTES: usize = 30 * 1024 * 1024;
/// Screenshots that encode to PNG at or under this size stay lossless.
pub const PNG_KEEP_BYTES: usize = 1024 * 1024;
/// What a shared link is compressed to: uploads aim to fit this, so the page
/// loads fast for whoever opens the link.
pub const WEB_TARGET_BYTES: usize = 2 * 1024 * 1024;
/// Hard ceiling: nothing is uploaded above this; anything bigger is compressed
/// hard (lower quality, then downscaled) until it fits.
pub const WEB_HARD_LIMIT_BYTES: usize = 5 * 1024 * 1024;

pub fn endpoint() -> String {
    std::env::var("YOINK_IMGBB_ENDPOINT")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| IMGBB_ENDPOINT.to_owned())
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct PreparedImage {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub ext: &'static str,
    pub width: u32,
    pub height: u32,
    pub original_bytes: usize,
    pub notes: Vec<String>,
    pub quality: Option<u8>,
}

pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut buf, CompressionType::Default, FilterType::Adaptive);
    encoder
        .write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(buf)
}

pub fn encode_jpeg(img: &RgbaImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    let mut buf = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, quality);
    encoder
        .encode_image(&rgb)
        .map_err(|e| format!("JPEG encode failed: {e}"))?;
    Ok(buf)
}

/// Lossless WebP: identical pixels to the PNG source, usually a third of the
/// size for screenshots.
pub fn encode_webp_lossless(img: &RgbaImage) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut buf = Vec::new();
    let enc = image::codecs::webp::WebPEncoder::new_lossless(&mut buf);
    enc.write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgba8)
        .map_err(|e| format!("WebP encode failed: {e}"))?;
    Ok(buf)
}

/// AVIF: far smaller than JPEG at the same visual quality, which is what keeps
/// full-page screenshots small enough to load quickly from a link.
pub fn encode_avif(img: &RgbaImage, quality: u8, speed: u8) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut buf = Vec::new();
    let enc = image::codecs::avif::AvifEncoder::new_with_speed_quality(&mut buf, speed, quality);
    enc.write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgba8)
        .map_err(|e| format!("AVIF encode failed: {e}"))?;
    Ok(buf)
}

/// Compression was cancelled by the user.
pub const CANCELLED: &str = "cancelled";

/// Compress an image for the web, lossless wherever it can be.
///
/// 1. PNGs at or under 1 MB stay as they are (lossless, instant to load).
/// 2. Otherwise lossless WebP is tried first: same pixels as the PNG, usually a
///    third of the size. If it fits the 2 MB web target, that is the answer.
/// 3. Next AVIF (q80 → 68 → 56 → 44, full resolution): a fraction of the JPEG
///    size at the same visual quality, so almost every screenshot lands far
///    under the target.
/// 4. If AVIF cannot meet the target at full resolution the image is downscaled
///    (×0.82) and retried, and the JPEG ladder stays as the safety net.
///
/// Nothing is ever uploaded above the hard 5 MB ceiling (or `limit`).
pub fn prepare_image(img: &RgbaImage, limit: usize) -> Result<PreparedImage, String> {
    static NEVER: AtomicBool = AtomicBool::new(false);
    prepare_image_with(img, limit, &NEVER)
}

/// Same as [`prepare_image`], but polls `cancel` between ladder steps.
pub fn prepare_image_with(img: &RgbaImage, limit: usize, cancel: &AtomicBool) -> Result<PreparedImage, String> {
    const JPEG_LADDER: [u8; 5] = [90, 80, 70, 58, 48];
    const AVIF_QUALITY: u8 = 80;
    const AVIF_SPEED: u8 = 10;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err("The image is empty".to_owned());
    }
    let hard = limit.min(WEB_HARD_LIMIT_BYTES);
    let goal = limit.min(WEB_TARGET_BYTES);
    let png = encode_png(img)?;
    let original_bytes = png.len();
    // Small screenshots stay lossless: a PNG under a megabyte loads instantly.
    if original_bytes <= goal.min(PNG_KEEP_BYTES) {
        return Ok(PreparedImage {
            bytes: png,
            mime: "image/png",
            ext: "png",
            width: w,
            height: h,
            original_bytes,
            notes: Vec::new(),
            quality: None,
        });
    }

    let mut notes = vec![format!(
        "PNG was {} MB — compressing for web (target {} MB, max {} MB)",
        mb(original_bytes),
        mb(goal),
        mb(hard)
    )];

    // Lossless pass: WebP keeps every pixel and is much smaller than PNG.
    let mut fallback: Option<PreparedImage> = None;
    let webp_opt = encode_webp_lossless(img).ok().filter(|w| w.len() < original_bytes);
    if let Some(webp) = webp_opt {
        if webp.len() <= goal {
            notes.push(format!("lossless WebP {} MB", mb(webp.len())));
            return Ok(PreparedImage {
                bytes: webp,
                mime: "image/webp",
                ext: "webp",
                width: w,
                height: h,
                original_bytes,
                notes,
                quality: None,
            });
        }
        if webp.len() <= hard {
            let mut fb_notes = notes.clone();
            fb_notes.push(format!("lossless WebP {} MB", mb(webp.len())));
            fallback = Some(PreparedImage {
                bytes: webp,
                mime: "image/webp",
                ext: "webp",
                width: w,
                height: h,
                original_bytes,
                notes: fb_notes,
                quality: None,
            });
        }
    }

    let mut scale: f32 = 1.0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.to_owned());
        }
        let candidate = if scale < 0.999 {
            let nw = ((w as f32 * scale).round() as u32).max(1);
            let nh = ((h as f32 * scale).round() as u32).max(1);
            image::imageops::resize(img, nw, nh, image::imageops::FilterType::Triangle)
        } else {
            img.clone()
        };
        let (cw, ch) = candidate.dimensions();

        // AVIF, full resolution only, one shot at high quality: the same visual
        // quality for a fraction of the JPEG bytes. AV1 encoding is expensive,
        // so it is only tried at the original size and only once.
        if scale >= 0.999 {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.to_owned());
            }
            if let Ok(avif) = encode_avif(&candidate, AVIF_QUALITY, AVIF_SPEED) {
                if avif.len() <= goal {
                    notes.push(format!("AVIF q{AVIF_QUALITY} at {cw}×{ch} · {} MB", mb(avif.len())));
                    return Ok(PreparedImage {
                        bytes: avif,
                        mime: "image/avif",
                        ext: "avif",
                        width: cw,
                        height: ch,
                        original_bytes,
                        notes,
                        quality: Some(AVIF_QUALITY),
                    });
                }
                if avif.len() <= hard && fallback.is_none() {
                    let mut fb_notes = notes.clone();
                    fb_notes.push(format!("AVIF q{AVIF_QUALITY} at {cw}×{ch} · {} MB", mb(avif.len())));
                    fallback = Some(PreparedImage {
                        bytes: avif,
                        mime: "image/avif",
                        ext: "avif",
                        width: cw,
                        height: ch,
                        original_bytes,
                        notes: fb_notes,
                        quality: Some(AVIF_QUALITY),
                    });
                }
            }
        }

        // JPEG safety net (also covers builds/environments without AVIF).
        for quality in JPEG_LADDER {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.to_owned());
            }
            let jpeg = encode_jpeg(&candidate, quality)?;
            if jpeg.len() <= goal {
                notes.push(format!("JPEG q{quality} at {cw}×{ch} · {} MB", mb(jpeg.len())));
                return Ok(PreparedImage {
                    bytes: jpeg,
                    mime: "image/jpeg",
                    ext: "jpg",
                    width: cw,
                    height: ch,
                    original_bytes,
                    notes,
                    quality: Some(quality),
                });
            }
            if jpeg.len() <= hard && fallback.is_none() {
                let mut fb_notes = notes.clone();
                fb_notes.push(format!("JPEG q{quality} at {cw}×{ch} · {} MB", mb(jpeg.len())));
                fallback = Some(PreparedImage {
                    bytes: jpeg,
                    mime: "image/jpeg",
                    ext: "jpg",
                    width: cw,
                    height: ch,
                    original_bytes,
                    notes: fb_notes,
                    quality: Some(quality),
                });
            }
        }
        if scale <= 0.3 {
            break;
        }
        scale *= 0.82;
    }
    match fallback {
        Some(f) => Ok(f),
        None => Err(format!("Could not compress the image under {} MB", mb(goal))),
    }
}

fn mb(bytes: usize) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0))
}

pub fn format_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", (bytes as f64 / 1024.0).round() as u64)
    } else {
        format!("{bytes} B")
    }
}

pub fn validate_api_key(key: &str) -> Result<String, String> {
    let k = key.trim();
    if k.is_empty() {
        return Err("Paste your imgbb API key to continue.".to_owned());
    }
    if k.len() < 8 || k.len() > 128 || !k.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("That doesn't look like an imgbb API key. Keys are letters and numbers only.".to_owned());
    }
    Ok(k.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedSummary {
    pub bytes: usize,
    pub original_bytes: usize,
    pub width: u32,
    pub height: u32,
    pub mime: &'static str,
    pub quality: Option<u8>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct UploadSuccess {
    pub url: String,
    pub viewer_url: String,
    pub delete_url: Option<String>,
    pub prepared: PreparedSummary,
    pub elapsed_ms: u64,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct UploadFailure {
    pub message: String,
    pub invalid_key: bool,
    pub status: Option<u16>,
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Optimizing,
    Uploading,
}

#[derive(Clone, Debug)]
pub enum UploadEvent {
    Stage(Stage),
    Progress { fraction: f32, sent: usize, total: usize },
    Done(UploadSuccess),
    Failed(UploadFailure),
}

struct ProgressReader<'a> {
    data: &'a [u8],
    pos: usize,
    cb: &'a mut dyn FnMut(f32),
    cancel: Option<&'a AtomicBool>,
}

impl Read for ProgressReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(c) = self.cancel {
            if c.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, CANCELLED));
            }
        }
        let remaining = self.data.len() - self.pos;
        if remaining == 0 {
            return Ok(0);
        }
        let n = buf.len().min(16 * 1024).min(remaining);
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        (self.cb)(self.pos as f32 / self.data.len().max(1) as f32);
        Ok(n)
    }
}

fn pct_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[derive(Deserialize)]
struct ApiResp {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    data: Option<ApiData>,
    #[serde(default)]
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct ApiData {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    display_url: Option<String>,
    #[serde(default)]
    url_viewer: Option<String>,
    #[serde(default)]
    delete_url: Option<String>,
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    message: Option<String>,
}

/// Build the form body for imgbb: `key=…&image=<base64>&name=…`.
pub fn build_form_body(api_key: &str, base64_image: &str, name: &str) -> String {
    format!(
        "key={}&image={}&name={}",
        pct_encode(api_key.trim()),
        pct_encode(base64_image),
        pct_encode(name)
    )
}

/// Upload an already-prepared image. `on_progress` receives 0.0..=1.0 as request bytes leave.
#[allow(dead_code)]
pub fn upload_prepared(
    endpoint: &str,
    api_key: &str,
    base_name: &str,
    prepared: &PreparedImage,
    on_progress: &mut dyn FnMut(f32),
) -> Result<UploadSuccess, UploadFailure> {
    upload_prepared_with_cancel(endpoint, api_key, base_name, prepared, on_progress, None)
}

/// Same as [`upload_prepared`] but can be aborted mid-transfer via `cancel`.
pub fn upload_prepared_with_cancel(
    endpoint: &str,
    api_key: &str,
    base_name: &str,
    prepared: &PreparedImage,
    on_progress: &mut dyn FnMut(f32),
    cancel: Option<&AtomicBool>,
) -> Result<UploadSuccess, UploadFailure> {
    let b64 = base64::engine::general_purpose::STANDARD.encode(&prepared.bytes);
    let body = build_form_body(api_key, &b64, base_name);
    let total = body.len();
    let fail = |message: String, invalid_key: bool, status: Option<u16>| UploadFailure {
        message,
        invalid_key,
        status,
        cancelled: false,
    };
    if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
        return Err(UploadFailure {
            message: CANCELLED.to_owned(),
            invalid_key: false,
            status: None,
            cancelled: true,
        });
    }

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(180)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into();

    let started = Instant::now();
    let mut reader = ProgressReader { data: body.as_bytes(), pos: 0, cb: on_progress, cancel };
    let response = agent
        .post(endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded; charset=utf-8")
        .header("Accept", "application/json")
        .header("Content-Length", total.to_string())
        .send(ureq::SendBody::from_reader(&mut reader));

    let mut response = match response {
        Ok(r) => r,
        Err(e) => {
            if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                return Err(UploadFailure {
                    message: CANCELLED.to_owned(),
                    invalid_key: false,
                    status: None,
                    cancelled: true,
                });
            }
            return Err(fail(friendly_network_error(&e), false, None));
        }
    };
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    let parsed = serde_json::from_str::<ApiResp>(&text).ok();

    if status == 200 {
        if let Some(parsed) = parsed {
            if parsed.success {
                if let Some(data) = parsed.data {
                    if let Some(url) = data.url.clone().or(data.display_url.clone()) {
                        let viewer_url = data.url_viewer.clone().unwrap_or_else(|| url.clone());
                        return Ok(UploadSuccess {
                            url,
                            viewer_url,
                            delete_url: data.delete_url,
                            prepared: PreparedSummary {
                                bytes: prepared.bytes.len(),
                                original_bytes: prepared.original_bytes,
                                width: prepared.width,
                                height: prepared.height,
                                mime: prepared.mime,
                                quality: prepared.quality,
                                notes: prepared.notes.clone(),
                            },
                            elapsed_ms: started.elapsed().as_millis() as u64,
                        });
                    }
                }
                return Err(fail("imgbb accepted the upload but returned no link.".to_owned(), false, Some(status)));
            }
            let msg = parsed
                .error
                .and_then(|e| e.message)
                .unwrap_or_else(|| "imgbb rejected the upload.".to_owned());
            let invalid_key = looks_like_key_error(&msg);
            return Err(fail(msg, invalid_key, Some(status)));
        }
        return Err(fail("imgbb returned an unexpected response.".to_owned(), false, Some(status)));
    }

    let msg = parsed
        .and_then(|p| p.error)
        .and_then(|e| e.message)
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| format!("imgbb returned HTTP {status}."));
    let invalid_key = status == 400 && looks_like_key_error(&msg);
    Err(fail(msg, invalid_key, Some(status)))
}

fn looks_like_key_error(message: &str) -> bool {
    let m = message.to_lowercase();
    m.contains("api key") || m.contains("api v1 key") || m.contains("invalid key") || m.contains("key is invalid")
}

fn friendly_network_error(err: &ureq::Error) -> String {
    let text = err.to_string();
    let lower = text.to_lowercase();
    if lower.contains("timeout") || lower.contains("timed out") {
        "imgbb took too long to respond. Check your connection and try again.".to_owned()
    } else if lower.contains("dns") || lower.contains("connect") || lower.contains("resolve") || lower.contains("network") {
        "Couldn't reach imgbb. Check your internet connection and try again.".to_owned()
    } else {
        format!("Upload failed: {text}")
    }
}

pub struct UploadJob {
    pub image: RgbaImage,
    pub api_key: String,
    pub endpoint: String,
    pub base_name: String,
    pub cancel: Arc<AtomicBool>,
}

/// Runs compression + upload on a worker thread and streams progress events.
pub fn spawn_upload(job: UploadJob) -> Receiver<UploadEvent> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let started = Instant::now();
        let cancelled = || UploadFailure {
            message: CANCELLED.to_owned(),
            invalid_key: false,
            status: None,
            cancelled: true,
        };
        let _ = tx.send(UploadEvent::Stage(Stage::Optimizing));
        let prepared = match prepare_image_with(&job.image, SAFE_LIMIT_BYTES, &job.cancel) {
            Ok(p) => p,
            Err(e) if e == CANCELLED => {
                let _ = tx.send(UploadEvent::Failed(cancelled()));
                return;
            }
            Err(e) => {
                let _ = tx.send(UploadEvent::Failed(UploadFailure {
                    message: format!("Could not prepare the image: {e}"),
                    invalid_key: false,
                    status: None,
                    cancelled: false,
                }));
                return;
            }
        };
        if job.cancel.load(Ordering::Relaxed) {
            let _ = tx.send(UploadEvent::Failed(cancelled()));
            return;
        }
        let _ = tx.send(UploadEvent::Stage(Stage::Uploading));
        let mut last_pct = -1i32;
        let result = upload_prepared_with_cancel(
            &job.endpoint,
            &job.api_key,
            &job.base_name,
            &prepared,
            &mut |f| {
                let pct = (f * 100.0) as i32;
                if pct != last_pct {
                    last_pct = pct;
                    let _ = tx.send(UploadEvent::Progress { fraction: f, sent: 0, total: 0 });
                }
            },
            Some(&job.cancel),
        );
        match result {
            Ok(mut s) => {
                s.elapsed_ms = started.elapsed().as_millis() as u64;
                let _ = tx.send(UploadEvent::Done(s));
            }
            Err(e) => {
                let _ = tx.send(UploadEvent::Failed(e));
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use std::io::Write;
    use std::net::TcpListener;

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

    #[test]
    fn small_image_stays_png() {
        let img = RgbaImage::from_pixel(64, 32, Rgba([255, 255, 255, 255]));
        let out = prepare_image(&img, SAFE_LIMIT_BYTES).unwrap();
        assert_eq!(out.mime, "image/png");
        assert!(out.bytes.len() < 1024);
        assert!(out.bytes.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    #[test]
    fn oversized_png_is_compressed_under_limit() {
        let img = noise(900, 600, 7);
        let limit = 250 * 1024;
        let out = prepare_image(&img, limit).unwrap();
        assert!(out.bytes.len() <= limit, "got {} bytes for limit {limit}", out.bytes.len());
        assert_eq!(out.mime, "image/jpeg");
        assert!(out.bytes.starts_with(&[0xFF, 0xD8]), "expected JPEG SOI");
        assert!(out.quality.is_some());
        assert!(!out.notes.is_empty());
    }

    #[test]
    fn big_screenshot_is_web_optimized() {
        // A noisy full-page screenshot encodes to several MB of PNG; the web
        // path must bring it under the 2 MB target as JPEG at full resolution.
        let img = noise(1400, 900, 11);
        let png = encode_png(&img).unwrap();
        assert!(png.len() > WEB_TARGET_BYTES, "fixture too small: {} bytes", png.len());
        let out = prepare_image(&img, SAFE_LIMIT_BYTES).unwrap();
        eprintln!("big screenshot: {} bytes {} {}", out.bytes.len(), out.mime, out.notes.join(" | "));
        assert!(out.bytes.len() <= WEB_TARGET_BYTES, "got {} bytes", out.bytes.len());
        assert!(out.bytes.len() <= WEB_HARD_LIMIT_BYTES);
        assert!(
            matches!(out.mime, "image/avif" | "image/webp" | "image/jpeg"),
            "unexpected mime {}",
            out.mime
        );
        assert_eq!((out.width, out.height), (1400, 900), "should stay full resolution");
    }

    #[test]
    fn compression_converges_for_extreme_limit() {
        let img = noise(1600, 1000, 99);
        let limit = 200 * 1024;
        let out = prepare_image(&img, limit).unwrap();
        assert!(out.bytes.len() <= limit);
        assert!(out.width < 1600, "expected downscale, got {}x{}", out.width, out.height);
    }

    #[test]
    fn validates_api_key_shape() {
        assert!(validate_api_key("  ").is_err());
        assert!(validate_api_key("short").is_err());
        assert!(validate_api_key("bad key with spaces 1234567890").is_err());
        assert_eq!(validate_api_key(" 0123456789abcdef0123456789abcdef ").unwrap(), "0123456789abcdef0123456789abcdef");
    }

    fn start_mock(status: u16, _body: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            // read headers
            loop {
                let n = stream.read(&mut tmp).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                    let len = head
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                        .unwrap_or(0);
                    while buf.len() < pos + 4 + len {
                        let n = stream.read(&mut tmp).unwrap();
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                    }
                    let body = String::from_utf8_lossy(&buf[pos + 4..]).to_string();
                    let resp = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{_body}",
                        _body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                    return body;
                }
            }
            String::new()
        });
        (format!("http://{addr}/1/upload"), handle)
    }

    #[test]
    fn upload_hits_endpoint_and_parses_link() {
        let (endpoint, handle) = start_mock(
            200,
            r#"{"data":{"id":"abc","url":"https://i.ibb.co/abc/yoink.png","url_viewer":"https://ibb.co/abc","delete_url":"https://ibb.co/delete/abc"},"success":true,"status":200}"#,
        );
        let img = RgbaImage::from_pixel(32, 32, Rgba([1, 2, 3, 255]));
        let prepared = prepare_image(&img, SAFE_LIMIT_BYTES).unwrap();
        let mut progress = Vec::new();
        let ok = upload_prepared(&endpoint, "0123456789abcdef0123456789abcdef", "yoink-test", &prepared, &mut |f| {
            progress.push(f)
        })
        .unwrap();
        assert_eq!(ok.url, "https://i.ibb.co/abc/yoink.png");
        assert_eq!(ok.viewer_url, "https://ibb.co/abc");
        assert_eq!(ok.delete_url.as_deref(), Some("https://ibb.co/delete/abc"));
        assert_eq!(ok.prepared.bytes, prepared.bytes.len());
        let body = handle.join().unwrap();
        assert!(body.starts_with("key=0123456789abcdef0123456789abcdef&image="), "unexpected body prefix");
        assert!(body.contains("&name=yoink-test"));
        assert!(progress.windows(2).all(|w| w[0] <= w[1]), "progress must be monotonic");
        assert!(*progress.last().unwrap() > 0.99);
    }

    #[test]
    fn upload_surfaces_invalid_key() {
        let (endpoint, _handle) = start_mock(
            400,
            r#"{"status_code":400,"error":{"message":"Invalid API v1 key","code":100},"status_txt":"Bad Request","success":false}"#,
        );
        let img = RgbaImage::from_pixel(8, 8, Rgba([1, 2, 3, 255]));
        let prepared = prepare_image(&img, SAFE_LIMIT_BYTES).unwrap();
        let err = upload_prepared(&endpoint, "deadbeefdeadbeefdeadbeefdeadbeef", "yoink-test", &prepared, &mut |_| {}).unwrap_err();
        assert!(err.invalid_key);
        assert_eq!(err.status, Some(400));
        assert!(err.message.contains("Invalid API v1 key"));
    }

    #[test]
    fn network_failure_is_reported() {
        let img = RgbaImage::from_pixel(8, 8, Rgba([1, 2, 3, 255]));
        let prepared = prepare_image(&img, SAFE_LIMIT_BYTES).unwrap();
        // port 1 is closed on Windows loopback
        let err = upload_prepared("http://127.0.0.1:1/1/upload", "0123456789abcdef0123456789abcdef", "x", &prepared, &mut |_| {}).unwrap_err();
        assert!(!err.invalid_key);
        assert!(!err.message.is_empty());
    }
}

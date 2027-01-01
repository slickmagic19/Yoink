//! Yoink's overlay: frozen screenshot, dimmed region, selection with 8 handles,
//! magnifier, right-side annotation toolbar, bottom action bar, and the imgbb
//! upload flow (API-key dialog → compression → upload with progress).

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Area, Button, Color32, Context, CornerRadius, CursorIcon, FontId, Frame, Id, Key,
    Label, LayerId, Margin, Order, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke,
    StrokeKind, TextEdit, TextureHandle, TextureOptions, Ui, Vec2, ViewportCommand, WindowLevel,
};
use image::RgbaImage;

use crate::annotate::{self, Annotation};
use crate::capture::{self, Capture};
use crate::cursor;
use crate::hotkey::{Hooks, MENU_CAPTURE, MENU_FORGET_KEY, MENU_QUIT, MENU_SETTINGS, MENU_UPDATE};
use crate::icons::{self, Icon};
use crate::imgbb::{self, Stage, UploadEvent, UploadFailure, UploadJob};
use crate::keycombo::{self, ComboKey, KeyCombo};
use crate::notify::{self, NotifyOutcome};
use crate::qa::QaRuntime;
use crate::secrets;
use crate::selection::{self, Handle, SelRect};
use crate::settings::{self, Settings};
use crate::startup;
use crate::theme::{self, DARK};
use crate::update::{self, ReleaseInfo};

const BTN: f32 = 40.0;
const PAD: f32 = 6.0;
const GAP: f32 = 4.0;
const TOOLBAR_W: f32 = BTN + PAD * 2.0;
const TOOLBAR_H: f32 = PAD * 2.0 + 8.0 * BTN + 8.0 * GAP + 1.0;
const ACTIONBAR_W: f32 = PAD * 2.0 + 5.0 * BTN + 5.0 * GAP + 1.0;
const ACTIONBAR_H: f32 = BTN + PAD * 2.0;
const CARD_W: f32 = 380.0;
const EDGE: f32 = 8.0;
const BAR_GAP: f32 = 12.0;
const HANDLE_SIZE: f32 = 9.0;
const HANDLE_HIT: f32 = 9.0;
const MAG_HALF: i32 = 10;
const MAG_ZOOM: f32 = 6.0;
const ACCENT_BORDER: Color32 = Color32::from_rgb(0x3E, 0x9E, 0xFB);
const UV_FULL: Rect = Rect { min: Pos2::new(0.0, 0.0), max: Pos2::new(1.0, 1.0) };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pen,
    Line,
    Arrow,
    Rect,
    Text,
}

impl Tool {
    const ALL: [Tool; 5] = [Tool::Pen, Tool::Line, Tool::Arrow, Tool::Rect, Tool::Text];

    fn icon(self) -> Icon {
        match self {
            Tool::Pen => Icon::Pen,
            Tool::Line => Icon::Line,
            Tool::Arrow => Icon::Arrow,
            Tool::Rect => Icon::Rect,
            Tool::Text => Icon::Text,
        }
    }

    fn tooltip(self) -> &'static str {
        match self {
            Tool::Pen => "Pencil  (1)",
            Tool::Line => "Line  (2)",
            Tool::Arrow => "Arrow  (3)",
            Tool::Rect => "Rectangle  (4)",
            Tool::Text => "Text  (5)",
        }
    }

    fn from_digit(key: Key) -> Option<Tool> {
        match key {
            Key::Num1 => Some(Tool::Pen),
            Key::Num2 => Some(Tool::Line),
            Key::Num3 => Some(Tool::Arrow),
            Key::Num4 => Some(Tool::Rect),
            Key::Num5 => Some(Tool::Text),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    None,
    Creating { start: Pos2 },
    Moving { start: Pos2, orig: SelRect },
    Resizing { handle: Handle, orig: SelRect },
    Drawing { start: Pos2 },
}

struct TextSession {
    pos: Pos2,
    buffer: String,
    size: f32,
    focus: bool,
}

#[derive(Clone)]
enum UploadUi {
    Idle,
    Optimizing,
    Uploading { fraction: f32, sent: usize, total: usize },
    Failed(UploadFailure),
}

/// Outcome of the Save-as dialog running on its own thread.
enum SaveResult {
    Saved,
    Cancelled,
    Failed(String),
}

/// UI state of the version checker / self-updater.
#[derive(Clone)]
enum UpdateUi {
    Idle,
    Checking,
    UpToDate(String),
    Available(ReleaseInfo),
    Downloading { fraction: f32, got: u64, total: Option<u64> },
    Restarting,
    Error(String),
}

enum InstallEvent {
    Progress { got: u64, total: Option<u64> },
    Installed,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Success,
    Error,
}

struct Toast {
    text: String,
    kind: ToastKind,
    until: Instant,
}

#[derive(Clone, Copy)]
struct Geo {
    toolbar: Option<Rect>,
    actionbar: Option<Rect>,
    card: Option<Rect>,
    palette: Option<Rect>,
}

impl Geo {
    fn pointer_over(&self, p: Pos2) -> bool {
        let hit = |r: Option<Rect>| r.map(|r| r.contains(p)).unwrap_or(false);
        hit(self.toolbar) || hit(self.actionbar) || hit(self.card) || hit(self.palette)
    }
}

enum Action {
    SetTool(Option<Tool>),
    TogglePalette,
    SetInk(Color32),
    Undo,
    Redo,
    Copy,
    Upload,
    Save,
    Close,
    RetryUpload,
    DismissError,
    CancelUpload,
    OpenUrl(String),
    DialogCancel,
    DialogSubmit,
    DialogToggleShow,
    OpenSettings,
    CloseSettings,
    ReplaceKey,
    RemoveKey,
    SetHotkey(String),
    SetTheme(String),
    SetMagnifier(bool),
    SetNotify(bool),
    SetCursorCapture(bool),
    SetStartup(bool),
    BeginHotkeyRecord,
    CancelHotkeyRecord,
    CheckUpdates,
    InstallUpdate,
    OpenUpdateDialog,
    CloseUpdateDialog,
    CancelUpdate,
}

pub struct YoinkApp {
    hooks: Option<Hooks>,
    capture: Option<Capture>,
    capture_tex: Option<TextureHandle>,
    selection: Option<SelRect>,
    drag: Drag,
    hot_handle: Option<Handle>,
    /// `None` = Move mode (drag inside the selection to reposition it).
    tool: Option<Tool>,
    ink: Color32,
    palette_open: bool,
    annotations: Vec<Annotation>,
    redo: Vec<Annotation>,
    draft: Option<Annotation>,
    text: Option<TextSession>,
    text_rect: Option<Rect>,
    cursor: CursorIcon,
    api_key: Option<String>,
    key_source: Option<String>,
    upload: UploadUi,
    upload_rx: Option<Receiver<UploadEvent>>,
    upload_cancel: Option<Arc<AtomicBool>>,
    /// Save-as dialog running on a worker thread (never blocks the UI). The
    /// overlay is hidden while the native dialog is up so it can't cover it.
    save_rx: Option<Receiver<SaveResult>>,
    /// Version checker + seamless self-updater state.
    update: UpdateUi,
    update_release: Option<ReleaseInfo>,
    update_dialog: bool,
    update_check_rx: Option<Receiver<(bool, Result<ReleaseInfo, String>)>>,
    update_install_rx: Option<Receiver<InstallEvent>>,
    update_cancel: Option<Arc<AtomicBool>>,
    update_next_check: Instant,
    update_exit_at: Option<Instant>,
    /// QA hook: `YOINK_AUTO_UPDATE=1` checks at launch, installs a newer release
    /// automatically, and a relaunched up-to-date build writes `YOINK_AUTO_MARKER`.
    auto_update: bool,
    show_key_dialog: bool,
    settings_open: bool,
    settings: Settings,
    key_input: String,
    key_error: Option<String>,
    key_show: bool,
    key_focus: bool,
    toast: Option<Toast>,
    pending_close: Option<Instant>,
    notice: Option<String>,
    qa: Option<QaRuntime>,
    qa_cursor: Option<Pos2>,
    idle_hidden: bool,
    /// Set while the overlay window still has to be shown, after its size and
    /// position have gone through winit (showing it in the same pass made the
    /// window appear at its tiny idle size for a frame or two).
    pending_show: bool,
    /// `--update-dialog`: open the update check window on the first pass.
    open_update_on_start: bool,
    /// `--settings-dialog`: open the settings window on the first pass.
    open_settings_on_start: bool,
    /// True only when Yoink itself asked to close (tray Quit / update restart),
    /// so a closed dialog never ends the tray process.
    allow_close: bool,
    /// Registry-backed state of "Launch Yoink when Windows starts".
    startup_on: bool,
    startup_error: Option<String>,
    /// Hotkey recorder state (Settings → Change hotkey…).
    recording_hotkey: bool,
    hotkey_error: Option<String>,
    /// Narrow QA width for the Settings dialog.
    settings_narrow: bool,
    /// Cached magnifier lens texture (rebuilt only when the cursor pixel changes).
    mag_tex: std::cell::RefCell<Option<TextureHandle>>,
    mag_key: std::cell::Cell<(i32, i32)>,
    /// Throttles re-asserting overlay focus/always-on-top while capturing.
    focus_retry_at: Instant,
}

impl YoinkApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        auto_capture: bool,
        qa: Option<QaRuntime>,
        open_update_dialog: bool,
        open_settings_dialog: bool,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        theme::apply(ctx);
        if let Ok(exe) = std::env::current_exe() {
            update::cleanup_old(&exe);
        }
        let settings = settings::load();
        let auto_update = std::env::var("YOINK_AUTO_UPDATE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let qa_mode = qa.is_some();
        let (api_key, key_source) = if qa_mode {
            (std::env::var("YOINK_QA_API_KEY").ok(), None)
        } else {
            match secrets::load() {
                Some((k, backend)) => (Some(k), Some(backend.label().to_owned())),
                None => (None, None),
            }
        };
        let hooks = Some(Hooks::init(ctx, &settings.hotkey));

        let mut app = YoinkApp {
            hooks,
            capture: None,
            capture_tex: None,
            selection: None,
            drag: Drag::None,
            hot_handle: None,
            tool: None,
            ink: theme::INKS[0].1,
            palette_open: false,
            annotations: Vec::new(),
            redo: Vec::new(),
            draft: None,
            text: None,
            text_rect: None,
            cursor: CursorIcon::Default,
            api_key,
            key_source,
            upload: UploadUi::Idle,
            upload_rx: None,
            upload_cancel: None,
            save_rx: None,
            update: UpdateUi::Idle,
            update_release: None,
            update_dialog: false,
            update_check_rx: None,
            update_install_rx: None,
            update_cancel: None,
            update_next_check: Instant::now()
                + Duration::from_millis(if auto_update { 600 } else { 3000 }),
            update_exit_at: None,
            auto_update,
            show_key_dialog: false,
            settings_open: false,
            settings,
            key_input: String::new(),
            key_error: None,
            key_show: false,
            key_focus: false,
            toast: None,
            pending_close: None,
            notice: None,
            qa: None,
            qa_cursor: None,
            idle_hidden: false,
            pending_show: false,
            open_update_on_start: open_update_dialog,
            open_settings_on_start: open_settings_dialog,
            allow_close: false,
            startup_on: false,
            startup_error: None,
            recording_hotkey: false,
            hotkey_error: None,
            settings_narrow: false,
            mag_tex: std::cell::RefCell::new(None),
            mag_key: std::cell::Cell::new((i32::MIN, i32::MIN)),
            focus_retry_at: Instant::now(),
        };

        if let Some(qa) = qa {
            let scene = qa.scene.clone();
            let capture = qa.build_capture();
            app.qa = Some(qa);
            app.qa_pre_settings(&scene);
            match capture {
                Ok(cap) => {
                    app.begin_overlay(ctx, cap);
                    app.apply_qa_scene(ctx, &scene);
                }
                Err(e) => app.set_notice(ctx, format!("QA capture failed: {e}")),
            }
        } else if auto_capture {
            app.start_capture(ctx);
        }
        app
    }

    // -----------------------------------------------------------------------
    // Session / window lifecycle
    // -----------------------------------------------------------------------

    fn start_capture(&mut self, ctx: &Context) {
        if self.capture.is_some() || self.save_rx.is_some() {
            return;
        }
        match capture::capture_virtual_screen() {
            Ok(cap) => self.begin_overlay(ctx, cap),
            Err(e) => self.set_notice(ctx, e),
        }
    }

    fn begin_overlay(&mut self, ctx: &Context, mut cap: Capture) {
        if self.settings.capture_cursor {
            let qa_scene = self.qa.as_ref().map(|q| q.scene.clone());
            match qa_scene.as_deref() {
                Some("cursor-on") => {
                    let cur = cursor::system_cursor().map(|(c, _)| c).unwrap_or_else(cursor::demo_arrow);
                    let (w, h) = (cap.width() as i32, cap.height() as i32);
                    let pos = (cap.origin.0 + w * 58 / 100, cap.origin.1 + h * 62 / 100);
                    cursor::stamp_at(&mut cap.image, &cur, pos, cap.origin);
                }
                Some(_) => {}
                None => {
                    cursor::stamp_system_cursor(&mut cap.image, cap.origin);
                }
            }
        }
        // Screenshots are opaque, so build Color32 pixels directly (skips the
        // per-pixel un-multiply pass of from_rgba_unmultiplied).
        let raw = cap.image.as_raw();
        let mut pixels = Vec::with_capacity((cap.width() * cap.height()) as usize);
        for p in raw.as_chunks::<4>().0 {
            pixels.push(if p[3] == 255 {
                egui::Color32::from_rgba_premultiplied(p[0], p[1], p[2], 255)
            } else {
                egui::Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3])
            });
        }
        let color_image = egui::ColorImage::new([cap.width() as usize, cap.height() as usize], pixels);
        let tex = ctx.load_texture("yoink-capture", color_image, TextureOptions::LINEAR);
        let scale = cap.scale;
        let size = Vec2::new(cap.width() as f32 / scale, cap.height() as f32 / scale);
        let pos = Pos2::new(cap.origin.0 as f32 / scale, cap.origin.1 as f32 / scale);

        ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
        // Non-resizable: without this, Windows treats the top/edge pixels as a
        // resize border, showing resize arrows and resizing the overlay instead
        // of starting a selection.
        ctx.send_viewport_cmd(ViewportCommand::Resizable(false));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
        // Visible(true) is sent from `logic` on the next pass: the size and
        // position commands above have to land first, otherwise the window shows
        // at its tiny idle size for a frame or two (a flash over the desktop).
        self.pending_show = true;
        ctx.request_repaint();
        let _ = strip_overlay_resize_frame(cap.origin, (cap.width() as i32, cap.height() as i32));
        start_z_order_guard();

        self.capture = Some(cap);
        self.capture_tex = Some(tex);
        self.idle_hidden = false;
        self.reset_selection();
        self.notice = None;
        self.tool = None;
        self.ink = theme::INKS[0].1;
    }

    fn reset_selection(&mut self) {
        self.selection = None;
        self.drag = Drag::None;
        self.hot_handle = None;
        self.annotations.clear();
        self.redo.clear();
        self.draft = None;
        self.text = None;
        self.text_rect = None;
        self.palette_open = false;
        if let Some(c) = self.upload_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.upload = UploadUi::Idle;
        self.upload_rx = None;
        self.pending_close = None;
        self.show_key_dialog = false;
        self.key_input.clear();
        self.key_error = None;
        self.recording_hotkey = false;
        self.hotkey_error = None;
    }

    fn close_overlay(&mut self, ctx: &Context) {
        release_mouse_capture();
        OVERLAY_ZGUARD.store(false, std::sync::atomic::Ordering::SeqCst);
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        self.reset_selection();
        self.settings_open = false;
        self.capture = None;
        self.capture_tex = None;
        self.toast = None;
        self.cursor = CursorIcon::Default;
        self.idle_hidden = true;
        self.recording_hotkey = false;
        self.hotkey_error = None;
        self.startup_error = None;
    }

    /// Shows one of the app's own dialogs (Settings, update check) in a normal
    /// window. They used to open inside the capture overlay, which meant a
    /// screenshot was taken and the screen covered just to check for updates.
    fn open_dialog_window(&mut self, ctx: &Context, size: Vec2, title: &str) {
        if self.capture.is_some() {
            return;
        }
        self.idle_hidden = false;
        // A native Windows title names the dialog the user is looking at.
        ctx.send_viewport_cmd(ViewportCommand::Title(format!("{title} — Yoink")));
        ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(320.0, 140.0)));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    /// Hides the window again after a dialog closes without a capture behind it.
    fn hide_dialog_window(&mut self, ctx: &Context) {
        if self.capture.is_none() && !self.update_dialog && !self.settings_open && self.notice.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Title("Yoink".to_owned()));
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.idle_hidden = true;
        }
    }

    fn set_notice(&mut self, ctx: &Context, msg: String) {
        self.idle_hidden = false;
        self.notice = Some(msg);
        ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(460.0, 210.0)));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(140.0, 140.0)));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn screen_rect(&self) -> Rect {
        match &self.capture {
            Some(cap) => {
                let s = cap.scale;
                Rect::from_min_size(Pos2::ZERO, Vec2::new(cap.width() as f32 / s, cap.height() as f32 / s))
            }
            None => Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0)),
        }
    }

    fn to_logical_rect(&self, r: Rect, scale: f32) -> Rect {
        Rect::from_min_max(to_logical(r.min, scale), to_logical(r.max, scale))
    }

    fn ink_rgba(&self) -> [u8; 4] {
        [self.ink.r(), self.ink.g(), self.ink.b(), 255]
    }

    fn dialog_open(&self) -> bool {
        self.show_key_dialog || self.settings_open
    }

    fn upload_busy(&self) -> bool {
        matches!(self.upload, UploadUi::Optimizing | UploadUi::Uploading { .. })
    }

    // -----------------------------------------------------------------------
    // Geometry
    // -----------------------------------------------------------------------

    fn handles_visible(&self) -> bool {
        match self.selection {
            Some(sel) => {
                !matches!(self.drag, Drag::Drawing { .. })
                    && sel.width() >= 10.0
                    && sel.height() >= 10.0
            }
            None => false,
        }
    }

    fn card_height(&self) -> f32 {
        match self.upload {
            UploadUi::Idle => 0.0,
            UploadUi::Optimizing => 76.0,
            UploadUi::Uploading { .. } => 96.0,
            UploadUi::Failed(_) => 124.0,
        }
    }

    fn compute_geo(&self, screen: Rect) -> Geo {
        let mut geo = Geo { toolbar: None, actionbar: None, card: None, palette: None };
        let Some(sel) = self.selection else { return geo };
        let scale = self.capture.as_ref().map(|c| c.scale).unwrap_or(1.0);
        let sel_l = self.to_logical_rect(sel.rect(), scale);

        // Right-side annotation toolbar.
        let tx = if sel_l.right() + BAR_GAP + TOOLBAR_W <= screen.right() - EDGE {
            sel_l.right() + BAR_GAP
        } else {
            (sel_l.left() - BAR_GAP - TOOLBAR_W).max(screen.left() + EDGE)
        };
        let ty = (sel_l.center().y - TOOLBAR_H * 0.5)
            .clamp(screen.top() + EDGE, (screen.bottom() - EDGE - TOOLBAR_H).max(screen.top() + EDGE));
        let toolbar = Rect::from_min_size(Pos2::new(tx, ty), Vec2::new(TOOLBAR_W, TOOLBAR_H));
        geo.toolbar = Some(toolbar);

        // Bottom action bar.
        let ax = (sel_l.center().x - ACTIONBAR_W * 0.5)
            .clamp(screen.left() + EDGE, (screen.right() - EDGE - ACTIONBAR_W).max(screen.left() + EDGE));
        let below = sel_l.bottom() + BAR_GAP;
        let ay = if below + ACTIONBAR_H <= screen.bottom() - EDGE {
            below
        } else {
            (sel_l.top() - BAR_GAP - ACTIONBAR_H).max(screen.top() + EDGE)
        };
        let actionbar = Rect::from_min_size(Pos2::new(ax, ay), Vec2::new(ACTIONBAR_W, ACTIONBAR_H));
        geo.actionbar = Some(actionbar);

        // Progress / result card under the action bar.
        let ch = self.card_height();
        if ch > 0.0 {
            let cx = (actionbar.center().x - CARD_W * 0.5)
                .clamp(screen.left() + EDGE, (screen.right() - EDGE - CARD_W).max(screen.left() + EDGE));
            let below_bar = actionbar.bottom() + 8.0;
            let cy = if below_bar + ch <= screen.bottom() - EDGE {
                below_bar
            } else if actionbar.top() - 8.0 - ch >= screen.top() + EDGE {
                actionbar.top() - 8.0 - ch
            } else {
                (screen.bottom() - EDGE - ch).max(screen.top() + EDGE)
            };
            geo.card = Some(Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(CARD_W, ch)));
        }

        if self.palette_open {
            let pw = PAD * 2.0 + 4.0 * 30.0 + 3.0 * GAP;
            let ph = PAD * 2.0 + 2.0 * 30.0 + GAP;
            let swatch_cy = toolbar.top() + PAD + 5.0 * (BTN + GAP) + BTN * 0.5;
            let px = if toolbar.left() - 8.0 - pw >= screen.left() + EDGE {
                toolbar.left() - 8.0 - pw
            } else {
                (toolbar.right() + 8.0).min(screen.right() - EDGE - pw)
            };
            let py = (swatch_cy - ph * 0.5)
                .clamp(screen.top() + EDGE, (screen.bottom() - EDGE - ph).max(screen.top() + EDGE));
            geo.palette = Some(Rect::from_min_size(Pos2::new(px, py), Vec2::new(pw, ph)));
        }
        geo
    }

    // -----------------------------------------------------------------------
    // Input
    // -----------------------------------------------------------------------

    fn handle_keys(&mut self, ctx: &Context, _geo: &Geo) {
        if self.save_rx.is_some() {
            return;
        }
        let Shortcuts { esc, ctrl_c, ctrl_s, ctrl_u, ctrl_z, ctrl_redo, enter } = Shortcuts::read(ctx);

        // Hotkey recorder: the next modifier+key combo becomes the capture hotkey.
        if self.recording_hotkey {
            if esc {
                self.recording_hotkey = false;
                self.hotkey_error = None;
                return;
            }
            let captured = ctx.input(|i| capture_hotkey_event(&i.events));
            if let Some(result) = captured {
                match result {
                    Ok(combo) => match combo.validate() {
                        Ok(()) => self.apply_custom_hotkey(combo.canonical()),
                        Err(msg) => self.hotkey_error = Some(msg),
                    },
                    Err(msg) => self.hotkey_error = Some(msg),
                }
            }
            return;
        }

        if esc {
            self.handle_escape(ctx);
            return;
        }

        if self.text.is_some() {
            // The inline editor owns the keyboard: typing must not trigger tool shortcuts.
            return;
        }
        if self.show_key_dialog || self.settings_open {
            return;
        }

        if ctrl_z {
            self.undo();
            return;
        }
        if ctrl_redo {
            self.redo();
            return;
        }
        let digit = ctx.input(|i| {
            [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5]
                .into_iter()
                .find(|k| i.key_pressed(*k))
                .and_then(Tool::from_digit)
        });
        if let Some(tool) = digit {
            if self.selection.is_some() {
                self.tool = Some(tool);
                self.palette_open = false;
            }
            return;
        }
        if ctrl_c || (enter && self.selection.is_some()) {
            self.copy_and_close(ctx);
        } else if ctrl_s {
            self.save_dialog(ctx);
        } else if ctrl_u {
            self.start_upload(ctx);
        }
    }

    /// Applies one Esc press according to the overlay state machine.
    fn handle_escape(&mut self, ctx: &Context) {
        if self.update_dialog {
            if !matches!(self.update, UpdateUi::Restarting) {
                if let Some(c) = self.update_cancel.take() {
                    c.store(true, Ordering::Relaxed);
                }
                self.update_dialog = false;
            }
            return;
        }
        match esc_outcome(self.text.is_some(), self.show_key_dialog, self.settings_open) {
            EscOutcome::CancelText => {
                self.text = None;
                self.text_rect = None;
            }
            EscOutcome::CloseKeyDialog => {
                self.show_key_dialog = false;
                self.key_error = None;
                self.key_input.clear();
            }
            EscOutcome::CloseSettings => {
                self.settings_open = false;
                self.recording_hotkey = false;
            }
            EscOutcome::CloseOverlay => self.close_overlay(ctx),
        }
    }

    /// Re-registers a custom hotkey; on failure the old binding stays active and
    /// an inline error explains what happened.
    fn apply_custom_hotkey(&mut self, spec: String) {
        let result = match &mut self.hooks {
            Some(hooks) => hooks.try_apply(&spec, true),
            None => Err("Global hotkeys are unavailable on this system".to_owned()),
        };
        match result {
            Ok(_) => {
                self.settings.hotkey = spec;
                let _ = settings::save(&self.settings);
                self.recording_hotkey = false;
                self.hotkey_error = None;
            }
            Err(msg) => {
                let current = self
                    .hooks
                    .as_ref()
                    .map(|h| h.hotkeys.join(" + "))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "the previous hotkey".to_owned());
                self.hotkey_error = Some(format!(
                    "Couldn't register {spec}: {msg}. Kept {current}."
                ));
                self.recording_hotkey = false;
            }
        }
    }

    fn refresh_startup_state(&mut self) {
        match startup::is_enabled() {
            Ok(on) => {
                self.startup_on = on;
                self.startup_error = None;
            }
            Err(e) => {
                self.startup_error = Some(format!("Couldn't read the Windows startup setting: {e}"));
            }
        }
    }

    fn handle_pointer(&mut self, ctx: &Context, geo: &Geo) {
        if self.dialog_open() {
            self.cursor = CursorIcon::Default;
            self.hot_handle = None;
            return;
        }
        let Some(cap) = &self.capture else { return };
        let scale = cap.scale;
        let bounds_phys = Rect::from_min_size(Pos2::ZERO, Vec2::new(cap.width() as f32, cap.height() as f32));

        let (pos, pressed, down, released) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
            )
        });

        if self.text.is_some() {
            if pressed {
                if let Some(p) = pos {
                    let inside = self.text_rect.map(|r| r.contains(p)).unwrap_or(false);
                    if !inside {
                        self.commit_text();
                    }
                }
            }
            return;
        }

        let Some(pos) = pos else {
            self.hot_handle = None;
            return;
        };
        let pos_phys = Pos2::new(pos.x * scale, pos.y * scale);
        let over_chrome = geo.pointer_over(pos);

        // Hover cursor & handle highlighting while idle.
        if matches!(self.drag, Drag::None) {
            if over_chrome {
                self.cursor = CursorIcon::Default;
                self.hot_handle = None;
            } else if let Some(sel) = self.selection {
                if let Some(h) = selection::handle_at(sel, pos_phys, HANDLE_HIT * scale) {
                    self.cursor = h.cursor();
                    self.hot_handle = Some(h);
                } else if sel.contains(pos_phys) {
                    self.cursor = match self.tool {
                        None => CursorIcon::Grab,
                        Some(Tool::Text) => CursorIcon::Text,
                        Some(_) => CursorIcon::Crosshair,
                    };
                    self.hot_handle = None;
                } else {
                    self.cursor = CursorIcon::Crosshair;
                    self.hot_handle = None;
                }
            } else {
                self.cursor = CursorIcon::Crosshair;
                self.hot_handle = None;
            }
        }

        if pressed && !over_chrome {
            grab_mouse_capture();
            if self.palette_open {
                self.palette_open = false;
                return;
            }
            if self.pending_close.is_some() {
                return;
            }
            let clamped = Pos2::new(pos_phys.x.clamp(0.0, bounds_phys.max.x), pos_phys.y.clamp(0.0, bounds_phys.max.y));
            match self.selection {
                None => {
                    self.selection = Some(SelRect { x0: clamped.x, y0: clamped.y, x1: clamped.x, y1: clamped.y });
                    self.drag = Drag::Creating { start: clamped };
                    self.cursor = CursorIcon::Crosshair;
                }
                Some(sel) => {
                    let handle = selection::handle_at(sel, pos_phys, HANDLE_HIT * scale);
                    if let Some(h) = handle {
                        self.drag = Drag::Resizing { handle: h, orig: sel };
                        self.cursor = h.cursor();
                    } else if sel.contains(pos_phys) {
                        match self.tool {
                            None => {
                                self.drag = Drag::Moving { start: clamped, orig: sel };
                                self.cursor = CursorIcon::Grabbing;
                            }
                            Some(tool) => self.begin_tool(tool, clamped),
                        }
                    } else {
                        // A new selection starts fresh: annotations, upload state and redo stack reset.
                        self.annotations.clear();
                        self.redo.clear();
                        self.draft = None;
                        self.cancel_upload_state();
                        self.selection = Some(SelRect { x0: clamped.x, y0: clamped.y, x1: clamped.x, y1: clamped.y });
                        self.drag = Drag::Creating { start: clamped };
                        self.cursor = CursorIcon::Crosshair;
                    }
                }
            }
        }

        if down {
            let clamped = Pos2::new(pos_phys.x.clamp(0.0, bounds_phys.max.x), pos_phys.y.clamp(0.0, bounds_phys.max.y));
            match self.drag {
                Drag::Creating { start } => {
                    self.selection = Some(SelRect::from_points(start, clamped));
                }
                Drag::Moving { start, orig } => {
                    self.cursor = CursorIcon::Grabbing;
                    let next = orig.translate(clamped - start, bounds_phys);
                    if let Some(old) = self.selection {
                        let d = Vec2::new(next.x0 - old.x0, next.y0 - old.y0);
                        if d != Vec2::ZERO {
                            for a in &mut self.annotations {
                                a.translate(d);
                            }
                            self.selection = Some(next);
                        }
                    }
                }
                Drag::Resizing { handle, orig } => {
                    self.selection = Some(selection::resize(orig, handle, clamped, bounds_phys));
                }
                Drag::Drawing { .. } => {
                    self.update_draft(clamped);
                }
                Drag::None => {}
            }
        }

        if released {
            release_mouse_capture();
            match self.drag {
                Drag::Creating { .. } => {
                    if let Some(sel) = self.selection {
                        if sel.width_px() < 3 || sel.height_px() < 3 {
                            self.selection = None;
                        }
                    }
                    self.drag = Drag::None;
                }
                Drag::Drawing { .. } => {
                    self.commit_draft();
                    self.drag = Drag::None;
                }
                Drag::Resizing { .. } | Drag::Moving { .. } => {
                    self.drag = Drag::None;
                }
                Drag::None => {}
            }
        }
    }

    fn begin_tool(&mut self, tool: Tool, pos: Pos2) {
        let scale = self.capture.as_ref().map(|c| c.scale).unwrap_or(1.0);
        let width = 3.5 * scale;
        match tool {
            Tool::Text => {
                self.text = Some(TextSession { pos, buffer: String::new(), size: 22.0 * scale, focus: true });
                self.text_rect = None;
                self.drag = Drag::None;
            }
            Tool::Pen => {
                self.drag = Drag::Drawing { start: pos };
                self.draft = Some(Annotation::Stroke { points: vec![pos], color: self.ink_rgba(), width });
            }
            Tool::Line => {
                self.drag = Drag::Drawing { start: pos };
                self.draft = Some(Annotation::Line { a: pos, b: pos, color: self.ink_rgba(), width });
            }
            Tool::Arrow => {
                self.drag = Drag::Drawing { start: pos };
                self.draft = Some(Annotation::Arrow { a: pos, b: pos, color: self.ink_rgba(), width });
            }
            Tool::Rect => {
                self.drag = Drag::Drawing { start: pos };
                self.draft = Some(Annotation::Rect {
                    rect: SelRect { x0: pos.x, y0: pos.y, x1: pos.x, y1: pos.y },
                    color: self.ink_rgba(),
                    width: 3.0 * scale,
                });
            }
        }
    }

    fn update_draft(&mut self, cur: Pos2) {
        let start = match self.drag {
            Drag::Drawing { start } => start,
            _ => return,
        };
        let Some(draft) = &mut self.draft else { return };
        match draft {
            Annotation::Stroke { points, .. } => {
                if let Some(last) = points.last() {
                    if last.distance(cur) >= 1.2 {
                        points.push(cur);
                    }
                }
            }
            Annotation::Line { b, .. } | Annotation::Arrow { b, .. } => *b = cur,
            Annotation::Rect { rect, .. } => *rect = SelRect::from_points(start, cur),
            Annotation::Text { .. } => {}
        }
    }

    fn commit_draft(&mut self) {
        let Some(draft) = self.draft.take() else { return };
        let keep = match &draft {
            Annotation::Stroke { points, .. } => {
                points.len() >= 2 && polyline_length(points) > 2.0
            }
            Annotation::Line { a, b, .. } | Annotation::Arrow { a, b, .. } => a.distance(*b) > 3.0,
            Annotation::Rect { rect, .. } => rect.width() > 3.0 && rect.height() > 3.0,
            Annotation::Text { .. } => false,
        };
        if keep {
            self.annotations.push(draft);
            self.redo.clear();
        }
    }

    fn commit_text(&mut self) {
        let Some(t) = self.text.take() else { return };
        self.text_rect = None;
        let trimmed = t.buffer.trim();
        if !trimmed.is_empty() {
            self.annotations.push(Annotation::Text {
                pos: t.pos,
                text: trimmed.to_owned(),
                size: t.size,
                color: self.ink_rgba(),
            });
            self.redo.clear();
        }
    }

    fn undo(&mut self) {
        if let Some(last) = self.annotations.pop() {
            self.redo.push(last);
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.annotations.push(next);
        }
    }

    fn cancel_upload_state(&mut self) {
        if let Some(c) = self.upload_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.upload_rx = None;
        if self.upload_busy() || matches!(self.upload, UploadUi::Failed(_)) {
            self.upload = UploadUi::Idle;
        }
    }

    // -----------------------------------------------------------------------
    // Export / clipboard / save / upload
    // -----------------------------------------------------------------------

    fn export_image(&self) -> Option<RgbaImage> {
        let cap = self.capture.as_ref()?;
        match self.selection {
            // No selection yet: copy/save/upload the whole screen instead of
            // silently doing nothing.
            None => Some(annotate::render_region(
                &cap.image,
                (0, 0, cap.width(), cap.height()),
                &self.annotations,
            )),
            Some(sel) => {
                if sel.width_px() < 2 || sel.height_px() < 2 {
                    return None;
                }
                let (x, y, w, h) = sel.pixel_bounds((cap.width(), cap.height()));
                Some(annotate::render_region(&cap.image, (x, y, w, h), &self.annotations))
            }
        }
    }

    fn flash_and_close(&mut self, ctx: &Context, text: &str, kind: ToastKind) {
        self.toast = Some(Toast { text: text.to_owned(), kind, until: Instant::now() + Duration::from_millis(900) });
        self.pending_close = Some(Instant::now() + Duration::from_millis(600));
        ctx.request_repaint_after(Duration::from_millis(600));
    }

    fn toast_error(&mut self, ctx: &Context, text: String) {
        self.toast = Some(Toast { text, kind: ToastKind::Error, until: Instant::now() + Duration::from_millis(3200) });
        ctx.request_repaint_after(Duration::from_millis(3200));
    }

    fn copy_and_close(&mut self, ctx: &Context) {
        let Some(img) = self.export_image() else { return };
        let (w, h) = img.dimensions();
        let result = arboard::Clipboard::new().and_then(|mut clipboard| {
            clipboard.set_image(arboard::ImageData {
                width: w as usize,
                height: h as usize,
                bytes: Cow::Owned(img.into_raw()),
            })
        });
        match result {
            Ok(()) => self.flash_and_close(ctx, "Copied to clipboard", ToastKind::Success),
            Err(e) => self.toast_error(ctx, format!("Clipboard failed: {e}")),
        }
    }

    /// Opens the native Save-as dialog on a worker thread. The overlay is hidden
    /// first: running the dialog synchronously froze the UI, and the fullscreen
    /// always-on-top overlay covered the File Explorer dialog so it never appeared.
    fn save_dialog(&mut self, ctx: &Context) {
        if self.save_rx.is_some() {
            return;
        }
        let Some(img) = self.export_image() else { return };
        let (human, _) = local_timestamps();
        let default_name = format!("Yoink_{human}.png");

        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_title("Save screenshot")
                .add_filter("PNG image", &["png"])
                .set_file_name(&default_name)
                .save_file();
            let result = match picked {
                None => SaveResult::Cancelled,
                Some(mut path) => {
                    if path.extension().is_none() {
                        path = path.with_extension("png");
                    }
                    match img.save(&path) {
                        Ok(()) => SaveResult::Saved,
                        Err(e) => SaveResult::Failed(format!("Could not save: {e}")),
                    }
                }
            };
            let _ = tx.send(result);
        });
        self.save_rx = Some(rx);
        ctx.request_repaint_after(Duration::from_millis(60));
    }

    /// Polls the Save-as worker; restores the overlay once the dialog closes.
    fn pump_save(&mut self, ctx: &Context) {
        let Some(rx) = &self.save_rx else { return };
        match rx.try_recv() {
            Ok(result) => {
                self.save_rx = None;
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                match result {
                    SaveResult::Saved => self.flash_and_close(ctx, "Saved", ToastKind::Success),
                    SaveResult::Cancelled => ctx.request_repaint(),
                    SaveResult::Failed(e) => self.toast_error(ctx, e),
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.save_rx = None;
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                self.toast_error(ctx, "Could not save: the save dialog closed unexpectedly.".to_owned());
            }
        }
    }

    // -----------------------------------------------------------------------
    // Version checker + seamless updater
    // -----------------------------------------------------------------------

    /// Schedules a quiet check ~3s after launch and every 6 hours after that.
    fn maybe_check_updates(&mut self, ctx: &Context) {
        if self.qa.is_some() {
            return;
        }
        if Instant::now() >= self.update_next_check {
            self.update_next_check = Instant::now() + Duration::from_secs(6 * 3600);
            self.start_update_check(ctx, false);
        }
    }

    fn start_update_check(&mut self, _ctx: &Context, manual: bool) {
        if self.update_check_rx.is_some() || self.update_install_rx.is_some() {
            return;
        }
        if manual || matches!(self.update, UpdateUi::Idle) {
            self.update = UpdateUi::Checking;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = update::check_latest();
            let _ = tx.send((manual, result));
        });
        self.update_check_rx = Some(rx);
    }

    fn start_update_install(&mut self, _ctx: &Context) {
        if self.update_install_rx.is_some() || self.update_check_rx.is_some() {
            return;
        }
        let Some(release) = self.update_release.clone() else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        self.update_cancel = Some(cancel.clone());
        self.update = UpdateUi::Downloading { fraction: 0.0, got: 0, total: release.size };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let current_exe = match std::env::current_exe() {
                Ok(p) => p,
                Err(e) => {
                    let _ = tx.send(InstallEvent::Failed(format!("Couldn't locate yoink.exe: {e}")));
                    return;
                }
            };
            let tx_progress = tx.clone();
            let mut on_progress = move |got: u64, total: Option<u64>| {
                let _ = tx_progress.send(InstallEvent::Progress { got, total });
            };
            match update::install(&release, &current_exe, &mut on_progress, Some(cancel)) {
                Ok(()) => {
                    let _ = tx.send(InstallEvent::Installed);
                }
                Err(e) => {
                    let _ = tx.send(InstallEvent::Failed(e));
                }
            }
        });
        self.update_install_rx = Some(rx);
    }

    fn update_back_to_available(&mut self) {
        self.update = match &self.update_release {
            Some(r) => UpdateUi::Available(r.clone()),
            None => UpdateUi::Idle,
        };
    }

    fn pump_update(&mut self, ctx: &Context) {
        if let Some(rx) = &self.update_check_rx {
            match rx.try_recv() {
                Ok((manual, result)) => {
                    self.update_check_rx = None;
                    match result {
                        Ok(release) => {
                            if update::is_newer(&release.version, update::CURRENT_VERSION) {
                                auto_log(&format!("found newer release v{}", release.version));
                                self.update_release = Some(release.clone());
                                if let Some(hooks) = &mut self.hooks {
                                    hooks.set_update_available(Some(&release.version));
                                }
                                self.update = UpdateUi::Available(release);
                                if self.auto_update && self.update_install_rx.is_none() {
                                    self.start_update_install(ctx);
                                }
                            } else {
                                auto_log(&format!("up to date (latest v{})", release.version));
                                self.update_release = None;
                                if let Some(hooks) = &mut self.hooks {
                                    hooks.set_update_available(None);
                                }
                                if manual {
                                    self.update = UpdateUi::UpToDate(release.version);
                                } else {
                                    self.update = UpdateUi::Idle;
                                }
                                if self.auto_update {
                                    self.finish_auto(update::CURRENT_VERSION);
                                }
                            }
                        }
                        Err(e) => {
                            auto_log(&format!("check failed: {e}"));
                            if manual {
                                self.update = UpdateUi::Error(e.clone());
                            } else {
                                self.update = UpdateUi::Idle;
                            }
                            if self.auto_update {
                                self.finish_auto(&format!("error: {e}"));
                            }
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.update_check_rx = None;
                    if self.update_dialog {
                        self.update = UpdateUi::Error("The update check stopped unexpectedly.".to_owned());
                    } else {
                        self.update = UpdateUi::Idle;
                    }
                }
            }
        }
        if let Some(rx) = &self.update_install_rx {
            loop {
                match rx.try_recv() {
                    Ok(InstallEvent::Progress { got, total }) => {
                        let fraction = total
                            .map(|t| (got as f32 / t.max(1) as f32).clamp(0.0, 1.0))
                            .unwrap_or(0.0);
                        self.update = UpdateUi::Downloading { fraction, got, total };
                        ctx.request_repaint_after(Duration::from_millis(80));
                    }
                    Ok(InstallEvent::Installed) => {
                        self.update_install_rx = None;
                        self.update_cancel = None;
                        self.update = UpdateUi::Restarting;
                        auto_log("installed; exiting so the new version can start");
                        self.update_exit_at = Some(Instant::now() + Duration::from_millis(900));
                        ctx.request_repaint_after(Duration::from_millis(900));
                        break;
                    }
                    Ok(InstallEvent::Failed(msg)) => {
                        self.update_install_rx = None;
                        self.update_cancel = None;
                        auto_log(&format!("install failed: {msg}"));
                        if msg.to_ascii_lowercase().contains("cancel") {
                            self.update_back_to_available();
                        } else {
                            self.update = UpdateUi::Error(msg.clone());
                        }
                        if self.auto_update {
                            self.finish_auto(&format!("error: {msg}"));
                        }
                        ctx.request_repaint();
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(Duration::from_millis(80));
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.update_install_rx = None;
                        self.update_cancel = None;
                        if matches!(self.update, UpdateUi::Downloading { .. } | UpdateUi::Restarting) {
                            self.update = UpdateUi::Error("The update stopped unexpectedly.".to_owned());
                        }
                        break;
                    }
                }
            }
        }
    }

    /// QA auto-update hook: record the outcome and exit cleanly.
    fn finish_auto(&mut self, marker: &str) {
        auto_log(&format!("marker: {marker}"));
        if let Ok(path) = std::env::var("YOINK_AUTO_MARKER") {
            let _ = std::fs::write(path, marker);
        }
        self.update_exit_at = Some(Instant::now() + Duration::from_millis(250));
    }

    fn open_key_dialog(&mut self) {
        self.show_key_dialog = true;
        self.key_input = String::new();
        self.key_error = None;
        self.key_show = false;
        self.key_focus = true;
        self.palette_open = false;
    }

    fn submit_key(&mut self, ctx: &Context) {
        match imgbb::validate_api_key(&self.key_input) {
            Err(msg) => {
                self.key_error = Some(msg);
                self.key_focus = true;
            }
            Ok(key) => match secrets::save(&key) {
                Ok(backend) => {
                    self.api_key = Some(key);
                    self.key_source = Some(backend.label().to_owned());
                    self.show_key_dialog = false;
                    self.key_input.clear();
                    self.key_error = None;
                    self.start_upload(ctx);
                    self.toast = Some(Toast {
                        text: format!("Key saved to {}", backend.label()),
                        kind: ToastKind::Success,
                        until: Instant::now() + Duration::from_millis(1400),
                    });
                    ctx.request_repaint_after(Duration::from_millis(1400));
                }
                Err(e) => {
                    self.key_error = Some(format!("Could not save the key: {e}"));
                }
            },
        }
    }

    fn start_upload(&mut self, ctx: &Context) {
        if self.upload_busy() || self.upload_rx.is_some() {
            return;
        }
        let Some(key) = self.api_key.clone() else {
            self.open_key_dialog();
            return;
        };
        let Some(image) = self.export_image() else { return };
        let (_, compact) = local_timestamps();
        let cancel = Arc::new(AtomicBool::new(false));
        let job = UploadJob {
            image,
            api_key: key,
            endpoint: imgbb::endpoint(),
            base_name: format!("yoink-{compact}"),
            cancel: cancel.clone(),
        };
        self.upload_cancel = Some(cancel);
        self.upload_rx = Some(imgbb::spawn_upload(job));
        self.upload = UploadUi::Optimizing;
        ctx.request_repaint();
    }

    fn pump_upload(&mut self, ctx: &Context) {
        let Some(rx) = &self.upload_rx else { return };
        let mut events = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            events.push(ev);
        }
        for ev in events {
            match ev {
                UploadEvent::Stage(Stage::Optimizing) => self.upload = UploadUi::Optimizing,
                UploadEvent::Stage(Stage::Uploading) => {
                    self.upload = UploadUi::Uploading { fraction: 0.0, sent: 0, total: 0 };
                }
                UploadEvent::Progress { fraction, sent, total } => {
                    if let UploadUi::Uploading { fraction: f, sent: s, total: t } = &mut self.upload {
                        *f = fraction;
                        *s = sent;
                        *t = total;
                    }
                }
                UploadEvent::Done(success) => {
                    self.upload_rx = None;
                    self.upload_cancel = None;
                    self.finish_successful_upload(ctx, &success.url, success.prepared.bytes);
                }
                UploadEvent::Failed(failure) => {
                    self.upload_rx = None;
                    if failure.cancelled {
                        self.upload = UploadUi::Idle;
                        continue;
                    }
                    if failure.invalid_key {
                        self.upload = UploadUi::Idle;
                        self.show_key_dialog = true;
                        self.key_input = self.api_key.clone().unwrap_or_default();
                        self.key_error = Some(failure.message);
                        self.key_focus = true;
                        self.key_show = false;
                    } else {
                        self.upload = UploadUi::Failed(failure);
                    }
                    ctx.request_repaint();
                }
            }
        }
        if self.upload_busy() {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
    }

    /// After imgbb accepts the image: copy the link, leave the snipping UI, and
    /// (if enabled) announce it with a native Windows toast. Never panics and
    /// never leaves the user without the link.
    fn finish_successful_upload(&mut self, ctx: &Context, url: &str, bytes: usize) {
        let copy_result = arboard::Clipboard::new().and_then(|mut c| c.set_text(url.to_owned()));
        let copied = copy_result.is_ok();
        if !copied {
            let reason = copy_result.err().map(|e| e.to_string()).unwrap_or_default();
            self.upload = UploadUi::Failed(UploadFailure {
                message: format!("Uploaded, but the link couldn't be copied ({reason}). Copy it manually: {url}"),
                invalid_key: false,
                status: None,
                cancelled: false,
            });
            return;
        }
        let notify_enabled = self.settings.notify_on_upload;
        let qa_mode = self.qa.is_some();
        let outcome = if qa_mode {
            // QA never pops real toasts on the user's desktop; record the decision instead.
            let o = if notify_enabled {
                NotifyOutcome::Shown
            } else {
                NotifyOutcome::SkippedBySetting
            };
            if notify_enabled {
                let (title, body) = notify::toast_text(copied, url);
                println!("YOINK_QA_NOTIFY {} title=\"{title}\" body={body}", o.label());
            } else {
                println!("YOINK_QA_NOTIFY {}", o.label());
            }
            o
        } else {
            let url_owned = url.to_owned();
            std::thread::spawn(move || {
                let outcome = notify::deliver(notify_enabled, copied, &url_owned, &notify::WindowsToast);
                if let NotifyOutcome::Failed(e) = &outcome {
                    eprintln!("yoink: toast notification failed: {e}");
                }
            });
            if notify_enabled {
                NotifyOutcome::Shown
            } else {
                NotifyOutcome::SkippedBySetting
            }
        };
        println!(
            "YOINK_QA_UPLOAD ok url={} bytes={} copied={} overlay_closed=true notify={}",
            url,
            bytes,
            copied,
            outcome.label()
        );
        if let Some(qa) = &mut self.qa {
            qa.finish_at = Some(Instant::now());
        }
        self.close_overlay(ctx);
    }

    // -----------------------------------------------------------------------
    // Canvas painting
    // -----------------------------------------------------------------------

    fn paint_canvas(&mut self, ctx: &Context, screen: Rect, geo: &Geo) {
        let (Some(cap), Some(tex)) = (&self.capture, &self.capture_tex) else { return };
        let scale = cap.scale;
        let painter = ctx.layer_painter(LayerId::new(Order::Background, Id::unique("yoink-canvas")));
        painter.rect_filled(screen, CornerRadius::ZERO, DARK.body);
        painter.image(tex.id(), screen, UV_FULL, Color32::WHITE);

        let dim = Color32::from_rgba_premultiplied(0, 0, 0, 100);
        if let Some(sel) = self.selection {
            let sel_l = self.to_logical_rect(sel.rect(), scale);
            // Dim everything outside the selection.
            painter.rect_filled(Rect::from_min_max(screen.min, Pos2::new(screen.max.x, sel_l.min.y)), CornerRadius::ZERO, dim);
            painter.rect_filled(Rect::from_min_max(Pos2::new(screen.min.x, sel_l.max.y), screen.max), CornerRadius::ZERO, dim);
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(screen.min.x, sel_l.min.y), Pos2::new(sel_l.min.x, sel_l.max.y)),
                CornerRadius::ZERO,
                dim,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(sel_l.max.x, sel_l.min.y), Pos2::new(screen.max.x, sel_l.max.y)),
                CornerRadius::ZERO,
                dim,
            );
            // Redraw the selected region at full brightness.
            let uv = Rect::from_min_max(
                Pos2::new(sel.x0 / cap.width() as f32, sel.y0 / cap.height() as f32),
                Pos2::new(sel.x1 / cap.width() as f32, sel.y1 / cap.height() as f32),
            );
            painter.image(tex.id(), sel_l, uv, Color32::WHITE);

            // Annotations (clipped to the selection, like the exported image).
            let clip = sel_l.intersect(screen);
            {
                let clipped = painter.with_clip_rect(clip);
                for a in &self.annotations {
                    paint_annotation(&clipped, a, scale);
                }
                if let Some(d) = &self.draft {
                    paint_annotation(&clipped, d, scale);
                }
            }

            // Selection border + handles.
            painter.rect_stroke(sel_l, CornerRadius::ZERO, Stroke::new(2.0, ACCENT_BORDER), StrokeKind::Middle);
            if self.handles_visible() {
                for h in Handle::ALL {
                    let c = to_logical(h.position(sel), scale);
                    let hot = self.hot_handle == Some(h);
                    let r = Rect::from_center_size(c, Vec2::splat(if hot { HANDLE_SIZE + 2.0 } else { HANDLE_SIZE }));
                    painter.rect_filled(r, CornerRadius::same(2), Color32::WHITE);
                    painter.rect_stroke(
                        r,
                        CornerRadius::same(2),
                        Stroke::new(1.5, if hot { DARK.accent } else { ACCENT_BORDER }),
                        StrokeKind::Middle,
                    );
                }
            }

            paint_size_badge(&painter, sel, sel_l, screen);

            let show_mag = self.settings.magnifier
                && self.text.is_none()
                && !self.palette_open
                && !self.dialog_open()
                && (self.qa_cursor.is_some()
                    || matches!(self.drag, Drag::Creating { .. } | Drag::Resizing { .. })
                    || self.selection.map(|s| s.width() < 3.0 || s.height() < 3.0).unwrap_or(false));
            if show_mag {
                if let Some(cursor_l) = self.cursor_logical(ctx, scale) {
                    if !geo.pointer_over(cursor_l) {
                        paint_magnifier(
                            ctx,
                            &painter,
                            cap,
                            cursor_l,
                            screen,
                            scale,
                            &self.mag_tex,
                            &self.mag_key,
                        );
                    }
                }
            }
        } else {
            painter.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_premultiplied(0, 0, 0, 72));
            let pointer_down = ctx.input(|i| i.pointer.any_down());
            if !self.dialog_open() && !pointer_down && matches!(self.drag, Drag::None) {
                paint_hint(&painter, screen, self.qa.as_ref().map(|q| q.scene.as_str()));
            }
        }

        if self.dialog_open() {
            painter.rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_premultiplied(0, 0, 0, 136));
        }
    }

    fn cursor_logical(&self, ctx: &Context, scale: f32) -> Option<Pos2> {
        if let Some(q) = self.qa_cursor {
            return Some(Pos2::new(q.x / scale, q.y / scale));
        }
        ctx.input(|i| i.pointer.latest_pos())
    }

    // -----------------------------------------------------------------------
    // Chrome painting (toolbar, action bar, palette, card, dialog, toast)
    // -----------------------------------------------------------------------

    fn paint_chrome(&mut self, ctx: &Context, geo: &Geo, _screen: Rect) {
        let mut actions: Vec<Action> = Vec::new();
        let elapsed = ctx.input(|i| i.time) as f32;

        if let Some(toolbar) = geo.toolbar {
            Area::new(Id::unique("yoink-toolbar"))
                .order(Order::Foreground)
                .fixed_pos(toolbar.min)
                .show(ctx, |ui| {
                    theme::popover_frame(PAD as i8).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(0.0, GAP);
                        ui.set_width(BTN);
                        ui.vertical(|ui| {
                            for tool in Tool::ALL {
                                let active = self.tool == Some(tool);
                                if icon_button(ui, tool.icon(), active, true, tool.tooltip()).clicked() {
                                    actions.push(Action::SetTool(if active { None } else { Some(tool) }));
                                }
                            }
                            // Current ink swatch.
                            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BTN), Sense::click());
                            if self.palette_open {
                                ui.painter().rect_filled(rect, CornerRadius::same(theme::radius::ELEMENT), DARK.accent_muted);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(rect, CornerRadius::same(theme::radius::ELEMENT), Color32::from_white_alpha(18));
                            }
                            icons::paint_swatch(ui.painter(), rect, self.ink);
                            let resp = if resp.hovered() { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
                            if resp.on_hover_text("Color").clicked() {
                                actions.push(Action::TogglePalette);
                            }
                            // Separator.
                            let (sep, _) = ui.allocate_exact_size(Vec2::new(BTN, 1.0), Sense::hover());
                            ui.painter().hline(sep.x_range(), sep.center().y, Stroke::new(1.0, DARK.border_emphasized));
                            // Undo / redo.
                            let can_undo = !self.annotations.is_empty();
                            if icon_button(ui, Icon::Undo, false, can_undo, "Undo  Ctrl+Z").clicked() {
                                actions.push(Action::Undo);
                            }
                            let can_redo = !self.redo.is_empty();
                            if icon_button(ui, Icon::Redo, false, can_redo, "Redo  Ctrl+Y").clicked() {
                                actions.push(Action::Redo);
                            }
                        });
                    });
                });
        }

        if let Some(actionbar) = geo.actionbar {
            let busy = self.upload_busy();
            Area::new(Id::unique("yoink-actionbar"))
                .order(Order::Foreground)
                .fixed_pos(actionbar.min)
                .show(ctx, |ui| {
                    theme::popover_frame(PAD as i8).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(GAP, 0.0);
                        ui.horizontal(|ui| {
                            if icon_button(ui, Icon::Copy, false, true, "Copy  Ctrl+C").clicked() {
                                actions.push(Action::Copy);
                            }
                            if upload_button(ui, busy, elapsed).clicked() && !busy {
                                actions.push(Action::Upload);
                            }
                            if icon_button(ui, Icon::Save, false, true, "Save as PNG  Ctrl+S").clicked() {
                                actions.push(Action::Save);
                            }
                            let (sep, _) = ui.allocate_exact_size(Vec2::new(1.0, BTN), Sense::hover());
                            ui.painter().vline(sep.center().x, sep.y_range(), Stroke::new(1.0, DARK.border_emphasized));
                            if icon_button(ui, Icon::Settings, false, true, "Settings").clicked() {
                                actions.push(Action::OpenSettings);
                            }
                            if icon_button(ui, Icon::Close, false, true, "Close  Esc").clicked() {
                                actions.push(Action::Close);
                            }
                        });
                    });
                });
        }

        if let Some(palette) = geo.palette {
            Area::new(Id::unique("yoink-palette"))
                .order(Order::Foreground)
                .fixed_pos(palette.min)
                .show(ctx, |ui| {
                    theme::popover_frame(PAD as i8).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
                        for row in 0..2 {
                            ui.horizontal(|ui| {
                                for col in 0..4 {
                                    let (name, color) = theme::INKS[row * 4 + col];
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                                    let c = rect.center();
                                    if resp.hovered() {
                                        ui.painter().circle_filled(c, 14.5, Color32::from_white_alpha(22));
                                    }
                                    ui.painter().circle_filled(c, 10.5, color);
                                    ui.painter().circle_stroke(c, 10.5, Stroke::new(1.0, Color32::from_black_alpha(48)));
                                    if self.ink == color {
                                        ui.painter().circle_stroke(c, 14.0, Stroke::new(2.0, DARK.text_accent));
                                    }
                                    let resp = if resp.hovered() { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
                                    if resp.on_hover_text(name).clicked() {
                                        actions.push(Action::SetInk(color));
                                    }
                                }
                            });
                        }
                    });
                });
        }

        if self.text.is_some() {
            let scale = self.capture.as_ref().map(|c| c.scale).unwrap_or(1.0);
            let ink = self.ink;
            if let Some(text) = &mut self.text {
                let pos = Pos2::new(text.pos.x / scale, text.pos.y / scale);
                let font = FontId::new((text.size / scale).max(8.0), theme::semibold());
                let field_w = (annotate::measure_text(&text.buffer, text.size).0 / scale).max(48.0) + 30.0;
                let mut edit_resp = None;
                Area::new(Id::unique("yoink-text-edit"))
                    .order(Order::Foreground)
                    .fixed_pos(pos)
                    .show(ctx, |ui| {
                        Frame::new()
                            .fill(Color32::from_black_alpha(84))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(4, 2))
                            .show(ui, |ui| {
                                let edit = TextEdit::singleline(&mut text.buffer)
                                    .font(font)
                                    .text_color(ink)
                                    .frame(Frame::NONE)
                                    .desired_width(field_w)
                                    .hint_text(RichText::new("Type…").color(Color32::from_white_alpha(150)));
                                edit_resp = Some(ui.add(edit));
                            });
                    });
                if let Some(resp) = edit_resp {
                    // The click that placed the box can make egui surrender focus
                    // again, so keep asking until the editor really owns the caret.
                    if text.focus && !ctx.input(|i| i.pointer.any_down()) {
                        if ctx.memory(|m| m.has_focus(resp.id)) {
                            text.focus = false;
                        } else {
                            focus_text_editor(ctx, resp.id, &text.buffer);
                        }
                    }
                    self.text_rect = Some(resp.rect);
                    if resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                        self.commit_text();
                    }
                }
            }
        }

        if let Some(card) = geo.card {
            self.paint_card(ctx, card, elapsed, &mut actions);
        }

        if self.settings_open {
            self.paint_settings_dialog(ctx, &mut actions);
        }

        if self.show_key_dialog {
            self.paint_key_dialog(ctx, &mut actions);
        }

        if self.update_dialog {
            self.paint_update_dialog(ctx, &mut actions);
        }

        // Toast chip (bottom center) for transient confirmations.
        if let Some(toast) = &self.toast {
            if Instant::now() < toast.until && self.pending_close.is_none() {
                let text = toast.text.clone();
                let kind = toast.kind;
                let (color, icon) = match kind {
                    ToastKind::Success => (DARK.success_text, Icon::Check),
                    ToastKind::Error => (DARK.error_text, Icon::Warn),
                };
                Area::new(Id::unique("yoink-toast"))
                    .order(Order::Foreground)
                    .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -28.0))
                    .show(ctx, |ui| {
                        theme::chip_frame(10, 8).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                icons::paint(ui.painter(), icon, r, color);
                                ui.label(RichText::new(&text).size(12.5).color(DARK.text_primary));
                            });
                        });
                    });
            }
        }

        // Close-confirmation chip while the overlay fades out after Copy / Save.
        if let Some(toast) = &self.toast {
            if self.pending_close.is_some() && Instant::now() < toast.until {
                let text = toast.text.clone();
                Area::new(Id::unique("yoink-toast-close"))
                    .order(Order::Foreground)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        theme::chip_frame(14, 10).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                                icons::paint(ui.painter(), Icon::Check, r, DARK.success_text);
                                ui.label(RichText::new(&text).size(14.0).color(DARK.text_primary));
                            });
                        });
                    });
            }
        }

        self.apply_actions(ctx, actions);
    }

    fn paint_card(&mut self, ctx: &Context, rect: Rect, elapsed: f32, actions: &mut Vec<Action>) {
        let state = self.upload.clone();
        Area::new(Id::unique("yoink-card"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                theme::popover_frame(12).show(ui, |ui| {
                    ui.set_width(rect.width() - 24.0);
                    ui.set_min_height(rect.height() - 24.0);
                    match state {
                        UploadUi::Optimizing => {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                                icons::paint_spinner_at(ui.painter(), r.center(), 8.0, 2.2, DARK.text_accent, elapsed);
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new("Optimizing image…")
                                        .font(FontId::new(14.0, theme::semibold()))
                                        .color(DARK.text_primary),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if link_button(ui, "Cancel").clicked() {
                                        actions.push(Action::CancelUpload);
                                    }
                                });
                            });
                            ui.label(
                                RichText::new("Compressing the screenshot for the web (2 MB target, 5 MB max)")
                                    .size(12.0)
                                    .color(DARK.text_secondary),
                            );
                        }
                        UploadUi::Uploading { fraction, sent, total } => {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                                icons::paint_spinner_at(ui.painter(), r.center(), 7.2, 2.2, DARK.text_accent, elapsed);
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new("Uploading to imgbb…")
                                        .font(FontId::new(14.0, theme::semibold()))
                                        .color(DARK.text_primary),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if link_button(ui, "Cancel").clicked() {
                                        actions.push(Action::CancelUpload);
                                    }
                                });
                            });
                            ui.add_space(8.0);
                            let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
                            ui.painter().rect_filled(bar, CornerRadius::same(3), Color32::from_white_alpha(26));
                            let w = (bar.width() * fraction.clamp(0.0, 1.0)).clamp(6.0, bar.width());
                            ui.painter().rect_filled(
                                Rect::from_min_size(bar.min, Vec2::new(w, bar.height())),
                                CornerRadius::same(3),
                                DARK.text_accent,
                            );
                            ui.add_space(6.0);
                            let detail = if total > 0 {
                                format!(
                                    "{}% · {} of {}",
                                    (fraction * 100.0).round() as u32,
                                    imgbb::format_bytes(sent),
                                    imgbb::format_bytes(total)
                                )
                            } else {
                                format!("{}%", (fraction * 100.0).round() as u32)
                            };
                            ui.label(RichText::new(detail).size(12.0).color(DARK.text_secondary));
                        }
                        UploadUi::Failed(failure) => {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                                ui.painter().circle_filled(r.center(), 11.0, Color32::from_rgb(0xE3, 0x19, 0x3B));
                                icons::paint(ui.painter(), Icon::Warn, r.shrink(5.0), Color32::WHITE);
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new("Upload failed")
                                        .font(FontId::new(14.0, theme::semibold()))
                                        .color(DARK.text_primary),
                                );
                            });
                            ui.add_space(2.0);
                            ui.add(Label::new(RichText::new(&failure.message).size(12.5).color(DARK.error_text)));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if pal_button(ui, DARK, "Try again", true, true).clicked() {
                                    actions.push(Action::RetryUpload);
                                }
                                if pal_button(ui, DARK, "Dismiss", false, true).clicked() {
                                    actions.push(Action::DismissError);
                                }
                            });
                        }
                        UploadUi::Idle => {}
                    }
                });
            });
    }

    fn paint_settings_dialog(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        let light = settings::resolve_theme(&self.settings.theme) == "light";
        let pal = if light { theme::LIGHT } else { theme::DARK };
        let hooks_err = self.hooks.as_ref().and_then(|h| h.last_error.clone());
        let registered = self.hooks.as_ref().map(|h| h.hotkeys.join(" + ")).unwrap_or_default();
        let has_key = self.api_key.is_some();
        let key_source = self.key_source.clone();
        // In its own window the dialog fills the window rather than floating in
        // a card, so there is no dead space around it.
        let in_window = self.capture.is_none();
        let inner_w: f32 = if in_window {
            560.0
        } else if self.settings_narrow {
            420.0
        } else {
            536.0
        };
        // The dialog never grows past the screen: the grouped body scrolls inside a max height.
        let screen_h = ctx.content_rect().height();
        // In its own window the body keeps a fixed, comfortable height so the
        // window does not shrink around the content.
        let max_body = if in_window { 560.0 } else { (screen_h - 210.0).max(200.0) };
        let content_w = inner_w - 12.0;
        let card_w = content_w;
        let card_inner = card_w - 32.0;
        let mut new_hotkey: Option<String> = None;
        let mut new_theme: Option<String> = None;
        let mut mag = self.settings.magnifier;
        let mut notify = self.settings.notify_on_upload;
        let mut cursor_on = self.settings.capture_cursor;
        let mut startup_on = self.startup_on;
        let startup_error = self.startup_error.clone();
        let recording = self.recording_hotkey;
        let hotkey_error = self.hotkey_error.clone();
        let current_hotkey = self.settings.hotkey.clone();
        let current_theme = self.settings.theme.clone();
        let upd = self.update.clone();

        let area = Area::new(Id::unique("yoink-settings-dialog"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.surface)
                    .stroke(if in_window { Stroke::NONE } else { Stroke::new(1.0, pal.border_emphasized) })
                    .corner_radius(CornerRadius::same(if in_window { 0 } else { theme::radius::CONTAINER }))
                    .shadow(if in_window {
                        egui::Shadow::NONE
                    } else if light {
                        theme::elevation::high_light()
                    } else {
                        theme::elevation::high_dark()
                    })
                    .inner_margin(Margin::same(20))
                    .show(ui, |ui| {
                        ui.set_width(inner_w);

                        // ---- Header -------------------------------------------------
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(
                                    RichText::new("Settings")
                                        .font(FontId::new(theme::FS_H2, theme::semibold()))
                                        .color(pal.text_primary),
                                );
                                ui.label(
                                    RichText::new("How Yoink captures, uploads and looks.")
                                        .size(13.0)
                                        .color(pal.text_secondary),
                                );
                            });
                            // Only inside the capture overlay, where there is no
                            // title bar: a dialog window already has its own close.
                            if !in_window {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                    if pal_icon_button(ui, pal, Icon::Close, "Close  Esc").clicked() {
                                        actions.push(Action::CloseSettings);
                                    }
                                });
                            }
                        });
                        ui.add_space(8.0);

                        ScrollArea::vertical()
                            .id_salt("yoink-settings-scroll")
                            .max_height(max_body)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.set_width(content_w);
                                ui.spacing_mut().item_spacing.y = 6.0;

                                // ---- CAPTURE ------------------------------------------------
                                section_label(ui, pal, "CAPTURE");
                                settings_card(ui, pal, card_w, |ui| {
                                    ui.label(
                                        RichText::new("Capture hotkey")
                                            .font(FontId::new(14.0, theme::semibold()))
                                            .color(pal.text_primary),
                                    );
                                    ui.add(
                                        Label::new(
                                            RichText::new("Global shortcut that opens the capture overlay from anywhere.")
                                                .size(12.0)
                                                .color(pal.text_secondary),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(4.0);
                                    let hotkey_opts: Vec<(String, &str)> = settings::HOTKEY_PRESETS
                                        .iter()
                                        .map(|(id, label)| ((*id).to_owned(), *label))
                                        .collect();
                                    let segment_current = if keycombo::preset_combos(&current_hotkey).is_some() {
                                        current_hotkey.clone()
                                    } else {
                                        String::from("__custom__")
                                    };
                                    if let Some(picked) = segmented(ui, pal, &hotkey_opts, &segment_current) {
                                        new_hotkey = Some(picked);
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        let label = if recording { "Recording…" } else { "Change hotkey…" };
                                        if pal_button(ui, pal, label, false, !recording).clicked() {
                                            actions.push(Action::BeginHotkeyRecord);
                                        }
                                        if recording && pal_button(ui, pal, "Cancel", false, true).clicked() {
                                            actions.push(Action::CancelHotkeyRecord);
                                        }
                                    });
                                    if recording {
                                        ui.add_space(6.0);
                                        Frame::new()
                                            .fill(pal.accent_muted)
                                            .stroke(Stroke::new(1.0, pal.accent))
                                            .corner_radius(CornerRadius::same(theme::radius::ELEMENT))
                                            .inner_margin(Margin::symmetric(12, 10))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(
                                                    RichText::new("Press the new hotkey combo now")
                                                        .font(FontId::new(13.0, theme::semibold()))
                                                        .color(pal.text_primary),
                                                );
                                                ui.add_space(2.0);
                                                ui.add(
                                                    Label::new(
                                                        RichText::new(
                                                            "Hold Ctrl, Alt, Shift or Win with a key — or press a function key such as F9. Esc cancels.",
                                                        )
                                                        .size(12.0)
                                                        .color(pal.text_secondary),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                    }
                                    if !registered.is_empty() {
                                        ui.add_space(2.0);
                                        ui.label(
                                            RichText::new(format!("Active now: {registered}"))
                                                .size(12.0)
                                                .color(pal.text_secondary),
                                        );
                                    }
                                    if let Some(err) = hotkey_error {
                                        ui.add_space(2.0);
                                        ui.add(Label::new(RichText::new(err).size(12.0).color(pal.error_text)).wrap());
                                    } else if let Some(err) = hooks_err {
                                        ui.add_space(2.0);
                                        ui.add(
                                            Label::new(
                                                RichText::new(format!("{err}. Pick a different hotkey."))
                                                    .size(12.0)
                                                    .color(pal.error_text),
                                            )
                                            .wrap(),
                                        );
                                    } else if registered.is_empty() && !recording {
                                        ui.add_space(2.0);
                                        ui.add(
                                            Label::new(
                                                RichText::new("No capture hotkey is active — use the tray icon, or pick another hotkey.")
                                                    .size(12.0)
                                                    .color(pal.error_text),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    card_divider(ui, pal);

                                    toggle_setting_row(
                                        ui,
                                        pal,
                                        card_inner,
                                        "Pixel magnifier",
                                        "Show a zoomed pixel lens with a crosshair while selecting and resizing.",
                                        &mut mag,
                                    );
                                    card_divider(ui, pal);

                                    toggle_setting_row(
                                        ui,
                                        pal,
                                        card_inner,
                                        "Include mouse cursor in screenshots",
                                        "Draw the pointer into the frozen screenshot so it's in the copied, saved and uploaded image.",
                                        &mut cursor_on,
                                    );
                                    card_divider(ui, pal);

                                    toggle_setting_row(
                                        ui,
                                        pal,
                                        card_inner,
                                        "Launch Yoink when Windows starts",
                                        "Starts quietly in the system tray when you sign in. Saved in your user registry — no admin needed.",
                                        &mut startup_on,
                                    );
                                    if let Some(err) = startup_error {
                                        ui.add_space(2.0);
                                        ui.add(Label::new(RichText::new(err).size(12.0).color(pal.error_text)).wrap());
                                    }
                                });

                                ui.add_space(2.0);

                                // ---- UPLOAD -------------------------------------------------
                                section_label(ui, pal, "UPLOAD");
                                settings_card(ui, pal, card_w, |ui| {
                                    toggle_setting_row(
                                        ui,
                                        pal,
                                        card_inner,
                                        "Show Windows notification after upload",
                                        "After a successful upload Yoink copies the link, closes the overlay and notifies you.",
                                        &mut notify,
                                    );
                                    card_divider(ui, pal);
                                    ui.label(
                                        RichText::new("imgbb API key")
                                            .font(FontId::new(14.0, theme::semibold()))
                                            .color(pal.text_primary),
                                    );
                                    ui.add_space(2.0);
                                    paint_key_card(ui, pal, has_key, key_source.as_deref(), actions);
                                });

                                ui.add_space(2.0);

                                // ---- APPEARANCE ---------------------------------------------
                                section_label(ui, pal, "APPEARANCE");
                                settings_card(ui, pal, card_w, |ui| {
                                    let theme_opts: Vec<(String, &str)> = settings::THEME_PRESETS
                                        .iter()
                                        .map(|(id, label)| ((*id).to_owned(), *label))
                                        .collect();
                                    let theme_right_w = 190.0_f32.min(card_inner * 0.5);
                                    setting_row(
                                        ui,
                                        (card_inner - theme_right_w - 8.0).max(120.0),
                                        theme_right_w,
                                        |ui| {
                                            ui.label(
                                                RichText::new("Theme")
                                                    .font(FontId::new(14.0, theme::semibold()))
                                                    .color(pal.text_primary),
                                            );
                                            ui.add(
                                                Label::new(
                                                    RichText::new(
                                                        "Dialogs follow this setting. The capture overlay stays dark for legibility.",
                                                    )
                                                    .size(12.0)
                                                    .color(pal.text_secondary),
                                                )
                                                .wrap(),
                                            );
                                        },
                                        |ui| {
                                            if let Some(picked) = segmented(ui, pal, &theme_opts, &current_theme) {
                                                new_theme = Some(picked);
                                            }
                                        },
                                    );
                                });

                                ui.add_space(2.0);

                                // ---- UPDATES ------------------------------------------------
                                section_label(ui, pal, "UPDATES");
                                settings_card(ui, pal, card_w, |ui| {
                                    ui.label(
                                        RichText::new(format!("Yoink v{}", update::CURRENT_VERSION))
                                            .font(FontId::new(14.0, theme::semibold()))
                                            .color(pal.text_primary),
                                    );
                                    ui.add(
                                        Label::new(
                                            RichText::new("Yoink checks GitHub for newer releases in the background.")
                                                .size(12.0)
                                                .color(pal.text_secondary),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(2.0);
                                    let (status, tone) = match &upd {
                                        UpdateUi::Idle => ("Not checked yet.".to_owned(), pal.text_secondary),
                                        UpdateUi::Checking => ("Checking GitHub for updates…".to_owned(), pal.text_secondary),
                                        UpdateUi::UpToDate(v) => {
                                            (format!("You're on the latest version (v{v})."), pal.text_secondary)
                                        }
                                        UpdateUi::Available(r) => {
                                            (format!("Update available — v{}", r.version), pal.text_accent)
                                        }
                                        UpdateUi::Downloading { fraction, .. } => (
                                            format!("Downloading update… {:.0}%", fraction * 100.0),
                                            pal.text_accent,
                                        ),
                                        UpdateUi::Restarting => {
                                            ("Restarting into the new version…".to_owned(), pal.text_accent)
                                        }
                                        UpdateUi::Error(e) => {
                                            (format!("Couldn't check for updates: {e}"), pal.error_text)
                                        }
                                    };
                                    ui.add(Label::new(RichText::new(status).size(12.0).color(tone)).wrap());
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        let busy = matches!(
                                            upd,
                                            UpdateUi::Checking | UpdateUi::Downloading { .. } | UpdateUi::Restarting
                                        );
                                        if let UpdateUi::Available(r) = &upd {
                                            if pal_button(ui, pal, &format!("Install v{}", r.version), true, true).clicked() {
                                                actions.push(Action::InstallUpdate);
                                            }
                                            if pal_button(ui, pal, "Release notes", false, true).clicked() {
                                                actions.push(Action::OpenUpdateDialog);
                                            }
                                        }
                                        if pal_button(ui, pal, "Check for updates", false, !busy).clicked() {
                                            actions.push(Action::CheckUpdates);
                                        }
                                    });
                                });
                            });

                        ui.add_space(8.0);
                        divider(ui, pal);
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Changes apply immediately.")
                                    .size(12.0)
                                    .color(pal.text_secondary),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if pal_button(ui, pal, "Done", true, true).clicked() {
                                    actions.push(Action::CloseSettings);
                                }
                            });
                        });
                    });
            });
        if in_window {
            fit_dialog_window(ctx, area.response.rect.size());
        }

        if let Some(id) = new_hotkey {
            actions.push(Action::SetHotkey(id));
        }
        if let Some(id) = new_theme {
            actions.push(Action::SetTheme(id));
        }
        if mag != self.settings.magnifier {
            actions.push(Action::SetMagnifier(mag));
        }
        if notify != self.settings.notify_on_upload {
            actions.push(Action::SetNotify(notify));
        }
        if cursor_on != self.settings.capture_cursor {
            actions.push(Action::SetCursorCapture(cursor_on));
        }
        if startup_on != self.startup_on {
            actions.push(Action::SetStartup(startup_on));
        }
    }

    fn paint_update_dialog(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        let light = settings::resolve_theme(&self.settings.theme) == "light";
        let pal = if light { theme::LIGHT } else { theme::DARK };
        let upd = self.update.clone();
        let current = update::CURRENT_VERSION;
        let in_window = self.capture.is_none();
        let area = Area::new(Id::unique("yoink-update-dialog"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.surface)
                    .stroke(if in_window { Stroke::NONE } else { Stroke::new(1.0, pal.border_emphasized) })
                    .corner_radius(CornerRadius::same(if in_window { 0 } else { theme::radius::CONTAINER }))
                    .shadow(if in_window {
                        egui::Shadow::NONE
                    } else if light {
                        theme::elevation::high_light()
                    } else {
                        theme::elevation::high_dark()
                    })
                    .inner_margin(Margin::same(20))
                    .show(ui, |ui| {
                        ui.set_width(460.0);

                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let title = match &upd {
                                    UpdateUi::UpToDate(_) => "You're up to date",
                                    UpdateUi::Error(_) => "Update check failed",
                                    UpdateUi::Restarting => "Restarting…",
                                    UpdateUi::Checking => "Checking for updates…",
                                    _ => "Update available",
                                };
                                ui.label(
                                    RichText::new(title)
                                        .font(FontId::new(theme::FS_H2, theme::semibold()))
                                        .color(pal.text_primary),
                                );
                                let sub = match &upd {
                                    UpdateUi::Available(r) => format!("Yoink v{current} → v{}", r.version),
                                    UpdateUi::UpToDate(v) => format!("Yoink v{current} is the latest release ({v})."),
                                    UpdateUi::Checking => "Checking GitHub for the latest release…".to_owned(),
                                    UpdateUi::Downloading { .. } => "Downloading the new version — hang tight.".to_owned(),
                                    UpdateUi::Restarting => "Yoink will reopen in the new version in a moment.".to_owned(),
                                    UpdateUi::Error(_) => "GitHub couldn't be reached.".to_owned(),
                                    UpdateUi::Idle => format!("Yoink v{current}"),
                                };
                                ui.label(RichText::new(sub).size(13.0).color(pal.text_secondary));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                if !in_window
                                    && !matches!(upd, UpdateUi::Restarting | UpdateUi::Downloading { .. })
                                    && pal_icon_button(ui, pal, Icon::Close, "Close  Esc").clicked()
                                {
                                    actions.push(Action::CloseUpdateDialog);
                                }
                            });
                        });
                        ui.add_space(10.0);

                        match &upd {
                            UpdateUi::Available(r) => {
                                Frame::new()
                                    .fill(pal.body)
                                    .stroke(Stroke::new(1.0, pal.border_emphasized))
                                    .corner_radius(CornerRadius::same(theme::radius::ELEMENT))
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.set_width(432.0);
                                        ScrollArea::vertical()
                                            .id_salt("yoink-update-notes")
                                            .max_height(180.0)
                                            .auto_shrink([false, true])
                                            .show(ui, |ui| {
                                                let notes = if r.notes.trim().is_empty() {
                                                    "No release notes were provided."
                                                } else {
                                                    r.notes.trim()
                                                };
                                                ui.add(
                                                    Label::new(
                                                        RichText::new(notes).size(12.0).color(pal.text_secondary),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                    });
                                ui.add_space(10.0);
                                if let Some(size) = r.size {
                                    ui.label(
                                        RichText::new(format!(
                                            "Download: {:.1} MB · Windows x64 · replaces this copy in place",
                                            size as f64 / 1_048_576.0
                                        ))
                                        .size(12.0)
                                        .color(pal.text_secondary),
                                    );
                                }
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if pal_button(ui, pal, &format!("Install v{}", r.version), true, true).clicked() {
                                        actions.push(Action::InstallUpdate);
                                    }
                                    if pal_button(ui, pal, "Later", false, true).clicked() {
                                        actions.push(Action::CloseUpdateDialog);
                                    }
                                });
                            }
                            UpdateUi::Downloading { fraction, got, total } => {
                                let (bar, _) = ui.allocate_exact_size(Vec2::new(432.0, 8.0), Sense::hover());
                                ui.painter().rect_filled(
                                    bar,
                                    CornerRadius::same(theme::radius::FULL),
                                    pal.border_emphasized.gamma_multiply(0.45),
                                );
                                let frac = fraction.clamp(0.0, 1.0);
                                if frac > 0.0 {
                                    let mut fill = bar;
                                    fill.set_width((bar.width() * frac).max(8.0));
                                    ui.painter().rect_filled(fill, CornerRadius::same(theme::radius::FULL), pal.accent);
                                }
                                ui.add_space(8.0);
                                let bytes = match total {
                                    Some(t) => format!(
                                        "{:.0}% · {:.1} MB of {:.1} MB",
                                        frac * 100.0,
                                        *got as f64 / 1_048_576.0,
                                        *t as f64 / 1_048_576.0
                                    ),
                                    None => format!("{:.1} MB downloaded", *got as f64 / 1_048_576.0),
                                };
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(bytes).size(12.0).color(pal.text_secondary));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if pal_button(ui, pal, "Cancel", false, true).clicked() {
                                            actions.push(Action::CancelUpdate);
                                        }
                                    });
                                });
                            }
                            UpdateUi::Restarting => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Installing the update and reopening Yoink…")
                                            .size(13.0)
                                            .color(pal.text_secondary),
                                    );
                                });
                            }
                            UpdateUi::Error(e) => {
                                ui.add(Label::new(RichText::new(e).size(13.0).color(pal.error_text)).wrap());
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if pal_button(ui, pal, "Check again", true, true).clicked() {
                                        actions.push(Action::CheckUpdates);
                                    }
                                    if pal_button(ui, pal, "Close", false, true).clicked() {
                                        actions.push(Action::CloseUpdateDialog);
                                    }
                                });
                            }
                            UpdateUi::Checking => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(RichText::new("Checking GitHub…").size(13.0).color(pal.text_secondary));
                                });
                            }
                            UpdateUi::UpToDate(v) => {
                                ui.label(
                                    RichText::new(format!("You're running the latest release (v{v})."))
                                        .size(13.0)
                                        .color(pal.text_secondary),
                                );
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if pal_button(ui, pal, "Check again", false, true).clicked() {
                                        actions.push(Action::CheckUpdates);
                                    }
                                    if pal_button(ui, pal, "Close", true, true).clicked() {
                                        actions.push(Action::CloseUpdateDialog);
                                    }
                                });
                            }
                            UpdateUi::Idle => {
                                ui.horizontal(|ui| {
                                    if pal_button(ui, pal, "Check for updates", true, true).clicked() {
                                        actions.push(Action::CheckUpdates);
                                    }
                                });
                            }
                        }
                    });
            });
        if in_window {
            fit_dialog_window(ctx, area.response.rect.size());
        }
    }

    fn paint_key_dialog(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        let mut submit = false;
        Area::new(Id::unique("yoink-key-dialog"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(DARK.popover)
                    .stroke(Stroke::new(1.0, DARK.border_emphasized))
                    .corner_radius(CornerRadius::same(theme::radius::CONTAINER))
                    .shadow(theme::elevation::high_dark())
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_width(408.0);
                        ui.label(
                            RichText::new("Connect imgbb")
                                .font(FontId::new(theme::FS_H2, theme::semibold()))
                                .color(DARK.text_primary),
                        );
                        ui.add_space(6.0);
                        ui.add(
                            Label::new(
                                RichText::new(
                                    "Yoink uploads screenshots to imgbb and puts the link on your clipboard. Paste your free API key below — it's stored in Windows Credential Manager and never leaves this PC.",
                                )
                                .size(13.0)
                                .color(DARK.text_secondary),
                            )
                            .wrap(),
                        );
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new("imgbb API key")
                                .font(FontId::new(12.0, theme::semibold()))
                                .color(DARK.text_secondary),
                        );
                        ui.add_space(4.0);
                        let mut enter_pressed = false;
                        Frame::new()
                            .fill(Color32::from_rgb(0x17, 0x17, 0x1A))
                            .stroke(Stroke::new(
                                1.0,
                                if self.key_error.is_some() { DARK.error_border } else { DARK.border_control },
                            ))
                            .corner_radius(CornerRadius::same(theme::radius::ELEMENT))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let edit = TextEdit::singleline(&mut self.key_input)
                                        .password(!self.key_show)
                                        .hint_text(RichText::new("Paste your API key").color(DARK.text_disabled))
                                        .font(FontId::new(14.0, egui::FontFamily::Proportional))
                                        .text_color(DARK.text_primary)
                                        .frame(Frame::NONE)
                                        .desired_width(ui.available_width() - 58.0);
                                    let resp = ui.add(edit);
                                    if self.key_focus {
                                        resp.request_focus();
                                        self.key_focus = false;
                                    }
                                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                        enter_pressed = true;
                                    }
                                    let toggle = ui.add(
                                        Button::new(
                                            RichText::new(if self.key_show { "Hide" } else { "Show" })
                                                .size(12.0)
                                                .color(DARK.text_accent),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(theme::radius::INNER)),
                                    );
                                    if toggle.clicked() {
                                        actions.push(Action::DialogToggleShow);
                                        self.key_focus = true;
                                    }
                                });
                            });
                        if let Some(err) = &self.key_error {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                icons::paint(ui.painter(), Icon::Warn, r, DARK.error_text);
                                ui.add(Label::new(RichText::new(err).size(12.0).color(DARK.error_text)).wrap());
                            });
                        }
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            let link = ui.add(
                                Label::new(
                                    RichText::new("Get a free API key")
                                        .size(12.5)
                                        .color(DARK.text_accent),
                                )
                                .sense(Sense::click()),
                            );
                            if link.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                actions.push(Action::OpenUrl("https://api.imgbb.com/".to_owned()));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let save = ui.add(
                                    Button::new(RichText::new("Save & upload").size(13.0).color(Color32::WHITE))
                                        .fill(DARK.accent)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(theme::radius::ELEMENT))
                                        .min_size(Vec2::new(124.0, 36.0)),
                                );
                                if save.clicked() {
                                    submit = true;
                                }
                                let cancel = ui.add(
                                    Button::new(RichText::new("Cancel").size(13.0).color(DARK.text_primary))
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::new(1.0, DARK.border_control))
                                        .corner_radius(CornerRadius::same(theme::radius::ELEMENT))
                                        .min_size(Vec2::new(88.0, 36.0)),
                                );
                                if cancel.clicked() {
                                    actions.push(Action::DialogCancel);
                                }
                            });
                        });
                        if enter_pressed {
                            submit = true;
                        }
                    });
            });
        if submit {
            actions.push(Action::DialogSubmit);
        }
    }

    fn apply_actions(&mut self, ctx: &Context, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::SetTool(tool) => {
                    self.tool = tool;
                    self.palette_open = false;
                }
                Action::TogglePalette => self.palette_open = !self.palette_open,
                Action::SetInk(color) => {
                    self.ink = color;
                    self.palette_open = false;
                }
                Action::Undo => self.undo(),
                Action::Redo => self.redo(),
                Action::Copy => self.copy_and_close(ctx),
                Action::Upload => self.start_upload(ctx),
                Action::Save => self.save_dialog(ctx),
                Action::Close => self.close_overlay(ctx),
                Action::CheckUpdates => {
                    self.update_dialog = true;
                    self.start_update_check(ctx, true);
                }
                Action::InstallUpdate => {
                    self.update_dialog = true;
                    self.start_update_install(ctx);
                }
                Action::OpenUpdateDialog => self.update_dialog = true,
                Action::CloseUpdateDialog => {
                    if let Some(c) = self.update_cancel.take() {
                        c.store(true, Ordering::Relaxed);
                    }
                    if !matches!(self.update, UpdateUi::Restarting) {
                        self.update_dialog = false;
                        self.hide_dialog_window(ctx);
                    }
                }
                Action::CancelUpdate => {
                    if let Some(c) = &self.update_cancel {
                        c.store(true, Ordering::Relaxed);
                    }
                }
                Action::RetryUpload => self.start_upload(ctx),
                Action::DismissError => self.upload = UploadUi::Idle,
                Action::CancelUpload => self.cancel_upload_state(),
                Action::OpenUrl(url) => {
                    let _ = open::that_detached(url);
                }
                Action::DialogCancel => {
                    self.show_key_dialog = false;
                    self.key_error = None;
                    self.key_input.clear();
                }
                Action::DialogSubmit => self.submit_key(ctx),
                Action::DialogToggleShow => self.key_show = !self.key_show,
                Action::OpenSettings => {
                    self.refresh_startup_state();
                    self.settings_open = true;
                    self.palette_open = false;
                    self.hotkey_error = None;
                    self.recording_hotkey = false;
                }
                Action::CloseSettings => {
                    self.settings_open = false;
                    if self.selection.is_none() {
                        self.close_overlay(ctx);
                    }
                }
                Action::ReplaceKey => {
                    self.show_key_dialog = true;
                    self.key_input = String::new();
                    self.key_error = None;
                    self.key_show = false;
                    self.key_focus = true;
                }
                Action::RemoveKey => {
                    self.api_key = None;
                    self.key_source = None;
                    let _ = secrets::delete();
                    self.toast = Some(Toast {
                        text: "Saved imgbb key removed".to_owned(),
                        kind: ToastKind::Success,
                        until: Instant::now() + Duration::from_millis(1500),
                    });
                    ctx.request_repaint_after(Duration::from_millis(1500));
                }
                Action::SetHotkey(id) => {
                    self.settings.hotkey = id.clone();
                    let _ = settings::save(&self.settings);
                    if let Some(hooks) = &mut self.hooks {
                        hooks.apply_hotkey(&id);
                    }
                    self.hotkey_error = None;
                    self.recording_hotkey = false;
                }
                Action::SetCursorCapture(on) => {
                    self.settings.capture_cursor = on;
                    let _ = settings::save(&self.settings);
                }
                Action::SetStartup(on) => match startup::set_enabled(on) {
                    Ok(()) => {
                        self.startup_error = None;
                        self.refresh_startup_state();
                    }
                    Err(e) => {
                        self.startup_error = Some(format!(
                            "Couldn't update Windows startup: {e}. No registry change was made."
                        ));
                        self.refresh_startup_state();
                    }
                },
                Action::BeginHotkeyRecord => {
                    self.recording_hotkey = true;
                    self.hotkey_error = None;
                }
                Action::CancelHotkeyRecord => {
                    self.recording_hotkey = false;
                    self.hotkey_error = None;
                }
                Action::SetTheme(id) => {
                    self.settings.theme = id.clone();
                    let _ = settings::save(&self.settings);
                }
                Action::SetMagnifier(on) => {
                    self.settings.magnifier = on;
                    let _ = settings::save(&self.settings);
                }
                Action::SetNotify(on) => {
                    self.settings.notify_on_upload = on;
                    let _ = settings::save(&self.settings);
                }
            }
        }
    }

    fn poll_hooks(&mut self, ctx: &Context) {
        let Some(hooks) = &self.hooks else { return };
        let actions = hooks.poll();
        let requested = hooks.capture_flag.swap(false, Ordering::SeqCst);
        let mut capture = requested && self.capture.is_none();
        for action in actions {
            match action.as_str() {
                MENU_CAPTURE => capture = true,
                MENU_SETTINGS => {
                    self.refresh_startup_state();
                    self.settings_open = true;
                    self.palette_open = false;
                    self.hotkey_error = None;
                    self.recording_hotkey = false;
                    self.open_dialog_window(ctx, Vec2::new(600.0, 640.0), "Settings");
                }
                MENU_FORGET_KEY => {
                    self.api_key = None;
                    self.key_source = None;
                    let _ = secrets::delete();
                }
                MENU_UPDATE => {
                    self.refresh_startup_state();
                    self.settings_open = false;
                    self.palette_open = false;
                    self.update_dialog = true;
                    self.open_dialog_window(ctx, Vec2::new(520.0, 340.0), "Software update");
                    if matches!(self.update, UpdateUi::Idle | UpdateUi::Error(_)) {
                        self.start_update_check(ctx, true);
                    }
                }
                MENU_QUIT => {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
        }
        if capture && self.capture.is_none() {
            self.start_capture(ctx);
        }
    }

    // -----------------------------------------------------------------------
    // QA scenes
    // -----------------------------------------------------------------------

    /// Settings that must be in place before the QA fixture capture is created.
    fn qa_pre_settings(&mut self, scene: &str) {
        match scene {
            "cursor-on" | "settings-startup" => self.settings.capture_cursor = true,
            _ => {}
        }
    }

    fn apply_qa_scene(&mut self, _ctx: &Context, scene: &str) {
        let Some(cap) = &self.capture else { return };
        let scale = cap.scale;
        let (w, h) = (cap.width() as f32, cap.height() as f32);
        let sel = SelRect::from_xywh(
            (w * 0.27).round(),
            (h * 0.29).round(),
            612.0_f32.min(w * 0.58),
            271.0_f32.min(h * 0.44),
        );
        let base = || -> Vec<Annotation> { qa_annotations(sel, scale) };
        let paint_scene = |app: &mut YoinkApp| {
            app.selection = Some(sel);
            app.annotations = base();
            app.tool = Some(Tool::Pen);
        };
        match scene {
            "hint" => {
                self.selection = None;
            }
            "select" => {
                // Default UX: crosshair + size badge, no magnifier lens.
                self.selection = Some(sel);
                self.tool = None;
                self.qa_cursor = Some(Pos2::new(sel.x0 + 322.0 * scale, sel.y0 + 148.0 * scale));
            }
            "magnifier" => {
                // Same frame with the Settings > Pixel magnifier toggle on.
                self.settings.magnifier = true;
                self.selection = Some(sel);
                self.tool = None;
                self.qa_cursor = Some(Pos2::new(sel.x0 + 322.0 * scale, sel.y0 + 148.0 * scale));
            }
            "annotate" | "live" | "savedialog" => paint_scene(self),
            "update-available" => {
                paint_scene(self);
                self.update_release = Some(qa_release());
                self.update = UpdateUi::Available(qa_release());
                self.settings_open = true;
            }
            "update-uptodate" => {
                paint_scene(self);
                self.update = UpdateUi::UpToDate(update::CURRENT_VERSION.to_owned());
                self.settings_open = true;
            }
            "update-dialog" => {
                paint_scene(self);
                self.update_release = Some(qa_release());
                self.update = UpdateUi::Available(qa_release());
                self.update_dialog = true;
            }
            "update-downloading" => {
                paint_scene(self);
                self.update_release = Some(qa_release());
                self.update = UpdateUi::Downloading { fraction: 0.42, got: 5_300_000, total: Some(12_620_288) };
                self.update_dialog = true;
            }
            "update-restarting" => {
                paint_scene(self);
                self.update_release = Some(qa_release());
                self.update = UpdateUi::Restarting;
                self.update_dialog = true;
            }
            "update-error" => {
                paint_scene(self);
                self.update = UpdateUi::Error("Couldn't reach GitHub: connection timed out.".to_owned());
                self.update_dialog = true;
            }
            "palette" => {
                paint_scene(self);
                self.palette_open = true;
            }
            "optimizing" => {
                paint_scene(self);
                self.upload = UploadUi::Optimizing;
            }
            "uploading" => {
                paint_scene(self);
                self.upload = UploadUi::Uploading { fraction: 0.62, sent: 486_000, total: 784_000 };
            }
            "apikey" => {
                paint_scene(self);
                self.show_key_dialog = true;
                self.key_input = String::new();
                self.key_error = None;
                self.key_focus = false;
            }
            "keyerror" => {
                paint_scene(self);
                self.show_key_dialog = true;
                self.key_input = "not-a-real-key".to_owned();
                self.key_error = Some("Invalid API v1 key. Check it and try again.".to_owned());
                self.key_focus = false;
            }
            "error" => {
                paint_scene(self);
                self.upload = UploadUi::Failed(UploadFailure {
                    message: "Couldn't reach imgbb. Check your internet connection and try again.".to_owned(),
                    invalid_key: false,
                    status: None,
                    cancelled: false,
                });
            }
            "settings" => {
                // Dark dialog with the default toggles: magnifier off, notification on.
                paint_scene(self);
                self.settings_open = true;
            }
            "settings-light" => {
                // Light dialog showing the flipped toggles: magnifier on, notification off.
                paint_scene(self);
                self.settings.theme = "light".to_owned();
                self.settings.magnifier = true;
                self.settings.notify_on_upload = false;
                self.settings_open = true;
            }
            "settings-dark-nokey" => {
                paint_scene(self);
                self.settings.theme = "dark".to_owned();
                self.settings_open = true;
            }
            "settings-light-nokey" => {
                paint_scene(self);
                self.settings.theme = "light".to_owned();
                self.settings_open = true;
            }
            "settings-dark-saved" => {
                paint_scene(self);
                self.settings.theme = "dark".to_owned();
                self.api_key = Some("0123456789abcdef0123456789abcdef".to_owned());
                self.key_source = Some("Windows Credential Manager".to_owned());
                self.settings_open = true;
            }
            "settings-light-saved" => {
                paint_scene(self);
                self.settings.theme = "light".to_owned();
                self.api_key = Some("0123456789abcdef0123456789abcdef".to_owned());
                self.key_source = Some("Windows Credential Manager".to_owned());
                self.settings_open = true;
            }
            "settings-narrow-saved" => {
                paint_scene(self);
                self.settings.theme = "dark".to_owned();
                self.settings_narrow = true;
                self.api_key = Some("0123456789abcdef0123456789abcdef".to_owned());
                self.key_source = Some("Windows Credential Manager".to_owned());
                self.settings_open = true;
            }
            "settings-narrow-nokey" => {
                paint_scene(self);
                self.settings.theme = "light".to_owned();
                self.settings_narrow = true;
                self.settings_open = true;
            }
            "settings-startup" => {
                paint_scene(self);
                self.settings.theme = "dark".to_owned();
                self.api_key = Some("0123456789abcdef0123456789abcdef".to_owned());
                self.key_source = Some("Windows Credential Manager".to_owned());
                self.startup_on = true;
                self.settings_open = true;
            }
            "settings-hotkey-record" => {
                paint_scene(self);
                self.settings.theme = "dark".to_owned();
                self.api_key = Some("0123456789abcdef0123456789abcdef".to_owned());
                self.key_source = Some("Windows Credential Manager".to_owned());
                self.recording_hotkey = true;
                self.hotkey_error = None;
                self.settings_open = true;
            }
            "settings-hotkey-error" => {
                paint_scene(self);
                self.settings.theme = "dark".to_owned();
                self.api_key = Some("0123456789abcdef0123456789abcdef".to_owned());
                self.key_source = Some("Windows Credential Manager".to_owned());
                self.hotkey_error = Some(
                    "Couldn't register Ctrl+Shift+T: Ctrl+Shift+T is already in use by another app. Kept PrtSc + Ctrl+Shift+Y."
                        .to_owned(),
                );
                self.settings_open = true;
            }
            "cursor-off" | "cursor-on" => {
                self.selection = Some(sel);
                self.tool = None;
                self.qa_cursor = Some(Pos2::new(sel.x0 + 322.0 * scale, sel.y0 + 148.0 * scale));
            }
            "textfocus" => {
                // Text tool just placed by a canvas click: the inline editor has focus immediately.
                self.selection = Some(sel);
                self.tool = Some(Tool::Text);
                let pos = Pos2::new(sel.x0 + 72.0 * scale, sel.y0 + 108.0 * scale);
                self.text = Some(TextSession {
                    pos,
                    buffer: "Add note here".to_owned(),
                    size: 22.0 * scale,
                    focus: true,
                });
            }
            "esc-tray" => {
                // Painted with a selection, then the QA driver presses Esc -> overlay exits.
                paint_scene(self);
            }
            "textedit" => {
                paint_scene(self);
                let scale = self.capture.as_ref().map(|c| c.scale).unwrap_or(1.0);
                self.text = Some(TextSession {
                    pos: Pos2::new(sel.x0 + 84.0 * scale, sel.y0 + 152.0 * scale),
                    buffer: "Typing a note…".to_owned(),
                    size: 22.0 * scale,
                    focus: false,
                });
            }
            "postupload" => {
                // Painted first, then the QA driver closes the overlay like a finished upload.
                paint_scene(self);
            }
            _ => paint_scene(self),
        }
    }
}

// ---------------------------------------------------------------------------
// Free helper functions
// ---------------------------------------------------------------------------

fn qa_annotations(sel: SelRect, scale: f32) -> Vec<Annotation> {
    let red = rgba(theme::INKS[0].1);
    let amber = rgba(theme::INKS[1].1);
    let green = rgba(theme::INKS[3].1);
    let blue = rgba(theme::INKS[4].1);
    let a = Pos2::new(sel.x0 + 64.0 * scale, sel.y1 - 56.0 * scale);
    let b = Pos2::new(sel.x0 + 232.0 * scale, sel.y0 + 76.0 * scale);
    let mut pen = Vec::new();
    for i in 0..=12 {
        let t = i as f32 / 12.0;
        pen.push(Pos2::new(
            sel.x1 - 196.0 * scale + t * 150.0 * scale,
            sel.y1 - 62.0 * scale + (t * 15.0).sin() * 15.0 * scale,
        ));
    }
    vec![
        Annotation::Rect {
            rect: SelRect::from_xywh(sel.x1 - 196.0 * scale, sel.y0 + 34.0 * scale, 150.0 * scale, 88.0 * scale),
            color: blue,
            width: 3.0 * scale,
        },
        Annotation::Arrow { a, b, color: red, width: 3.5 * scale },
        Annotation::Stroke { points: pen, color: amber, width: 3.5 * scale },
        Annotation::Text {
            pos: Pos2::new(sel.x0 + 56.0 * scale, sel.y0 + 30.0 * scale),
            text: "Ship it".to_owned(),
            size: 28.0 * scale,
            color: green,
        },
    ]
}

fn to_logical(p: Pos2, scale: f32) -> Pos2 {
    Pos2::new(p.x / scale, p.y / scale)
}

fn rgba(c: Color32) -> [u8; 4] {
    [c.r(), c.g(), c.b(), 255]
}

fn polyline_length(points: &[Pos2]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

fn icon_button(ui: &mut Ui, icon: Icon, active: bool, enabled: bool, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BTN), Sense::click());
    let hovered = resp.hovered() && enabled;
    let bg = if active {
        DARK.accent_muted
    } else if hovered {
        Color32::from_white_alpha(18)
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(theme::radius::ELEMENT), bg);
    }
    let fg = if !enabled {
        DARK.text_disabled
    } else if active {
        DARK.text_accent
    } else if hovered {
        Color32::WHITE
    } else {
        DARK.text_primary
    };
    icons::paint(ui.painter(), icon, Rect::from_center_size(rect.center(), Vec2::splat(21.0)), fg);
    let resp = resp.on_hover_text(tooltip);
    if hovered && enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn upload_button(ui: &mut Ui, busy: bool, elapsed: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BTN), Sense::click());
    let hovered = resp.hovered() && !busy;
    let bg = if busy {
        Color32::from_rgba_premultiplied(0x01, 0x4A, 0x96, 0xFF)
    } else if hovered {
        Color32::from_rgb(0x1A, 0x80, 0xEE)
    } else {
        DARK.accent
    };
    ui.painter().rect_filled(rect, CornerRadius::same(theme::radius::ELEMENT), bg);
    icons::paint(ui.painter(), Icon::Upload, Rect::from_center_size(rect.center(), Vec2::splat(20.0)), Color32::WHITE);
    if busy {
        icons::paint_spinner_at(ui.painter(), rect.center(), 17.0, 2.0, Color32::from_white_alpha(235), elapsed);
    }
    let resp = resp.on_hover_text(if busy { "Uploading…" } else { "Upload to imgbb  Ctrl+U" });
    if hovered {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn link_button(ui: &mut Ui, label: &str) -> Response {
    let r = ui.add(
        Button::new(RichText::new(label).size(12.5).color(DARK.text_accent))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(theme::radius::INNER)),
    );
    if r.hovered() {
        r.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        r
    }
}

fn section_label(ui: &mut Ui, pal: theme::Palette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(12.0, theme::semibold()))
            .color(pal.text_secondary),
    );
}

fn setting_row(
    ui: &mut Ui,
    left_w: f32,
    right_w: f32,
    labels: impl FnOnce(&mut Ui),
    control: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(left_w);
            ui.spacing_mut().item_spacing.y = 2.0;
            labels(ui);
        });
        ui.vertical(|ui| {
            ui.set_width(right_w);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| control(ui));
        });
    });
}

fn divider(ui: &mut Ui, pal: theme::Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, pal.border_emphasized));
}

/// Astryx container card for one Settings group: body fill, hairline border, container radius.
fn settings_card(ui: &mut Ui, pal: theme::Palette, width: f32, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(pal.body)
        .stroke(Stroke::new(1.0, pal.border_emphasized))
        .corner_radius(CornerRadius::same(theme::radius::CONTAINER))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width((width - 32.0).max(120.0));
            ui.spacing_mut().item_spacing.y = 4.0;
            add(ui);
        });
}

/// Spacing + hairline between rows inside a settings card.
fn card_divider(ui: &mut Ui, pal: theme::Palette) {
    ui.add_space(4.0);
    divider(ui, pal);
    ui.add_space(4.0);
}


/// Astryx focus ring: 2px accent stroke offset 3px outside the control.
fn paint_focus_ring(painter: &egui::Painter, rect: Rect, radius: u8, color: Color32) {
    painter.rect_stroke(
        rect.expand(3.0),
        CornerRadius::same(radius.saturating_add(3)),
        Stroke::new(2.0, color),
        StrokeKind::Middle,
    );
}

fn pal_icon_button(ui: &mut Ui, pal: theme::Palette, icon: Icon, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter().rect_filled(rect, CornerRadius::same(theme::radius::ELEMENT), pal.muted);
    }
    icons::paint(
        ui.painter(),
        icon,
        Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
        if hovered { pal.text_primary } else { pal.text_secondary },
    );
    if resp.has_focus() {
        paint_focus_ring(ui.painter(), rect, theme::radius::ELEMENT, pal.accent);
    }
    let resp = resp.on_hover_text(tooltip);
    if hovered {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Astryx-style switch. Click or Space toggles it; `Response::changed()` reports the flip.
fn toggle_switch(ui: &mut Ui, pal: theme::Palette, on: &mut bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(42.0, 24.0), Sense::click());
    let id = ui.scope_id().with(("yoink-toggle", rect.min.x as i32, rect.min.y as i32));
    let t = ui.ctx().animate_bool_responsive(id, *on);
    let hovered = resp.hovered();
    let track = if *on {
        pal.accent
    } else if hovered {
        pal.border_emphasized
    } else {
        pal.border_control
    };
    ui.painter().rect_filled(rect, CornerRadius::same(12), track);
    let kx = rect.left() + 12.0 + (rect.width() - 24.0) * t;
    let knob = Pos2::new(kx, rect.center().y);
    ui.painter().circle_filled(knob, 9.0, Color32::WHITE);
    ui.painter().circle_stroke(knob, 9.0, Stroke::new(1.0, Color32::from_black_alpha(28)));
    if resp.has_focus() {
        paint_focus_ring(ui.painter(), rect, 12, pal.accent);
    }
    let mut resp = resp;
    if hovered {
        resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    let activated = resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Space)));
    if activated {
        *on = !*on;
        resp.mark_changed();
    }
    resp.on_hover_text(if *on { "On" } else { "Off" })
}

/// Segmented control: returns the newly picked value, if any.
fn segmented<T: Clone + PartialEq>(
    ui: &mut Ui,
    pal: theme::Palette,
    options: &[(T, &str)],
    current: &T,
) -> Option<T> {
    let mut picked = None;
    Frame::new()
        .fill(pal.muted)
        .stroke(Stroke::new(1.0, pal.border_emphasized))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
            let rtl = ui.layout().prefer_right_to_left();
            ui.horizontal(|ui| {
                let mut ordered: Vec<&(T, &str)> = options.iter().collect();
                if rtl {
                    ordered.reverse();
                }
                for (value, label) in ordered {
                    let selected = value == current;
                    let btn = Button::new(
                        RichText::new(*label)
                            .size(12.5)
                            .color(if selected { pal.text_accent } else { pal.text_secondary }),
                    )
                    .fill(if selected { pal.surface } else { Color32::TRANSPARENT })
                    .stroke(if selected { Stroke::new(1.0, pal.accent) } else { Stroke::NONE })
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(0.0, 28.0));
                    let r = ui.add(btn);
                    if r.has_focus() {
                        paint_focus_ring(ui.painter(), r.rect, 8, pal.accent);
                    }
                    let r = if r.hovered() { r.on_hover_cursor(CursorIcon::PointingHand) } else { r };
                    if r.clicked() {
                        picked = Some(value.clone());
                    }
                }
            });
        });
    picked
}

fn pal_button(ui: &mut Ui, pal: theme::Palette, label: &str, primary: bool, enabled: bool) -> Response {
    let (fill, stroke, color) = if !enabled {
        (pal.muted, Stroke::new(1.0, pal.border_emphasized), pal.text_disabled)
    } else if primary {
        (pal.accent, Stroke::NONE, Color32::WHITE)
    } else {
        (Color32::TRANSPARENT, Stroke::new(1.0, pal.border_control), pal.text_primary)
    };
    let btn = Button::new(RichText::new(label).size(13.0).color(color))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(theme::radius::ELEMENT))
        .min_size(Vec2::new(0.0, 36.0));
    let r = ui.add_enabled(enabled, btn);
    if r.has_focus() {
        paint_focus_ring(ui.painter(), r.rect, theme::radius::ELEMENT, pal.accent);
    }
    if r.hovered() && enabled {
        r.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        r
    }
}

const KEY_CARD_ICON: f32 = 24.0;
const KEY_CARD_ICON_GAP: f32 = 10.0;

/// Width available for the API-key card's text column at a given card width.
/// The action buttons always live on their own row below the text, so the two
/// can never collide regardless of how the helper text wraps.
pub fn api_key_card_text_width(card_w: f32) -> f32 {
    (card_w - KEY_CARD_ICON - KEY_CARD_ICON_GAP).max(80.0)
}

fn paint_key_card(
    ui: &mut Ui,
    pal: theme::Palette,
    has_key: bool,
    key_source: Option<&str>,
    actions: &mut Vec<Action>,
) {
    Frame::new()
        .fill(pal.muted)
        .stroke(Stroke::new(1.0, pal.border_emphasized))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            let card_w = ui.available_width();
            ui.set_width(card_w);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                // Status row: icon + title/helper text wrapped to the remaining width.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = KEY_CARD_ICON_GAP;
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(KEY_CARD_ICON), Sense::hover());
                    if has_key {
                        ui.painter().circle_filled(r.center(), 11.0, Color32::from_rgb(0x0B, 0x99, 0x1F));
                        icons::paint(ui.painter(), Icon::Check, r.shrink(5.0), Color32::WHITE);
                    } else {
                        ui.painter().circle_stroke(r.center(), 10.0, Stroke::new(1.5, pal.border_control));
                        icons::paint(ui.painter(), Icon::Key, r.shrink(6.0), pal.text_secondary);
                    }
                    let text_w = api_key_card_text_width(card_w);
                    ui.allocate_ui_with_layout(
                        Vec2::new(text_w, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(text_w);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let title = if has_key { "Key saved" } else { "No key saved yet" };
                            ui.label(
                                RichText::new(title)
                                    .font(FontId::new(13.5, theme::semibold()))
                                    .color(pal.text_primary),
                            );
                            let detail = if has_key {
                                format!(
                                    "Stored in {}. Yoink asks only once.",
                                    key_source.unwrap_or("Windows Credential Manager")
                                )
                            } else {
                                "Yoink asks for it on your first upload. Get one free at api.imgbb.com.".to_owned()
                            };
                            ui.add(
                                Label::new(RichText::new(detail).size(12.0).color(pal.text_secondary)).wrap(),
                            );
                        },
                    );
                });
                // Action row: buttons sit on their own row, right-aligned.
                ui.horizontal(|ui| {
                    ui.set_width(card_w);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if has_key {
                            if pal_button(ui, pal, "Remove key", false, true).clicked() {
                                actions.push(Action::RemoveKey);
                            }
                            if pal_button(ui, pal, "Replace key…", false, true).clicked() {
                                actions.push(Action::ReplaceKey);
                            }
                        } else if pal_button(ui, pal, "Add key…", true, true).clicked() {
                            actions.push(Action::ReplaceKey);
                        }
                    });
                });
            });
        });
}

fn toggle_setting_row(
    ui: &mut Ui,
    pal: theme::Palette,
    inner_w: f32,
    title: &str,
    helper: &str,
    on: &mut bool,
) {
    let right_w = 50.0;
    let left_w = (inner_w - right_w - 8.0).max(120.0);
    setting_row(
        ui,
        left_w,
        right_w,
        |ui| {
            ui.label(
                RichText::new(title)
                    .font(FontId::new(14.0, theme::semibold()))
                    .color(pal.text_primary),
            );
            ui.add(Label::new(RichText::new(helper).size(12.0).color(pal.text_secondary)).wrap());
        },
        |ui| {
            toggle_switch(ui, pal, on);
        },
    );
}

/// The overlay's keyboard shortcuts for this frame, read once so the decision
/// logic can be unit-tested against a real egui input state.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Shortcuts {
    esc: bool,
    ctrl_c: bool,
    ctrl_s: bool,
    ctrl_u: bool,
    ctrl_z: bool,
    ctrl_redo: bool,
    enter: bool,
}

impl Shortcuts {
    /// Reads the shortcuts straight from this frame's key events. The modifiers
    /// carried on the event are authoritative (egui's global `modifiers` only
    /// updates on a separate ModifiersChanged event, which can be missed when
    /// Ctrl is pressed together with the letter).
    fn read(ctx: &Context) -> Self {
        let mut out = Self::default();
        ctx.input(|i| {
            let held = i.modifiers.command;
            for ev in &i.events {
                let egui::Event::Key { key, pressed: true, repeat, modifiers, .. } = ev else {
                    continue;
                };
                if *repeat {
                    continue;
                }
                let ctrl = modifiers.ctrl || modifiers.command || held;
                match key {
                    Key::Escape => out.esc = true,
                    Key::C if ctrl => out.ctrl_c = true,
                    Key::S if ctrl => out.ctrl_s = true,
                    Key::U if ctrl => out.ctrl_u = true,
                    Key::Z if ctrl && modifiers.shift => out.ctrl_redo = true,
                    Key::Z if ctrl => out.ctrl_z = true,
                    Key::Y if ctrl => out.ctrl_redo = true,
                    Key::Enter => out.enter = true,
                    _ => {}
                }
            }
        });
        out
    }
}

/// Sizes a dialog's own window to the dialog it holds, so it opens snugly
/// instead of leaving dead space around a floating card.
fn fit_dialog_window(ctx: &Context, want: Vec2) {
    let cur = ctx.content_rect().size();
    if (want.x - cur.x).abs() > 6.0 || (want.y - cur.y).abs() > 6.0 {
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(want));
    }
}

/// Focuses the inline text editor immediately and places the caret at the end.
fn focus_text_editor(ctx: &Context, id: Id, buffer: &str) {
    ctx.memory_mut(|m| m.request_focus(id));
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let caret = egui::text::CCursor::end_of_str(buffer);
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(caret)));
    state.store(ctx, id);
}

/// Reads the first non-repeat key press from this frame's input events and turns
/// it into a combo. Returns `None` when no key was pressed yet; `Some(Err(..))`
/// when the key can't be used in a hotkey.
fn capture_hotkey_event(events: &[egui::Event]) -> Option<Result<KeyCombo, String>> {
    for ev in events {
        if let egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } = ev {
            if *key == Key::Escape {
                return None;
            }
            let Some(combo_key) = combo_key_from_egui(*key) else {
                return Some(Err("That key can't be used in a hotkey. Try a letter, digit or F-key.".to_owned()));
            };
            return Some(Ok(KeyCombo::new(
                combo_key,
                modifiers.ctrl,
                modifiers.alt,
                modifiers.shift,
                false,
            )));
        }
    }
    None
}

fn combo_key_from_egui(key: Key) -> Option<ComboKey> {
    use Key::*;
    Some(match key {
        A => ComboKey::Letter('A'),
        B => ComboKey::Letter('B'),
        C => ComboKey::Letter('C'),
        D => ComboKey::Letter('D'),
        E => ComboKey::Letter('E'),
        F => ComboKey::Letter('F'),
        G => ComboKey::Letter('G'),
        H => ComboKey::Letter('H'),
        I => ComboKey::Letter('I'),
        J => ComboKey::Letter('J'),
        K => ComboKey::Letter('K'),
        L => ComboKey::Letter('L'),
        M => ComboKey::Letter('M'),
        N => ComboKey::Letter('N'),
        O => ComboKey::Letter('O'),
        P => ComboKey::Letter('P'),
        Q => ComboKey::Letter('Q'),
        R => ComboKey::Letter('R'),
        S => ComboKey::Letter('S'),
        T => ComboKey::Letter('T'),
        U => ComboKey::Letter('U'),
        V => ComboKey::Letter('V'),
        W => ComboKey::Letter('W'),
        X => ComboKey::Letter('X'),
        Y => ComboKey::Letter('Y'),
        Z => ComboKey::Letter('Z'),
        Num0 => ComboKey::Digit(0),
        Num1 => ComboKey::Digit(1),
        Num2 => ComboKey::Digit(2),
        Num3 => ComboKey::Digit(3),
        Num4 => ComboKey::Digit(4),
        Num5 => ComboKey::Digit(5),
        Num6 => ComboKey::Digit(6),
        Num7 => ComboKey::Digit(7),
        Num8 => ComboKey::Digit(8),
        Num9 => ComboKey::Digit(9),
        F1 => ComboKey::Function(1),
        F2 => ComboKey::Function(2),
        F3 => ComboKey::Function(3),
        F4 => ComboKey::Function(4),
        F5 => ComboKey::Function(5),
        F6 => ComboKey::Function(6),
        F7 => ComboKey::Function(7),
        F8 => ComboKey::Function(8),
        F9 => ComboKey::Function(9),
        F10 => ComboKey::Function(10),
        F11 => ComboKey::Function(11),
        F12 => ComboKey::Function(12),
        F13 => ComboKey::Function(13),
        F14 => ComboKey::Function(14),
        F15 => ComboKey::Function(15),
        F16 => ComboKey::Function(16),
        F17 => ComboKey::Function(17),
        F18 => ComboKey::Function(18),
        F19 => ComboKey::Function(19),
        F20 => ComboKey::Function(20),
        F21 => ComboKey::Function(21),
        F22 => ComboKey::Function(22),
        F23 => ComboKey::Function(23),
        F24 => ComboKey::Function(24),
        Insert => ComboKey::Insert,
        Delete => ComboKey::Delete,
        Home => ComboKey::Home,
        End => ComboKey::End,
        PageUp => ComboKey::PageUp,
        PageDown => ComboKey::PageDown,
        Space => ComboKey::Space,
        Tab => ComboKey::Tab,
        Enter => ComboKey::Enter,
        Backspace => ComboKey::Backspace,
        ArrowUp => ComboKey::Up,
        ArrowDown => ComboKey::Down,
        ArrowLeft => ComboKey::Left,
        ArrowRight => ComboKey::Right,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscOutcome {
    CancelText,
    CloseKeyDialog,
    CloseSettings,
    CloseOverlay,
}

/// Esc state machine: an active text edit is cancelled first; dialogs close
/// next; otherwise Esc cancels the whole capture and returns to the tray.
pub fn esc_outcome(text_active: bool, key_dialog: bool, settings_open: bool) -> EscOutcome {
    if text_active {
        EscOutcome::CancelText
    } else if key_dialog {
        EscOutcome::CloseKeyDialog
    } else if settings_open {
        EscOutcome::CloseSettings
    } else {
        EscOutcome::CloseOverlay
    }
}

/// Pure model of the overlay's Esc transitions, used by the state-machine tests.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
struct EscSim {
    overlay_open: bool,
    selection: bool,
    text_edit: bool,
}

#[cfg(test)]
impl EscSim {
    fn press_esc(&mut self) -> EscOutcome {
        let outcome = esc_outcome(self.text_edit, false, false);
        match outcome {
            EscOutcome::CancelText => self.text_edit = false,
            EscOutcome::CloseOverlay => {
                self.overlay_open = false;
                self.selection = false;
                self.text_edit = false;
            }
            _ => {}
        }
        outcome
    }
}

fn paint_annotation(painter: &egui::Painter, ann: &Annotation, scale: f32) {
    match ann {
        Annotation::Stroke { points, color, width } => {
            let col = Color32::from_rgba_premultiplied(color[0], color[1], color[2], color[3]);
            let w = *width / scale;
            let pts: Vec<Pos2> = points.iter().map(|p| Pos2::new(p.x / scale, p.y / scale)).collect();
            if pts.is_empty() {
                return;
            }
            if pts.len() == 1 {
                painter.circle_filled(pts[0], w * 0.5, col);
                return;
            }
            painter.add(Shape::line(pts.clone(), Stroke::new(w, col)));
            for p in &pts {
                painter.circle_filled(*p, w * 0.5, col);
            }
        }
        Annotation::Line { a, b, color, width } => {
            let col = Color32::from_rgba_premultiplied(color[0], color[1], color[2], color[3]);
            let w = *width / scale;
            let pa = Pos2::new(a.x / scale, a.y / scale);
            let pb = Pos2::new(b.x / scale, b.y / scale);
            painter.line_segment([pa, pb], Stroke::new(w, col));
            painter.circle_filled(pa, w * 0.5, col);
            painter.circle_filled(pb, w * 0.5, col);
        }
        Annotation::Arrow { a, b, color, width } => {
            let col = Color32::from_rgba_premultiplied(color[0], color[1], color[2], color[3]);
            let w = *width / scale;
            let pa = Pos2::new(a.x / scale, a.y / scale);
            let pb = Pos2::new(b.x / scale, b.y / scale);
            painter.line_segment([pa, pb], Stroke::new(w, col));
            painter.circle_filled(pa, w * 0.5, col);
            if let Some((h1, h2)) = annotate::arrow_head_points((a.x, a.y), (b.x, b.y), *width) {
                let p1 = Pos2::new(h1.0 / scale, h1.1 / scale);
                let p2 = Pos2::new(h2.0 / scale, h2.1 / scale);
                painter.line_segment([pb, p1], Stroke::new(w, col));
                painter.line_segment([pb, p2], Stroke::new(w, col));
                painter.circle_filled(p1, w * 0.5, col);
                painter.circle_filled(p2, w * 0.5, col);
            }
        }
        Annotation::Rect { rect, color, width } => {
            let col = Color32::from_rgba_premultiplied(color[0], color[1], color[2], color[3]);
            let w = *width / scale;
            let r = Rect::from_min_max(
                Pos2::new(rect.x0 / scale, rect.y0 / scale),
                Pos2::new(rect.x1 / scale, rect.y1 / scale),
            );
            let corner = ((w * 0.5 + 1.0).round() as u8).min(20);
            painter.rect_stroke(r, CornerRadius::same(corner), Stroke::new(w, col), StrokeKind::Middle);
        }
        Annotation::Text { pos, text, size, color } => {
            let col = Color32::from_rgba_premultiplied(color[0], color[1], color[2], color[3]);
            painter.text(
                Pos2::new(pos.x / scale, pos.y / scale),
                Align2::LEFT_TOP,
                text,
                FontId::new(size / scale, theme::semibold()),
                col,
            );
        }
    }
}

fn paint_size_badge(painter: &egui::Painter, sel: SelRect, sel_l: Rect, screen: Rect) {
    let text = format!("{}x{}", sel.width_px(), sel.height_px());
    let font = FontId::new(12.5, theme::semibold());
    let galley = painter.layout_no_wrap(text, font, DARK.text_primary);
    let pad = Vec2::new(8.0, 4.0);
    let size = galley.size() + pad * 2.0;
    let x = sel_l
        .left()
        .clamp(screen.left() + 4.0, (screen.right() - size.x - 4.0).max(screen.left() + 4.0));
    let y = if sel_l.top() - 8.0 - size.y >= screen.top() + 4.0 {
        sel_l.top() - 8.0 - size.y
    } else {
        sel_l.top() + 8.0
    };
    let rect = Rect::from_min_size(Pos2::new(x, y), size);
    painter.rect_filled(rect, CornerRadius::same(6), Color32::from_rgba_premultiplied(0x1F, 0x1F, 0x22, 0xF2));
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, DARK.border_emphasized),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + pad, galley, DARK.text_primary);
}

/// Keeps all mouse events routed to the overlay while a drag is in progress, even
/// if the pointer leaves the window; without it clicks could fall through to
/// windows behind the overlay.
/// Belt-and-braces: removes the Win32 thick frame / maximize box from the overlay
/// window so the OS never shows resize arrows along its edges (the overlay is
/// non-resizable anyway; edges must start a selection, not resize the window).
#[cfg(windows)]
unsafe extern "system" fn find_visible_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::core::BOOL {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    };
    // ctx: (pid, best hwnd, best weighted area)
    let ctx = &mut *(lparam as *mut (u32, windows_sys::Win32::Foundation::HWND, i64));
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != ctx.0 {
        return 1;
    }
    let mut r: RECT = std::mem::zeroed();
    if GetWindowRect(hwnd, &mut r) == 0 {
        return 1;
    }
    let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
    // Visible windows win ties (the 6x6 tray helper is visible, the overlay is
    // not until its first frame).
    let area = area * if IsWindowVisible(hwnd) != 0 { 4 } else { 1 };
    if area > ctx.2 {
        ctx.2 = area;
        ctx.1 = hwnd;
    }
    1
}

/// Finds our largest top-level window by process id (works even when the window
/// isn't the active one, unlike GetActiveWindow, and works while it is still
/// hidden, so style/geometry/z-order can be applied before the first frame).
#[cfg(windows)]
fn find_visible_hwnd() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::EnumWindows;
    let mut ctx: (u32, windows_sys::Win32::Foundation::HWND, i64) =
        (std::process::id(), std::ptr::null_mut(), 0);
    unsafe {
        EnumWindows(Some(find_visible_proc), &mut ctx as *mut _ as isize);
    }
    ctx.1
}

/// True when a shell taskbar sits above `hwnd` in the z-order. Walks the real
/// z-order chain from the topmost window down (GetTopWindow/GetWindow) and stops
/// at whichever comes first.
#[cfg(windows)]
fn taskbar_is_above(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetTopWindow, GetWindow, GW_HWNDNEXT,
    };
    unsafe {
        let mut h = GetTopWindow(std::ptr::null_mut());
        let mut guard = 0;
        while !h.is_null() && guard < 4000 {
            guard += 1;
            if h == hwnd {
                return false;
            }
            let mut buf = [0u16; 32];
            let n = GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32);
            if n > 0 {
                let name = String::from_utf16_lossy(&buf[..n as usize]);
                if name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd" {
                    return true;
                }
            }
            h = GetWindow(h, GW_HWNDNEXT);
        }
    }
    false
}

#[cfg(windows)]
fn strip_overlay_resize_frame(origin: (i32, i32), size: (i32, i32)) -> bool {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, SetWindowPos,
        GWL_STYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER,
        SWP_NOSIZE, WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
        WS_SYSMENU, WS_THICKFRAME,
    };
    unsafe {
        let hwnd = find_visible_hwnd();
        if hwnd.is_null() {
            return false;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let cleaned = (style
            & !(WS_THICKFRAME
                | WS_MAXIMIZEBOX
                | WS_MINIMIZEBOX
                | WS_SYSMENU
                | WS_BORDER
                | WS_DLGFRAME
                | WS_CAPTION))
            | WS_POPUP;
        if cleaned != style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, cleaned as isize);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }

        // Measure how much non-client margin the window still carries and grow
        // the outer rect by exactly that much so the client rect == the screen.
        let mut wr: RECT = std::mem::zeroed();
        let mut cr: RECT = std::mem::zeroed();
        let mut pt = POINT { x: 0, y: 0 };
        if GetWindowRect(hwnd, &mut wr) == 0 || GetClientRect(hwnd, &mut cr) == 0 {
            return true;
        }
        ClientToScreen(hwnd, &mut pt);
        let (cw, ch) = (cr.right - cr.left, cr.bottom - cr.top);
        if cw <= 0 || ch <= 0 {
            return true;
        }
        let left = pt.x - wr.left;
        let top = pt.y - wr.top;
        let right = wr.right - (pt.x + cw);
        let bottom = wr.bottom - (pt.y + ch);
        let want_x = origin.0 - left;
        let want_y = origin.1 - top;
        let want_w = size.0 + left + right;
        let want_h = size.1 + top + bottom;
        if wr.left != want_x
            || wr.top != want_y
            || wr.right - wr.left != want_w
            || wr.bottom - wr.top != want_h
        {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                want_x,
                want_y,
                want_w,
                want_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        // The Windows taskbar (Shell_TrayWnd) is topmost as well and can end up
        // above a merely topmost window, which left the bottom of the screen
        // behind it. Raise only when it actually is above us: an unconditional
        // re-raise every tick made the taskbar blink over and under the overlay.
        if taskbar_is_above(hwnd) {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        true
    }
}
#[cfg(not(windows))]
fn strip_overlay_resize_frame(_origin: (i32, i32), _size: (i32, i32)) -> bool {
    false
}

#[cfg(windows)]
fn grab_mouse_capture() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetCapture};
    unsafe {
        let hwnd = GetActiveWindow();
        if !hwnd.is_null() {
            SetCapture(hwnd);
        }
    }
}
/// True while the capture overlay owns the screen. A watchdog thread keeps the
/// overlay above the shell taskbar for that whole time.
static OVERLAY_ZGUARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The taskbar re-asserts itself above other topmost windows every so often, so
/// polling it in the UI loop left a visible over/under blink. This watcher runs
/// at ~4 ms and only touches the window when the taskbar actually got above it,
/// so the taskbar never shows over the overlay for more than a frame.
#[cfg(windows)]
fn start_z_order_guard() {
    use std::sync::atomic::Ordering;
    if OVERLAY_ZGUARD.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };
        while OVERLAY_ZGUARD.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(4));
            let hwnd = find_visible_hwnd();
            if hwnd.is_null() {
                continue;
            }
            // Shell_TrayWnd is hidden while the overlay is up, so anything above
            // us is the taskbar coming back.
            if taskbar_is_above(hwnd) {
                unsafe {
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
    });
}
#[cfg(not(windows))]
fn start_z_order_guard() {}

/// Shows the overlay window without winit's ordering, so the first visible frame
/// is already the full-screen one.
#[cfg(windows)]
fn show_overlay_hwnd() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, ShowWindow, SW_SHOW};
    unsafe {
        let h = find_visible_hwnd();
        if !h.is_null() && IsWindowVisible(h) == 0 {
            ShowWindow(h, SW_SHOW);
        }
    }
}
#[cfg(not(windows))]
fn show_overlay_hwnd() {}

#[cfg(windows)]
fn release_mouse_capture() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    unsafe {
        ReleaseCapture();
    }
}
#[cfg(not(windows))]
fn grab_mouse_capture() {}
#[cfg(not(windows))]
fn release_mouse_capture() {}

fn paint_hint(painter: &egui::Painter, screen: Rect, qa_scene: Option<&str>) {
    let _ = qa_scene;
    let text = "Drag to select an area  ·  Esc to cancel";
    let font = FontId::new(13.0, egui::FontFamily::Proportional);
    let galley = painter.layout_no_wrap(text.to_owned(), font, DARK.text_primary);
    let pad = Vec2::new(14.0, 9.0);
    let size = galley.size() + pad * 2.0;
    let rect = Rect::from_min_size(
        Pos2::new(screen.center().x - size.x * 0.5, screen.top() + 28.0),
        size,
    );
    painter.rect_filled(rect, CornerRadius::same(theme::radius::ELEMENT), Color32::from_rgba_premultiplied(0x1F, 0x1F, 0x22, 0xEB));
    painter.rect_stroke(
        rect,
        CornerRadius::same(theme::radius::ELEMENT),
        Stroke::new(1.0, DARK.border_emphasized),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + pad, galley, DARK.text_primary);
}

#[allow(clippy::too_many_arguments)]
fn paint_magnifier(
    ctx: &Context,
    painter: &egui::Painter,
    cap: &Capture,
    cursor_l: Pos2,
    screen: Rect,
    scale: f32,
    tex: &std::cell::RefCell<Option<TextureHandle>>,
    key: &std::cell::Cell<(i32, i32)>,
) {
    let cx = (cursor_l.x * scale).round() as i32;
    let cy = (cursor_l.y * scale).round() as i32;
    let n = (MAG_HALF * 2 + 1) as u32;
    // Rebuild the lens texture only when the cursor moved to a different pixel.
    if key.get() != (cx, cy) || tex.borrow().is_none() {
        key.set((cx, cy));
        let mut buf = vec![0u8; (n * n * 4) as usize];
        for j in 0..n {
            for i in 0..n {
                let sx = (cx - MAG_HALF + i as i32).clamp(0, cap.width() as i32 - 1) as u32;
                let sy = (cy - MAG_HALF + j as i32).clamp(0, cap.height() as i32 - 1) as u32;
                let p = cap.image.get_pixel(sx, sy);
                let idx = ((j * n + i) * 4) as usize;
                buf[idx..idx + 4].copy_from_slice(&p.0);
            }
        }
        let mini = egui::ColorImage::from_rgba_unmultiplied([n as usize, n as usize], &buf);
        let mut slot = tex.borrow_mut();
        match slot.as_mut() {
            Some(h) => h.set(mini, TextureOptions::NEAREST),
            None => *slot = Some(ctx.load_texture("yoink-magnifier", mini, TextureOptions::NEAREST)),
        }
    }
    let mtex_id = match tex.borrow().as_ref() {
        Some(h) => h.id(),
        None => return,
    };

    let size = n as f32 * MAG_ZOOM;
    let offset = Vec2::new(24.0, 28.0);
    let mut pos = cursor_l + offset;
    if pos.x + size > screen.max.x - 10.0 {
        pos.x = (cursor_l.x - offset.x - size).max(screen.min.x + 10.0);
    }
    if pos.y + size > screen.max.y - 10.0 {
        pos.y = (cursor_l.y - offset.y - size).max(screen.min.y + 10.0);
    }
    let rect = Rect::from_min_size(pos, Vec2::splat(size));
    painter.rect_filled(rect.expand(4.0), CornerRadius::same(10), Color32::from_rgba_premultiplied(0x1F, 0x1F, 0x22, 0xF5));
    painter.image(mtex_id, rect, UV_FULL, Color32::WHITE);
    let c = rect.center();
    painter.line_segment([Pos2::new(c.x, rect.min.y), Pos2::new(c.x, rect.max.y)], Stroke::new(1.5, ACCENT_BORDER));
    painter.line_segment([Pos2::new(rect.min.x, c.y), Pos2::new(rect.max.x, c.y)], Stroke::new(1.5, ACCENT_BORDER));
    painter.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.0, Color32::from_black_alpha(120)), StrokeKind::Inside);
    painter.rect_stroke(
        rect.expand(4.0),
        CornerRadius::same(10),
        Stroke::new(1.5, ACCENT_BORDER),
        StrokeKind::Middle,
    );
}

/// Local date-time stamps: ("2026-12-29 17-42-10", "20261229-174210").
pub fn local_timestamps() -> (String, String) {
    #[cfg(windows)]
    {
        let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st) };
        (
            format!(
                "{:04}-{:02}-{:02} {:02}-{:02}-{:02}",
                st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
            ),
            format!(
                "{:04}{:02}{:02}-{:02}{:02}{:02}",
                st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
            ),
        )
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        (format!("{secs}"), format!("{secs}"))
    }
}

// ---------------------------------------------------------------------------
// eframe::App
// ---------------------------------------------------------------------------

impl eframe::App for YoinkApp {
    /// Runs before every pass and also while the window is hidden (so hotkeys, tray
    /// events, upload progress and timers keep working from the tray).
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll_hooks(ctx);
        // The X button on a dialog window (or Alt+F4) must only close that
        // dialog: Yoink lives in the tray and quit from its own menu.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.update_dialog = false;
            self.settings_open = false;
            if self.capture.is_some() {
                self.close_overlay(ctx);
            }
            self.hide_dialog_window(ctx);
        }
        if std::mem::take(&mut self.open_update_on_start) {
            self.update_dialog = true;
            self.open_dialog_window(ctx, Vec2::new(520.0, 340.0), "Software update");
            self.start_update_check(ctx, true);
        }
        if std::mem::take(&mut self.open_settings_on_start) {
            self.refresh_startup_state();
            self.settings_open = true;
            self.open_dialog_window(ctx, Vec2::new(600.0, 640.0), "Settings");
        }
        if self.pending_show {
            if let Some(cap) = &self.capture {
                let bounds = (cap.origin, (cap.width() as i32, cap.height() as i32));
                self.pending_show = false;
                // Place it at full-screen size with the window still hidden, then
                // show exactly that frame.
                let _ = strip_overlay_resize_frame(bounds.0, bounds.1);
                show_overlay_hwnd();
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            } else {
                self.pending_show = false;
            }
        }
        self.pump_upload(ctx);
        self.pump_save(ctx);
        self.pump_update(ctx);
        self.maybe_check_updates(ctx);
        if self.capture.is_some() && !self.dialog_open() && self.save_rx.is_none() {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
        let overlay_bounds = match (&self.capture, self.dialog_open(), self.save_rx.is_some()) {
            (Some(c), false, false) => Some(((c.origin.0, c.origin.1), (c.width() as i32, c.height() as i32))),
            _ => None,
        };
        if let Some((origin, size)) = overlay_bounds.filter(|_| Instant::now() >= self.focus_retry_at) {
            let applied = strip_overlay_resize_frame(origin, size);
            // Until the window exists, retry quickly so the overlay lands on the
            // exact screen rect on its first visible frame.
            self.focus_retry_at =
                Instant::now() + if applied { Duration::from_millis(120) } else { Duration::from_millis(30) };
            if !applied {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
            let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
            if applied && !focused {
                // Another window stole focus mid-capture: pull the overlay back to
                // the front so drags and clicks keep landing on it, not behind it.
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
        }
        if let Some(at) = self.update_exit_at {
            if Instant::now() >= at {
                self.allow_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            }
        }

        if let Some(toast) = &self.toast {
            if Instant::now() >= toast.until {
                self.toast = None;
            } else {
                ctx.request_repaint_after(toast.until.saturating_duration_since(Instant::now()));
            }
        }
        if let Some(at) = self.pending_close {
            if Instant::now() >= at {
                self.close_overlay(ctx);
            } else {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            }
        }
        self.drive_qa(ctx);

        if self.capture.is_none() {
            if self.notice.is_none() && !self.update_dialog && !self.settings_open && !self.idle_hidden {
                // eframe shows the window while creating the viewport; hide it again
                // so a tray launch leaves nothing on screen.
                self.idle_hidden = true;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.capture.is_some() {
            let screen = self.screen_rect();
            let geo = self.compute_geo(screen);
            self.handle_keys(&ctx, &geo);
            self.handle_pointer(&ctx, &geo);
            self.paint_canvas(&ctx, screen, &geo);
            // Canvas cursor first; hover cursors set by chrome widgets win afterwards.
            if self.text.is_none() {
                ctx.set_cursor_icon(self.cursor);
            }
            self.paint_chrome(&ctx, &geo, screen);
        } else if self.notice.is_some() {
            self.paint_notice(ui, &ctx);
            ctx.set_cursor_icon(CursorIcon::Default);
        } else if self.update_dialog || self.settings_open {
            // Own dialog window: no capture, no overlay — just the dialog.
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                if let Some(c) = self.update_cancel.take() {
                    c.store(true, Ordering::Relaxed);
                }
                self.update_dialog = false;
                self.settings_open = false;
                self.hide_dialog_window(&ctx);
            }
            let mut actions = Vec::new();
            if self.update_dialog {
                self.paint_update_dialog(&ctx, &mut actions);
            }
            if self.settings_open {
                self.paint_settings_dialog(&ctx, &mut actions);
            }
            self.apply_actions(&ctx, actions);
            ctx.set_cursor_icon(CursorIcon::Default);
        } else {
            self.cursor = CursorIcon::Default;
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.07, 0.07, 0.07, 1.0]
    }
}

impl YoinkApp {
    /// Advances a scripted QA scene (frames, autoupload / autofinish, capture & exit).
    fn drive_qa(&mut self, ctx: &Context) {
        if self.qa.is_none() {
            return;
        }
        let (autoupload, autofinish, triggered, frames, started_ms) = {
            let q = self.qa.as_ref().unwrap();
            (q.autoupload, q.autofinish, q.triggered, q.frames, q.started.elapsed().as_millis())
        };
        if let Some(qa) = &mut self.qa {
            qa.frames += 1;
        }
        ctx.request_repaint_after(Duration::from_millis(40));
        if autoupload && !triggered && frames >= 6 && self.capture.is_some() {
            if let Some(qa) = &mut self.qa {
                qa.triggered = true;
            }
            self.start_upload(ctx);
        }
        let autosave = self.qa.as_ref().map(|q| q.autosave).unwrap_or(false);
        if autosave && !triggered && frames >= 10 && self.capture.is_some() {
            if let Some(qa) = &mut self.qa {
                qa.triggered = true;
            }
            self.save_dialog(ctx);
        }
        if autofinish && !triggered && started_ms >= 900 {
            let esc_scene = self.qa.as_ref().map(|q| q.scene == "esc-tray").unwrap_or(false);
            if let Some(qa) = &mut self.qa {
                qa.triggered = true;
            }
            if esc_scene {
                self.simulate_esc_close(ctx);
            } else {
                self.simulate_finish_after_upload(ctx);
            }
        }
        let overlay_present = self.capture.is_some();
        let ready = self.qa.as_ref().map(|q| q.ready(overlay_present)).unwrap_or(false);
        if ready {
            if let Some(qa) = &mut self.qa {
                qa.capture_and_finish(ctx);
            }
        }
    }

    /// QA: press Esc while a selection exists and confirm the overlay exits to the tray.
    fn simulate_esc_close(&mut self, ctx: &Context) {
        let had_selection = self.selection.is_some();
        let outcome = esc_outcome(self.text.is_some(), self.show_key_dialog, self.settings_open);
        self.handle_escape(ctx);
        println!(
            "YOINK_QA_ESC had_selection={} outcome={:?} overlay_closed={}",
            had_selection,
            outcome,
            self.capture.is_none()
        );
        if let Some(qa) = &mut self.qa {
            qa.finish_at = Some(Instant::now());
        }
    }

    /// QA: mimic a finished upload (copy the link, close the overlay, record the toast decision).
    fn simulate_finish_after_upload(&mut self, ctx: &Context) {
        let url = "https://i.ibb.co/7kQ2mXy/yoink-capture.png";
        let copied = arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(url.to_owned()))
            .is_ok();
        let notify_enabled = self.settings.notify_on_upload;
        let outcome = if notify_enabled {
            NotifyOutcome::Shown
        } else {
            NotifyOutcome::SkippedBySetting
        };
        if notify_enabled {
            let (title, body) = notify::toast_text(copied, url);
            println!("YOINK_QA_NOTIFY {} title=\"{title}\" body={body}", outcome.label());
        } else {
            println!("YOINK_QA_NOTIFY {}", outcome.label());
        }
        println!(
            "YOINK_QA_UPLOAD simulated url={} copied={} overlay_closed=true notify={}",
            url,
            copied,
            outcome.label()
        );
        if let Some(qa) = &mut self.qa {
            qa.finish_at = Some(Instant::now());
        }
        self.close_overlay(ctx);
    }

    fn paint_notice(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut close = false;
        let msg = self.notice.clone().unwrap_or_default();
        Frame::new()
            .fill(theme::LIGHT.body)
            .inner_margin(Margin::same(24))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Yoink couldn't capture the screen")
                        .font(FontId::new(theme::FS_LEAD, theme::semibold()))
                        .color(theme::LIGHT.text_primary),
                );
                ui.add_space(6.0);
                ui.add(Label::new(RichText::new(&msg).size(13.0).color(theme::LIGHT.text_secondary)).wrap());
                ui.add_space(16.0);
                if ui
                    .add(
                        Button::new(RichText::new("Close").size(13.0).color(Color32::WHITE))
                            .fill(theme::LIGHT.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(theme::radius::ELEMENT))
                            .min_size(Vec2::new(88.0, 34.0)),
                    )
                    .clicked()
                {
                    close = true;
                }
            });
        if close {
            self.notice = None;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
    }
}

/// Sample release info for QA renders of the update dialog.
/// QA auto-update hook: append a line to `YOINK_AUTO_LOG` when set.
fn auto_log(line: &str) {
    if let Ok(path) = std::env::var("YOINK_AUTO_LOG") {
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "yoink v{} pid {}: {line}", update::CURRENT_VERSION, std::process::id());
        }
    }
}

fn qa_release() -> ReleaseInfo {
    ReleaseInfo {
        version: "1.1.0".to_owned(),
        tag: "v1.1.0".to_owned(),
        notes: "## What's new\n\n- Automatic version checker with an update badge in the tray\n- Seamless one-click update: downloads in the background, swaps the exe in place and reopens into the new version\n- Release notes shown before installing\n- Smaller fixes and polish".to_owned(),
        asset_name: Some("yoink.exe".to_owned()),
        download_url: Some("https://github.com/slickmagic19/Yoink/releases/download/v1.1.0/yoink.exe".to_owned()),
        size: Some(12_620_288),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcuts_for(events: Vec<egui::Event>) -> Shortcuts {
        let ctx = egui::Context::default();
        let input = egui::RawInput { events, ..Default::default() };
        ctx.begin_pass(input);
        let got = Shortcuts::read(&ctx);
        let _ = ctx.end_pass();
        got
    }

    /// egui's `Modifiers::CTRL` const leaves `command` false, but real input sets
    /// it (non-Mac); use the same shape the window backend produces.
    fn ctrl_modifiers() -> egui::Modifiers {
        egui::Modifiers { ctrl: true, command: true, ..Default::default() }
    }

    fn key_event(key: Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn ctrl_c_reads_as_the_copy_shortcut() {
        let got = shortcuts_for(vec![key_event(Key::C, ctrl_modifiers())]);
        assert!(got.ctrl_c, "Ctrl+C must be recognised as copy");
        assert!(!got.ctrl_s && !got.ctrl_u && !got.esc && !got.enter);
    }

    #[test]
    fn plain_c_is_not_the_copy_shortcut() {
        let got = shortcuts_for(vec![key_event(Key::C, egui::Modifiers::NONE)]);
        assert!(!got.ctrl_c, "a bare C must never trigger copy");
        assert_eq!(got, Shortcuts::default());
    }

    #[test]
    fn ctrl_s_and_ctrl_u_map_to_save_and_upload() {
        let save = shortcuts_for(vec![key_event(Key::S, ctrl_modifiers())]);
        assert!(save.ctrl_s && !save.ctrl_c);
        let upload = shortcuts_for(vec![key_event(Key::U, ctrl_modifiers())]);
        assert!(upload.ctrl_u && !upload.ctrl_c);
    }

    #[test]
    fn select_then_esc_closes_the_overlay() {
        let mut sim = EscSim { overlay_open: true, selection: true, text_edit: false };
        assert_eq!(sim.press_esc(), EscOutcome::CloseOverlay);
        assert!(!sim.overlay_open, "Esc must exit the overlay to the tray");
        assert!(!sim.selection, "Esc must never fall back to drag-to-select");
    }

    #[test]
    fn text_edit_esc_cancels_edit_then_esc_closes_overlay() {
        let mut sim = EscSim { overlay_open: true, selection: true, text_edit: true };
        assert_eq!(sim.press_esc(), EscOutcome::CancelText);
        assert!(sim.overlay_open && sim.selection, "first Esc only cancels the text edit");
        assert!(!sim.text_edit);
        assert_eq!(sim.press_esc(), EscOutcome::CloseOverlay);
        assert!(!sim.overlay_open);
    }

    #[test]
    fn dialogs_take_precedence_in_order() {
        assert_eq!(esc_outcome(true, true, true), EscOutcome::CancelText);
        assert_eq!(esc_outcome(false, true, true), EscOutcome::CloseKeyDialog);
        assert_eq!(esc_outcome(false, false, true), EscOutcome::CloseSettings);
        assert_eq!(esc_outcome(false, false, false), EscOutcome::CloseOverlay);
    }

    #[test]
    fn api_key_card_text_column_never_overlaps_the_icons() {
        for card_w in [300.0_f32, 360.0, 444.0, 488.0] {
            let text_w = api_key_card_text_width(card_w);
            assert!(text_w >= 80.0);
            assert!(text_w + KEY_CARD_ICON + KEY_CARD_ICON_GAP <= card_w.max(KEY_CARD_ICON + KEY_CARD_ICON_GAP + 80.0));
        }
        // At every supported dialog width there is room for the key card's text.
        assert!(api_key_card_text_width(420.0 - 48.0 - 24.0) > 250.0);
        assert!(api_key_card_text_width(536.0 - 48.0 - 24.0) > 360.0);
    }

    #[test]
    fn hotkey_recorder_maps_egui_keys_and_modifiers() {
        let ev = vec![egui::Event::Key {
            key: Key::K,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers { ctrl: true, shift: true, ..Default::default() },
        }];
        let combo = capture_hotkey_event(&ev).unwrap().unwrap();
        assert_eq!(combo.canonical(), "Ctrl+Shift+K");

        let release = vec![egui::Event::Key {
            key: Key::K,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }];
        assert!(capture_hotkey_event(&release).is_none());

        let bare = vec![egui::Event::Key {
            key: Key::F9,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }];
        let combo = capture_hotkey_event(&bare).unwrap().unwrap();
        assert_eq!(combo.canonical(), "F9");
        assert!(combo.validate().is_ok());

        let bare_letter = vec![egui::Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }];
        assert!(capture_hotkey_event(&bare_letter).unwrap().unwrap().validate().is_err());
    }

    #[test]
    fn key_card_metrics_match_dialog_widths() {
        // Dialog inner widths: 536 wide, 420 narrow; card width = inner - 0 (card spans the column).
        assert!(api_key_card_text_width(536.0) > 450.0);
        assert!(api_key_card_text_width(420.0) > 340.0);
    }
}



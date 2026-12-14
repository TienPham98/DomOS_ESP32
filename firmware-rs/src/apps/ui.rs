//! Pure-Rust touch UI for all DomOS apps on ES3C28P (320x240 ILI9341 + FT6336G).
//! Ports the C++ DomOS app suite: Launcher, Wi-Fi Setup (scan + QWERTY keyboard),
//! My Photos, Wallpaper, Clock, Settings, Smart Home, Assistant, Tracking Status.

use crate::board::display::FramebufferCanvas;
use crate::services::wifi::ScannedAp;
use domos_protocol::AppId;
use embedded_graphics::{
    mono_font::{
        ascii::{FONT_10X20, FONT_6X10, FONT_7X13_BOLD, FONT_9X15_BOLD},
        MonoTextStyle,
    },
    pixelcolor::Rgb565,
    prelude::*,
    primitives::{PrimitiveStyle, Rectangle, RoundedRectangle},
    text::{Alignment, Text},
};

#[derive(Debug, Clone, Copy)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: u16, py: u16) -> bool {
        let px = px as i32;
        let py = py as i32;
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

// Theme palette (RGB565)
const BG_DARK: Rgb565 = Rgb565::new(1, 3, 5);
const SURFACE: Rgb565 = Rgb565::new(3, 8, 12);
const SURFACE_ALT: Rgb565 = Rgb565::new(5, 12, 18);
const ACCENT_CYAN: Rgb565 = Rgb565::new(0, 52, 31);
const ACCENT_GREEN: Rgb565 = Rgb565::new(4, 48, 12);
const ACCENT_ORANGE: Rgb565 = Rgb565::new(28, 34, 4);
const ACCENT_PURPLE: Rgb565 = Rgb565::new(18, 18, 28);
const ACCENT_BLUE: Rgb565 = Rgb565::new(4, 24, 28);
const BORDER_DIM: Rgb565 = Rgb565::new(8, 18, 22);
const TEXT_MUTED: Rgb565 = Rgb565::new(18, 38, 20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KbMode {
    Lower,
    Upper,
    Symbols,
}

#[derive(Debug, Clone)]
pub enum WifiView {
    List,
    Password,
}

pub struct WifiSetupUi {
    pub view: WifiView,
    pub aps: Vec<ScannedAp>,
    pub page: usize,
    pub selected_ssid: String,
    pub password: String,
    pub kb_mode: KbMode,
    pub show_pass: bool,
    pub status: String,
}

impl WifiSetupUi {
    pub fn new() -> Self {
        Self {
            view: WifiView::List,
            aps: Vec::new(),
            page: 0,
            selected_ssid: String::new(),
            password: String::new(),
            kb_mode: KbMode::Lower,
            show_pass: false,
            status: "Tap Scan to find Wi-Fi".to_string(),
        }
    }
}

pub struct UiContext<'a> {
    pub wifi_connected: bool,
    pub wifi_ssid: &'a str,
    pub wifi_ip: &'a str,
    pub ws_connected: bool,
    pub photo_count: usize,
    pub wallpaper_count: usize,
    pub auto_rotate: bool,
    pub volume: u8,
    pub uptime_secs: u64,
    pub smart_states: [bool; 4],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiAction {
    None,
    Launch(AppId),
    SyncCloud,
    WifiScan,
    WifiConnect { ssid: String, password: String },
    WifiReconnectSaved,
    VolumeDelta(i8),
    ToggleSmart(usize),
    ToggleAutoRotate,
    Redraw,
}

fn fill_rect(fb: &mut FramebufferCanvas, r: Rect, fill: Rgb565, border: Option<Rgb565>) {
    let rect = Rectangle::new(Point::new(r.x, r.y), Size::new(r.w as u32, r.h as u32));
    let rounded = RoundedRectangle::with_equal_corners(rect, Size::new(6, 6));
    let _ = rounded
        .into_styled(PrimitiveStyle::with_fill(fill))
        .draw(fb);
    if let Some(b) = border {
        let _ = rounded
            .into_styled(PrimitiveStyle::with_stroke(b, 1))
            .draw(fb);
    }
}

fn draw_btn(
    fb: &mut FramebufferCanvas,
    r: Rect,
    label: &str,
    fill: Rgb565,
    border: Rgb565,
    text_col: Rgb565,
    bold: bool,
) {
    fill_rect(fb, r, fill, Some(border));
    let cx = r.x + r.w / 2;
    let cy = r.y + r.h / 2 + 4;
    if bold {
        let style = MonoTextStyle::new(&FONT_7X13_BOLD, text_col);
        let _ = Text::with_alignment(label, Point::new(cx, cy), style, Alignment::Center).draw(fb);
    } else {
        let style = MonoTextStyle::new(&FONT_6X10, text_col);
        let _ = Text::with_alignment(label, Point::new(cx, cy), style, Alignment::Center).draw(fb);
    }
}

const HDR_LEFT: Rect = Rect::new(4, 3, 62, 22);
const HDR_RIGHT: Rect = Rect::new(244, 3, 72, 22);

fn draw_header(
    fb: &mut FramebufferCanvas,
    title: &str,
    left_label: Option<&str>,
    right_label: Option<&str>,
    right_fill: Rgb565,
) {
    let _ = Rectangle::new(Point::new(0, 0), Size::new(320, 28))
        .into_styled(PrimitiveStyle::with_fill(SURFACE))
        .draw(fb);
    let _ = Rectangle::new(Point::new(0, 28), Size::new(320, 1))
        .into_styled(PrimitiveStyle::with_fill(BORDER_DIM))
        .draw(fb);

    if let Some(lbl) = left_label {
        draw_btn(fb, HDR_LEFT, lbl, SURFACE_ALT, BORDER_DIM, Rgb565::WHITE, false);
    }
    let title_style = MonoTextStyle::new(&FONT_7X13_BOLD, ACCENT_CYAN);
    let _ = Text::with_alignment(title, Point::new(160, 18), title_style, Alignment::Center)
        .draw(fb);

    if let Some(lbl) = right_label {
        draw_btn(fb, HDR_RIGHT, lbl, right_fill, BORDER_DIM, Rgb565::WHITE, false);
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            break;
        }
        out.push(ch);
    }
    out
}

// ============================================================================
// 1. LAUNCHER (6 apps + Tracking + Wi-Fi Setup + Sync)
// ============================================================================
const LAUNCHER_TILES: [(Rect, &str, AppId, Rgb565); 6] = [
    (Rect::new(10, 38, 94, 72), "My Photos", AppId::MyPhotos, ACCENT_CYAN),
    (Rect::new(113, 38, 94, 72), "Wallpaper", AppId::Wallpaper, ACCENT_PURPLE),
    (Rect::new(216, 38, 94, 72), "Clock", AppId::Clock, ACCENT_BLUE),
    (Rect::new(10, 120, 94, 72), "AI Voice", AppId::Assistant, ACCENT_GREEN),
    (Rect::new(113, 120, 94, 72), "Smart Home", AppId::SmartHome, ACCENT_ORANGE),
    (Rect::new(216, 120, 94, 72), "Settings", AppId::Settings, BORDER_DIM),
];
const LAUNCHER_TRACK: Rect = Rect::new(10, 202, 94, 30);
const LAUNCHER_WIFI: Rect = Rect::new(113, 202, 94, 30);
const LAUNCHER_SYNC: Rect = Rect::new(216, 202, 94, 30);

pub fn render_launcher(fb: &mut FramebufferCanvas, ctx: &UiContext) {
    let _ = fb.clear(BG_DARK);
    let wifi_lbl = if ctx.wifi_connected { "WiFi OK" } else { "WiFi !" };
    let wifi_col = if ctx.wifi_connected { ACCENT_GREEN } else { ACCENT_ORANGE };
    draw_header(fb, "DomOS Apps", None, Some(wifi_lbl), wifi_col);

    for (rect, label, _, border) in LAUNCHER_TILES {
        draw_btn(fb, rect, label, SURFACE, border, Rgb565::WHITE, true);
    }
    draw_btn(fb, LAUNCHER_TRACK, "Tracking", SURFACE_ALT, BORDER_DIM, Rgb565::WHITE, false);
    draw_btn(fb, LAUNCHER_WIFI, "Wi-Fi Setup", SURFACE_ALT, ACCENT_CYAN, ACCENT_CYAN, false);
    draw_btn(fb, LAUNCHER_SYNC, "Sync Cloud", SURFACE_ALT, ACCENT_GREEN, Rgb565::WHITE, false);
}

pub fn touch_launcher(x: u16, y: u16) -> UiAction {
    if HDR_RIGHT.contains(x, y) || LAUNCHER_WIFI.contains(x, y) {
        return UiAction::Launch(AppId::WifiSetup);
    }
    if LAUNCHER_TRACK.contains(x, y) {
        return UiAction::Launch(AppId::TrackingStatus);
    }
    if LAUNCHER_SYNC.contains(x, y) {
        return UiAction::SyncCloud;
    }
    for (rect, _, app, _) in LAUNCHER_TILES {
        if rect.contains(x, y) {
            return UiAction::Launch(app);
        }
    }
    UiAction::None
}

// ============================================================================
// 2. MY PHOTOS EMPTY / OFFLINE CARD
// ============================================================================
const PHOTOS_WIFI_BTN: Rect = Rect::new(22, 166, 130, 38);
const PHOTOS_MENU_BTN: Rect = Rect::new(168, 166, 130, 38);

pub fn render_my_photos_empty(fb: &mut FramebufferCanvas, ctx: &UiContext) {
    let _ = fb.clear(BG_DARK);
    let wifi_lbl = if ctx.wifi_connected { "WiFi OK" } else { "WiFi !" };
    let wifi_col = if ctx.wifi_connected { ACCENT_GREEN } else { ACCENT_ORANGE };
    draw_header(fb, "My Photos", Some("Apps"), Some(wifi_lbl), wifi_col);

    fill_rect(fb, Rect::new(16, 40, 288, 114), SURFACE, Some(ACCENT_CYAN));
    let title = if ctx.wifi_connected {
        "No Photos Synced Yet"
    } else {
        "Wi-Fi Not Connected"
    };
    let sub1 = if ctx.wifi_connected {
        "Upload GIFs at nhattien.xyz/photos"
    } else {
        "Tap Wi-Fi Setup below to connect"
    };
    let sub2 = format!("SSID: {}  IP: {}", truncate_str(ctx.wifi_ssid, 14), ctx.wifi_ip);

    let _ = Text::with_alignment(
        title,
        Point::new(160, 74),
        MonoTextStyle::new(&FONT_9X15_BOLD, ACCENT_CYAN),
        Alignment::Center,
    )
    .draw(fb);
    let _ = Text::with_alignment(
        sub1,
        Point::new(160, 104),
        MonoTextStyle::new(&FONT_6X10, Rgb565::WHITE),
        Alignment::Center,
    )
    .draw(fb);
    let _ = Text::with_alignment(
        &sub2,
        Point::new(160, 132),
        MonoTextStyle::new(&FONT_6X10, TEXT_MUTED),
        Alignment::Center,
    )
    .draw(fb);

    draw_btn(fb, PHOTOS_WIFI_BTN, "Wi-Fi Setup", ACCENT_BLUE, ACCENT_CYAN, Rgb565::WHITE, true);
    draw_btn(
        fb,
        PHOTOS_MENU_BTN,
        if ctx.wifi_connected { "Retry Sync" } else { "Launcher" },
        SURFACE_ALT,
        ACCENT_GREEN,
        Rgb565::WHITE,
        true,
    );
}

pub fn touch_my_photos_empty(x: u16, y: u16, wifi_connected: bool) -> UiAction {
    if HDR_LEFT.contains(x, y) {
        return UiAction::Launch(AppId::Launcher);
    }
    if HDR_RIGHT.contains(x, y) || PHOTOS_WIFI_BTN.contains(x, y) {
        return UiAction::Launch(AppId::WifiSetup);
    }
    if PHOTOS_MENU_BTN.contains(x, y) {
        return if wifi_connected {
            UiAction::SyncCloud
        } else {
            UiAction::Launch(AppId::Launcher)
        };
    }
    UiAction::None
}

// ============================================================================
// 3. WI-FI SETUP (AP Scanner + On-Screen QWERTY Keyboard)
// ============================================================================
const WIFI_ROW_Y0: i32 = 50;
const WIFI_ROW_H: i32 = 28;
const WIFI_ROWS_PER_PAGE: usize = 5;
const WIFI_PREV_BTN: Rect = Rect::new(8, 206, 68, 28);
const WIFI_NEXT_BTN: Rect = Rect::new(82, 206, 68, 28);
const WIFI_SAVED_BTN: Rect = Rect::new(158, 206, 80, 28);
const WIFI_HOME_BTN: Rect = Rect::new(244, 206, 68, 28);

const PASS_SHOW_BTN: Rect = Rect::new(260, 32, 54, 24);

fn kb_rows(mode: KbMode) -> (&'static [&'static str], &'static [&'static str], &'static [&'static str]) {
    match mode {
        KbMode::Lower => (
            &["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
            &["a", "s", "d", "f", "g", "h", "j", "k", "l"],
            &["z", "x", "c", "v", "b", "n", "m"],
        ),
        KbMode::Upper => (
            &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"],
            &["A", "S", "D", "F", "G", "H", "J", "K", "L"],
            &["Z", "X", "C", "V", "B", "N", "M"],
        ),
        KbMode::Symbols => (
            &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"],
            &["@", "#", "$", "_", "&", "-", "+", "(", ")"],
            &["/", "*", "!", "?", ":", ";", "."],
        ),
    }
}

pub fn render_wifi_setup(fb: &mut FramebufferCanvas, ui: &WifiSetupUi, ctx: &UiContext) {
    let _ = fb.clear(BG_DARK);
    match ui.view {
        WifiView::List => {
            draw_header(fb, "Wi-Fi Setup", Some("< Apps"), Some("Scan"), ACCENT_BLUE);

            let status_txt = if !ui.status.is_empty() {
                ui.status.clone()
            } else if ctx.wifi_connected {
                format!("Connected: {} ({})", truncate_str(ctx.wifi_ssid, 14), ctx.wifi_ip)
            } else {
                "Tap Scan to list nearby Wi-Fi".to_string()
            };
            let _ = Text::new(
                &truncate_str(&status_txt, 50),
                Point::new(10, 42),
                MonoTextStyle::new(&FONT_6X10, TEXT_MUTED),
            )
            .draw(fb);

            if ui.aps.is_empty() {
                fill_rect(fb, Rect::new(16, 68, 288, 110), SURFACE, Some(BORDER_DIM));
                let _ = Text::with_alignment(
                    "No networks scanned yet",
                    Point::new(160, 115),
                    MonoTextStyle::new(&FONT_7X13_BOLD, Rgb565::WHITE),
                    Alignment::Center,
                )
                .draw(fb);
                let _ = Text::with_alignment(
                    "Tap 'Scan' at top-right",
                    Point::new(160, 140),
                    MonoTextStyle::new(&FONT_6X10, ACCENT_CYAN),
                    Alignment::Center,
                )
                .draw(fb);
            } else {
                let start = ui.page * WIFI_ROWS_PER_PAGE;
                for i in 0..WIFI_ROWS_PER_PAGE {
                    if let Some(ap) = ui.aps.get(start + i) {
                        let r = Rect::new(8, WIFI_ROW_Y0 + (i as i32) * 30, 304, WIFI_ROW_H);
                        let is_curr = ctx.wifi_connected && ctx.wifi_ssid == ap.ssid;
                        let border = if is_curr { ACCENT_GREEN } else { BORDER_DIM };
                        fill_rect(fb, r, SURFACE, Some(border));
                        let lock = if ap.open { "[O]" } else { "[*]" };
                        let line = format!("{} {}", lock, truncate_str(&ap.ssid, 24));
                        let _ = Text::new(
                            &line,
                            Point::new(r.x + 8, r.y + 18),
                            MonoTextStyle::new(&FONT_7X13_BOLD, Rgb565::WHITE),
                        )
                        .draw(fb);
                        let rssi_str = format!("{}dBm", ap.rssi);
                        let _ = Text::with_alignment(
                            &rssi_str,
                            Point::new(r.x + r.w - 8, r.y + 18),
                            MonoTextStyle::new(&FONT_6X10, ACCENT_CYAN),
                            Alignment::Right,
                        )
                        .draw(fb);
                    }
                }
            }

            draw_btn(fb, WIFI_PREV_BTN, "< Prev", SURFACE_ALT, BORDER_DIM, Rgb565::WHITE, false);
            draw_btn(fb, WIFI_NEXT_BTN, "Next >", SURFACE_ALT, BORDER_DIM, Rgb565::WHITE, false);
            draw_btn(fb, WIFI_SAVED_BTN, "Saved", SURFACE_ALT, ACCENT_CYAN, ACCENT_CYAN, false);
            draw_btn(fb, WIFI_HOME_BTN, "Photos", SURFACE_ALT, ACCENT_GREEN, Rgb565::WHITE, false);
        }
        WifiView::Password => {
            let title = truncate_str(&ui.selected_ssid, 18);
            draw_header(fb, &title, Some("< List"), Some("Connect"), ACCENT_GREEN);

            // Password field
            let box_r = Rect::new(6, 32, 248, 24);
            fill_rect(fb, box_r, SURFACE, Some(ACCENT_CYAN));
            let shown = if ui.show_pass {
                ui.password.clone()
            } else {
                "*".repeat(ui.password.len())
            };
            let display_pw = if shown.is_empty() {
                "Enter password...".to_string()
            } else if shown.len() > 30 {
                shown[shown.len() - 30..].to_string()
            } else {
                shown
            };
            let col = if ui.password.is_empty() {
                TEXT_MUTED
            } else {
                Rgb565::WHITE
            };
            let _ = Text::new(
                &display_pw,
                Point::new(box_r.x + 6, box_r.y + 16),
                MonoTextStyle::new(&FONT_7X13_BOLD, col),
            )
            .draw(fb);
            draw_btn(
                fb,
                PASS_SHOW_BTN,
                if ui.show_pass { "Hide" } else { "Show" },
                SURFACE_ALT,
                BORDER_DIM,
                Rgb565::WHITE,
                false,
            );

            // 4-row QWERTY / 123 keyboard
            let (r1, r2, r3) = kb_rows(ui.kb_mode);
            for (i, k) in r1.iter().enumerate() {
                let r = Rect::new(2 + (i as i32) * 32, 62, 29, 38);
                draw_btn(fb, r, k, SURFACE_ALT, BORDER_DIM, Rgb565::WHITE, true);
            }
            for (i, k) in r2.iter().enumerate() {
                let r = Rect::new(14 + (i as i32) * 33, 104, 30, 38);
                draw_btn(fb, r, k, SURFACE_ALT, BORDER_DIM, Rgb565::WHITE, true);
            }
            // Row 3: SHF + 7 keys + DEL
            draw_btn(
                fb,
                Rect::new(2, 146, 42, 38),
                if ui.kb_mode == KbMode::Upper { "ABC" } else { "SHF" },
                SURFACE,
                ACCENT_CYAN,
                ACCENT_CYAN,
                false,
            );
            for (i, k) in r3.iter().enumerate() {
                let r = Rect::new(47 + (i as i32) * 32, 146, 29, 38);
                draw_btn(fb, r, k, SURFACE_ALT, BORDER_DIM, Rgb565::WHITE, true);
            }
            draw_btn(
                fb,
                Rect::new(272, 146, 46, 38),
                "DEL",
                ACCENT_ORANGE,
                BORDER_DIM,
                Rgb565::WHITE,
                false,
            );

            // Row 4: 123/abc + SPACE + . + GO
            draw_btn(
                fb,
                Rect::new(2, 188, 56, 46),
                if ui.kb_mode == KbMode::Symbols { "abc" } else { "123" },
                SURFACE,
                ACCENT_BLUE,
                Rgb565::WHITE,
                true,
            );
            draw_btn(
                fb,
                Rect::new(62, 188, 134, 46),
                "SPACE",
                SURFACE_ALT,
                BORDER_DIM,
                Rgb565::WHITE,
                false,
            );
            draw_btn(
                fb,
                Rect::new(200, 188, 34, 46),
                ".",
                SURFACE_ALT,
                BORDER_DIM,
                Rgb565::WHITE,
                true,
            );
            draw_btn(
                fb,
                Rect::new(238, 188, 80, 46),
                "GO",
                ACCENT_GREEN,
                ACCENT_GREEN,
                Rgb565::WHITE,
                true,
            );
        }
    }
}

pub fn touch_wifi_setup(x: u16, y: u16, ui: &mut WifiSetupUi) -> UiAction {
    match ui.view {
        WifiView::List => {
            if HDR_LEFT.contains(x, y) {
                return UiAction::Launch(AppId::Launcher);
            }
            if HDR_RIGHT.contains(x, y) {
                return UiAction::WifiScan;
            }
            if WIFI_PREV_BTN.contains(x, y) {
                if ui.page > 0 {
                    ui.page -= 1;
                    return UiAction::Redraw;
                }
                return UiAction::None;
            }
            if WIFI_NEXT_BTN.contains(x, y) {
                if (ui.page + 1) * WIFI_ROWS_PER_PAGE < ui.aps.len() {
                    ui.page += 1;
                    return UiAction::Redraw;
                }
                return UiAction::None;
            }
            if WIFI_SAVED_BTN.contains(x, y) {
                return UiAction::WifiReconnectSaved;
            }
            if WIFI_HOME_BTN.contains(x, y) {
                return UiAction::Launch(AppId::MyPhotos);
            }
            let start = ui.page * WIFI_ROWS_PER_PAGE;
            for i in 0..WIFI_ROWS_PER_PAGE {
                let r = Rect::new(8, WIFI_ROW_Y0 + (i as i32) * 30, 304, WIFI_ROW_H);
                if r.contains(x, y) {
                    if let Some(ap) = ui.aps.get(start + i).cloned() {
                        if ap.open {
                            return UiAction::WifiConnect {
                                ssid: ap.ssid,
                                password: String::new(),
                            };
                        } else {
                            ui.selected_ssid = ap.ssid;
                            ui.password.clear();
                            ui.kb_mode = KbMode::Lower;
                            ui.view = WifiView::Password;
                            return UiAction::Redraw;
                        }
                    }
                }
            }
            UiAction::None
        }
        WifiView::Password => {
            if HDR_LEFT.contains(x, y) {
                ui.view = WifiView::List;
                return UiAction::Redraw;
            }
            if HDR_RIGHT.contains(x, y) || Rect::new(238, 188, 80, 46).contains(x, y) {
                return UiAction::WifiConnect {
                    ssid: ui.selected_ssid.clone(),
                    password: ui.password.clone(),
                };
            }
            if PASS_SHOW_BTN.contains(x, y) {
                ui.show_pass = !ui.show_pass;
                return UiAction::Redraw;
            }
            let (r1, r2, r3) = kb_rows(ui.kb_mode);
            for (i, k) in r1.iter().enumerate() {
                if Rect::new(2 + (i as i32) * 32, 62, 29, 38).contains(x, y) {
                    if ui.password.len() < 63 {
                        ui.password.push_str(k);
                    }
                    return UiAction::Redraw;
                }
            }
            for (i, k) in r2.iter().enumerate() {
                if Rect::new(14 + (i as i32) * 33, 104, 30, 38).contains(x, y) {
                    if ui.password.len() < 63 {
                        ui.password.push_str(k);
                    }
                    return UiAction::Redraw;
                }
            }
            if Rect::new(2, 146, 42, 38).contains(x, y) {
                ui.kb_mode = match ui.kb_mode {
                    KbMode::Lower => KbMode::Upper,
                    KbMode::Upper => KbMode::Lower,
                    KbMode::Symbols => KbMode::Lower,
                };
                return UiAction::Redraw;
            }
            for (i, k) in r3.iter().enumerate() {
                if Rect::new(47 + (i as i32) * 32, 146, 29, 38).contains(x, y) {
                    if ui.password.len() < 63 {
                        ui.password.push_str(k);
                    }
                    return UiAction::Redraw;
                }
            }
            if Rect::new(272, 146, 46, 38).contains(x, y) {
                ui.password.pop();
                return UiAction::Redraw;
            }
            if Rect::new(2, 188, 56, 46).contains(x, y) {
                ui.kb_mode = match ui.kb_mode {
                    KbMode::Symbols => KbMode::Lower,
                    _ => KbMode::Symbols,
                };
                return UiAction::Redraw;
            }
            if Rect::new(62, 188, 134, 46).contains(x, y) {
                if ui.password.len() < 63 {
                    ui.password.push(' ');
                }
                return UiAction::Redraw;
            }
            if Rect::new(200, 188, 34, 46).contains(x, y) {
                if ui.password.len() < 63 {
                    ui.password.push('.');
                }
                return UiAction::Redraw;
            }
            UiAction::None
        }
    }
}

// ============================================================================
// 4. CLOCK, SETTINGS, SMART HOME, ASSISTANT, TRACKING, WALLPAPER (EMPTY)
// ============================================================================
const SET_VOL_MINUS: Rect = Rect::new(186, 44, 52, 34);
const SET_VOL_PLUS: Rect = Rect::new(248, 44, 52, 34);
const SET_WIFI_BTN: Rect = Rect::new(16, 140, 138, 40);
const SET_SYNC_BTN: Rect = Rect::new(166, 140, 138, 40);
const SET_AUTO_BTN: Rect = Rect::new(16, 190, 288, 36);

pub fn render_settings(fb: &mut FramebufferCanvas, ctx: &UiContext) {
    let _ = fb.clear(BG_DARK);
    draw_header(fb, "Settings", Some("< Apps"), None, SURFACE);

    // Volume row
    fill_rect(fb, Rect::new(16, 40, 288, 42), SURFACE, Some(BORDER_DIM));
    let vol_lbl = format!("Speaker Vol: {}%", ctx.volume);
    let _ = Text::new(
        &vol_lbl,
        Point::new(26, 66),
        MonoTextStyle::new(&FONT_7X13_BOLD, Rgb565::WHITE),
    )
    .draw(fb);
    draw_btn(fb, SET_VOL_MINUS, "-", SURFACE_ALT, BORDER_DIM, Rgb565::WHITE, true);
    draw_btn(fb, SET_VOL_PLUS, "+", SURFACE_ALT, ACCENT_CYAN, ACCENT_CYAN, true);

    // Network info
    fill_rect(fb, Rect::new(16, 90, 288, 42), SURFACE, Some(BORDER_DIM));
    let net_line = format!("Wi-Fi: {}  ({})", truncate_str(ctx.wifi_ssid, 12), ctx.wifi_ip);
    let _ = Text::new(
        &net_line,
        Point::new(26, 115),
        MonoTextStyle::new(&FONT_6X10, ACCENT_CYAN),
    )
    .draw(fb);

    draw_btn(fb, SET_WIFI_BTN, "Wi-Fi Setup", ACCENT_BLUE, ACCENT_CYAN, Rgb565::WHITE, true);
    draw_btn(fb, SET_SYNC_BTN, "Sync Cloud", SURFACE_ALT, ACCENT_GREEN, Rgb565::WHITE, true);
    let rot_lbl = if ctx.auto_rotate {
        "My Photos Auto-Next (10s): ON"
    } else {
        "My Photos Auto-Next (10s): OFF"
    };
    draw_btn(
        fb,
        SET_AUTO_BTN,
        rot_lbl,
        SURFACE,
        if ctx.auto_rotate { ACCENT_GREEN } else { ACCENT_ORANGE },
        Rgb565::WHITE,
        false,
    );
}

pub fn touch_settings(x: u16, y: u16) -> UiAction {
    if HDR_LEFT.contains(x, y) {
        return UiAction::Launch(AppId::Launcher);
    }
    if SET_VOL_MINUS.contains(x, y) {
        return UiAction::VolumeDelta(-10);
    }
    if SET_VOL_PLUS.contains(x, y) {
        return UiAction::VolumeDelta(10);
    }
    if SET_WIFI_BTN.contains(x, y) {
        return UiAction::Launch(AppId::WifiSetup);
    }
    if SET_SYNC_BTN.contains(x, y) {
        return UiAction::SyncCloud;
    }
    if SET_AUTO_BTN.contains(x, y) {
        return UiAction::ToggleAutoRotate;
    }
    UiAction::None
}

pub fn render_clock(fb: &mut FramebufferCanvas, ctx: &UiContext) {
    let _ = fb.clear(BG_DARK);
    let wifi_lbl = if ctx.wifi_connected { "WiFi OK" } else { "WiFi !" };
    let wifi_col = if ctx.wifi_connected { ACCENT_GREEN } else { ACCENT_ORANGE };
    draw_header(fb, "DomOS Clock", Some("< Apps"), Some(wifi_lbl), wifi_col);

    let hrs = (ctx.uptime_secs / 3600) % 24;
    let mins = (ctx.uptime_secs / 60) % 60;
    let secs = ctx.uptime_secs % 60;
    let clock_str = format!("{:02}:{:02}:{:02}", hrs, mins, secs);

    fill_rect(fb, Rect::new(24, 52, 272, 110), SURFACE, Some(ACCENT_CYAN));
    let _ = Text::with_alignment(
        &clock_str,
        Point::new(160, 112),
        MonoTextStyle::new(&FONT_10X20, Rgb565::WHITE),
        Alignment::Center,
    )
    .draw(fb);
    let sub = format!("IP: {}  |  Photos: {}", ctx.wifi_ip, ctx.photo_count);
    let _ = Text::with_alignment(
        &sub,
        Point::new(160, 144),
        MonoTextStyle::new(&FONT_6X10, TEXT_MUTED),
        Alignment::Center,
    )
    .draw(fb);

    draw_btn(fb, Rect::new(24, 180, 128, 40), "My Photos", ACCENT_BLUE, ACCENT_CYAN, Rgb565::WHITE, true);
    draw_btn(fb, Rect::new(168, 180, 128, 40), "Launcher", SURFACE_ALT, BORDER_DIM, Rgb565::WHITE, true);
}

pub fn touch_clock(x: u16, y: u16) -> UiAction {
    if HDR_LEFT.contains(x, y) || Rect::new(168, 180, 128, 40).contains(x, y) {
        return UiAction::Launch(AppId::Launcher);
    }
    if HDR_RIGHT.contains(x, y) {
        return UiAction::Launch(AppId::WifiSetup);
    }
    if Rect::new(24, 180, 128, 40).contains(x, y) {
        return UiAction::Launch(AppId::MyPhotos);
    }
    UiAction::None
}

const SMART_TILES: [(Rect, &str); 4] = [
    (Rect::new(16, 44, 138, 82), "Living Light"),
    (Rect::new(166, 44, 138, 82), "Bedroom AC"),
    (Rect::new(16, 138, 138, 82), "Desk Lamp"),
    (Rect::new(166, 138, 138, 82), "Smart Fan"),
];

pub fn render_smart_home(fb: &mut FramebufferCanvas, ctx: &UiContext) {
    let _ = fb.clear(BG_DARK);
    draw_header(fb, "Smart Home", Some("< Apps"), None, SURFACE);
    for (idx, (rect, name)) in SMART_TILES.iter().enumerate() {
        let on = ctx.smart_states[idx];
        let fill = if on { ACCENT_BLUE } else { SURFACE };
        let border = if on { ACCENT_CYAN } else { BORDER_DIM };
        fill_rect(fb, *rect, fill, Some(border));
        let _ = Text::with_alignment(
            name,
            Point::new(rect.x + rect.w / 2, rect.y + 34),
            MonoTextStyle::new(&FONT_7X13_BOLD, Rgb565::WHITE),
            Alignment::Center,
        )
        .draw(fb);
        let _ = Text::with_alignment(
            if on { "ON" } else { "OFF" },
            Point::new(rect.x + rect.w / 2, rect.y + 60),
            MonoTextStyle::new(&FONT_9X15_BOLD, if on { ACCENT_GREEN } else { TEXT_MUTED }),
            Alignment::Center,
        )
        .draw(fb);
    }
}

pub fn touch_smart_home(x: u16, y: u16) -> UiAction {
    if HDR_LEFT.contains(x, y) {
        return UiAction::Launch(AppId::Launcher);
    }
    for (idx, (rect, _)) in SMART_TILES.iter().enumerate() {
        if rect.contains(x, y) {
            return UiAction::ToggleSmart(idx);
        }
    }
    UiAction::None
}

pub fn render_assistant(fb: &mut FramebufferCanvas, ctx: &UiContext) {
    let _ = fb.clear(BG_DARK);
    draw_header(fb, "Dom AI Voice", Some("< Apps"), None, SURFACE);
    fill_rect(fb, Rect::new(20, 44, 280, 174), SURFACE, Some(ACCENT_GREEN));
    let state_str = if ctx.ws_connected {
        "Voice Gateway: CONNECTED"
    } else if ctx.wifi_connected {
        "Voice Gateway: RECONNECTING"
    } else {
        "Wi-Fi Offline"
    };
    let _ = Text::with_alignment(
        "( ^ _ ^ )",
        Point::new(160, 108),
        MonoTextStyle::new(&FONT_10X20, ACCENT_CYAN),
        Alignment::Center,
    )
    .draw(fb);
    let _ = Text::with_alignment(
        state_str,
        Point::new(160, 152),
        MonoTextStyle::new(&FONT_7X13_BOLD, Rgb565::WHITE),
        Alignment::Center,
    )
    .draw(fb);
    let _ = Text::with_alignment(
        "Say 'Mo My Photos' or tap < Apps",
        Point::new(160, 184),
        MonoTextStyle::new(&FONT_6X10, TEXT_MUTED),
        Alignment::Center,
    )
    .draw(fb);
}

pub fn render_tracking(fb: &mut FramebufferCanvas, ctx: &UiContext) {
    let _ = fb.clear(BG_DARK);
    draw_header(fb, "Tracking Status", Some("< Apps"), Some("Sync"), ACCENT_BLUE);
    fill_rect(fb, Rect::new(16, 40, 288, 184), SURFACE, Some(ACCENT_CYAN));
    let free_heap = unsafe { esp_idf_sys::esp_get_free_heap_size() } / 1024;
    let lines = [
        format!("Wi-Fi SSID : {}", truncate_str(ctx.wifi_ssid, 20)),
        format!("Device IP  : {}", ctx.wifi_ip),
        format!("Voice WS   : {}", if ctx.ws_connected { "Online" } else { "Offline" }),
        format!("My Photos  : {} cached (10s auto)", ctx.photo_count),
        format!("Wallpapers : {} cached", ctx.wallpaper_count),
        format!("Free Heap  : {} KB", free_heap),
        format!("Uptime     : {}s", ctx.uptime_secs),
    ];
    for (i, line) in lines.iter().enumerate() {
        let _ = Text::new(
            line,
            Point::new(28, 66 + (i as i32) * 22),
            MonoTextStyle::new(&FONT_6X10, Rgb565::WHITE),
        )
        .draw(fb);
    }
}

pub fn render_wallpaper_empty(fb: &mut FramebufferCanvas, ctx: &UiContext) {
    let _ = fb.clear(BG_DARK);
    draw_header(fb, "Wallpaper", Some("< Apps"), Some("Sync"), ACCENT_BLUE);
    fill_rect(fb, Rect::new(20, 56, 280, 128), SURFACE, Some(ACCENT_PURPLE));
    let _ = Text::with_alignment(
        "No Wallpapers Cached",
        Point::new(160, 108),
        MonoTextStyle::new(&FONT_9X15_BOLD, Rgb565::WHITE),
        Alignment::Center,
    )
    .draw(fb);
    let sub = if ctx.wifi_connected {
        "Tap Sync at top-right"
    } else {
        "Connect Wi-Fi first via Settings"
    };
    let _ = Text::with_alignment(
        sub,
        Point::new(160, 142),
        MonoTextStyle::new(&FONT_6X10, TEXT_MUTED),
        Alignment::Center,
    )
    .draw(fb);
}

pub fn touch_simple_app(x: u16, y: u16, has_sync_right: bool) -> UiAction {
    if HDR_LEFT.contains(x, y) {
        return UiAction::Launch(AppId::Launcher);
    }
    if has_sync_right && HDR_RIGHT.contains(x, y) {
        return UiAction::SyncCloud;
    }
    UiAction::None
}

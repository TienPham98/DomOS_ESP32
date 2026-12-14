use alloc::string::{String, ToString};
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

/// Canonical DomOS application identifiers shared across firmware, gateway, and dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppId {
    Launcher,
    Clock,
    Wallpaper,
    MyPhotos,
    TrackingStatus,
    ManUtd,
    CodexCredit,
    Dashboard,
    SmartHome,
    Assistant,
    Settings,
    WifiSetup,
    Ota,
}

impl AppId {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Launcher => "launcher",
            Self::Clock => "clock",
            Self::Wallpaper => "wallpaper",
            Self::MyPhotos => "my-photos",
            Self::TrackingStatus => "tracking-status",
            Self::ManUtd => "man-utd",
            Self::CodexCredit => "codex-credit",
            Self::Dashboard => "dashboard",
            Self::SmartHome => "smart-home",
            Self::Assistant => "assistant",
            Self::Settings => "settings",
            Self::WifiSetup => "wifi-setup",
            Self::Ota => "ota",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "launcher" => Some(Self::Launcher),
            "clock" => Some(Self::Clock),
            "wallpaper" => Some(Self::Wallpaper),
            "my-photos" | "my_photos" | "photos" => Some(Self::MyPhotos),
            "tracking-status" => Some(Self::TrackingStatus),
            "man-utd" => Some(Self::ManUtd),
            "codex-credit" => Some(Self::CodexCredit),
            "dashboard" => Some(Self::Dashboard),
            "smart-home" => Some(Self::SmartHome),
            "assistant" => Some(Self::Assistant),
            "settings" => Some(Self::Settings),
            "wifi-setup" | "wifi_setup" => Some(Self::WifiSetup),
            "ota" => Some(Self::Ota),
            _ => None,
        }
    }
}

/// Standard REST API envelope compatible with the existing DomOS ecosystem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl<T> ApiResponse<T> {
    pub fn ok(data: T) -> Self {
        Self {
            success: true,
            data: Some(data),
            error: None,
        }
    }

    pub fn err(message: impl Into<String>) -> Self {
        Self {
            success: false,
            data: None,
            error: Some(message.into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    Gif,
    Image,
}

impl MediaType {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Gif => "gif",
            Self::Image => "image",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Photo {
    pub id: String,
    pub name: String,
    pub url: String,
    pub thumbnail_url: String,
    pub media_type: MediaType,
    pub width: i32,
    pub height: i32,
    pub size_bytes: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoSlideshow {
    pub count: usize,
    pub interval_sec: u32,
    pub photos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wallpaper {
    pub id: String,
    pub name: String,
    pub url: String,
    pub thumbnail_url: String,
    pub width: i32,
    pub height: i32,
    pub size_bytes: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperSlideshow {
    pub count: usize,
    pub wallpapers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub mac: String,
    pub ip: String,
    pub firmware: String,
    pub theme_id: Option<String>,
    pub online: bool,
    pub last_seen: String,
    pub rssi: i32,
    pub storage_used: i64,
    pub storage_total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub primary_color: String,
    pub bg_color: String,
    pub font: String,
    pub clock_style: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirmwareVersion {
    pub id: String,
    pub version: String,
    pub notes: String,
    pub url: String,
    pub size: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockStyle {
    Digital,
    Minimal,
    Analog,
    Flip,
    Word,
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockMode {
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClockAppearance {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub style: ClockStyle,
    pub color: String,
    pub mode: ClockMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardStatus {
    pub id: String,
    pub name: String,
    pub board: String,
    pub mac: String,
    pub firmware: String,
    pub online: bool,
    pub connection: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant_state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_running: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free_heap: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_used: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaCommandAction {
    Set,
    Sync,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoCommand {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub action: MediaCommandAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperCommand {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub action: MediaCommandAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper_id: Option<String>,
}

pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub fn default_device_id() -> String {
    "es3c28p-01".to_string()
}

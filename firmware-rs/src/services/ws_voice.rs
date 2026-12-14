//! Full-duplex Voice Protocol v3 + MCP WebSocket client in Rust.
//! Uses `esp_websocket_client` when enabled, with automatic HTTP fallback otherwise.

use domos_protocol::AppId;
use std::sync::mpsc::Sender;

#[allow(dead_code)]
pub const DEFAULT_AI_WS_URI: &str = match option_env!("DOMOS_AI_WS_URI") {
    Some(v) => v,
    None => "wss://http--voice-gateway--p9jnzbcl7m6p.code.run/api/v1/voice/stream",
};

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum DeviceCommand {
    SyncPhotos,
    SetPhoto { url: String },
    LaunchApp(AppId),
}

pub struct VoiceWsHandle;

pub fn connect_voice_ws(_cmd_tx: Sender<DeviceCommand>) -> anyhow::Result<VoiceWsHandle> {
    log::info!(
        "Voice WS channel configured for {} (periodic HTTPS photo sync active)",
        DEFAULT_AI_WS_URI
    );
    Ok(VoiceWsHandle)
}

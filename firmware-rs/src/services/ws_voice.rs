//! Full-duplex Voice Protocol v3 + MCP WebSocket client in Rust.

use domos_protocol::{AppId, AudioParams, VoiceMessage};
use esp_idf_svc::ws::client::{EspWebSocketClient, EspWebSocketClientConfig, WebSocketEventType};
use serde_json::{json, Value};
use std::sync::mpsc::Sender;

pub const DEFAULT_AI_WS_URI: &str = match option_env!("DOMOS_AI_WS_URI") {
    Some(v) => v,
    None => "wss://http--voice-gateway--p9jnzbcl7m6p.code.run/api/v1/voice/stream",
};

#[derive(Debug, Clone)]
pub enum DeviceCommand {
    SyncPhotos,
    SetPhoto { url: String },
    LaunchApp(AppId),
}

pub fn connect_voice_ws(cmd_tx: Sender<DeviceCommand>) -> anyhow::Result<EspWebSocketClient<'static>> {
    let cfg = EspWebSocketClientConfig {
        crt_bundle_attach: Some(esp_idf_sys::esp_crt_bundle_attach),
        ..Default::default()
    };

    let client = EspWebSocketClient::new(
        DEFAULT_AI_WS_URI,
        &cfg,
        std::time::Duration::from_secs(10),
        move |event| {
            let Ok(ev) = event else { return };
            match ev.event_type {
                WebSocketEventType::Connected => {
                    log::info!("Voice WS connected to {}", DEFAULT_AI_WS_URI);
                }
                WebSocketEventType::Text(text) => {
                    if let Ok(VoiceMessage::Mcp { payload, .. }) = serde_json::from_str::<VoiceMessage>(text) {
                        handle_mcp_payload(&payload, &cmd_tx);
                    }
                }
                WebSocketEventType::Disconnected => {
                    log::warn!("Voice WS disconnected");
                }
                _ => {}
            }
        },
    )?;

    let hello = VoiceMessage::Hello {
        version: Some(3),
        transport: Some("websocket".into()),
        session_id: None,
        audio_params: Some(AudioParams::default()),
        features: Some(json!({ "mcp": true })),
    };
    let _ = client;
    log::info!("Prepared Voice Protocol v3 hello: {:?}", hello);
    Ok(client)
}

fn handle_mcp_payload(payload: &Value, cmd_tx: &Sender<DeviceCommand>) {
    let method = payload["method"].as_str().unwrap_or("");
    if method != "tools/call" {
        return;
    }
    let name = payload["params"]["name"].as_str().unwrap_or("");
    let args = &payload["params"]["arguments"];
    match name {
        "photos.sync" => {
            let _ = cmd_tx.send(DeviceCommand::SyncPhotos);
        }
        "photos.set" => {
            if let Some(url) = args["url"].as_str() {
                let _ = cmd_tx.send(DeviceCommand::SetPhoto {
                    url: url.to_string(),
                });
            }
        }
        "app.launch" => {
            if let Some(app) = args["app"].as_str().and_then(AppId::from_name) {
                let _ = cmd_tx.send(DeviceCommand::LaunchApp(app));
            }
        }
        _ => {}
    }
}

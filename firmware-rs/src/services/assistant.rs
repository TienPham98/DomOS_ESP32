//! AssistantService state machine and MCP JSON-RPC 2.0 handler in Rust.

use domos_protocol::{AppId, SessionState};
use serde_json::{json, Value};

pub struct AssistantService {
    state: SessionState,
    speaker_pa_enabled: bool,
}

impl AssistantService {
    pub fn new() -> Self {
        Self {
            state: SessionState::Idle,
            speaker_pa_enabled: false,
        }
    }

    /// All state transitions go exclusively through `set_state` (AGENTS.md rule).
    pub fn set_state(&mut self, next: SessionState) {
        if self.state != next {
            log::info!("Assistant state: {:?} -> {:?}", self.state, next);
            self.state = next;
            self.speaker_pa_enabled = next == SessionState::Speaking;
        }
    }

    pub fn state(&self) -> SessionState {
        self.state
    }

    pub fn speaker_pa_enabled(&self) -> bool {
        self.speaker_pa_enabled
    }

    pub fn handle_mcp_call(&mut self, method: &str, args: &Value) -> (String, Option<AppId>) {
        match method {
            "app.launch" => {
                let app_name = args["app"].as_str().unwrap_or("");
                if let Some(app) = AppId::from_name(app_name) {
                    (format!("launched {}", app.as_str()), Some(app))
                } else {
                    ("unsupported app".into(), None)
                }
            }
            "photos.sync" => ("photos sync queued".into(), Some(AppId::MyPhotos)),
            "photos.set" => ("photo download queued".into(), Some(AppId::MyPhotos)),
            "wallpaper.sync" => ("wallpaper sync queued".into(), Some(AppId::Wallpaper)),
            "wallpaper.set" => ("wallpaper download queued".into(), Some(AppId::Wallpaper)),
            "device.get_status" => (
                json!({
                    "assistant_state": self.state,
                    "firmware": "0.1.0-rust",
                    "board": "ES3C28P"
                })
                .to_string(),
                None,
            ),
            _ => (format!("unknown tool: {method}"), None),
        }
    }
}

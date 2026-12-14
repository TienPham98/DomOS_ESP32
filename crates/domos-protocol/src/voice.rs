use alloc::string::String;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Dom Voice Protocol v3 audio negotiation parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioParams {
    pub format: String,
    pub sample_rate: u32,
    pub channels: u8,
    pub frame_duration: u32,
}

impl Default for AudioParams {
    fn default() -> Self {
        Self {
            format: String::from("opus"),
            sample_rate: 16_000,
            channels: 1,
            frame_duration: 60,
        }
    }
}

/// Full-duplex JSON frames exchanged on `/api/v1/voice/stream`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VoiceMessage {
    Hello {
        #[serde(default)]
        version: Option<u8>,
        #[serde(default)]
        transport: Option<String>,
        #[serde(default)]
        session_id: Option<String>,
        #[serde(default)]
        audio_params: Option<AudioParams>,
        #[serde(default)]
        features: Option<Value>,
    },
    Listen {
        #[serde(default)]
        session_id: Option<String>,
        state: String,
        #[serde(default)]
        mode: Option<String>,
    },
    Abort {
        #[serde(default)]
        session_id: Option<String>,
        #[serde(default)]
        reason: Option<String>,
    },
    Stt {
        #[serde(default)]
        session_id: Option<String>,
        text: String,
    },
    Llm {
        #[serde(default)]
        session_id: Option<String>,
        #[serde(default)]
        emotion: Option<String>,
        text: String,
    },
    Tts {
        #[serde(default)]
        session_id: Option<String>,
        state: String,
        #[serde(default)]
        text: Option<String>,
    },
    Mcp {
        #[serde(default)]
        session_id: Option<String>,
        payload: Value,
    },
    Ping {
        #[serde(default)]
        ts: Option<u64>,
    },
    Pong {
        #[serde(default)]
        ts: Option<u64>,
    },
    TrackingData {
        resource: String,
        ok: bool,
        #[serde(default)]
        data: Option<Value>,
    },
}

/// Assistant session states enforced identically in gateway and firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionState {
    Idle,
    Connecting,
    Armed,
    Listening,
    Processing,
    Speaking,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppId, MediaType, Photo};

    #[test]
    fn voice_hello_roundtrip() {
        let msg = VoiceMessage::Hello {
            version: Some(3),
            transport: Some(String::from("websocket")),
            session_id: Some(String::from("sess-1")),
            audio_params: Some(AudioParams::default()),
            features: None,
        };
        let encoded = serde_json::to_string(&msg).unwrap();
        assert!(encoded.contains(r#""type":"hello""#));
        let decoded: VoiceMessage = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, msg);
    }

    #[test]
    fn app_id_parsing() {
        assert_eq!(AppId::from_name("my-photos"), Some(AppId::MyPhotos));
        assert_eq!(AppId::from_name("photos"), Some(AppId::MyPhotos));
        assert_eq!(AppId::MyPhotos.as_str(), "my-photos");
        assert_eq!(AppId::from_name("unknown"), None);
    }

    #[test]
    fn photo_dto_roundtrip() {
        let photo = Photo {
            id: String::from("p1"),
            name: String::from("cat.gif"),
            url: String::from("/uploads/photos/photo_p1.gif"),
            thumbnail_url: String::from("/uploads/photos/photo_p1.gif"),
            media_type: MediaType::Gif,
            width: 320,
            height: 240,
            size_bytes: 12345,
            created_at: String::from("2026-12-14T00:00:00Z"),
        };
        let json = serde_json::to_string(&photo).unwrap();
        assert!(json.contains(r#""media_type":"gif""#));
        let back: Photo = serde_json::from_str(&json).unwrap();
        assert_eq!(back, photo);
    }
}

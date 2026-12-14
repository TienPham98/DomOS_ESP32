use crate::app_commands::{app_confirmation, requested_app};
use crate::config::GatewayConfig;
use axum::extract::ws::{Message, WebSocket};
use domos_protocol::{AudioParams, SessionState, VoiceMessage};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, RwLock};
use uuid::Uuid;

// Tuned for 60ms 16kHz 16-bit mono PCM frames (AGENTS.md rule).
pub const VAD_ENERGY_THRESHOLD: f64 = 180.0;
pub const VAD_SILENCE_FRAMES: usize = 9;

pub struct DeviceSessionHandle {
    pub session_id: String,
    pub device_id: String,
    tx: mpsc::Sender<Message>,
    pending_mcp: Arc<RwLock<HashMap<u64, oneshot::Sender<Value>>>>,
    next_rpc_id: AtomicU64,
}

impl DeviceSessionHandle {
    pub async fn send_json(&self, msg: &VoiceMessage) -> anyhow::Result<()> {
        let text = serde_json::to_string(msg)?;
        self.tx.send(Message::Text(text.into())).await?;
        Ok(())
    }

    pub async fn call_device_tool(
        &self,
        tool_name: &str,
        arguments: Value,
    ) -> anyhow::Result<Value> {
        let id = self.next_rpc_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending_mcp.write().await.insert(id, tx);

        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": tool_name,
                "arguments": arguments
            }
        });

        self.send_json(&VoiceMessage::Mcp {
            session_id: Some(self.session_id.clone()),
            payload,
        })
        .await?;

        match tokio::time::timeout(Duration::from_secs(12), rx).await {
            Ok(Ok(result)) => Ok(result),
            _ => {
                self.pending_mcp.write().await.remove(&id);
                anyhow::bail!("device tool timed out: {tool_name}")
            }
        }
    }
}

#[derive(Clone, Default)]
pub struct SessionRegistry {
    sessions: Arc<RwLock<HashMap<String, Arc<DeviceSessionHandle>>>>,
}

impl SessionRegistry {
    pub async fn register(&self, handle: Arc<DeviceSessionHandle>) {
        self.sessions
            .write()
            .await
            .insert(handle.device_id.clone(), handle);
    }

    pub async fn unregister(&self, device_id: &str, session_id: &str) {
        let mut guard = self.sessions.write().await;
        if let Some(existing) = guard.get(device_id) {
            if existing.session_id == session_id {
                guard.remove(device_id);
            }
        }
    }

    pub async fn get(&self, device_id: Option<&str>) -> Option<Arc<DeviceSessionHandle>> {
        let guard = self.sessions.read().await;
        if let Some(id) = device_id {
            guard.get(id).cloned()
        } else {
            guard.values().next().cloned()
        }
    }

    pub async fn active_count(&self) -> usize {
        self.sessions.read().await.len()
    }
}

pub fn pcm16_rms(chunk: &[u8]) -> f64 {
    if chunk.len() < 2 {
        return 0.0;
    }
    let mut sum_sq = 0.0f64;
    let samples = chunk.len() / 2;
    for pair in chunk.chunks_exact(2) {
        let s = i16::from_le_bytes([pair[0], pair[1]]) as f64;
        sum_sq += s * s;
    }
    (sum_sq / samples as f64).sqrt()
}

/// Graceful LLM router: OpenAI -> OpenRouter -> Ollama -> Offline rule-based fallback.
pub async fn generate_llm_reply(cfg: &GatewayConfig, user_text: &str) -> String {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap_or_default();

    let system_prompt =
        "Bạn là Dom, trợ lý giọng nói nhà thông minh chạy trên DomOS ESP32-S3. Trả lời ngắn gọn, tự nhiên bằng tiếng Việt.";

    if !cfg.openai_api_key.is_empty() {
        if let Ok(resp) = client
            .post(format!(
                "{}/chat/completions",
                cfg.openai_base_url.trim_end_matches('/')
            ))
            .bearer_auth(&cfg.openai_api_key)
            .json(&json!({
                "model": cfg.openai_model,
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": user_text}
                ],
                "max_tokens": 160
            }))
            .send()
            .await
        {
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(content) = val["choices"][0]["message"]["content"].as_str() {
                    return content.trim().to_string();
                }
            }
        }
    }

    if !cfg.openrouter_api_key.is_empty() {
        if let Ok(resp) = client
            .post(format!(
                "{}/chat/completions",
                cfg.openrouter_base_url.trim_end_matches('/')
            ))
            .bearer_auth(&cfg.openrouter_api_key)
            .json(&json!({
                "model": cfg.openrouter_model,
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": user_text}
                ],
                "max_tokens": 160
            }))
            .send()
            .await
        {
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(content) = val["choices"][0]["message"]["content"].as_str() {
                    return content.trim().to_string();
                }
            }
        }
    }

    if let Ok(resp) = client
        .post(format!(
            "{}/api/generate",
            cfg.ollama_base_url.trim_end_matches('/')
        ))
        .json(&json!({
            "model": "llama3.2",
            "prompt": format!("{system_prompt}\nUser: {user_text}\nDom:"),
            "stream": false
        }))
        .send()
        .await
    {
        if let Ok(val) = resp.json::<Value>().await {
            if let Some(content) = val["response"].as_str() {
                if !content.trim().is_empty() {
                    return content.trim().to_string();
                }
            }
        }
    }

    "Dom đang ở chế độ ngoại tuyến. Bạn có thể yêu cầu mở My Photos, Wallpaper hoặc Đồng hồ nhé!"
        .to_string()
}

pub async fn handle_voice_socket(
    socket: WebSocket,
    registry: SessionRegistry,
    cfg: GatewayConfig,
    device_id: String,
) {
    let session_id = Uuid::new_v4().to_string();
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(64);
    let pending_mcp = Arc::new(RwLock::new(HashMap::<u64, oneshot::Sender<Value>>::new()));

    let handle = Arc::new(DeviceSessionHandle {
        session_id: session_id.clone(),
        device_id: device_id.clone(),
        tx: out_tx.clone(),
        pending_mcp: pending_mcp.clone(),
        next_rpc_id: AtomicU64::new(1),
    });

    registry.register(handle.clone()).await;
    tracing::info!("Voice session connected: device={device_id} session={session_id}");

    let writer = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if ws_tx.send(msg).await.is_err() {
                break;
            }
        }
    });

    let mut state = SessionState::Idle;
    let mut pcm_buffer: Vec<u8> = Vec::new();
    let mut silence_frames: usize = 0;

    while let Some(Ok(frame)) = ws_rx.next().await {
        match frame {
            Message::Text(text) => {
                if let Ok(msg) = serde_json::from_str::<VoiceMessage>(&text) {
                    match msg {
                        VoiceMessage::Hello { .. } => {
                            let ack = VoiceMessage::Hello {
                                version: Some(3),
                                transport: Some("websocket".into()),
                                session_id: Some(session_id.clone()),
                                audio_params: Some(AudioParams::default()),
                                features: Some(json!({ "mcp": true })),
                            };
                            let _ = handle.send_json(&ack).await;
                            state = SessionState::Listening;
                        }
                        VoiceMessage::Listen {
                            state: listen_state,
                            ..
                        } => {
                            if listen_state == "start" {
                                state = SessionState::Listening;
                                pcm_buffer.clear();
                                silence_frames = 0;
                            } else if listen_state == "stop" {
                                state = SessionState::Idle;
                            }
                        }
                        VoiceMessage::Abort { .. } => {
                            state = SessionState::Listening;
                            let _ = handle
                                .send_json(&VoiceMessage::Tts {
                                    session_id: Some(session_id.clone()),
                                    state: "stop".into(),
                                    text: None,
                                })
                                .await;
                        }
                        VoiceMessage::Ping { ts } => {
                            let _ = handle.send_json(&VoiceMessage::Pong { ts }).await;
                        }
                        VoiceMessage::Mcp { payload, .. } => {
                            if let Some(id) = payload.get("id").and_then(|v| v.as_u64()) {
                                if let Some(tx) = pending_mcp.write().await.remove(&id) {
                                    let result = payload
                                        .get("result")
                                        .cloned()
                                        .unwrap_or_else(|| payload.clone());
                                    let _ = tx.send(result);
                                }
                            }
                        }
                        VoiceMessage::Stt { text: transcript, .. } => {
                            if let Some(app) = requested_app(&transcript) {
                                let _ = handle
                                    .call_device_tool("app.launch", json!({ "app": app.as_str() }))
                                    .await;
                                let reply = app_confirmation(app);
                                let _ = handle
                                    .send_json(&VoiceMessage::Llm {
                                        session_id: Some(session_id.clone()),
                                        emotion: Some("happy".into()),
                                        text: reply.into(),
                                    })
                                    .await;
                            } else {
                                let reply = generate_llm_reply(&cfg, &transcript).await;
                                let _ = handle
                                    .send_json(&VoiceMessage::Llm {
                                        session_id: Some(session_id.clone()),
                                        emotion: Some("neutral".into()),
                                        text: reply,
                                    })
                                    .await;
                            }
                            // Always return to LISTENING with idle emotion per protocol rule.
                            let _ = handle
                                .send_json(&VoiceMessage::Llm {
                                    session_id: Some(session_id.clone()),
                                    emotion: Some("idle".into()),
                                    text: String::new(),
                                })
                                .await;
                            state = SessionState::Listening;
                        }
                        _ => {}
                    }
                }
            }
            Message::Binary(bytes) => {
                if state == SessionState::Listening {
                    let rms = pcm16_rms(&bytes);
                    pcm_buffer.extend_from_slice(&bytes);
                    if rms < VAD_ENERGY_THRESHOLD {
                        silence_frames += 1;
                    } else {
                        silence_frames = 0;
                    }
                    if silence_frames >= VAD_SILENCE_FRAMES && pcm_buffer.len() > 3200 {
                        pcm_buffer.clear();
                        silence_frames = 0;
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    writer.abort();
    registry.unregister(&device_id, &session_id).await;
    tracing::info!("Voice session closed: device={device_id} session={session_id}");
}

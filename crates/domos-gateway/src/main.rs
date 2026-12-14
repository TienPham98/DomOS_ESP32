mod app_commands;
mod config;
mod voice;

use axum::body::Bytes;
use axum::extract::{Path, Query, State, WebSocketUpgrade};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use config::GatewayConfig;
use domos_protocol::{
    is_valid_id, BoardSettings, ClockAppearance, MediaCommandAction, PhotoCommand, WallpaperCommand,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::Path as StdPath;
use subtle::ConstantTimeEq;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use voice::SessionRegistry;

#[derive(Clone)]
struct GatewayState {
    cfg: GatewayConfig,
    http: reqwest::Client,
    registry: SessionRegistry,
}

fn check_board_auth(cfg: &GatewayConfig, headers: &HeaderMap) -> Result<(), (StatusCode, Json<Value>)> {
    if cfg.board_control_auth_token.is_empty() {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "detail": "Device control authentication is not configured" })),
        ));
    }
    let expected = format!("Bearer {}", cfg.board_control_auth_token);
    let supplied = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let ok = expected.len() == supplied.len()
        && expected.as_bytes().ct_eq(supplied.as_bytes()).unwrap_u8() == 1;
    if !ok {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "detail": "Invalid device control token" })),
        ));
    }
    Ok(())
}

fn proxy_origin(headers: &HeaderMap) -> String {
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(str::trim)
        .unwrap_or("http");
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("127.0.0.1:8000");
    format!("{scheme}://{host}")
}

fn rewrite_upload_url(headers: &HeaderMap, folder: &str, raw_url: &str) -> String {
    let path = url::Url::parse(raw_url)
        .map(|u| u.path().to_string())
        .unwrap_or_else(|_| raw_url.to_string());
    let filename = StdPath::new(&path)
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("");
    if filename.is_empty() {
        return raw_url.to_string();
    }
    format!("{}/uploads/{folder}/{filename}", proxy_origin(headers))
}

async fn health(State(state): State<GatewayState>) -> impl IntoResponse {
    Json(json!({
        "status": "online",
        "service": "DomOS AI Voice Gateway (Rust)",
        "version": "1.0.0-rust",
        "active_sessions": state.registry.active_count().await,
        "tts_voice": state.cfg.tts_voice
    }))
}

#[derive(Deserialize)]
struct StreamQuery {
    device_id: Option<String>,
}

async fn voice_stream(
    ws: WebSocketUpgrade,
    Query(q): Query<StreamQuery>,
    headers: HeaderMap,
    State(state): State<GatewayState>,
) -> impl IntoResponse {
    let device_id = q
        .device_id
        .or_else(|| {
            headers
                .get("device-id")
                .and_then(|v| v.to_str().ok())
                .map(String::from)
        })
        .unwrap_or_else(|| "es3c28p-01".to_string());
    ws.on_upgrade(move |socket| voice::handle_voice_socket(socket, state.registry, state.cfg, device_id))
}

async fn device_status(State(state): State<GatewayState>, headers: HeaderMap) -> impl IntoResponse {
    if let Err(err) = check_board_auth(&state.cfg, &headers) {
        return err;
    }
    let Some(session) = state.registry.get(None).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "detail": "Board is not connected to the cloud gateway" })),
        );
    };
    match session.call_device_tool("device.get_status", json!({})).await {
        Ok(res) => (StatusCode::OK, Json(res)),
        Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "detail": e.to_string() }))),
    }
}

async fn device_settings(
    State(state): State<GatewayState>,
    headers: HeaderMap,
    Json(req): Json<BoardSettings>,
) -> impl IntoResponse {
    if let Err(err) = check_board_auth(&state.cfg, &headers) {
        return err;
    }
    let Some(session) = state.registry.get(req.device_id.as_deref()).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "detail": "Board is not connected to the cloud gateway" })),
        );
    };
    if let Some(vol) = req.volume {
        let _ = session
            .call_device_tool("speaker.set_volume", json!({ "volume": vol }))
            .await;
    }
    if let Some(br) = req.brightness {
        let _ = session
            .call_device_tool("display.set_brightness", json!({ "brightness": br }))
            .await;
    }
    (StatusCode::OK, Json(json!({ "ok": true, "device_id": session.device_id })))
}

async fn device_clock(
    State(state): State<GatewayState>,
    headers: HeaderMap,
    Json(req): Json<ClockAppearance>,
) -> impl IntoResponse {
    if let Err(err) = check_board_auth(&state.cfg, &headers) {
        return err;
    }
    let Some(session) = state.registry.get(req.device_id.as_deref()).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "detail": "Board is not connected to the cloud gateway" })),
        );
    };
    match session
        .call_device_tool(
            "clock.configure",
            json!({ "style": req.style, "color": req.color, "mode": req.mode }),
        )
        .await
    {
        Ok(_) => (StatusCode::OK, Json(json!({ "ok": true, "device_id": session.device_id }))),
        Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "detail": e.to_string() }))),
    }
}

async fn device_photo(
    State(state): State<GatewayState>,
    headers: HeaderMap,
    Json(cmd): Json<PhotoCommand>,
) -> impl IntoResponse {
    if let Err(err) = check_board_auth(&state.cfg, &headers) {
        return err;
    }
    let Some(session) = state.registry.get(cmd.device_id.as_deref()).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "detail": "Board is not connected to the cloud gateway" })),
        );
    };
    if cmd.action == MediaCommandAction::Sync {
        return match session.call_device_tool("photos.sync", json!({})).await {
            Ok(_) => (StatusCode::OK, Json(json!({ "ok": true, "applied": { "action": "sync" } }))),
            Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "detail": e.to_string() }))),
        };
    }
    let Some(photo_id) = cmd.photo_id.filter(|id| is_valid_id(id)) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "detail": "photo_id is required for set" })),
        );
    };
    let meta = state
        .http
        .get(format!("{}/api/photo/{photo_id}", state.cfg.core_backend_url))
        .send()
        .await;
    let Ok(resp) = meta else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "detail": "Core backend unavailable" })));
    };
    let Ok(val) = resp.json::<Value>().await else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "detail": "Invalid photo metadata" })));
    };
    let raw_url = val["data"]["url"].as_str().unwrap_or("");
    let name = val["data"]["name"].as_str().unwrap_or("photo");
    let proxied = rewrite_upload_url(&headers, "photos", raw_url);
    match session
        .call_device_tool("photos.set", json!({ "url": proxied, "name": name }))
        .await
    {
        Ok(_) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "applied": { "action": "set", "photo_id": photo_id } })),
        ),
        Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "detail": e.to_string() }))),
    }
}

async fn device_wallpaper(
    State(state): State<GatewayState>,
    headers: HeaderMap,
    Json(cmd): Json<WallpaperCommand>,
) -> impl IntoResponse {
    if let Err(err) = check_board_auth(&state.cfg, &headers) {
        return err;
    }
    let Some(session) = state.registry.get(cmd.device_id.as_deref()).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "detail": "Board is not connected to the cloud gateway" })),
        );
    };
    if cmd.action == MediaCommandAction::Sync {
        return match session.call_device_tool("wallpaper.sync", json!({})).await {
            Ok(_) => (StatusCode::OK, Json(json!({ "ok": true, "applied": { "action": "sync" } }))),
            Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "detail": e.to_string() }))),
        };
    }
    let Some(wp_id) = cmd.wallpaper_id.filter(|id| is_valid_id(id)) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "detail": "wallpaper_id is required for set" })),
        );
    };
    let Ok(resp) = state
        .http
        .get(format!("{}/api/wallpaper/{wp_id}", state.cfg.core_backend_url))
        .send()
        .await
    else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "detail": "Core backend unavailable" })));
    };
    let Ok(val) = resp.json::<Value>().await else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "detail": "Invalid wallpaper metadata" })));
    };
    let raw_url = val["data"]["url"].as_str().unwrap_or("");
    let name = val["data"]["name"].as_str().unwrap_or("wallpaper");
    let proxied = rewrite_upload_url(&headers, "wallpapers", raw_url);
    match session
        .call_device_tool("wallpaper.set", json!({ "url": proxied, "name": name }))
        .await
    {
        Ok(_) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "applied": { "action": "set", "wallpaper_id": wp_id } })),
        ),
        Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "detail": e.to_string() }))),
    }
}

// ── Media Proxies (Photos & Wallpapers) ──────────────────────────────────

async fn proxy_list(
    state: &GatewayState,
    headers: &HeaderMap,
    core_path: &str,
    folder: &str,
) -> impl IntoResponse {
    let Ok(resp) = state
        .http
        .get(format!("{}{core_path}", state.cfg.core_backend_url))
        .send()
        .await
    else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "error": "Core backend unavailable" })));
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let Ok(mut payload) = resp.json::<Value>().await else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "error": "Invalid response from core" })));
    };
    if let Some(items) = payload.get_mut("data").and_then(|d| d.as_array_mut()) {
        for item in items {
            for field in ["url", "thumbnail_url"] {
                if let Some(raw) = item.get(field).and_then(|v| v.as_str()).map(String::from) {
                    item[field] = Value::String(rewrite_upload_url(headers, folder, &raw));
                }
            }
        }
    }
    (status, Json(payload))
}

async fn list_photos(State(s): State<GatewayState>, h: HeaderMap) -> impl IntoResponse {
    proxy_list(&s, &h, "/api/photos", "photos").await
}

async fn list_wallpapers(State(s): State<GatewayState>, h: HeaderMap) -> impl IntoResponse {
    proxy_list(&s, &h, "/api/wallpapers", "wallpapers").await
}

async fn proxy_upload(
    state: &GatewayState,
    headers: &HeaderMap,
    core_path: &str,
    body: Bytes,
) -> Response {
    if let Err(err) = check_board_auth(&state.cfg, headers) {
        return err.into_response();
    }
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream");
    let Ok(resp) = state
        .http
        .post(format!("{}{core_path}", state.cfg.core_backend_url))
        .header(header::CONTENT_TYPE, ct)
        .body(body)
        .send()
        .await
    else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "error": "Core backend unavailable" })))
            .into_response();
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let resp_ct = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    let bytes = resp.bytes().await.unwrap_or_default();
    (status, [(header::CONTENT_TYPE, resp_ct)], bytes).into_response()
}

async fn upload_photo(State(s): State<GatewayState>, h: HeaderMap, body: Bytes) -> Response {
    proxy_upload(&s, &h, "/api/photo", body).await
}

async fn upload_wallpaper(State(s): State<GatewayState>, h: HeaderMap, body: Bytes) -> Response {
    proxy_upload(&s, &h, "/api/wallpaper", body).await
}

async fn delete_photo(
    State(s): State<GatewayState>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(err) = check_board_auth(&s.cfg, &h) {
        return err.into_response();
    }
    if !is_valid_id(&id) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "detail": "Invalid photo id" }))).into_response();
    }
    match s
        .http
        .delete(format!("{}/api/photo/{id}", s.cfg.core_backend_url))
        .send()
        .await
    {
        Ok(resp) => {
            let st = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::OK);
            let bytes = resp.bytes().await.unwrap_or_default();
            (st, [(header::CONTENT_TYPE, "application/json")], bytes).into_response()
        }
        Err(_) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": "Core unavailable" }))).into_response(),
    }
}

async fn delete_wallpaper(
    State(s): State<GatewayState>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(err) = check_board_auth(&s.cfg, &h) {
        return err.into_response();
    }
    if !is_valid_id(&id) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "detail": "Invalid wallpaper id" }))).into_response();
    }
    match s
        .http
        .delete(format!("{}/api/wallpaper/{id}", s.cfg.core_backend_url))
        .send()
        .await
    {
        Ok(resp) => {
            let st = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::OK);
            let bytes = resp.bytes().await.unwrap_or_default();
            (st, [(header::CONTENT_TYPE, "application/json")], bytes).into_response()
        }
        Err(_) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": "Core unavailable" }))).into_response(),
    }
}

async fn photos_slideshow(State(s): State<GatewayState>, h: HeaderMap) -> impl IntoResponse {
    let Ok(resp) = s
        .http
        .get(format!("{}/api/photos/slideshow", s.cfg.core_backend_url))
        .send()
        .await
    else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "error": "Core unavailable" })));
    };
    let Ok(mut payload) = resp.json::<Value>().await else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "error": "Invalid JSON" })));
    };
    if let Some(arr) = payload["data"]["photos"].as_array_mut() {
        for entry in arr {
            if let Some(raw) = entry.as_str().map(String::from) {
                *entry = Value::String(rewrite_upload_url(&h, "photos", &raw));
            }
        }
    }
    (StatusCode::OK, Json(payload))
}

async fn wallpapers_slideshow(State(s): State<GatewayState>, h: HeaderMap) -> impl IntoResponse {
    let Ok(resp) = s
        .http
        .get(format!("{}/api/wallpapers/slideshow", s.cfg.core_backend_url))
        .send()
        .await
    else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "error": "Core unavailable" })));
    };
    let Ok(mut payload) = resp.json::<Value>().await else {
        return (StatusCode::BAD_GATEWAY, Json(json!({ "error": "Invalid JSON" })));
    };
    if let Some(arr) = payload["data"]["wallpapers"].as_array_mut() {
        for entry in arr {
            if let Some(raw) = entry.as_str().map(String::from) {
                *entry = Value::String(rewrite_upload_url(&h, "wallpapers", &raw));
            }
        }
    }
    (StatusCode::OK, Json(payload))
}

async fn proxy_file(
    State(s): State<GatewayState>,
    Path((folder, filename)): Path<(String, String)>,
) -> Response {
    if (folder != "photos" && folder != "wallpapers")
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return (StatusCode::BAD_REQUEST, "Invalid path").into_response();
    }
    let default_ct = if filename.to_ascii_lowercase().ends_with(".gif") {
        "image/gif"
    } else {
        "image/jpeg"
    };
    match s
        .http
        .get(format!("{}/uploads/{folder}/{filename}", s.cfg.core_backend_url))
        .send()
        .await
    {
        Ok(resp) => {
            let st = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::OK);
            let ct = resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or(default_ct)
                .to_string();
            let bytes = resp.bytes().await.unwrap_or_default();
            (st, [(header::CONTENT_TYPE, ct)], bytes).into_response()
        }
        Err(_) => StatusCode::BAD_GATEWAY.into_response(),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "domos_gateway=info,tower_http=info".into()),
        )
        .init();

    let cfg = GatewayConfig::load();
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;

    let state = GatewayState {
        cfg: cfg.clone(),
        http,
        registry: SessionRegistry::default(),
    };

    let app = Router::new()
        .route("/health", get(health))
        .route("/api/v1/voice/stream", get(voice_stream))
        .route("/api/device/status", get(device_status))
        .route("/api/device/settings", post(device_settings))
        .route("/api/device/clock", post(device_clock))
        .route("/api/device/photo", post(device_photo))
        .route("/api/device/wallpaper", post(device_wallpaper))
        .route("/api/photos", get(list_photos))
        .route("/api/photo", post(upload_photo))
        .route("/api/photo/{id}", delete(delete_photo))
        .route("/api/photos/slideshow", get(photos_slideshow))
        .route("/api/wallpapers", get(list_wallpapers))
        .route("/api/wallpaper", post(upload_wallpaper))
        .route("/api/wallpaper/{id}", delete(delete_wallpaper))
        .route("/api/wallpapers/slideshow", get(wallpapers_slideshow))
        .route("/uploads/{folder}/{filename}", get(proxy_file))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let addr: SocketAddr = format!("{}:{}", cfg.host, cfg.port).parse()?;
    tracing::info!("DomOS AI Voice Gateway (Rust) listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

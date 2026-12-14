use crate::auth::{issue_jwt, AuthUser};
use crate::config::CoreConfig;
use crate::media::{encode_lcd_and_thumb_jpeg, is_gif_bytes, optimize_animated_gif};
use crate::mqtt::MqttPublisher;
use crate::ws::WsHub;
use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use domos_protocol::{
    ApiResponse, Device, FirmwareVersion, MediaType, Photo, PhotoSlideshow, Theme, Wallpaper,
    WallpaperSlideshow,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use tokio::fs;
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub config: CoreConfig,
    pub db: SqlitePool,
    pub mqtt: MqttPublisher,
    pub ws: WsHub,
}

fn normalize_url(origin: &str, raw_url: &str) -> String {
    if raw_url.starts_with("http://") || raw_url.starts_with("https://") {
        raw_url.to_string()
    } else if raw_url.starts_with('/') {
        format!("{origin}{raw_url}")
    } else {
        format!("{origin}/{raw_url}")
    }
}

pub async fn root() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "app": "DomOS Core Backend (Rust)",
        "version": "1.0.0-rust"
    }))
}

pub async fn healthz() -> impl IntoResponse {
    Json(json!({ "status": "ok" }))
}

// ── Auth ──────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct RegisterPayload {
    pub email: String,
    pub name: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct LoginPayload {
    pub email: String,
    pub password: String,
}

pub async fn register(
    State(state): State<AppState>,
    Json(body): Json<RegisterPayload>,
) -> impl IntoResponse {
    let hash = match bcrypt::hash(&body.password, bcrypt::DEFAULT_COST) {
        Ok(h) => h,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<Value>::err("password hashing failed")),
            )
        }
    };
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "INSERT INTO users (id, email, name, password_hash, created_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&body.email)
    .bind(&body.name)
    .bind(&hash)
    .bind(&now)
    .execute(&state.db)
    .await;

    if res.is_err() {
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse::err("email already registered")),
        );
    }

    let token = issue_jwt(
        &id,
        &body.email,
        &state.config.jwt_secret,
        state.config.jwt_expiry_hours,
    )
    .unwrap_or_default();

    (
        StatusCode::CREATED,
        Json(ApiResponse::ok(json!({
            "token": token,
            "user": { "id": id, "email": body.email, "name": body.name }
        }))),
    )
}

pub async fn login(
    State(state): State<AppState>,
    Json(body): Json<LoginPayload>,
) -> impl IntoResponse {
    let row = sqlx::query("SELECT id, email, name, password_hash FROM users WHERE email = ?")
        .bind(&body.email)
        .fetch_optional(&state.db)
        .await;

    let Ok(Some(row)) = row else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse::<Value>::err("invalid credentials")),
        );
    };

    let hash: String = row.get("password_hash");
    if !bcrypt::verify(&body.password, &hash).unwrap_or(false) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse::err("invalid credentials")),
        );
    }

    let id: String = row.get("id");
    let email: String = row.get("email");
    let name: String = row.get("name");
    let token = issue_jwt(
        &id,
        &email,
        &state.config.jwt_secret,
        state.config.jwt_expiry_hours,
    )
    .unwrap_or_default();

    (
        StatusCode::OK,
        Json(ApiResponse::ok(json!({
            "token": token,
            "user": { "id": id, "email": email, "name": name }
        }))),
    )
}

pub async fn me(AuthUser(claims): AuthUser) -> impl IntoResponse {
    Json(ApiResponse::ok(json!({
        "id": claims.sub,
        "email": claims.email
    })))
}

// ── My Photos (GIF + Static Image) ───────────────────────────────────────

async fn read_multipart_file(multipart: &mut Multipart) -> Result<(String, Vec<u8>), String> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| format!("invalid multipart payload: {e}"))?
    {
        if field.name() == Some("file") {
            let filename = field
                .file_name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "upload.bin".to_string());
            let data = field
                .bytes()
                .await
                .map_err(|e| format!("failed reading uploaded file: {e}"))?;
            return Ok((filename, data.to_vec()));
        }
    }
    Err("file field is required".to_string())
}

pub async fn upload_photo(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    let (filename, raw_bytes) = match read_multipart_file(&mut multipart).await {
        Ok(v) => v,
        Err(msg) => return (StatusCode::BAD_REQUEST, Json(ApiResponse::<Photo>::err(msg))),
    };

    let id = Uuid::new_v4().to_string();
    let photos_dir = state.config.upload_dir.join("photos");
    if let Err(e) = fs::create_dir_all(&photos_dir).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("failed to create upload dir: {e}"))),
        );
    }

    let public_photos = format!("{}/uploads/photos", state.config.public_base_url);
    let now = Utc::now().to_rfc3339();

    let photo = if is_gif_bytes(&filename, &raw_bytes) {
        let (opt_bytes, w, h) = match optimize_animated_gif(&raw_bytes) {
            Ok(v) => v,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::err(format!("invalid GIF file: {e}"))),
                )
            }
        };
        let gif_name = format!("photo_{id}.gif");
        if let Err(e) = fs::write(photos_dir.join(&gif_name), &opt_bytes).await {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::err(format!("failed to save GIF: {e}"))),
            );
        }
        let file_url = format!("{public_photos}/{gif_name}");
        Photo {
            id: id.clone(),
            name: filename,
            url: file_url.clone(),
            thumbnail_url: file_url,
            media_type: MediaType::Gif,
            width: w as i32,
            height: h as i32,
            size_bytes: opt_bytes.len() as i64,
            created_at: now,
        }
    } else {
        let (bg_bytes, thumb_bytes) = match encode_lcd_and_thumb_jpeg(&raw_bytes) {
            Ok(v) => v,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::err(format!("unsupported image: {e}"))),
                )
            }
        };
        let bg_name = format!("photo_{id}.jpg");
        let thumb_name = format!("thumb_{id}.jpg");
        if let Err(e) = fs::write(photos_dir.join(&bg_name), &bg_bytes).await {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::err(format!("failed to save photo: {e}"))),
            );
        }
        let _ = fs::write(photos_dir.join(&thumb_name), &thumb_bytes).await;

        Photo {
            id: id.clone(),
            name: filename,
            url: format!("{public_photos}/{bg_name}"),
            thumbnail_url: format!("{public_photos}/{thumb_name}"),
            media_type: MediaType::Image,
            width: 320,
            height: 240,
            size_bytes: bg_bytes.len() as i64,
            created_at: now,
        }
    };

    let insert = sqlx::query(
        "INSERT INTO photos (id, name, url, thumbnail_url, media_type, width, height, size_bytes, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&photo.id)
    .bind(&photo.name)
    .bind(&photo.url)
    .bind(&photo.thumbnail_url)
    .bind(photo.media_type.as_str())
    .bind(photo.width)
    .bind(photo.height)
    .bind(photo.size_bytes)
    .bind(&photo.created_at)
    .execute(&state.db)
    .await;

    if let Err(e) = insert {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("db insert failed: {e}"))),
        );
    }

    state
        .mqtt
        .publish_json(
            "domos/device/es3c28p-01/command",
            &json!({
                "action": "sync_photos",
                "new_id": photo.id,
                "new_url": photo.url,
                "media_type": photo.media_type.as_str()
            }),
        )
        .await;

    (StatusCode::CREATED, Json(ApiResponse::ok(photo)))
}

fn row_to_photo(row: &sqlx::sqlite::SqliteRow) -> Photo {
    let mt: String = row.get("media_type");
    Photo {
        id: row.get("id"),
        name: row.get("name"),
        url: row.get("url"),
        thumbnail_url: row.get("thumbnail_url"),
        media_type: if mt == "gif" {
            MediaType::Gif
        } else {
            MediaType::Image
        },
        width: row.get("width"),
        height: row.get("height"),
        size_bytes: row.get("size_bytes"),
        created_at: row.get("created_at"),
    }
}

pub async fn list_photos(State(state): State<AppState>) -> impl IntoResponse {
    match sqlx::query("SELECT * FROM photos ORDER BY created_at DESC")
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => {
            let list: Vec<Photo> = rows.iter().map(row_to_photo).collect();
            (StatusCode::OK, Json(ApiResponse::ok(list)))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("failed to list photos: {e}"))),
        ),
    }
}

pub async fn get_photo(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match sqlx::query("SELECT * FROM photos WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => (StatusCode::OK, Json(ApiResponse::ok(row_to_photo(&row)))),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::err("photo not found")),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("db error: {e}"))),
        ),
    }
}

pub async fn photos_slideshow(State(state): State<AppState>) -> impl IntoResponse {
    let origin = state.config.public_origin();
    match sqlx::query("SELECT url FROM photos ORDER BY created_at DESC")
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => {
            let urls: Vec<String> = rows
                .iter()
                .map(|r| {
                    let u: String = r.get("url");
                    normalize_url(&origin, &u)
                })
                .collect();
            let slideshow = PhotoSlideshow {
                count: urls.len(),
                interval_sec: 10,
                photos: urls,
            };
            (StatusCode::OK, Json(ApiResponse::ok(slideshow)))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("failed to fetch slideshow: {e}"))),
        ),
    }
}

pub async fn delete_photo(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if let Ok(Some(row)) = sqlx::query("SELECT * FROM photos WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.db)
        .await
    {
        let photo = row_to_photo(&row);
        let dir = state.config.upload_dir.join("photos");
        let _ = fs::remove_file(dir.join(format!("photo_{}.gif", photo.id))).await;
        let _ = fs::remove_file(dir.join(format!("photo_{}.jpg", photo.id))).await;
        let _ = fs::remove_file(dir.join(format!("thumb_{}.jpg", photo.id))).await;
        let _ = sqlx::query("DELETE FROM photos WHERE id = ?")
            .bind(&photo.id)
            .execute(&state.db)
            .await;

        state
            .mqtt
            .publish_json(
                "domos/device/es3c28p-01/command",
                &json!({
                    "action": "sync_photos",
                    "deleted_id": photo.id,
                    "deleted_url": photo.url
                }),
            )
            .await;
    }
    (StatusCode::OK, Json(ApiResponse::ok(json!({ "deleted": true }))))
}

// ── Wallpapers ───────────────────────────────────────────────────────────

pub async fn upload_wallpaper(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    let (filename, raw_bytes) = match read_multipart_file(&mut multipart).await {
        Ok(v) => v,
        Err(msg) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<Wallpaper>::err(msg)),
            )
        }
    };

    let (bg_bytes, thumb_bytes) = match encode_lcd_and_thumb_jpeg(&raw_bytes) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::err(format!("unsupported image: {e}"))),
            )
        }
    };

    let id = Uuid::new_v4().to_string();
    let wp_dir = state.config.upload_dir.join("wallpapers");
    if let Err(e) = fs::create_dir_all(&wp_dir).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("failed to create upload dir: {e}"))),
        );
    }

    let bg_name = format!("bg_{id}.jpg");
    let thumb_name = format!("thumb_{id}.jpg");
    if let Err(e) = fs::write(wp_dir.join(&bg_name), &bg_bytes).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("failed to save wallpaper: {e}"))),
        );
    }
    let _ = fs::write(wp_dir.join(&thumb_name), &thumb_bytes).await;

    let public_wp = format!("{}/uploads/wallpapers", state.config.public_base_url);
    let wp = Wallpaper {
        id: id.clone(),
        name: filename,
        url: format!("{public_wp}/{bg_name}"),
        thumbnail_url: format!("{public_wp}/{thumb_name}"),
        width: 320,
        height: 240,
        size_bytes: bg_bytes.len() as i64,
        created_at: Utc::now().to_rfc3339(),
    };

    if let Err(e) = sqlx::query(
        "INSERT INTO wallpapers (id, name, url, thumbnail_url, width, height, size_bytes, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&wp.id)
    .bind(&wp.name)
    .bind(&wp.url)
    .bind(&wp.thumbnail_url)
    .bind(wp.width)
    .bind(wp.height)
    .bind(wp.size_bytes)
    .bind(&wp.created_at)
    .execute(&state.db)
    .await
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("db insert failed: {e}"))),
        );
    }

    state
        .mqtt
        .publish_json(
            "domos/device/es3c28p-01/command",
            &json!({ "action": "sync_wallpapers", "new_id": wp.id, "new_url": wp.url }),
        )
        .await;

    (StatusCode::CREATED, Json(ApiResponse::ok(wp)))
}

fn row_to_wallpaper(row: &sqlx::sqlite::SqliteRow) -> Wallpaper {
    Wallpaper {
        id: row.get("id"),
        name: row.get("name"),
        url: row.get("url"),
        thumbnail_url: row.get("thumbnail_url"),
        width: row.get("width"),
        height: row.get("height"),
        size_bytes: row.get("size_bytes"),
        created_at: row.get("created_at"),
    }
}

pub async fn list_wallpapers(State(state): State<AppState>) -> impl IntoResponse {
    match sqlx::query("SELECT * FROM wallpapers ORDER BY created_at DESC")
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => {
            let list: Vec<Wallpaper> = rows.iter().map(row_to_wallpaper).collect();
            (StatusCode::OK, Json(ApiResponse::ok(list)))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("failed to list wallpapers: {e}"))),
        ),
    }
}

pub async fn get_wallpaper(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match sqlx::query("SELECT * FROM wallpapers WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => (StatusCode::OK, Json(ApiResponse::ok(row_to_wallpaper(&row)))),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::err("wallpaper not found")),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("db error: {e}"))),
        ),
    }
}

pub async fn wallpapers_slideshow(State(state): State<AppState>) -> impl IntoResponse {
    let origin = state.config.public_origin();
    match sqlx::query("SELECT url FROM wallpapers ORDER BY created_at DESC")
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => {
            let urls: Vec<String> = rows
                .iter()
                .map(|r| {
                    let u: String = r.get("url");
                    normalize_url(&origin, &u)
                })
                .collect();
            let slideshow = WallpaperSlideshow {
                count: urls.len(),
                wallpapers: urls,
            };
            (StatusCode::OK, Json(ApiResponse::ok(slideshow)))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("failed to fetch slideshow: {e}"))),
        ),
    }
}

pub async fn delete_wallpaper(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if let Ok(Some(row)) = sqlx::query("SELECT * FROM wallpapers WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.db)
        .await
    {
        let wp = row_to_wallpaper(&row);
        let dir = state.config.upload_dir.join("wallpapers");
        let _ = fs::remove_file(dir.join(format!("bg_{}.jpg", wp.id))).await;
        let _ = fs::remove_file(dir.join(format!("thumb_{}.jpg", wp.id))).await;
        let _ = sqlx::query("DELETE FROM wallpapers WHERE id = ?")
            .bind(&wp.id)
            .execute(&state.db)
            .await;

        state
            .mqtt
            .publish_json(
                "domos/device/es3c28p-01/command",
                &json!({ "action": "sync_wallpapers", "deleted_id": wp.id, "deleted_url": wp.url }),
            )
            .await;
    }
    (StatusCode::OK, Json(ApiResponse::ok(json!({ "deleted": true }))))
}

// ── Devices, Themes & OTA ────────────────────────────────────────────────

pub async fn list_devices(
    _auth: AuthUser,
    State(state): State<AppState>,
) -> impl IntoResponse {
    match sqlx::query("SELECT * FROM devices ORDER BY last_seen DESC")
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => {
            let list: Vec<Device> = rows
                .iter()
                .map(|r| Device {
                    id: r.get("id"),
                    name: r.get("name"),
                    mac: r.get("mac"),
                    ip: r.get("ip"),
                    firmware: r.get("firmware"),
                    theme_id: r.get("theme_id"),
                    online: r.get::<i64, _>("online") != 0,
                    last_seen: r.get("last_seen"),
                    rssi: r.get("rssi"),
                    storage_used: r.get("storage_used"),
                    storage_total: r.get("storage_total"),
                })
                .collect();
            (StatusCode::OK, Json(ApiResponse::ok(list)))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("db error: {e}"))),
        ),
    }
}

pub async fn list_themes(
    _auth: AuthUser,
    State(state): State<AppState>,
) -> impl IntoResponse {
    match sqlx::query("SELECT * FROM themes")
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => {
            let list: Vec<Theme> = rows
                .iter()
                .map(|r| Theme {
                    id: r.get("id"),
                    name: r.get("name"),
                    primary_color: r.get("primary_color"),
                    bg_color: r.get("bg_color"),
                    font: r.get("font"),
                    clock_style: r.get("clock_style"),
                })
                .collect();
            (StatusCode::OK, Json(ApiResponse::ok(list)))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("db error: {e}"))),
        ),
    }
}

pub async fn latest_firmware(State(state): State<AppState>) -> impl IntoResponse {
    match sqlx::query("SELECT * FROM firmware_versions ORDER BY created_at DESC LIMIT 1")
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(r)) => {
            let fw = FirmwareVersion {
                id: r.get("id"),
                version: r.get("version"),
                notes: r.get("notes"),
                url: r.get("url"),
                size: r.get("size"),
                created_at: r.get("created_at"),
            };
            (StatusCode::OK, Json(ApiResponse::ok(fw)))
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::err("no firmware published")),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(format!("db error: {e}"))),
        ),
    }
}

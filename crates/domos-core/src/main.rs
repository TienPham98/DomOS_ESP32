mod auth;
mod config;
mod db;
mod handlers;
mod media;
mod mqtt;
mod ws;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use axum::Router;
use config::CoreConfig;
use handlers::AppState;
use mqtt::MqttPublisher;
use std::net::SocketAddr;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;
use ws::WsHub;

pub fn build_router(state: AppState) -> Router {
    let upload_dir = state.config.upload_dir.clone();
    let ws_hub = state.ws.clone();

    Router::new()
        .route("/", get(handlers::root))
        .route("/healthz", get(handlers::healthz))
        .route("/ws", get(ws::ws_handler).with_state(ws_hub))
        // Auth
        .route("/api/auth/register", post(handlers::register))
        .route("/api/auth/login", post(handlers::login))
        .route("/api/auth/me", get(handlers::me))
        // Firmware discovery
        .route("/api/firmware/latest", get(handlers::latest_firmware))
        // Wallpapers
        .route("/api/wallpapers", get(handlers::list_wallpapers))
        .route("/api/wallpapers/slideshow", get(handlers::wallpapers_slideshow))
        .route("/api/wallpaper", post(handlers::upload_wallpaper))
        .route(
            "/api/wallpaper/{id}",
            get(handlers::get_wallpaper).delete(handlers::delete_wallpaper),
        )
        // My Photos (GIF + Static Image)
        .route("/api/photos", get(handlers::list_photos))
        .route("/api/photos/slideshow", get(handlers::photos_slideshow))
        .route("/api/photo", post(handlers::upload_photo))
        .route(
            "/api/photo/{id}",
            get(handlers::get_photo).delete(handlers::delete_photo),
        )
        // Protected devices & themes
        .route("/api/devices", get(handlers::list_devices))
        .route("/api/themes", get(handlers::list_themes))
        .nest_service("/uploads", ServeDir::new(upload_dir))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "domos_core=info,tower_http=info".into()),
        )
        .init();

    let cfg = CoreConfig::load();
    tokio::fs::create_dir_all(&cfg.upload_dir).await?;
    let pool = db::connect_and_migrate(&cfg.database_url).await?;
    let publisher = MqttPublisher::connect(&cfg);
    let hub = WsHub::new();

    let addr = SocketAddr::from(([0, 0, 0, 0], cfg.app_port));
    let app = build_router(AppState {
        config: cfg.clone(),
        db: pool,
        mqtt: publisher,
        ws: hub,
    });

    tracing::info!("DomOS Core (Rust) listening on http://{addr} (env={})", cfg.app_env);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn make_test_gif(w: u16, h: u16, frames: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let palette = [0, 0, 0, 255, 0, 0, 0, 255, 0];
        {
            let mut enc = gif::Encoder::new(&mut out, w, h, &palette).unwrap();
            enc.set_repeat(gif::Repeat::Infinite).unwrap();
            for i in 0..frames {
                let mut f = gif::Frame::default();
                f.width = w;
                f.height = h;
                f.delay = 10;
                f.buffer = std::borrow::Cow::Owned(vec![((i % 2) + 1) as u8; (w as usize) * (h as usize)]);
                enc.write_frame(&f).unwrap();
            }
        }
        out
    }

    #[test]
    fn gif_optimizer_resizes_oversized_animation_and_preserves_frames() {
        let raw = make_test_gif(640, 480, 3);
        let (opt, w, h) = media::optimize_animated_gif(&raw).unwrap();
        assert!(w <= 320 && h <= 240);
        let mut dec = gif::DecodeOptions::new().read_info(std::io::Cursor::new(&opt)).unwrap();
        let mut count = 0;
        while dec.read_next_frame().unwrap().is_some() {
            count += 1;
        }
        assert_eq!(count, 3);
    }

    #[tokio::test]
    async fn photos_slideshow_returns_10s_interval() {
        let tmp = tempfile::tempdir().unwrap();
        let pool = db::connect_and_migrate("sqlite::memory:").await.unwrap();
        let cfg = CoreConfig {
            app_port: 8081,
            app_env: "test".into(),
            database_url: "sqlite::memory:".into(),
            upload_dir: tmp.path().to_path_buf(),
            public_base_url: "https://api.example".into(),
            jwt_secret: "secret".into(),
            jwt_expiry_hours: 24,
            mqtt_broker: String::new(),
            mqtt_client_id: "test".into(),
            mqtt_username: String::new(),
            mqtt_password: String::new(),
        };
        let app = build_router(AppState {
            config: cfg,
            db: pool,
            mqtt: MqttPublisher::connect(&CoreConfig::load()),
            ws: WsHub::new(),
        });

        let res = app
            .oneshot(
                Request::builder()
                    .uri("/api/photos/slideshow")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = res.into_body().collect().await.unwrap().to_bytes();
        let val: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(val["data"]["interval_sec"], 10);
        assert_eq!(val["data"]["count"], 0);
    }
}

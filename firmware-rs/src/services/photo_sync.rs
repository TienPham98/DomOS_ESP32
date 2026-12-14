//! HTTPS/HTTP photo library sync client for My Photos (GIF + JPEG).
//! Downloads photos from `{AI_HTTP_BASE}/api/photos/slideshow` directly into PSRAM cache.

use domos_protocol::{ApiResponse, PhotoSlideshow, WallpaperSlideshow};
use esp_idf_svc::http::client::{Configuration as HttpConfig, EspHttpConnection};
use esp_idf_svc::http::Method;

pub const DEFAULT_AI_HTTP_BASE: &str = match option_env!("DOMOS_AI_HTTP_BASE") {
    Some(v) => v,
    None => "https://http--voice-gateway--p9jnzbcl7m6p.code.run",
};

const MAX_PHOTO_BYTES: usize = 2 * 1024 * 1024;
const MAX_PHOTOS: usize = 10;

#[derive(Debug, Clone)]
pub struct CachedPhoto {
    pub url: String,
    pub is_gif: bool,
    pub bytes: Vec<u8>,
}

pub fn http_get_bytes(url: &str) -> anyhow::Result<Vec<u8>> {
    let cfg = HttpConfig {
        timeout: Some(std::time::Duration::from_secs(15)),
        crt_bundle_attach: Some(esp_idf_sys::esp_crt_bundle_attach),
        buffer_size: Some(2048),
        buffer_size_tx: Some(1024),
        ..Default::default()
    };
    let mut conn = EspHttpConnection::new(&cfg)?;
    conn.initiate_request(Method::Get, url, &[])?;
    conn.initiate_response()?;
    let status = conn.status();
    if !(200..300).contains(&status) {
        anyhow::bail!("HTTP {status} for {url}");
    }

    let mut out = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        let n = conn.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        if out.len() + n > MAX_PHOTO_BYTES {
            anyhow::bail!("file exceeds 2MB limit: {url}");
        }
        out.extend_from_slice(&chunk[..n]);
    }
    Ok(out)
}

pub fn sync_photos_from_gateway() -> anyhow::Result<Vec<CachedPhoto>> {
    let list_url = format!("{}/api/photos/slideshow", DEFAULT_AI_HTTP_BASE.trim_end_matches('/'));
    log::info!("Syncing My Photos from {list_url}");
    let body = http_get_bytes(&list_url)?;
    let env: ApiResponse<PhotoSlideshow> = serde_json::from_slice(&body)?;
    let urls = env.data.map(|d| d.photos).unwrap_or_default();

    let mut results = Vec::new();
    for url in urls.into_iter().take(MAX_PHOTOS) {
        match http_get_bytes(&url) {
            Ok(bytes) if !bytes.is_empty() => {
                let is_gif = url.to_ascii_lowercase().contains(".gif")
                    || (bytes.len() >= 6 && (&bytes[..6] == b"GIF89a" || &bytes[..6] == b"GIF87a"));
                log::info!("Downloaded photo ({} KB, gif={}): {}", bytes.len() / 1024, is_gif, url);
                results.push(CachedPhoto { url, is_gif, bytes });
            }
            Ok(_) => log::warn!("Skipping empty photo: {url}"),
            Err(e) => log::warn!("Failed downloading {url}: {e}"),
        }
    }
    Ok(results)
}

pub fn sync_wallpapers_from_gateway() -> anyhow::Result<Vec<CachedPhoto>> {
    let list_url = format!(
        "{}/api/wallpapers/slideshow",
        DEFAULT_AI_HTTP_BASE.trim_end_matches('/')
    );
    log::info!("Syncing Wallpapers from {list_url}");
    let body = http_get_bytes(&list_url)?;
    let env: ApiResponse<WallpaperSlideshow> = serde_json::from_slice(&body)?;
    let urls = env.data.map(|d| d.wallpapers).unwrap_or_default();

    let mut results = Vec::new();
    for url in urls.into_iter().take(MAX_PHOTOS) {
        if let Ok(bytes) = http_get_bytes(&url) {
            if !bytes.is_empty() {
                results.push(CachedPhoto {
                    url,
                    is_gif: false,
                    bytes,
                });
            }
        }
    }
    Ok(results)
}

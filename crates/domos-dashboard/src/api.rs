use domos_protocol::{
    ApiResponse, BoardSettings, BoardStatus, ClockAppearance, ClockMode, ClockStyle,
    MediaCommandAction, Photo, PhotoCommand, Wallpaper, WallpaperCommand,
};
use gloo_net::http::Request;
use web_sys::FormData;

pub async fn fetch_photos() -> Result<Vec<Photo>, String> {
    let resp = Request::get("/api/photos")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let env: ApiResponse<Vec<Photo>> = resp.json().await.map_err(|e| e.to_string())?;
    Ok(env.data.unwrap_or_default())
}

pub async fn upload_photo(file: &web_sys::File) -> Result<(), String> {
    let form = FormData::new().map_err(|_| "FormData unavailable".to_string())?;
    form.append_with_blob_and_filename("file", file, &file.name())
        .map_err(|_| "Failed to append file".to_string())?;
    let resp = Request::post("/api/photos")
        .body(form)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("Upload failed ({})", resp.status()));
    }
    Ok(())
}

pub async fn delete_photo(id: &str) -> Result<(), String> {
    let resp = Request::delete(&format!("/api/photos?id={id}"))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("Delete failed ({})", resp.status()));
    }
    Ok(())
}

pub async fn sync_photos_to_board() -> Result<(), String> {
    let payload = PhotoCommand {
        device_id: None,
        action: MediaCommandAction::Sync,
        photo_id: None,
    };
    let resp = Request::post("/api/device/photo")
        .json(&payload)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("Board sync failed ({})", resp.status()));
    }
    Ok(())
}

pub async fn set_board_photo(photo_id: &str) -> Result<(), String> {
    let payload = PhotoCommand {
        device_id: None,
        action: MediaCommandAction::Set,
        photo_id: Some(photo_id.to_string()),
    };
    let resp = Request::post("/api/device/photo")
        .json(&payload)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("Push photo failed ({})", resp.status()));
    }
    Ok(())
}

pub async fn fetch_wallpapers() -> Result<Vec<Wallpaper>, String> {
    let resp = Request::get("/api/wallpapers")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let env: ApiResponse<Vec<Wallpaper>> = resp.json().await.map_err(|e| e.to_string())?;
    Ok(env.data.unwrap_or_default())
}

pub async fn set_board_wallpaper(wallpaper_id: &str) -> Result<(), String> {
    let payload = WallpaperCommand {
        device_id: None,
        action: MediaCommandAction::Set,
        wallpaper_id: Some(wallpaper_id.to_string()),
    };
    let resp = Request::post("/api/device/wallpaper")
        .json(&payload)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("Push wallpaper failed ({})", resp.status()));
    }
    Ok(())
}

pub async fn fetch_board_status() -> Result<BoardStatus, String> {
    let resp = Request::get("/api/device/status")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    resp.json().await.map_err(|e| e.to_string())
}

pub async fn update_clock(style: ClockStyle, color: String, mode: ClockMode) -> Result<(), String> {
    let payload = ClockAppearance {
        device_id: None,
        style,
        color,
        mode,
    };
    let resp = Request::post("/api/device/clock")
        .json(&payload)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("Clock update failed ({})", resp.status()));
    }
    Ok(())
}

pub async fn update_settings(volume: Option<u8>, brightness: Option<u8>) -> Result<(), String> {
    let payload = BoardSettings {
        device_id: None,
        volume,
        brightness,
    };
    let resp = Request::post("/api/device/settings")
        .json(&payload)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("Settings update failed ({})", resp.status()));
    }
    Ok(())
}

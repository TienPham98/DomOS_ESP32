mod apps;
mod board;
mod services;

use apps::AppManager;
use services::assistant::AssistantService;
use std::time::Duration;

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    log::info!("DomOS Firmware (Rust) booting on ES3C28P (ESP32-S3)...");

    let mut app_manager = AppManager::new();
    let mut assistant = AssistantService::new();
    assistant.set_state(domos_protocol::SessionState::Idle);

    log::info!(
        "Default boot app active: {}",
        app_manager.current().as_str()
    );

    // Main UI / Photo rotation loop (hardware display & Wi-Fi drivers attach here).
    loop {
        if app_manager.current() == domos_protocol::AppId::MyPhotos {
            let _ = app_manager.my_photos.tick_auto_rotate();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

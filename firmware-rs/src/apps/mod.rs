pub mod my_photos;
pub mod ui;

use domos_protocol::AppId;
use my_photos::MyPhotosApp;

pub struct AppManager {
    current: AppId,
    pub my_photos: MyPhotosApp,
}

impl AppManager {
    pub fn new() -> Self {
        Self {
            // Default boot app is My Photos (as requested by user).
            current: AppId::MyPhotos,
            my_photos: MyPhotosApp::new(),
        }
    }

    pub fn current(&self) -> AppId {
        self.current
    }

    pub fn launch(&mut self, app: AppId) {
        log::info!("Launching app: {}", app.as_str());
        self.current = app;
        if app == AppId::MyPhotos {
            self.my_photos.rescan();
        }
    }
}

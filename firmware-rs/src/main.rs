mod apps;
mod board;
mod services;

use apps::my_photos::{MyPhotosApp, AUTO_ROTATE_INTERVAL};
use apps::ui::{
    render_assistant, render_clock, render_launcher, render_my_photos_empty, render_settings,
    render_smart_home, render_tracking, render_wallpaper_empty, render_wifi_setup, touch_clock,
    touch_launcher, touch_my_photos_empty, touch_settings, touch_simple_app, touch_smart_home,
    touch_wifi_setup, UiAction, UiContext, WifiSetupUi, WifiView,
};
use board::display::{BoardDisplay, FramebufferCanvas};
use board::es8311::Es8311;
use board::ft6336::{probe_ft6336, TouchEvent, TouchTracker};
use domos_protocol::AppId;
use esp_idf_hal::gpio::PinDriver;
use esp_idf_hal::i2c::{I2cConfig, I2cDriver};
use esp_idf_hal::peripherals::Peripherals;
use esp_idf_hal::units::FromValueType;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use services::flash_cache::{load_cache, save_cache};
use services::photo_sync::{
    http_get_bytes, sync_photos_incremental, sync_wallpapers_incremental, CachedPhoto,
};
use services::wifi::WifiManager;
use services::ws_voice::{connect_voice_ws, DeviceCommand};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    log::info!("DomOS Firmware (Rust) booting on ES3C28P (ESP32-S3)...");
    let boot_time = Instant::now();

    let peripherals = Peripherals::take()?;
    let sysloop = EspSystemEventLoop::take()?;
    let nvs = EspDefaultNvsPartition::take()?;

    // 1. Mute speaker PA (GPIO1 is active-LOW: HIGH = muted)
    let mut pa_pin = PinDriver::output(peripherals.pins.gpio1)?;
    pa_pin.set_high()?;

    // 2. Initialize ILI9341 320x240 SPI2 display + GPIO45 backlight
    let mut display = BoardDisplay::init(
        peripherals.spi2,
        peripherals.pins.gpio12,
        peripherals.pins.gpio11,
        peripherals.pins.gpio13,
        peripherals.pins.gpio10,
        peripherals.pins.gpio46,
        peripherals.pins.gpio45,
    )?;
    display.draw_status_card("DomOS (Rust)", "Loading cached photos...");

    // 3. Hardware reset FT6336G touch controller (GPIO18 LOW 10ms -> HIGH 50ms)
    let mut touch_rst = PinDriver::output(peripherals.pins.gpio18)?;
    touch_rst.set_low()?;
    std::thread::sleep(Duration::from_millis(10));
    touch_rst.set_high()?;
    std::thread::sleep(Duration::from_millis(50));

    // 4. Initialize I2C0 (SDA=16, SCL=15 @ 400kHz, internal pullups enabled) for FT6336G + ES8311
    let i2c_cfg = I2cConfig::new()
        .baudrate(400u32.kHz().into())
        .sda_enable_pullup(true)
        .scl_enable_pullup(true);
    let mut i2c = I2cDriver::new(
        peripherals.i2c0,
        peripherals.pins.gpio16,
        peripherals.pins.gpio15,
        &i2c_cfg,
    )?;
    match probe_ft6336(&mut i2c) {
        Some((chip, vendor)) => {
            log::info!("FT6336G touch ready (chip=0x{chip:02X}, vendor=0x{vendor:02X})")
        }
        None => log::warn!("FT6336G probe failed on I2C0 0x38 — check wiring/reset"),
    }
    let mut codec = Es8311::new();
    if let Err(e) = codec.init(&mut i2c) {
        log::warn!("ES8311 init warning: {e}");
    }

    // 5. Load cached photos & wallpapers from internal 5 MB Flash IMMEDIATELY (<50ms)
    let (mut photos, mut wallpapers) = load_cache();

    // 6. Start Wi-Fi Station asynchronously (returns in ~5ms so cached GIFs play INSTANTLY!)
    if photos.is_empty() {
        display.draw_status_card("DomOS (Rust)", "Connecting Wi-Fi...");
    }
    let mut wifi = WifiManager::new(peripherals.modem, sysloop, nvs)?;
    wifi.start_connect_saved();

    let (cmd_tx, cmd_rx) = mpsc::channel::<DeviceCommand>();
    let (bg_tx, bg_rx) = mpsc::channel::<(Vec<CachedPhoto>, Vec<CachedPhoto>)>();
    let mut ws_client = None;
    let mut bg_sync_started = false;

    // Default boot app is My Photos (as requested by user).
    let mut current_app = AppId::MyPhotos;
    let mut wifi_ui = WifiSetupUi::new();
    let mut canvas = FramebufferCanvas::new();
    let mut touch = TouchTracker::new();
    let mut active_photo_idx: usize = 0;
    let mut active_wp_idx: usize = 0;
    let mut auto_rotate = true;
    let mut volume: u8 = 80;
    let mut smart_states = [false; 4];
    let mut ui_dirty = true;
    let mut photo_just_changed = true;
    let mut last_switch = Instant::now();
    let mut last_clock_tick = Instant::now();

    loop {
        let wifi_ok = wifi.poll_connected();

        // Once async Wi-Fi connects, launch one-time background cloud diff sync without blocking GIFs!
        if wifi_ok && !bg_sync_started {
            bg_sync_started = true;
            ws_client = connect_voice_ws(cmd_tx.clone()).ok();
            let cur_p = photos.clone();
            let cur_w = wallpapers.clone();
            let tx = bg_tx.clone();
            let _ = std::thread::Builder::new()
                .name("cloud_sync".into())
                .stack_size(12288)
                .spawn(move || {
                    let mut dirty = false;
                    let final_p = match sync_photos_incremental(&cur_p) {
                        Ok(Some(v)) => {
                            dirty = true;
                            v
                        }
                        _ => cur_p,
                    };
                    let final_w = match sync_wallpapers_incremental(&cur_w) {
                        Ok(Some(v)) => {
                            dirty = true;
                            v
                        }
                        _ => cur_w,
                    };
                    if dirty {
                        save_cache(&final_p, &final_w);
                        let _ = tx.send((final_p, final_w));
                    }
                });
        }

        // Apply updated photos/wallpapers from background sync thread seamlessly
        while let Ok((new_p, new_w)) = bg_rx.try_recv() {
            photos = new_p;
            wallpapers = new_w;
            if active_photo_idx >= photos.len() {
                active_photo_idx = 0;
            }
            photo_just_changed = true;
            ui_dirty = true;
        }

        // Process incoming MCP / Voice Gateway commands
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                DeviceCommand::SyncPhotos => {
                    if let Ok(Some(new_p)) = sync_photos_incremental(&photos) {
                        photos = new_p;
                        active_photo_idx = 0;
                        photo_just_changed = true;
                        last_switch = Instant::now();
                        save_cache(&photos, &wallpapers);
                    }
                    ui_dirty = true;
                }
                DeviceCommand::SetPhoto { url } => {
                    if let Ok(bytes) = http_get_bytes(&url) {
                        let is_gif = url.to_ascii_lowercase().contains(".gif")
                            || (bytes.len() >= 6 && &bytes[..6] == b"GIF89a");
                        photos.insert(0, CachedPhoto { url, is_gif, bytes });
                        active_photo_idx = 0;
                        photo_just_changed = true;
                        last_switch = Instant::now();
                        save_cache(&photos, &wallpapers);
                        current_app = AppId::MyPhotos;
                        ui_dirty = true;
                    }
                }
                DeviceCommand::LaunchApp(app) => {
                    log::info!("MCP LaunchApp: {}", app.as_str());
                    current_app = app;
                    if app == AppId::MyPhotos {
                        photo_just_changed = true;
                    }
                    ui_dirty = true;
                }
            }
        }

        // Fullscreen My Photos player when photos are available
        if current_app == AppId::MyPhotos && !photos.is_empty() {
            if active_photo_idx >= photos.len() {
                active_photo_idx = 0;
            }
            let current = &photos[active_photo_idx];
            if current.is_gif {
                let mut interrupted = false;
                let clear_first = photo_just_changed;
                photo_just_changed = false;
                let res = MyPhotosApp::play_gif_once(
                    &current.bytes,
                    &mut canvas.pixels,
                    clear_first,
                    |fb, dirty, delay_ms, frame_start| {
                        display.blit_region(fb, dirty.x, dirty.y, dirty.w, dirty.h);
                        let frame_deadline = frame_start + Duration::from_millis(delay_ms);

                        // Always poll touch at least once per frame, then wait out remaining frame budget
                        loop {
                            if let Some(ev) = touch.poll(&mut i2c) {
                                match ev {
                                    TouchEvent::SwipeUp { .. } => {
                                        current_app = AppId::Launcher;
                                        ui_dirty = true;
                                        interrupted = true;
                                        return false;
                                    }
                                    TouchEvent::SwipeLeft { .. } if photos.len() > 1 => {
                                        active_photo_idx = (active_photo_idx + 1) % photos.len();
                                        photo_just_changed = true;
                                        last_switch = Instant::now();
                                        interrupted = true;
                                        return false;
                                    }
                                    TouchEvent::SwipeRight { .. } if photos.len() > 1 => {
                                        active_photo_idx =
                                            (active_photo_idx + photos.len() - 1) % photos.len();
                                        photo_just_changed = true;
                                        last_switch = Instant::now();
                                        interrupted = true;
                                        return false;
                                    }
                                    TouchEvent::SwipeDown { .. } => {
                                        auto_rotate = !auto_rotate;
                                        log::info!("My Photos auto-rotate: {auto_rotate}");
                                    }
                                    TouchEvent::Tap { x, y } => {
                                        if (x < 90 && y > 175)
                                            || (x >= 90 && x <= 230 && y >= 65 && y <= 175)
                                        {
                                            current_app = AppId::Launcher;
                                            ui_dirty = true;
                                            interrupted = true;
                                            return false;
                                        } else if x > 235 && y < 60 {
                                            auto_rotate = !auto_rotate;
                                        } else if x < 90 && photos.len() > 1 {
                                            active_photo_idx =
                                                (active_photo_idx + photos.len() - 1) % photos.len();
                                            photo_just_changed = true;
                                            last_switch = Instant::now();
                                            interrupted = true;
                                            return false;
                                        } else if x > 230 && photos.len() > 1 {
                                            active_photo_idx = (active_photo_idx + 1) % photos.len();
                                            photo_just_changed = true;
                                            last_switch = Instant::now();
                                            interrupted = true;
                                            return false;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            if auto_rotate
                                && photos.len() > 1
                                && last_switch.elapsed() >= AUTO_ROTATE_INTERVAL
                            {
                                active_photo_idx = (active_photo_idx + 1) % photos.len();
                                photo_just_changed = true;
                                last_switch = Instant::now();
                                interrupted = true;
                                return false;
                            }
                            let now = Instant::now();
                            if now >= frame_deadline {
                                std::thread::sleep(Duration::from_millis(1));
                                break;
                            }
                            let rem = frame_deadline.duration_since(now);
                            std::thread::sleep(rem.min(Duration::from_millis(10)));
                        }
                        true
                    },
                );
                match res {
                    Ok(0) | Err(_) => {
                        log::warn!("Skipping unreadable GIF slot #{active_photo_idx}");
                        if photos.len() > 1 {
                            active_photo_idx = (active_photo_idx + 1) % photos.len();
                            photo_just_changed = true;
                            last_switch = Instant::now();
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    Ok(_) => {
                        if !interrupted
                            && auto_rotate
                            && photos.len() > 1
                            && last_switch.elapsed() >= AUTO_ROTATE_INTERVAL
                        {
                            active_photo_idx = (active_photo_idx + 1) % photos.len();
                            photo_just_changed = true;
                            last_switch = Instant::now();
                        }
                    }
                }
            } else {
                if photo_just_changed {
                    photo_just_changed = false;
                    if MyPhotosApp::decode_jpeg_rgb565(&current.bytes, &mut canvas.pixels).is_ok() {
                        display.blit_rgb565(&canvas.pixels);
                    }
                }
                let wait_until = Instant::now() + Duration::from_millis(250);
                while Instant::now() < wait_until {
                    if let Some(ev) = touch.poll(&mut i2c) {
                        match ev {
                            TouchEvent::SwipeUp { .. } => {
                                current_app = AppId::Launcher;
                                ui_dirty = true;
                                break;
                            }
                            TouchEvent::SwipeLeft { .. } if photos.len() > 1 => {
                                active_photo_idx = (active_photo_idx + 1) % photos.len();
                                photo_just_changed = true;
                                last_switch = Instant::now();
                                break;
                            }
                            TouchEvent::SwipeRight { .. } if photos.len() > 1 => {
                                active_photo_idx =
                                    (active_photo_idx + photos.len() - 1) % photos.len();
                                photo_just_changed = true;
                                last_switch = Instant::now();
                                break;
                            }
                            TouchEvent::SwipeDown { .. } => {
                                auto_rotate = !auto_rotate;
                            }
                            TouchEvent::Tap { x, y } => {
                                if (x < 90 && y > 175)
                                    || (x >= 90 && x <= 230 && y >= 65 && y <= 175)
                                {
                                    current_app = AppId::Launcher;
                                    ui_dirty = true;
                                    break;
                                } else if x > 235 && y < 60 {
                                    auto_rotate = !auto_rotate;
                                } else if x < 90 && photos.len() > 1 {
                                    active_photo_idx =
                                        (active_photo_idx + photos.len() - 1) % photos.len();
                                    photo_just_changed = true;
                                    last_switch = Instant::now();
                                    break;
                                } else if x > 230 && photos.len() > 1 {
                                    active_photo_idx = (active_photo_idx + 1) % photos.len();
                                    photo_just_changed = true;
                                    last_switch = Instant::now();
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                if current_app == AppId::MyPhotos
                    && auto_rotate
                    && photos.len() > 1
                    && last_switch.elapsed() >= AUTO_ROTATE_INTERVAL
                {
                    active_photo_idx = (active_photo_idx + 1) % photos.len();
                    photo_just_changed = true;
                    last_switch = Instant::now();
                }
            }
            continue;
        }

        // Fullscreen Wallpaper viewer when wallpapers are cached
        if current_app == AppId::Wallpaper && !wallpapers.is_empty() {
            if ui_dirty {
                if active_wp_idx >= wallpapers.len() {
                    active_wp_idx = 0;
                }
                if MyPhotosApp::decode_jpeg_rgb565(
                    &wallpapers[active_wp_idx].bytes,
                    &mut canvas.pixels,
                )
                .is_ok()
                {
                    display.blit_rgb565(&canvas.pixels);
                }
                ui_dirty = false;
            }
            if let Some(ev) = touch.poll(&mut i2c) {
                match ev {
                    TouchEvent::SwipeUp { .. } => {
                        current_app = AppId::Launcher;
                        ui_dirty = true;
                    }
                    TouchEvent::SwipeLeft { .. } if wallpapers.len() > 1 => {
                        active_wp_idx = (active_wp_idx + 1) % wallpapers.len();
                        ui_dirty = true;
                    }
                    TouchEvent::SwipeRight { .. } if wallpapers.len() > 1 => {
                        active_wp_idx = (active_wp_idx + wallpapers.len() - 1) % wallpapers.len();
                        ui_dirty = true;
                    }
                    TouchEvent::Tap { x, .. } => {
                        if x < 85 && wallpapers.len() > 1 {
                            active_wp_idx =
                                (active_wp_idx + wallpapers.len() - 1) % wallpapers.len();
                            ui_dirty = true;
                        } else if x > 235 && wallpapers.len() > 1 {
                            active_wp_idx = (active_wp_idx + 1) % wallpapers.len();
                            ui_dirty = true;
                        } else {
                            current_app = AppId::Launcher;
                            ui_dirty = true;
                        }
                    }
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(15));
            continue;
        }

        // Clock 1-second redraw tick
        if current_app == AppId::Clock && last_clock_tick.elapsed() >= Duration::from_secs(1) {
            last_clock_tick = Instant::now();
            ui_dirty = true;
        }

        // Render active UI screen
        if ui_dirty {
            let ctx = UiContext {
                wifi_connected: wifi_ok,
                wifi_ssid: wifi.ssid(),
                wifi_ip: wifi.ip(),
                ws_connected: ws_client.is_some(),
                photo_count: photos.len(),
                wallpaper_count: wallpapers.len(),
                auto_rotate,
                volume,
                uptime_secs: boot_time.elapsed().as_secs(),
                smart_states,
            };
            match current_app {
                AppId::Launcher => render_launcher(&mut canvas, &ctx),
                AppId::MyPhotos => render_my_photos_empty(&mut canvas, &ctx),
                AppId::WifiSetup => render_wifi_setup(&mut canvas, &wifi_ui, &ctx),
                AppId::Clock => render_clock(&mut canvas, &ctx),
                AppId::Settings => render_settings(&mut canvas, &ctx),
                AppId::SmartHome => render_smart_home(&mut canvas, &ctx),
                AppId::Assistant => render_assistant(&mut canvas, &ctx),
                AppId::TrackingStatus => render_tracking(&mut canvas, &ctx),
                AppId::Wallpaper => render_wallpaper_empty(&mut canvas, &ctx),
                _ => render_launcher(&mut canvas, &ctx),
            }
            display.blit_rgb565(&canvas.pixels);
            ui_dirty = false;
        }

        // Poll FT6336G gestures (SwipeUp / SwipeLeft / SwipeRight / Tap)
        if let Some(ev) = touch.poll(&mut i2c) {
            let action = match ev {
                TouchEvent::SwipeUp { .. } => {
                    if current_app == AppId::Launcher {
                        UiAction::Launch(AppId::MyPhotos)
                    } else {
                        UiAction::Launch(AppId::Launcher)
                    }
                }
                TouchEvent::SwipeLeft { .. } if current_app == AppId::WifiSetup => {
                    if matches!(wifi_ui.view, WifiView::List)
                        && (wifi_ui.page + 1) * 5 < wifi_ui.aps.len()
                    {
                        wifi_ui.page += 1;
                        UiAction::Redraw
                    } else {
                        UiAction::None
                    }
                }
                TouchEvent::SwipeRight { .. } if current_app == AppId::WifiSetup => {
                    match wifi_ui.view {
                        WifiView::Password => {
                            wifi_ui.view = WifiView::List;
                            UiAction::Redraw
                        }
                        WifiView::List => {
                            if wifi_ui.page > 0 {
                                wifi_ui.page -= 1;
                                UiAction::Redraw
                            } else {
                                UiAction::Launch(AppId::Launcher)
                            }
                        }
                    }
                }
                TouchEvent::SwipeRight { start_x, .. }
                    if current_app != AppId::Launcher && start_x < 70 =>
                {
                    UiAction::Launch(AppId::Launcher)
                }
                TouchEvent::Tap { x, y } => match current_app {
                    AppId::Launcher => touch_launcher(x, y),
                    AppId::MyPhotos => touch_my_photos_empty(x, y, wifi_ok),
                    AppId::WifiSetup => touch_wifi_setup(x, y, &mut wifi_ui),
                    AppId::Clock => touch_clock(x, y),
                    AppId::Settings => touch_settings(x, y),
                    AppId::SmartHome => touch_smart_home(x, y),
                    AppId::Assistant => touch_simple_app(x, y, false),
                    AppId::TrackingStatus | AppId::Wallpaper => touch_simple_app(x, y, true),
                    _ => UiAction::Launch(AppId::Launcher),
                },
                _ => UiAction::None,
            };

            match action {
                UiAction::None => {}
                UiAction::Redraw => {
                    ui_dirty = true;
                }
                UiAction::Launch(next) => {
                    current_app = next;
                    if next == AppId::MyPhotos {
                        photo_just_changed = true;
                        last_switch = Instant::now();
                    } else if next == AppId::WifiSetup {
                        wifi_ui.view = WifiView::List;
                        if wifi_ui.aps.is_empty() {
                            display.draw_status_card("Wi-Fi Setup", "Scanning networks...");
                            wifi_ui.aps = wifi.scan_networks();
                            wifi_ui.page = 0;
                            wifi_ui.status = format!("Found {} networks", wifi_ui.aps.len());
                        }
                    }
                    ui_dirty = true;
                }
                UiAction::WifiScan => {
                    display.draw_status_card("Wi-Fi Setup", "Scanning nearby APs...");
                    wifi_ui.aps = wifi.scan_networks();
                    wifi_ui.page = 0;
                    wifi_ui.status = format!("Found {} networks", wifi_ui.aps.len());
                    ui_dirty = true;
                }
                UiAction::WifiConnect { ssid, password } => {
                    display.draw_status_card("Connecting Wi-Fi...", &ssid);
                    if wifi.connect_to(&ssid, &password, true) {
                        wifi_ui.view = WifiView::List;
                        wifi_ui.status = format!("Connected: {} ({})", ssid, wifi.ip());
                        ws_client = connect_voice_ws(cmd_tx.clone()).ok();
                        display.draw_status_card("Wi-Fi Connected!", "Syncing to Flash...");
                        let mut dirty = false;
                        if let Ok(Some(new_p)) = sync_photos_incremental(&photos) {
                            photos = new_p;
                            dirty = true;
                        }
                        if let Ok(Some(new_w)) = sync_wallpapers_incremental(&wallpapers) {
                            wallpapers = new_w;
                            dirty = true;
                        }
                        if dirty {
                            save_cache(&photos, &wallpapers);
                        }
                        active_photo_idx = 0;
                        photo_just_changed = true;
                        last_switch = Instant::now();
                        current_app = AppId::MyPhotos;
                    } else {
                        wifi_ui.status = format!("Failed to connect '{}'", ssid);
                        wifi_ui.view = WifiView::List;
                    }
                    ui_dirty = true;
                }
                UiAction::WifiReconnectSaved => {
                    display.draw_status_card("Wi-Fi Setup", "Connecting saved Wi-Fi...");
                    if wifi.connect_saved() {
                        wifi_ui.status = format!("Connected: {} ({})", wifi.ssid(), wifi.ip());
                        ws_client = connect_voice_ws(cmd_tx.clone()).ok();
                        display.draw_status_card("Wi-Fi Connected!", "Syncing to Flash...");
                        let mut dirty = false;
                        if let Ok(Some(new_p)) = sync_photos_incremental(&photos) {
                            photos = new_p;
                            dirty = true;
                        }
                        if let Ok(Some(new_w)) = sync_wallpapers_incremental(&wallpapers) {
                            wallpapers = new_w;
                            dirty = true;
                        }
                        if dirty {
                            save_cache(&photos, &wallpapers);
                        }
                        active_photo_idx = 0;
                        photo_just_changed = true;
                        last_switch = Instant::now();
                        current_app = AppId::MyPhotos;
                    } else {
                        wifi_ui.status = "Saved Wi-Fi failed".to_string();
                    }
                    ui_dirty = true;
                }
                UiAction::SyncCloud => {
                    if wifi.is_connected() {
                        display.draw_status_card("Cloud Sync", "Checking for new GIFs...");
                        let mut dirty = false;
                        if let Ok(Some(new_p)) = sync_photos_incremental(&photos) {
                            photos = new_p;
                            active_photo_idx = 0;
                            last_switch = Instant::now();
                            dirty = true;
                        }
                        if let Ok(Some(new_w)) = sync_wallpapers_incremental(&wallpapers) {
                            wallpapers = new_w;
                            active_wp_idx = 0;
                            dirty = true;
                        }
                        if dirty {
                            save_cache(&photos, &wallpapers);
                            photo_just_changed = true;
                        }
                    } else {
                        current_app = AppId::WifiSetup;
                    }
                    ui_dirty = true;
                }
                UiAction::VolumeDelta(delta) => {
                    volume = (volume as i16 + delta as i16).clamp(0, 100) as u8;
                    let _ = codec.set_volume(&mut i2c, volume);
                    ui_dirty = true;
                }
                UiAction::ToggleSmart(idx) => {
                    if idx < smart_states.len() {
                        smart_states[idx] = !smart_states[idx];
                    }
                    ui_dirty = true;
                }
                UiAction::ToggleAutoRotate => {
                    auto_rotate = !auto_rotate;
                    ui_dirty = true;
                }
            }
        }

        std::thread::sleep(Duration::from_millis(15));
    }
}

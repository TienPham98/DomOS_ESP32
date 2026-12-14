mod apps;
mod board;
mod services;

use apps::my_photos::{MyPhotosApp, AUTO_ROTATE_INTERVAL};
use board::display::BoardDisplay;
use board::es8311::Es8311;
use board::ft6336::read_touch;
use esp_idf_hal::gpio::PinDriver;
use esp_idf_hal::i2c::{I2cConfig, I2cDriver};
use esp_idf_hal::peripherals::Peripherals;
use esp_idf_hal::units::FromValueType;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use services::photo_sync::{http_get_bytes, sync_photos_from_gateway, CachedPhoto};
use services::wifi::connect_wifi;
use services::ws_voice::{connect_voice_ws, DeviceCommand};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    log::info!("DomOS Firmware (Rust) booting on ES3C28P (ESP32-S3)...");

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
    display.draw_status_card("DomOS My Photos (Rust)", "Connecting Wi-Fi...");

    // 3. Initialize I2C0 (SDA=16, SCL=15 @ 400kHz) for FT6336G Touch + ES8311 Audio Codec
    let i2c_cfg = I2cConfig::new().baudrate(400u32.kHz().into());
    let mut i2c = I2cDriver::new(
        peripherals.i2c0,
        peripherals.pins.gpio16,
        peripherals.pins.gpio15,
        &i2c_cfg,
    )?;
    let mut codec = Es8311::new();
    if let Err(e) = codec.init(&mut i2c) {
        log::warn!("ES8311 init warning: {e}");
    }

    // 4. Connect Wi-Fi using saved NVS credentials ("wifi_cfg")
    let _wifi = match connect_wifi(peripherals.modem, sysloop, nvs) {
        Ok(w) => {
            display.draw_status_card("My Photos (Rust)", "Syncing GIFs from Cloud...");
            Some(w)
        }
        Err(e) => {
            log::error!("Wi-Fi failed: {e}");
            display.draw_status_card("Wi-Fi Disconnected", "Check NVS wifi_cfg");
            None
        }
    };

    // 5. Connect Voice Protocol v3 + MCP WebSocket channel
    let (cmd_tx, cmd_rx) = mpsc::channel::<DeviceCommand>();
    let _ws = match connect_voice_ws(cmd_tx) {
        Ok(ws) => Some(ws),
        Err(e) => {
            log::warn!("Voice WS connect failed (continuing offline): {e}");
            None
        }
    };

    // 6. Initial sync of My Photos from Cloud Gateway
    let mut photos: Vec<CachedPhoto> = sync_photos_from_gateway().unwrap_or_default();
    if photos.is_empty() {
        display.draw_status_card("My Photos (Rust)", "Upload GIFs at nhattien.xyz/photos");
    }

    // 320x240 RGB565 framebuffer (153.6 KB, allocated in 8MB Octal PSRAM)
    let mut framebuffer = vec![0u16; 320 * 240];
    let mut active_idx: usize = 0;
    let mut auto_rotate = true;
    let mut last_switch = Instant::now();
    let mut last_touch = Instant::now();

    loop {
        // Handle incoming remote MCP commands (photos.sync / photos.set)
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                DeviceCommand::SyncPhotos => {
                    display.draw_status_card("My Photos", "Syncing library...");
                    if let Ok(new_list) = sync_photos_from_gateway() {
                        photos = new_list;
                        active_idx = 0;
                        last_switch = Instant::now();
                    }
                }
                DeviceCommand::SetPhoto { url } => {
                    if let Ok(bytes) = http_get_bytes(&url) {
                        let is_gif = url.to_ascii_lowercase().contains(".gif")
                            || (bytes.len() >= 6 && &bytes[..6] == b"GIF89a");
                        photos.insert(0, CachedPhoto { url, is_gif, bytes });
                        active_idx = 0;
                        last_switch = Instant::now();
                    }
                }
                DeviceCommand::LaunchApp(app) => {
                    log::info!("MCP LaunchApp requested: {}", app.as_str());
                }
            }
        }

        if photos.is_empty() {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }

        if active_idx >= photos.len() {
            active_idx = 0;
        }

        let current = &photos[active_idx];
        if current.is_gif {
            let mut interrupted = false;
            let _ = MyPhotosApp::play_gif_once(&current.bytes, &mut framebuffer, |fb, delay_ms| {
                display.blit_rgb565(fb);
                let frame_deadline = Instant::now() + Duration::from_millis(delay_ms);
                while Instant::now() < frame_deadline {
                    if cmd_rx.try_recv().is_ok() {
                        interrupted = true;
                        return false;
                    }
                    if last_touch.elapsed() > Duration::from_millis(350) {
                        if let Some(pt) = read_touch(&mut i2c) {
                            last_touch = Instant::now();
                            if pt.x > 240 && pt.y < 60 {
                                auto_rotate = !auto_rotate;
                                log::info!("My Photos auto-rotate: {auto_rotate}");
                            } else if pt.x < 100 && photos.len() > 1 {
                                active_idx = (active_idx + photos.len() - 1) % photos.len();
                                last_switch = Instant::now();
                                interrupted = true;
                                return false;
                            } else if pt.x > 220 && photos.len() > 1 {
                                active_idx = (active_idx + 1) % photos.len();
                                last_switch = Instant::now();
                                interrupted = true;
                                return false;
                            }
                        }
                    }
                    if auto_rotate && photos.len() > 1 && last_switch.elapsed() >= AUTO_ROTATE_INTERVAL {
                        active_idx = (active_idx + 1) % photos.len();
                        last_switch = Instant::now();
                        interrupted = true;
                        return false;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                true
            });
            if !interrupted && auto_rotate && photos.len() > 1 && last_switch.elapsed() >= AUTO_ROTATE_INTERVAL {
                active_idx = (active_idx + 1) % photos.len();
                last_switch = Instant::now();
            }
        } else {
            if MyPhotosApp::decode_jpeg_rgb565(&current.bytes, &mut framebuffer).is_ok() {
                display.blit_rgb565(&framebuffer);
            }
            let wait_until = Instant::now() + Duration::from_millis(250);
            while Instant::now() < wait_until {
                if last_touch.elapsed() > Duration::from_millis(350) {
                    if let Some(pt) = read_touch(&mut i2c) {
                        last_touch = Instant::now();
                        if pt.x > 240 && pt.y < 60 {
                            auto_rotate = !auto_rotate;
                        } else if pt.x < 100 && photos.len() > 1 {
                            active_idx = (active_idx + photos.len() - 1) % photos.len();
                            last_switch = Instant::now();
                            break;
                        } else if pt.x > 220 && photos.len() > 1 {
                            active_idx = (active_idx + 1) % photos.len();
                            last_switch = Instant::now();
                            break;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            if auto_rotate && photos.len() > 1 && last_switch.elapsed() >= AUTO_ROTATE_INTERVAL {
                active_idx = (active_idx + 1) % photos.len();
                last_switch = Instant::now();
            }
        }
    }
}

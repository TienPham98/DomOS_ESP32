//! Pure-Rust My Photos app: plays animated GIFs and static JPEGs from `/littlefs/photos/`
//! with automatic 10-second rotation and zero LVGL dependency.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const MAX_PHOTO_SLOTS: usize = 10;
pub const AUTO_ROTATE_INTERVAL: Duration = Duration::from_secs(10);
pub const PHOTOS_DIR: &str = "/littlefs/photos";

#[derive(Debug, Clone)]
pub struct PhotoSlot {
    pub index: usize,
    pub path: PathBuf,
    pub is_gif: bool,
}

pub struct MyPhotosApp {
    slots: Vec<PhotoSlot>,
    active: usize,
    auto_rotate: bool,
    last_switch: Instant,
}

impl MyPhotosApp {
    pub fn new() -> Self {
        let _ = fs::create_dir_all(PHOTOS_DIR);
        let mut app = Self {
            slots: Vec::new(),
            active: 0,
            auto_rotate: true,
            last_switch: Instant::now(),
        };
        app.rescan();
        app
    }

    pub fn rescan(&mut self) {
        self.slots.clear();
        for i in 0..MAX_PHOTO_SLOTS {
            let gif_path = Path::new(PHOTOS_DIR).join(format!("photo_{i}.gif"));
            if gif_path.metadata().map(|m| m.len() > 0).unwrap_or(false) {
                self.slots.push(PhotoSlot {
                    index: i,
                    path: gif_path,
                    is_gif: true,
                });
                continue;
            }
            let jpg_path = Path::new(PHOTOS_DIR).join(format!("photo_{i}.jpg"));
            if jpg_path.metadata().map(|m| m.len() > 0).unwrap_or(false) {
                self.slots.push(PhotoSlot {
                    index: i,
                    path: jpg_path,
                    is_gif: false,
                });
            }
        }
        if self.active >= self.slots.len() {
            self.active = 0;
        }
    }

    pub fn current(&self) -> Option<&PhotoSlot> {
        self.slots.get(self.active)
    }

    pub fn tick_auto_rotate(&mut self) -> bool {
        if !self.auto_rotate || self.slots.len() < 2 {
            return false;
        }
        if self.last_switch.elapsed() >= AUTO_ROTATE_INTERVAL {
            self.active = (self.active + 1) % self.slots.len();
            self.last_switch = Instant::now();
            return true;
        }
        false
    }

    pub fn step(&mut self, delta: isize) {
        if self.slots.len() < 2 {
            return;
        }
        let len = self.slots.len() as isize;
        self.active = ((self.active as isize + delta).rem_euclid(len)) as usize;
        self.last_switch = Instant::now();
    }

    pub fn toggle_auto_rotate(&mut self) {
        self.auto_rotate = !self.auto_rotate;
        self.last_switch = Instant::now();
    }

    /// Decode a static JPEG into a 320x240 RGB565 (big-endian swapped for ILI9341) framebuffer.
    pub fn decode_jpeg_rgb565(raw: &[u8], out_rgb565: &mut [u16]) -> anyhow::Result<(u16, u16)> {
        let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(raw));
        let pixels = decoder.decode()?;
        let info = decoder
            .info()
            .ok_or_else(|| anyhow::anyhow!("missing JPEG metadata"))?;
        let w = info.width.min(320);
        let h = info.height.min(240);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let src = (y * info.width as usize + x) * 3;
                if src + 2 < pixels.len() {
                    let r = pixels[src] as u16;
                    let g = pixels[src + 1] as u16;
                    let b = pixels[src + 2] as u16;
                    let rgb565 = ((r & 0xF8) << 8) | ((g & 0xFC) << 3) | (b >> 3);
                    let dst = y * 320 + x;
                    if dst < out_rgb565.len() {
                        out_rgb565[dst] = rgb565.swap_bytes();
                    }
                }
            }
        }
        Ok((w, h))
    }

    /// Iterate decoded RGBA frames of an animated GIF and invoke callback with (rgb565_buf, delay_ms).
    pub fn play_gif_once<F>(raw: &[u8], framebuffer: &mut [u16], mut on_frame: F) -> anyhow::Result<()>
    where
        F: FnMut(&[u16], u64) -> bool,
    {
        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = opts.read_info(Cursor::new(raw))?;
        let gw = decoder.width() as usize;
        let gh = decoder.height() as usize;
        let x_ofs = (320usize.saturating_sub(gw)) / 2;
        let y_ofs = (240usize.saturating_sub(gh)) / 2;
        framebuffer.fill(0);

        while let Some(frame) = decoder.read_next_frame()? {
            let left = frame.left as usize;
            let top = frame.top as usize;
            let fw = frame.width as usize;
            let fh = frame.height as usize;

            for y in 0..fh {
                let dy = y_ofs + top + y;
                if dy >= 240 {
                    break;
                }
                for x in 0..fw {
                    let dx = x_ofs + left + x;
                    if dx >= 320 {
                        break;
                    }
                    let idx = (y * fw + x) * 4;
                    if idx + 3 < frame.buffer.len() && frame.buffer[idx + 3] > 0 {
                        let r = frame.buffer[idx] as u16;
                        let g = frame.buffer[idx + 1] as u16;
                        let b = frame.buffer[idx + 2] as u16;
                        let rgb565 = ((r & 0xF8) << 8) | ((g & 0xFC) << 3) | (b >> 3);
                        framebuffer[dy * 320 + dx] = rgb565.swap_bytes();
                    }
                }
            }

            let delay_ms = ((frame.delay as u64).max(2)) * 10;
            if !on_frame(framebuffer, delay_ms) {
                break;
            }
        }
        Ok(())
    }
}

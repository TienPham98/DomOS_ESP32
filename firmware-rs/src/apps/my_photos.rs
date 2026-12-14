//! High-speed pure-Rust My Photos GIF + JPEG player for ES3C28P (320x240).
//! Uses `gif::ColorOutput::Indexed` with a precomputed 256-entry big-endian RGB565 LUT,
//! dirty-rectangle tracking, proper GIF disposal, and exact frame-budget timing.

use gif::DisposalMethod;
use std::io::Cursor;
use std::time::{Duration, Instant};

pub const AUTO_ROTATE_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy)]
pub struct DirtyRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

pub struct MyPhotosApp;

#[inline(always)]
fn rgb_to_be565(r: u8, g: u8, b: u8) -> u16 {
    let v = (((r as u16) & 0xF8) << 8) | (((g as u16) & 0xFC) << 3) | ((b as u16) >> 3);
    v.swap_bytes()
}

fn build_palette_565(raw_pal: &[u8], out: &mut [u16; 256]) {
    let entries = (raw_pal.len() / 3).min(256);
    for i in 0..entries {
        let base = i * 3;
        out[i] = rgb_to_be565(raw_pal[base], raw_pal[base + 1], raw_pal[base + 2]);
    }
}

impl MyPhotosApp {
    /// Decode a static JPEG into a 320x240 RGB565 (big-endian swapped for ILI9341) framebuffer.
    pub fn decode_jpeg_rgb565(raw: &[u8], out_rgb565: &mut [u16]) -> anyhow::Result<(u16, u16)> {
        let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(raw));
        let pixels = decoder.decode()?;
        let info = decoder
            .info()
            .ok_or_else(|| anyhow::anyhow!("missing JPEG metadata"))?;
        let w = (info.width as usize).min(320);
        let h = (info.height as usize).min(240);
        let x_ofs = (320 - w) / 2;
        let y_ofs = (240 - h) / 2;
        out_rgb565.fill(0);
        for y in 0..h {
            let dst_row = (y_ofs + y) * 320 + x_ofs;
            let src_row = y * (info.width as usize) * 3;
            for x in 0..w {
                let s = src_row + x * 3;
                if s + 2 < pixels.len() {
                    out_rgb565[dst_row + x] = rgb_to_be565(pixels[s], pixels[s + 1], pixels[s + 2]);
                }
            }
        }
        Ok((w as u16, h as u16))
    }

    /// Play one full pass of an animated GIF using indexed palette LUT -> RGB565.
    /// Invokes `on_frame(framebuffer, dirty_rect, delay_ms, frame_start)` for each frame.
    /// Returns number of frames rendered.
    pub fn play_gif_once<F>(
        raw: &[u8],
        framebuffer: &mut [u16],
        clear_first: bool,
        mut on_frame: F,
    ) -> anyhow::Result<usize>
    where
        F: FnMut(&[u16], DirtyRect, u64, Instant) -> bool,
    {
        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::Indexed);
        let mut decoder = opts.read_info(Cursor::new(raw))?;

        let gw = decoder.width() as usize;
        let gh = decoder.height() as usize;
        let x_ofs = (320usize.saturating_sub(gw)) / 2;
        let y_ofs = (240usize.saturating_sub(gh)) / 2;

        let mut global_pal = [0u16; 256];
        if let Some(gp) = decoder.global_palette() {
            build_palette_565(gp, &mut global_pal);
        }
        let mut local_pal = [0u16; 256];

        if clear_first {
            framebuffer.fill(0);
        }

        let mut prev_dispose = DisposalMethod::Any;
        let mut prev_rect = DirtyRect {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
        let mut rendered = 0usize;

        loop {
            let frame_start = Instant::now();
            let frame = match decoder.read_next_frame() {
                Ok(Some(f)) => f,
                Ok(None) => break,
                Err(e) => {
                    log::warn!("GIF frame decode stopped at frame {rendered}: {e}");
                    break;
                }
            };

            // Apply previous frame's disposal (Background -> clear previous rect to black)
            let mut dirty_x0 = x_ofs + frame.left as usize;
            let mut dirty_y0 = y_ofs + frame.top as usize;
            let mut dirty_x1 = (dirty_x0 + frame.width as usize).min(320);
            let mut dirty_y1 = (dirty_y0 + frame.height as usize).min(240);

            if prev_dispose == DisposalMethod::Background && prev_rect.w > 0 && prev_rect.h > 0 {
                for row in prev_rect.y..(prev_rect.y + prev_rect.h).min(240) {
                    let row_start = row * 320 + prev_rect.x;
                    let row_end = (row_start + prev_rect.w).min(row * 320 + 320);
                    framebuffer[row_start..row_end].fill(0);
                }
                dirty_x0 = dirty_x0.min(prev_rect.x);
                dirty_y0 = dirty_y0.min(prev_rect.y);
                dirty_x1 = dirty_x1.max((prev_rect.x + prev_rect.w).min(320));
                dirty_y1 = dirty_y1.max((prev_rect.y + prev_rect.h).min(240));
            }

            let pal: &[u16; 256] = if let Some(ref lp) = frame.palette {
                build_palette_565(lp, &mut local_pal);
                &local_pal
            } else {
                &global_pal
            };

            let left = frame.left as usize;
            let top = frame.top as usize;
            let fw = frame.width as usize;
            let fh = frame.height as usize;
            let trans = frame.transparent;
            let buf = &frame.buffer;

            let max_y = fh.min(240usize.saturating_sub(y_ofs + top));
            let max_x = fw.min(320usize.saturating_sub(x_ofs + left));

            if let Some(t_idx) = trans {
                for y in 0..max_y {
                    let src_row = &buf[y * fw..y * fw + max_x];
                    let dst_row = &mut framebuffer[(y_ofs + top + y) * 320 + (x_ofs + left)
                        ..(y_ofs + top + y) * 320 + (x_ofs + left) + max_x];
                    for (dst, &idx) in dst_row.iter_mut().zip(src_row.iter()) {
                        if idx != t_idx {
                            *dst = pal[idx as usize];
                        }
                    }
                }
            } else {
                for y in 0..max_y {
                    let src_row = &buf[y * fw..y * fw + max_x];
                    let dst_row = &mut framebuffer[(y_ofs + top + y) * 320 + (x_ofs + left)
                        ..(y_ofs + top + y) * 320 + (x_ofs + left) + max_x];
                    for (dst, &idx) in dst_row.iter_mut().zip(src_row.iter()) {
                        *dst = pal[idx as usize];
                    }
                }
            }

            let dirty = if clear_first && rendered == 0 {
                DirtyRect {
                    x: 0,
                    y: 0,
                    w: 320,
                    h: 240,
                }
            } else {
                DirtyRect {
                    x: dirty_x0.min(319),
                    y: dirty_y0.min(239),
                    w: dirty_x1.saturating_sub(dirty_x0),
                    h: dirty_y1.saturating_sub(dirty_y0),
                }
            };

            prev_dispose = frame.dispose;
            prev_rect = DirtyRect {
                x: (x_ofs + left).min(319),
                y: (y_ofs + top).min(239),
                w: max_x,
                h: max_y,
            };
            rendered += 1;

            // Clamp GIF delay cleanly (20ms..1000ms) so corrupt delay=0 or 65535 never freezes
            let raw_ms = (frame.delay as u64) * 10;
            let delay_ms = if raw_ms == 0 { 50 } else { raw_ms.clamp(20, 1000) };

            if !on_frame(framebuffer, dirty, delay_ms, frame_start) {
                break;
            }
        }

        Ok(rendered)
    }
}

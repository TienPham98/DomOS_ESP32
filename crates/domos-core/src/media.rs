use anyhow::{anyhow, Result};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat, RgbaImage};
use std::io::Cursor;

pub const MAX_LCD_WIDTH: u32 = 320;
pub const MAX_LCD_HEIGHT: u32 = 240;

pub fn fit_dimensions(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (max_w, max_h);
    }
    if w <= max_w && h <= max_h {
        return (w, h);
    }
    let scale = (max_w as f64 / w as f64).min(max_h as f64 / h as f64);
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    (nw, nh)
}

pub fn is_gif_bytes(filename: &str, raw: &[u8]) -> bool {
    if raw.len() >= 6 && (&raw[..6] == b"GIF89a" || &raw[..6] == b"GIF87a") {
        return true;
    }
    filename.to_ascii_lowercase().ends_with(".gif")
}

/// Optimize an animated GIF so it fits within 320x240, uses GIF89a, and preserves animation frames.
pub fn optimize_animated_gif(raw: &[u8]) -> Result<(Vec<u8>, u32, u32)> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options
        .read_info(Cursor::new(raw))
        .map_err(|e| anyhow!("invalid GIF header: {e}"))?;

    let orig_w = decoder.width() as u32;
    let orig_h = decoder.height() as u32;
    let (target_w, target_h) = fit_dimensions(orig_w, orig_h, MAX_LCD_WIDTH, MAX_LCD_HEIGHT);
    let is_gif89a = raw.len() >= 6 && &raw[..6] == b"GIF89a";
    let has_gct = decoder.global_palette().is_some();

    if target_w == orig_w && target_h == orig_h && is_gif89a && has_gct {
        return Ok((raw.to_vec(), orig_w, orig_h));
    }

    let mut canvas = RgbaImage::new(orig_w.max(1), orig_h.max(1));
    let mut out = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut out, target_w as u16, target_h as u16, &[])
            .map_err(|e| anyhow!("gif encoder init failed: {e}"))?;
        encoder
            .set_repeat(gif::Repeat::Infinite)
            .map_err(|e| anyhow!("gif repeat failed: {e}"))?;

        let mut frame_count = 0usize;
        while let Some(frame) = decoder
            .read_next_frame()
            .map_err(|e| anyhow!("gif frame decode failed: {e}"))?
        {
            frame_count += 1;
            let prev_canvas = if frame.dispose == gif::DisposalMethod::Previous {
                Some(canvas.clone())
            } else {
                None
            };

            // Composite RGBA frame onto full canvas
            let left = frame.left as u32;
            let top = frame.top as u32;
            let fw = frame.width as u32;
            let fh = frame.height as u32;
            for y in 0..fh {
                let dy = top + y;
                if dy >= orig_h {
                    break;
                }
                for x in 0..fw {
                    let dx = left + x;
                    if dx >= orig_w {
                        break;
                    }
                    let idx = ((y * fw + x) * 4) as usize;
                    if idx + 3 < frame.buffer.len() {
                        let a = frame.buffer[idx + 3];
                        if a > 0 {
                            canvas.put_pixel(
                                dx,
                                dy,
                                image::Rgba([
                                    frame.buffer[idx],
                                    frame.buffer[idx + 1],
                                    frame.buffer[idx + 2],
                                    a,
                                ]),
                            );
                        }
                    }
                }
            }

            let resized = if target_w != orig_w || target_h != orig_h {
                image::imageops::resize(&canvas, target_w, target_h, FilterType::Triangle)
            } else {
                canvas.clone()
            };

            let mut pixels = resized.into_raw();
            let mut out_frame =
                gif::Frame::from_rgba_speed(target_w as u16, target_h as u16, &mut pixels, 10);
            out_frame.delay = if frame.delay == 0 { 10 } else { frame.delay };
            out_frame.dispose = gif::DisposalMethod::Keep;
            encoder
                .write_frame(&out_frame)
                .map_err(|e| anyhow!("gif frame encode failed: {e}"))?;

            match frame.dispose {
                gif::DisposalMethod::Background => {
                    for y in 0..fh {
                        let dy = top + y;
                        if dy >= orig_h {
                            break;
                        }
                        for x in 0..fw {
                            let dx = left + x;
                            if dx >= orig_w {
                                break;
                            }
                            canvas.put_pixel(dx, dy, image::Rgba([0, 0, 0, 0]));
                        }
                    }
                }
                gif::DisposalMethod::Previous => {
                    if let Some(prev) = prev_canvas {
                        canvas = prev;
                    }
                }
                _ => {}
            }
        }
        if frame_count == 0 {
            return Err(anyhow!("gif contains no frames"));
        }
    }

    Ok((out, target_w, target_h))
}

/// Resize any static image to 320x240 JPEG Q85 + 107x80 JPEG Q80 thumbnail.
pub fn encode_lcd_and_thumb_jpeg(raw: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let img: DynamicImage =
        image::load_from_memory(raw).map_err(|e| anyhow!("unsupported image format: {e}"))?;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err(anyhow!("empty image dimensions"));
    }

    let bg = img.resize_exact(MAX_LCD_WIDTH, MAX_LCD_HEIGHT, FilterType::Triangle);
    let mut bg_bytes = Vec::new();
    {
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bg_bytes, 85);
        enc.encode_image(&bg.to_rgb8())?;
    }

    let thumb = img.resize_exact(107, 80, FilterType::Triangle);
    let mut thumb_bytes = Vec::new();
    {
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut thumb_bytes, 80);
        enc.encode_image(&thumb.to_rgb8())?;
    }

    let _ = ImageFormat::Jpeg;
    Ok((bg_bytes, thumb_bytes))
}

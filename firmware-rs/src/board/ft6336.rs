//! Pure-Rust FT6336G capacitive touch driver over I2C0.

use crate::board::pins::TOUCH_I2C_ADDR;
use esp_idf_hal::i2c::I2cDriver;

#[derive(Debug, Clone, Copy)]
pub struct TouchPoint {
    pub x: u16,
    pub y: u16,
}

pub fn read_touch(i2c: &mut I2cDriver<'_>) -> Option<TouchPoint> {
    let mut buf = [0u8; 5];
    i2c.write_read(TOUCH_I2C_ADDR, &[0x02], &mut buf, 50).ok()?;
    let touches = buf[0] & 0x0F;
    if touches == 0 {
        return None;
    }
    let raw_x = (((buf[1] & 0x0F) as u16) << 8) | (buf[2] as u16);
    let raw_y = (((buf[3] & 0x0F) as u16) << 8) | (buf[4] as u16);
    // Landscape 320x240 rotation mapping
    Some(TouchPoint {
        x: raw_y.min(319),
        y: (239u16).saturating_sub(raw_x.min(239)),
    })
}

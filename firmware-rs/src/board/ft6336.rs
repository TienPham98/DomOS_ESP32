//! Pure-Rust FT6336G capacitive touch driver + swipe/tap gesture recognizer over I2C0.
//! Matches C++ `touch.cpp` + `display.cpp` (MenuSwipe UP, Swipe Left/Right, Tap).

use crate::board::pins::TOUCH_I2C_ADDR;
use esp_idf_hal::i2c::I2cDriver;

#[derive(Debug, Clone, Copy)]
pub struct TouchPoint {
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchEvent {
    Tap { x: u16, y: u16 },
    SwipeUp { start_x: u16, start_y: u16, end_x: u16, end_y: u16 },
    SwipeDown { start_x: u16, start_y: u16, end_x: u16, end_y: u16 },
    SwipeLeft { start_x: u16, start_y: u16, end_x: u16, end_y: u16 },
    SwipeRight { start_x: u16, start_y: u16, end_x: u16, end_y: u16 },
}

/// Probe FT6336G vendor/chip ID registers (0xA3 / 0xA8) to verify I2C communication on boot.
pub fn probe_ft6336(i2c: &mut I2cDriver<'_>) -> Option<(u8, u8)> {
    let mut chip_id = [0u8; 1];
    let mut vendor_id = [0u8; 1];
    i2c.write_read(TOUCH_I2C_ADDR, &[0xA3], &mut chip_id, 50).ok()?;
    i2c.write_read(TOUCH_I2C_ADDR, &[0xA8], &mut vendor_id, 50).ok()?;
    Some((chip_id[0], vendor_id[0]))
}

pub fn read_touch(i2c: &mut I2cDriver<'_>) -> Option<TouchPoint> {
    let mut buf = [0u8; 5];
    i2c.write_read(TOUCH_I2C_ADDR, &[0x02], &mut buf, 50).ok()?;
    let touches = buf[0] & 0x0F;
    if touches == 0 || touches > 2 {
        return None;
    }
    let raw_x = (((buf[1] & 0x0F) as u16) << 8) | (buf[2] as u16);
    let raw_y = (((buf[3] & 0x0F) as u16) << 8) | (buf[4] as u16);
    // Exact landscape 320x240 mapping from C++ touch.cpp
    Some(TouchPoint {
        x: raw_y.min(319),
        y: (239u16).saturating_sub(raw_x.min(239)),
    })
}

/// Tracks press -> drag -> release to distinguish clean Taps from Directional Swipes.
pub struct TouchTracker {
    active: bool,
    start: TouchPoint,
    last: TouchPoint,
    missed_reads: u8,
}

impl TouchTracker {
    pub fn new() -> Self {
        Self {
            active: false,
            start: TouchPoint { x: 0, y: 0 },
            last: TouchPoint { x: 0, y: 0 },
            missed_reads: 0,
        }
    }

    pub fn poll(&mut self, i2c: &mut I2cDriver<'_>) -> Option<TouchEvent> {
        match read_touch(i2c) {
            Some(pt) => {
                if !self.active {
                    self.active = true;
                    self.start = pt;
                }
                self.last = pt;
                self.missed_reads = 0;
                None
            }
            None => {
                if !self.active {
                    return None;
                }
                self.missed_reads += 1;
                if self.missed_reads < 2 {
                    return None;
                }
                self.active = false;
                self.missed_reads = 0;

                let dx = self.last.x as i32 - self.start.x as i32;
                let dy = self.last.y as i32 - self.start.y as i32;
                let adx = dx.abs();
                let ady = dy.abs();

                let ev = if dy <= -40 && ady >= adx {
                    TouchEvent::SwipeUp {
                        start_x: self.start.x,
                        start_y: self.start.y,
                        end_x: self.last.x,
                        end_y: self.last.y,
                    }
                } else if dy >= 40 && ady >= adx {
                    TouchEvent::SwipeDown {
                        start_x: self.start.x,
                        start_y: self.start.y,
                        end_x: self.last.x,
                        end_y: self.last.y,
                    }
                } else if dx <= -40 && adx > ady {
                    TouchEvent::SwipeLeft {
                        start_x: self.start.x,
                        start_y: self.start.y,
                        end_x: self.last.x,
                        end_y: self.last.y,
                    }
                } else if dx >= 40 && adx > ady {
                    TouchEvent::SwipeRight {
                        start_x: self.start.x,
                        start_y: self.start.y,
                        end_x: self.last.x,
                        end_y: self.last.y,
                    }
                } else {
                    TouchEvent::Tap {
                        x: self.last.x,
                        y: self.last.y,
                    }
                };
                log::info!("Gesture: {:?}", ev);
                Some(ev)
            }
        }
    }
}

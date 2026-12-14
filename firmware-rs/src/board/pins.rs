//! Exact ES3C28P hardware pinout (matches firmware/main/board/es3c28p/board_config.h).

// LCD ILI9341 (SPI2 @ 40 MHz)
pub const LCD_WIDTH: u16 = 320;
pub const LCD_HEIGHT: u16 = 240;
pub const LCD_MOSI: i32 = 11;
pub const LCD_MISO: i32 = 13;
pub const LCD_SCLK: i32 = 12;
pub const LCD_CS: i32 = 10;
pub const LCD_DC: i32 = 46;
pub const LCD_BL: i32 = 45;

// Touch FT6336G (I2C0 @ 400 kHz, addr 0x38)
pub const TOUCH_SDA: i32 = 16;
pub const TOUCH_SCL: i32 = 15;
pub const TOUCH_RST: i32 = 18;
pub const TOUCH_INT: i32 = 17;
pub const TOUCH_I2C_ADDR: u8 = 0x38;

// Audio ES8311 (I2S0, 16 kHz, 16-bit mono)
pub const AUDIO_MCLK: i32 = 4;
pub const AUDIO_BCLK: i32 = 5;
pub const AUDIO_WS: i32 = 7;
pub const AUDIO_DIN: i32 = 6;
pub const AUDIO_DOUT: i32 = 8;
/// Speaker amplifier enable pin: active-LOW (LOW = enabled, HIGH = muted).
pub const AUDIO_PA: i32 = 1;
pub const ES8311_I2C_ADDR: u8 = 0x18;

//! Pure-Rust ES8311 I2C codec register driver for ES3C28P.

use crate::board::pins::ES8311_I2C_ADDR;
use esp_idf_hal::i2c::I2cDriver;

pub struct Es8311 {
    volume: u8,
}

impl Es8311 {
    pub fn new() -> Self {
        Self { volume: 70 }
    }

    pub fn init(&mut self, i2c: &mut I2cDriver<'_>) -> anyhow::Result<()> {
        // Soft reset + clock & 16kHz 16-bit I2S slave setup
        let init_seq: &[(u8, u8)] = &[
            (0x00, 0x1F), // Reset
            (0x00, 0x80), // CSM power on
            (0x01, 0x3F), // Enable all clocks
            (0x02, 0x00), // MCLK divider
            (0x09, 0x0C), // SDP IN: 16-bit I2S
            (0x0A, 0x0C), // SDP OUT: 16-bit I2S
            (0x0D, 0x01), // Power up analog
            (0x0E, 0x02), // Enable PGA + ADC
            (0x12, 0x00), // Power up DAC
            (0x13, 0x10), // Enable HP output
            (0x32, 0xBF), // Default DAC volume
        ];
        for &(reg, val) in init_seq {
            i2c.write(ES8311_I2C_ADDR, &[reg, val], 100)?;
        }
        self.set_volume(i2c, self.volume)?;
        Ok(())
    }

    pub fn set_volume(&mut self, i2c: &mut I2cDriver<'_>, percent: u8) -> anyhow::Result<()> {
        let clamped = percent.min(100);
        self.volume = clamped;
        let reg_val = ((clamped as u16 * 0xFF) / 100) as u8;
        i2c.write(ES8311_I2C_ADDR, &[0x32, reg_val], 100)?;
        Ok(())
    }

    pub fn volume(&self) -> u8 {
        self.volume
    }
}

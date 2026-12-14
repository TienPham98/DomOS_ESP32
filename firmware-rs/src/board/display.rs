//! Pure-Rust ILI9341 320x240 SPI2 display driver for ES3C28P.

use display_interface_spi::SPIInterface;
use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_9X15_BOLD};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Text};
use esp_idf_hal::delay::FreeRtos;
use esp_idf_hal::gpio::{AnyIOPin, Gpio10, Gpio11, Gpio12, Gpio13, Gpio45, Gpio46, Output, PinDriver};
use esp_idf_hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_hal::spi::{SpiDeviceDriver, SpiDriver, SPI2};
use esp_idf_hal::units::FromValueType;
use mipidsi::models::ILI9341Rgb565;
use mipidsi::options::{ColorOrder, Orientation, Rotation};
use mipidsi::{Builder, Display};

pub type Ili9341Display<'d> = Display<
    SPIInterface<SpiDeviceDriver<'d, SpiDriver<'d>>, PinDriver<'d, Gpio46, Output>>,
    ILI9341Rgb565,
    mipidsi::NoResetPin,
>;

pub struct BoardDisplay<'d> {
    pub lcd: Ili9341Display<'d>,
    _backlight: PinDriver<'d, Gpio45, Output>,
}

impl<'d> BoardDisplay<'d> {
    pub fn init(
        spi2: SPI2,
        sclk: Gpio12,
        mosi: Gpio11,
        miso: Gpio13,
        cs: Gpio10,
        dc: Gpio46,
        bl: Gpio45,
    ) -> anyhow::Result<Self> {
        let mut backlight = PinDriver::output(bl)?;
        backlight.set_high()?;

        let dc_pin = PinDriver::output(dc)?;
        let driver = SpiDriver::new(spi2, sclk, mosi, Some(miso), &DriverConfig::default())?;
        let spi_cfg = SpiConfig::new().baudrate(40u32.MHz().into());
        let spi_dev = SpiDeviceDriver::new(driver, Some(cs), &spi_cfg)?;
        let di = SPIInterface::new(spi_dev, dc_pin);

        let mut delay = FreeRtos;
        let mut lcd = Builder::new(ILI9341Rgb565, di)
            .display_size(240, 320)
            .orientation(Orientation::new().rotate(Rotation::Deg90).flip_horizontal())
            .color_order(ColorOrder::Bgr)
            .init(&mut delay)
            .map_err(|e| anyhow::anyhow!("ILI9341 init error: {e:?}"))?;

        let _ = lcd.clear(Rgb565::BLACK);
        let _ = AnyIOPin::downgrade; // keep import warning-free if unused

        Ok(Self {
            lcd,
            _backlight: backlight,
        })
    }

    pub fn draw_status_card(&mut self, title: &str, subtitle: &str) {
        let _ = self.lcd.clear(Rgb565::new(2, 6, 10));
        let card = Rectangle::new(Point::new(20, 40), Size::new(280, 160));
        let _ = card
            .into_styled(PrimitiveStyle::with_fill(Rgb565::new(4, 10, 14)))
            .draw(&mut self.lcd);

        let title_style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb565::CYAN);
        let _ = Text::with_alignment(title, Point::new(160, 105), title_style, Alignment::Center)
            .draw(&mut self.lcd);

        let sub_style = MonoTextStyle::new(&FONT_6X10, Rgb565::WHITE);
        let _ = Text::with_alignment(subtitle, Point::new(160, 138), sub_style, Alignment::Center)
            .draw(&mut self.lcd);
    }

    /// Blit a 320x240 RGB565 framebuffer directly to the ILI9341 LCD.
    pub fn blit_rgb565(&mut self, framebuffer: &[u16]) {
        if framebuffer.len() < 320 * 240 {
            return;
        }
        let area = Rectangle::new(Point::new(0, 0), Size::new(320, 240));
        let pixels = framebuffer.iter().take(320 * 240).map(|&raw| {
            // Convert big-endian swapped u16 back to Rgb565
            let v = raw.swap_bytes();
            Rgb565::new((v >> 11) as u8, ((v >> 5) & 0x3F) as u8, (v & 0x1F) as u8)
        });
        let _ = self.lcd.fill_contiguous(&area, pixels);
    }
}

//! Pure-Rust ILI9341 320x240 SPI2 DMA display driver for ES3C28P.
//! Uses the exact vendor power/VCOM/gamma register sequence of `esp_lcd_ili9341`.

use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_9X15_BOLD};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Text};
use esp_idf_hal::delay::FreeRtos;
use esp_idf_hal::gpio::{Gpio10, Gpio11, Gpio12, Gpio13, Gpio45, Gpio46, Output, PinDriver};
use esp_idf_hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_hal::spi::{Dma, SpiDeviceDriver, SpiDriver, SPI2};
use esp_idf_hal::units::FromValueType;

const LCD_W: usize = 320;
const LCD_H: usize = 240;

pub struct BoardDisplay<'d> {
    spi: SpiDeviceDriver<'d, SpiDriver<'d>>,
    dc: PinDriver<'d, Output>,
    _backlight: PinDriver<'d, Output>,
}

impl<'d> BoardDisplay<'d> {
    pub fn init(
        spi2: SPI2<'d>,
        sclk: Gpio12<'d>,
        mosi: Gpio11<'d>,
        miso: Gpio13<'d>,
        cs: Gpio10<'d>,
        dc: Gpio46<'d>,
        bl: Gpio45<'d>,
    ) -> anyhow::Result<Self> {
        let mut backlight = PinDriver::output(bl)?;
        backlight.set_high()?;

        let dc_pin = PinDriver::output(dc)?;
        let driver = SpiDriver::new(
            spi2,
            sclk,
            mosi,
            Some(miso),
            &DriverConfig::default().dma(Dma::Auto(4096)),
        )?;
        let spi_cfg = SpiConfig::new().baudrate(40u32.MHz().into());
        let spi = SpiDeviceDriver::new(driver, Some(cs), &spi_cfg)?;

        let mut disp = Self {
            spi,
            dc: dc_pin,
            _backlight: backlight,
        };

        disp.init_panel()?;
        log::info!("ILI9341 320x240 SPI2 DMA display ready (exact ES3C28P init)");
        Ok(disp)
    }

    fn write_cmd(&mut self, cmd: u8, data: &[u8]) -> anyhow::Result<()> {
        self.dc.set_low()?;
        self.spi.write(&[cmd])?;
        if !data.is_empty() {
            self.dc.set_high()?;
            self.spi.write(data)?;
        }
        Ok(())
    }

    fn init_panel(&mut self) -> anyhow::Result<()> {
        // Exact byte-for-byte sequence from esp_lcd_ili9341.c + display.cpp
        self.write_cmd(0x01, &[])?; // SWRESET
        FreeRtos::delay_ms(120);

        self.write_cmd(0x11, &[])?; // SLPOUT
        FreeRtos::delay_ms(100);

        // MADCTL: MV (0x20) | BGR (0x08) = 0x28 (swap_xy=true, mirror=(false,false), BGR)
        self.write_cmd(0x36, &[0x28])?;
        // COLMOD: 16-bit RGB565
        self.write_cmd(0x3A, &[0x55])?;

        // vendor_specific_init_default from esp_lcd_ili9341.c
        self.write_cmd(0xCF, &[0x00, 0xAA, 0xE0])?;
        self.write_cmd(0xED, &[0x67, 0x03, 0x12, 0x81])?;
        self.write_cmd(0xE8, &[0x8A, 0x01, 0x78])?;
        self.write_cmd(0xCB, &[0x39, 0x2C, 0x00, 0x34, 0x02])?;
        self.write_cmd(0xF7, &[0x20])?;
        self.write_cmd(0xEA, &[0x00, 0x00])?;
        self.write_cmd(0xC0, &[0x23])?;
        self.write_cmd(0xC1, &[0x11])?;
        self.write_cmd(0xC5, &[0x43, 0x4C])?;
        self.write_cmd(0xC7, &[0xA0])?;
        self.write_cmd(0xB1, &[0x00, 0x1B])?;
        self.write_cmd(0xF2, &[0x00])?;
        self.write_cmd(0x26, &[0x01])?;
        self.write_cmd(
            0xE0,
            &[
                0x1F, 0x36, 0x36, 0x3A, 0x0C, 0x05, 0x4F, 0x87, 0x3C, 0x08, 0x11, 0x35, 0x19, 0x13,
                0x00,
            ],
        )?;
        self.write_cmd(
            0xE1,
            &[
                0x00, 0x09, 0x09, 0x05, 0x13, 0x0A, 0x30, 0x78, 0x43, 0x07, 0x0E, 0x0A, 0x26, 0x2C,
                0x1F,
            ],
        )?;
        self.write_cmd(0xB7, &[0x07])?;
        self.write_cmd(0xB6, &[0x08, 0x82, 0x27])?;

        // esp_lcd_panel_invert_color(true) + swap_xy(true) + mirror(false, false) + disp_on(true)
        self.write_cmd(0x21, &[])?; // INVON
        self.write_cmd(0x36, &[0x28])?; // MADCTL
        self.write_cmd(0x29, &[])?; // DISPON
        FreeRtos::delay_ms(50);

        Ok(())
    }

    fn set_window(&mut self, x0: u16, y0: u16, x1: u16, y1: u16) -> anyhow::Result<()> {
        self.write_cmd(
            0x2A,
            &[(x0 >> 8) as u8, x0 as u8, (x1 >> 8) as u8, x1 as u8],
        )?;
        self.write_cmd(
            0x2B,
            &[(y0 >> 8) as u8, y0 as u8, (y1 >> 8) as u8, y1 as u8],
        )?;
        self.write_cmd(0x2C, &[])?;
        Ok(())
    }

    /// Blit a 320x240 big-endian RGB565 framebuffer directly via 4KB SPI DMA chunks (~25ms/frame).
    pub fn blit_rgb565(&mut self, framebuffer: &[u16]) {
        if framebuffer.len() < LCD_W * LCD_H {
            return;
        }
        if self
            .set_window(0, 0, (LCD_W - 1) as u16, (LCD_H - 1) as u16)
            .is_err()
        {
            return;
        }
        if self.dc.set_high().is_err() {
            return;
        }
        // Cast &[u16] (already big-endian swapped for ILI9341) to &[u8] and stream in 4096-byte DMA chunks
        let byte_slice: &[u8] = unsafe {
            std::slice::from_raw_parts(framebuffer.as_ptr() as *const u8, LCD_W * LCD_H * 2)
        };
        for chunk in byte_slice.chunks(4096) {
            let _ = self.spi.write(chunk);
        }
    }

    pub fn draw_status_card(&mut self, title: &str, subtitle: &str) {
        let mut fb = FramebufferCanvas::new();
        let _ = fb.clear(Rgb565::new(2, 6, 10));
        let card = Rectangle::new(Point::new(20, 40), Size::new(280, 160));
        let _ = card
            .into_styled(PrimitiveStyle::with_fill(Rgb565::new(4, 12, 18)))
            .draw(&mut fb);
        let border = Rectangle::new(Point::new(20, 40), Size::new(280, 160));
        let _ = border
            .into_styled(PrimitiveStyle::with_stroke(Rgb565::CYAN, 2))
            .draw(&mut fb);

        let title_style = MonoTextStyle::new(&FONT_9X15_BOLD, Rgb565::CYAN);
        let _ = Text::with_alignment(title, Point::new(160, 108), title_style, Alignment::Center)
            .draw(&mut fb);

        let sub_style = MonoTextStyle::new(&FONT_6X10, Rgb565::WHITE);
        let _ = Text::with_alignment(subtitle, Point::new(160, 142), sub_style, Alignment::Center)
            .draw(&mut fb);

        self.blit_rgb565(&fb.pixels);
    }
}

pub struct FramebufferCanvas {
    pub pixels: Vec<u16>,
}

impl FramebufferCanvas {
    pub fn new() -> Self {
        Self {
            pixels: vec![0u16; LCD_W * LCD_H],
        }
    }
}

impl OriginDimensions for FramebufferCanvas {
    fn size(&self) -> Size {
        Size::new(LCD_W as u32, LCD_H as u32)
    }
}

impl DrawTarget for FramebufferCanvas {
    type Color = Rgb565;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(coord, color) in pixels {
            if coord.x >= 0 && coord.y >= 0 {
                let x = coord.x as usize;
                let y = coord.y as usize;
                if x < LCD_W && y < LCD_H {
                    let raw = ((color.r() as u16) << 11)
                        | ((color.g() as u16) << 5)
                        | (color.b() as u16);
                    self.pixels[y * LCD_W + x] = raw.swap_bytes();
                }
            }
        }
        Ok(())
    }
}

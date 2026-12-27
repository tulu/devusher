//! The application icon embedded in the binary, as window icons for the
//! platforms that take it from the window (Windows and Linux).

use tao::window::Icon;

use super::icon::downscale;

/// The application icon, embedded so the binary needs no files at runtime.
pub const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

/// The embedded PNG as RGBA pixels.
pub struct AppIcon {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

impl AppIcon {
    pub fn decode() -> Result<AppIcon, String> {
        let mut decoder = png::Decoder::new(APP_ICON_PNG);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|err| err.to_string())?;
        let mut buffer = vec![0; reader.output_buffer_size()];
        let frame = reader
            .next_frame(&mut buffer)
            .map_err(|err| err.to_string())?;
        let pixels = &buffer[..frame.buffer_size()];
        let rgba = match frame.color_type {
            png::ColorType::Rgba => pixels.to_vec(),
            png::ColorType::Rgb => pixels
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[red, green, blue]| [red, green, blue, u8::MAX])
                .collect(),
            other => return Err(format!("the icon is {other:?}, not RGB or RGBA")),
        };
        Ok(AppIcon {
            rgba,
            width: frame.width,
            height: frame.height,
        })
    }

    /// The icon shrunk to `size` x `size` pixels.
    pub fn icon(&self, size: u32) -> Result<Icon, String> {
        let pixels = downscale(&self.rgba, self.width, self.height, size)
            .ok_or_else(|| format!("the icon is smaller than {size} pixels"))?;
        Icon::from_rgba(pixels, size, size).map_err(|err| err.to_string())
    }
}

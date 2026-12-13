use crate::board::FRAME_BYTES;
pub use device_ui::canvas::SIDE;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSize {
    pub bytes: usize,
}

impl fmt::Display for FrameSize {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} bytes don't hold one frame of the panel",
            self.bytes
        )
    }
}

impl std::error::Error for FrameSize {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageFault {
    Size(FrameSize),
    Encoding(String),
}

impl fmt::Display for ImageFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Size(size) => size.fmt(formatter),
            Self::Encoding(detail) => write!(formatter, "the image encoder failed: {detail}"),
        }
    }
}

impl std::error::Error for ImageFault {}

pub fn rgb(frame: &[u8]) -> Result<Vec<u8>, FrameSize> {
    Ok(channels(frame)?.flatten().collect())
}

fn widen(value: u16, bits: u32) -> u8 {
    let wide = (value << (8 - bits)) | (value >> (2 * bits - 8));
    u8::try_from(wide).unwrap_or(u8::MAX)
}

fn channels(frame: &[u8]) -> Result<impl Iterator<Item = [u8; 3]> + '_, FrameSize> {
    if frame.len() != FRAME_BYTES {
        return Err(FrameSize { bytes: frame.len() });
    }
    Ok(frame.as_chunks::<2>().0.iter().map(|bytes| {
        let pixel = u16::from_le_bytes(*bytes);
        [
            widen(pixel >> 11, 5),
            widen((pixel >> 5) & 0x3F, 6),
            widen(pixel & 0x1F, 5),
        ]
    }))
}

pub fn window_pixels(frame: &[u8]) -> Result<Vec<u32>, FrameSize> {
    Ok(channels(frame)?
        .map(|[red, green, blue]| u32::from_be_bytes([0, red, green, blue]))
        .collect())
}

pub fn png(frame: &[u8]) -> Result<Vec<u8>, ImageFault> {
    let pixels = rgb(frame).map_err(ImageFault::Size)?;
    let failed = |fault: png::EncodingError| ImageFault::Encoding(fault.to_string());
    let side = u32::from(SIDE);
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, side, side);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(&pixels).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(file)
}

pub mod page;

use device_core::input::contact::Point;
use device_preview::image::SIDE;

#[derive(Clone, Copy)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

impl Viewport {
    fn axis(self, coordinate: u32, extent: u32) -> Option<u16> {
        let side = self.width.min(self.height);
        let offset = coordinate.checked_sub((extent - side) / 2)?;
        if offset >= side {
            return None;
        }
        Some((u64::from(offset) * u64::from(SIDE) / u64::from(side)) as u16)
    }

    #[must_use]
    pub fn touch(self, x: f64, y: f64) -> Option<Point> {
        if !x.is_finite() || !y.is_finite() || x < 0.0 || y < 0.0 {
            return None;
        }
        Some(Point {
            x: self.axis(x as u32, self.width)?,
            y: self.axis(y as u32, self.height)?,
        })
    }

    #[must_use]
    pub fn draw(self, panel: &[u32], buffer: &mut [u32]) -> bool {
        let side = usize::from(SIDE);
        if buffer.is_empty()
            || self
                .width
                .checked_mul(self.height)
                .map(|size| size as usize)
                != Some(buffer.len())
            || panel.len() != side * side
        {
            return false;
        }
        if self.width == u32::from(SIDE) && self.height == self.width {
            buffer.copy_from_slice(panel);
            return true;
        }
        for (y, row) in buffer.chunks_exact_mut(self.width as usize).enumerate() {
            let Some(line) = self.axis(y as u32, self.height) else {
                row.fill(0);
                continue;
            };
            let at = usize::from(line) * side;
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = self
                    .axis(x as u32, self.width)
                    .map_or(0, |column| panel[at + usize::from(column)]);
            }
        }
        true
    }
}

use device_preview::board::{Key, Turn};
use winit::{event::MouseScrollDelta, keyboard::KeyCode};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    Turn(Turn),
    Press(Key),
    Link,
    Tilt,
    Close,
}

#[must_use]
pub fn shortcut(code: KeyCode, repeat: bool) -> Option<Input> {
    [
        (KeyCode::ArrowRight, Input::Turn(Turn::Clockwise)),
        (KeyCode::ArrowLeft, Input::Turn(Turn::Counterclockwise)),
        (KeyCode::KeyB, Input::Press(Key::Boot)),
        (KeyCode::KeyP, Input::Press(Key::Power)),
        (KeyCode::KeyL, Input::Link),
        (KeyCode::KeyT, Input::Tilt),
        (KeyCode::Escape, Input::Close),
    ]
    .into_iter()
    .find_map(|(key, input)| {
        (key == code && (!repeat || matches!(input, Input::Turn(_)))).then_some(input)
    })
}

#[must_use]
pub fn vertical(delta: MouseScrollDelta, scale: f64) -> f32 {
    match delta {
        MouseScrollDelta::LineDelta(_, lines) => lines,
        MouseScrollDelta::PixelDelta(pixels) => (pixels.y / scale / 100.0) as f32,
    }
}

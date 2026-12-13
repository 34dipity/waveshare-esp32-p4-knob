use device_core::input::contact::Point;
use device_ui::canvas::{Canvas, PANEL, PIXELS, SIDE};

pub struct Frame(Vec<u8>);

impl Frame {
    pub fn new() -> Self {
        Self((0..PIXELS).map(|index| (index % 251) as u8 | 1).collect())
    }

    pub fn canvas(&mut self) -> Canvas<'_> {
        let pixels: &mut [u8; PIXELS] = self
            .0
            .as_mut_slice()
            .try_into()
            .unwrap_or_else(|_| unreachable!("the frame holds one byte per pixel"));
        Canvas::new(pixels)
    }
}

pub fn every_pixel() -> impl Iterator<Item = (u16, u16, bool)> {
    (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y, PANEL.contains(Point { x, y }))))
}

pub fn at(canvas: &Canvas<'_>, x: u16, y: u16) -> u8 {
    canvas
        .luminance(x, y)
        .unwrap_or_else(|| unreachable!("pixel {x}, {y} lies in the square"))
}

pub fn coverage(distance: f64) -> f64 {
    ((0.5 - distance) * 256.0).clamp(0.0, 255.0)
}

pub fn assert_matches(canvas: &Canvas<'_>, slack: f64, distance: impl Fn(f64, f64) -> f64) {
    for (x, y, inside) in every_pixel() {
        let expected = if inside {
            coverage(distance(f64::from(x) + 0.5, f64::from(y) + 0.5))
        } else {
            0.0
        };
        let painted = f64::from(at(canvas, x, y));
        assert!(
            (painted - expected).abs() <= slack,
            "pixel {x}, {y} has {painted} and the shape gives {expected:.1}"
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Painted {
    pub left: u16,
    pub top: u16,
    pub right: u16,
    pub bottom: u16,
}

pub fn painted(canvas: &Canvas<'_>, ground: u8) -> Option<Painted> {
    every_pixel()
        .filter(|(x, y, inside)| *inside && at(canvas, *x, *y) != ground)
        .fold(None, |found: Option<Painted>, (x, y, _)| {
            Some(found.map_or(
                Painted {
                    left: x,
                    top: y,
                    right: x + 1,
                    bottom: y + 1,
                },
                |found| Painted {
                    left: found.left.min(x),
                    top: found.top.min(y),
                    right: found.right.max(x + 1),
                    bottom: found.bottom.max(y + 1),
                },
            ))
        })
}

pub fn area(canvas: &Canvas<'_>) -> f64 {
    canvas
        .pixels()
        .iter()
        .map(|pixel| f64::from(*pixel) / 255.0)
        .sum()
}

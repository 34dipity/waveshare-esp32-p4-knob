pub use device_core::angle::{Angle, Sweep};
use device_core::input::contact::Point;

use crate::canvas::SIDE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Length(i32);

impl Length {
    pub const UNITS: i32 = 256;
    pub const ZERO: Self = Self(0);
    pub const LIMIT: Self = Self(1 << 22);

    const fn bounded(units: i32) -> Self {
        if units > Self::LIMIT.0 {
            Self::LIMIT
        } else if units < -Self::LIMIT.0 {
            Self(-Self::LIMIT.0)
        } else {
            Self(units)
        }
    }

    #[must_use]
    pub const fn px(pixels: i32) -> Self {
        Self::bounded(pixels.saturating_mul(Self::UNITS))
    }

    #[must_use]
    pub const fn half_px(halves: i32) -> Self {
        Self::bounded(halves.saturating_mul(Self::UNITS / 2))
    }

    #[must_use]
    pub const fn units(self) -> i32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub x: Length,
    pub y: Length,
}

impl Position {
    pub const CENTER: Self = Self::px(SIDE as i32 / 2, SIDE as i32 / 2);

    #[must_use]
    pub const fn px(x: i32, y: i32) -> Self {
        Self {
            x: Length::px(x),
            y: Length::px(y),
        }
    }

    #[must_use]
    pub const fn middle_of(point: Point) -> Self {
        Self {
            x: Length::half_px(2 * point.x as i32 + 1),
            y: Length::half_px(2 * point.y as i32 + 1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rectangle {
    pub left: Length,
    pub top: Length,
    pub width: Length,
    pub height: Length,
}

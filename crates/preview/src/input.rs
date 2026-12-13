use crate::board::Turn;
use device_core::input::contact::Point;
use device_ui::canvas::SIDE;

pub const WHEEL_PER_DETENT: f32 = 1.0;
pub const MOST_DETENTS: u32 = 4;
pub const MOST_CATCH_UP_US: u64 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Wheel {
    rest: f32,
}

impl Wheel {
    pub fn turn(&mut self, movement: f32) -> Option<(Turn, u32)> {
        if !movement.is_finite() {
            self.rest = 0.0;
            return None;
        }
        self.rest += movement;
        let whole = (self.rest.abs() / WHEEL_PER_DETENT).floor();
        if whole < 1.0 {
            return None;
        }
        let turn = if self.rest > 0.0 {
            Turn::Clockwise
        } else {
            Turn::Counterclockwise
        };
        self.rest -= whole.copysign(self.rest) * WHEEL_PER_DETENT;
        Some((turn, (whole as u32).min(MOST_DETENTS)))
    }
}

#[must_use]
pub fn point(x: f32, y: f32) -> Option<Point> {
    let side = f32::from(SIDE);
    let axis = |value: f32| (value >= 0.0 && value < side).then_some(value as u16);
    Some(Point {
        x: axis(x)?,
        y: axis(y)?,
    })
}

#[must_use]
pub const fn catch_up_us(bench_us: u64, wanted_us: u64) -> u64 {
    let behind = wanted_us.saturating_sub(bench_us);
    if behind > MOST_CATCH_UP_US {
        MOST_CATCH_UP_US
    } else {
        behind
    }
}

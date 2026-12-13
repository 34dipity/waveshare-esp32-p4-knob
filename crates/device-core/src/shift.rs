#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shift {
    x: i8,
    y: i8,
}

impl Shift {
    pub const MIDDLE: Self = Self { x: 0, y: 0 };
    pub const STEP_US: u64 = 60_000_000;
    pub const PATH: [Self; 25] = [
        Self::at(0, 0),
        Self::at(1, 0),
        Self::at(2, 0),
        Self::at(2, 1),
        Self::at(2, 2),
        Self::at(1, 2),
        Self::at(0, 2),
        Self::at(-1, 2),
        Self::at(-2, 2),
        Self::at(-2, 1),
        Self::at(-2, 0),
        Self::at(-2, -1),
        Self::at(-2, -2),
        Self::at(-1, -2),
        Self::at(0, -2),
        Self::at(1, -2),
        Self::at(2, -2),
        Self::at(2, -1),
        Self::at(1, -1),
        Self::at(0, -1),
        Self::at(-1, -1),
        Self::at(-1, 0),
        Self::at(-1, 1),
        Self::at(0, 1),
        Self::at(1, 1),
    ];

    const fn at(x: i8, y: i8) -> Self {
        Self { x, y }
    }

    #[must_use]
    pub fn after(forward_us: u64) -> Self {
        let steps = forward_us / Self::STEP_US;
        u64::try_from(Self::PATH.len())
            .ok()
            .and_then(|length| usize::try_from(steps % length).ok())
            .and_then(|index| Self::PATH.get(index))
            .copied()
            .unwrap_or(Self::MIDDLE)
    }

    #[must_use]
    pub const fn x(self) -> i8 {
        self.x
    }

    #[must_use]
    pub const fn y(self) -> i8 {
        self.y
    }
}

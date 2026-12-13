#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Angle(u16);

impl Angle {
    pub const TURN: u16 = 4096;
    pub const UNIT: i32 = 1 << 14;
    pub const TOP: Self = Self(0);

    #[must_use]
    pub const fn steps(steps: i32) -> Self {
        Self(steps.rem_euclid(Self::TURN as i32) as u16)
    }

    #[must_use]
    pub const fn degrees(degrees: i32) -> Self {
        Self::steps(steps_of(degrees.rem_euclid(DEGREES)))
    }

    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }

    #[must_use]
    pub const fn direction(self) -> (i32, i32) {
        let within = self.0 as usize % QUARTER;
        let (rise, run) = (SINES[within] as i32, SINES[QUARTER - within] as i32);
        match self.0 as usize / QUARTER {
            0 => (rise, -run),
            1 => (run, rise),
            2 => (-rise, run),
            _ => (-run, -rise),
        }
    }

    #[must_use]
    pub const fn after(self, sweep: Sweep) -> Self {
        Self::steps(self.0 as i32 + sweep.0 as i32)
    }
}

const DEGREES: i32 = 360;
const QUARTER: usize = Angle::TURN as usize / 4;
const SINES: [u16; QUARTER + 1] = sines();

const fn steps_of(degrees: i32) -> i32 {
    (degrees * Angle::TURN as i32 + DEGREES / 2) / DEGREES
}

const ORDERS: [f64; 12] = [
    1.0, 3.0, 5.0, 7.0, 9.0, 11.0, 13.0, 15.0, 17.0, 19.0, 21.0, 23.0,
];

const fn sines() -> [u16; QUARTER + 1] {
    let mut table = [0; QUARTER + 1];
    let mut step = 0;
    while step <= QUARTER {
        let turn = core::f64::consts::FRAC_PI_2 * step as f64 / QUARTER as f64;
        let (mut term, mut sum) = (turn, turn);
        let mut orders: &[f64] = &ORDERS;
        while let [order, later @ ..] = orders {
            term = -term * turn * turn / ((*order + 1.0) * (*order + 2.0));
            sum += term;
            orders = later;
        }
        table[step] = (sum * Angle::UNIT as f64 + 0.5) as u16;
        step += 1;
    }
    table
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Sweep(u16);

impl Sweep {
    pub const NONE: Self = Self(0);
    pub const TURN: Self = Self(Angle::TURN);

    #[must_use]
    pub const fn steps(steps: i32) -> Self {
        if steps <= 0 {
            Self::NONE
        } else if steps >= Angle::TURN as i32 {
            Self::TURN
        } else {
            Self(steps as u16)
        }
    }

    #[must_use]
    pub const fn degrees(degrees: i32) -> Self {
        if degrees <= 0 {
            Self::NONE
        } else if degrees >= DEGREES {
            Self::TURN
        } else {
            Self::steps(steps_of(degrees))
        }
    }

    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }
}

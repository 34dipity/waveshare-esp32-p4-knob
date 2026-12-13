#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    Charging,
    Charged,
    Discharging,
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateOfCharge(u8);

impl StateOfCharge {
    const FULL: u8 = 100;

    #[must_use]
    pub const fn new(percent: u8) -> Option<Self> {
        if percent <= Self::FULL {
            Some(Self(percent))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn percent(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Battery {
    Unread,
    Absent,
    Present {
        level: StateOfCharge,
        charge: Charge,
    },
}

use device_core::time::Micros;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settle<L> {
    taken: Option<L>,
    owed: u32,
    settle_samples: u32,
}

impl<L: Copy + PartialEq> Settle<L> {
    #[must_use]
    pub const fn new(settle_samples: u32) -> Self {
        Self {
            taken: None,
            owed: 0,
            settle_samples,
        }
    }

    #[must_use]
    pub fn due(&self, levels: L) -> bool {
        self.owed > 0 || self.taken != Some(levels)
    }

    pub fn offer(&mut self, levels: L, take: impl FnOnce() -> bool) -> Offer {
        if !self.due(levels) {
            Offer::Skipped
        } else if take() {
            self.took(levels);
            Offer::Taken
        } else {
            Offer::Lost
        }
    }

    pub fn took(&mut self, levels: L) {
        self.owed = if self.taken == Some(levels) {
            self.owed.saturating_sub(1)
        } else {
            self.settle_samples
        };
        self.taken = Some(levels);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    Skipped,
    Taken,
    Lost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Forward {
    reading: Micros,
    ahead_us: u64,
}

impl Forward {
    pub const REPAIR_JUMP_US: u64 = 100_000;

    #[must_use]
    pub const fn new() -> Self {
        Self {
            reading: Micros(0),
            ahead_us: 0,
        }
    }

    #[must_use]
    pub const fn timer(&self, at: Micros) -> Micros {
        Micros(at.0.saturating_sub(self.ahead_us))
    }

    pub const fn at(&mut self, reading: Micros) -> Micros {
        let elapsed = reading.0.saturating_sub(self.reading.0);
        let rollback = self.reading.0.saturating_sub(reading.0);
        self.ahead_us = self.ahead_us.saturating_add(rollback);
        if elapsed > Self::REPAIR_JUMP_US {
            self.ahead_us = self.ahead_us.saturating_sub(elapsed);
        }
        self.reading = reading;
        Micros(reading.0.saturating_add(self.ahead_us))
    }

    pub const fn arm(&mut self, reading: Micros, at: Micros) -> Option<Micros> {
        if self.at(reading).0 >= at.0 {
            None
        } else {
            Some(self.timer(at))
        }
    }
}

impl Default for Forward {
    fn default() -> Self {
        Self::new()
    }
}

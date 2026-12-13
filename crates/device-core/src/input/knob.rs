use crate::{
    input::switch::{Elapsed, Switch},
    time::Micros,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnobSample {
    pub at: Micros,
    pub clockwise_closed: bool,
    pub counterclockwise_closed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnobStep {
    Clockwise,
    Counterclockwise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnobTiming {
    pub hold_us: u32,
    pub spacing_us: u32,
    pub longest_gap_us: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rejections {
    pub too_soon: u32,
    pub both_closed: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnobDecoder {
    timing: KnobTiming,
    previous_at: Option<Micros>,
    clockwise: Switch,
    counterclockwise: Switch,
    since_step_us: u64,
    rejections: Rejections,
}

impl KnobDecoder {
    #[must_use]
    pub const fn new(timing: KnobTiming) -> Self {
        Self {
            timing,
            previous_at: None,
            clockwise: Switch::resting(false),
            counterclockwise: Switch::resting(false),
            since_step_us: u64::MAX,
            rejections: Rejections {
                too_soon: 0,
                both_closed: 0,
            },
        }
    }

    #[must_use]
    pub fn sample(mut self, sample: KnobSample) -> (Self, Option<KnobStep>) {
        let Some(previous_at) = self.previous_at.replace(sample.at) else {
            self.clockwise = Switch::resting(sample.clockwise_closed);
            self.counterclockwise = Switch::resting(sample.counterclockwise_closed);
            return (self, None);
        };
        let elapsed = Elapsed::between(previous_at, sample.at, self.timing.longest_gap_us);
        self.since_step_us = self.since_step_us.saturating_add(elapsed.forward_us);

        let clockwise_was_closed = self.clockwise.accepted_closed();
        let counterclockwise_was_closed = self.counterclockwise.accepted_closed();
        let (clockwise, clockwise_closes) = self.clockwise.advance(
            sample.clockwise_closed,
            elapsed.credit_us,
            self.timing.hold_us,
        );
        let (counterclockwise, counterclockwise_closes) = self.counterclockwise.advance(
            sample.counterclockwise_closed,
            elapsed.credit_us,
            self.timing.hold_us,
        );
        self.clockwise = clockwise;
        self.counterclockwise = counterclockwise;

        let candidate = match (clockwise_closes, counterclockwise_closes) {
            (false, false) => return (self, None),
            (true, false) if !counterclockwise_was_closed => KnobStep::Clockwise,
            (false, true) if !clockwise_was_closed => KnobStep::Counterclockwise,
            (true, true) | (true, false) | (false, true) => {
                self.rejections.both_closed = self.rejections.both_closed.saturating_add(1);
                return (self, None);
            }
        };
        if self.since_step_us < u64::from(self.timing.spacing_us) {
            self.rejections.too_soon = self.rejections.too_soon.saturating_add(1);
            return (self, None);
        }
        self.since_step_us = 0;
        (self, Some(candidate))
    }

    #[must_use]
    pub const fn rejections(self) -> Rejections {
        self.rejections
    }

    #[must_use]
    pub const fn timing(self) -> KnobTiming {
        self.timing
    }
}

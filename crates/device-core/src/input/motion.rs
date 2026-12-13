use crate::time::Micros;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionSample {
    pub at: Micros,
    pub x: i16,
    pub y: i16,
    pub z: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionTuning {
    pub threshold: u32,
    pub still_us: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Motion {
    tuning: MotionTuning,
    reference: Option<MotionSample>,
}

impl Motion {
    #[must_use]
    pub const fn new(tuning: MotionTuning) -> Self {
        Self {
            tuning,
            reference: None,
        }
    }

    #[must_use]
    pub fn sample(self, sample: MotionSample) -> (Self, bool) {
        let Some(reference) = self.reference else {
            return (self.from(sample), false);
        };
        if distance(reference, sample) <= self.tuning.threshold {
            return (self, false);
        }
        let still = sample.at.forward_since(reference.at) >= self.tuning.still_us;
        (self.from(sample), still)
    }

    const fn from(self, reference: MotionSample) -> Self {
        Self {
            reference: Some(reference),
            ..self
        }
    }
}

fn distance(from: MotionSample, to: MotionSample) -> u32 {
    [(from.x, to.x), (from.y, to.y), (from.z, to.z)]
        .into_iter()
        .map(|(before, after)| (i32::from(after) - i32::from(before)).unsigned_abs())
        .sum()
}

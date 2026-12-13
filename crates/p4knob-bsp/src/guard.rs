pub const PERIOD_US: u32 = 500;
pub const TAIL_US: u64 = 200_000;

#[derive(Debug, Eq, PartialEq)]
pub struct Counter {
    cycles: u32,
    ticks: [u64; 2],
    per_us: core::num::NonZeroU32,
}

impl Counter {
    pub fn new(cycles: u32, ticks: [u64; 2], per_us: u32) -> Option<Self> {
        if per_us > u32::MAX / 16 + 1 {
            return None;
        }
        Some(Self {
            cycles,
            ticks,
            per_us: core::num::NonZeroU32::new(per_us)?,
        })
    }
    #[inline(always)]
    pub fn sample(&mut self, cycles: u32, ticks: [u64; 2]) -> [Option<u64>; 2] {
        let elapsed = cycles.wrapping_sub(self.cycles);
        self.cycles = cycles;
        let advance = u64::from(elapsed / self.per_us.get()) * 16
            + u64::from((elapsed % self.per_us.get()).wrapping_mul(16) / self.per_us.get());
        core::array::from_fn(|i| {
            if ticks[i] < self.ticks[i] {
                self.ticks[i] = self.ticks[i].wrapping_add(advance);
                Some(self.ticks[i])
            } else {
                self.ticks[i] = ticks[i];
                None
            }
        })
    }
}

#[derive(Default)]
pub struct Guard {
    running: bool,
    until: Option<u64>,
}
impl Guard {
    pub fn hold(
        &mut self,
        sample: impl FnOnce() -> Option<Counter>,
        start: impl FnOnce(Counter) -> bool,
    ) -> bool {
        self.until = None;
        self.running = self.running || sample().is_some_and(start);
        self.running
    }
    pub fn release(&mut self, now: u64) -> bool {
        if !self.running {
            return false;
        }
        self.until = Some(now.saturating_add(TAIL_US));
        true
    }
    pub fn stop(&mut self, now: u64, stop: impl FnOnce() -> bool) -> bool {
        if !self.until.is_some_and(|end| now >= end) || !stop() {
            return false;
        }
        self.running = false;
        self.until = None;
        true
    }
}

pub const PERIOD_US: u32 = 500;
pub const TAIL_US: u64 = 200_000;

#[derive(Debug, Eq, PartialEq)]
pub struct Counter;

impl Counter {
    pub fn new(_cycles: u32, _ticks: [u64; 2], _per_us: u32) -> Option<Self> {
        None
    }
    pub fn sample(&mut self, _cycles: u32, _ticks: [u64; 2]) -> [Option<u64>; 2] {
        [None, None]
    }
}

#[derive(Default)]
pub struct Guard {
    running: bool,
}
impl Guard {
    pub fn hold(&mut self, _start: impl FnOnce() -> bool) -> bool {
        self.running
    }
    pub fn release(&mut self, _now: u64) -> bool {
        false
    }
    pub fn stop(&mut self, _now: u64, _stop: impl FnOnce() -> bool) -> bool {
        false
    }
}

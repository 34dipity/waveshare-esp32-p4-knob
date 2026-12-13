use core::{
    cell::Cell,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use critical_section::Mutex;
use device_core::time::Micros;
use device_runtime::ports::Timebase;
use embassy_time::{Instant, Timer};
use p4knob_bsp::sampling::Forward;

static CLOCK: Mutex<Cell<Forward>> = Mutex::new(Cell::new(Forward::new()));
static WAITS: AtomicU32 = AtomicU32::new(0);

#[must_use]
pub fn waits() -> u32 {
    WAITS.load(Ordering::Relaxed)
}

#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the clock rule reads the timer here alone"
)]
pub fn now() -> Micros {
    critical_section::with(|section| {
        let reading = Micros(Instant::now().as_micros());
        let cell = CLOCK.borrow(section);
        let mut clock = cell.get();
        let at = clock.at(reading);
        cell.set(clock);
        at
    })
}

#[must_use]
pub fn since(earlier: Micros) -> Duration {
    Duration::from_micros(now().forward_since(earlier))
}

#[expect(
    clippy::disallowed_methods,
    reason = "the clock rule reads the timer here alone"
)]
fn arm(at: Micros) -> Option<Instant> {
    critical_section::with(|section| {
        let reading = Micros(Instant::now().as_micros());
        let cell = CLOCK.borrow(section);
        let mut clock = cell.get();
        let next = clock.arm(reading, at);
        cell.set(clock);
        next.map(|reading| Instant::from_micros(reading.0))
    })
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemTime;

impl Timebase for SystemTime {
    fn now(&self) -> Micros {
        now()
    }

    fn wait_until(&self, at: Micros) -> impl Future<Output = ()> {
        WAITS.fetch_add(1, Ordering::Relaxed);
        async move {
            while let Some(reading) = arm(at) {
                Timer::at(reading).await;
            }
        }
    }
}

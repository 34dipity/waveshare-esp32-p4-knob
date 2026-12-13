use crate::ports::Timebase;
use device_core::time::Micros;

pub const RESTART_PAUSE_US: u64 = 1_000_000;

pub async fn pause(time: &impl Timebase, duration_us: u64) {
    time.wait_until(Micros(time.now().0.saturating_add(duration_us)))
        .await;
}

pub async fn pause_ms(time: &impl Timebase, duration_ms: u16) {
    pause(time, u64::from(duration_ms) * 1_000).await;
}

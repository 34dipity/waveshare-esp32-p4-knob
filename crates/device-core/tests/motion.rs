use device_core::{
    input::motion::{Motion, MotionSample, MotionTuning},
    time::Micros,
};

const TUNING: MotionTuning = MotionTuning {
    threshold: 400,
    still_us: 5_000_000,
};

const fn reading(at_ms: u64, x: i16, y: i16, z: i16) -> MotionSample {
    MotionSample {
        at: Micros(at_ms * 1_000),
        x,
        y,
        z,
    }
}

fn moved(readings: &[MotionSample]) -> Vec<bool> {
    let mut motion = Motion::new(TUNING);
    readings
        .iter()
        .map(|sample| {
            let (next, moved) = motion.sample(*sample);
            motion = next;
            moved
        })
        .collect()
}

#[test]
fn the_first_reading_sets_the_reference_and_never_counts() {
    assert_eq!(moved(&[reading(9_000, 0, 0, 4096)]), [false]);
}

#[test]
fn a_difference_past_the_threshold_after_five_still_seconds_counts_once() {
    assert_eq!(
        moved(&[
            reading(0, 0, 0, 4096),
            reading(4_900, 0, 0, 4096),
            reading(5_000, 0, 1_000, 4096),
            reading(5_100, 0, 2_000, 4096),
            reading(10_100, 0, 2_000, 4096),
            reading(10_200, 0, 0, 4096),
        ]),
        [false, false, true, false, false, true]
    );
}

#[test]
fn a_difference_at_the_threshold_stays_still() {
    assert_eq!(
        moved(&[
            reading(0, 0, 0, 0),
            reading(5_000, 400, 0, 0),
            reading(5_100, 401, 0, 0),
        ]),
        [false, false, true]
    );
}

#[test]
fn the_axes_add_their_differences() {
    assert_eq!(
        moved(&[reading(0, 0, 0, 0), reading(5_000, 134, -134, 133)]),
        [false, true]
    );
    assert_eq!(
        moved(&[reading(0, 0, 0, 0), reading(5_000, 133, -134, 133)]),
        [false, false]
    );
}

#[test]
fn the_still_period_runs_from_the_reading_that_set_the_reference() {
    assert_eq!(
        moved(&[reading(1_000, 0, 0, 0), reading(5_999, 0, 0, 900)]),
        [false, false]
    );
    assert_eq!(
        moved(&[reading(1_000, 0, 0, 0), reading(6_000, 0, 0, 900)]),
        [false, true]
    );
}

#[test]
fn a_device_that_keeps_moving_never_counts() {
    let shaken: Vec<MotionSample> = (0..600_u64)
        .map(|tenth| {
            let swing = if tenth % 2 == 0 { 300 } else { -300 };
            reading(tenth * 100, swing, 0, 4096)
        })
        .collect();
    assert!(moved(&shaken).iter().all(|moved| !moved));
}

#[test]
fn a_slow_tilt_counts_once_its_sum_passes_the_threshold() {
    let tilt = (0..12_i16).map(|step| {
        reading(
            5_000 + u64::from(step.unsigned_abs()) * 100,
            0,
            step * 100,
            4096,
        )
    });
    let readings: Vec<MotionSample> = core::iter::once(reading(0, 0, 0, 4096))
        .chain(tilt)
        .collect();
    let moved = moved(&readings);
    assert_eq!(moved.iter().filter(|moved| **moved).count(), 1);
    assert_eq!(moved.iter().position(|moved| *moved), Some(6));
}

#[test]
fn both_ends_of_the_range_count_without_an_overflow() {
    assert_eq!(
        moved(&[
            reading(0, i16::MIN, i16::MIN, i16::MIN),
            reading(5_000, i16::MAX, i16::MAX, i16::MAX),
            reading(10_000, i16::MIN, i16::MIN, i16::MIN),
        ]),
        [false, true, true]
    );
}

#[test]
fn a_reading_before_the_reference_never_counts() {
    assert_eq!(
        moved(&[reading(9_000, 0, 0, 0), reading(1_000, 0, 0, 4096)]),
        [false, false]
    );
}

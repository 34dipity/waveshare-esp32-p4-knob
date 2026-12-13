use p4knob_bsp::guard::{Counter, Guard, PERIOD_US, TAIL_US};

#[test]
fn every_backward_counter_uses_the_processor_elapsed_time_even_across_a_wrap() {
    assert_eq!(PERIOD_US, 500);
    assert_eq!(Counter::new(0, [1, 2], 0), None);
    let Some(mut timer) = Counter::new(u32::MAX - 199_999, [2_000_000, 500_000], 400) else {
        unreachable!()
    };
    assert_eq!(timer.sample(0, [123, 508_000]), [Some(2_008_000), None]);
    assert_eq!(
        timer.sample(200_000, [2_008_000, 500_000]),
        [None, Some(516_000)]
    );
    assert_eq!(
        timer.sample(400_000, [0, 0]),
        [Some(2_016_000), Some(524_000)]
    );
    assert_eq!(timer.sample(600_000, [3_000_000, 900_000]), [None, None]);
    assert_eq!(
        timer.sample(800_000, [1, 2]),
        [Some(3_008_000), Some(908_000)]
    );
}

#[test]
fn the_motor_requires_a_running_timer_and_stale_stops_cannot_shorten_a_tail() {
    assert_eq!(TAIL_US, 200_000);
    let sample = || Counter::new(0, [0, 0], 400);
    let mut guard = Guard::default();
    let mut calls = 0;
    assert!(!guard.hold(sample, |_| {
        calls += 1;
        false
    }));
    assert!(!guard.release(5));
    assert!(!guard.stop(300_000, || unreachable!()));
    assert!(guard.hold(sample, |_| {
        calls += 1;
        true
    }));
    assert!(guard.release(30));
    assert!(!guard.stop(200_029, || unreachable!()));
    assert!(guard.hold(sample, |_| unreachable!()));
    assert!(!guard.stop(200_030, || unreachable!()));
    assert!(guard.release(220_000));
    assert!(!guard.stop(220_000, || unreachable!()));
    assert!(!guard.stop(419_999, || unreachable!()));
    assert!(!guard.stop(420_000, || false));
    assert!(guard.stop(420_001, || true));
    assert!(!guard.stop(430_000, || unreachable!()));
    assert!(guard.hold(sample, |_| {
        calls += 1;
        true
    }));
    assert_eq!(calls, 3);
}

#[test]
fn corrections_keep_the_fraction_and_reject_unrepresentable_tick_scales() {
    for per_us in [80, 160, 360, 400, u32::MAX / 16 + 1] {
        let Some(mut timer) = Counter::new(0, [10, 20], per_us) else {
            unreachable!()
        };
        let cycles = per_us + per_us * 3 / 4;
        assert_eq!(timer.sample(cycles, [0, 1]), [Some(38), Some(48)]);
        assert_eq!(timer.sample(cycles + 1, [1, 1]), [Some(38), Some(48)]);
    }
    for invalid in [u32::MAX / 16 + 2, u32::MAX] {
        assert_eq!(Counter::new(0, [10, 20], invalid), None);
    }
}

#[test]
fn an_invalid_clock_cannot_start_the_timer_or_leave_a_tail() {
    let mut guard = Guard::default();
    let mut calls = 0;
    for scale in [0, u32::MAX / 16 + 2, u32::MAX] {
        assert!(!guard.hold(
            || Counter::new(0, [10, 20], scale),
            |_| {
                calls += 1;
                true
            }
        ));
        assert_eq!(calls, 0);
        assert!(!guard.release(10));
        assert!(!guard.stop(TAIL_US + 10, || unreachable!()));
    }
    assert!(guard.hold(
        || Counter::new(0, [10, 20], 400),
        |_| {
            calls += 1;
            true
        }
    ));
    assert_eq!(calls, 1);
    assert!(guard.hold(|| unreachable!(), |_| unreachable!()));
}

use device_core::{
    input::knob::{KnobDecoder, KnobSample, KnobStep, KnobTiming, Rejections},
    time::Micros,
};

const TIMING: KnobTiming = KnobTiming {
    hold_us: 2_000,
    spacing_us: 12_000,
    longest_gap_us: 1_000,
};
const SAMPLE_PERIOD: u64 = 500;
const START: u64 = 10_000_000;
const DETENT: u64 = 5_000;
const REST: u64 = 20_000;
const SETTLE: u64 = 13_000;
const OPEN: (bool, bool) = (false, false);
const CLOCKWISE: (bool, bool) = (true, false);
const COUNTERCLOCKWISE: (bool, bool) = (false, true);
const BOTH: (bool, bool) = (true, true);

struct Bench {
    decoder: KnobDecoder,
    at: u64,
    steps: Vec<KnobStep>,
}

impl Bench {
    fn new() -> Self {
        let mut bench = Self {
            decoder: KnobDecoder::new(TIMING),
            at: START,
            steps: Vec::new(),
        };
        bench.feed(OPEN);
        bench
    }

    fn feed(&mut self, (clockwise_closed, counterclockwise_closed): (bool, bool)) -> bool {
        let (decoder, step) = self.decoder.sample(KnobSample {
            at: Micros(self.at),
            clockwise_closed,
            counterclockwise_closed,
        });
        self.decoder = decoder;
        self.steps.extend(step);
        step.is_some()
    }

    fn hold(&mut self, levels: (bool, bool), micros: u64) -> Vec<u64> {
        let mut completed = Vec::new();
        let mut offset = 0;
        while offset < micros {
            if self.feed(levels) {
                completed.push(offset);
            }
            offset += SAMPLE_PERIOD;
            self.at += SAMPLE_PERIOD;
        }
        completed
    }

    fn skip(&mut self, micros: i64) {
        self.at = self.at.saturating_add_signed(micros);
    }

    fn rejections(&self) -> Rejections {
        self.decoder.rejections()
    }
}

#[test]
fn elapsed_time_counts_forward_differences_alone() {
    assert_eq!(Micros(1_500).forward_since(Micros(1_000)), 500);
    assert_eq!(Micros(1_000).forward_since(Micros(1_000)), 0);
    assert_eq!(Micros(1_000).forward_since(Micros(1_500)), 0);
    assert_eq!(Micros(u64::MAX).forward_since(Micros(0)), u64::MAX);
}

#[test]
fn a_detent_emits_one_step_in_its_direction() {
    for (levels, step) in [
        (CLOCKWISE, KnobStep::Clockwise),
        (COUNTERCLOCKWISE, KnobStep::Counterclockwise),
    ] {
        let mut bench = Bench::new();
        assert_eq!(bench.hold(levels, DETENT), [u64::from(TIMING.hold_us)]);
        bench.hold(OPEN, REST);
        assert_eq!(bench.steps, [step]);
        assert_eq!(bench.rejections(), Rejections::default());
    }
}

#[test]
fn every_detent_of_a_turn_emits_its_own_step() {
    let mut bench = Bench::new();
    for _ in 0..5 {
        bench.hold(CLOCKWISE, DETENT);
        bench.hold(OPEN, REST);
    }
    for _ in 0..3 {
        bench.hold(COUNTERCLOCKWISE, DETENT);
        bench.hold(OPEN, REST);
    }
    assert_eq!(bench.steps.len(), 8);
    assert!(
        bench.steps[..5]
            .iter()
            .all(|step| *step == KnobStep::Clockwise)
    );
    assert!(
        bench.steps[5..]
            .iter()
            .all(|step| *step == KnobStep::Counterclockwise)
    );
}

#[test]
fn a_closure_that_ends_at_the_hold_emits_nothing() {
    let mut bench = Bench::new();
    for closure in [SAMPLE_PERIOD, 900, u64::from(TIMING.hold_us)] {
        bench.hold(CLOCKWISE, closure);
        bench.hold(OPEN, REST);
    }
    assert_eq!(bench.steps, []);
    assert_eq!(bench.rejections(), Rejections::default());
}

#[test]
fn repeated_bounce_never_adds_up_to_a_step() {
    let mut bench = Bench::new();
    for _ in 0..20 {
        bench.hold(CLOCKWISE, 900);
        bench.hold(OPEN, SAMPLE_PERIOD);
    }
    assert_eq!(bench.steps, []);
}

#[test]
fn a_switch_that_starts_closed_emits_nothing_until_it_closes_again() {
    let mut bench = Bench {
        decoder: KnobDecoder::new(TIMING),
        at: START,
        steps: Vec::new(),
    };
    bench.hold(CLOCKWISE, DETENT);
    bench.hold(OPEN, REST);
    assert_eq!(bench.steps, []);
    bench.hold(CLOCKWISE, DETENT);
    assert_eq!(bench.steps, [KnobStep::Clockwise]);
}

#[test]
fn a_brief_opening_inside_a_closure_emits_no_second_step() {
    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, 3_000);
    bench.hold(OPEN, 900);
    bench.hold(CLOCKWISE, 3_000);
    bench.hold(OPEN, REST);
    assert_eq!(bench.steps, [KnobStep::Clockwise]);
    assert_eq!(bench.rejections(), Rejections::default());
}

#[test]
fn the_opposite_switch_brushing_at_release_emits_nothing() {
    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, DETENT);
    bench.hold(COUNTERCLOCKWISE, 900);
    bench.hold(OPEN, REST);
    assert_eq!(bench.steps, [KnobStep::Clockwise]);
    assert_eq!(bench.rejections(), Rejections::default());
}

#[test]
fn a_step_inside_the_spacing_is_rejected_and_counted() {
    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, 3_000);
    bench.hold(OPEN, 3_000);
    bench.hold(CLOCKWISE, 3_000);
    bench.hold(OPEN, REST);
    assert_eq!(bench.steps, [KnobStep::Clockwise]);
    assert_eq!(
        bench.rejections(),
        Rejections {
            too_soon: 1,
            both_closed: 0
        }
    );
    bench.hold(COUNTERCLOCKWISE, DETENT);
    assert_eq!(
        bench.steps,
        [KnobStep::Clockwise, KnobStep::Counterclockwise]
    );
}

#[test]
fn the_spacing_runs_from_the_previous_step_to_the_next_one() {
    let spacing = u64::from(TIMING.spacing_us);
    for (pause, expected) in [(spacing - SAMPLE_PERIOD, 1), (spacing, 2)] {
        let mut bench = Bench::new();
        bench.hold(CLOCKWISE, 3_000);
        bench.hold(OPEN, pause - 3_000);
        bench.hold(CLOCKWISE, 3_000);
        assert_eq!(bench.steps.len(), expected, "pause {pause}");
    }
}

#[test]
fn a_long_idle_gap_without_samples_admits_the_next_detent() {
    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, DETENT);
    bench.hold(OPEN, 3_000);
    bench.skip(300_000);
    bench.hold(CLOCKWISE, DETENT);
    assert_eq!(bench.steps, [KnobStep::Clockwise, KnobStep::Clockwise]);
    assert_eq!(bench.rejections(), Rejections::default());
}

#[test]
fn no_step_while_both_switches_hold_closed() {
    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, DETENT);
    bench.hold(BOTH, REST);
    bench.hold(OPEN, REST);
    assert_eq!(bench.steps, [KnobStep::Clockwise]);
    assert_eq!(
        bench.rejections(),
        Rejections {
            too_soon: 0,
            both_closed: 1
        }
    );

    let mut bench = Bench::new();
    bench.hold(COUNTERCLOCKWISE, DETENT);
    bench.hold(BOTH, REST);
    bench.hold(OPEN, REST);
    assert_eq!(
        bench.steps,
        [KnobStep::Counterclockwise],
        "the clockwise switch closes while the other one holds closed"
    );
    assert_eq!(
        bench.rejections(),
        Rejections {
            too_soon: 0,
            both_closed: 1
        }
    );

    let mut bench = Bench::new();
    bench.hold(BOTH, REST);
    bench.hold(OPEN, REST);
    assert_eq!(bench.steps, []);
    assert_eq!(
        bench.rejections(),
        Rejections {
            too_soon: 0,
            both_closed: 1
        }
    );
}

#[test]
fn a_backward_timestamp_keeps_the_hold_and_adds_no_time() {
    let mut bench = Bench::new();
    assert_eq!(bench.hold(CLOCKWISE, 1_500), []);
    bench.skip(-2_000_000);
    assert_eq!(bench.hold(CLOCKWISE, 3_000), [1_000]);
    assert_eq!(bench.steps, [KnobStep::Clockwise]);
}

#[test]
fn a_backward_timestamp_never_completes_a_bounce() {
    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, 500);
    bench.skip(-2_000_000);
    bench.hold(CLOCKWISE, 500);
    bench.hold(OPEN, REST);
    assert_eq!(bench.steps, []);
}

#[test]
fn a_backward_timestamp_after_a_step_keeps_the_knob_live() {
    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, DETENT);
    bench.skip(-2_000_000);
    bench.hold(OPEN, REST);
    bench.hold(CLOCKWISE, DETENT);
    bench.hold(OPEN, REST);
    bench.hold(COUNTERCLOCKWISE, DETENT);
    assert_eq!(
        bench.steps,
        [
            KnobStep::Clockwise,
            KnobStep::Clockwise,
            KnobStep::Counterclockwise
        ]
    );
    assert_eq!(bench.rejections(), Rejections::default());
}

#[test]
fn a_backward_timestamp_opens_no_early_step_inside_the_spacing() {
    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, 3_000);
    bench.skip(-2_000_000);
    bench.hold(OPEN, 3_000);
    bench.hold(CLOCKWISE, 3_000);
    assert_eq!(bench.steps, [KnobStep::Clockwise]);
    assert_eq!(bench.rejections().too_soon, 1);
}

#[test]
fn a_backward_timestamp_after_a_sampled_spacing_admits_the_next_detent() {
    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, DETENT);
    bench.hold(OPEN, SETTLE);
    bench.skip(-2_000_000);
    bench.hold(COUNTERCLOCKWISE, DETENT);
    bench.hold(OPEN, SETTLE);
    bench.skip(-507);
    bench.hold(CLOCKWISE, DETENT);
    assert_eq!(
        bench.steps,
        [
            KnobStep::Clockwise,
            KnobStep::Counterclockwise,
            KnobStep::Clockwise
        ]
    );
    assert_eq!(bench.rejections(), Rejections::default());
}

#[test]
fn a_backward_timestamp_proves_no_spacing() {
    for open in [1_000, 3_000] {
        let mut bench = Bench::new();
        bench.hold(CLOCKWISE, DETENT);
        bench.hold(OPEN, open);
        bench.skip(-2_000_000);
        bench.hold(COUNTERCLOCKWISE, 3_000);
        assert_eq!(bench.steps, [KnobStep::Clockwise], "open {open}");
        assert_eq!(bench.rejections().too_soon, 1, "open {open}");
    }
}

#[test]
fn a_forward_leap_adds_at_most_the_longest_trusted_gap_to_a_hold() {
    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, SAMPLE_PERIOD);
    bench.skip(2_000_000);
    assert_eq!(bench.hold(CLOCKWISE, 3_000), [1_000]);

    let mut bench = Bench::new();
    bench.hold(CLOCKWISE, SAMPLE_PERIOD);
    bench.skip(2_000_000);
    bench.hold(CLOCKWISE, SAMPLE_PERIOD);
    bench.hold(OPEN, REST);
    assert_eq!(bench.steps, []);
}

#[test]
fn sparse_samples_earn_the_hold_one_trusted_gap_at_a_time() {
    let mut bench = Bench::new();
    bench.feed(CLOCKWISE);
    bench.skip(i64::from(TIMING.hold_us));
    assert!(!bench.feed(CLOCKWISE));
    bench.skip(i64::from(TIMING.hold_us));
    assert!(bench.feed(CLOCKWISE));
}

use device_core::{
    input::knob::{KnobDecoder, KnobSample, KnobStep},
    time::Micros,
};
use p4knob_bsp::{
    sampling::{Forward, Offer, Settle},
    timing::{KNOB_SAMPLE_US, KNOB_SETTLE_SAMPLES, TUNING},
};

const START_US: u64 = 40_000_000;
const BURSTS: usize = 4;
const DETENTS_IN_A_BURST: usize = 5;
const CLOSED_READS: usize = 12;
const OPEN_READS: usize = 28;
const PAUSE_READS: usize = 1_000;

const REST_READS: usize = 100;

fn trace() -> Vec<bool> {
    let detent = [[true; CLOSED_READS].as_slice(), &[false; OPEN_READS]].concat();
    let burst = [
        detent.repeat(DETENTS_IN_A_BURST),
        Vec::from([false; PAUSE_READS]),
    ]
    .concat();
    [Vec::from([false; REST_READS]), burst.repeat(BURSTS)].concat()
}

struct Decoded {
    steps: usize,
    queued: usize,
    reads: usize,
    last: u64,
}

fn decoded(timer: impl Fn(usize) -> u64) -> Decoded {
    let mut clock = Forward::new();
    let mut rule = Settle::new(KNOB_SETTLE_SAMPLES);
    let mut decoder = KnobDecoder::new(TUNING.knob);
    let trace = trace();
    let (mut steps, mut queued, mut last) = (0, 0, 0);
    for (read, closed) in trace.iter().copied().enumerate() {
        let at = clock.at(Micros(timer(read)));
        last = at.0;
        if rule.offer((closed, false), || true) == Offer::Taken {
            queued += 1;
            let (next, step) = decoder.sample(KnobSample {
                at,
                clockwise_closed: closed,
                counterclockwise_closed: false,
            });
            decoder = next;
            assert_ne!(step, Some(KnobStep::Counterclockwise));
            steps += usize::from(step.is_some());
        }
    }
    Decoded {
        steps,
        queued,
        reads: trace.len(),
        last,
    }
}

fn steady(read: usize) -> u64 {
    START_US + u64::try_from(read).unwrap_or(u64::MAX) * u64::from(KNOB_SAMPLE_US)
}

#[test]
fn a_turning_knob_gives_one_step_for_each_detent_behind_the_settle_rule() {
    let decoded = decoded(steady);
    assert_eq!(decoded.steps, BURSTS * DETENTS_IN_A_BURST);
    assert!(
        decoded.queued * 2 < decoded.reads,
        "the settle rule queued {} of {} reads",
        decoded.queued,
        decoded.reads
    );
}

#[test]
fn a_timer_that_steps_back_by_seconds_loses_no_detent() {
    let detent = CLOSED_READS + OPEN_READS;
    let burst = DETENTS_IN_A_BURST * detent + PAUSE_READS;
    let steps_back = [
        REST_READS + DETENTS_IN_A_BURST * detent + PAUSE_READS / 2,
        REST_READS + burst + 2 * detent + CLOSED_READS / 2,
        REST_READS + 2 * burst + 3 * detent + CLOSED_READS + OPEN_READS / 2,
    ];
    let disturbed = |read: usize| {
        let back = steps_back.iter().filter(|step| **step <= read).count();
        steady(read) - 3_000_000 * u64::try_from(back).unwrap_or(0)
    };
    assert!(disturbed(steps_back[0]) < disturbed(steps_back[0] - 1));
    assert_eq!(decoded(disturbed).steps, BURSTS * DETENTS_IN_A_BURST);
}

#[test]
fn a_step_back_that_the_guard_repairs_loses_no_detent_and_leaves_no_leap() {
    let detent = CLOSED_READS + OPEN_READS;
    let burst = DETENTS_IN_A_BURST * detent + PAUSE_READS;
    let dips = [
        REST_READS + 2 * detent + CLOSED_READS / 2,
        REST_READS + burst + PAUSE_READS / 3,
        REST_READS + 3 * burst + 4 * detent + CLOSED_READS + 3,
    ];
    let repaired = |read: usize| {
        if dips.contains(&read) {
            steady(read) - 3_000_000
        } else {
            steady(read)
        }
    };
    let decoded = decoded(repaired);
    assert_eq!(decoded.steps, BURSTS * DETENTS_IN_A_BURST);
    let end = steady(decoded.reads - 1);
    assert!(
        decoded.last <= end + u64::from(KNOB_SAMPLE_US),
        "the clock ended {} µs ahead of the timer",
        decoded.last - end
    );
}

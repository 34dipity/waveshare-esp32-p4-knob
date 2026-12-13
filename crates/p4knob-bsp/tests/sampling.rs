use device_core::time::Micros;
use p4knob_bsp::sampling::{Forward, Offer, Settle};

fn entered(settle_samples: u32, levels: &[u8]) -> Vec<bool> {
    let mut rule = Settle::new(settle_samples);
    levels
        .iter()
        .map(|level| {
            let due = rule.due(*level);
            if due {
                rule.took(*level);
            }
            due
        })
        .collect()
}

#[test]
fn the_first_sample_enters_with_the_settle_samples_after_it() {
    assert_eq!(
        entered(3, &[0; 7]),
        [true, true, true, true, false, false, false]
    );
    assert_eq!(entered(0, &[0; 3]), [true, false, false]);
}

#[test]
fn a_changed_sample_enters_with_the_settle_samples_after_it() {
    assert_eq!(
        entered(2, &[0, 0, 0, 0, 1, 1, 1, 1, 1]),
        [true, true, true, false, true, true, true, false, false]
    );
}

#[test]
fn a_change_within_the_settle_samples_starts_them_again() {
    assert_eq!(
        entered(2, &[0, 0, 0, 0, 1, 0, 0, 0, 0]),
        [true, true, true, false, true, true, true, true, false]
    );
}

#[test]
fn an_unchanged_sample_after_the_settle_samples_stays_out() {
    let entered = entered(2, &[1; 1_000]);
    assert_eq!(entered.iter().filter(|entered| **entered).count(), 3);
    assert_eq!(entered[..4], [true, true, true, false]);
}

#[test]
fn a_sample_without_room_counts_as_none() {
    let mut rule = Settle::new(2);
    for _ in 0..3 {
        assert!(rule.due(0));
        rule.took(0);
    }
    assert!(!rule.due(0));

    for _ in 0..5 {
        assert!(rule.due(1), "a changed sample without room has to stay due");
    }
    for _ in 0..3 {
        assert!(rule.due(1), "the settle samples have to follow in full");
        rule.took(1);
    }
    assert!(!rule.due(1));

    assert!(rule.due(0));
    rule.took(0);
    for _ in 0..4 {
        assert!(rule.due(0), "a settle sample without room has to stay due");
    }
    rule.took(0);
    rule.took(0);
    assert!(!rule.due(0));

    assert!(rule.due(1));
    assert!(
        !rule.due(0),
        "levels that returned to the taken ones while the queue was full leave nothing due"
    );
}

#[test]
fn an_offer_reaches_the_queue_for_a_due_sample_alone_and_counts_a_refusal_as_lost() {
    let mut rule = Settle::new(1);
    let mut asked = 0;
    let room = |asked: &mut u32| {
        *asked += 1;
        true
    };
    assert_eq!(rule.offer(0, || room(&mut asked)), Offer::Taken);
    assert_eq!(rule.offer(0, || room(&mut asked)), Offer::Taken);
    assert_eq!(rule.offer(0, || room(&mut asked)), Offer::Skipped);
    assert_eq!(asked, 2, "a sample that is not due reached the queue");
    assert_eq!(rule.offer(1, || false), Offer::Lost);
    assert_eq!(rule.offer(1, || false), Offer::Lost);
    assert_eq!(rule.offer(1, || true), Offer::Taken);
    assert_eq!(
        rule.offer(1, || true),
        Offer::Taken,
        "the settle sample has to follow a sample that found room late"
    );
    assert_eq!(rule.offer(1, || true), Offer::Skipped);
}

fn given(timer: &[u64]) -> Vec<u64> {
    let mut clock = Forward::new();
    timer
        .iter()
        .map(|reading| clock.at(Micros(*reading)).0)
        .collect()
}

#[test]
fn the_clock_runs_on_while_the_timer_stays_back() {
    assert_eq!(
        given(&[
            1_000_000, 4_000_000, 1_000_000, 1_000_500, 1_001_000, 1_001_250
        ]),
        [
            4_000_000 - 3_000_000,
            4_000_000,
            4_000_000,
            4_000_500,
            4_001_000,
            4_001_250
        ],
        "a step back repeats one instant, and the clock then runs on with the timer"
    );
    assert_eq!(
        given(&[100, 250, 240, 10, 251]),
        [100, 250, 250, 250, 491],
        "small steps add up to the lead of the clock"
    );
    assert_eq!(Forward::default(), Forward::new());
}

#[test]
fn a_step_that_the_guard_repairs_at_the_next_reading_leaves_no_leap() {
    assert_eq!(
        given(&[4_000_000, 1_000_000, 4_000_500, 4_001_000]),
        [4_000_000, 4_000_000, 4_000_500, 4_001_000],
        "the clock has to follow the repaired timer without the size of the step"
    );
    assert_eq!(
        given(&[4_000_000, 1_000_000, 1_000_500, 4_001_000, 4_001_500]),
        [4_000_000, 4_000_000, 4_000_500, 4_001_000, 4_001_500],
        "a repair after two readings in the dip leaves no leap either"
    );
    assert_eq!(
        given(&[
            4_000_000, 1_000_000, 4_000_500, 2_000_000, 4_001_500, 4_002_000
        ]),
        [
            4_000_000, 4_000_000, 4_000_500, 4_000_500, 4_001_500, 4_002_000
        ],
        "each of two repaired steps takes back its own lead"
    );
}

#[test]
fn a_forward_jump_without_an_earlier_step_moves_the_clock_with_the_timer() {
    assert_eq!(
        given(&[4_000_000, 4_200_000, 4_200_500]),
        [4_000_000, 4_200_000, 4_200_500]
    );
    assert_eq!(
        given(&[4_000_000, 3_900_000, 3_950_000, 3_950_500]),
        [4_000_000, 4_000_000, 4_050_000, 4_050_500],
        "a forward move within 100 ms counts as time and keeps the lead"
    );
}

#[test]
fn a_wait_that_arms_inside_a_step_arms_again_at_its_instant_after_the_repair() {
    let mut clock = Forward::new();
    assert_eq!(clock.at(Micros(99_999_800)), Micros(99_999_800));
    let at = Micros(100_019_800);
    assert_eq!(clock.arm(Micros(97_000_020), at), Some(Micros(97_020_020)));
    assert_eq!(
        clock.arm(Micros(100_000_500), at),
        Some(at),
        "the wait arms again at its instant"
    );
    assert_eq!(
        clock.arm(Micros(100_019_800), at),
        None,
        "the clock reached the instant"
    );
}

#[test]
fn the_clock_names_the_timer_reading_of_an_instant() {
    let mut clock = Forward::new();
    assert_eq!(clock.timer(Micros(700)), Micros(700));
    assert_eq!(clock.at(Micros(1_000)), Micros(1_000));
    assert_eq!(clock.at(Micros(400)), Micros(1_000));
    assert_eq!(
        clock.timer(Micros(1_500)),
        Micros(900),
        "a wait of 500 after the step back has to end 500 after the reading of that time"
    );
    assert_eq!(clock.at(Micros(900)), Micros(1_500));
    assert_eq!(
        clock.timer(Micros(100)),
        Micros(0),
        "an instant before the start of the timer names its start"
    );
}

#[test]
fn a_partial_repair_preserves_the_unrecovered_offset_above_the_jump_threshold() {
    assert_eq!(Forward::REPAIR_JUMP_US, 100_000);
    assert_eq!(
        given(&[1_000_000, 100_000, 100_000, 200_000, 300_001, 300_002]),
        [
            1_000_000, 1_000_000, 1_000_000, 1_100_000, 1_100_000, 1_100_001
        ]
    );
}

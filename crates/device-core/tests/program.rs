use device_core::{
    diagnostics::{Counted, per_second},
    time::Micros,
};

const SAMPLER_RATE: u32 = 2_000;

fn counted(at_us: u64, count: u32) -> Counted {
    Counted {
        at: Micros(at_us),
        count,
    }
}

#[test]
fn readings_one_second_apart_give_the_growth_of_the_counter() {
    assert_eq!(
        per_second(counted(0, 0), counted(1_000_000, SAMPLER_RATE)),
        Some(SAMPLER_RATE)
    );
}

#[test]
fn a_late_reading_divides_the_growth_by_the_whole_time_between_the_readings() {
    assert_eq!(
        per_second(counted(1_000_000, 2_000), counted(2_250_000, 4_500)),
        Some(SAMPLER_RATE),
        "a tick a quarter of a second late reads 2,500 more"
    );
}

#[test]
fn a_counter_that_wraps_between_two_readings_keeps_its_growth() {
    assert_eq!(
        per_second(counted(0, u32::MAX - 999), counted(1_000_000, 1_000)),
        Some(SAMPLER_RATE)
    );
}

#[test]
fn the_rate_rounds_to_the_nearest_whole_count() {
    assert_eq!(
        per_second(counted(0, 0), counted(999_700, 1_999)),
        Some(2_000),
        "1,999.6 reads a second"
    );
    assert_eq!(
        per_second(counted(0, 0), counted(1_000_400, 2_000)),
        Some(1_999),
        "1,999.2 reads a second"
    );
}

#[test]
fn readings_at_one_instant_or_out_of_order_give_no_rate() {
    assert_eq!(per_second(counted(5, 0), counted(5, 10)), None);
    assert_eq!(per_second(counted(6, 0), counted(5, 10)), None);
}

#[test]
fn a_rate_past_the_largest_count_stays_at_the_largest_count() {
    assert_eq!(
        per_second(counted(0, 0), counted(1, u32::MAX)),
        Some(u32::MAX)
    );
}

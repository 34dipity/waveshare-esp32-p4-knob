use device_core::{
    input::keys::{KeySample, KeyTiming, Presses, SideKeys},
    time::Micros,
};

const TIMING: KeyTiming = KeyTiming {
    hold_us: 10_000,
    longest_gap_us: 2_000,
};
const PERIOD: u64 = 1_000;
const START: u64 = 70_000_000;
const OPEN: (bool, bool) = (false, false);
const BOOT: (bool, bool) = (true, false);
const POWER: (bool, bool) = (false, true);
const BOTH: (bool, bool) = (true, true);
const NONE: Presses = Presses {
    boot: false,
    power: false,
};

struct Bench {
    keys: SideKeys,
    at: u64,
    boot: usize,
    power: usize,
}

impl Bench {
    fn new() -> Self {
        let mut bench = Self {
            keys: SideKeys::new(TIMING),
            at: START,
            boot: 0,
            power: 0,
        };
        bench.feed(OPEN);
        bench
    }

    fn feed(&mut self, (boot_closed, power_closed): (bool, bool)) -> Presses {
        let (keys, presses) = self.keys.sample(KeySample {
            at: Micros(self.at),
            boot_closed,
            power_closed,
        });
        self.keys = keys;
        self.boot += usize::from(presses.boot);
        self.power += usize::from(presses.power);
        presses
    }

    fn hold(&mut self, levels: (bool, bool), micros: u64) -> Vec<u64> {
        let mut pressed = Vec::new();
        let mut offset = 0;
        while offset < micros {
            if self.feed(levels) != NONE {
                pressed.push(offset);
            }
            offset += PERIOD;
            self.at += PERIOD;
        }
        pressed
    }

    fn skip(&mut self, micros: i64) {
        self.at = self.at.saturating_add_signed(micros);
    }
}

#[test]
fn a_held_key_presses_once_when_its_level_has_held() {
    let mut bench = Bench::new();
    assert_eq!(bench.hold(BOOT, 300_000), [u64::from(TIMING.hold_us)]);
    bench.hold(OPEN, 50_000);
    assert_eq!((bench.boot, bench.power), (1, 0));
    assert_eq!(bench.hold(POWER, 50_000), [u64::from(TIMING.hold_us)]);
    bench.hold(OPEN, 50_000);
    bench.hold(BOOT, 50_000);
    assert_eq!((bench.boot, bench.power), (2, 1));
}

#[test]
fn contact_bounce_presses_nothing() {
    let mut bench = Bench::new();
    for _ in 0..30 {
        bench.hold(BOOT, u64::from(TIMING.hold_us));
        bench.hold(OPEN, PERIOD);
    }
    assert_eq!((bench.boot, bench.power), (0, 0));
}

#[test]
fn a_brief_opening_inside_a_press_presses_no_second_time() {
    let mut bench = Bench::new();
    bench.hold(POWER, 50_000);
    bench.hold(OPEN, 5_000);
    bench.hold(POWER, 50_000);
    assert_eq!((bench.boot, bench.power), (0, 1));
}

#[test]
fn both_keys_can_press_with_one_sample() {
    let mut bench = Bench::new();
    assert_eq!(bench.hold(BOTH, u64::from(TIMING.hold_us)), []);
    assert_eq!(
        bench.feed(BOTH),
        Presses {
            boot: true,
            power: true
        }
    );
}

#[test]
fn a_key_that_starts_closed_presses_nothing_until_it_closes_again() {
    let mut bench = Bench {
        keys: SideKeys::new(TIMING),
        at: START,
        boot: 0,
        power: 0,
    };
    bench.hold(BOOT, 100_000);
    bench.hold(OPEN, 50_000);
    assert_eq!(bench.boot, 0);
    bench.hold(BOOT, 50_000);
    assert_eq!(bench.boot, 1);
}

#[test]
fn a_clock_fault_adds_no_early_press() {
    let mut bench = Bench::new();
    assert_eq!(bench.hold(BOOT, 5_000), []);
    bench.skip(-3_000_000);
    assert_eq!(bench.hold(BOOT, 20_000), [6_000]);

    let mut bench = Bench::new();
    bench.hold(BOOT, PERIOD);
    bench.skip(3_000_000);
    assert_eq!(bench.hold(BOOT, 20_000), [8_000]);
    assert_eq!(bench.boot, 1);
}

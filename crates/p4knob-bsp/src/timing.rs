use device_core::{
    app::{Acceleration, Tuning},
    input::{contact::GestureTiming, keys::KeyTiming, knob::KnobTiming, motion::MotionTuning},
    layout::PANEL,
};
use qmi8658::COUNTS_PER_G;

pub const KNOB_SAMPLE_US: u32 = 500;
pub const KNOB_SETTLE_SAMPLES: u32 =
    (TUNING.knob.spacing_us + TUNING.knob.longest_gap_us).div_ceil(KNOB_SAMPLE_US);
pub const KEY_SAMPLE_US: u32 = 10_000;
pub const KEY_SETTLE_SAMPLES: u32 =
    (TUNING.keys.hold_us + TUNING.keys.longest_gap_us).div_ceil(KEY_SAMPLE_US);
pub const CONTROLLER_PERIOD_US: u32 = 10_000;
pub const TICK_US: u32 = 10_000;
pub const MOTION_PERIOD_US: u32 = 100_000;
pub const MOTION: MotionTuning = MotionTuning {
    threshold: COUNTS_PER_G as u32 / 10,
    still_us: 5_000_000,
};

pub const TUNING: Tuning = Tuning {
    knob: KnobTiming {
        hold_us: 2_000,
        spacing_us: 12_000,
        longest_gap_us: 2 * KNOB_SAMPLE_US,
    },
    gestures: GestureTiming {
        long_press_us: 500_000,
        double_tap_shortest_us: 40_000,
        double_tap_longest_us: 300_000,
        slop_px: 16,
        double_tap_reach_px: 166,
        swipe_px: 80,
    },
    panel: PANEL,
    keys: KeyTiming {
        hold_us: 30_000,
        longest_gap_us: 2 * KEY_SAMPLE_US,
    },
    longest_run: 8,
    layer_return_us: 5_000_000,
    acceleration: Acceleration {
        fast_us: 80_000,
        fastest_us: 40_000,
    },
};

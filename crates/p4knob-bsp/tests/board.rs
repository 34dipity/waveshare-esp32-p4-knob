use device_core::{
    input::{
        keys::{KeySample, SideKeys},
        knob::{KnobDecoder, KnobSample, KnobStep, Rejections},
    },
    layout::PANEL,
    time::Micros,
};
use p4knob_bsp::{
    bus::{self, DEVICES, Device},
    display::{Blanking, LINK},
    timing::{
        CONTROLLER_PERIOD_US, KEY_SAMPLE_US, KEY_SETTLE_SAMPLES, KNOB_SAMPLE_US,
        KNOB_SETTLE_SAMPLES, TICK_US, TUNING,
    },
};

#[test]
fn the_bus_devices_follow_the_hardware_reference() {
    let devices: Vec<(&str, u8)> = DEVICES
        .iter()
        .map(|device| (device.name, device.address.value()))
        .collect();
    assert_eq!(
        devices,
        [
            ("audio output", 0x10),
            ("power", 0x34),
            ("audio input", 0x40),
            ("clock", 0x51),
            ("capacitive controller", 0x5A),
            ("motion sensor", 0x6B),
        ]
    );
    assert_eq!(bus::HERTZ, 400_000);
    assert_eq!(bus::shared(&DEVICES), None);
    assert!(
        DEVICES
            .iter()
            .all(|device| (0x08..=0x77).contains(&device.address.value()))
    );
}

#[test]
fn the_first_address_that_two_devices_share_is_found() {
    let devices = [
        Device::new("first", 0x10),
        Device::new("second", 0x34),
        Device::new("third", 0x34),
        Device::new("fourth", 0x10),
    ];
    assert_eq!(
        bus::shared(&devices).map(|address| address.value()),
        Some(0x10)
    );
    assert_eq!(
        bus::shared(&devices[1..]).map(|address| address.value()),
        Some(0x34)
    );
    assert_eq!(bus::shared(&devices[..2]), None);
    assert_eq!(bus::shared(&[]), None);
}

#[test]
fn the_display_link_follows_the_hardware_reference() {
    assert_eq!(LINK.side, PANEL.diameter);
    assert_eq!(
        (LINK.lanes, LINK.lane_megabits, LINK.pixel_megahertz),
        (1, 480, 16)
    );
    assert_eq!(
        LINK.horizontal,
        Blanking {
            back_porch: 32,
            pulse: 4,
            front_porch: 32
        }
    );
    assert_eq!(
        LINK.vertical,
        Blanking {
            back_porch: 12,
            pulse: 4,
            front_porch: 18
        }
    );
    assert_eq!(LINK.reference_clock_source, 0);
    assert_eq!(
        (LINK.regulator_channel, LINK.regulator_millivolts),
        (3, 2_500)
    );
}

#[test]
fn the_display_link_carries_about_sixty_frames_a_second() {
    assert_eq!(LINK.line_clocks(), 466 + 32 + 4 + 32);
    assert_eq!(LINK.frame_lines(), 466 + 12 + 4 + 18);
    let millihertz = LINK.millihertz();
    assert_eq!(millihertz, 59_925);
    let bits_per_second =
        u64::from(LINK.line_clocks()) * u64::from(LINK.frame_lines()) * u64::from(millihertz) * 16
            / 1_000;
    let capacity = u64::from(LINK.lanes) * u64::from(LINK.lane_megabits) * 1_000_000;
    assert!(
        bits_per_second < capacity,
        "{bits_per_second} of {capacity}"
    );
}

#[test]
fn the_tuning_follows_the_interaction_rules() {
    assert_eq!(TUNING.panel, PANEL);
    assert_eq!(
        (
            TUNING.knob.hold_us,
            TUNING.knob.spacing_us,
            TUNING.knob.longest_gap_us
        ),
        (2_000, 12_000, 1_000)
    );
    assert_eq!(
        (TUNING.keys.hold_us, TUNING.keys.longest_gap_us),
        (30_000, 20_000)
    );
    assert_eq!(
        (
            TUNING.gestures.long_press_us,
            TUNING.gestures.double_tap_shortest_us,
            TUNING.gestures.double_tap_longest_us
        ),
        (500_000, 40_000, 300_000)
    );
    assert_eq!(
        (
            TUNING.gestures.slop_px,
            TUNING.gestures.double_tap_reach_px,
            TUNING.gestures.swipe_px
        ),
        (16, 166, 80)
    );
    assert_eq!((TUNING.longest_run, TUNING.layer_return_us), (8, 5_000_000));
    assert_eq!(
        (TUNING.acceleration.fast_us, TUNING.acceleration.fastest_us),
        (80_000, 40_000)
    );
    assert_eq!(
        (KNOB_SAMPLE_US, KEY_SAMPLE_US, TICK_US, CONTROLLER_PERIOD_US),
        (500, 10_000, 10_000, 10_000)
    );
}

fn steps(closed_us: u64, period_us: u64, detents: u64) -> usize {
    let mut decoder = KnobDecoder::new(TUNING.knob);
    let mut steps = 0;
    let sample = u64::from(KNOB_SAMPLE_US);
    assert!(sample > 0, "the knob needs a sample period");
    let mut at = 1_000_000;
    while at < 1_000_000 + period_us * detents + period_us {
        let within = (at - 1_000_000) % period_us;
        let turning = at >= 1_000_000 + period_us;
        let (next, step) = decoder.sample(KnobSample {
            at: Micros(at),
            clockwise_closed: turning && within < closed_us,
            counterclockwise_closed: false,
        });
        decoder = next;
        steps += usize::from(step == Some(KnobStep::Clockwise));
        at += sample;
    }
    steps
}

#[test]
fn the_shortest_detent_that_the_publisher_measured_steps_once_at_the_knob_sample_period() {
    assert_eq!(steps(5_000, 12_000, 40), 40);
    assert_eq!(steps(5_000, 50_000, 10), 10);
    assert_eq!(steps(1_000, 12_000, 40), 0);
}

fn detent(decoder: &mut KnobDecoder, at: &mut u64, clockwise: bool) -> Vec<KnobStep> {
    let sample = u64::from(KNOB_SAMPLE_US);
    let closed = 5_000 / sample;
    let mut steps = Vec::new();
    for index in 0..=closed + u64::from(KNOB_SETTLE_SAMPLES) {
        let (next, step) = decoder.sample(KnobSample {
            at: Micros(*at),
            clockwise_closed: index < closed && clockwise,
            counterclockwise_closed: index < closed && !clockwise,
        });
        *decoder = next;
        steps.extend(step);
        *at += sample;
    }
    steps
}

#[test]
fn the_settle_samples_prove_the_spacing_before_the_knob_adapter_pauses() {
    let mut at = 5_000_000;
    let (mut decoder, _) = KnobDecoder::new(TUNING.knob).sample(KnobSample {
        at: Micros(at),
        clockwise_closed: false,
        counterclockwise_closed: false,
    });
    at += u64::from(KNOB_SAMPLE_US);
    let mut steps = detent(&mut decoder, &mut at, true);
    at -= 2_000_000;
    steps.extend(detent(&mut decoder, &mut at, false));
    at -= 7;
    steps.extend(detent(&mut decoder, &mut at, true));
    assert_eq!(
        steps,
        [
            KnobStep::Clockwise,
            KnobStep::Counterclockwise,
            KnobStep::Clockwise
        ]
    );
    assert_eq!(decoder.rejections(), Rejections::default());
    assert_eq!(KNOB_SETTLE_SAMPLES, 26);
}

fn key_level(keys: &mut SideKeys, at: &mut u64, closed: bool) -> usize {
    let mut presses = 0;
    for index in 0..=KEY_SETTLE_SAMPLES {
        let (next, pressed) = keys.sample(KeySample {
            at: Micros(*at),
            boot_closed: closed,
            power_closed: false,
        });
        *keys = next;
        presses += usize::from(pressed.boot);
        if index == 0 {
            *at -= 3_000_000;
        }
        *at += u64::from(KEY_SAMPLE_US);
    }
    presses
}

#[test]
fn the_settle_samples_leave_no_key_level_unsettled_when_the_key_adapter_pauses() {
    let mut at = 60_000_000;
    let (mut keys, _) = SideKeys::new(TUNING.keys).sample(KeySample {
        at: Micros(at),
        boot_closed: false,
        power_closed: false,
    });
    let mut presses = 0;
    for closed in [true, false, true, false] {
        at += 1_000_000;
        presses += key_level(&mut keys, &mut at, closed);
    }
    assert_eq!(presses, 2);
    assert_eq!(KEY_SETTLE_SAMPLES, 5);
}

#[test]
fn a_side_key_press_counts_once_at_the_key_sample_period() {
    let mut keys = SideKeys::new(TUNING.keys);
    let mut presses = 0;
    let sample = u64::from(KEY_SAMPLE_US);
    assert!(sample > 0, "the side keys need a sample period");
    for index in 0..40_u64 {
        let closed = (5..15).contains(&index) || (25..27).contains(&index);
        let (next, pressed) = keys.sample(KeySample {
            at: Micros(2_000_000 + index * sample),
            boot_closed: closed,
            power_closed: false,
        });
        keys = next;
        presses += usize::from(pressed.boot);
    }
    assert_eq!(presses, 1);
}

use p4knob_bsp::pins::{
    AMPLIFIER_ENABLE, AMPLIFIER_ENABLED, BOOT_KEY, BOOT_KEY_PRESSED, BUS_CLOCK, BUS_DATA,
    CARD_DATA, CONTROLLER_HAS_REPORT, CONTROLLER_IN_RESET, CONTROLLER_RESET, FIRST_LEVELS,
    KNOB_CLOCKWISE, KNOB_SWITCH_CLOSED, Level, MOTOR_INPUTS, PANEL_IN_RESET, PANEL_RESET,
    POWER_KEY, POWER_KEY_PRESSED, RADIO_BOOT_STRAP, RADIO_ENABLE, RADIO_ENABLED, RESERVED, Wire,
    field_number, first_level, shared,
};

#[test]
fn each_output_wire_starts_inactive_or_in_reset() {
    let starts = [
        (MOTOR_INPUTS[0], Level::Low),
        (MOTOR_INPUTS[1], Level::Low),
        (CONTROLLER_RESET, CONTROLLER_IN_RESET),
        (PANEL_RESET, PANEL_IN_RESET),
        (AMPLIFIER_ENABLE, AMPLIFIER_ENABLED.when(false)),
        (RADIO_BOOT_STRAP, Level::Low),
        (RADIO_ENABLE, RADIO_ENABLED.when(false)),
    ];
    assert_eq!(FIRST_LEVELS.len(), starts.len());
    for (wire, level) in starts {
        assert_eq!(first_level(wire), Some(level), "{}", wire.name);
    }
    for (wire, level) in FIRST_LEVELS {
        assert_eq!(first_level(wire), Some(level), "{}", wire.name);
        assert!(RESERVED.contains(&wire), "{}", wire.name);
    }
    for input in [BOOT_KEY, POWER_KEY, KNOB_CLOCKWISE, BUS_DATA] {
        assert_eq!(first_level(input), None, "{}", input.name);
    }
}

fn number(wire: &Wire) -> u8 {
    wire.pin.number()
}

#[test]
fn the_first_pin_that_two_wires_share_is_found() {
    let wires = [
        Wire::new("first", 7),
        Wire::new("second", 8),
        Wire::new("third", 20),
        Wire::new("fourth", 8),
        Wire::new("fifth", 7),
    ];
    assert_eq!(shared(&wires).map(|pin| pin.number()), Some(7));
    assert_eq!(shared(&wires[1..]).map(|pin| pin.number()), Some(8));
    assert_eq!(shared(&wires[..3]), None);
    assert_eq!(shared(&wires[2..]), None);
    assert_eq!(shared(&[]), None);
    assert_eq!(shared(&wires[..1]), None);
}

#[test]
fn the_board_wires_follow_the_hardware_reference() {
    let wires: Vec<(&str, u8)> = RESERVED
        .iter()
        .map(|wire| (wire.name, number(wire)))
        .collect();
    assert_eq!(
        wires,
        [
            ("power key", 2),
            ("clock interrupt", 3),
            ("motion interrupt 1", 4),
            ("motion interrupt 2", 5),
            ("radio boot strap", 6),
            ("bus data", 7),
            ("bus clock", 8),
            ("audio data out", 9),
            ("audio word select", 10),
            ("audio data in", 11),
            ("audio bit clock", 12),
            ("audio master clock", 13),
            ("radio data 0", 14),
            ("radio data 1", 15),
            ("radio data 2", 16),
            ("radio data 3", 17),
            ("radio clock", 18),
            ("radio command", 19),
            ("knob clockwise", 20),
            ("knob counterclockwise", 21),
            ("motor in 1", 22),
            ("motor in 2", 23),
            ("controller interrupt", 26),
            ("controller reset", 27),
            ("panel reset", 29),
            ("boot key", 35),
            ("console transmit", 37),
            ("console receive", 38),
            ("card data 0", 39),
            ("card data 1", 40),
            ("card data 2", 41),
            ("card data 3", 42),
            ("card clock", 43),
            ("card command", 44),
            ("amplifier enable", 53),
            ("radio enable", 54),
        ]
    );
}

#[test]
fn a_pin_field_name_carries_its_number() {
    assert_eq!(field_number("gpio0"), Some(0));
    assert_eq!(field_number("gpio7"), Some(7));
    assert_eq!(field_number("gpio54"), Some(54));
    assert_eq!(field_number("gpio255"), Some(255));
    for name in [
        "", "gpio", "gpi7", "pio7", "gpio256", "gpio1000", "gpio07", "gpio00", "gpio7a", "gpio 7",
        "gpio-7", "gpio+7", "GPIO7", "gpio７", " gpio7", "gpio7 ",
    ] {
        assert_eq!(field_number(name), None, "{name:?}");
    }
    for number in 0..=u8::MAX {
        assert_eq!(field_number(&format!("gpio{number}")), Some(number));
    }
}

struct Pins {
    gpio7: &'static str,
    gpio8: &'static str,
    gpio39: &'static str,
}

#[test]
fn a_wire_takes_the_pin_field_of_its_number() {
    let pins = Pins {
        gpio7: "seventh",
        gpio8: "eighth",
        gpio39: "thirty-ninth",
    };
    assert_eq!(p4knob_bsp::wire!(pins.gpio7, BUS_DATA), "seventh");
    assert_eq!(p4knob_bsp::wire!(pins.gpio8, BUS_CLOCK), "eighth");
    assert_eq!(p4knob_bsp::wire!(pins.gpio39, CARD_DATA[0]), "thirty-ninth");
}

#[test]
fn a_level_matches_the_reading_of_a_pin() {
    assert!(Level::High.matches(true));
    assert!(Level::Low.matches(false));
    assert!(!Level::High.matches(false));
    assert!(!Level::Low.matches(true));
}

#[test]
fn a_driven_line_takes_its_active_level_while_active_and_the_other_one_otherwise() {
    assert_eq!(Level::Low.when(true), Level::Low);
    assert_eq!(Level::Low.when(false), Level::High);
    assert_eq!(Level::High.when(true), Level::High);
    assert_eq!(Level::High.when(false), Level::Low);
    assert!(Level::High.is_high());
    assert!(!Level::Low.is_high());
    for level in [Level::Low, Level::High] {
        for active in [false, true] {
            assert_eq!(level.matches(level.when(active).is_high()), active);
        }
    }
}

#[test]
fn the_active_levels_follow_the_hardware_reference() {
    let active = [
        ("boot key", BOOT_KEY_PRESSED),
        ("power key", POWER_KEY_PRESSED),
        ("knob", KNOB_SWITCH_CLOSED),
        ("panel reset", PANEL_IN_RESET),
        ("controller reset", CONTROLLER_IN_RESET),
        ("controller interrupt", CONTROLLER_HAS_REPORT),
        ("amplifier", AMPLIFIER_ENABLED),
        ("radio", RADIO_ENABLED),
    ];
    let high: Vec<&str> = active
        .iter()
        .filter(|(_, level)| *level == Level::High)
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(high, ["power key", "amplifier", "radio"]);
}

#[test]
fn no_two_board_wires_share_a_pin_or_a_name() {
    assert_eq!(shared(&RESERVED), None);
    for (index, wire) in RESERVED.iter().enumerate() {
        assert!(
            RESERVED[index + 1..]
                .iter()
                .all(|other| other.name != wire.name),
            "{}",
            wire.name
        );
        assert!(number(wire) <= 54, "{}", wire.name);
    }
}

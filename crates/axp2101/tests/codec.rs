use axp2101::{Charge, PowerFault, REGISTERS, Reading, read};

const CONNECTED: u8 = 1 << 3;

#[test]
fn a_reading_takes_the_registers_of_the_publishers_example_in_its_order() {
    assert_eq!(REGISTERS, [0x03, 0x00, 0x01, 0xA4]);
}

#[test]
fn each_charge_mode_and_a_done_charger_name_their_charge() {
    for (status_2, charge) in [
        (0b0010_0000, Charge::Charging),
        (0b0010_0100, Charge::Charging),
        (0b0100_0000, Charge::Discharging),
        (0b0100_0100, Charge::Discharging),
        (0b0000_0100, Charge::Charged),
        (0b0000_0000, Charge::Idle),
        (0b0110_0000, Charge::Idle),
        (0b0000_0011, Charge::Idle),
    ] {
        assert_eq!(
            read([0x4A, CONNECTED, status_2, 82]),
            Ok(Reading::Present {
                percent: 82,
                charge
            }),
            "{status_2:#010b}"
        );
    }
}

#[test]
fn a_missing_battery_reads_absent_whatever_its_percentage() {
    assert_eq!(read([0x47, 0x00, 0x20, 255]), Ok(Reading::Absent));
    assert_eq!(read([0x4A, !CONNECTED, 0x00, 50]), Ok(Reading::Absent));
}

#[test]
fn another_identity_or_a_percentage_past_one_hundred_names_no_reading() {
    for identity in [0x00, 0x46, 0x48, 0x49, 0x4B, 0xFF] {
        assert_eq!(
            read([identity, CONNECTED, 0x00, 50]),
            Err(PowerFault::Identity(identity)),
            "{identity:#04x}"
        );
    }
    assert_eq!(
        read([0x4A, CONNECTED, 0x00, 101]),
        Err(PowerFault::Percent(101))
    );
    for (identity, percent) in [(0x4A, 100), (0x47, 0)] {
        assert_eq!(
            read([identity, CONNECTED, 0x00, percent]),
            Ok(Reading::Present {
                percent,
                charge: Charge::Idle
            })
        );
    }
}

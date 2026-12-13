use pcf85063::{
    FIRST_SECOND, Kept, LAST_SECOND, READ_BYTES, TimeFault, WRITE_BYTES, WRITE_START, free_byte,
    oscillator_stopped, read, write,
};

const JAPAN: i16 = 540;
const DAY_SECONDS: u64 = 86_400;

fn registers(written: &[u8; WRITE_BYTES]) -> [u8; READ_BYTES] {
    let mut registers = [0; READ_BYTES];
    registers[3..].copy_from_slice(&written[1..]);
    registers
}

fn kept_registers() -> [u8; READ_BYTES] {
    let written = write(Kept {
        seconds: 1_794_832_496,
        offset_minutes: JAPAN,
    });
    assert!(written.is_ok(), "{written:?}");
    registers(&written.unwrap_or([0; WRITE_BYTES]))
}

#[test]
fn the_anchors_of_the_calendar_take_their_registers_and_their_weekdays() {
    for (seconds, time) in [
        (946_684_800, [0x00, 0x00, 0x00, 0x01, 6, 0x01, 0x00]),
        (951_782_400, [0x00, 0x00, 0x00, 0x29, 2, 0x02, 0x00]),
        (4_102_444_799, [0x59, 0x59, 0x23, 0x31, 4, 0x12, 0x99]),
        (1_794_832_496, [0x56, 0x34, 0x12, 0x16, 1, 0x11, 0x26]),
    ] {
        let mut expected = [WRITE_START, 0xA4, 0, 0, 0, 0, 0, 0, 0];
        expected[2..].copy_from_slice(&time);
        assert_eq!(
            write(Kept {
                seconds,
                offset_minutes: JAPAN
            }),
            Ok(expected),
            "{seconds}"
        );
    }
}

#[test]
fn every_day_of_the_calendar_reads_back_its_time_and_its_offset() {
    let mut day = FIRST_SECOND;
    let mut days = 0;
    while day <= LAST_SECOND {
        for (of_day, offset_minutes) in [(0, -720), (45_296, JAPAN), (DAY_SECONDS - 1, 840)] {
            let kept = Kept {
                seconds: day + of_day,
                offset_minutes,
            };
            let written = write(kept);
            assert!(written.is_ok(), "{kept:?}");
            let Ok(written) = written else { return };
            assert_eq!(read(&registers(&written)), Ok(kept));
        }
        day += DAY_SECONDS;
        days += 1;
    }
    assert_eq!(
        days,
        100 * 365 + 25,
        "every day of a century with its leap days"
    );
}

#[test]
fn a_time_outside_the_calendar_or_an_offset_off_the_quarter_hours_fits_no_write() {
    for seconds in [FIRST_SECOND - 1, LAST_SECOND + 1] {
        assert_eq!(
            write(Kept {
                seconds,
                offset_minutes: 0
            }),
            Err(TimeFault::Calendar(seconds))
        );
    }
    for offset_minutes in [7, -721, -735, 841, 855, 331] {
        assert_eq!(
            write(Kept {
                seconds: FIRST_SECOND,
                offset_minutes
            }),
            Err(TimeFault::Offset(offset_minutes)),
            "{offset_minutes}"
        );
    }
}

#[test]
fn every_offset_of_a_host_writes_a_ram_byte_other_than_its_reset_value() {
    for offset_minutes in (-720..=840).step_by(15) {
        let written = write(Kept {
            seconds: FIRST_SECOND,
            offset_minutes,
        });
        assert!(
            matches!(written, Ok(bytes) if bytes[1] != 0x00),
            "{offset_minutes}: {written:?}"
        );
        let Ok(written) = written else { return };
        assert_eq!(
            read(&registers(&written)).map(|kept| kept.offset_minutes),
            Ok(offset_minutes)
        );
    }
}

#[test]
fn a_stopped_clock_hours_of_twelve_a_lost_time_or_a_foreign_ram_byte_name_no_time() {
    let kept = kept_registers();
    assert_eq!(
        read(&kept),
        Ok(Kept {
            seconds: 1_794_832_496,
            offset_minutes: JAPAN
        })
    );
    for (index, bits, fault) in [
        (0, 1 << 5, TimeFault::Stopped),
        (0, 1 << 1, TimeFault::TwelveHours),
        (4, 1 << 7, TimeFault::OscillatorStopped),
    ] {
        let mut changed = kept;
        changed[index] |= bits;
        assert_eq!(read(&changed), Err(fault), "{fault:?}");
    }
    for ram in [0x00, 0x4F, 0xB9, 0xFF] {
        let mut changed = kept;
        changed[3] = ram;
        assert_eq!(read(&changed), Err(TimeFault::NoOffset(ram)), "{ram:#04x}");
    }
}

#[test]
fn each_time_register_refuses_a_value_outside_its_range_and_a_digit_past_nine() {
    let kept = kept_registers();
    for (register, value) in [
        (0x04, 0x60),
        (0x04, 0x0A),
        (0x05, 0x60),
        (0x05, 0x5A),
        (0x06, 0x24),
        (0x06, 0x1A),
        (0x07, 0x00),
        (0x07, 0x31),
        (0x07, 0x3A),
        (0x08, 0x07),
        (0x09, 0x00),
        (0x09, 0x13),
        (0x0A, 0x9A),
    ] {
        let mut changed = kept;
        changed[usize::from(register)] = value;
        assert_eq!(
            read(&changed),
            Err(TimeFault::Field { register, value }),
            "{register:#04x} {value:#04x}"
        );
    }
}

#[test]
fn the_twenty_ninth_of_february_fits_a_leap_year_alone() {
    let date = |year: u8, month: u8, day: u8| {
        let mut changed = kept_registers();
        changed[7] = day;
        changed[9] = month;
        changed[10] = year;
        read(&changed)
    };
    assert!(date(0x00, 0x02, 0x29).is_ok());
    assert!(date(0x96, 0x02, 0x29).is_ok());
    assert_eq!(
        date(0x01, 0x02, 0x29),
        Err(TimeFault::Field {
            register: 0x07,
            value: 0x29
        })
    );
    assert_eq!(
        date(0x26, 0x04, 0x31),
        Err(TimeFault::Field {
            register: 0x07,
            value: 0x31
        })
    );
}

#[test]
fn a_reading_names_the_oscillator_flag_and_the_free_byte_whatever_the_time() {
    let mut registers = [0; READ_BYTES];
    registers[3] = 0xA4;
    registers[4] = 0x80 | 0x56;
    assert!(oscillator_stopped(&registers));
    assert_eq!(free_byte(&registers), 0xA4);
    registers[3] = 0x00;
    registers[4] = 0x56;
    assert!(!oscillator_stopped(&registers));
    assert_eq!(free_byte(&registers), 0x00);
}

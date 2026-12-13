#![no_std]

pub const READ_START: u8 = 0x00;
pub const READ_BYTES: usize = 11;
pub const WRITE_START: u8 = 0x03;
pub const WRITE_BYTES: usize = 9;

pub const FIRST_SECOND: u64 = 946_684_800;
pub const LAST_SECOND: u64 = 4_102_444_799;

const DAY_SECONDS: u64 = 24 * 60 * 60;
const CYCLE_DAYS: u64 = 4 * 365 + 1;
const FIRST_WEEKDAY: u64 = 6;
const OFFSET_BIAS: i16 = 0x80;
const OFFSET_STEP_MINUTES: i16 = 15;
const OFFSET_LIMITS_MINUTES: (i16, i16) = (-12 * 60, 14 * 60);

const STOP: u8 = 1 << 5;
const TWELVE_HOURS: u8 = 1 << 1;
const OSCILLATOR_STOPPED: u8 = 1 << 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    pub seconds: u64,
    pub offset_minutes: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeFault {
    Stopped,
    TwelveHours,
    OscillatorStopped,
    NoOffset(u8),
    Field { register: u8, value: u8 },
    Calendar(u64),
    Offset(i16),
}

#[must_use]
pub const fn oscillator_stopped(registers: &[u8; READ_BYTES]) -> bool {
    let [_, _, _, _, seconds, ..] = *registers;
    seconds & OSCILLATOR_STOPPED != 0
}

#[must_use]
pub const fn free_byte(registers: &[u8; READ_BYTES]) -> u8 {
    let [_, _, _, ram, ..] = *registers;
    ram
}

pub fn read(registers: &[u8; READ_BYTES]) -> Result<Kept, TimeFault> {
    let [
        control,
        _,
        _,
        ram,
        seconds,
        minutes,
        hours,
        days,
        weekday,
        months,
        years,
    ] = *registers;
    if control & STOP != 0 {
        return Err(TimeFault::Stopped);
    }
    if control & TWELVE_HOURS != 0 {
        return Err(TimeFault::TwelveHours);
    }
    if seconds & OSCILLATOR_STOPPED != 0 {
        return Err(TimeFault::OscillatorStopped);
    }
    let offset_minutes = offset_of(ram)?;
    let field = |register: u8, value: u8, mask: u8, limits: (u8, u8)| {
        decimal(value & mask)
            .filter(|decoded| (limits.0..=limits.1).contains(decoded))
            .ok_or(TimeFault::Field { register, value })
    };
    let second = field(0x04, seconds, 0x7F, (0, 59))?;
    let minute = field(0x05, minutes, 0x7F, (0, 59))?;
    let hour = field(0x06, hours, 0x3F, (0, 23))?;
    let year = field(0x0A, years, 0xFF, (0, 99))?;
    let month = field(0x09, months, 0x1F, (1, 12))?;
    let day = field(0x07, days, 0x3F, (1, month_days(year, month)))?;
    let _weekday = field(0x08, weekday, 0x07, (0, 6))?;
    let day_count = days_before(year, month) + u64::from(day - 1);
    let of_day = u64::from(hour) * 3600 + u64::from(minute) * 60 + u64::from(second);
    Ok(Kept {
        seconds: FIRST_SECOND + day_count * DAY_SECONDS + of_day,
        offset_minutes,
    })
}

pub fn write(kept: Kept) -> Result<[u8; WRITE_BYTES], TimeFault> {
    if !(FIRST_SECOND..=LAST_SECOND).contains(&kept.seconds) {
        return Err(TimeFault::Calendar(kept.seconds));
    }
    let ram = ram_of(kept.offset_minutes)?;
    let since = kept.seconds - FIRST_SECOND;
    let (day_count, of_day) = (since / DAY_SECONDS, since % DAY_SECONDS);
    let (year, month, day) = date_of(day_count);
    let weekday = u8::try_from((day_count + FIRST_WEEKDAY) % 7).unwrap_or(0);
    let unit = |value: u64| u8::try_from(value).unwrap_or(0);
    Ok([
        WRITE_START,
        ram,
        coded(unit(of_day % 60)),
        coded(unit(of_day / 60 % 60)),
        coded(unit(of_day / 3600)),
        coded(day),
        weekday,
        coded(month),
        coded(year),
    ])
}

fn offset_of(ram: u8) -> Result<i16, TimeFault> {
    let steps = i16::from(ram) - OFFSET_BIAS;
    let minutes = steps * OFFSET_STEP_MINUTES;
    let (earliest, latest) = OFFSET_LIMITS_MINUTES;
    if minutes < earliest || minutes > latest {
        return Err(TimeFault::NoOffset(ram));
    }
    Ok(minutes)
}

fn ram_of(minutes: i16) -> Result<u8, TimeFault> {
    let (earliest, latest) = OFFSET_LIMITS_MINUTES;
    if minutes % OFFSET_STEP_MINUTES != 0 || minutes < earliest || minutes > latest {
        return Err(TimeFault::Offset(minutes));
    }
    u8::try_from(minutes / OFFSET_STEP_MINUTES + OFFSET_BIAS)
        .map_err(|_| TimeFault::Offset(minutes))
}

const fn decimal(byte: u8) -> Option<u8> {
    let (tens, ones) = (byte >> 4, byte & 0x0F);
    if tens > 9 || ones > 9 {
        None
    } else {
        Some(tens * 10 + ones)
    }
}

const fn coded(value: u8) -> u8 {
    ((value / 10) << 4) | (value % 10)
}

const fn leap(year: u8) -> bool {
    year.is_multiple_of(4)
}

const fn month_days(year: u8, month: u8) -> u8 {
    match month {
        2 if leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_before(year: u8, month: u8) -> u64 {
    let years = u64::from(year);
    let mut days = years * 365 + years.div_ceil(4);
    for earlier in 1..month {
        days += u64::from(month_days(year, earlier));
    }
    days
}

fn date_of(day_count: u64) -> (u8, u8, u8) {
    let cycle = day_count / CYCLE_DAYS;
    let mut left = day_count % CYCLE_DAYS;
    let mut year = cycle * 4;
    for length in [366, 365, 365] {
        if left < length {
            break;
        }
        left -= length;
        year += 1;
    }
    let year = u8::try_from(year).unwrap_or(u8::MAX);
    let mut month = 1;
    while month < 12 && left >= u64::from(month_days(year, month)) {
        left -= u64::from(month_days(year, month));
        month += 1;
    }
    (year, month, u8::try_from(left + 1).unwrap_or(1))
}

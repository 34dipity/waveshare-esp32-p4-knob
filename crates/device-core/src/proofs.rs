use crate::{
    midi::Encoding,
    settings::{
        Haptics, KeyboardLayout, Percent, RECORD_BYTES, RadioHost, Rotation, Settings, Sound,
        decode, encode,
    },
    tools::{Alarm, MinuteOfDay},
};

fn read(encoding: Encoding, value: u8) -> i16 {
    let value = i16::from(value);
    match encoding {
        Encoding::TwosComplement if value < 64 => value,
        Encoding::TwosComplement => value - 128,
        Encoding::BinaryOffset => value - 64,
        Encoding::SignedBit if value & 0x40 == 0 => value,
        Encoding::SignedBit => -(value & 0x3F),
    }
}

#[kani::proof]
fn every_count_of_every_encoding_reads_back_clamped() {
    let count: i16 = kani::any();
    let index: usize = kani::any();
    kani::assume(index < Encoding::ALL.len());
    let encoding = Encoding::ALL[index];
    match encoding.value(count) {
        None => assert!(count == 0),
        Some(value) => {
            assert!(count != 0);
            assert!(value.value() <= 127);
            assert!(read(encoding, value.value()) == count.clamp(-63, 63));
        }
    }
}

#[kani::proof]
fn a_moved_minute_stays_in_the_day_and_adds_modulo_the_day() {
    let start: u16 = kani::any();
    let minutes: i16 = kani::any();
    let Some(minute) = MinuteOfDay::new(start) else {
        return;
    };
    let moved = minute.moved(minutes);
    assert!(moved.value() < MinuteOfDay::DAY);
    let gap = i32::from(moved.value()) - i32::from(start) - i32::from(minutes);
    assert!(gap.rem_euclid(i32::from(MinuteOfDay::DAY)) == 0);
}

#[kani::proof]
#[kani::unwind(25)]
fn the_settings_record_round_trips_every_valid_settings() {
    let Some(brightness) = Percent::new(kani::any()) else {
        return;
    };
    let haptics = match kani::any::<u8>() % 4 {
        0 => Haptics::Off,
        1 => Haptics::Light,
        2 => Haptics::Medium,
        _ => Haptics::Strong,
    };
    let layout = if kani::any() {
        KeyboardLayout::Us
    } else {
        KeyboardLayout::Jis
    };
    let rotation = match kani::any::<u8>() % 4 {
        0 => Rotation::Upright,
        1 => Rotation::Quarter,
        2 => Rotation::Half,
        _ => Rotation::ThreeQuarter,
    };
    let Some(settings) = Settings::new(
        brightness,
        kani::any(),
        kani::any(),
        haptics,
        layout,
        rotation,
    ) else {
        return;
    };
    let Some(at) = MinuteOfDay::new(kani::any()) else {
        return;
    };
    let sound = match kani::any::<u8>() % 4 {
        0 => Sound::Off,
        1 => Sound::Soft,
        2 => Sound::Medium,
        _ => Sound::Loud,
    };
    let radio_host = match kani::any::<u8>() % 3 {
        0 => RadioHost::First,
        1 => RadioHost::Second,
        _ => RadioHost::Third,
    };
    let settings = settings
        .with_alarm(Alarm {
            at,
            armed: kani::any(),
        })
        .with_sound(sound)
        .with_radio_host(radio_host);
    let mut record = [0; RECORD_BYTES];
    assert!(encode(&settings, &mut record) == Ok(RECORD_BYTES));
    assert!(decode(&record) == Ok(settings));
}

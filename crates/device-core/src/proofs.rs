use crate::{
    input::knob::{KnobDecoder, KnobSample, KnobStep, KnobTiming},
    midi::Encoding,
    settings::{
        Haptics, KeyboardLayout, Percent, RECORD_BYTES, RadioHost, Rotation, Settings, Sound,
        decode, encode,
    },
    time::Micros,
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
#[kani::unwind(2)]
fn every_count_of_every_encoding_reads_back_clamped() {
    let count: i16 = kani::any();
    let index: usize = kani::any();
    kani::assume(index < Encoding::ALL.len());
    let encoding = Encoding::ALL[index];
    kani::cover!(count < -63);
    kani::cover!(count > 63);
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
#[kani::unwind(2)]
fn a_moved_minute_stays_in_the_day_and_adds_modulo_the_day() {
    let start: u16 = kani::any();
    let minutes: i16 = kani::any();
    let Some(minute) = MinuteOfDay::new(start) else {
        return;
    };
    kani::cover!(start == 0 && minutes < 0);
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
    kani::cover!(at.value() == 0);
    let mut record = [0; RECORD_BYTES];
    assert!(encode(&settings, &mut record) == Ok(RECORD_BYTES));
    assert!(decode(&record) == Ok(settings));
}

#[kani::proof]
#[kani::unwind(6)]
fn one_closure_survives_clock_rollback_without_a_duplicate() {
    let timing = KnobTiming {
        hold_us: kani::any(),
        spacing_us: kani::any(),
        longest_gap_us: kani::any(),
    };
    let clockwise: bool = kani::any();
    let sample = |time, closed| KnobSample {
        at: Micros(time),
        clockwise_closed: closed && clockwise,
        counterclockwise_closed: closed && !clockwise,
    };
    let before: u64 = kani::any();
    let after: u64 = kani::any();
    kani::assume(after < before);
    let (mut decoder, initial) = KnobDecoder::new(timing).sample(sample(kani::any(), false));
    assert!(initial.is_none());
    let mut counted = false;
    let mut before_rollback = false;
    for (step, at) in [kani::any(), before, after, kani::any(), kani::any()]
        .into_iter()
        .enumerate()
    {
        let (next, accepted) = decoder.sample(sample(at, true));
        decoder = next;
        if let Some(direction) = accepted {
            assert!(!counted);
            assert!((direction == KnobStep::Clockwise) == clockwise);
            assert!(step != 2);
            counted = true;
            before_rollback = step < 2;
        }
    }
    kani::cover!(counted && clockwise && before_rollback && timing.hold_us > 0);
    kani::cover!(counted && !clockwise && !before_rollback && timing.hold_us > 0);
}

#[kani::proof]
#[kani::unwind(3)]
fn reconnections_reject_queued_reports() {
    use crate::link::{Generation, Transport, carrier};
    let queued = Generation(kani::any());
    let mut live = queued;
    let target = carrier(kani::any(), kani::any());
    assert!(live.route(queued, target) == target);
    live.change();
    assert!(live.route(queued, target).is_none());
    live.change();
    assert!(live.route(queued, target).is_none());
    assert!(live.route(live, target) == target);
    kani::cover!(queued.0 == u32::MAX && target == Some(Transport::Usb));
    kani::cover!(queued.0 == u32::MAX - 1 && target == Some(Transport::Radio));
}

#[kani::proof]
#[kani::unwind(3)]
fn activation_requires_a_verified_current_image() {
    use crate::update::{PREFIX_BYTES, SLOT_BYTES, Transfer};
    let transfer: Transfer = kani::any();
    let length = transfer.length();
    let written = transfer.taken();
    let valid = (PREFIX_BYTES as u32..=SLOT_BYTES).contains(&length);
    assert!(Transfer::open(length).is_ok() == valid);
    kani::assume(valid && written <= length);
    let verified: bool = kani::any();
    let current: bool = kani::any();
    let eligible = transfer
        .finish()
        .is_ok_and(|complete| complete.can_activate(verified, current));
    assert!(eligible == (written == length && verified && current));
    kani::cover!(eligible && length == SLOT_BYTES);
    kani::cover!(!eligible && verified && current && written < length);
    kani::cover!(!eligible && written == length && !verified && current);
    kani::cover!(!eligible && written == length && verified && !current);
}

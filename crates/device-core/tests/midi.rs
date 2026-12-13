use device_core::midi::{Channel, Controller, Data, Encoding, Message, Midi, Packets, Velocity};

fn channel(number: u8) -> Channel {
    Channel::new(number).unwrap_or_else(|| unreachable!("test channels are valid"))
}

fn data(value: u8) -> Data {
    Data::new(value).unwrap_or_else(|| unreachable!("test data bytes are valid"))
}

#[test]
fn each_number_type_takes_its_range_alone() {
    assert_eq!(Channel::new(0), None);
    assert_eq!(Channel::new(1).map(Channel::number), Some(1));
    assert_eq!(Channel::new(16).map(Channel::number), Some(16));
    assert_eq!(Channel::new(17), None);
    assert_eq!(Channel::FIRST, channel(1));
    assert_eq!(Data::new(0).map(Data::value), Some(0));
    assert_eq!(Data::new(127).map(Data::value), Some(127));
    assert_eq!(Data::new(128), None);
    assert_eq!(Controller::new(0).map(Controller::number), Some(0));
    assert_eq!(Controller::new(119).map(Controller::number), Some(119));
    assert_eq!(
        Controller::new(120),
        None,
        "120 through 127 are channel mode messages"
    );
    assert_eq!(Velocity::new(0), None, "a note-on of zero names no press");
    assert_eq!(Velocity::new(1).map(Velocity::value), Some(1));
    assert_eq!(Velocity::new(127).map(Velocity::value), Some(127));
    assert_eq!(Velocity::new(128), None);
}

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

#[test]
fn every_count_of_every_encoding_reads_back_as_itself() {
    for encoding in Encoding::ALL {
        for count in (-63..=63).filter(|count| *count != 0) {
            let value = encoding.value(count).map(Data::value);
            assert!(value.is_some(), "{encoding:?} {count}");
            let value = value.unwrap_or(0);
            assert!(value <= 127, "{encoding:?} {count}: {value}");
            assert_eq!(read(encoding, value), count, "{encoding:?} {value}");
        }
    }
    let one = |encoding: Encoding, count| encoding.value(count).map(Data::value);
    assert_eq!(one(Encoding::TwosComplement, 1), Some(1));
    assert_eq!(one(Encoding::TwosComplement, -1), Some(127));
    assert_eq!(one(Encoding::BinaryOffset, 1), Some(65));
    assert_eq!(one(Encoding::BinaryOffset, -1), Some(63));
    assert_eq!(one(Encoding::SignedBit, 1), Some(1));
    assert_eq!(one(Encoding::SignedBit, -1), Some(65));
}

#[test]
fn a_count_past_63_clamps_and_a_count_of_zero_sends_nothing() {
    for encoding in Encoding::ALL {
        assert_eq!(encoding.value(0), None, "{encoding:?}");
        for (count, held) in [(64, 63), (i16::MAX, 63), (-64, -63), (i16::MIN, -63)] {
            assert_eq!(
                encoding.value(count),
                encoding.value(held),
                "{encoding:?} {count}"
            );
        }
    }
}

#[test]
fn each_message_takes_its_event_packet_on_cable_zero() {
    let velocity = Velocity::new(100).unwrap_or_else(|| unreachable!("100 is a velocity"));
    let controller = Controller::new(7).unwrap_or_else(|| unreachable!("7 is a controller"));
    for (message, packet) in [
        (
            Message::NoteOn {
                channel: channel(1),
                note: data(60),
                velocity,
            },
            [0x09, 0x90, 60, 100],
        ),
        (
            Message::NoteOn {
                channel: channel(12),
                note: data(61),
                velocity,
            },
            [0x09, 0x9B, 61, 100],
        ),
        (
            Message::NoteOff {
                channel: channel(16),
                note: data(60),
            },
            [0x08, 0x8F, 60, 64],
        ),
        (
            Message::ControlChange {
                channel: channel(10),
                controller,
                value: data(127),
            },
            [0x0B, 0xB9, 7, 127],
        ),
        (
            Message::ProgramChange {
                channel: channel(2),
                program: data(5),
            },
            [0x0C, 0xC1, 5, 0],
        ),
    ] {
        assert_eq!(message.packet(), packet, "{message:?}");
    }
}

#[test]
fn the_packets_of_a_transition_keep_the_order_of_its_messages() {
    let on = Message::NoteOn {
        channel: channel(3),
        note: data(60),
        velocity: Velocity::new(90).unwrap_or_else(|| unreachable!("90 is a velocity")),
    };
    let off = Message::NoteOff {
        channel: channel(3),
        note: data(60),
    };
    assert_eq!(Midi::One(off).packets().as_slice(), [off.packet()]);
    assert_eq!(
        Midi::Pair(on, off).packets().as_slice(),
        [on.packet(), off.packet()]
    );
    assert_eq!(Packets::MOST, 2);
}

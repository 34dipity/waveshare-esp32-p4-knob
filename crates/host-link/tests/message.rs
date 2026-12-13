use host_link::{
    FRAME_CAPACITY, frame,
    message::{
        BROKER_LIMIT, BrokerRecord, CHUNK_LIMIT, CREDENTIALS_LIMIT, CredentialsRecord,
        DIAL_LABEL_LIMIT, DialLabel, FORMAT, GAUGE_LABEL_LIMIT, GAUGES_LIMIT, Gauge, GaugeList,
        ImageChunk, Kind, Level, Message, MessageFault, Offset, PAYLOAD_CAPACITY, RECORD_LIMIT,
        Refusal, Slot, decode,
    },
};

const PASSPHRASE: &[u8] = b"synthetic horse 9!";

fn slot(index: u8) -> Slot {
    Slot::new(index).unwrap_or(Slot::FIRST)
}

fn credentials_bytes() -> Vec<u8> {
    let parts: [&[u8]; 3] = [
        b"P4KW\x01\x22\x00\x0dsynthetic-net\x01\x12",
        PASSPHRASE,
        &[0; 4],
    ];
    parts.concat()
}

fn credentials(bytes: &[u8]) -> CredentialsRecord<'_> {
    CredentialsRecord::new(bytes).unwrap_or_else(|| unreachable!("test records fit the limit"))
}

const BROKER_PASSWORD: &[u8] = b"synthetic broker 7?";

fn broker_bytes() -> Vec<u8> {
    let parts: [&[u8]; 3] = [
        b"P4KB\x01\x28\x00\x0bbroker.home\x5b\x07\x02\x04knob\x13",
        BROKER_PASSWORD,
        &[0; 4],
    ];
    parts.concat()
}

fn broker(bytes: &[u8]) -> BrokerRecord<'_> {
    BrokerRecord::new(bytes).unwrap_or_else(|| unreachable!("test records fit the limit"))
}

fn chunk(bytes: &[u8]) -> ImageChunk<'_> {
    ImageChunk::new(bytes).unwrap_or_else(|| unreachable!("test chunks fit the limit"))
}

fn dial_label(bytes: &[u8]) -> DialLabel<'_> {
    DialLabel::new(bytes).unwrap_or_else(|| unreachable!("test labels fit the limit"))
}

fn percent(value: u8) -> Level {
    Level::new(value).unwrap_or_else(|| unreachable!("test percentages lie within 100"))
}

fn gauge_bytes(gauges: &[(&[u8], u8)]) -> Vec<u8> {
    let mut bytes = Vec::from([u8::try_from(gauges.len()).unwrap_or(u8::MAX)]);
    for (label, percent) in gauges {
        bytes.push(*percent);
        bytes.push(u8::try_from(label.len()).unwrap_or(u8::MAX));
        bytes.extend_from_slice(label);
    }
    bytes
}

fn gauge_list(bytes: &[u8]) -> GaugeList<'_> {
    GaugeList::new(bytes).unwrap_or_else(|| unreachable!("test gauge lists hold their layout"))
}

const KINDS: [Kind; 31] = [
    Kind::Hello,
    Kind::Select,
    Kind::Write,
    Kind::Read,
    Kind::Volume,
    Kind::Time,
    Kind::Credentials,
    Kind::Forget,
    Kind::Update,
    Kind::Chunk,
    Kind::Finish,
    Kind::Dial,
    Kind::Set,
    Kind::Close,
    Kind::Gauges,
    Kind::Broker,
    Kind::ForgetBroker,
    Kind::Welcome,
    Kind::Record,
    Kind::Action,
    Kind::Written,
    Kind::Refused,
    Kind::Kept,
    Kind::Forgotten,
    Kind::Opened,
    Kind::Taken,
    Kind::Updated,
    Kind::Shown,
    Kind::Turned,
    Kind::Tapped,
    Kind::Closed,
];

fn encoded(message: &Message<'_>) -> Vec<u8> {
    let mut out = vec![0; PAYLOAD_CAPACITY];
    let length = message.encode(&mut out).unwrap_or_default();
    out.truncate(length);
    out
}

#[test]
fn every_message_kind_decodes_to_what_it_encoded() {
    let record = [0x50, 0x34, 0x4B, 0x50, 0x01, 0x00, 0x7F];
    let held = credentials_bytes();
    let held_broker = broker_bytes();
    let longest = [0x5A; CHUNK_LIMIT];
    let gauges = gauge_bytes(&[(b"CPU", 37), (b"Memory", 100), (b"Swap use", 0), (b"G", 5)]);
    let messages = [
        Message::Dial {
            lowest: -20,
            highest: 40,
            value: 21,
            label: dial_label(b"Room temp"),
        },
        Message::Dial {
            lowest: i16::MIN,
            highest: i16::MAX,
            value: i16::MIN,
            label: dial_label(&[b'W'; DIAL_LABEL_LIMIT]),
        },
        Message::Set { value: -1 },
        Message::Close,
        Message::Gauges {
            gauges: gauge_list(&gauges),
        },
        Message::Shown,
        Message::Turned {
            clockwise: true,
            value: 31,
        },
        Message::Turned {
            clockwise: false,
            value: i16::MIN,
        },
        Message::Tapped { value: 31 },
        Message::Closed,
        Message::Refused {
            kind: Kind::Dial,
            reason: Refusal::Dial,
        },
        Message::Refused {
            kind: Kind::Gauges,
            reason: Refusal::Gauge,
        },
        Message::Hello,
        Message::Select { slot: slot(3) },
        Message::Write {
            slot: slot(1),
            record: &record,
        },
        Message::Read { slot: slot(2) },
        Message::Volume {
            level: Level::new(73).unwrap_or(Level::SILENT),
            muted: true,
        },
        Message::Time {
            seconds: 1_794_787_200,
            offset: Offset::new(540).unwrap_or(Offset::UTC),
        },
        Message::Welcome {
            active: slot(0),
            filled: [true, true, false, true],
            firmware: b"knob 0.1.0 radio-a",
        },
        Message::Record {
            slot: slot(3),
            record: &record,
        },
        Message::Action { id: 0xBEEF },
        Message::Written { slot: slot(2) },
        Message::Refused {
            kind: Kind::Write,
            reason: Refusal::Record,
        },
        Message::Credentials {
            record: credentials(&held),
        },
        Message::Credentials {
            record: credentials(&[]),
        },
        Message::Forget,
        Message::Broker {
            record: broker(&held_broker),
        },
        Message::Broker {
            record: broker(&[]),
        },
        Message::ForgetBroker,
        Message::Refused {
            kind: Kind::Broker,
            reason: Refusal::Record,
        },
        Message::Refused {
            kind: Kind::ForgetBroker,
            reason: Refusal::Store,
        },
        Message::Kept,
        Message::Forgotten,
        Message::Refused {
            kind: Kind::Credentials,
            reason: Refusal::Record,
        },
        Message::Refused {
            kind: Kind::Forget,
            reason: Refusal::Store,
        },
        Message::Update {
            length: 0x00C0_0000,
        },
        Message::Chunk {
            offset: 0,
            bytes: chunk(&[0xE9]),
        },
        Message::Chunk {
            offset: u32::MAX,
            bytes: chunk(&longest),
        },
        Message::Finish,
        Message::Opened,
        Message::Taken { end: 2045 },
        Message::Updated,
        Message::Refused {
            kind: Kind::Update,
            reason: Refusal::Length,
        },
        Message::Refused {
            kind: Kind::Chunk,
            reason: Refusal::Image,
        },
        Message::Refused {
            kind: Kind::Chunk,
            reason: Refusal::Order,
        },
        Message::Refused {
            kind: Kind::Finish,
            reason: Refusal::Closed,
        },
    ];
    for message in messages {
        let bytes = encoded(&message);
        assert_eq!(bytes.first(), Some(&FORMAT), "{message:?}");
        assert_eq!(decode(&bytes), Ok(message), "{message:?}");
    }
}

#[test]
fn each_kind_has_a_code_of_its_own() {
    for kind in KINDS {
        assert_eq!(Kind::from_code(kind.code()), Some(kind), "{kind:?}");
    }
    let codes: Vec<u8> = KINDS.iter().map(|kind| kind.code()).collect();
    assert_eq!(
        codes,
        [
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E,
            0x0F, 0x10, 0x11, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8A, 0x8B,
            0x8C, 0x8D, 0x8E
        ]
    );
}

#[test]
fn a_dial_label_holds_1_to_12_bytes_and_a_gauge_list_1_to_4_gauges_of_short_labels() {
    assert_eq!(DIAL_LABEL_LIMIT, 12);
    assert!(DialLabel::new(&[]).is_none());
    assert!(DialLabel::new(&[b'a'; DIAL_LABEL_LIMIT + 1]).is_none());
    assert_eq!(
        DialLabel::new(&[b'a'; DIAL_LABEL_LIMIT]).map(DialLabel::bytes),
        Some(&[b'a'; DIAL_LABEL_LIMIT][..])
    );
    assert_eq!((GAUGES_LIMIT, GAUGE_LABEL_LIMIT), (4, 8));
    let longest = [b'W'; GAUGE_LABEL_LIMIT];
    let five: Vec<(&[u8], u8)> = vec![(&longest, 1); GAUGES_LIMIT + 1];
    let refused: [Vec<u8>; 9] = [
        Vec::new(),
        gauge_bytes(&[]),
        gauge_bytes(&five),
        gauge_bytes(&[(b"", 10)]),
        gauge_bytes(&[(&[b'W'; GAUGE_LABEL_LIMIT + 1], 10)]),
        gauge_bytes(&[(b"CPU", 101)]),
        [gauge_bytes(&[(b"CPU", 10)]), Vec::from([0])].concat(),
        gauge_bytes(&[(b"CPU", 10)])[..4].to_vec(),
        Vec::from([2, 10, 3, b'C', b'P', b'U']),
    ];
    for bytes in refused {
        assert_eq!(GaugeList::new(&bytes), None, "{bytes:02x?}");
    }
    let four: Vec<(&[u8], u8)> = vec![(&longest, 100); GAUGES_LIMIT];
    let bytes = gauge_bytes(&four);
    let gauges: Vec<Gauge<'_>> = gauge_list(&bytes).gauges().collect();
    assert_eq!(
        gauges,
        vec![
            Gauge {
                label: &longest,
                percent: Level::FULL
            };
            GAUGES_LIMIT
        ]
    );
}

#[test]
fn a_written_gauge_list_holds_the_layout_of_its_gauges() {
    let gauges = [
        Gauge {
            label: b"CPU",
            percent: percent(37),
        },
        Gauge {
            label: b"Memory",
            percent: percent(52),
        },
    ];
    let mut out = [0; 32];
    let written = GaugeList::write(&gauges, &mut out).map(|list| list.bytes().to_vec());
    assert_eq!(written, Some(gauge_bytes(&[(b"CPU", 37), (b"Memory", 52)])));
    assert_eq!(GaugeList::write(&gauges, &mut [0; 13]), None, "no room");
    assert_eq!(GaugeList::write(&[], &mut out), None, "no gauge");
    let long = [Gauge {
        label: &[b'W'; GAUGE_LABEL_LIMIT + 1],
        percent: Level::FULL,
    }];
    assert_eq!(GaugeList::write(&long, &mut out), None, "a long label");
    let five = [gauges[0]; GAUGES_LIMIT + 1];
    assert_eq!(GaugeList::write(&five, &mut out), None, "a fifth gauge");
}

struct Generator(u64);

impl Generator {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(bound).unwrap_or(1)).unwrap_or(0)
    }

    fn word(&mut self) -> i16 {
        i16::from_le_bytes([self.byte(), self.byte()])
    }

    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[0]
    }

    fn bytes(&mut self, length: usize) -> Vec<u8> {
        (0..length).map(|_| self.byte()).collect()
    }
}

fn generated(generator: &mut Generator, held: &mut Vec<Vec<u8>>) {
    let label = 1 + generator.below(DIAL_LABEL_LIMIT);
    held.push(generator.bytes(label));
    let count = 1 + generator.below(GAUGES_LIMIT);
    let gauges: Vec<(Vec<u8>, u8)> = (0..count)
        .map(|_| {
            let length = 1 + generator.below(GAUGE_LABEL_LIMIT);
            (
                generator.bytes(length),
                u8::try_from(generator.below(101)).unwrap_or(0),
            )
        })
        .collect();
    let borrowed: Vec<(&[u8], u8)> = gauges
        .iter()
        .map(|(label, percent)| (label.as_slice(), *percent))
        .collect();
    held.push(gauge_bytes(&borrowed));
}

const DIAL_HEAD: usize = 8;

#[test]
fn generated_dial_and_gauge_messages_decode_to_what_they_encoded_and_a_cut_or_a_surplus_is_refused()
{
    let mut generator = Generator(0x9E37_79B9_7F4A_7C15);
    for _ in 0..500 {
        let mut held = Vec::new();
        generated(&mut generator, &mut held);
        let dial = Message::Dial {
            lowest: generator.word(),
            highest: generator.word(),
            value: generator.word(),
            label: dial_label(&held[0]),
        };
        let bytes = encoded(&dial);
        assert_eq!(decode(&bytes), Ok(dial), "{bytes:02x?}");
        for cut in 2..=DIAL_HEAD {
            assert!(decode(&bytes[..cut]).is_err(), "a dial cut at {cut}");
        }
        let long = [&bytes[..DIAL_HEAD], &[b'W'; DIAL_LABEL_LIMIT + 1]].concat();
        assert!(decode(&long).is_err(), "a label past the limit");
        let fixed = [
            Message::Set {
                value: generator.word(),
            },
            Message::Gauges {
                gauges: gauge_list(&held[1]),
            },
            Message::Turned {
                clockwise: generator.below(2) == 1,
                value: generator.word(),
            },
            Message::Tapped {
                value: generator.word(),
            },
        ];
        for message in fixed {
            let bytes = encoded(&message);
            assert_eq!(decode(&bytes), Ok(message), "{bytes:02x?}");
            for cut in 2..bytes.len() {
                assert!(
                    decode(&bytes[..cut]).is_err(),
                    "a payload cut at {cut} of {bytes:02x?}"
                );
            }
            let longer = [bytes.clone(), Vec::from([generator.byte()])].concat();
            assert!(
                decode(&longer).is_err(),
                "{longer:02x?} carries a surplus byte"
            );
        }
    }
}

#[test]
fn an_image_chunk_carries_1_to_2045_bytes_and_fills_the_longest_message_at_its_limit() {
    assert_eq!(CHUNK_LIMIT, 2045);
    assert!(ImageChunk::new(&[]).is_none());
    assert!(ImageChunk::new(&[0x5A; CHUNK_LIMIT + 1]).is_none());
    let longest = [0x5A; CHUNK_LIMIT];
    let message = Message::Chunk {
        offset: 0x0102_0304,
        bytes: chunk(&longest),
    };
    let payload = encoded(&message);
    assert_eq!(payload.len(), PAYLOAD_CAPACITY);
    let mut out = vec![0; FRAME_CAPACITY];
    assert!(frame::encode(&payload, &mut out).is_ok());
    let Ok(Message::Chunk { offset, bytes }) = decode(&payload) else {
        unreachable!("the payload holds a chunk");
    };
    assert_eq!((offset, bytes.bytes()), (0x0102_0304, &longest[..]));
    let long = [
        Vec::from([FORMAT, 0x0A, 0, 0, 0, 0]),
        vec![0x5A; CHUNK_LIMIT + 1],
    ]
    .concat();
    assert_eq!(decode(&long), Err(MessageFault::Length { kind: 0x0A }));
    let shown = format!("{:?}", chunk(&[0xE9, 0x08, 0x02]));
    assert!(shown.contains("length: 3"), "{shown}");
    assert!(!shown.contains("233"), "{shown}");
}

#[test]
fn a_credentials_message_carries_a_record_of_up_to_128_bytes_as_given() {
    assert!(CredentialsRecord::new(&[0x11; CREDENTIALS_LIMIT + 1]).is_none());
    let longest = [0x11; CREDENTIALS_LIMIT];
    let records: [&[u8]; 3] = [&[], b"P4KW", &longest];
    for bytes in records {
        let message = Message::Credentials {
            record: credentials(bytes),
        };
        let payload = encoded(&message);
        assert_eq!(payload, [&[FORMAT, 0x07][..], bytes].concat());
        let Ok(Message::Credentials { record }) = decode(&payload) else {
            unreachable!("the payload holds a credentials message");
        };
        assert_eq!(record.bytes(), bytes);
    }
    let long = [Vec::from([FORMAT, 0x07]), vec![0x11; CREDENTIALS_LIMIT + 1]].concat();
    assert_eq!(decode(&long), Err(MessageFault::Length { kind: 0x07 }));
}

#[test]
fn a_broker_message_carries_a_record_of_up_to_256_bytes_as_given() {
    assert_eq!(BROKER_LIMIT, 256);
    assert!(BrokerRecord::new(&[0x22; BROKER_LIMIT + 1]).is_none());
    let longest = [0x22; BROKER_LIMIT];
    let records: [&[u8]; 3] = [&[], b"P4KB", &longest];
    for bytes in records {
        let message = Message::Broker {
            record: broker(bytes),
        };
        let payload = encoded(&message);
        assert_eq!(payload, [&[FORMAT, 0x10][..], bytes].concat());
        let Ok(Message::Broker { record }) = decode(&payload) else {
            unreachable!("the payload holds a broker message");
        };
        assert_eq!(record.bytes(), bytes);
    }
    let long = [Vec::from([FORMAT, 0x10]), vec![0x22; BROKER_LIMIT + 1]].concat();
    assert_eq!(decode(&long), Err(MessageFault::Length { kind: 0x10 }));
    assert_eq!(encoded(&Message::ForgetBroker), [FORMAT, 0x11]);
    assert_eq!(
        decode(&[FORMAT, 0x11, 0]),
        Err(MessageFault::Length { kind: 0x11 })
    );
}

#[test]
fn the_debug_form_of_a_broker_message_shows_the_length_of_its_record_alone() {
    let held = broker_bytes();
    let shown = format!(
        "{:?} {:?}",
        Message::Broker {
            record: broker(&held)
        },
        broker(&held)
    );
    let text = String::from_utf8_lossy(BROKER_PASSWORD);
    for secret in [
        text.to_string(),
        "broker.home".to_owned(),
        hexadecimal(BROKER_PASSWORD),
        decimal(BROKER_PASSWORD),
    ] {
        assert!(!shown.contains(&secret), "{shown}");
    }
    assert!(
        shown.contains(&format!("length: {}", held.len())),
        "{shown}"
    );
}

fn decimal(bytes: &[u8]) -> String {
    let numbers: Vec<String> = bytes.iter().map(u8::to_string).collect();
    numbers.join(", ")
}

fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn the_debug_form_of_a_credentials_message_shows_the_length_of_its_record_alone() {
    let held = credentials_bytes();
    let message = Message::Credentials {
        record: credentials(&held),
    };
    let shown = format!("{message:?} {:?}", credentials(&held));
    let text = String::from_utf8_lossy(PASSPHRASE);
    for secret in [
        text.to_string(),
        hexadecimal(PASSPHRASE),
        decimal(PASSPHRASE),
    ] {
        assert!(!shown.contains(&secret), "{shown}");
    }
    assert!(
        shown.contains(&format!("length: {}", held.len())),
        "{shown}"
    );
}

#[test]
fn the_layouts_put_each_field_in_its_place() {
    assert_eq!(encoded(&Message::Hello), [FORMAT, 0x01]);
    assert_eq!(
        encoded(&Message::Select { slot: slot(3) }),
        [FORMAT, 0x02, 3]
    );
    assert_eq!(
        encoded(&Message::Volume {
            level: Level::new(100).unwrap_or(Level::SILENT),
            muted: false
        }),
        [FORMAT, 0x05, 100, 0]
    );
    assert_eq!(
        encoded(&Message::Time {
            seconds: 0x0102_0304_0506_0708,
            offset: Offset::new(-60).unwrap_or(Offset::UTC)
        }),
        [FORMAT, 0x06, 8, 7, 6, 5, 4, 3, 2, 1, 0xC4, 0xFF]
    );
    assert_eq!(
        encoded(&Message::Action { id: 0x1234 }),
        [FORMAT, 0x83, 0x34, 0x12]
    );
    assert_eq!(
        encoded(&Message::Credentials {
            record: credentials(&[0x50, 0x34])
        }),
        [FORMAT, 0x07, 0x50, 0x34]
    );
    assert_eq!(encoded(&Message::Forget), [FORMAT, 0x08]);
    assert_eq!(encoded(&Message::Kept), [FORMAT, 0x86]);
    assert_eq!(encoded(&Message::Forgotten), [FORMAT, 0x87]);
    assert_eq!(
        encoded(&Message::Update {
            length: 0x0403_0201
        }),
        [FORMAT, 0x09, 1, 2, 3, 4]
    );
    assert_eq!(
        encoded(&Message::Chunk {
            offset: 0x0A0B_0C0D,
            bytes: chunk(&[0xE9, 0x08])
        }),
        [FORMAT, 0x0A, 0x0D, 0x0C, 0x0B, 0x0A, 0xE9, 0x08]
    );
    assert_eq!(encoded(&Message::Finish), [FORMAT, 0x0B]);
    assert_eq!(encoded(&Message::Opened), [FORMAT, 0x88]);
    assert_eq!(
        encoded(&Message::Taken { end: 2045 }),
        [FORMAT, 0x89, 0xFD, 0x07, 0, 0]
    );
    assert_eq!(encoded(&Message::Updated), [FORMAT, 0x8A]);
    let refusals = [
        (Refusal::Image, 6),
        (Refusal::Order, 7),
        (Refusal::Length, 8),
        (Refusal::Closed, 9),
    ];
    for (reason, code) in refusals {
        assert_eq!(
            encoded(&Message::Refused {
                kind: Kind::Chunk,
                reason
            }),
            [FORMAT, 0x85, 0x0A, code]
        );
    }
}

#[test]
fn the_dial_and_gauge_layouts_put_each_field_in_its_place() {
    assert_eq!(
        encoded(&Message::Dial {
            lowest: -20,
            highest: 0x0140,
            value: 0x0115,
            label: dial_label(b"Temp"),
        }),
        [
            FORMAT, 0x0C, 0xEC, 0xFF, 0x40, 0x01, 0x15, 0x01, b'T', b'e', b'm', b'p'
        ]
    );
    assert_eq!(
        encoded(&Message::Set { value: -2 }),
        [FORMAT, 0x0D, 0xFE, 0xFF]
    );
    assert_eq!(encoded(&Message::Close), [FORMAT, 0x0E]);
    let gauges = gauge_bytes(&[(b"CPU", 37), (b"Memory", 52)]);
    assert_eq!(
        encoded(&Message::Gauges {
            gauges: gauge_list(&gauges)
        }),
        [
            FORMAT, 0x0F, 2, 37, 3, b'C', b'P', b'U', 52, 6, b'M', b'e', b'm', b'o', b'r', b'y'
        ]
    );
    assert_eq!(encoded(&Message::Shown), [FORMAT, 0x8B]);
    assert_eq!(
        encoded(&Message::Turned {
            clockwise: true,
            value: 0x0102
        }),
        [FORMAT, 0x8C, 1, 0x02, 0x01]
    );
    assert_eq!(
        encoded(&Message::Turned {
            clockwise: false,
            value: -1
        }),
        [FORMAT, 0x8C, 0, 0xFF, 0xFF]
    );
    assert_eq!(
        encoded(&Message::Tapped { value: 300 }),
        [FORMAT, 0x8D, 0x2C, 0x01]
    );
    assert_eq!(encoded(&Message::Closed), [FORMAT, 0x8E]);
    assert_eq!(
        encoded(&Message::Refused {
            kind: Kind::Dial,
            reason: Refusal::Dial
        }),
        [FORMAT, 0x85, 0x0C, 10]
    );
    assert_eq!(
        encoded(&Message::Refused {
            kind: Kind::Gauges,
            reason: Refusal::Gauge
        }),
        [FORMAT, 0x85, 0x0F, 11]
    );
}

#[test]
fn a_foreign_format_an_unknown_kind_or_a_short_payload_is_refused() {
    assert_eq!(decode(&[]), Err(MessageFault::Empty));
    assert_eq!(decode(&[FORMAT]), Err(MessageFault::Empty));
    assert_eq!(decode(&[2, 0x01]), Err(MessageFault::Format(2)));
    assert_eq!(decode(&[FORMAT, 0x7E]), Err(MessageFault::Kind(0x7E)));
}

#[test]
fn a_payload_of_the_wrong_length_is_refused() {
    let cases: [&[u8]; 36] = [
        &[FORMAT, 0x0C, 0, 0, 0, 0, 0],
        &[FORMAT, 0x0C, 0, 0, 0, 0, 0, 0],
        &[
            FORMAT, 0x0C, 0, 0, 1, 0, 0, 0, b'a', b'b', b'c', b'd', b'e', b'f', b'g', b'h', b'i',
            b'j', b'k', b'l', b'm',
        ],
        &[FORMAT, 0x0D, 0],
        &[FORMAT, 0x0D, 0, 0, 0],
        &[FORMAT, 0x0E, 0],
        &[FORMAT, 0x0F],
        &[FORMAT, 0x0F, 1, 10, 3, b'C', b'P'],
        &[FORMAT, 0x0F, 1, 10, 3, b'C', b'P', b'U', 0],
        &[FORMAT, 0x0F, 2, 10, 3, b'C', b'P', b'U'],
        &[FORMAT, 0x8B, 0],
        &[FORMAT, 0x8C, 1, 0],
        &[FORMAT, 0x8C, 1, 0, 0, 0],
        &[FORMAT, 0x8D, 0],
        &[FORMAT, 0x8E, 0],
        &[FORMAT, 0x01, 0],
        &[FORMAT, 0x02],
        &[FORMAT, 0x02, 0, 0],
        &[FORMAT, 0x03, 0],
        &[FORMAT, 0x05, 50],
        &[FORMAT, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[FORMAT, 0x08, 0],
        &[FORMAT, 0x09, 0, 0, 0],
        &[FORMAT, 0x09, 0, 0, 0, 0, 0],
        &[FORMAT, 0x0A, 0, 0, 0],
        &[FORMAT, 0x0A, 0, 0, 0, 0],
        &[FORMAT, 0x0B, 0],
        &[FORMAT, 0x83, 0x34],
        &[FORMAT, 0x84],
        &[FORMAT, 0x85, 0x03],
        &[FORMAT, 0x86, 0],
        &[FORMAT, 0x87, 0],
        &[FORMAT, 0x88, 0],
        &[FORMAT, 0x89, 0, 0, 0],
        &[FORMAT, 0x89, 0, 0, 0, 0, 0],
        &[FORMAT, 0x8A, 0],
    ];
    for bytes in cases {
        assert_eq!(
            decode(bytes),
            Err(MessageFault::Length {
                kind: bytes.get(1).copied().unwrap_or_default()
            }),
            "{bytes:02x?}"
        );
    }
    let long = [Vec::from([FORMAT, 0x03, 0]), vec![0x11; RECORD_LIMIT + 1]].concat();
    assert_eq!(decode(&long), Err(MessageFault::Length { kind: 0x03 }));
}

#[test]
fn a_field_outside_its_range_is_refused() {
    let cases: [&[u8]; 17] = [
        &[FORMAT, 0x02, 4],
        &[FORMAT, 0x04, 0xFF],
        &[FORMAT, 0x05, 101, 0],
        &[FORMAT, 0x05, 50, 2],
        &[FORMAT, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0x49, 0x03],
        &[FORMAT, 0x81, 0, 0b1_0000],
        &[FORMAT, 0x85, 0x03, 0],
        &[FORMAT, 0x85, 0x7E, 1],
        &[FORMAT, 0x85, 0x0A, 12],
        &[FORMAT, 0x85, 0x12, 6],
        &[FORMAT, 0x0F, 0],
        &[
            FORMAT, 0x0F, 5, 1, 1, b'a', 1, 1, b'b', 1, 1, b'c', 1, 1, b'd', 1, 1, b'e',
        ],
        &[FORMAT, 0x0F, 1, 101, 3, b'C', b'P', b'U'],
        &[FORMAT, 0x0F, 1, 10, 0],
        &[
            FORMAT, 0x0F, 1, 10, 9, b'a', b'b', b'c', b'd', b'e', b'f', b'g', b'h', b'i',
        ],
        &[FORMAT, 0x8C, 2, 0, 0],
        &[FORMAT, 0x85, 0x8F, 1],
    ];
    for bytes in cases {
        assert_eq!(
            decode(bytes),
            Err(MessageFault::Field {
                kind: bytes.get(1).copied().unwrap_or_default()
            }),
            "{bytes:02x?}"
        );
    }
    let long_name = [Vec::from([FORMAT, 0x81, 0, 0]), vec![b'k'; 33]].concat();
    assert_eq!(decode(&long_name), Err(MessageFault::Length { kind: 0x81 }));
}

#[test]
fn the_slot_and_level_types_refuse_values_outside_their_range() {
    assert!(Slot::new(4).is_none());
    assert_eq!(Slot::new(3).map(Slot::index), Some(3));
    assert!(Level::new(101).is_none());
    assert_eq!(Level::new(100).map(Level::percent), Some(100));
    assert!(Offset::new(841).is_none());
    assert!(Offset::new(-721).is_none());
    assert_eq!(Offset::new(-720).map(Offset::minutes), Some(-720));
    for code in 0..=u8::MAX {
        if let Some(kind) = Kind::from_code(code) {
            assert_eq!(kind.code(), code);
        }
    }
}

#[test]
fn an_output_without_room_refuses_the_encoding() {
    let record = [0x11; 16];
    let mut out = [0; 8];
    assert_eq!(
        Message::Write {
            slot: slot(0),
            record: &record
        }
        .encode(&mut out),
        Err(host_link::Room)
    );
    assert_eq!(
        Message::Write {
            slot: slot(0),
            record: &[]
        }
        .encode(&mut [0; 8]),
        Err(host_link::Room),
        "an empty record has no layout"
    );
    let longest = [0x11; CREDENTIALS_LIMIT];
    let message = Message::Credentials {
        record: credentials(&longest),
    };
    assert_eq!(
        message.encode(&mut [0; CREDENTIALS_LIMIT + 1]),
        Err(host_link::Room)
    );
    assert_eq!(
        message.encode(&mut [0; CREDENTIALS_LIMIT + 2]),
        Ok(CREDENTIALS_LIMIT + 2)
    );
}

#[test]
fn offset_minutes_range_from_minus_twelve_to_plus_fourteen_hours() {
    for minutes in [-720, -1, 0, 1, 840] {
        assert_eq!(Offset::new(minutes).map(Offset::minutes), Some(minutes));
    }
    for invalid in [-721, 841, i16::MIN, i16::MAX] {
        assert_eq!(Offset::new(invalid), None);
    }
}

#[test]
fn each_refusal_code_and_both_mute_states_round_trip() {
    for (code, reason) in (1u8..).zip([
        Refusal::Format,
        Refusal::Slot,
        Refusal::Record,
        Refusal::Store,
        Refusal::Unexpected,
        Refusal::Image,
        Refusal::Order,
        Refusal::Length,
        Refusal::Closed,
        Refusal::Dial,
        Refusal::Gauge,
    ]) {
        let message = Message::Refused {
            kind: Kind::Select,
            reason,
        };
        let bytes = encoded(&message);
        assert_eq!(bytes[3], code);
        assert_eq!(decode(&bytes), Ok(message));
    }
    for muted in [true, false] {
        let message = Message::Volume {
            level: Level::SILENT,
            muted,
        };
        assert_eq!(decode(&encoded(&message)), Ok(message));
    }
}

#[test]
fn records_and_firmware_fit_exactly_and_reject_an_extra_byte() {
    use host_link::{Room, message::FIRMWARE_LIMIT};
    let record = [0x11; RECORD_LIMIT + 1];
    let firmware = [0x22; FIRMWARE_LIMIT + 1];
    for message in [
        Message::Write {
            slot: Slot::FIRST,
            record: &record[..RECORD_LIMIT],
        },
        Message::Record {
            slot: Slot::FIRST,
            record: &record[..RECORD_LIMIT],
        },
        Message::Welcome {
            active: Slot::FIRST,
            filled: [true; 4],
            firmware: &firmware[..FIRMWARE_LIMIT],
        },
    ] {
        let mut data = encoded(&message);
        let expected = if matches!(message, Message::Welcome { .. }) {
            36
        } else {
            2051
        };
        assert_eq!(data.len(), expected);
        assert_eq!(decode(&data), Ok(message));
        data.push(0);
        assert_eq!(decode(&data), Err(MessageFault::Length { kind: data[1] }));
    }
    for message in [
        Message::Write {
            slot: Slot::FIRST,
            record: &record,
        },
        Message::Record {
            slot: Slot::FIRST,
            record: &record,
        },
        Message::Welcome {
            active: Slot::FIRST,
            filled: [true; 4],
            firmware: &firmware,
        },
    ] {
        assert_eq!(message.encode(&mut [0; PAYLOAD_CAPACITY + 1]), Err(Room));
    }
}

#[test]
fn four_gauges_with_eight_byte_labels_fill_one_list() {
    let gauge = Gauge {
        label: b"12345678",
        percent: Level::FULL,
    };
    let mut out = [0; 64];
    let written = GaugeList::write(&[gauge; 4], &mut out);
    assert_eq!(written.map(|list| list.bytes().len()), Some(41));
    assert_eq!(
        written.map(|list| list.gauges().collect::<Vec<_>>()),
        Some([gauge; 4].to_vec())
    );
    assert_eq!(
        GaugeList::write(
            &[Gauge {
                label: b"",
                ..gauge
            }],
            &mut out
        ),
        None
    );
    assert_eq!(GaugeList::write(&[gauge; 5], &mut out), None);
    assert_eq!(
        GaugeList::write(
            &[Gauge {
                label: b"123456789",
                ..gauge
            }],
            &mut out
        ),
        None
    );
}

#[test]
fn each_slot_bit_round_trips_in_the_welcome_message() {
    for bits in 0u8..16 {
        let filled = [1, 2, 4, 8].map(|bit| bits & bit != 0);
        let message = Message::Welcome {
            active: Slot::FIRST,
            filled,
            firmware: b"device",
        };
        let data = encoded(&message);
        assert_eq!(data[3], bits);
        assert_eq!(decode(&data), Ok(message));
    }
}

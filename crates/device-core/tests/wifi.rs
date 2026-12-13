use device_core::{
    record::{CHECKSUM_BYTES, HEADER_BYTES, RecordFault, crc32},
    settings::{self, Settings},
    wifi::{
        Credentials, FIRST_WAIT_US, FORMAT, KEY_DIGITS, LONGEST_PASSPHRASE, LONGEST_WAIT_US,
        Lengths, MAGIC, Passphrase, PassphraseFault, RECORD_CAPACITY, Revealed,
        SHORTEST_PASSPHRASE, SSID_CAPACITY, SYNCHRONIZED_WAIT_US, Ssid, SsidFault, Station,
        StationAsk, StationEvent, decode, encode, wait_after,
    },
};

const NETWORK: &[u8] = b"synthetic-net";
const PASSPHRASE: &[u8] = b"synthetic horse 9!";
const OTHER_NETWORK: &[u8] = b"different-net";
const OTHER_PASSPHRASE: &[u8] = b"distinct mule 41?!";
const KEY: &[u8; KEY_DIGITS] = b"0123456789abcdefABCDEF0123456789abcdefABCDEF0123456789abcdef0123";

fn ssid(octets: &[u8]) -> Ssid {
    Ssid::new(octets).unwrap_or_else(|fault| unreachable!("test names are valid: {fault:?}"))
}

fn passphrase(bytes: &[u8]) -> Passphrase {
    Passphrase::new(bytes)
        .unwrap_or_else(|fault| unreachable!("test passphrases are valid: {fault:?}"))
}

fn revealed(credentials: &Credentials) -> (Vec<u8>, Option<Vec<u8>>) {
    let Revealed { ssid, passphrase } = credentials.reveal();
    (ssid.to_vec(), passphrase.map(<[u8]>::to_vec))
}

fn encoded(credentials: &Credentials) -> Vec<u8> {
    let mut out = [0_u8; RECORD_CAPACITY];
    let length = encode(credentials, &mut out)
        .unwrap_or_else(|fault| unreachable!("credentials fit the capacity: {fault:?}"));
    out[..length].to_vec()
}

fn joined(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn sealed(body: &[u8]) -> Vec<u8> {
    let length =
        u16::try_from(body.len()).unwrap_or_else(|_| unreachable!("test bodies are short"));
    let mut record = Vec::from(MAGIC);
    record.push(FORMAT);
    record.extend(length.to_le_bytes());
    record.extend_from_slice(body);
    let checksum = crc32(&record[MAGIC.len()..]);
    record.extend(checksum.to_le_bytes());
    record
}

fn resealed(mut record: Vec<u8>) -> Vec<u8> {
    let end = record.len() - CHECKSUM_BYTES;
    let checksum = crc32(&record[MAGIC.len()..end]);
    record[end..].copy_from_slice(&checksum.to_le_bytes());
    record
}

fn decimal(bytes: &[u8]) -> String {
    let numbers: Vec<String> = bytes.iter().map(u8::to_string).collect();
    numbers.join(", ")
}

#[test]
fn a_network_name_holds_one_to_32_octets() {
    assert_eq!(Ssid::new(&[]), Err(SsidFault::Empty));
    assert_eq!(Ssid::new(&[b'n'; SSID_CAPACITY + 1]), Err(SsidFault::Long));
    assert_eq!(Ssid::new(&[b'n'; 255]), Err(SsidFault::Long));
    for length in 1..=SSID_CAPACITY {
        let octets = vec![b'n'; length];
        assert_eq!(
            revealed(&Credentials::open(ssid(&octets))),
            (octets, None),
            "{length}"
        );
    }
}

#[test]
fn a_network_name_takes_every_octet_value_but_zero() {
    let every: Vec<u8> = (1..=u8::MAX).collect();
    for octets in every.chunks(SSID_CAPACITY) {
        assert_eq!(
            revealed(&Credentials::open(ssid(octets))).0,
            octets,
            "{octets:?}"
        );
    }
    let not_text = b"caf\xE9 \xFF";
    assert_eq!(
        revealed(&Credentials::open(ssid(not_text))).0,
        not_text.to_vec()
    );
}

#[test]
fn a_network_name_refuses_a_zero_octet_at_each_place() {
    for octets in [
        &b"\0"[..],
        b"\0net",
        b"ne\0t",
        b"net\0",
        &[0; SSID_CAPACITY],
    ] {
        assert_eq!(Ssid::new(octets), Err(SsidFault::Zero), "{octets:?}");
    }
}

#[test]
fn a_passphrase_holds_8_to_63_characters() {
    for length in [0, 1, SHORTEST_PASSPHRASE - 1] {
        assert_eq!(
            Passphrase::new(&vec![b'p'; length]),
            Err(PassphraseFault::Short),
            "{length}"
        );
    }
    for length in SHORTEST_PASSPHRASE..=LONGEST_PASSPHRASE {
        let bytes = vec![b'p'; length];
        assert_eq!(
            revealed(&Credentials::protected(ssid(NETWORK), passphrase(&bytes))).1,
            Some(bytes),
            "{length}"
        );
    }
    for length in [KEY_DIGITS + 1, 255] {
        assert_eq!(
            Passphrase::new(&vec![b'0'; length]),
            Err(PassphraseFault::Long),
            "{length}"
        );
    }
}

#[test]
fn each_character_of_a_passphrase_lies_between_32_and_126() {
    for (byte, fault) in [
        (0x00, Some(PassphraseFault::Character)),
        (0x1F, Some(PassphraseFault::Character)),
        (b' ', None),
        (b'!', None),
        (b'}', None),
        (b'~', None),
        (0x7F, Some(PassphraseFault::Character)),
        (0x80, Some(PassphraseFault::Character)),
        (0xFF, Some(PassphraseFault::Character)),
    ] {
        for length in [SHORTEST_PASSPHRASE, LONGEST_PASSPHRASE] {
            for at in [0, length - 1] {
                let mut bytes = vec![b'p'; length];
                bytes[at] = byte;
                assert_eq!(
                    Passphrase::new(&bytes).err(),
                    fault,
                    "{byte:#04x} at {at} of {length}"
                );
            }
        }
    }
    for byte in 0..=u8::MAX {
        let mut bytes = *b"pass word";
        bytes[4] = byte;
        assert_eq!(
            Passphrase::new(&bytes).is_ok(),
            (32..=126).contains(&byte),
            "{byte:#04x}"
        );
    }
}

#[test]
fn sixty_four_characters_are_a_key_of_hexadecimal_digits() {
    assert_eq!(
        revealed(&Credentials::protected(ssid(NETWORK), passphrase(KEY))).1,
        Some(KEY.to_vec())
    );
    for digit in b"0123456789abcdefABCDEF" {
        assert_eq!(
            Passphrase::new(&[*digit; KEY_DIGITS]).err(),
            None,
            "{}",
            char::from(*digit)
        );
    }
    for neighbor in [b'/', b':', b'@', b'G', b'`', b'g', b' ', b'~', 0x00, 0xFF] {
        for at in [0, KEY_DIGITS / 2, KEY_DIGITS - 1] {
            let mut key = *KEY;
            key[at] = neighbor;
            assert_eq!(
                Passphrase::new(&key).err(),
                Some(PassphraseFault::Digit),
                "{neighbor:#04x} at {at}"
            );
        }
    }
    assert_eq!(
        Passphrase::new(&[b'p'; KEY_DIGITS]).err(),
        Some(PassphraseFault::Digit)
    );
    assert_eq!(Passphrase::new(&KEY[..LONGEST_PASSPHRASE]).err(), None);
}

#[test]
fn credentials_cover_an_open_network_and_reveal_their_bytes_to_the_radio() {
    assert_eq!(
        revealed(&Credentials::open(ssid(NETWORK))),
        (NETWORK.to_vec(), None)
    );
    assert_eq!(
        revealed(&Credentials::protected(
            ssid(NETWORK),
            passphrase(PASSPHRASE)
        )),
        (NETWORK.to_vec(), Some(PASSPHRASE.to_vec()))
    );
    assert_eq!(
        revealed(&Credentials::protected(ssid(NETWORK), passphrase(KEY))),
        (NETWORK.to_vec(), Some(KEY.to_vec()))
    );
}

#[test]
fn the_lengths_count_the_octets_of_the_name_and_the_characters_of_the_passphrase() {
    assert_eq!(
        Credentials::protected(ssid(NETWORK), passphrase(PASSPHRASE)).lengths(),
        Lengths {
            ssid: 13,
            passphrase: Some(18)
        }
    );
    assert_eq!(
        Credentials::protected(ssid(b"n"), passphrase(KEY)).lengths(),
        Lengths {
            ssid: 1,
            passphrase: Some(64)
        }
    );
    assert_eq!(
        Credentials::open(ssid(&[b'n'; SSID_CAPACITY])).lengths(),
        Lengths {
            ssid: 32,
            passphrase: None
        }
    );
}

#[test]
fn the_debug_forms_show_lengths_alone() {
    assert_eq!(format!("{:?}", ssid(NETWORK)), "Ssid { length: 13, .. }");
    assert_eq!(
        format!("{:?}", passphrase(PASSPHRASE)),
        "Passphrase { length: 18, .. }"
    );
    assert_eq!(
        format!("{:?}", passphrase(KEY)),
        "Passphrase { length: 64, .. }"
    );
    assert_eq!(
        format!("{:?}", Credentials::open(ssid(NETWORK))),
        "Credentials { ssid: Ssid { length: 13, .. }, passphrase: None }"
    );
    assert_eq!(
        format!(
            "{:?}",
            Credentials::protected(ssid(NETWORK), passphrase(PASSPHRASE))
        ),
        "Credentials { ssid: Ssid { length: 13, .. }, passphrase: Some(Passphrase { length: 18, .. }) }"
    );
}

#[test]
fn the_debug_form_holds_neither_the_network_name_nor_the_passphrase() {
    let protected = Credentials::protected(ssid(NETWORK), passphrase(PASSPHRASE));
    let rejected = sealed(&joined(&[
        &[13],
        NETWORK,
        &[1, 18],
        b"synthetic\x7Fhorse 9!",
    ]));
    assert_eq!(decode(&rejected).err(), Some(RecordFault::Text));
    let shown = [
        format!("{protected:?}"),
        format!("{protected:#?}"),
        format!("{protected:x?}"),
        format!("{:?}", Credentials::open(ssid(NETWORK))),
        format!("{:?}", ssid(NETWORK)),
        format!("{:?}", passphrase(PASSPHRASE)),
        format!("{:?}", passphrase(KEY)),
        format!("{:?}", Passphrase::new(b"synthetic\x7Fhorse")),
        format!("{:?}", decode(&rejected)),
    ];
    for text in &shown {
        assert!(!text.contains("synthetic"), "{text}");
        assert!(!text.contains("0123456789"), "{text}");
        assert!(!text.contains(&decimal(&NETWORK[..3])), "{text}");
        assert!(!text.contains(&decimal(&PASSPHRASE[..3])), "{text}");
        assert!(!text.contains(&decimal(&KEY[..3])), "{text}");
    }
    let other = Credentials::protected(ssid(OTHER_NETWORK), passphrase(OTHER_PASSPHRASE));
    for (first, second) in [
        (format!("{protected:?}"), format!("{other:?}")),
        (format!("{protected:#?}"), format!("{other:#?}")),
        (format!("{protected:x?}"), format!("{other:x?}")),
        (
            format!("{:?}", passphrase(KEY)),
            format!("{:?}", passphrase(&[b'0'; KEY_DIGITS])),
        ),
    ] {
        assert_eq!(first, second);
    }
}

#[test]
fn credentials_survive_their_record() {
    let every: Vec<u8> = (1..=u8::MAX).collect();
    let mut all = Vec::from([
        Credentials::open(ssid(b"n")),
        Credentials::open(ssid(NETWORK)),
        Credentials::protected(ssid(NETWORK), passphrase(PASSPHRASE)),
        Credentials::protected(ssid(b"n"), passphrase(&[b' '; SHORTEST_PASSPHRASE])),
        Credentials::protected(
            ssid(&[0xFF; SSID_CAPACITY]),
            passphrase(&[b'~'; LONGEST_PASSPHRASE]),
        ),
        Credentials::protected(ssid(&[0x01; SSID_CAPACITY]), passphrase(KEY)),
    ]);
    all.extend(
        every
            .chunks(SSID_CAPACITY)
            .map(|octets| Credentials::open(ssid(octets))),
    );
    assert_eq!(all.len(), 14);
    for credentials in all {
        let record = encoded(&credentials);
        assert!(record.len() <= RECORD_CAPACITY, "{}", record.len());
        let decoded = decode(&record);
        assert_eq!(decoded.as_ref().map(encoded).ok(), Some(record));
        assert_eq!(decoded, Ok(credentials));
    }
}

#[test]
fn the_record_has_the_documented_layout() {
    let record = encoded(&Credentials::protected(
        ssid(b"Desk"),
        passphrase(PASSPHRASE),
    ));
    let mut expected = Vec::from(*b"P4KW");
    expected.extend([1, 25, 0, 4]);
    expected.extend_from_slice(b"Desk");
    expected.extend([1, 18]);
    expected.extend_from_slice(PASSPHRASE);
    let checksum = crc32(&expected[MAGIC.len()..]);
    expected.extend(checksum.to_le_bytes());
    assert_eq!(record, expected);

    let record = encoded(&Credentials::open(ssid(b"Desk")));
    let mut expected = Vec::from(*b"P4KW");
    expected.extend([1, 6, 0, 4]);
    expected.extend_from_slice(b"Desk");
    expected.push(0);
    let checksum = crc32(&expected[MAGIC.len()..]);
    expected.extend(checksum.to_le_bytes());
    assert_eq!(record, expected);
    assert_eq!((MAGIC, FORMAT, RECORD_CAPACITY), (*b"P4KW", 1, 110));
}

#[test]
fn encoding_needs_room_for_the_whole_record() {
    let longest = Credentials::protected(ssid(&[0xFF; SSID_CAPACITY]), passphrase(KEY));
    let mut out = [0_u8; RECORD_CAPACITY + 1];
    assert_eq!(encode(&longest, &mut out), Ok(RECORD_CAPACITY));
    assert_eq!(
        encode(&longest, &mut out[..RECORD_CAPACITY]),
        Ok(RECORD_CAPACITY)
    );
    assert_eq!(
        encode(&longest, &mut out[..RECORD_CAPACITY - 1]),
        Err(RecordFault::Room)
    );
}

#[test]
fn the_envelope_of_a_credentials_record_is_checked() {
    let longest = encoded(&Credentials::protected(
        ssid(&[0xFF; SSID_CAPACITY]),
        passphrase(KEY),
    ));
    for length in 0..longest.len() {
        assert_eq!(
            decode(&longest[..length]),
            Err(RecordFault::Truncated),
            "{length}"
        );
    }
    let record = encoded(&Credentials::protected(
        ssid(NETWORK),
        passphrase(PASSPHRASE),
    ));
    let mut trailing = record.clone();
    trailing.push(0);
    assert_eq!(decode(&trailing), Err(RecordFault::Trailing));
    for at in HEADER_BYTES..record.len() {
        let mut flipped = record.clone();
        flipped[at] ^= 1;
        assert_eq!(decode(&flipped), Err(RecordFault::Checksum), "{at}");
    }
    for format in [0, 2, u8::MAX] {
        let mut other = record.clone();
        other[MAGIC.len()] = format;
        assert_eq!(
            decode(&resealed(other)),
            Err(RecordFault::Format(format)),
            "{format}"
        );
    }
    for magic in [*b"P4KS", *b"P4KP", *b"p4kw"] {
        let mut other = record.clone();
        other[..MAGIC.len()].copy_from_slice(&magic);
        assert_eq!(decode(&other), Err(RecordFault::Magic), "{magic:?}");
    }
    let mut stored = [0_u8; settings::RECORD_BYTES];
    let length = settings::encode(&Settings::DEFAULT, &mut stored)
        .unwrap_or_else(|fault| unreachable!("settings fit their record: {fault:?}"));
    assert_eq!(decode(&stored[..length]), Err(RecordFault::Magic));
}

#[test]
fn each_field_outside_its_rule_is_rejected() {
    assert_eq!(
        decode(&sealed(&joined(&[&[4], b"Desk", &[1, 9], b"pass word"]))),
        Ok(Credentials::protected(
            ssid(b"Desk"),
            passphrase(b"pass word")
        ))
    );
    assert_eq!(decode(&sealed(&[0, 0])), Err(RecordFault::Capacity));
    assert_eq!(
        decode(&sealed(&joined(&[&[4], b"De\0k", &[0]]))),
        Err(RecordFault::Text)
    );
    assert_eq!(
        decode(&sealed(&joined(&[&[33], &[b'n'; SSID_CAPACITY + 1], &[0]]))),
        Err(RecordFault::Capacity)
    );
    for kind in [2, 3, u8::MAX] {
        assert_eq!(
            decode(&sealed(&joined(&[&[4], b"Desk", &[kind]]))),
            Err(RecordFault::Tag(kind)),
            "{kind}"
        );
    }
    for length in [0, SHORTEST_PASSPHRASE - 1, KEY_DIGITS + 1] {
        let count = u8::try_from(length).unwrap_or(u8::MAX);
        assert_eq!(
            decode(&sealed(&joined(&[
                &[4],
                b"Desk",
                &[1, count],
                &vec![b'0'; length]
            ]))),
            Err(RecordFault::Capacity),
            "{length}"
        );
    }
    for byte in [0x1F, 0x7F, 0x80, 0xFF] {
        let mut text = *b"pass word";
        text[4] = byte;
        assert_eq!(
            decode(&sealed(&joined(&[&[4], b"Desk", &[1, 9], &text]))),
            Err(RecordFault::Text),
            "{byte:#04x}"
        );
    }
    let mut key = *KEY;
    key[KEY_DIGITS - 1] = b'g';
    assert_eq!(
        decode(&sealed(&joined(&[&[4], b"Desk", &[1, 64], &key]))),
        Err(RecordFault::Text)
    );
}

#[test]
fn a_body_with_a_byte_after_its_fields_or_without_a_field_is_rejected() {
    assert_eq!(
        decode(&sealed(&joined(&[&[4], b"Desk", &[0, 64], KEY]))),
        Err(RecordFault::Leftover)
    );
    assert_eq!(
        decode(&sealed(&joined(&[
            &[4],
            b"Desk",
            &[1, 9],
            b"pass word",
            &[0]
        ]))),
        Err(RecordFault::Leftover)
    );
    let bodies = [
        Vec::new(),
        Vec::from([4]),
        joined(&[&[10], b"De"]),
        joined(&[&[4], b"Desk"]),
        joined(&[&[4], b"Desk", &[1]]),
        joined(&[&[4], b"Desk", &[1, 18], b"synth"]),
    ];
    for body in &bodies {
        assert_eq!(
            decode(&sealed(body)),
            Err(RecordFault::Truncated),
            "{body:?}"
        );
    }
}

const STATES: [Station; 7] = [
    Station::Unset,
    Station::Joining { failures: 0 },
    Station::Joining { failures: 3 },
    Station::Waiting { failures: 1 },
    Station::Waiting { failures: 4 },
    Station::Up { failures: 0 },
    Station::Up { failures: 2 },
];

#[test]
fn a_station_without_credentials_joins_nothing_until_credentials_are_kept() {
    for event in [
        StationEvent::Forgotten,
        StationEvent::Joined,
        StationEvent::Failed,
        StationEvent::Lost,
        StationEvent::Waited,
        StationEvent::Synchronized,
        StationEvent::Unsynchronized,
    ] {
        assert_eq!(
            Station::Unset.take(event),
            (Station::Unset, None),
            "{event:?}"
        );
    }
    assert_eq!(
        Station::Unset.take(StationEvent::Kept),
        (Station::Joining { failures: 0 }, Some(StationAsk::Join))
    );
}

#[test]
fn kept_credentials_join_at_once_from_every_state() {
    for state in STATES {
        assert_eq!(
            state.take(StationEvent::Kept),
            (Station::Joining { failures: 0 }, Some(StationAsk::Join)),
            "{state:?}"
        );
    }
}

#[test]
fn forgotten_credentials_leave_the_network_from_every_state_but_unset() {
    for state in STATES {
        let ask = (state != Station::Unset).then_some(StationAsk::Leave);
        assert_eq!(
            state.take(StationEvent::Forgotten),
            (Station::Unset, ask),
            "{state:?}"
        );
    }
}

#[test]
fn a_joined_link_counts_as_up_and_asks_for_the_clock_at_once() {
    for failures in [0, 3, u16::MAX] {
        assert_eq!(
            Station::Joining { failures }.take(StationEvent::Joined),
            (Station::Up { failures: 0 }, Some(StationAsk::Synchronize))
        );
    }
    assert_eq!(
        Station::Up { failures: 2 }.take(StationEvent::Joined),
        (Station::Up { failures: 2 }, None),
        "a link that is up takes no second join"
    );
}

#[test]
fn a_synchronization_that_gives_the_time_asks_again_after_an_hour() {
    assert_eq!(SYNCHRONIZED_WAIT_US, 3_600_000_000);
    for failures in [0, 3, u16::MAX] {
        assert_eq!(
            Station::Up { failures }.take(StationEvent::Synchronized),
            (
                Station::Up { failures: 0 },
                Some(StationAsk::Wait(SYNCHRONIZED_WAIT_US))
            ),
            "{failures}"
        );
    }
    assert_eq!(
        Station::Up { failures: 0 }.take(StationEvent::Waited),
        (Station::Up { failures: 0 }, Some(StationAsk::Synchronize)),
        "the end of the wait asks for the clock again"
    );
}

#[test]
fn a_failed_synchronization_waits_longer_after_each_failure_and_asks_again() {
    let mut state = Station::Joining { failures: 0 }
        .take(StationEvent::Joined)
        .0;
    let mut waits = Vec::new();
    for failures in 1..=10 {
        let (waiting, ask) = state.take(StationEvent::Unsynchronized);
        assert_eq!(waiting, Station::Up { failures });
        let Some(StationAsk::Wait(wait)) = ask else {
            unreachable!("a failed synchronization asks for a wait, not {ask:?}")
        };
        waits.push(wait / 1_000_000);
        let (asking, ask) = waiting.take(StationEvent::Waited);
        assert_eq!(asking, Station::Up { failures });
        assert_eq!(
            ask,
            Some(StationAsk::Synchronize),
            "the end of a wait asks for the clock"
        );
        state = asking;
    }
    assert_eq!(waits, [2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
    assert_eq!(
        Station::Up { failures: u16::MAX }.take(StationEvent::Unsynchronized),
        (
            Station::Up { failures: u16::MAX },
            Some(StationAsk::Wait(LONGEST_WAIT_US))
        ),
        "the count of failures stops at its largest value"
    );
}

#[test]
fn a_failed_join_waits_longer_after_each_failure_up_to_the_longest_wait() {
    let mut state = Station::Unset.take(StationEvent::Kept).0;
    let mut waits = Vec::new();
    for failures in 1..=10 {
        let (waiting, ask) = state.take(StationEvent::Failed);
        assert_eq!(waiting, Station::Waiting { failures });
        let Some(StationAsk::Wait(wait)) = ask else {
            unreachable!("a failed join asks for a wait, not {ask:?}")
        };
        waits.push(wait / 1_000_000);
        let (joining, ask) = waiting.take(StationEvent::Waited);
        assert_eq!(joining, Station::Joining { failures });
        assert_eq!(ask, Some(StationAsk::Join), "the end of a wait joins");
        state = joining;
    }
    assert_eq!(waits, [2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
    assert_eq!(wait_after(1), FIRST_WAIT_US);
    assert_eq!(wait_after(u16::MAX), LONGEST_WAIT_US);
    assert_eq!(
        Station::Joining { failures: u16::MAX }.take(StationEvent::Failed),
        (
            Station::Waiting { failures: u16::MAX },
            Some(StationAsk::Wait(LONGEST_WAIT_US))
        ),
        "the count of failures stops at its largest value"
    );
}

#[test]
fn a_lost_link_joins_again_at_once_and_its_next_failure_waits_the_first_wait() {
    let (joining, ask) = Station::Up { failures: 2 }.take(StationEvent::Lost);
    assert_eq!(
        (joining, ask),
        (Station::Joining { failures: 0 }, Some(StationAsk::Join))
    );
    assert_eq!(
        joining.take(StationEvent::Failed),
        (
            Station::Waiting { failures: 1 },
            Some(StationAsk::Wait(FIRST_WAIT_US))
        )
    );
}

#[test]
fn a_report_that_its_state_awaits_no_longer_changes_nothing() {
    let joining = Station::Joining { failures: 3 };
    let waiting = Station::Waiting { failures: 4 };
    for (state, event) in [
        (joining, StationEvent::Lost),
        (joining, StationEvent::Waited),
        (joining, StationEvent::Synchronized),
        (joining, StationEvent::Unsynchronized),
        (waiting, StationEvent::Joined),
        (waiting, StationEvent::Failed),
        (waiting, StationEvent::Lost),
        (waiting, StationEvent::Synchronized),
        (waiting, StationEvent::Unsynchronized),
        (Station::Up { failures: 2 }, StationEvent::Failed),
    ] {
        assert_eq!(state.take(event), (state, None), "{state:?} {event:?}");
    }
}

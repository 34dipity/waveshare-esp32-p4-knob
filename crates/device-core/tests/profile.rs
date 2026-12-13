use device_core::{
    binding::{
        Action, ActionFault, Hold, KnobFeel, Layer, LayerChange, Macro, Name, Page, Profile,
        ProfileChange, ProfileFault, SoftKey, Trigger,
    },
    hid::{
        Axis, Buttons, ConsumerReport, ConsumerUsage, KeyCode, KeyboardReport, Modifiers,
        PointerReport, Report,
    },
    icon::Icon,
    midi::{Channel, Controller, Data, Encoding, MidiAction, Velocity},
    mqtt::EventType,
    profile::{FORMAT, MAGIC, RECORD_CAPACITY, chosen, decode, encode},
    record::{RecordFault, crc32},
};

const HEADER: usize = 7;
const CHECKSUM: usize = 4;
const NAME_LENGTH: usize = 7;
const NAME: usize = 8;
const HOME: usize = 9;
const LAYER_COUNT: usize = 10;
const LAYER_NAME_LENGTH: usize = 11;
const LAYER_NAME: usize = 12;
const LAYER_ICON: usize = 13;
const FLAGS: usize = 14;
const STROKES: usize = 15;
const CHANNEL: usize = 16;
const ACTION: usize = 17;

fn name(text: &str) -> Name {
    Name::new(text).unwrap_or_else(|| unreachable!("test names are valid"))
}

fn chord(modifiers: Modifiers, keys: &[KeyCode]) -> KeyboardReport {
    KeyboardReport::chord(modifiers, keys).unwrap_or_else(|| unreachable!("test chords are valid"))
}

fn pointer(buttons: Buttons, x: i32, y: i32, wheel: i32, pan: i32) -> PointerReport {
    PointerReport {
        buttons,
        x: Axis::clamped(x),
        y: Axis::clamped(y),
        wheel: Axis::clamped(wheel),
        pan: Axis::clamped(pan),
    }
}

fn steps(presses: &[Report]) -> Macro {
    Macro::new(presses).unwrap_or_else(|| unreachable!("test macros are valid"))
}

fn built(layers: &[Layer], macros: &[Macro], home: u8) -> Profile {
    Profile::new(name("T"), layers, macros, home)
        .unwrap_or_else(|fault| unreachable!("test profiles are valid: {fault:?}"))
}

fn page(text: &str, keys: &[SoftKey]) -> Page {
    Page::new(name(text), keys).unwrap_or_else(|| unreachable!("test pages are valid"))
}

fn paged(profile: Profile, pages: &[Page]) -> Profile {
    profile
        .with_pages(pages)
        .unwrap_or_else(|fault| unreachable!("test pages fit their profile: {fault:?}"))
}

fn page_count(profile: &Profile) -> usize {
    assert_eq!(profile.page_count(), 0);
    encoded(profile).len() - CHECKSUM - 1
}

fn tiny(action: Action, macros: &[Macro]) -> Profile {
    built(
        &[Layer::new(name("L")).bind(Trigger::Clockwise, action)],
        macros,
        0,
    )
}

#[test]
fn a_host_action_keeps_its_number_through_a_record() {
    let profile = tiny(Action::Host(0xBEEF), &[]);
    let record = encoded(&profile);
    assert_eq!(record.get(ACTION..ACTION + 3), Some(&[7, 0xEF, 0xBE][..]));
    assert_eq!(decode(&record), Ok(profile));
}

#[test]
fn a_profile_action_keeps_its_change_through_a_record() {
    for (change, bytes) in [
        (ProfileChange::Next, &[10, 0][..]),
        (ProfileChange::Previous, &[10, 1][..]),
        (ProfileChange::To(3), &[10, 2, 3][..]),
    ] {
        let profile = tiny(Action::Profile(change), &[]);
        let record = encoded(&profile);
        assert_eq!(record.get(ACTION..ACTION + bytes.len()), Some(bytes));
        assert_eq!(decode(&record), Ok(profile));
    }
    let last = tiny(Action::Profile(ProfileChange::To(3)), &[]);
    assert_eq!(
        rejected(&last, &[(ACTION + 2, 4)]),
        Some(RecordFault::Tag(4)),
        "a slot past the last one"
    );
    assert_eq!(
        rejected(&last, &[(ACTION + 1, 3)]),
        Some(RecordFault::Tag(3)),
        "a change without a code"
    );
}

#[test]
fn a_change_of_profile_selects_the_next_or_previous_filled_slot_and_wraps() {
    let filled = [true, false, true, true];
    assert_eq!(chosen(filled, 0, ProfileChange::Next), Some(2));
    assert_eq!(chosen(filled, 3, ProfileChange::Next), Some(0));
    assert_eq!(chosen(filled, 0, ProfileChange::Previous), Some(3));
    assert_eq!(chosen(filled, 2, ProfileChange::Previous), Some(0));
    assert_eq!(
        chosen([true, false, false, false], 0, ProfileChange::Next),
        None,
        "the active slot alone holds a profile"
    );
}

#[test]
fn a_change_to_an_empty_absent_or_active_slot_selects_nothing() {
    let filled = [true, false, true, false];
    assert_eq!(chosen(filled, 0, ProfileChange::To(2)), Some(2));
    assert_eq!(
        chosen(filled, 0, ProfileChange::To(1)),
        None,
        "an empty slot"
    );
    assert_eq!(
        chosen(filled, 0, ProfileChange::To(4)),
        None,
        "no such slot"
    );
    assert_eq!(
        chosen(filled, 2, ProfileChange::To(2)),
        None,
        "the active slot"
    );
}

#[test]
fn an_assistant_action_keeps_its_event_type_through_a_record() {
    for (event, code) in [
        (EventType::Clockwise, 0),
        (EventType::Counterclockwise, 1),
        (EventType::Tap, 2),
    ] {
        let profile = tiny(Action::Assistant(event), &[]);
        let record = encoded(&profile);
        assert_eq!(record.get(ACTION..ACTION + 2), Some(&[9, code][..]));
        assert_eq!(decode(&record), Ok(profile));
    }
    let tap = tiny(Action::Assistant(EventType::Tap), &[]);
    for code in [3, 0xFF] {
        assert_eq!(
            rejected(&tap, &[(ACTION + 1, code)]),
            Some(RecordFault::Tag(code)),
            "an event type without a code"
        );
    }
}

fn rich() -> Profile {
    let undo = chord(Modifiers::LEFT_GUI, &[KeyCode::Z]);
    let volume = Layer::new(name("Volume"))
        .with_icon(Icon::VolumeUp)
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        )
        .bind(
            Trigger::Counterclockwise,
            Action::Consumer(ConsumerUsage::VOLUME_DECREMENT),
        )
        .bind(Trigger::Tap, Action::Consumer(ConsumerUsage::MUTE))
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next))
        .bind(Trigger::SwipeRight, Action::Layer(LayerChange::Previous))
        .bind(Trigger::SwipeUp, Action::Layer(LayerChange::To(2)))
        .bind(Trigger::SwipeDown, Action::Macro(1));
    let scroll = Layer::new(name("Scroll"))
        .with_feel(
            KnobFeel::new(true, 3, false)
                .unwrap_or(KnobFeel::PLAIN)
                .accelerated(),
        )
        .bind(
            Trigger::Clockwise,
            Action::Pointer(pointer(Buttons::NONE, 0, 0, -1, 0)),
        )
        .bind(
            Trigger::HeldClockwise,
            Action::Pointer(pointer(
                Buttons::MIDDLE.with(Buttons::BACK),
                -127,
                127,
                0,
                5,
            )),
        )
        .bind(Trigger::Tap, Action::Keys(undo))
        .bind(
            Trigger::SwipeDown,
            Action::Keys(chord(Modifiers::LEFT_SHIFT, &[])),
        );
    let quick = Layer::new(name("Undo / Redo!"))
        .temporary()
        .bind(
            Trigger::DoubleTap,
            Action::Keys(chord(
                Modifiers::from_bits(0xFF),
                &[
                    KeyCode::A,
                    KeyCode::Z,
                    KeyCode::F13,
                    KeyCode::F24,
                    KeyCode::new(0xDD).unwrap_or(KeyCode::A),
                    KeyCode::new(0x05).unwrap_or(KeyCode::A),
                ],
            )),
        )
        .bind(Trigger::SwipeUp, Action::Macro(0));
    let macros = [
        steps(&[Report::Consumer(ConsumerReport::pressed(
            ConsumerUsage::PLAY_PAUSE,
        ))]),
        steps(&[
            Report::Keyboard(undo),
            Report::Pointer(pointer(Buttons::PRIMARY, 0, 0, 0, 0)),
            Report::Consumer(ConsumerReport::pressed(
                ConsumerUsage::new(ConsumerUsage::HIGHEST).unwrap_or(ConsumerUsage::MUTE),
            )),
        ]),
    ];
    let pages = [
        page(
            "Edit",
            &[
                SoftKey::new(
                    name("Undo"),
                    Icon::Undo,
                    Action::Keys(chord(Modifiers::LEFT_GUI, &[KeyCode::Z])),
                ),
                SoftKey::new(
                    name("Mute"),
                    Icon::MicOff,
                    Action::Consumer(ConsumerUsage::MUTE),
                ),
                SoftKey::new(name("Home"), Icon::Info, Action::Layer(LayerChange::To(0))),
            ],
        ),
        page(
            "Run",
            &[SoftKey::new(name("Run"), Icon::Timer, Action::Macro(0))],
        ),
    ];
    paged(built(&[volume, scroll, quick], &macros, 1), &pages)
}

fn largest() -> Profile {
    let keys: Vec<KeyCode> = (0x04..0x0A).filter_map(KeyCode::new).collect();
    let full = chord(Modifiers::from_bits(0xFF), &keys);
    let mut layer = Layer::new(name("Twelve chars"));
    for trigger in Trigger::ALL {
        layer = layer.bind(trigger, Action::Keys(full));
    }
    let step = steps(&[Report::Keyboard(full); Macro::STEPS]);
    let key = SoftKey::new(name("Twelve chars"), Icon::ZoomIn, Action::Keys(full));
    let pages = [page("Twelve chars", &[key; Page::KEYS]); Profile::PAGES];
    let profile = Profile::new(
        name("Twelve chars"),
        &[layer; Profile::LAYERS],
        &[step; Profile::MACROS],
        7,
    )
    .unwrap_or_else(|fault| unreachable!("the largest profile is valid: {fault:?}"));
    paged(profile, &pages)
}

fn encoded(profile: &Profile) -> Vec<u8> {
    let mut out = [0_u8; 4096];
    let length = encode(profile, &mut out)
        .unwrap_or_else(|fault| unreachable!("a profile fits 4096 bytes: {fault:?}"));
    out[..length].to_vec()
}

fn sealed(mut record: Vec<u8>) -> Vec<u8> {
    let end = record.len() - CHECKSUM;
    let body = u16::try_from(end - HEADER).unwrap_or(u16::MAX);
    record[5..HEADER].copy_from_slice(&body.to_le_bytes());
    let checksum = crc32(&record[MAGIC.len()..end]);
    record[end..].copy_from_slice(&checksum.to_le_bytes());
    record
}

fn patched(profile: &Profile, changes: &[(usize, u8)]) -> Vec<u8> {
    let mut record = encoded(profile);
    for (offset, value) in changes {
        record[*offset] = *value;
    }
    sealed(record)
}

fn rejected(profile: &Profile, changes: &[(usize, u8)]) -> Option<RecordFault> {
    decode(&patched(profile, changes)).err()
}

#[test]
fn a_profile_survives_its_record() {
    for profile in [tiny(Action::None, &[]), rich(), largest()] {
        assert_eq!(decode(&encoded(&profile)), Ok(profile));
    }
}

#[test]
fn the_record_wraps_its_body_in_magic_format_length_and_checksum() {
    let record = encoded(&rich());
    let end = record.len() - CHECKSUM;
    assert_eq!(record[..4], MAGIC);
    assert_eq!(MAGIC, *b"P4KP");
    assert_eq!(record[4], FORMAT);
    assert_eq!(
        usize::from(u16::from_le_bytes([record[5], record[6]])),
        end - HEADER
    );
    assert_eq!(record[end..], crc32(&record[4..end]).to_le_bytes());
}

#[test]
fn the_smallest_record_has_the_documented_layout() {
    let record = encoded(&tiny(
        Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        &[],
    ));
    let mut expected = Vec::from(*b"P4KP");
    expected.extend([FORMAT, 24, 0]);
    expected.extend([1, b'T', 0, 1]);
    expected.extend([1, b'L', Icon::Info.code(), 0b010, 1, 0]);
    expected.extend([1, 0xE9, 0x00]);
    expected.extend([0; Trigger::COUNT - 1]);
    expected.extend([0, 0]);
    let checksum = crc32(&expected[4..]);
    expected.extend(checksum.to_le_bytes());
    assert_eq!(record, expected);
    assert_eq!(
        [
            NAME_LENGTH,
            NAME,
            HOME,
            LAYER_COUNT,
            LAYER_NAME_LENGTH,
            LAYER_NAME,
            LAYER_ICON,
            FLAGS,
            STROKES,
            CHANNEL,
            ACTION
        ]
        .map(|offset| record[offset]),
        [1, b'T', 0, 1, 1, b'L', 8, 0b010, 1, 0, 1]
    );
}

#[test]
fn the_feel_flags_mark_direction_tick_and_duration() {
    let layer = |feel: Option<KnobFeel>, temporary: bool| {
        let layer = Layer::new(name("L")).with_feel(feel.unwrap_or(KnobFeel::PLAIN));
        encoded(&built(
            &[if temporary { layer.temporary() } else { layer }],
            &[],
            0,
        ))
    };
    assert_eq!(layer(KnobFeel::new(false, 1, false), false)[FLAGS], 0b000);
    assert_eq!(layer(KnobFeel::new(true, 1, false), false)[FLAGS], 0b001);
    assert_eq!(layer(KnobFeel::new(false, 1, true), false)[FLAGS], 0b010);
    assert_eq!(layer(KnobFeel::new(false, 1, false), true)[FLAGS], 0b100);
    let accelerated = |feel: Option<KnobFeel>| feel.map(KnobFeel::accelerated);
    assert_eq!(
        layer(accelerated(KnobFeel::new(false, 1, false)), false)[FLAGS],
        0b1000
    );
    assert_eq!(
        layer(accelerated(KnobFeel::new(true, 8, true)), true)[FLAGS..=STROKES],
        [0b1111, 8]
    );
}

#[test]
fn each_action_has_its_documented_bytes() {
    let action = |action: Action, length: usize| {
        let macros = [steps(&[Report::Consumer(ConsumerReport::pressed(
            ConsumerUsage::MUTE,
        ))])];
        encoded(&tiny(action, &macros))[ACTION..ACTION + length].to_vec()
    };
    assert_eq!(action(Action::None, 1), [0]);
    assert_eq!(
        action(
            Action::Consumer(ConsumerUsage::new(0x022D).unwrap_or(ConsumerUsage::MUTE)),
            3
        ),
        [1, 0x2D, 0x02]
    );
    assert_eq!(
        action(
            Action::Keys(chord(Modifiers::LEFT_GUI, &[KeyCode::Z, KeyCode::A])),
            5
        ),
        [2, 0x08, 2, 0x1D, 0x04]
    );
    assert_eq!(
        action(
            Action::Pointer(pointer(Buttons::SECONDARY, 1, -1, 127, -127)),
            6
        ),
        [3, 0x02, 0x01, 0xFF, 0x7F, 0x81]
    );
    assert_eq!(action(Action::Macro(0), 2), [4, 0]);
    assert_eq!(action(Action::Layer(LayerChange::Next), 2), [5, 0]);
    assert_eq!(action(Action::Layer(LayerChange::Previous), 2), [5, 1]);
    assert_eq!(action(Action::Layer(LayerChange::To(0)), 3), [5, 2, 0]);
}

#[test]
fn a_macro_step_has_the_bytes_of_its_report() {
    let macros = [steps(&[
        Report::Keyboard(chord(Modifiers::LEFT_SHIFT, &[KeyCode::F13])),
        Report::Consumer(ConsumerReport::pressed(ConsumerUsage::MUTE)),
        Report::Pointer(pointer(Buttons::PRIMARY, 0, 0, -1, 0)),
    ])];
    let record = encoded(&tiny(Action::None, &macros));
    let pages = record.len() - CHECKSUM - 1;
    assert_eq!(
        record[ACTION + Trigger::COUNT..pages],
        [
            1, 3, 1, 0x02, 1, 0x68, 2, 0xE2, 0x00, 3, 0x01, 0, 0, 0xFF, 0
        ]
    );
    assert_eq!(record[pages], 0, "a profile without a page counts none");
}

#[test]
fn a_page_has_its_documented_bytes() {
    let plain = tiny(Action::None, &[]);
    let start = page_count(&plain);
    let keys = [
        SoftKey::new(
            name("Cut"),
            Icon::Lock,
            Action::Consumer(ConsumerUsage::MUTE),
        ),
        SoftKey::new(name("Go"), Icon::Undo, Action::Layer(LayerChange::Next)),
    ];
    let record = encoded(&paged(plain, &[page("Pg", &keys)]));
    let end = record.len() - CHECKSUM;
    let mut expected = Vec::from([1, 2, b'P', b'g', 2]);
    expected.extend([3, b'C', b'u', b't', Icon::Lock.code(), 1, 0xE2, 0x00]);
    expected.extend([2, b'G', b'o', Icon::Undo.code(), 5, 0]);
    assert_eq!(record[start..end], expected);
}

#[test]
fn the_fields_of_a_page_are_checked() {
    let plain = tiny(Action::None, &[]);
    let pages = page_count(&plain);
    let key = SoftKey::new(name("K"), Icon::Info, Action::None);
    let one = paged(plain, &[page("P", &[key])]);
    assert_eq!(decode(&encoded(&one)), Ok(one));
    for changes in [
        [(pages, 5)],
        [(pages, 255)],
        [(pages + 1, 0)],
        [(pages + 1, 13)],
        [(pages + 3, 0)],
        [(pages + 3, 6)],
        [(pages + 4, 0)],
        [(pages + 4, 13)],
    ] {
        assert_eq!(
            rejected(&one, &changes),
            Some(RecordFault::Capacity),
            "{changes:?}"
        );
    }
    for code in [0, 200] {
        assert_eq!(
            rejected(&one, &[(pages + 6, code)]),
            Some(RecordFault::Icon(code))
        );
    }
    assert_eq!(
        rejected(&one, &[(pages + 7, 11)]),
        Some(RecordFault::Tag(11))
    );

    let jump = SoftKey::new(name("K"), Icon::Info, Action::Layer(LayerChange::To(0)));
    let jumping = paged(tiny(Action::None, &[]), &[page("P", &[jump])]);
    assert_eq!(
        rejected(&jumping, &[(pages + 9, 1)]),
        Some(RecordFault::Profile(ProfileFault::Key {
            page: 0,
            key: 0,
            fault: ActionFault::Layer(1)
        }))
    );
    let macros = [steps(&[Report::Consumer(ConsumerReport::pressed(
        ConsumerUsage::MUTE,
    ))])];
    let with_macro = tiny(Action::None, &macros);
    let pages = page_count(&with_macro);
    let run = SoftKey::new(name("K"), Icon::Info, Action::Macro(0));
    let running = paged(with_macro, &[page("P", &[run])]);
    assert_eq!(
        rejected(&running, &[(pages + 8, 1)]),
        Some(RecordFault::Profile(ProfileFault::Key {
            page: 0,
            key: 0,
            fault: ActionFault::Macro(1)
        }))
    );
}

#[test]
fn the_largest_profile_fills_the_record_capacity() {
    assert_eq!(encoded(&largest()).len(), RECORD_CAPACITY);
    assert_eq!(RECORD_CAPACITY, 1984);
    assert!(encoded(&rich()).len() < RECORD_CAPACITY);
}

#[test]
fn encoding_needs_room_for_the_whole_record() {
    let profile = rich();
    let length = encoded(&profile).len();
    let mut out = [0_u8; 4096];
    assert_eq!(encode(&profile, &mut out[..length]), Ok(length));
    for room in [0, 1, HEADER, length - CHECKSUM, length - 1] {
        assert_eq!(
            encode(&profile, &mut out[..room]),
            Err(RecordFault::Room),
            "room {room}"
        );
    }
}

#[test]
fn every_prefix_of_a_record_is_truncated() {
    let record = encoded(&rich());
    for length in 0..record.len() {
        assert_eq!(
            decode(&record[..length]),
            Err(RecordFault::Truncated),
            "length {length}"
        );
    }
}

#[test]
fn the_envelope_rejects_a_wrong_magic_format_length_and_checksum() {
    let profile = rich();
    let record = encoded(&profile);
    let end = record.len() - CHECKSUM;

    let mut magic = record.clone();
    magic[0] = b'X';
    assert_eq!(decode(&magic), Err(RecordFault::Magic));

    assert_eq!(rejected(&profile, &[(4, 2)]), Some(RecordFault::Format(2)));
    assert_eq!(rejected(&profile, &[(4, 0)]), Some(RecordFault::Format(0)));

    let mut trailing = record.clone();
    trailing.push(0);
    assert_eq!(decode(&trailing), Err(RecordFault::Trailing));

    let mut longer = record.clone();
    longer[5] = longer[5].wrapping_add(1);
    assert_eq!(decode(&longer), Err(RecordFault::Truncated));
    let mut shorter = record.clone();
    shorter[5] = shorter[5].wrapping_sub(1);
    assert_eq!(decode(&shorter), Err(RecordFault::Trailing));

    for index in HEADER..record.len() {
        let mut flipped = record.clone();
        flipped[index] ^= 0x01;
        assert_eq!(
            decode(&flipped),
            Err(RecordFault::Checksum),
            "byte {index} of {end}"
        );
    }
}

#[test]
fn a_count_or_a_length_past_its_capacity_is_rejected() {
    let plain = tiny(Action::None, &[]);
    for changes in [
        [(NAME_LENGTH, 0)],
        [(NAME_LENGTH, 13)],
        [(LAYER_COUNT, 9)],
        [(LAYER_COUNT, 255)],
        [(LAYER_NAME_LENGTH, 0)],
        [(LAYER_NAME_LENGTH, 13)],
    ] {
        assert_eq!(
            rejected(&plain, &changes),
            Some(RecordFault::Capacity),
            "{changes:?}"
        );
    }
    let keys = tiny(Action::Keys(chord(Modifiers::NONE, &[KeyCode::A])), &[]);
    assert_eq!(
        rejected(&keys, &[(ACTION + 2, 7)]),
        Some(RecordFault::Capacity)
    );
    let macros = [steps(&[Report::Consumer(ConsumerReport::pressed(
        ConsumerUsage::MUTE,
    ))])];
    let run = tiny(Action::None, &macros);
    let macro_count = ACTION + Trigger::COUNT;
    for changes in [
        [(macro_count, 9)],
        [(macro_count + 1, 0)],
        [(macro_count + 1, 9)],
    ] {
        assert_eq!(
            rejected(&run, &changes),
            Some(RecordFault::Capacity),
            "{changes:?}"
        );
    }
}

#[test]
fn a_name_with_a_byte_outside_printable_ascii_is_rejected() {
    let plain = tiny(Action::None, &[]);
    for byte in [0x00, 0x07, 0x1F, 0x7F, 0x80, 0xFF] {
        assert_eq!(
            rejected(&plain, &[(NAME, byte)]),
            Some(RecordFault::Text),
            "{byte:#04x}"
        );
        assert_eq!(
            rejected(&plain, &[(LAYER_NAME, byte)]),
            Some(RecordFault::Text),
            "{byte:#04x}"
        );
    }
}

#[test]
fn reserved_feel_flags_and_a_stroke_count_out_of_range_are_rejected() {
    let plain = tiny(Action::None, &[]);
    for flags in [0b1_0000, 0b10_0000, 0x80, 0xFF] {
        assert_eq!(
            rejected(&plain, &[(FLAGS, flags)]),
            Some(RecordFault::Flags(flags))
        );
    }
    for strokes in [0, 9, 255] {
        assert_eq!(
            rejected(&plain, &[(STROKES, strokes)]),
            Some(RecordFault::Usage),
            "{strokes}"
        );
    }
}

#[test]
fn an_icon_code_without_an_icon_is_rejected_with_its_value() {
    let plain = tiny(Action::None, &[]);
    let unassigned = Icon::ALL
        .iter()
        .map(|icon| icon.code())
        .max()
        .map_or(1, |code| code + 1);
    for code in [0, unassigned, 200, 255] {
        assert_eq!(
            rejected(&plain, &[(LAYER_ICON, code)]),
            Some(RecordFault::Icon(code))
        );
    }
    assert_eq!(rejected(&plain, &[(LAYER_ICON, Icon::Wifi.code())]), None);
}

#[test]
fn an_unknown_tag_is_rejected_with_its_value() {
    let plain = tiny(Action::None, &[]);
    for tag in [11, 12, 0x80, 0xFF] {
        assert_eq!(
            rejected(&plain, &[(ACTION, tag)]),
            Some(RecordFault::Tag(tag))
        );
    }
    let change = tiny(Action::Layer(LayerChange::Next), &[]);
    assert_eq!(
        rejected(&change, &[(ACTION + 1, 3)]),
        Some(RecordFault::Tag(3))
    );
    let macros = [steps(&[Report::Consumer(ConsumerReport::pressed(
        ConsumerUsage::MUTE,
    ))])];
    let run = tiny(Action::None, &macros);
    for tag in [0, 4, 0xFF] {
        assert_eq!(
            rejected(&run, &[(ACTION + Trigger::COUNT + 2, tag)]),
            Some(RecordFault::Tag(tag))
        );
    }
}

#[test]
fn a_usage_outside_its_range_is_rejected() {
    let consumer = tiny(Action::Consumer(ConsumerUsage::MUTE), &[]);
    for usage in [[0x00, 0x00], [0x00, 0x04], [0xFF, 0xFF]] {
        assert_eq!(
            rejected(&consumer, &[(ACTION + 1, usage[0]), (ACTION + 2, usage[1])]),
            Some(RecordFault::Usage),
            "{usage:?}"
        );
    }
    let keys = tiny(
        Action::Keys(chord(Modifiers::NONE, &[KeyCode::A, KeyCode::Z])),
        &[],
    );
    for key in [0x00, 0x03, 0xDE, 0xE0, 0xFF] {
        assert_eq!(
            rejected(&keys, &[(ACTION + 3, key)]),
            Some(RecordFault::Usage),
            "{key:#04x}"
        );
    }
    assert_eq!(
        rejected(&keys, &[(ACTION + 4, KeyCode::A.usage())]),
        Some(RecordFault::Usage)
    );
    let moved = tiny(Action::Pointer(pointer(Buttons::PRIMARY, 1, 1, 1, 1)), &[]);
    assert_eq!(
        rejected(&moved, &[(ACTION + 1, 0x20)]),
        Some(RecordFault::Usage)
    );
    for axis in 2..=5 {
        assert_eq!(
            rejected(&moved, &[(ACTION + axis, 0x80)]),
            Some(RecordFault::Usage),
            "axis {axis}"
        );
    }
}

#[test]
fn a_macro_step_that_releases_is_rejected() {
    let macros = |press: Report| [steps(&[press])];
    let consumer = tiny(
        Action::None,
        &macros(Report::Consumer(ConsumerReport::pressed(
            ConsumerUsage::MUTE,
        ))),
    );
    let step = ACTION + Trigger::COUNT + 2;
    assert_eq!(
        rejected(&consumer, &[(step + 1, 0), (step + 2, 0)]),
        Some(RecordFault::Release)
    );
    let keyboard = tiny(
        Action::None,
        &macros(Report::Keyboard(chord(Modifiers::LEFT_SHIFT, &[]))),
    );
    assert_eq!(
        rejected(&keyboard, &[(step + 1, 0)]),
        Some(RecordFault::Release)
    );
    let moved = tiny(
        Action::None,
        &macros(Report::Pointer(pointer(Buttons::PRIMARY, 0, 0, 0, 0))),
    );
    assert_eq!(
        rejected(&moved, &[(step + 1, 0)]),
        Some(RecordFault::Release)
    );
}

#[test]
fn a_dangling_reference_is_rejected_with_its_place() {
    let jump = tiny(Action::Layer(LayerChange::To(0)), &[]);
    assert_eq!(
        rejected(&jump, &[(ACTION + 2, 1)]),
        Some(RecordFault::Profile(ProfileFault::LayerReference {
            layer: 0,
            trigger: Trigger::Clockwise,
            target: 1
        }))
    );
    let macros = [steps(&[Report::Consumer(ConsumerReport::pressed(
        ConsumerUsage::MUTE,
    ))])];
    let run = tiny(Action::Macro(0), &macros);
    assert_eq!(
        rejected(&run, &[(ACTION + 1, 1)]),
        Some(RecordFault::Profile(ProfileFault::MacroReference {
            layer: 0,
            trigger: Trigger::Clockwise,
            target: 1
        }))
    );
    let plain = tiny(Action::None, &[]);
    assert_eq!(
        rejected(&plain, &[(HOME, 1)]),
        Some(RecordFault::Profile(ProfileFault::HomeLayer { home: 1 }))
    );
    let mut empty = Vec::from(MAGIC);
    empty.extend([FORMAT, 0, 0, 1, b'T', 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        decode(&sealed(empty)),
        Err(RecordFault::Profile(ProfileFault::NoLayer))
    );
}

#[test]
fn an_action_whose_report_presses_nothing_is_rejected_with_its_place() {
    let fault = Some(RecordFault::Profile(ProfileFault::EmptyStroke {
        layer: 0,
        trigger: Trigger::Clockwise,
    }));
    let shift = tiny(Action::Keys(chord(Modifiers::LEFT_SHIFT, &[])), &[]);
    assert_eq!(rejected(&shift, &[(ACTION + 1, 0)]), fault);
    let click = tiny(Action::Pointer(pointer(Buttons::PRIMARY, 0, 0, 0, 0)), &[]);
    assert_eq!(rejected(&click, &[(ACTION + 1, 0)]), fault);
}

#[test]
fn a_body_with_bytes_after_its_fields_is_rejected() {
    let mut record = encoded(&tiny(Action::None, &[]));
    let end = record.len() - CHECKSUM;
    record.insert(end, 0);
    assert_eq!(decode(&sealed(record)), Err(RecordFault::Leftover));
}

#[test]
fn a_body_that_ends_inside_a_field_is_truncated() {
    let record = encoded(&rich());
    let end = record.len() - CHECKSUM;
    for cut in 1..(end - HEADER) {
        let mut shortened = record.clone();
        shortened.drain(end - cut..end);
        let fault = decode(&sealed(shortened)).err();
        assert!(fault.is_some(), "cut {cut}");
    }
    let mut shortened = encoded(&tiny(Action::None, &[]));
    let end = shortened.len() - CHECKSUM;
    shortened.drain(end - 1..end);
    assert_eq!(decode(&sealed(shortened)), Err(RecordFault::Truncated));
}

#[test]
fn an_accepted_record_encodes_back_to_the_same_bytes() {
    let original = encoded(&rich());
    let end = original.len() - CHECKSUM;
    let mut state = 0x1234_5678_u32;
    let mut accepted = 0;
    for _ in 0..20_000 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let offset = HEADER + usize::try_from(state >> 8).unwrap_or(0) % (end - HEADER);
        let value = state.to_le_bytes()[0];
        let mut record = original.clone();
        record[offset] = value;
        let record = sealed(record);
        if let Ok(profile) = decode(&record) {
            accepted += 1;
            assert_eq!(
                encoded(&profile),
                record,
                "offset {offset} value {value:#04x}"
            );
        }
    }
    assert!(accepted > 100, "{accepted}");
}

#[test]
fn arbitrary_bytes_decode_to_a_fault() {
    let mut state = 0x0BAD_5EED_u32;
    for _ in 0..20_000 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let length = usize::try_from(state >> 26).unwrap_or(0);
        let mut bytes = Vec::from(MAGIC);
        bytes.push(if state & 1 == 0 {
            FORMAT
        } else {
            state.to_le_bytes()[1]
        });
        for _ in 0..length {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            bytes.push(state.to_le_bytes()[3]);
        }
        assert!(decode(&bytes).is_err());
    }
}

const HELD_ACTION: usize = ACTION + 2;

fn held(action: Action) -> Profile {
    built(
        &[Layer::new(name("L")).bind(Trigger::HeldClockwise, action)],
        &[],
        0,
    )
}

fn hold(modifiers: Modifiers, opens: KeyCode, moves: KeyCode) -> Action {
    Action::Hold(
        Hold::new(modifiers, opens, moves)
            .unwrap_or_else(|| unreachable!("test holds name a modifier")),
    )
}

#[test]
fn a_hold_has_its_documented_bytes() {
    let profile = held(hold(
        Modifiers::LEFT_GUI.with(Modifiers::LEFT_SHIFT),
        KeyCode::TAB,
        KeyCode::LEFT_ARROW,
    ));
    let record = encoded(&profile);
    assert_eq!(record[ACTION..HELD_ACTION], [0, 0]);
    assert_eq!(record[HELD_ACTION..HELD_ACTION + 4], [6, 0x0A, 0x2B, 0x50]);
    assert_eq!(decode(&record), Ok(profile));
}

#[test]
fn the_fields_of_a_hold_are_checked() {
    let profile = held(hold(Modifiers::LEFT_GUI, KeyCode::TAB, KeyCode::LEFT_ARROW));
    assert_eq!(
        rejected(&profile, &[(HELD_ACTION + 1, 0)]),
        Some(RecordFault::Usage),
        "a hold without a modifier"
    );
    for offset in [HELD_ACTION + 2, HELD_ACTION + 3] {
        for usage in [0x00, 0xE0, 0xFF] {
            assert_eq!(
                rejected(&profile, &[(offset, usage)]),
                Some(RecordFault::Usage),
                "offset {offset} usage {usage:#04x}"
            );
        }
    }
    let plain_step = [
        (ACTION, 6),
        (ACTION + 1, 0x08),
        (ACTION + 2, 0x2B),
        (ACTION + 3, 0x50),
        (ACTION + 4, 0),
        (ACTION + 5, 0),
    ];
    assert_eq!(
        rejected(&profile, &plain_step),
        Some(RecordFault::Profile(ProfileFault::Unheld {
            layer: 0,
            trigger: Trigger::Clockwise
        }))
    );

    let plain = tiny(Action::None, &[]);
    let pages = page_count(&plain);
    let stroke = Action::Keys(chord(Modifiers::LEFT_GUI, &[KeyCode::TAB]));
    let keyed = paged(
        plain,
        &[page("P", &[SoftKey::new(name("K"), Icon::Info, stroke)])],
    );
    assert_eq!(encoded(&keyed)[pages + 7..pages + 11], [2, 0x08, 1, 0x2B]);
    assert_eq!(
        rejected(&keyed, &[(pages + 7, 6), (pages + 9, 0x2B)]),
        Some(RecordFault::Profile(ProfileFault::Key {
            page: 0,
            key: 0,
            fault: ActionFault::Unheld
        }))
    );
}

fn channel(number: u8) -> Channel {
    Channel::new(number).unwrap_or_else(|| unreachable!("test channels are valid"))
}

fn controller(number: u8) -> Controller {
    Controller::new(number).unwrap_or_else(|| unreachable!("test controllers are valid"))
}

fn data(value: u8) -> Data {
    Data::new(value).unwrap_or_else(|| unreachable!("test data bytes are valid"))
}

fn relative(encoding: Encoding) -> Action {
    Action::Midi(MidiAction::Relative {
        controller: controller(16),
        encoding,
    })
}

fn note() -> Action {
    Action::Midi(MidiAction::Note {
        note: data(36),
        velocity: Velocity::new(100).unwrap_or_else(|| unreachable!("100 is a velocity")),
    })
}

#[test]
fn a_midi_layer_keeps_its_channel_and_its_actions_through_a_record() {
    let layer = Layer::new(name("Mixer"))
        .with_channel(channel(10))
        .bind(Trigger::Clockwise, relative(Encoding::BinaryOffset))
        .bind(Trigger::HeldCounterclockwise, relative(Encoding::SignedBit))
        .bind(Trigger::Tap, note())
        .bind(
            Trigger::DoubleTap,
            Action::Midi(MidiAction::Program(data(5))),
        )
        .bind(
            Trigger::SwipeUp,
            Action::Midi(MidiAction::Control {
                controller: controller(64),
                value: data(127),
            }),
        );
    let profile = built(&[layer], &[], 0);
    assert_eq!(profile.layer(0).map(Layer::channel), Some(channel(10)));
    assert_eq!(decode(&encoded(&profile)), Ok(profile));
}

#[test]
fn each_midi_action_and_the_channel_have_their_documented_bytes() {
    let action = |action: Action, length: usize| {
        encoded(&tiny(action, &[]))[ACTION..ACTION + length].to_vec()
    };
    assert_eq!(action(relative(Encoding::TwosComplement), 4), [8, 0, 16, 0]);
    assert_eq!(action(relative(Encoding::BinaryOffset), 4), [8, 0, 16, 1]);
    assert_eq!(action(relative(Encoding::SignedBit), 4), [8, 0, 16, 2]);
    assert_eq!(
        action(
            Action::Midi(MidiAction::Control {
                controller: controller(64),
                value: data(127),
            }),
            4
        ),
        [8, 1, 64, 127]
    );
    assert_eq!(action(note(), 4), [8, 2, 36, 100]);
    assert_eq!(
        action(Action::Midi(MidiAction::Program(data(5))), 3),
        [8, 3, 5]
    );
    let sixteenth = built(&[Layer::new(name("L")).with_channel(channel(16))], &[], 0);
    assert_eq!(encoded(&sixteenth)[CHANNEL], 15);
}

#[test]
fn a_record_refuses_each_midi_field_outside_its_range() {
    for byte in [16, 255] {
        assert_eq!(
            rejected(&tiny(Action::None, &[]), &[(CHANNEL, byte)]),
            Some(RecordFault::Usage),
            "channel byte {byte}"
        );
    }
    let turning = tiny(relative(Encoding::TwosComplement), &[]);
    assert_eq!(
        rejected(&turning, &[(ACTION + 2, 120)]),
        Some(RecordFault::Usage),
        "a controller of the channel mode messages"
    );
    assert_eq!(
        rejected(&turning, &[(ACTION + 3, 3)]),
        Some(RecordFault::Tag(3))
    );
    assert_eq!(
        rejected(&turning, &[(ACTION + 1, 4)]),
        Some(RecordFault::Tag(4))
    );
    let noted = tiny(note(), &[]);
    for (offset, value) in [(ACTION + 2, 128), (ACTION + 3, 0), (ACTION + 3, 128)] {
        assert_eq!(
            rejected(&noted, &[(offset, value)]),
            Some(RecordFault::Usage),
            "{offset} {value}"
        );
    }
    let tapped = built(&[Layer::new(name("L")).bind(Trigger::Tap, note())], &[], 0);
    let tap = ACTION + Trigger::Tap.index();
    assert_eq!(encoded(&tapped)[tap..tap + 4], [8, 2, 36, 100]);
    assert_eq!(
        rejected(&tapped, &[(tap + 1, 0), (tap + 3, 0)]),
        Some(RecordFault::Profile(ProfileFault::Unstepped {
            layer: 0,
            trigger: Trigger::Tap
        })),
        "a relative control change on a tap"
    );
}

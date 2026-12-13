use device_core::hid::{
    Axis, Buttons, ConsumerReport, ConsumerUsage, Direction, KeyCode, KeyboardReport, LAYOUTS,
    Layout, Modifiers, PointerReport, REPORT_DESCRIPTOR, Report, ReportId,
};

const GENERIC_DESKTOP: u32 = 0x01;
const KEYBOARD_PAGE: u32 = 0x07;
const BUTTON_PAGE: u32 = 0x09;
const CONSUMER_PAGE: u32 = 0x0C;
const MAIN_INPUT: u8 = 0x8;
const MAIN_OUTPUT: u8 = 0x9;
const MAIN_COLLECTION: u8 = 0xA;
const MAIN_END_COLLECTION: u8 = 0xC;
const APPLICATION: u32 = 0x01;
const CONSTANT: u32 = 0x01;
const VARIABLE: u32 = 0x02;
const RELATIVE: u32 = 0x04;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Field {
    id: u32,
    direction: Direction,
    page: u32,
    usages: Vec<u32>,
    usage_range: Option<(u32, u32)>,
    size: u32,
    count: u32,
    logical: (i32, i32),
    constant: bool,
    variable: bool,
    relative: bool,
}

#[derive(Debug, Default)]
struct Walk {
    fields: Vec<Field>,
    applications: Vec<(u32, u32)>,
    open_collections: usize,
    unmatched_end: bool,
}

fn signed(data: &[u8]) -> i32 {
    match data {
        [byte] => i32::from(i8::from_le_bytes([*byte])),
        [low, high] => i32::from(i16::from_le_bytes([*low, *high])),
        [a, b, c, d] => i32::from_le_bytes([*a, *b, *c, *d]),
        _ => 0,
    }
}

fn unsigned(data: &[u8]) -> u32 {
    data.iter()
        .rev()
        .fold(0, |value, byte| (value << 8) | u32::from(*byte))
}

fn walk(descriptor: &[u8]) -> Option<Walk> {
    let mut walk = Walk::default();
    let (mut page, mut id, mut size, mut count, mut logical) = (0, 0, 0, 0, (0, 0));
    let (mut usages, mut usage_low, mut usage_high) = (Vec::new(), None, None);
    let mut rest = descriptor;
    while let Some((prefix, tail)) = rest.split_first() {
        let length = match prefix & 0x03 {
            3 => 4,
            code => usize::from(code),
        };
        let data = tail.get(..length)?;
        rest = tail.get(length..)?;
        let (kind, tag) = ((prefix >> 2) & 0x03, prefix >> 4);
        match (kind, tag) {
            (0, MAIN_INPUT | MAIN_OUTPUT) => {
                let flags = unsigned(data);
                walk.fields.push(Field {
                    id,
                    direction: if tag == MAIN_INPUT {
                        Direction::Input
                    } else {
                        Direction::Output
                    },
                    page,
                    usages: std::mem::take(&mut usages),
                    usage_range: usage_low.take().zip(usage_high.take()),
                    size,
                    count,
                    logical,
                    constant: flags & CONSTANT != 0,
                    variable: flags & VARIABLE != 0,
                    relative: flags & RELATIVE != 0,
                });
            }
            (0, MAIN_COLLECTION) => {
                if unsigned(data) == APPLICATION {
                    walk.applications
                        .push((page, usages.first().copied().unwrap_or(0)));
                }
                usages.clear();
                walk.open_collections += 1;
            }
            (0, MAIN_END_COLLECTION) => match walk.open_collections.checked_sub(1) {
                Some(open) => walk.open_collections = open,
                None => walk.unmatched_end = true,
            },
            (1, 0x0) => page = unsigned(data),
            (1, 0x1) => logical.0 = signed(data),
            (1, 0x2) => logical.1 = signed(data),
            (1, 0x7) => size = unsigned(data),
            (1, 0x8) => id = unsigned(data),
            (1, 0x9) => count = unsigned(data),
            (2, 0x0) => usages.push(unsigned(data)),
            (2, 0x1) => usage_low = Some(unsigned(data)),
            (2, 0x2) => usage_high = Some(unsigned(data)),
            _ => return None,
        }
    }
    Some(walk)
}

fn fields_of(walk: &Walk, id: ReportId, direction: Direction) -> Vec<&Field> {
    walk.fields
        .iter()
        .filter(|field| field.id == id as u32 && field.direction == direction)
        .collect()
}

fn layout(id: ReportId, direction: Direction) -> Option<usize> {
    LAYOUTS
        .iter()
        .find(|layout| layout.id == id && layout.direction == direction)
        .map(|layout| layout.bytes)
}

#[test]
fn the_descriptor_holds_a_keyboard_a_consumer_control_and_a_pointer() {
    let walk = walk(&REPORT_DESCRIPTOR);
    assert_eq!(
        walk.as_ref().map(|walk| walk.applications.as_slice()),
        Some(
            [
                (GENERIC_DESKTOP, 0x06),
                (CONSUMER_PAGE, 0x01),
                (GENERIC_DESKTOP, 0x02)
            ]
            .as_slice()
        )
    );
    assert_eq!(walk.as_ref().map(|walk| walk.open_collections), Some(0));
    assert_eq!(walk.map(|walk| walk.unmatched_end), Some(false));
}

#[test]
fn each_declared_report_has_the_length_of_its_layout() {
    let walk = walk(&REPORT_DESCRIPTOR).unwrap_or_default();
    let mut declared: Vec<(u32, Direction, u32)> = Vec::new();
    for field in &walk.fields {
        let bits = field.size * field.count;
        match declared
            .iter_mut()
            .find(|(id, direction, _)| *id == field.id && *direction == field.direction)
        {
            Some((_, _, total)) => *total += bits,
            None => declared.push((field.id, field.direction, bits)),
        }
    }
    let expected: Vec<(u32, Direction, u32)> = LAYOUTS
        .iter()
        .map(|layout| {
            (
                layout.id as u32,
                layout.direction,
                u32::try_from(layout.bytes * 8).unwrap_or(u32::MAX),
            )
        })
        .collect();
    assert_eq!(declared, expected);
}

#[test]
fn the_layouts_name_the_encoders_lengths() {
    assert_eq!(
        LAYOUTS,
        [
            Layout {
                id: ReportId::Keyboard,
                direction: Direction::Input,
                bytes: KeyboardReport::BYTES
            },
            Layout {
                id: ReportId::Keyboard,
                direction: Direction::Output,
                bytes: 1
            },
            Layout {
                id: ReportId::Consumer,
                direction: Direction::Input,
                bytes: ConsumerReport::BYTES
            },
            Layout {
                id: ReportId::Pointer,
                direction: Direction::Input,
                bytes: PointerReport::BYTES
            },
        ]
    );
    assert_eq!(
        (
            KeyboardReport::BYTES,
            ConsumerReport::BYTES,
            PointerReport::BYTES
        ),
        (8, 2, 5)
    );
}

#[test]
fn the_keyboard_report_declares_modifiers_a_reserved_byte_and_six_keys() {
    let walk = walk(&REPORT_DESCRIPTOR).unwrap_or_default();
    let fields = fields_of(&walk, ReportId::Keyboard, Direction::Input);
    let shapes: Vec<_> = fields
        .iter()
        .map(|field| {
            (
                field.page,
                field.usage_range,
                field.size,
                field.count,
                field.constant,
                field.variable,
            )
        })
        .collect();
    assert_eq!(
        shapes,
        [
            (KEYBOARD_PAGE, Some((0xE0, 0xE7)), 1, 8, false, true),
            (KEYBOARD_PAGE, None, 8, 1, true, false),
            (KEYBOARD_PAGE, Some((0x00, 0xFF)), 8, 6, false, false),
        ]
    );
    assert_eq!(fields.last().map(|field| field.logical), Some((0, 255)));
    assert_eq!(
        fields.last().map(|field| field.count),
        u32::try_from(KeyboardReport::KEYS).ok()
    );
}

#[test]
fn modifier_bits_follow_the_declared_usage_order() {
    assert_eq!(
        [
            Modifiers::LEFT_CONTROL,
            Modifiers::LEFT_SHIFT,
            Modifiers::LEFT_ALT,
            Modifiers::LEFT_GUI,
            Modifiers::RIGHT_CONTROL,
            Modifiers::RIGHT_SHIFT,
            Modifiers::RIGHT_ALT,
            Modifiers::RIGHT_GUI,
        ]
        .map(Modifiers::bits),
        [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80]
    );
    assert_eq!(Modifiers::NONE.bits(), 0);
    assert_eq!(
        Modifiers::LEFT_GUI
            .with(Modifiers::LEFT_SHIFT)
            .with(Modifiers::LEFT_GUI)
            .bits(),
        0x0A
    );
}

#[test]
fn a_key_code_names_a_key_and_no_modifier_or_error_code() {
    for usage in [0x00, 0x01, 0x02, 0x03, 0xDE, 0xDF, 0xE0, 0xE7, 0xE8, 0xFF] {
        assert_eq!(KeyCode::new(usage), None, "usage {usage:#04x}");
    }
    for usage in [0x04, 0x1D, 0x68, 0x73, 0xDD] {
        assert_eq!(
            KeyCode::new(usage).map(KeyCode::usage),
            Some(usage),
            "usage {usage:#04x}"
        );
    }
    assert_eq!(
        [
            KeyCode::A,
            KeyCode::Z,
            KeyCode::TAB,
            KeyCode::MINUS,
            KeyCode::EQUAL,
            KeyCode::RIGHT_ARROW,
            KeyCode::LEFT_ARROW,
            KeyCode::DOWN_ARROW,
            KeyCode::UP_ARROW,
            KeyCode::F13,
            KeyCode::F14,
            KeyCode::F15,
            KeyCode::F24,
            KeyCode::C,
            KeyCode::V,
            KeyCode::X,
            KeyCode::F16,
            KeyCode::F17,
            KeyCode::F18,
            KeyCode::F19
        ]
        .map(KeyCode::usage),
        [
            0x04, 0x1D, 0x2B, 0x2D, 0x2E, 0x4F, 0x50, 0x51, 0x52, 0x68, 0x69, 0x6A, 0x73, 0x06,
            0x19, 0x1B, 0x6B, 0x6C, 0x6D, 0x6E
        ]
    );
}

#[test]
fn a_keyboard_report_encodes_modifiers_then_a_reserved_byte_then_keys() {
    let chord = KeyboardReport::chord(
        Modifiers::LEFT_GUI.with(Modifiers::LEFT_SHIFT),
        &[KeyCode::Z, KeyCode::A],
    );
    assert_eq!(
        chord.map(KeyboardReport::encode),
        Some([0x0A, 0x00, 0x1D, 0x04, 0x00, 0x00, 0x00, 0x00])
    );
    assert_eq!(
        KeyboardReport::chord(Modifiers::LEFT_ALT, &[]).map(KeyboardReport::encode),
        Some([0x04, 0, 0, 0, 0, 0, 0, 0])
    );
    assert_eq!(KeyboardReport::RELEASED.encode(), [0; 8]);
}

#[test]
fn a_keyboard_report_holds_at_most_six_distinct_keys() {
    let keys: Vec<KeyCode> = (0x04..0x0B).filter_map(KeyCode::new).collect();
    assert_eq!(keys.len(), 7);
    assert_eq!(
        KeyboardReport::chord(Modifiers::NONE, &keys[..6]).map(KeyboardReport::encode),
        Some([0, 0, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09])
    );
    assert_eq!(KeyboardReport::chord(Modifiers::NONE, &keys), None);
    assert_eq!(
        KeyboardReport::chord(Modifiers::NONE, &[KeyCode::A, KeyCode::Z, KeyCode::A]),
        None
    );
}

#[test]
fn the_consumer_report_declares_one_usage_inside_its_range() {
    let walk = walk(&REPORT_DESCRIPTOR).unwrap_or_default();
    let fields = fields_of(&walk, ReportId::Consumer, Direction::Input);
    assert_eq!(fields.len(), 1);
    let field = fields.first().copied();
    assert_eq!(field.map(|field| field.page), Some(CONSUMER_PAGE));
    assert_eq!(field.map(|field| (field.size, field.count)), Some((16, 1)));
    assert_eq!(field.map(|field| field.variable), Some(false));
    assert_eq!(
        field.map(|field| field.logical),
        Some((0, i32::from(ConsumerUsage::HIGHEST)))
    );
    assert_eq!(
        field.and_then(|field| field.usage_range),
        Some((0, u32::from(ConsumerUsage::HIGHEST)))
    );
    assert_eq!(ConsumerUsage::HIGHEST, 0x03FF);
}

#[test]
fn a_consumer_usage_stays_inside_the_declared_range() {
    assert_eq!(ConsumerUsage::new(0), None);
    assert_eq!(ConsumerUsage::new(ConsumerUsage::HIGHEST + 1), None);
    assert_eq!(ConsumerUsage::new(u16::MAX), None);
    assert_eq!(
        ConsumerUsage::new(ConsumerUsage::HIGHEST).map(ConsumerUsage::usage),
        Some(0x03FF)
    );
    assert_eq!(
        [
            ConsumerUsage::VOLUME_INCREMENT,
            ConsumerUsage::VOLUME_DECREMENT,
            ConsumerUsage::MUTE,
            ConsumerUsage::PLAY_PAUSE,
            ConsumerUsage::SCAN_NEXT_TRACK,
            ConsumerUsage::SCAN_PREVIOUS_TRACK,
            ConsumerUsage::DISPLAY_BRIGHTNESS_INCREMENT,
            ConsumerUsage::DISPLAY_BRIGHTNESS_DECREMENT,
        ]
        .map(ConsumerUsage::usage),
        [
            0x00E9, 0x00EA, 0x00E2, 0x00CD, 0x00B5, 0x00B6, 0x006F, 0x0070
        ]
    );
}

#[test]
fn a_consumer_report_encodes_its_usage_in_little_endian() {
    assert_eq!(
        ConsumerReport::pressed(ConsumerUsage::VOLUME_INCREMENT).encode(),
        [0xE9, 0x00]
    );
    assert_eq!(
        ConsumerUsage::new(0x022D)
            .map(ConsumerReport::pressed)
            .map(ConsumerReport::encode),
        Some([0x2D, 0x02])
    );
    assert_eq!(ConsumerReport::RELEASED.encode(), [0x00, 0x00]);
}

#[test]
fn the_pointer_report_declares_buttons_and_four_relative_axes() {
    let walk = walk(&REPORT_DESCRIPTOR).unwrap_or_default();
    let fields = fields_of(&walk, ReportId::Pointer, Direction::Input);
    let shapes: Vec<_> = fields
        .iter()
        .map(|field| {
            (
                field.page,
                field.usages.clone(),
                field.size,
                field.count,
                field.constant,
                field.relative,
            )
        })
        .collect();
    assert_eq!(
        shapes,
        [
            (BUTTON_PAGE, Vec::new(), 1, 5, false, false),
            (BUTTON_PAGE, Vec::new(), 3, 1, true, false),
            (GENERIC_DESKTOP, Vec::from([0x30, 0x31]), 8, 2, false, true),
            (GENERIC_DESKTOP, Vec::from([0x38]), 8, 1, false, true),
            (CONSUMER_PAGE, Vec::from([0x0238]), 8, 1, false, true),
        ]
    );
    assert_eq!(
        fields.first().and_then(|field| field.usage_range),
        Some((1, 5))
    );
    for axis in fields.iter().skip(2) {
        assert_eq!(
            axis.logical,
            (-i32::from(Axis::LIMIT), i32::from(Axis::LIMIT))
        );
    }
    assert_eq!(Axis::LIMIT, 127);
}

#[test]
fn an_axis_clamps_to_the_declared_range() {
    for (movement, expected) in [
        (0, 0),
        (5, 5),
        (-5, -5),
        (127, 127),
        (128, 127),
        (-127, -127),
        (-128, -127),
        (i32::MAX, 127),
        (i32::MIN, -127),
    ] {
        assert_eq!(Axis::clamped(movement).movement(), expected, "{movement}");
    }
}

#[test]
fn a_pointer_report_encodes_buttons_then_each_axis() {
    assert_eq!(
        [Buttons::PRIMARY, Buttons::SECONDARY, Buttons::MIDDLE].map(Buttons::bits),
        [0x01, 0x02, 0x04]
    );
    assert_eq!(
        Buttons::PRIMARY
            .with(Buttons::MIDDLE)
            .with(Buttons::PRIMARY)
            .bits(),
        0x05,
        "a button that a set already holds stays held"
    );
    let report = PointerReport {
        buttons: Buttons::PRIMARY.with(Buttons::MIDDLE),
        x: Axis::clamped(5),
        y: Axis::clamped(-5),
        wheel: Axis::clamped(1),
        pan: Axis::clamped(-1),
    };
    assert_eq!(report.encode(), [0x05, 0x05, 0xFB, 0x01, 0xFF]);
    assert_eq!(PointerReport::RELEASED.encode(), [0; 5]);
    assert_eq!(PointerReport::default(), PointerReport::RELEASED);
}

#[test]
fn a_report_carries_its_identifier_and_the_payload_of_its_layout() {
    let pressed = [
        Report::Keyboard(
            KeyboardReport::chord(Modifiers::LEFT_GUI, &[KeyCode::Z])
                .unwrap_or(KeyboardReport::RELEASED),
        ),
        Report::Consumer(ConsumerReport::pressed(ConsumerUsage::MUTE)),
        Report::Pointer(PointerReport {
            wheel: Axis::clamped(-3),
            ..PointerReport::RELEASED
        }),
    ];
    let expected: [(ReportId, &[u8]); 3] = [
        (ReportId::Keyboard, &[0x08, 0, 0x1D, 0, 0, 0, 0, 0]),
        (ReportId::Consumer, &[0xE2, 0x00]),
        (ReportId::Pointer, &[0, 0, 0, 0xFD, 0]),
    ];
    for (report, (id, payload)) in pressed.into_iter().zip(expected) {
        assert_eq!(report.id(), id);
        assert_eq!(report.payload().as_bytes(), payload);
        assert_eq!(
            Some(report.payload().as_bytes().len()),
            layout(id, Direction::Input)
        );
        assert!(!report.is_released());
    }
}

#[test]
fn every_identifier_has_a_release_report_of_zeros() {
    for id in [ReportId::Keyboard, ReportId::Consumer, ReportId::Pointer] {
        let released = Report::released(id);
        assert_eq!(released.id(), id);
        assert!(released.is_released());
        assert!(released.payload().as_bytes().iter().all(|byte| *byte == 0));
        assert_eq!(
            Some(released.payload().as_bytes().len()),
            layout(id, Direction::Input)
        );
    }
}

#[test]
fn a_pointer_movement_without_buttons_counts_as_pressed_until_it_returns_to_rest() {
    let moving = Report::Pointer(PointerReport {
        x: Axis::clamped(1),
        ..PointerReport::RELEASED
    });
    assert!(!moving.is_released());
    assert!(Report::Pointer(PointerReport::RELEASED).is_released());
}

#[test]
fn a_stroke_equals_the_chord_of_its_one_key_and_modifiers_alone_hold_no_key() {
    let gui = Modifiers::LEFT_GUI;
    assert_eq!(
        Some(KeyboardReport::stroke(gui, KeyCode::TAB)),
        KeyboardReport::chord(gui, &[KeyCode::TAB])
    );
    assert_eq!(
        Some(KeyboardReport::modifiers_alone(gui)),
        KeyboardReport::chord(gui, &[])
    );
    assert_eq!(
        KeyboardReport::modifiers_alone(Modifiers::NONE),
        KeyboardReport::RELEASED
    );
}

#[test]
fn a_keyboard_report_returns_its_modifiers_and_keys_in_order() {
    let modifiers = Modifiers::LEFT_GUI.with(Modifiers::RIGHT_ALT);
    let report = KeyboardReport::chord(modifiers, &[KeyCode::Z, KeyCode::F13, KeyCode::A]);
    assert_eq!(report.map(KeyboardReport::modifiers), Some(modifiers));
    assert_eq!(
        report.map(|report| report.keys().collect::<Vec<_>>()),
        Some(Vec::from([KeyCode::Z, KeyCode::F13, KeyCode::A]))
    );
    assert_eq!(KeyboardReport::RELEASED.keys().count(), 0);
    assert_eq!(KeyboardReport::RELEASED.modifiers(), Modifiers::NONE);
}

#[test]
fn every_byte_is_a_set_of_modifiers() {
    for bits in [0x00, 0x01, 0x48, 0x80, 0xFF] {
        assert_eq!(Modifiers::from_bits(bits).bits(), bits);
    }
    assert_eq!(
        Modifiers::from_bits(0x48),
        Modifiers::LEFT_GUI.with(Modifiers::RIGHT_ALT)
    );
}

#[test]
fn a_consumer_report_returns_the_control_that_is_down() {
    assert_eq!(
        ConsumerReport::pressed(ConsumerUsage::MUTE).usage(),
        Some(ConsumerUsage::MUTE)
    );
    assert_eq!(ConsumerReport::RELEASED.usage(), None);
}

#[test]
fn pointer_buttons_cover_the_five_declared_buttons() {
    assert_eq!(
        [
            Buttons::PRIMARY,
            Buttons::SECONDARY,
            Buttons::MIDDLE,
            Buttons::BACK,
            Buttons::FORWARD
        ]
        .map(Buttons::bits),
        [0x01, 0x02, 0x04, 0x08, 0x10]
    );
    assert_eq!(Buttons::from_bits(0), Some(Buttons::NONE));
    assert_eq!(Buttons::from_bits(0x1F).map(Buttons::bits), Some(0x1F));
    for bits in [0x20, 0x40, 0x80, 0xFF] {
        assert_eq!(Buttons::from_bits(bits), None, "{bits:#04x}");
    }
}

#[test]
fn an_axis_takes_a_movement_inside_the_declared_range_alone() {
    assert_eq!(Axis::new(i8::MIN), None);
    for movement in [-127, -1, 0, 1, 127] {
        assert_eq!(
            Axis::new(movement).map(Axis::movement),
            Some(movement),
            "{movement}"
        );
    }
    assert_eq!(Axis::new(5), Some(Axis::clamped(5)));
}

use crate::{
    binding::{
        Action, Hold, KnobFeel, Layer, LayerChange, Macro, Name, Page, Profile, ProfileChange,
        SoftKey, Trigger,
    },
    hid::{
        Axis, Buttons, ConsumerReport, ConsumerUsage, KeyCode, KeyboardReport, Modifiers,
        PointerReport, Report, ReportId,
    },
    icon::Icon,
    midi::{Channel, Controller, Data, Encoding, MidiAction, Velocity},
    mqtt::EventType,
    record::{self, CHECKSUM_BYTES, HEADER_BYTES, Reader, RecordFault, Writer},
};

pub const MAGIC: [u8; 4] = *b"P4KP";
pub const FORMAT: u8 = 1;
pub const SLOTS: usize = 4;

#[must_use]
pub fn chosen(filled: [bool; SLOTS], active: u8, change: ProfileChange) -> Option<u8> {
    let full = |slot: u8| filled.get(usize::from(slot)).copied().unwrap_or(false);
    let others = (1..SLOTS as u8).map(|offset| match change {
        ProfileChange::Previous => (active + SLOTS as u8 - offset) % SLOTS as u8,
        ProfileChange::Next | ProfileChange::To(_) => (active + offset) % SLOTS as u8,
    });
    match change {
        ProfileChange::Next | ProfileChange::Previous => {
            others.into_iter().find(|&slot| full(slot))
        }
        ProfileChange::To(slot) => (slot != active && full(slot)).then_some(slot),
    }
}

const NAME_BYTES: usize = 1 + Name::CAPACITY;
const KEYBOARD_BYTES: usize = 2 + KeyboardReport::KEYS;
const LAYER_BYTES: usize = NAME_BYTES + 4 + Trigger::COUNT * (1 + KEYBOARD_BYTES);
const MACRO_BYTES: usize = 1 + Macro::STEPS * (1 + KEYBOARD_BYTES);
const KEY_BYTES: usize = NAME_BYTES + 1 + 1 + KEYBOARD_BYTES;
const PAGE_BYTES: usize = NAME_BYTES + 1 + Page::KEYS * KEY_BYTES;

pub const RECORD_CAPACITY: usize = HEADER_BYTES
    + NAME_BYTES
    + 2
    + Profile::LAYERS * LAYER_BYTES
    + 1
    + Profile::MACROS * MACRO_BYTES
    + 1
    + Profile::PAGES * PAGE_BYTES
    + CHECKSUM_BYTES;

const FLAG_INVERTED: u8 = 0b001;
const FLAG_HAPTIC: u8 = 0b010;
const FLAG_TEMPORARY: u8 = 0b100;
const FLAG_ACCELERATES: u8 = 0b1000;
const FLAGS: u8 = FLAG_INVERTED + FLAG_HAPTIC + FLAG_TEMPORARY + FLAG_ACCELERATES;

const ACTION_NONE: u8 = 0;
const ACTION_CONSUMER: u8 = 1;
const ACTION_KEYS: u8 = 2;
const ACTION_POINTER: u8 = 3;
const ACTION_MACRO: u8 = 4;
const ACTION_LAYER: u8 = 5;
const ACTION_HOLD: u8 = 6;
const ACTION_HOST: u8 = 7;
const ACTION_MIDI: u8 = 8;
const ACTION_ASSISTANT: u8 = 9;
const ACTION_PROFILE: u8 = 10;
const EVENT_CLOCKWISE: u8 = 0;
const EVENT_COUNTERCLOCKWISE: u8 = 1;
const EVENT_TAP: u8 = 2;
const MIDI_RELATIVE: u8 = 0;
const MIDI_CONTROL: u8 = 1;
const MIDI_NOTE: u8 = 2;
const MIDI_PROGRAM: u8 = 3;
const CHANGE_NEXT: u8 = 0;
const CHANGE_PREVIOUS: u8 = 1;
const CHANGE_TO: u8 = 2;

pub fn encode(profile: &Profile, out: &mut [u8]) -> Result<usize, RecordFault> {
    record::write(out, MAGIC, FORMAT, |writer| {
        write_name(writer, profile.name());
        writer.byte(profile.home());
        writer.byte(profile.layer_count());
        for layer in (0..profile.layer_count()).filter_map(|index| profile.layer(index)) {
            write_layer(writer, layer);
        }
        writer.byte(profile.macro_count());
        for steps in (0..profile.macro_count()).filter_map(|index| profile.macro_at(index)) {
            writer.byte(u8::try_from(steps.presses().count()).unwrap_or(u8::MAX));
            for press in steps.presses() {
                writer.byte(press.id() as u8);
                match press {
                    Report::Keyboard(report) => write_keyboard(writer, report),
                    Report::Consumer(report) => write_consumer(writer, report.usage()),
                    Report::Pointer(report) => writer.bytes(&report.encode()),
                }
            }
        }
        writer.byte(profile.page_count());
        for page in (0..profile.page_count()).filter_map(|index| profile.page(index)) {
            write_name(writer, page.name());
            writer.byte(page.key_count());
            for key in (0..page.key_count()).filter_map(|index| page.key(index)) {
                write_name(writer, key.name());
                writer.byte(key.icon().code());
                write_action(writer, key.action());
            }
        }
    })
}

fn write_name(writer: &mut Writer<'_>, name: Name) {
    let text = name.as_str().as_bytes();
    writer.byte(u8::try_from(text.len()).unwrap_or(u8::MAX));
    writer.bytes(text);
}

fn write_layer(writer: &mut Writer<'_>, layer: &Layer) {
    let feel = layer.feel();
    let flags = [
        (feel.inverted(), FLAG_INVERTED),
        (feel.haptic(), FLAG_HAPTIC),
        (layer.is_temporary(), FLAG_TEMPORARY),
        (feel.accelerates(), FLAG_ACCELERATES),
    ]
    .into_iter()
    .filter(|(set, _)| *set)
    .map(|(_, flag)| flag)
    .sum::<u8>();
    write_name(writer, layer.name());
    writer.bytes(&[
        layer.icon().code(),
        flags,
        feel.strokes_per_step(),
        layer.channel().number() - 1,
    ]);
    for trigger in Trigger::ALL {
        write_action(writer, layer.action(trigger));
    }
}

fn write_action(writer: &mut Writer<'_>, action: Action) {
    match action {
        Action::None => writer.byte(ACTION_NONE),
        Action::Consumer(usage) => {
            writer.byte(ACTION_CONSUMER);
            write_consumer(writer, Some(usage));
        }
        Action::Keys(report) => {
            writer.byte(ACTION_KEYS);
            write_keyboard(writer, report);
        }
        Action::Pointer(report) => {
            writer.byte(ACTION_POINTER);
            writer.bytes(&report.encode());
        }
        Action::Macro(index) => writer.bytes(&[ACTION_MACRO, index]),
        Action::Layer(LayerChange::Next) => writer.bytes(&[ACTION_LAYER, CHANGE_NEXT]),
        Action::Layer(LayerChange::Previous) => {
            writer.bytes(&[ACTION_LAYER, CHANGE_PREVIOUS]);
        }
        Action::Layer(LayerChange::To(index)) => {
            writer.bytes(&[ACTION_LAYER, CHANGE_TO, index]);
        }
        Action::Hold(hold) => writer.bytes(&[
            ACTION_HOLD,
            hold.modifiers().bits(),
            hold.opens().usage(),
            hold.moves().usage(),
        ]),
        Action::Host(id) => {
            writer.byte(ACTION_HOST);
            writer.bytes(&id.to_le_bytes());
        }
        Action::Midi(MidiAction::Relative {
            controller,
            encoding,
        }) => writer.bytes(&[
            ACTION_MIDI,
            MIDI_RELATIVE,
            controller.number(),
            match encoding {
                Encoding::TwosComplement => 0,
                Encoding::BinaryOffset => 1,
                Encoding::SignedBit => 2,
            },
        ]),
        Action::Midi(MidiAction::Control { controller, value }) => {
            writer.bytes(&[
                ACTION_MIDI,
                MIDI_CONTROL,
                controller.number(),
                value.value(),
            ]);
        }
        Action::Midi(MidiAction::Note { note, velocity }) => {
            writer.bytes(&[ACTION_MIDI, MIDI_NOTE, note.value(), velocity.value()]);
        }
        Action::Midi(MidiAction::Program(program)) => {
            writer.bytes(&[ACTION_MIDI, MIDI_PROGRAM, program.value()]);
        }
        Action::Assistant(event) => writer.bytes(&[
            ACTION_ASSISTANT,
            match event {
                EventType::Clockwise => EVENT_CLOCKWISE,
                EventType::Counterclockwise => EVENT_COUNTERCLOCKWISE,
                EventType::Tap => EVENT_TAP,
            },
        ]),
        Action::Profile(ProfileChange::Next) => writer.bytes(&[ACTION_PROFILE, CHANGE_NEXT]),
        Action::Profile(ProfileChange::Previous) => {
            writer.bytes(&[ACTION_PROFILE, CHANGE_PREVIOUS]);
        }
        Action::Profile(ProfileChange::To(slot)) => {
            writer.bytes(&[ACTION_PROFILE, CHANGE_TO, slot]);
        }
    }
}

fn write_consumer(writer: &mut Writer<'_>, usage: Option<ConsumerUsage>) {
    writer.bytes(&usage.map_or(0, ConsumerUsage::usage).to_le_bytes());
}

fn write_keyboard(writer: &mut Writer<'_>, report: KeyboardReport) {
    writer.bytes(&[
        report.modifiers().bits(),
        u8::try_from(report.keys().count()).unwrap_or(u8::MAX),
    ]);
    for key in report.keys() {
        writer.byte(key.usage());
    }
}

pub fn decode(bytes: &[u8]) -> Result<Profile, RecordFault> {
    let mut reader = record::open(bytes, MAGIC, FORMAT)?;
    let name = read_name(&mut reader)?;
    let home = reader.byte()?;

    let mut layers = [None; Profile::LAYERS];
    let layer_count = usize::from(reader.byte()?);
    for layer in layers.get_mut(..layer_count).ok_or(RecordFault::Capacity)? {
        *layer = Some(read_layer(&mut reader)?);
    }

    let mut macros = [None; Profile::MACROS];
    let macro_count = usize::from(reader.byte()?);
    for steps in macros.get_mut(..macro_count).ok_or(RecordFault::Capacity)? {
        *steps = Some(read_macro(&mut reader)?);
    }

    let mut pages = [None; Profile::PAGES];
    let page_count = usize::from(reader.byte()?);
    for page in pages.get_mut(..page_count).ok_or(RecordFault::Capacity)? {
        *page = Some(read_page(&mut reader)?);
    }
    reader.finish()?;
    Profile::assemble(name, layers, macros, pages, home).map_err(RecordFault::Profile)
}

fn read_page(reader: &mut Reader<'_>) -> Result<Page, RecordFault> {
    let name = read_name(reader)?;
    let count = usize::from(reader.byte()?);
    let blank = SoftKey::new(name, Icon::Info, Action::None);
    let mut keys = [blank; Page::KEYS];
    for key in keys.get_mut(..count).ok_or(RecordFault::Capacity)? {
        let name = read_name(reader)?;
        let code = reader.byte()?;
        let icon = Icon::from_code(code).ok_or(RecordFault::Icon(code))?;
        *key = SoftKey::new(name, icon, read_action(reader)?);
    }
    Page::new(name, keys.get(..count).unwrap_or(&[])).ok_or(RecordFault::Capacity)
}

fn read_name(reader: &mut Reader<'_>) -> Result<Name, RecordFault> {
    let length = usize::from(reader.byte()?);
    if length == 0 || length > Name::CAPACITY {
        return Err(RecordFault::Capacity);
    }
    core::str::from_utf8(reader.bytes(length)?)
        .ok()
        .and_then(Name::new)
        .ok_or(RecordFault::Text)
}

fn read_layer(reader: &mut Reader<'_>) -> Result<Layer, RecordFault> {
    let name = read_name(reader)?;
    let code = reader.byte()?;
    let icon = Icon::from_code(code).ok_or(RecordFault::Icon(code))?;
    let flags = reader.byte()?;
    if flags & !FLAGS != 0 {
        return Err(RecordFault::Flags(flags));
    }
    let feel = KnobFeel::new(
        flags & FLAG_INVERTED != 0,
        reader.byte()?,
        flags & FLAG_HAPTIC != 0,
    )
    .ok_or(RecordFault::Usage)?;
    let feel = if flags & FLAG_ACCELERATES != 0 {
        feel.accelerated()
    } else {
        feel
    };
    let channel = reader
        .byte()?
        .checked_add(1)
        .and_then(Channel::new)
        .ok_or(RecordFault::Usage)?;
    let mut layer = Layer::new(name)
        .with_icon(icon)
        .with_feel(feel)
        .with_channel(channel);
    if flags & FLAG_TEMPORARY != 0 {
        layer = layer.temporary();
    }
    for trigger in Trigger::ALL {
        layer = layer.bind(trigger, read_action(reader)?);
    }
    Ok(layer)
}

fn read_action(reader: &mut Reader<'_>) -> Result<Action, RecordFault> {
    match reader.byte()? {
        ACTION_NONE => Ok(Action::None),
        ACTION_CONSUMER => read_consumer(reader).map(Action::Consumer),
        ACTION_KEYS => read_keyboard(reader).map(Action::Keys),
        ACTION_POINTER => read_pointer(reader).map(Action::Pointer),
        ACTION_MACRO => reader.byte().map(Action::Macro),
        ACTION_LAYER => match reader.byte()? {
            CHANGE_NEXT => Ok(Action::Layer(LayerChange::Next)),
            CHANGE_PREVIOUS => Ok(Action::Layer(LayerChange::Previous)),
            CHANGE_TO => reader
                .byte()
                .map(|index| Action::Layer(LayerChange::To(index))),
            tag => Err(RecordFault::Tag(tag)),
        },
        ACTION_HOLD => {
            let modifiers = Modifiers::from_bits(reader.byte()?);
            let mut key = || {
                reader
                    .byte()
                    .and_then(|usage| KeyCode::new(usage).ok_or(RecordFault::Usage))
            };
            Hold::new(modifiers, key()?, key()?)
                .map(Action::Hold)
                .ok_or(RecordFault::Usage)
        }
        ACTION_HOST => Ok(Action::Host(u16::from_le_bytes([
            reader.byte()?,
            reader.byte()?,
        ]))),
        ACTION_MIDI => read_midi(reader).map(Action::Midi),
        ACTION_ASSISTANT => match reader.byte()? {
            EVENT_CLOCKWISE => Ok(Action::Assistant(EventType::Clockwise)),
            EVENT_COUNTERCLOCKWISE => Ok(Action::Assistant(EventType::Counterclockwise)),
            EVENT_TAP => Ok(Action::Assistant(EventType::Tap)),
            tag => Err(RecordFault::Tag(tag)),
        },
        ACTION_PROFILE => match reader.byte()? {
            CHANGE_NEXT => Ok(Action::Profile(ProfileChange::Next)),
            CHANGE_PREVIOUS => Ok(Action::Profile(ProfileChange::Previous)),
            CHANGE_TO => match reader.byte()? {
                slot if usize::from(slot) < SLOTS => Ok(Action::Profile(ProfileChange::To(slot))),
                slot => Err(RecordFault::Tag(slot)),
            },
            tag => Err(RecordFault::Tag(tag)),
        },
        tag => Err(RecordFault::Tag(tag)),
    }
}

fn read_midi(reader: &mut Reader<'_>) -> Result<MidiAction, RecordFault> {
    let kind = reader.byte()?;
    let mut controller = || Controller::new(reader.byte()?).ok_or(RecordFault::Usage);
    match kind {
        MIDI_RELATIVE => {
            let controller = controller()?;
            let encoding = match reader.byte()? {
                0 => Encoding::TwosComplement,
                1 => Encoding::BinaryOffset,
                2 => Encoding::SignedBit,
                tag => return Err(RecordFault::Tag(tag)),
            };
            Ok(MidiAction::Relative {
                controller,
                encoding,
            })
        }
        MIDI_CONTROL => {
            let controller = controller()?;
            let value = Data::new(reader.byte()?).ok_or(RecordFault::Usage)?;
            Ok(MidiAction::Control { controller, value })
        }
        MIDI_NOTE => {
            let note = Data::new(reader.byte()?).ok_or(RecordFault::Usage)?;
            let velocity = Velocity::new(reader.byte()?).ok_or(RecordFault::Usage)?;
            Ok(MidiAction::Note { note, velocity })
        }
        MIDI_PROGRAM => Data::new(reader.byte()?)
            .map(MidiAction::Program)
            .ok_or(RecordFault::Usage),
        tag => Err(RecordFault::Tag(tag)),
    }
}

fn read_consumer(reader: &mut Reader<'_>) -> Result<ConsumerUsage, RecordFault> {
    let usage = u16::from_le_bytes([reader.byte()?, reader.byte()?]);
    ConsumerUsage::new(usage).ok_or(RecordFault::Usage)
}

fn read_keyboard(reader: &mut Reader<'_>) -> Result<KeyboardReport, RecordFault> {
    let modifiers = Modifiers::from_bits(reader.byte()?);
    let count = usize::from(reader.byte()?);
    let mut keys = [KeyCode::A; KeyboardReport::KEYS];
    for key in keys.get_mut(..count).ok_or(RecordFault::Capacity)? {
        *key = KeyCode::new(reader.byte()?).ok_or(RecordFault::Usage)?;
    }
    KeyboardReport::chord(modifiers, &keys[..count]).ok_or(RecordFault::Usage)
}

fn read_pointer(reader: &mut Reader<'_>) -> Result<PointerReport, RecordFault> {
    let buttons = Buttons::from_bits(reader.byte()?).ok_or(RecordFault::Usage)?;
    let mut axis = || {
        reader
            .byte()
            .and_then(|byte| Axis::new(i8::from_le_bytes([byte])).ok_or(RecordFault::Usage))
    };
    Ok(PointerReport {
        buttons,
        x: axis()?,
        y: axis()?,
        wheel: axis()?,
        pan: axis()?,
    })
}

fn read_macro(reader: &mut Reader<'_>) -> Result<Macro, RecordFault> {
    let count = usize::from(reader.byte()?);
    let mut presses = [Report::released(ReportId::Consumer); Macro::STEPS];
    if count == 0 {
        return Err(RecordFault::Capacity);
    }
    for press in presses.get_mut(..count).ok_or(RecordFault::Capacity)? {
        *press = match reader.byte()? {
            tag if tag == ReportId::Keyboard as u8 => Report::Keyboard(read_keyboard(reader)?),
            tag if tag == ReportId::Consumer as u8 => {
                match u16::from_le_bytes([reader.byte()?, reader.byte()?]) {
                    0 => return Err(RecordFault::Release),
                    usage => Report::Consumer(ConsumerReport::pressed(
                        ConsumerUsage::new(usage).ok_or(RecordFault::Usage)?,
                    )),
                }
            }
            tag if tag == ReportId::Pointer as u8 => Report::Pointer(read_pointer(reader)?),
            tag => return Err(RecordFault::Tag(tag)),
        };
    }
    Macro::new(&presses[..count]).ok_or(RecordFault::Release)
}

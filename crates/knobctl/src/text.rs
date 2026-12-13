use crate::{
    names::{MODIFIERS, TRIGGERS, control_name, control_usage, icon, key_name, key_usage},
    typing::{Layout, stroke},
};
use device_core::{
    binding::{
        Action, Hold, KnobFeel, Layer, LayerChange, Macro, Name, Page, Profile, ProfileChange,
        SoftKey,
    },
    hid::{
        Axis, Buttons, ConsumerReport, ConsumerUsage, KeyCode, KeyboardReport, Modifiers,
        PointerReport, Report,
    },
    midi::{Channel, Controller, Data, Encoding, MidiAction, Velocity},
    mqtt::EventType,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextFault {
    Syntax(String),
    Name { kind: &'static str, name: String },
    Value { field: &'static str },
    Profile,
}

impl fmt::Display for TextFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(message) => write!(formatter, "the text is no profile: {message}"),
            Self::Name { kind, name } => write!(formatter, "unknown {kind} {name:?}"),
            Self::Value { field } => write!(formatter, "the {field} is outside its range"),
            Self::Profile => formatter.write_str("the layers, macros, and pages build no profile"),
        }
    }
}

impl std::error::Error for TextFault {}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileText {
    name: String,
    home: String,
    #[serde(default, skip_serializing_if = "LayoutText::is_american")]
    layout: LayoutText,
    #[serde(rename = "layer")]
    layers: Vec<LayerText>,
    #[serde(default, rename = "macro", skip_serializing_if = "Vec::is_empty")]
    macros: Vec<MacroText>,
    #[serde(default, rename = "page", skip_serializing_if = "Vec::is_empty")]
    pages: Vec<PageText>,
}

const fn yes() -> bool {
    true
}

const fn first_channel() -> u8 {
    1
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes the field by reference to its skip test"
)]
const fn is_first_channel(channel: &u8) -> bool {
    *channel == 1
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayerText {
    name: String,
    icon: String,
    strokes: u8,
    #[serde(default)]
    inverted: bool,
    #[serde(default = "yes")]
    haptic: bool,
    #[serde(default)]
    temporary: bool,
    #[serde(default)]
    accelerates: bool,
    #[serde(default = "first_channel", skip_serializing_if = "is_first_channel")]
    channel: u8,
    #[serde(default)]
    bindings: BTreeMap<String, ActionText>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum ActionText {
    Consumer(String),
    Keys(KeysText),
    Pointer(PointerText),
    Macro(u8),
    Layer(String),
    Profile(String),
    Hold(HoldText),
    Host(u16),
    Midi(MidiText),
    Assistant(EventTypeText),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EventTypeText {
    Clockwise,
    Counterclockwise,
    Tap,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum MidiText {
    Relative {
        controller: u8,
        encoding: EncodingText,
    },
    Control {
        controller: u8,
        value: u8,
    },
    Note {
        note: u8,
        velocity: u8,
    },
    Program(u8),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EncodingText {
    TwosComplement,
    BinaryOffset,
    SignedBit,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum StepText {
    Consumer(String),
    Keys(KeysText),
    Pointer(PointerText),
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeysText {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    modifiers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keys: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PointerText {
    #[serde(default)]
    buttons: u8,
    #[serde(default)]
    x: i8,
    #[serde(default)]
    y: i8,
    #[serde(default)]
    wheel: i8,
    #[serde(default)]
    pan: i8,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HoldText {
    modifiers: Vec<String>,
    opens: String,
    moves: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MacroText {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    steps: Vec<StepText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LayoutText {
    #[default]
    Us,
    Jis,
}

impl LayoutText {
    fn is_american(&self) -> bool {
        *self == Self::Us
    }

    const fn layout(self) -> Layout {
        match self {
            Self::Us => Layout::Us,
            Self::Jis => Layout::Jis,
        }
    }
}

fn presses(text: &MacroText, layout: LayoutText) -> Result<Vec<Report>, TextFault> {
    match (&text.text, text.steps.is_empty()) {
        (None, _) => text.steps.iter().map(step).collect(),
        (Some(typed), true) => typed
            .chars()
            .map(|character| {
                stroke(character, layout.layout())
                    .and_then(|(modifiers, key)| KeyboardReport::chord(modifiers, &[key]))
                    .map(Report::Keyboard)
                    .ok_or(TextFault::Value { field: "text" })
            })
            .collect(),
        (Some(_), false) => Err(TextFault::Value { field: "macro" }),
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PageText {
    name: String,
    keys: Vec<SoftKeyText>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SoftKeyText {
    name: String,
    icon: String,
    action: ActionText,
}

fn unknown(kind: &'static str, name: &str) -> TextFault {
    TextFault::Name {
        kind,
        name: name.to_owned(),
    }
}

fn label(text: &str) -> Result<Name, TextFault> {
    Name::new(text).ok_or(TextFault::Value { field: "name" })
}

fn modifiers(names: &[String]) -> Result<Modifiers, TextFault> {
    let mut bits = 0;
    for name in names {
        let (_, bit) = MODIFIERS
            .iter()
            .find(|(known, _)| known == name)
            .ok_or_else(|| unknown("modifier", name))?;
        bits |= bit;
    }
    Ok(Modifiers::from_bits(bits))
}

fn key(name: &str) -> Result<KeyCode, TextFault> {
    key_usage(name)
        .and_then(KeyCode::new)
        .ok_or_else(|| unknown("key", name))
}

fn control(name: &str) -> Result<ConsumerUsage, TextFault> {
    control_usage(name)
        .and_then(ConsumerUsage::new)
        .ok_or_else(|| unknown("consumer usage", name))
}

fn keyboard(text: &KeysText) -> Result<KeyboardReport, TextFault> {
    let keys = text
        .keys
        .iter()
        .map(|name| key(name))
        .collect::<Result<Vec<_>, _>>()?;
    KeyboardReport::chord(modifiers(&text.modifiers)?, &keys)
        .ok_or(TextFault::Value { field: "keys" })
}

fn pointer(text: &PointerText) -> Result<PointerReport, TextFault> {
    Ok(PointerReport {
        buttons: Buttons::from_bits(text.buttons).ok_or(TextFault::Value { field: "buttons" })?,
        x: Axis::clamped(i32::from(text.x)),
        y: Axis::clamped(i32::from(text.y)),
        wheel: Axis::clamped(i32::from(text.wheel)),
        pan: Axis::clamped(i32::from(text.pan)),
    })
}

fn action(text: &ActionText, layers: &[LayerText]) -> Result<Action, TextFault> {
    Ok(match text {
        ActionText::Consumer(name) => Action::Consumer(control(name)?),
        ActionText::Keys(keys) => Action::Keys(keyboard(keys)?),
        ActionText::Pointer(report) => Action::Pointer(pointer(report)?),
        ActionText::Macro(index) => Action::Macro(*index),
        ActionText::Layer(target) => Action::Layer(match target.as_str() {
            "next" => LayerChange::Next,
            "previous" => LayerChange::Previous,
            name => LayerChange::To(layer_index(layers, name)?),
        }),
        ActionText::Profile(target) => Action::Profile(match target.as_str() {
            "next" => ProfileChange::Next,
            "previous" => ProfileChange::Previous,
            slot => ProfileChange::To(
                slot.parse()
                    .ok()
                    .filter(|&slot: &u8| usize::from(slot) < device_core::profile::SLOTS)
                    .ok_or(TextFault::Value { field: "profile" })?,
            ),
        }),
        ActionText::Hold(hold) => Action::Hold(
            Hold::new(
                modifiers(&hold.modifiers)?,
                key(&hold.opens)?,
                key(&hold.moves)?,
            )
            .ok_or(TextFault::Value { field: "hold" })?,
        ),
        ActionText::Host(id) => Action::Host(*id),
        ActionText::Midi(midi) => Action::Midi(midi_action(midi)?),
        ActionText::Assistant(event) => Action::Assistant(match event {
            EventTypeText::Clockwise => EventType::Clockwise,
            EventTypeText::Counterclockwise => EventType::Counterclockwise,
            EventTypeText::Tap => EventType::Tap,
        }),
    })
}

fn data(field: &'static str, value: u8) -> Result<Data, TextFault> {
    Data::new(value).ok_or(TextFault::Value { field })
}

fn controller(number: u8) -> Result<Controller, TextFault> {
    Controller::new(number).ok_or(TextFault::Value {
        field: "controller",
    })
}

fn midi_action(text: &MidiText) -> Result<MidiAction, TextFault> {
    Ok(match *text {
        MidiText::Relative {
            controller: number,
            encoding,
        } => MidiAction::Relative {
            controller: controller(number)?,
            encoding: match encoding {
                EncodingText::TwosComplement => Encoding::TwosComplement,
                EncodingText::BinaryOffset => Encoding::BinaryOffset,
                EncodingText::SignedBit => Encoding::SignedBit,
            },
        },
        MidiText::Control {
            controller: number,
            value,
        } => MidiAction::Control {
            controller: controller(number)?,
            value: data("value", value)?,
        },
        MidiText::Note { note, velocity } => MidiAction::Note {
            note: data("note", note)?,
            velocity: Velocity::new(velocity).ok_or(TextFault::Value { field: "velocity" })?,
        },
        MidiText::Program(program) => MidiAction::Program(data("program", program)?),
    })
}

fn midi_text(action: MidiAction) -> MidiText {
    match action {
        MidiAction::Relative {
            controller,
            encoding,
        } => MidiText::Relative {
            controller: controller.number(),
            encoding: match encoding {
                Encoding::TwosComplement => EncodingText::TwosComplement,
                Encoding::BinaryOffset => EncodingText::BinaryOffset,
                Encoding::SignedBit => EncodingText::SignedBit,
            },
        },
        MidiAction::Control { controller, value } => MidiText::Control {
            controller: controller.number(),
            value: value.value(),
        },
        MidiAction::Note { note, velocity } => MidiText::Note {
            note: note.value(),
            velocity: velocity.value(),
        },
        MidiAction::Program(program) => MidiText::Program(program.value()),
    }
}

fn layer_index(layers: &[LayerText], name: &str) -> Result<u8, TextFault> {
    layers
        .iter()
        .position(|layer| layer.name == name)
        .and_then(|index| u8::try_from(index).ok())
        .ok_or_else(|| unknown("layer", name))
}

fn step(text: &StepText) -> Result<Report, TextFault> {
    Ok(match text {
        StepText::Consumer(name) => Report::Consumer(ConsumerReport::pressed(control(name)?)),
        StepText::Keys(keys) => Report::Keyboard(keyboard(keys)?),
        StepText::Pointer(report) => Report::Pointer(pointer(report)?),
    })
}

fn layer(text: &LayerText, layers: &[LayerText]) -> Result<Layer, TextFault> {
    let feel = KnobFeel::new(text.inverted, text.strokes, text.haptic)
        .ok_or(TextFault::Value { field: "strokes" })?;
    let feel = if text.accelerates {
        feel.accelerated()
    } else {
        feel
    };
    let channel = Channel::new(text.channel).ok_or(TextFault::Value { field: "channel" })?;
    let mut built = Layer::new(label(&text.name)?)
        .with_icon(icon(&text.icon).ok_or_else(|| unknown("icon", &text.icon))?)
        .with_feel(feel)
        .with_channel(channel);
    if text.temporary {
        built = built.temporary();
    }
    for (trigger, bound) in &text.bindings {
        let (_, trigger) = TRIGGERS
            .iter()
            .find(|(known, _)| known == trigger)
            .ok_or_else(|| unknown("trigger", trigger))?;
        built = built.bind(*trigger, action(bound, layers)?);
    }
    Ok(built)
}

pub fn from_text(text: &str) -> Result<Profile, TextFault> {
    let parsed: ProfileText =
        toml::from_str(text).map_err(|error| TextFault::Syntax(error.message().to_owned()))?;
    let layers = parsed
        .layers
        .iter()
        .map(|text| layer(text, &parsed.layers))
        .collect::<Result<Vec<_>, _>>()?;
    let macros = parsed
        .macros
        .iter()
        .map(|text| {
            Macro::new(&presses(text, parsed.layout)?).ok_or(TextFault::Value { field: "macro" })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let pages = parsed
        .pages
        .iter()
        .map(|page| {
            let keys = page
                .keys
                .iter()
                .map(|soft| {
                    Ok(SoftKey::new(
                        label(&soft.name)?,
                        icon(&soft.icon).ok_or_else(|| unknown("icon", &soft.icon))?,
                        action(&soft.action, &parsed.layers)?,
                    ))
                })
                .collect::<Result<Vec<_>, TextFault>>()?;
            Page::new(label(&page.name)?, &keys).ok_or(TextFault::Value { field: "page" })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let home = layer_index(&parsed.layers, &parsed.home)?;
    let profile = Profile::new(label(&parsed.name)?, &layers, &macros, home)
        .map_err(|_| TextFault::Profile)?;
    if pages.is_empty() {
        Ok(profile)
    } else {
        profile.with_pages(&pages).map_err(|_| TextFault::Profile)
    }
}

fn modifier_names(modifiers: Modifiers) -> Vec<String> {
    MODIFIERS
        .iter()
        .filter(|(_, bit)| modifiers.bits() & bit != 0)
        .map(|(name, _)| (*name).to_owned())
        .collect()
}

fn keys_text(report: KeyboardReport) -> KeysText {
    KeysText {
        modifiers: modifier_names(report.modifiers()),
        keys: report.keys().map(|key| key_name(key.usage())).collect(),
    }
}

fn pointer_text(report: PointerReport) -> PointerText {
    PointerText {
        buttons: report.buttons.bits(),
        x: report.x.movement(),
        y: report.y.movement(),
        wheel: report.wheel.movement(),
        pan: report.pan.movement(),
    }
}

fn action_text(action: Action, profile: &Profile) -> Result<Option<ActionText>, TextFault> {
    Ok(Some(match action {
        Action::None => return Ok(None),
        Action::Consumer(usage) => ActionText::Consumer(control_name(usage.usage())),
        Action::Keys(report) => ActionText::Keys(keys_text(report)),
        Action::Pointer(report) => ActionText::Pointer(pointer_text(report)),
        Action::Macro(index) => ActionText::Macro(index),
        Action::Layer(LayerChange::Next) => ActionText::Layer("next".to_owned()),
        Action::Layer(LayerChange::Previous) => ActionText::Layer("previous".to_owned()),
        Action::Layer(LayerChange::To(index)) => ActionText::Layer(
            profile
                .layer(index)
                .ok_or(TextFault::Profile)?
                .name()
                .as_str()
                .to_owned(),
        ),
        Action::Hold(hold) => ActionText::Hold(HoldText {
            modifiers: modifier_names(hold.modifiers()),
            opens: key_name(hold.opens().usage()),
            moves: key_name(hold.moves().usage()),
        }),
        Action::Host(id) => ActionText::Host(id),
        Action::Midi(midi) => ActionText::Midi(midi_text(midi)),
        Action::Assistant(event) => ActionText::Assistant(match event {
            EventType::Clockwise => EventTypeText::Clockwise,
            EventType::Counterclockwise => EventTypeText::Counterclockwise,
            EventType::Tap => EventTypeText::Tap,
        }),
        Action::Profile(ProfileChange::Next) => ActionText::Profile("next".to_owned()),
        Action::Profile(ProfileChange::Previous) => ActionText::Profile("previous".to_owned()),
        Action::Profile(ProfileChange::To(slot)) => ActionText::Profile(slot.to_string()),
    }))
}

fn step_text(report: Report) -> StepText {
    match report {
        Report::Consumer(report) => StepText::Consumer(
            report
                .usage()
                .map_or_else(|| "0x0".to_owned(), |usage| control_name(usage.usage())),
        ),
        Report::Keyboard(report) => StepText::Keys(keys_text(report)),
        Report::Pointer(report) => StepText::Pointer(pointer_text(report)),
    }
}

pub fn to_text(profile: &Profile) -> Result<String, TextFault> {
    let layers = (0..profile.layer_count())
        .filter_map(|index| profile.layer(index))
        .map(|layer| {
            let feel = layer.feel();
            let mut bindings = BTreeMap::new();
            for (name, trigger) in TRIGGERS {
                if let Some(action) = action_text(layer.action(trigger), profile)? {
                    bindings.insert(name.to_owned(), action);
                }
            }
            Ok(LayerText {
                name: layer.name().as_str().to_owned(),
                icon: layer.icon().name().to_owned(),
                strokes: feel.strokes_per_step(),
                inverted: feel.inverted(),
                haptic: feel.haptic(),
                temporary: layer.is_temporary(),
                accelerates: feel.accelerates(),
                channel: layer.channel().number(),
                bindings,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let home = layers
        .get(usize::from(profile.home()))
        .map(|layer| layer.name.clone())
        .ok_or(TextFault::Profile)?;
    let text = ProfileText {
        name: profile.name().as_str().to_owned(),
        home,
        layout: LayoutText::Us,
        layers,
        macros: (0..profile.macro_count())
            .filter_map(|index| profile.macro_at(index))
            .map(|steps| MacroText {
                steps: steps.presses().map(step_text).collect(),
                text: None,
            })
            .collect(),
        pages: (0..profile.page_count())
            .filter_map(|index| profile.page(index))
            .map(|page| {
                let mut keys = Vec::new();
                for soft in (0..page.key_count()).filter_map(|index| page.key(index)) {
                    if let Some(action) = action_text(soft.action(), profile)? {
                        keys.push(SoftKeyText {
                            name: soft.name().as_str().to_owned(),
                            icon: soft.icon().name().to_owned(),
                            action,
                        });
                    }
                }
                Ok(PageText {
                    name: page.name().as_str().to_owned(),
                    keys,
                })
            })
            .collect::<Result<_, TextFault>>()?,
    };
    toml::to_string(&text).map_err(|error| TextFault::Syntax(error.to_string()))
}

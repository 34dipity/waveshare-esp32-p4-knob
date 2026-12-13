use device_core::{
    binding::{
        Action, Hold, KnobFeel, Layer, LayerChange, Macro, Name, Page, Profile, ProfileChange,
        SoftKey, Trigger,
    },
    hid::{ConsumerUsage, KeyCode, KeyboardReport, Modifiers, Report},
    icon::Icon,
    midi::{Channel, Controller, Data, Encoding, MidiAction, Velocity},
    mqtt::EventType,
    registry::DESK,
};
use knobctl::text::{TextFault, from_text, to_text};

fn name(text: &str) -> Name {
    Name::new(text).unwrap_or_else(|| unreachable!("the test names are valid"))
}

#[test]
fn the_built_in_profile_turns_into_text_and_back_unchanged() {
    let text = to_text(&DESK);
    assert!(text.as_ref().is_ok_and(|text| text.contains("[[layer]]")));
    assert_eq!(text.and_then(|text| from_text(&text)), Ok(DESK));
}

#[test]
fn a_written_text_builds_the_profile_that_code_builds() {
    let text = r#"
name = "Editor"
home = "Edit"

[[layer]]
name = "Edit"
icon = "Undo"
strokes = 2
inverted = true
haptic = false
accelerates = true

[layer.bindings]
clockwise = { keys = { modifiers = ["left_gui", "left_shift"], keys = ["z"] } }
counterclockwise = { keys = { modifiers = ["left_gui"], keys = ["z"] } }
tap = { consumer = "mute" }
double_tap = { host = 7 }
held_clockwise = { hold = { modifiers = ["left_gui"], opens = "tab", moves = "tab" } }
swipe_left = { layer = "next" }
swipe_right = { consumer = "0x238" }
"#;
    let undo = KeyboardReport::chord(Modifiers::LEFT_GUI, &[KeyCode::Z]);
    let redo = KeyboardReport::chord(
        Modifiers::from_bits(Modifiers::LEFT_GUI.bits() | Modifiers::LEFT_SHIFT.bits()),
        &[KeyCode::Z],
    );
    let hold = Hold::new(Modifiers::LEFT_GUI, KeyCode::TAB, KeyCode::TAB);
    let feel = KnobFeel::new(true, 2, false).map(KnobFeel::accelerated);
    let pan = ConsumerUsage::new(0x238);
    let (Some(undo), Some(redo), Some(hold), Some(feel), Some(pan)) = (undo, redo, hold, feel, pan)
    else {
        unreachable!("the test reports are valid");
    };
    let layer = Layer::new(name("Edit"))
        .with_icon(Icon::Undo)
        .with_feel(feel)
        .bind(Trigger::Clockwise, Action::Keys(redo))
        .bind(Trigger::Counterclockwise, Action::Keys(undo))
        .bind(Trigger::Tap, Action::Consumer(ConsumerUsage::MUTE))
        .bind(Trigger::DoubleTap, Action::Host(7))
        .bind(Trigger::HeldClockwise, Action::Hold(hold))
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next))
        .bind(Trigger::SwipeRight, Action::Consumer(pan));
    let built = Profile::new(name("Editor"), &[layer], &[], 0);
    assert_eq!(from_text(text), built.map_err(|_| TextFault::Profile));
}

#[test]
fn a_text_with_an_unknown_name_is_refused_with_that_name() {
    let text = r#"
name = "Test"
home = "Volume"

[[layer]]
name = "Volume"
icon = "Undo"
strokes = 1

[layer.bindings]
clockwise = { consumer = "louder" }
"#;
    assert_eq!(
        from_text(text),
        Err(TextFault::Name {
            kind: "consumer usage",
            name: "louder".to_owned(),
        })
    );
    let unknown_trigger = text.replace("clockwise =", "sideways =");
    assert_eq!(
        from_text(&unknown_trigger),
        Err(TextFault::Name {
            kind: "trigger",
            name: "sideways".to_owned(),
        })
    );
    let unknown_home = text
        .replace("home = \"Volume\"", "home = \"Scroll\"")
        .replace("louder", "mute");
    assert_eq!(
        from_text(&unknown_home),
        Err(TextFault::Name {
            kind: "layer",
            name: "Scroll".to_owned(),
        })
    );
}

const MIXER_TEXT: &str = r#"
name = "Mixer"
home = "Mixer"

[[layer]]
name = "Mixer"
icon = "VolumeUp"
strokes = 1
channel = 10

[layer.bindings]
clockwise = { midi = { relative = { controller = 16, encoding = "binary_offset" } } }
held_counterclockwise = { midi = { relative = { controller = 17, encoding = "signed_bit" } } }
tap = { midi = { note = { note = 36, velocity = 100 } } }
double_tap = { midi = { program = 5 } }
swipe_up = { midi = { control = { controller = 64, value = 127 } } }

[[page]]
name = "Pads"

[[page.keys]]
name = "Snare"
icon = "PlayPause"
action = { midi = { note = { note = 38, velocity = 90 } } }
"#;

fn mixer() -> Profile {
    let byte =
        |value| Data::new(value).unwrap_or_else(|| unreachable!("test data bytes are valid"));
    let controller = |number| {
        Controller::new(number).unwrap_or_else(|| unreachable!("test controllers are valid"))
    };
    let note = |number, velocity| {
        Action::Midi(MidiAction::Note {
            note: byte(number),
            velocity: Velocity::new(velocity)
                .unwrap_or_else(|| unreachable!("test velocities are valid")),
        })
    };
    let layer = Layer::new(name("Mixer"))
        .with_icon(Icon::VolumeUp)
        .with_channel(Channel::new(10).unwrap_or_else(|| unreachable!("10 is a channel")))
        .bind(
            Trigger::Clockwise,
            Action::Midi(MidiAction::Relative {
                controller: controller(16),
                encoding: Encoding::BinaryOffset,
            }),
        )
        .bind(
            Trigger::HeldCounterclockwise,
            Action::Midi(MidiAction::Relative {
                controller: controller(17),
                encoding: Encoding::SignedBit,
            }),
        )
        .bind(Trigger::Tap, note(36, 100))
        .bind(
            Trigger::DoubleTap,
            Action::Midi(MidiAction::Program(byte(5))),
        )
        .bind(
            Trigger::SwipeUp,
            Action::Midi(MidiAction::Control {
                controller: controller(64),
                value: byte(127),
            }),
        );
    let page = Page::new(
        name("Pads"),
        &[SoftKey::new(name("Snare"), Icon::PlayPause, note(38, 90))],
    )
    .unwrap_or_else(|| unreachable!("the pad page is valid"));
    Profile::new(name("Mixer"), &[layer], &[], 0)
        .and_then(|profile| profile.with_pages(&[page]))
        .unwrap_or_else(|fault| unreachable!("the mixer profile is valid: {fault:?}"))
}

#[test]
fn a_written_midi_text_builds_the_profile_that_code_builds_and_turns_back_unchanged() {
    assert_eq!(from_text(MIXER_TEXT), Ok(mixer()));
    let text = to_text(&mixer());
    assert!(
        text.as_ref()
            .is_ok_and(|text| text.contains("channel = 10")),
        "{text:?}"
    );
    assert_eq!(text.and_then(|text| from_text(&text)), Ok(mixer()));
}

const LIGHTS_TEXT: &str = r#"
name = "Lights"
home = "Lights"

[[layer]]
name = "Lights"
icon = "Info"
strokes = 1

[layer.bindings]
clockwise = { assistant = "clockwise" }
counterclockwise = { assistant = "counterclockwise" }
tap = { assistant = "tap" }
"#;

fn lights() -> Profile {
    let layer = Layer::new(name("Lights"))
        .with_icon(Icon::Info)
        .bind(Trigger::Clockwise, Action::Assistant(EventType::Clockwise))
        .bind(
            Trigger::Counterclockwise,
            Action::Assistant(EventType::Counterclockwise),
        )
        .bind(Trigger::Tap, Action::Assistant(EventType::Tap));
    Profile::new(name("Lights"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the lights profile is valid: {fault:?}"))
}

#[test]
fn an_assistant_text_builds_the_profile_that_code_builds_and_turns_back_unchanged() {
    assert_eq!(from_text(LIGHTS_TEXT), Ok(lights()));
    let text = to_text(&lights());
    assert!(
        text.as_ref()
            .is_ok_and(|text| text.contains("assistant = \"counterclockwise\"")),
        "{text:?}"
    );
    assert_eq!(text.and_then(|text| from_text(&text)), Ok(lights()));
    assert!(
        matches!(
            from_text(&LIGHTS_TEXT.replace("\"tap\"", "\"press\"")),
            Err(TextFault::Syntax(_))
        ),
        "an event type that Home Assistant takes from the knob"
    );
}

const SWITCH_TEXT: &str = r#"
name = "Switch"
home = "Switch"

[[layer]]
name = "Switch"
icon = "Info"
strokes = 1

[layer.bindings]
tap = { profile = "next" }
swipe_left = { profile = "previous" }
double_tap = { profile = "3" }
"#;

fn switch() -> Profile {
    let layer = Layer::new(name("Switch"))
        .with_icon(Icon::Info)
        .bind(Trigger::Tap, Action::Profile(ProfileChange::Next))
        .bind(Trigger::SwipeLeft, Action::Profile(ProfileChange::Previous))
        .bind(Trigger::DoubleTap, Action::Profile(ProfileChange::To(3)));
    Profile::new(name("Switch"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the switch profile is valid: {fault:?}"))
}

#[test]
fn a_profile_text_builds_the_profile_that_code_builds_and_turns_back_unchanged() {
    assert_eq!(from_text(SWITCH_TEXT), Ok(switch()));
    let text = to_text(&switch());
    assert!(
        text.as_ref()
            .is_ok_and(|text| text.contains("profile = \"previous\"")),
        "{text:?}"
    );
    assert_eq!(text.and_then(|text| from_text(&text)), Ok(switch()));
    for slot in ["\"4\"", "\"first\"", "\"-1\""] {
        assert_eq!(
            from_text(&SWITCH_TEXT.replace("\"3\"", slot)),
            Err(TextFault::Value { field: "profile" }),
            "{slot}"
        );
    }
}

const TYPING_TEXT: &str = r#"
name = "Typing"
home = "Typing"
layout = "jis"

[[layer]]
name = "Typing"
icon = "Info"
strokes = 1

[layer.bindings]
tap = { macro = 0 }

[[macro]]
text = "a@:"
"#;

fn press(modifiers: Modifiers, usage: u8) -> Report {
    KeyCode::new(usage)
        .and_then(|key| KeyboardReport::chord(modifiers, &[key]))
        .map(Report::Keyboard)
        .unwrap_or_else(|| unreachable!("the test keys are valid"))
}

fn typing(presses: &[Report]) -> Profile {
    let layer = Layer::new(name("Typing"))
        .with_icon(Icon::Info)
        .bind(Trigger::Tap, Action::Macro(0));
    let typed = Macro::new(presses).unwrap_or_else(|| unreachable!("the test macro fits"));
    Profile::new(name("Typing"), &[layer], &[typed], 0)
        .unwrap_or_else(|fault| unreachable!("the typing profile is valid: {fault:?}"))
}

#[test]
fn a_text_macro_types_each_character_at_its_key_on_the_layout_of_the_host() {
    let japanese = typing(&[
        press(Modifiers::NONE, 0x04),
        press(Modifiers::NONE, 0x2F),
        press(Modifiers::NONE, 0x34),
    ]);
    assert_eq!(from_text(TYPING_TEXT), Ok(japanese));
    let american = typing(&[
        press(Modifiers::NONE, 0x04),
        press(Modifiers::LEFT_SHIFT, 0x1F),
        press(Modifiers::LEFT_SHIFT, 0x33),
    ]);
    assert_eq!(
        from_text(&TYPING_TEXT.replace("layout = \"jis\"\n", "")),
        Ok(american),
        "the layout of the host defaults to the American one"
    );
    assert_eq!(
        to_text(&american).and_then(|text| from_text(&text)),
        Ok(american),
        "the text that knobctl writes back names the steps"
    );
}

#[test]
fn a_text_macro_refuses_a_character_without_a_key_a_long_text_and_a_second_form() {
    assert_eq!(
        from_text(&TYPING_TEXT.replace("a@:", "a_b")),
        Err(TextFault::Value { field: "text" }),
        "the Japanese layout types no underscore"
    );
    assert_eq!(
        from_text(&TYPING_TEXT.replace("a@:", "abcdefghi")),
        Err(TextFault::Value { field: "macro" }),
        "a macro holds 8 strokes"
    );
    assert_eq!(
        from_text(&TYPING_TEXT.replace(
            "text = \"a@:\"",
            "text = \"a\"\nsteps = [{ consumer = \"mute\" }]"
        )),
        Err(TextFault::Value { field: "macro" }),
        "a macro takes either a text or steps"
    );
}

#[test]
fn each_midi_field_outside_its_range_fails_with_its_field() {
    for (from, to, field) in [
        ("channel = 10", "channel = 0", "channel"),
        ("channel = 10", "channel = 17", "channel"),
        ("controller = 16", "controller = 120", "controller"),
        ("note = 36", "note = 128", "note"),
        ("velocity = 100", "velocity = 0", "velocity"),
        ("value = 127", "value = 128", "value"),
        ("program = 5", "program = 128", "program"),
    ] {
        assert_eq!(
            from_text(&MIXER_TEXT.replace(from, to)),
            Err(TextFault::Value { field }),
            "{to}"
        );
    }
    assert!(matches!(
        from_text(&MIXER_TEXT.replace("binary_offset", "gray_code")),
        Err(TextFault::Syntax(_))
    ));
    assert_eq!(
        from_text(&MIXER_TEXT.replace(
            "double_tap = { midi = { program = 5 } }",
            "double_tap = { midi = { relative = { controller = 1, encoding = \"signed_bit\" } } }"
        )),
        Err(TextFault::Profile),
        "a relative control change on a double tap"
    );
}

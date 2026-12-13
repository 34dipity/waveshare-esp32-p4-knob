use device_core::{
    binding::{Action, Hold, KnobFeel, Layer, LayerChange, Macro, Page, Profile, Trigger},
    hid::{Axis, ConsumerUsage, KeyCode, KeyboardReport, Modifiers, PointerReport, Report},
    icon::Icon,
    profile::{RECORD_CAPACITY, decode, encode},
    registry::DESK,
};

const SWITCHING: [(Trigger, Action); 2] = [
    (Trigger::SwipeLeft, NEXT_LAYER),
    (Trigger::SwipeRight, PREVIOUS_LAYER),
];

fn chord(modifiers: Modifiers, key: KeyCode) -> Action {
    Action::Keys(KeyboardReport::chord(modifiers, &[key]).unwrap_or(KeyboardReport::RELEASED))
}

fn turning(knob: &[(Trigger, Action)]) -> Option<Vec<(Trigger, Action)>> {
    Some(knob.iter().chain(&SWITCHING).copied().collect())
}

fn sent(layer: u8, trigger: Trigger) -> Option<Vec<u8>> {
    let report = match DESK.layer(layer)?.action(trigger) {
        Action::Consumer(usage) => {
            Report::Consumer(device_core::hid::ConsumerReport::pressed(usage))
        }
        Action::Keys(report) => Report::Keyboard(report),
        Action::Pointer(report) => Report::Pointer(report),
        Action::None
        | Action::Macro(_)
        | Action::Layer(_)
        | Action::Profile(_)
        | Action::Hold(_)
        | Action::Host(_)
        | Action::Assistant(_)
        | Action::Midi(_) => {
            return None;
        }
    };
    Some(report.payload().as_bytes().to_vec())
}

const NEXT_LAYER: Action = Action::Layer(LayerChange::Next);
const PREVIOUS_LAYER: Action = Action::Layer(LayerChange::Previous);

fn layers(profile: &Profile) -> Vec<Layer> {
    (0..profile.layer_count())
        .filter_map(|index| profile.layer(index).copied())
        .collect()
}

fn bound(layer: &Layer) -> Vec<(Trigger, Action)> {
    Trigger::ALL
        .into_iter()
        .map(|trigger| (trigger, layer.action(trigger)))
        .filter(|(_, action)| *action != Action::None)
        .collect()
}

fn wheel(lines: i32) -> Action {
    Action::Pointer(PointerReport {
        wheel: Axis::clamped(lines),
        ..PointerReport::RELEASED
    })
}

fn pan(columns: i32) -> Action {
    Action::Pointer(PointerReport {
        pan: Axis::clamped(columns),
        ..PointerReport::RELEASED
    })
}

#[test]
fn the_desk_profile_passes_the_checks_of_any_profile() {
    let macros: Vec<Macro> = (0..DESK.macro_count())
        .filter_map(|index| DESK.macro_at(index).copied())
        .collect();
    let pages: Vec<Page> = (0..DESK.page_count())
        .filter_map(|index| DESK.page(index).copied())
        .collect();
    assert_eq!(
        Profile::new(DESK.name(), &layers(&DESK), &macros, DESK.home())
            .and_then(|profile| profile.with_pages(&pages)),
        Ok(DESK)
    );
    assert_eq!(DESK.name().as_str(), "Desk");
    assert_eq!(DESK.home(), 0);
}

#[test]
fn the_desk_profile_survives_its_record() {
    let mut out = [0_u8; RECORD_CAPACITY];
    let length = encode(&DESK, &mut out);
    assert!(length.is_ok());
    assert_eq!(decode(&out[..length.unwrap_or(0)]), Ok(DESK));
}

#[test]
fn the_desk_profile_holds_eight_layers_with_their_icons() {
    let shown: Vec<(String, Icon)> = layers(&DESK)
        .iter()
        .map(|layer| (layer.name().as_str().to_owned(), layer.icon()))
        .collect();
    let expected = [
        ("Volume", Icon::VolumeUp),
        ("Scroll", Icon::SwapVert),
        ("Media", Icon::PlayPause),
        ("Zoom", Icon::ZoomIn),
        ("History", Icon::Undo),
        ("Brightness", Icon::LightMode),
        ("Jog", Icon::SwapHoriz),
        ("Switch", Icon::Tab),
    ]
    .map(|(name, icon)| (name.to_owned(), icon));
    assert_eq!(shown, expected);
    for layer in layers(&DESK) {
        let feel = if layer.name().as_str() == "Scroll" {
            KnobFeel::PLAIN.accelerated()
        } else {
            KnobFeel::PLAIN
        };
        assert_eq!(layer.feel(), feel, "{}", layer.name().as_str());
        assert!(!layer.is_temporary());
    }
}

#[test]
fn the_volume_layer_turns_the_volume_and_holds_the_track_keys() {
    assert_eq!(
        DESK.layer(0).map(bound),
        Some(Vec::from([
            (
                Trigger::Clockwise,
                Action::Consumer(ConsumerUsage::VOLUME_INCREMENT)
            ),
            (
                Trigger::Counterclockwise,
                Action::Consumer(ConsumerUsage::VOLUME_DECREMENT)
            ),
            (
                Trigger::HeldClockwise,
                Action::Consumer(ConsumerUsage::SCAN_NEXT_TRACK)
            ),
            (
                Trigger::HeldCounterclockwise,
                Action::Consumer(ConsumerUsage::SCAN_PREVIOUS_TRACK)
            ),
            (Trigger::Tap, Action::Consumer(ConsumerUsage::MUTE)),
            (
                Trigger::DoubleTap,
                Action::Consumer(ConsumerUsage::PLAY_PAUSE)
            ),
            (Trigger::SwipeLeft, NEXT_LAYER),
            (Trigger::SwipeRight, PREVIOUS_LAYER),
        ]))
    );
}

#[test]
fn the_scroll_layer_scrolls_down_clockwise_and_pans_while_held() {
    assert_eq!(
        DESK.layer(1).map(bound),
        Some(Vec::from([
            (Trigger::Clockwise, wheel(-1)),
            (Trigger::Counterclockwise, wheel(1)),
            (Trigger::HeldClockwise, pan(1)),
            (Trigger::HeldCounterclockwise, pan(-1)),
            (Trigger::SwipeLeft, NEXT_LAYER),
            (Trigger::SwipeRight, PREVIOUS_LAYER),
        ]))
    );
}

#[test]
fn the_media_layer_skips_tracks_and_holds_the_volume_keys() {
    assert_eq!(
        DESK.layer(2).map(bound),
        Some(Vec::from([
            (
                Trigger::Clockwise,
                Action::Consumer(ConsumerUsage::SCAN_NEXT_TRACK)
            ),
            (
                Trigger::Counterclockwise,
                Action::Consumer(ConsumerUsage::SCAN_PREVIOUS_TRACK)
            ),
            (
                Trigger::HeldClockwise,
                Action::Consumer(ConsumerUsage::VOLUME_INCREMENT)
            ),
            (
                Trigger::HeldCounterclockwise,
                Action::Consumer(ConsumerUsage::VOLUME_DECREMENT)
            ),
            (Trigger::Tap, Action::Consumer(ConsumerUsage::PLAY_PAUSE)),
            (Trigger::SwipeLeft, NEXT_LAYER),
            (Trigger::SwipeRight, PREVIOUS_LAYER),
        ]))
    );
}

#[test]
fn the_zoom_layer_sends_command_with_the_plus_and_the_minus_key() {
    assert_eq!(
        DESK.layer(3).map(bound),
        turning(&[
            (
                Trigger::Clockwise,
                chord(Modifiers::LEFT_GUI, KeyCode::EQUAL)
            ),
            (
                Trigger::Counterclockwise,
                chord(Modifiers::LEFT_GUI, KeyCode::MINUS)
            ),
        ])
    );
}

#[test]
fn the_history_layer_redoes_clockwise_and_undoes_counterclockwise() {
    assert_eq!(
        DESK.layer(4).map(bound),
        turning(&[
            (
                Trigger::Clockwise,
                chord(Modifiers::LEFT_GUI.with(Modifiers::LEFT_SHIFT), KeyCode::Z)
            ),
            (
                Trigger::Counterclockwise,
                chord(Modifiers::LEFT_GUI, KeyCode::Z)
            ),
        ])
    );
}

#[test]
fn the_brightness_layer_sends_the_display_usages_and_holds_the_function_keys() {
    assert_eq!(
        DESK.layer(5).map(bound),
        turning(&[
            (
                Trigger::Clockwise,
                Action::Consumer(ConsumerUsage::DISPLAY_BRIGHTNESS_INCREMENT)
            ),
            (
                Trigger::Counterclockwise,
                Action::Consumer(ConsumerUsage::DISPLAY_BRIGHTNESS_DECREMENT)
            ),
            (Trigger::HeldClockwise, chord(Modifiers::NONE, KeyCode::F15)),
            (
                Trigger::HeldCounterclockwise,
                chord(Modifiers::NONE, KeyCode::F14)
            ),
        ])
    );
}

#[test]
fn the_jog_layer_sends_the_arrow_keys() {
    assert_eq!(
        DESK.layer(6).map(bound),
        turning(&[
            (
                Trigger::Clockwise,
                chord(Modifiers::NONE, KeyCode::RIGHT_ARROW)
            ),
            (
                Trigger::Counterclockwise,
                chord(Modifiers::NONE, KeyCode::LEFT_ARROW)
            ),
            (
                Trigger::HeldClockwise,
                chord(Modifiers::NONE, KeyCode::DOWN_ARROW)
            ),
            (
                Trigger::HeldCounterclockwise,
                chord(Modifiers::NONE, KeyCode::UP_ARROW)
            ),
        ])
    );
}

#[test]
fn the_switch_layer_moves_between_tabs_and_holds_command_for_the_app_switcher() {
    let control = Modifiers::LEFT_CONTROL;
    let command = |moves| {
        Hold::new(Modifiers::LEFT_GUI, KeyCode::TAB, moves).map_or(Action::None, Action::Hold)
    };
    assert_eq!(
        DESK.layer(7).map(bound),
        turning(&[
            (Trigger::Clockwise, chord(control, KeyCode::TAB)),
            (
                Trigger::Counterclockwise,
                chord(control.with(Modifiers::LEFT_SHIFT), KeyCode::TAB)
            ),
            (Trigger::HeldClockwise, command(KeyCode::TAB)),
            (Trigger::HeldCounterclockwise, command(KeyCode::LEFT_ARROW)),
        ])
    );
}

#[test]
fn the_holds_of_the_switch_layer_name_the_usages_of_their_cited_keys() {
    let held = |trigger| match DESK.layer(7).map(|layer| layer.action(trigger)) {
        Some(Action::Hold(hold)) => Some((
            hold.modifiers().bits(),
            hold.opens().usage(),
            hold.moves().usage(),
        )),
        Some(
            Action::None
            | Action::Consumer(_)
            | Action::Keys(_)
            | Action::Pointer(_)
            | Action::Macro(_)
            | Action::Layer(_)
            | Action::Profile(_)
            | Action::Host(_)
            | Action::Assistant(_)
            | Action::Midi(_),
        )
        | None => None,
    };
    assert_eq!(held(Trigger::HeldClockwise), Some((0x08, 0x2B, 0x2B)));
    assert_eq!(
        held(Trigger::HeldCounterclockwise),
        Some((0x08, 0x2B, 0x50))
    );
}

fn key_sent(page: u8, key: u8) -> Option<Vec<u8>> {
    let report = match DESK.page(page)?.key(key)?.action() {
        Action::Keys(report) => Report::Keyboard(report),
        Action::Consumer(usage) => {
            Report::Consumer(device_core::hid::ConsumerReport::pressed(usage))
        }
        Action::Pointer(report) => Report::Pointer(report),
        Action::None
        | Action::Macro(_)
        | Action::Layer(_)
        | Action::Profile(_)
        | Action::Hold(_)
        | Action::Host(_)
        | Action::Assistant(_)
        | Action::Midi(_) => {
            return None;
        }
    };
    Some(report.payload().as_bytes().to_vec())
}

fn keys_of(page: u8) -> Vec<(String, Icon)> {
    DESK.page(page)
        .into_iter()
        .flat_map(|held| (0..held.key_count()).filter_map(|index| held.key(index)))
        .map(|key| (key.name().as_str().to_owned(), key.icon()))
        .collect()
}

#[test]
fn the_desk_profile_holds_the_edit_page_the_function_page_and_the_space_page() {
    assert_eq!(DESK.page_count(), 3);
    let names: Vec<String> = (0..DESK.page_count())
        .filter_map(|index| DESK.page(index))
        .map(|page| page.name().as_str().to_owned())
        .collect();
    assert_eq!(names, ["Edit", "Function", "Spaces"]);
    assert_eq!(
        keys_of(2),
        [
            ("Left".to_owned(), Icon::KeyboardDoubleArrowLeft),
            ("Right".to_owned(), Icon::KeyboardDoubleArrowRight),
            ("Last app".to_owned(), Icon::Keyboard),
        ]
    );
    let named = |keys: &[(&str, Icon)]| -> Vec<(String, Icon)> {
        keys.iter()
            .map(|(name, icon)| ((*name).to_owned(), *icon))
            .collect()
    };
    assert_eq!(
        keys_of(0),
        named(&[
            ("Undo", Icon::Undo),
            ("Redo", Icon::Redo),
            ("Cut", Icon::ContentCut),
            ("Copy", Icon::ContentCopy),
            ("Paste", Icon::ContentPaste),
        ])
    );
    assert_eq!(
        keys_of(1),
        named(&[
            ("F13", Icon::Keyboard),
            ("F16", Icon::Keyboard),
            ("F17", Icon::Keyboard),
            ("F18", Icon::Keyboard),
            ("F19", Icon::Keyboard),
        ])
    );
}

#[test]
fn each_soft_key_sends_the_bytes_of_its_cited_chord_or_key() {
    let cases: &[(u8, u8, &[u8])] = &[
        (0, 0, &[0x08, 0, 0x1D, 0, 0, 0, 0, 0]),
        (0, 1, &[0x0A, 0, 0x1D, 0, 0, 0, 0, 0]),
        (0, 2, &[0x08, 0, 0x1B, 0, 0, 0, 0, 0]),
        (0, 3, &[0x08, 0, 0x06, 0, 0, 0, 0, 0]),
        (0, 4, &[0x08, 0, 0x19, 0, 0, 0, 0, 0]),
        (1, 0, &[0x00, 0, 0x68, 0, 0, 0, 0, 0]),
        (1, 1, &[0x00, 0, 0x6B, 0, 0, 0, 0, 0]),
        (1, 2, &[0x00, 0, 0x6C, 0, 0, 0, 0, 0]),
        (1, 3, &[0x00, 0, 0x6D, 0, 0, 0, 0, 0]),
        (1, 4, &[0x00, 0, 0x6E, 0, 0, 0, 0, 0]),
        (2, 0, &[0x01, 0, 0x50, 0, 0, 0, 0, 0]),
        (2, 1, &[0x01, 0, 0x4F, 0, 0, 0, 0, 0]),
        (2, 2, &[0x08, 0, 0x2B, 0, 0, 0, 0, 0]),
    ];
    for (page, key, bytes) in cases {
        assert_eq!(
            key_sent(*page, *key).as_deref(),
            Some(*bytes),
            "page {page}, key {key}"
        );
    }
}

#[test]
fn each_preset_sends_the_bytes_of_its_cited_usage_or_chord() {
    let cases: &[(u8, Trigger, &[u8])] = &[
        (0, Trigger::Clockwise, &[0xE9, 0x00]),
        (0, Trigger::Counterclockwise, &[0xEA, 0x00]),
        (0, Trigger::Tap, &[0xE2, 0x00]),
        (2, Trigger::Clockwise, &[0xB5, 0x00]),
        (2, Trigger::Counterclockwise, &[0xB6, 0x00]),
        (2, Trigger::Tap, &[0xCD, 0x00]),
        (3, Trigger::Clockwise, &[0x08, 0, 0x2E, 0, 0, 0, 0, 0]),
        (
            3,
            Trigger::Counterclockwise,
            &[0x08, 0, 0x2D, 0, 0, 0, 0, 0],
        ),
        (4, Trigger::Clockwise, &[0x0A, 0, 0x1D, 0, 0, 0, 0, 0]),
        (
            4,
            Trigger::Counterclockwise,
            &[0x08, 0, 0x1D, 0, 0, 0, 0, 0],
        ),
        (5, Trigger::Clockwise, &[0x6F, 0x00]),
        (5, Trigger::Counterclockwise, &[0x70, 0x00]),
        (5, Trigger::HeldClockwise, &[0x00, 0, 0x6A, 0, 0, 0, 0, 0]),
        (
            5,
            Trigger::HeldCounterclockwise,
            &[0x00, 0, 0x69, 0, 0, 0, 0, 0],
        ),
        (6, Trigger::Clockwise, &[0x00, 0, 0x4F, 0, 0, 0, 0, 0]),
        (
            6,
            Trigger::Counterclockwise,
            &[0x00, 0, 0x50, 0, 0, 0, 0, 0],
        ),
        (6, Trigger::HeldClockwise, &[0x00, 0, 0x51, 0, 0, 0, 0, 0]),
        (
            6,
            Trigger::HeldCounterclockwise,
            &[0x00, 0, 0x52, 0, 0, 0, 0, 0],
        ),
        (7, Trigger::Clockwise, &[0x01, 0, 0x2B, 0, 0, 0, 0, 0]),
        (
            7,
            Trigger::Counterclockwise,
            &[0x03, 0, 0x2B, 0, 0, 0, 0, 0],
        ),
    ];
    for (layer, trigger, bytes) in cases {
        assert_eq!(
            sent(*layer, *trigger).as_deref(),
            Some(*bytes),
            "layer {layer} {trigger:?}"
        );
    }
}

#[test]
fn every_path_gesture_has_a_second_route_through_the_menu_or_its_layer() {
    let paths = [
        Trigger::SwipeUp,
        Trigger::SwipeDown,
        Trigger::SwipeLeft,
        Trigger::SwipeRight,
    ];
    for layer in layers(&DESK) {
        let routes = bound(&layer);
        for (path, action) in routes.iter().filter(|(trigger, _)| paths.contains(trigger)) {
            let through_the_menu = matches!(action, Action::Layer(_));
            assert!(
                through_the_menu
                    || routes
                        .iter()
                        .any(|(trigger, other)| !paths.contains(trigger) && other == action),
                "{} binds {path:?} alone",
                layer.name().as_str()
            );
        }
    }
}

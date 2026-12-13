use crate::{
    binding::{Action, Hold, KnobFeel, Layer, LayerChange, Name, Page, Profile, SoftKey, Trigger},
    hid::{Axis, ConsumerUsage, KeyCode, KeyboardReport, Modifiers, PointerReport},
    icon::Icon,
};

const fn name(text: &str) -> Name {
    match Name::new(text) {
        Some(name) => name,
        None => unreachable!(),
    }
}

const fn chord(modifiers: Modifiers, key: KeyCode) -> Action {
    match KeyboardReport::chord(modifiers, &[key]) {
        Some(report) => Action::Keys(report),
        None => unreachable!(),
    }
}

const fn switcher(moves: KeyCode) -> Action {
    match Hold::new(Modifiers::LEFT_GUI, KeyCode::TAB, moves) {
        Some(hold) => Action::Hold(hold),
        None => unreachable!(),
    }
}

const fn wheel(lines: i32) -> Action {
    Action::Pointer(PointerReport {
        wheel: Axis::clamped(lines),
        ..PointerReport::RELEASED
    })
}

const fn pan(columns: i32) -> Action {
    Action::Pointer(PointerReport {
        pan: Axis::clamped(columns),
        ..PointerReport::RELEASED
    })
}

const fn switching(layer: Layer) -> Layer {
    layer
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next))
        .bind(Trigger::SwipeRight, Action::Layer(LayerChange::Previous))
}

const VOLUME: Layer = switching(
    Layer::new(name("Volume"))
        .with_icon(Icon::VolumeUp)
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        )
        .bind(
            Trigger::Counterclockwise,
            Action::Consumer(ConsumerUsage::VOLUME_DECREMENT),
        )
        .bind(
            Trigger::HeldClockwise,
            Action::Consumer(ConsumerUsage::SCAN_NEXT_TRACK),
        )
        .bind(
            Trigger::HeldCounterclockwise,
            Action::Consumer(ConsumerUsage::SCAN_PREVIOUS_TRACK),
        )
        .bind(Trigger::Tap, Action::Consumer(ConsumerUsage::MUTE))
        .bind(
            Trigger::DoubleTap,
            Action::Consumer(ConsumerUsage::PLAY_PAUSE),
        ),
);

const SCROLL: Layer = switching(
    Layer::new(name("Scroll"))
        .with_icon(Icon::SwapVert)
        .with_feel(KnobFeel::PLAIN.accelerated())
        .bind(Trigger::Clockwise, wheel(-1))
        .bind(Trigger::Counterclockwise, wheel(1))
        .bind(Trigger::HeldClockwise, pan(1))
        .bind(Trigger::HeldCounterclockwise, pan(-1)),
);

const MEDIA: Layer = switching(
    Layer::new(name("Media"))
        .with_icon(Icon::PlayPause)
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::SCAN_NEXT_TRACK),
        )
        .bind(
            Trigger::Counterclockwise,
            Action::Consumer(ConsumerUsage::SCAN_PREVIOUS_TRACK),
        )
        .bind(
            Trigger::HeldClockwise,
            Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        )
        .bind(
            Trigger::HeldCounterclockwise,
            Action::Consumer(ConsumerUsage::VOLUME_DECREMENT),
        )
        .bind(Trigger::Tap, Action::Consumer(ConsumerUsage::PLAY_PAUSE)),
);

const ZOOM: Layer = switching(
    Layer::new(name("Zoom"))
        .with_icon(Icon::ZoomIn)
        .bind(
            Trigger::Clockwise,
            chord(Modifiers::LEFT_GUI, KeyCode::EQUAL),
        )
        .bind(
            Trigger::Counterclockwise,
            chord(Modifiers::LEFT_GUI, KeyCode::MINUS),
        ),
);

const HISTORY: Layer = switching(
    Layer::new(name("History"))
        .with_icon(Icon::Undo)
        .bind(
            Trigger::Clockwise,
            chord(Modifiers::LEFT_GUI.with(Modifiers::LEFT_SHIFT), KeyCode::Z),
        )
        .bind(
            Trigger::Counterclockwise,
            chord(Modifiers::LEFT_GUI, KeyCode::Z),
        ),
);

const BRIGHTNESS: Layer = switching(
    Layer::new(name("Brightness"))
        .with_icon(Icon::LightMode)
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::DISPLAY_BRIGHTNESS_INCREMENT),
        )
        .bind(
            Trigger::Counterclockwise,
            Action::Consumer(ConsumerUsage::DISPLAY_BRIGHTNESS_DECREMENT),
        )
        .bind(Trigger::HeldClockwise, chord(Modifiers::NONE, KeyCode::F15))
        .bind(
            Trigger::HeldCounterclockwise,
            chord(Modifiers::NONE, KeyCode::F14),
        ),
);

const JOG: Layer = switching(
    Layer::new(name("Jog"))
        .with_icon(Icon::SwapHoriz)
        .bind(
            Trigger::Clockwise,
            chord(Modifiers::NONE, KeyCode::RIGHT_ARROW),
        )
        .bind(
            Trigger::Counterclockwise,
            chord(Modifiers::NONE, KeyCode::LEFT_ARROW),
        )
        .bind(
            Trigger::HeldClockwise,
            chord(Modifiers::NONE, KeyCode::DOWN_ARROW),
        )
        .bind(
            Trigger::HeldCounterclockwise,
            chord(Modifiers::NONE, KeyCode::UP_ARROW),
        ),
);

const SWITCH: Layer = switching(
    Layer::new(name("Switch"))
        .with_icon(Icon::Tab)
        .bind(
            Trigger::Clockwise,
            chord(Modifiers::LEFT_CONTROL, KeyCode::TAB),
        )
        .bind(
            Trigger::Counterclockwise,
            chord(
                Modifiers::LEFT_CONTROL.with(Modifiers::LEFT_SHIFT),
                KeyCode::TAB,
            ),
        )
        .bind(Trigger::HeldClockwise, switcher(KeyCode::TAB))
        .bind(Trigger::HeldCounterclockwise, switcher(KeyCode::LEFT_ARROW)),
);

const fn soft(text: &str, icon: Icon, action: Action) -> SoftKey {
    SoftKey::new(name(text), icon, action)
}

const fn page(text: &str, keys: &[SoftKey]) -> Page {
    match Page::new(name(text), keys) {
        Some(page) => page,
        None => unreachable!(),
    }
}

const fn function(text: &str, key: KeyCode) -> SoftKey {
    soft(text, Icon::Keyboard, chord(Modifiers::NONE, key))
}

const EDIT: Page = page(
    "Edit",
    &[
        soft("Undo", Icon::Undo, chord(Modifiers::LEFT_GUI, KeyCode::Z)),
        soft(
            "Redo",
            Icon::Redo,
            chord(Modifiers::LEFT_GUI.with(Modifiers::LEFT_SHIFT), KeyCode::Z),
        ),
        soft(
            "Cut",
            Icon::ContentCut,
            chord(Modifiers::LEFT_GUI, KeyCode::X),
        ),
        soft(
            "Copy",
            Icon::ContentCopy,
            chord(Modifiers::LEFT_GUI, KeyCode::C),
        ),
        soft(
            "Paste",
            Icon::ContentPaste,
            chord(Modifiers::LEFT_GUI, KeyCode::V),
        ),
    ],
);

const FUNCTION: Page = page(
    "Function",
    &[
        function("F13", KeyCode::F13),
        function("F16", KeyCode::F16),
        function("F17", KeyCode::F17),
        function("F18", KeyCode::F18),
        function("F19", KeyCode::F19),
    ],
);

const SPACES: Page = page(
    "Spaces",
    &[
        soft(
            "Left",
            Icon::KeyboardDoubleArrowLeft,
            chord(Modifiers::LEFT_CONTROL, KeyCode::LEFT_ARROW),
        ),
        soft(
            "Right",
            Icon::KeyboardDoubleArrowRight,
            chord(Modifiers::LEFT_CONTROL, KeyCode::RIGHT_ARROW),
        ),
        soft(
            "Last app",
            Icon::Keyboard,
            chord(Modifiers::LEFT_GUI, KeyCode::TAB),
        ),
    ],
);

pub const DESK: Profile = match Profile::new(
    name("Desk"),
    &[
        VOLUME, SCROLL, MEDIA, ZOOM, HISTORY, BRIGHTNESS, JOG, SWITCH,
    ],
    &[],
    0,
) {
    Ok(profile) => match profile.with_pages(&[EDIT, FUNCTION, SPACES]) {
        Ok(paged) => paged,
        Err(_) => unreachable!(),
    },
    Err(_) => unreachable!(),
};

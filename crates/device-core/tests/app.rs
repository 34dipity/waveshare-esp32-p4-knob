use device_core::{
    app::{Acceleration, App, Effects, Event, Light, Tuning, View},
    binding::{
        Action, Hold, KnobFeel, Layer, LayerChange, Macro, Name, Page, Profile, ProfileChange,
        SoftKey, Trigger,
    },
    diagnostics::Sheet,
    hid::{
        Axis, ConsumerReport, ConsumerUsage, KeyCode, KeyboardReport, Modifiers, PointerReport,
        Report, ReportId,
    },
    host::{Dial, DialEvent},
    icon::Icon,
    input::{
        contact::{ContactSample, GestureTiming, Panel, Point},
        keys::{KeySample, KeyTiming},
        knob::{KnobSample, KnobTiming},
        target::Target,
    },
    layout::{self, GRID_CELLS, LIST},
    midi::{Channel, Controller, Data, Encoding, Message, Midi, MidiAction, Velocity},
    mqtt::EventType,
    pump::ReportPump,
    settings::{Haptics, KeyboardLayout, Percent, RadioHost, Rotation, Setting, Settings, Sound},
    shift::Shift,
    sound::{Cue, Loudness},
    system::{
        BluetoothRow, DeviceRow, Holdings, Radios, ReportHost, SettingsRow, SystemRow, SystemRows,
        ToolRow, WirelessRow,
    },
    time::Micros,
    tools::{Alarm, MinuteOfDay, Phase, Readout, TimeOfDay, Tool, WallTime},
};

const TUNING: Tuning = Tuning {
    knob: KnobTiming {
        hold_us: 2_000,
        spacing_us: 12_000,
        longest_gap_us: 1_000,
    },
    gestures: GestureTiming {
        long_press_us: 500_000,
        double_tap_shortest_us: 40_000,
        double_tap_longest_us: 300_000,
        slop_px: 16,
        double_tap_reach_px: 166,
        swipe_px: 80,
    },
    panel: Panel { diameter: 466 },
    keys: KeyTiming {
        hold_us: 10_000,
        longest_gap_us: 2_000,
    },
    longest_run: 8,
    layer_return_us: 5_000_000,
    acceleration: Acceleration {
        fast_us: 80_000,
        fastest_us: 40_000,
    },
};
const BASE: Settings = match Settings::new(
    Settings::DEFAULT.brightness(),
    30,
    120,
    Haptics::Medium,
    Settings::DEFAULT.layout(),
    Settings::DEFAULT.rotation(),
) {
    Some(settings) => settings,
    None => panic!("the base settings are valid"),
};

const START: u64 = 100_000_000;
const KNOB_PERIOD: u64 = 500;
const CONTACT_PERIOD: u64 = 10_000;
const KEY_PERIOD: u64 = 1_000;
const NO_KEY: (bool, bool) = (false, false);
const BOOT_KEY: (bool, bool) = (true, false);
const POWER_KEY: (bool, bool) = (false, true);
const BOTH_KEYS: (bool, bool) = (true, true);
const CENTER: Point = Point { x: 233, y: 233 };
const VOLUME: u8 = 0;
const SCROLL: u8 = 1;
const QUICK: u8 = 2;

const CONSUMER_RELEASE: Report = Report::released(ReportId::Consumer);
const KEYBOARD_RELEASE: Report = Report::released(ReportId::Keyboard);
const POINTER_RELEASE: Report = Report::released(ReportId::Pointer);
const LINK_UP_RELEASES: [Report; 3] = [KEYBOARD_RELEASE, CONSUMER_RELEASE, POINTER_RELEASE];

const fn consumer(usage: ConsumerUsage) -> Report {
    Report::Consumer(ConsumerReport::pressed(usage))
}

fn undo() -> KeyboardReport {
    KeyboardReport::chord(Modifiers::LEFT_GUI, &[KeyCode::Z]).unwrap_or(KeyboardReport::RELEASED)
}

fn wheel(lines: i32) -> PointerReport {
    PointerReport {
        wheel: Axis::clamped(lines),
        ..PointerReport::RELEASED
    }
}

fn name(text: &str) -> Name {
    Name::new(text).unwrap_or_else(|| unreachable!("test names are valid"))
}

fn profile() -> Profile {
    let volume = Layer::new(name("Volume"))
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
        )
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next))
        .bind(Trigger::SwipeRight, Action::Layer(LayerChange::Previous));
    let scroll = Layer::new(name("Scroll"))
        .with_feel(KnobFeel::new(false, 3, false).unwrap_or(KnobFeel::PLAIN))
        .bind(Trigger::Clockwise, Action::Pointer(wheel(-1)))
        .bind(Trigger::Counterclockwise, Action::Pointer(wheel(1)))
        .bind(Trigger::Tap, Action::Keys(undo()))
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next))
        .bind(Trigger::SwipeRight, Action::Layer(LayerChange::Previous));
    let quick = Layer::new(name("Quick"))
        .temporary()
        .with_feel(KnobFeel::new(true, 1, true).unwrap_or(KnobFeel::PLAIN))
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        )
        .bind(
            Trigger::Counterclockwise,
            Action::Consumer(ConsumerUsage::VOLUME_DECREMENT),
        )
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next))
        .bind(Trigger::Tap, Action::Macro(0));
    let macros: Vec<Macro> = Macro::new(&[
        Report::Keyboard(undo()),
        consumer(ConsumerUsage::PLAY_PAUSE),
    ])
    .into_iter()
    .collect();
    Profile::new(name("Test"), &[volume, scroll, quick], &macros, VOLUME)
        .unwrap_or_else(|fault| unreachable!("the test profile is valid: {fault:?}"))
}

const RAPID: u8 = 0;
const BURST: u8 = 1;
const STEADY: u8 = 2;
const CHAIN: u8 = 3;

fn rapid() -> Profile {
    let scrolling = |text: &str, feel: KnobFeel| {
        Layer::new(name(text))
            .with_feel(feel)
            .bind(Trigger::Clockwise, Action::Pointer(wheel(-1)))
            .bind(Trigger::Counterclockwise, Action::Pointer(wheel(1)))
    };
    let eight = KnobFeel::new(false, 8, false).unwrap_or(KnobFeel::PLAIN);
    let chain = Layer::new(name("Chain"))
        .with_feel(KnobFeel::PLAIN.accelerated())
        .bind(Trigger::Clockwise, Action::Macro(0));
    let layers = [
        scrolling("Rapid", KnobFeel::PLAIN.accelerated()),
        scrolling("Burst", eight.accelerated()),
        scrolling("Steady", KnobFeel::PLAIN),
        chain,
    ];
    let macros: Vec<Macro> = Macro::new(&[
        Report::Keyboard(undo()),
        consumer(ConsumerUsage::PLAY_PAUSE),
    ])
    .into_iter()
    .collect();
    Profile::new(name("Rapid"), &layers, &macros, RAPID)
        .unwrap_or_else(|fault| unreachable!("the rapid profile is valid: {fault:?}"))
}

const HOME: u8 = 0;
const AWAY: u8 = 1;

fn home_layer() -> Layer {
    Layer::new(name("Home"))
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        )
        .bind(Trigger::HeldClockwise, Action::Layer(LayerChange::Next))
        .bind(Trigger::Tap, Action::Keys(undo()))
}

fn waiting() -> Profile {
    let away = Layer::new(name("Away"))
        .temporary()
        .bind(Trigger::Clockwise, Action::Layer(LayerChange::To(AWAY)))
        .bind(
            Trigger::Counterclockwise,
            Action::Layer(LayerChange::Previous),
        )
        .bind(Trigger::HeldClockwise, Action::Layer(LayerChange::Previous))
        .bind(Trigger::Tap, Action::Consumer(ConsumerUsage::MUTE))
        .bind(
            Trigger::DoubleTap,
            Action::Consumer(ConsumerUsage::PLAY_PAUSE),
        );
    Profile::new(name("Waiting"), &[home_layer(), away], &[], HOME)
        .unwrap_or_else(|fault| unreachable!("the waiting profile is valid: {fault:?}"))
}

fn alone() -> Profile {
    Profile::new(name("Alone"), &[home_layer()], &[], HOME)
        .unwrap_or_else(|fault| unreachable!("the profile of one layer is valid: {fault:?}"))
}

fn chained() -> Profile {
    let first = Layer::new(name("First"))
        .bind(Trigger::Clockwise, Action::Layer(LayerChange::Next))
        .bind(Trigger::Tap, Action::Layer(LayerChange::Next))
        .bind(
            Trigger::DoubleTap,
            Action::Consumer(ConsumerUsage::PLAY_PAUSE),
        );
    let layers = [first, Layer::new(name("Second")), Layer::new(name("Third"))];
    Profile::new(name("Chained"), &layers, &[], 0)
        .unwrap_or_else(|fault| unreachable!("the chained profile is valid: {fault:?}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Logged {
    Haptic,
    Layer(u8),
    Menu(u8),
    System(SystemRow),
    Settings(SettingsRow),
    Device(DeviceRow),
    Diagnostics(Sheet),
    Sheet(Sheet),
    Wireless(WirelessRow),
    Bluetooth(BluetoothRow),
    Pair,
    Display(Setting),
    Values(Setting, u8),
    Keys(u8, u8),
    Send(Report),
    Host(u16),
    Assistant(EventType),
    Tools(ToolRow),
    Timers(Tool),
    Tool(Readout),
    DialView(Dial),
    DialEvent(DialEvent),
    DialClosed,
    Signal,
    Battery,
    Light(Light),
    Shift(Shift),
    Midi(Midi),
    Card,
}

struct Bench {
    app: App,
    profile: Profile,
    at: u64,
    effects: Vec<Logged>,
    ticks: Vec<Haptics>,
    cues: Vec<Cue>,
    applied: Vec<Settings>,
    kept: Vec<Settings>,
    clocks: Vec<WallTime>,
    selections: Vec<ProfileChange>,
    in_flight: bool,
}

impl Bench {
    fn offline(layer: u8) -> Self {
        Self::offline_under(profile(), layer)
    }

    fn offline_under(profile: Profile, layer: u8) -> Self {
        Self::offline_with(TUNING, profile, layer)
    }

    fn offline_with(tuning: Tuning, profile: Profile, layer: u8) -> Self {
        Self::offline_set(tuning, profile, layer, BASE)
    }

    fn offline_set(tuning: Tuning, profile: Profile, layer: u8, settings: Settings) -> Self {
        let mut bench = Self {
            app: App::new(tuning, layer, settings),
            profile,
            at: START,
            effects: Vec::new(),
            ticks: Vec::new(),
            cues: Vec::new(),
            applied: Vec::new(),
            kept: Vec::new(),
            clocks: Vec::new(),
            selections: Vec::new(),
            in_flight: false,
        };
        bench.knob(false, false, KNOB_PERIOD);
        bench.keys(NO_KEY, KEY_PERIOD);
        bench
    }

    fn in_layer(layer: u8) -> Self {
        Self::linked(Self::offline(layer))
    }

    fn linked(mut bench: Self) -> Self {
        let (layer, seen) = (bench.app.layer(), bench.effects.len());
        bench.dispatch(Event::LinkUp);
        bench.settle();
        if bench.app.layer() == layer
            && let Some(back) = bench
                .effects
                .iter()
                .skip(seen)
                .position(|effect| *effect == Logged::Layer(layer))
        {
            bench.effects.remove(seen + back);
        }
        bench
            .effects
            .retain(|effect| !matches!(effect, Logged::Send(_)));
        bench
    }

    fn new() -> Self {
        Self::in_layer(VOLUME)
    }

    fn on_a_radio_board() -> Self {
        Self::on_a_board_with(Radios::BOTH)
    }

    fn on_a_board_with(radios: Radios) -> Self {
        let mut bench = Self::new();
        bench.app = bench.app.with_radios(radios);
        bench
    }

    fn keeping(settings: Settings) -> Self {
        Self::linked(Self::offline_set(TUNING, profile(), VOLUME, settings))
    }

    fn rapid(layer: u8) -> Self {
        Self::linked(Self::offline_under(rapid(), layer))
    }

    fn strokes_after(&mut self, open_us: u64, clockwise: bool) -> usize {
        self.knob(false, false, open_us);
        let before = self.sent().len();
        self.knob(clockwise, !clockwise, 5_000);
        self.settle();
        let reports = self.sent().len() - before;
        assert_eq!(reports % 2, 0, "a press left without its release");
        reports / 2
    }

    fn dispatch(&mut self, event: Event) -> Vec<Logged> {
        if event == Event::Sent || event == Event::LinkDown {
            self.in_flight = false;
        }
        let transition = self.app.transition(&self.profile, event);
        self.app = transition.state;
        let Effects {
            haptic,
            view,
            send,
            settings,
            kept,
            host,
            midi,
            signal,
            light,
            shift,
            card,
            cue,
            pair,
            clock,
            dial,
            dial_closed,
            assistant,
            select,
        } = transition.effects;
        self.cues.extend(cue);
        self.selections.extend(select);
        self.clocks.extend(clock);
        let mut effects = Vec::new();
        if let Some(strength) = haptic {
            effects.push(Logged::Haptic);
            self.ticks.push(strength);
        }
        self.applied.extend(settings);
        self.kept.extend(kept);
        effects.extend(view.map(|view| match view {
            View::Layer(layer) => Logged::Layer(layer),
            View::Menu { chosen } => Logged::Menu(chosen),
            View::System { chosen } => Logged::System(chosen),
            View::Settings { chosen } => Logged::Settings(chosen),
            View::Device { chosen } => Logged::Device(chosen),
            View::Diagnostics { chosen } => Logged::Diagnostics(chosen),
            View::Sheet(sheet) => Logged::Sheet(sheet),
            View::Wireless { chosen } => Logged::Wireless(chosen),
            View::Bluetooth { chosen } => Logged::Bluetooth(chosen),
            View::Display { chosen } => Logged::Display(chosen),
            View::Values { setting, chosen } => Logged::Values(setting, chosen),
            View::Keys { page, chosen } => Logged::Keys(page, chosen),
            View::Tools { chosen } => Logged::Tools(chosen),
            View::Timers { chosen } => Logged::Timers(chosen),
            View::Tool(readout) => Logged::Tool(readout),
            View::Dial(dial) => Logged::DialView(dial),
            View::Battery => Logged::Battery,
        }));
        effects.extend(dial.map(Logged::DialEvent));
        if dial_closed {
            effects.push(Logged::DialClosed);
        }
        if signal {
            effects.push(Logged::Signal);
        }
        effects.extend(light.map(Logged::Light));
        effects.extend(shift.map(Logged::Shift));
        if let Some(report) = send {
            assert!(!self.in_flight, "a report left while another was in flight");
            self.in_flight = true;
            effects.push(Logged::Send(report));
        }
        effects.extend(host.map(Logged::Host));
        effects.extend(assistant.map(Logged::Assistant));
        effects.extend(midi.map(Logged::Midi));
        if card {
            effects.push(Logged::Card);
        }
        if pair {
            effects.push(Logged::Pair);
        }
        self.effects.extend(&effects);
        effects
    }

    fn settle(&mut self) {
        for _ in 0..1_000 {
            if !self.in_flight {
                return;
            }
            self.dispatch(Event::Sent);
        }
        unreachable!("the app kept sending reports");
    }

    fn knob(&mut self, clockwise_closed: bool, counterclockwise_closed: bool, micros: u64) {
        let mut offset = 0;
        while offset < micros {
            self.dispatch(Event::Knob(KnobSample {
                at: Micros(self.at),
                clockwise_closed,
                counterclockwise_closed,
            }));
            offset += KNOB_PERIOD;
            self.at += KNOB_PERIOD;
        }
    }

    fn detent(&mut self, clockwise: bool) {
        self.knob(clockwise, !clockwise, 5_000);
        self.knob(false, false, 20_000);
    }

    fn keys(&mut self, (boot_closed, power_closed): (bool, bool), micros: u64) {
        let mut offset = 0;
        while offset < micros {
            self.dispatch(Event::Keys(KeySample {
                at: Micros(self.at),
                boot_closed,
                power_closed,
            }));
            offset += KEY_PERIOD;
            self.at += KEY_PERIOD;
        }
    }

    fn key(&mut self, levels: (bool, bool)) {
        self.keys(levels, 30_000);
        self.keys(NO_KEY, 30_000);
    }

    fn contact(&mut self, contact: Option<Point>) {
        self.dispatch(Event::Contact(ContactSample {
            at: Micros(self.at),
            contact,
        }));
        self.at += CONTACT_PERIOD;
    }

    fn press(&mut self, point: Point, micros: u64) {
        for _ in 0..(micros / CONTACT_PERIOD).max(1) {
            self.contact(Some(point));
        }
    }

    fn lift(&mut self) {
        self.contact(None);
    }

    fn lose_contact(&mut self) {
        self.dispatch(Event::ContactLost(Micros(self.at)));
        self.at += CONTACT_PERIOD;
    }

    fn tap(&mut self) {
        self.tap_at(CENTER);
    }

    fn tap_at(&mut self, point: Point) {
        self.press(point, 80_000);
        self.lift();
    }

    fn swipe(&mut self, across: i32) {
        for step in 0..=10 {
            let x = u16::try_from(233 + across * step / 10).unwrap_or(233);
            self.contact(Some(Point { x, y: 233 }));
        }
        self.lift();
    }

    fn path(&mut self, from: Point, to: Point) {
        for step in 0..=10_i32 {
            let along = |start: u16, end: u16| {
                let travelled = (i32::from(end) - i32::from(start)) * step / 10;
                u16::try_from(i32::from(start) + travelled).unwrap_or(start)
            };
            self.contact(Some(Point {
                x: along(from.x, to.x),
                y: along(from.y, to.y),
            }));
        }
        self.lift();
    }

    fn tick(&mut self, micros: u64) {
        let mut offset = 0;
        while offset < micros {
            offset += CONTACT_PERIOD;
            self.at += CONTACT_PERIOD;
            self.dispatch(Event::Tick(Micros(self.at)));
        }
    }

    fn sent(&self) -> Vec<Report> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Logged::Send(report) => Some(*report),
                Logged::Haptic
                | Logged::Layer(_)
                | Logged::Menu(_)
                | Logged::System(_)
                | Logged::Settings(_)
                | Logged::Device(_)
                | Logged::Wireless(_)
                | Logged::Bluetooth(_)
                | Logged::Pair
                | Logged::Diagnostics(_)
                | Logged::Sheet(_)
                | Logged::Display(_)
                | Logged::Values(..)
                | Logged::Keys(..)
                | Logged::Host(_)
                | Logged::Assistant(_)
                | Logged::Tools(_)
                | Logged::Timers(_)
                | Logged::Tool(..)
                | Logged::DialView(_)
                | Logged::DialEvent(_)
                | Logged::DialClosed
                | Logged::Signal
                | Logged::Light(_)
                | Logged::Shift(_)
                | Logged::Midi(_)
                | Logged::Card
                | Logged::Battery => None,
            })
            .collect()
    }

    fn layers(&self) -> Vec<u8> {
        self.effects
            .iter()
            .filter_map(|effect| match effect {
                Logged::Layer(layer) => Some(*layer),
                Logged::Haptic
                | Logged::Send(_)
                | Logged::Menu(_)
                | Logged::System(_)
                | Logged::Settings(_)
                | Logged::Device(_)
                | Logged::Wireless(_)
                | Logged::Bluetooth(_)
                | Logged::Pair
                | Logged::Diagnostics(_)
                | Logged::Sheet(_)
                | Logged::Display(_)
                | Logged::Values(..)
                | Logged::Keys(..)
                | Logged::Host(_)
                | Logged::Assistant(_)
                | Logged::Tools(_)
                | Logged::Timers(_)
                | Logged::Tool(..)
                | Logged::DialView(_)
                | Logged::DialEvent(_)
                | Logged::DialClosed
                | Logged::Signal
                | Logged::Light(_)
                | Logged::Shift(_)
                | Logged::Midi(_)
                | Logged::Card
                | Logged::Battery => None,
            })
            .collect()
    }

    fn haptics(&self) -> usize {
        self.effects
            .iter()
            .filter(|effect| **effect == Logged::Haptic)
            .count()
    }

    fn pairings(&self) -> usize {
        self.effects
            .iter()
            .filter(|effect| matches!(effect, Logged::Pair))
            .count()
    }

    fn card_checks(&self) -> usize {
        self.effects
            .iter()
            .filter(|effect| **effect == Logged::Card)
            .count()
    }
}

#[test]
fn a_detent_ticks_and_sends_the_press_then_the_release() {
    let mut bench = Bench::new();
    bench.detent(true);
    assert_eq!(
        bench.effects,
        [
            Logged::Haptic,
            Logged::Send(consumer(ConsumerUsage::VOLUME_INCREMENT))
        ]
    );
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::VOLUME_INCREMENT), CONSUMER_RELEASE]
    );
    bench.tick(1_000_000);
    assert_eq!(bench.effects.len(), 3);
}

#[test]
fn each_direction_runs_its_own_binding() {
    let mut bench = Bench::new();
    bench.detent(false);
    bench.settle();
    bench.detent(true);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [
            consumer(ConsumerUsage::VOLUME_DECREMENT),
            CONSUMER_RELEASE,
            consumer(ConsumerUsage::VOLUME_INCREMENT),
            CONSUMER_RELEASE
        ]
    );
    assert_eq!(bench.haptics(), 2);
}

#[test]
fn one_report_is_in_flight_at_a_time() {
    let mut bench = Bench::new();
    bench.detent(true);
    bench.detent(true);
    assert_eq!(bench.sent(), [consumer(ConsumerUsage::VOLUME_INCREMENT)]);
    assert_eq!(bench.haptics(), 2);
    for expected in [
        Some(CONSUMER_RELEASE),
        Some(consumer(ConsumerUsage::VOLUME_INCREMENT)),
        Some(CONSUMER_RELEASE),
        None,
    ] {
        let effects = bench.dispatch(Event::Sent);
        assert_eq!(
            effects,
            expected.map(Logged::Send).into_iter().collect::<Vec<_>>()
        );
    }
}

#[test]
fn an_acknowledgement_without_a_report_in_flight_changes_nothing() {
    let mut bench = Bench::new();
    let before = bench.app;
    assert_eq!(bench.dispatch(Event::Sent), []);
    assert_eq!(bench.app, before);
}

#[test]
fn steps_without_a_link_tick_nothing_and_reach_no_host_later() {
    let mut bench = Bench::offline(VOLUME);
    bench.detent(true);
    bench.detent(true);
    assert_eq!(
        bench.effects,
        [],
        "the clock in place of the layer takes no step"
    );
    bench.dispatch(Event::LinkUp);
    bench.settle();
    bench.tick(1_000_000);
    assert_eq!(bench.sent(), LINK_UP_RELEASES);
}

#[test]
fn a_link_that_comes_up_releases_every_identifier_before_any_stroke() {
    let mut bench = Bench::offline(VOLUME);
    assert_eq!(
        bench.dispatch(Event::LinkUp),
        [Logged::Layer(VOLUME), Logged::Send(KEYBOARD_RELEASE)],
        "the layer view returns in place of the clock as the releases leave"
    );
    bench.detent(true);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [
            KEYBOARD_RELEASE,
            CONSUMER_RELEASE,
            POINTER_RELEASE,
            consumer(ConsumerUsage::VOLUME_INCREMENT),
            CONSUMER_RELEASE
        ]
    );
    assert_eq!(bench.dispatch(Event::LinkUp), []);
    bench.settle();
    assert_eq!(bench.sent().len(), 5);
}

#[test]
fn a_lost_link_forgets_the_waiting_reports_and_the_next_link_releases_the_press() {
    let mut bench = Bench::new();
    for _ in 0..3 {
        bench.detent(true);
    }
    assert_eq!(bench.sent(), [consumer(ConsumerUsage::VOLUME_INCREMENT)]);
    bench.dispatch(Event::LinkDown);
    assert_eq!(bench.dispatch(Event::Sent), []);
    bench.dispatch(Event::LinkUp);
    bench.settle();
    assert_eq!(bench.sent()[1..], LINK_UP_RELEASES);
    bench.detent(false);
    bench.settle();
    assert_eq!(
        bench.sent()[4..],
        [consumer(ConsumerUsage::VOLUME_DECREMENT), CONSUMER_RELEASE]
    );
}

#[test]
fn a_resting_contact_routes_steps_to_the_held_bindings() {
    let mut bench = Bench::new();
    bench.press(CENTER, 50_000);
    bench.detent(true);
    bench.detent(false);
    bench.settle();
    bench.lift();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [
            consumer(ConsumerUsage::SCAN_NEXT_TRACK),
            CONSUMER_RELEASE,
            consumer(ConsumerUsage::SCAN_PREVIOUS_TRACK),
            CONSUMER_RELEASE
        ]
    );
}

#[test]
fn a_held_step_without_a_held_binding_runs_the_plain_one_and_consumes_the_contact() {
    let mut bench = Bench::in_layer(SCROLL);
    bench.press(CENTER, 50_000);
    bench.detent(true);
    bench.settle();
    bench.lift();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [
            Report::Pointer(wheel(-1)),
            POINTER_RELEASE,
            Report::Pointer(wheel(-1)),
            POINTER_RELEASE,
            Report::Pointer(wheel(-1)),
            POINTER_RELEASE
        ]
    );
}

#[test]
fn a_layer_repeats_each_step_by_its_stroke_count_without_a_tick() {
    let mut bench = Bench::in_layer(SCROLL);
    bench.detent(false);
    bench.settle();
    assert_eq!(bench.sent().len(), 6);
    assert_eq!(bench.sent().first(), Some(&Report::Pointer(wheel(1))));
    assert_eq!(bench.haptics(), 0);
}

#[test]
fn an_inverted_layer_swaps_the_directions() {
    let mut bench = Bench::in_layer(QUICK);
    bench.detent(true);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::VOLUME_DECREMENT), CONSUMER_RELEASE]
    );
}

#[test]
fn a_tap_runs_its_binding_when_the_finger_lifts() {
    let mut bench = Bench::in_layer(SCROLL);
    bench.press(CENTER, 80_000);
    assert_eq!(bench.sent(), []);
    bench.lift();
    bench.settle();
    assert_eq!(bench.sent(), [Report::Keyboard(undo()), KEYBOARD_RELEASE]);
}

#[test]
fn a_tap_waits_for_the_double_tap_window_in_a_layer_that_binds_one() {
    let mut bench = Bench::new();
    bench.tap();
    bench.tick(200_000);
    assert_eq!(bench.sent(), []);
    bench.tick(200_000);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::MUTE), CONSUMER_RELEASE]
    );
}

#[test]
fn a_double_tap_runs_its_binding_alone() {
    let mut bench = Bench::new();
    bench.tap();
    bench.tick(100_000);
    bench.tap();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::PLAY_PAUSE), CONSUMER_RELEASE]
    );
}

#[test]
fn a_lost_contact_completes_no_gesture() {
    let mut bench = Bench::in_layer(SCROLL);
    bench.press(CENTER, 80_000);
    bench.lose_contact();
    bench.lift();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(bench.sent(), [], "a lost contact completed a tap");

    let mut bench = Bench::new();
    bench.press(CENTER, 80_000);
    bench.lose_contact();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(bench.layers(), [], "a lost contact completed a rest");
    assert_eq!(bench.sent(), []);
}

#[test]
fn a_knob_step_after_a_lost_contact_runs_the_plain_binding() {
    let mut bench = Bench::new();
    bench.press(CENTER, 50_000);
    bench.lose_contact();
    bench.detent(true);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::VOLUME_INCREMENT), CONSUMER_RELEASE]
    );
}

#[test]
fn a_tap_that_waits_for_a_second_tap_survives_a_lost_contact() {
    let mut bench = Bench::new();
    bench.tap();
    bench.lose_contact();
    bench.tick(400_000);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::MUTE), CONSUMER_RELEASE]
    );
}

#[test]
fn a_contact_after_a_lost_one_begins_anew() {
    let mut bench = Bench::in_layer(SCROLL);
    bench.press(CENTER, 80_000);
    bench.lose_contact();
    bench.tap();
    bench.settle();
    assert_eq!(bench.sent(), [Report::Keyboard(undo()), KEYBOARD_RELEASE]);

    let mut bench = Bench::new();
    bench.press(CENTER, 400_000);
    bench.lose_contact();
    bench.press(CENTER, 400_000);
    assert_eq!(
        bench.app.view(),
        View::Layer(VOLUME),
        "the rest before the loss counted toward a long rest after it"
    );
    bench.press(CENTER, 200_000);
    assert_eq!(bench.app.view(), View::Menu { chosen: VOLUME });
}

#[test]
fn a_lost_contact_passes_the_time_that_returns_a_temporary_layer() {
    let mut bench = Bench::in_layer(QUICK);
    bench.tick(4_990_000);
    assert_eq!(bench.layers(), []);
    bench.at += 20_000;
    bench.lose_contact();
    assert_eq!(bench.layers(), [VOLUME]);
}

fn row(index: usize) -> Point {
    match LIST.get(index) {
        Some(Target::Box {
            left,
            top,
            width,
            height,
        }) => Point {
            x: left + width / 2,
            y: top + height / 2,
        },
        Some(Target::Disc { .. }) | None => unreachable!("a list holds three boxes"),
    }
}

fn with(setting: Setting, choice: u8) -> Settings {
    setting.with(BASE, choice)
}

fn dim() -> Settings {
    Percent::new(30)
        .and_then(|brightness| {
            Settings::new(
                brightness,
                30,
                120,
                Haptics::Medium,
                KeyboardLayout::Us,
                Rotation::Upright,
            )
        })
        .unwrap_or_else(|| unreachable!("the dim settings are valid"))
}

const fn system(chosen: Setting) -> View {
    View::Settings {
        chosen: SettingsRow::Setting(chosen),
    }
}

const SETTINGS_ROW: View = View::System {
    chosen: SystemRow::Settings,
};

const DISPLAY_ROW: View = View::Settings {
    chosen: SettingsRow::Display,
};

impl Bench {
    fn open_settings(&mut self) {
        self.key(POWER_KEY);
        self.key(BOOT_KEY);
    }

    fn open_display(&mut self) {
        self.open_settings();
        self.key(BOOT_KEY);
    }
}

const fn values(setting: Setting, chosen: u8) -> View {
    View::Values { setting, chosen }
}

#[test]
fn the_power_key_opens_the_system_list_at_its_first_row_and_closes_it() {
    let mut bench = Bench::in_layer(SCROLL);
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), SETTINGS_ROW);
    assert_eq!(bench.effects, [Logged::System(SystemRow::Settings)]);
    assert_eq!(bench.app.layer(), SCROLL);
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), View::Layer(SCROLL));

    bench.key(POWER_KEY);
    bench.detent(true);
    bench.key(POWER_KEY);
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        SETTINGS_ROW,
        "the list has to open at its first row each time"
    );
}

#[test]
fn a_horizontal_swipe_leaves_each_screen_outside_the_layer_view_as_the_power_key_does() {
    for across in [-150, 150] {
        for boots in 0..3 {
            let mut keyed = Bench::in_layer(SCROLL);
            let mut swiped = Bench::in_layer(SCROLL);
            for bench in [&mut keyed, &mut swiped] {
                bench.key(POWER_KEY);
                for _ in 0..boots {
                    bench.key(BOOT_KEY);
                }
            }
            let before = swiped.app.view();
            keyed.key(POWER_KEY);
            swiped.swipe(across);
            assert_ne!(swiped.app.view(), before, "{boots} {across}");
            assert_eq!(swiped.app.view(), keyed.app.view(), "{boots} {across}");
            assert_eq!(swiped.app.settings(), keyed.app.settings());
            assert_eq!(swiped.effects, keyed.effects, "{boots} {across}");
        }
    }
}

#[test]
fn a_pull_down_on_the_layer_view_opens_the_system_list_as_the_power_key_does() {
    let mut keyed = Bench::in_layer(SCROLL);
    let mut pulled = Bench::in_layer(SCROLL);
    keyed.key(POWER_KEY);
    pulled.path(Point { x: 233, y: 20 }, Point { x: 233, y: 220 });
    assert_eq!(pulled.app.view(), SETTINGS_ROW);
    assert_eq!(pulled.app.view(), keyed.app.view());
    assert_eq!(pulled.effects, keyed.effects);
}

#[test]
fn a_swipe_down_below_the_top_band_keeps_the_binding_of_the_profile() {
    let mut bench = Bench::in_layer(SCROLL);
    bench.path(Point { x: 233, y: 120 }, Point { x: 233, y: 320 });
    assert!(
        matches!(bench.app.view(), View::Layer(_)),
        "a swipe down from the middle opens no list"
    );
}

#[test]
fn a_pull_down_on_a_list_changes_nothing_like_any_swipe_down() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.path(Point { x: 233, y: 20 }, Point { x: 233, y: 220 });
    assert_eq!(bench.app.view(), SETTINGS_ROW);
}

#[test]
fn a_swipe_on_the_layer_view_keeps_the_binding_of_its_profile() {
    let mut bench = Bench::in_layer(SCROLL);
    bench.swipe(150);
    assert!(
        matches!(bench.app.view(), View::Layer(_)),
        "a swipe on the layer view opens no list"
    );
}

#[test]
fn a_vertical_swipe_on_a_list_leaves_nothing() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.path(Point { x: 233, y: 120 }, Point { x: 233, y: 340 });
    bench.path(Point { x: 233, y: 340 }, Point { x: 233, y: 120 });
    assert_eq!(bench.app.view(), SETTINGS_ROW);
}

#[test]
fn a_knob_step_on_the_system_list_moves_the_highlight_and_stops_at_both_ends() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    let mut seen = Vec::new();
    for clockwise in [true, true, true, false, false, false] {
        bench.detent(clockwise);
        seen.push(bench.app.view());
    }
    let tools = View::System {
        chosen: SystemRow::Tools,
    };
    let device = View::System {
        chosen: SystemRow::Device,
    };
    assert_eq!(
        seen,
        [tools, device, device, tools, SETTINGS_ROW, SETTINGS_ROW]
    );
    assert_eq!(bench.haptics(), 4, "a step at an end ticked");
    assert_eq!(bench.effects.len(), 9, "a step at an end named a view");
    bench.settle();
    assert_eq!(bench.sent(), []);
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn the_highlight_of_the_system_list_changes_no_setting() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    for clockwise in [true, true, false, false] {
        bench.detent(clockwise);
    }
    bench.key(POWER_KEY);
    assert_eq!(bench.app.settings(), BASE);
    assert_eq!(bench.applied, []);
    assert_eq!(bench.kept, []);
}

#[test]
fn the_boot_key_opens_the_values_of_the_highlighted_setting_at_the_kept_value() {
    for (on_display, steps, setting, chosen) in [
        (true, 0, Setting::Brightness, 2),
        (false, 1, Setting::Haptics, 2),
        (false, 2, Setting::Sound, 0),
        (true, 3, Setting::Rotation, 0),
    ] {
        let mut bench = Bench::new();
        if on_display {
            bench.open_display();
        } else {
            bench.open_settings();
        }
        for _ in 0..steps {
            bench.detent(true);
        }
        bench.key(BOOT_KEY);
        assert_eq!(bench.app.view(), values(setting, chosen));
        assert_eq!(bench.applied, [], "{setting:?}");
        assert_eq!(bench.kept, [], "{setting:?}");
    }
}

#[test]
fn a_knob_step_on_the_brightness_values_previews_the_highlighted_one() {
    let mut bench = Bench::new();
    bench.open_display();
    bench.key(BOOT_KEY);
    bench.detent(true);
    assert_eq!(bench.app.view(), values(Setting::Brightness, 3));
    bench.detent(true);
    bench.detent(true);
    assert_eq!(bench.app.view(), values(Setting::Brightness, 4));
    assert_eq!(
        bench.applied,
        [with(Setting::Brightness, 3), with(Setting::Brightness, 4)]
    );
    assert_eq!(bench.app.settings(), with(Setting::Brightness, 4));
    assert_eq!(bench.haptics(), 2, "a step at the end ticked");
    assert_eq!(bench.kept, []);
    bench.settle();
    assert_eq!(bench.sent(), []);
}

#[test]
fn the_power_key_restores_the_kept_value_and_returns_to_its_list() {
    let mut bench = Bench::new();
    bench.open_display();
    bench.key(BOOT_KEY);
    bench.detent(false);
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), display(Setting::Brightness));
    assert_eq!(bench.applied, [with(Setting::Brightness, 1), BASE]);
    assert_eq!(bench.app.settings(), BASE);
    assert_eq!(bench.kept, []);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), values(Setting::Brightness, 2));
}

#[test]
fn the_boot_key_keeps_the_highlighted_value_and_returns_to_the_settings_list() {
    let mut bench = Bench::new();
    bench.open_settings();
    bench.detent(true);
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.key(BOOT_KEY);
    let strong = with(Setting::Haptics, 3);
    assert_eq!(bench.app.view(), system(Setting::Haptics));
    assert_eq!(bench.kept, [strong]);
    assert_eq!(bench.applied, [strong]);
    assert_eq!(bench.app.settings(), strong);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), values(Setting::Haptics, 3));
    bench.key(POWER_KEY);
    bench.key(POWER_KEY);
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    assert_eq!(
        bench.app.settings(),
        strong,
        "the kept value has to outlive the system list"
    );
    assert_eq!(bench.kept, [strong]);
}

#[test]
fn a_keep_without_a_move_names_the_kept_settings_and_changes_none() {
    let mut bench = Bench::new();
    bench.open_display();
    bench.key(BOOT_KEY);
    bench.key(BOOT_KEY);
    assert_eq!(bench.kept, [BASE]);
    assert_eq!(bench.applied, []);
}

#[test]
fn a_brightness_between_two_values_opens_on_the_nearer_one_and_stays_until_a_move() {
    let mut bench = Bench::keeping(dim());
    bench.open_display();
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), values(Setting::Brightness, 1));
    assert_eq!(
        bench.applied,
        [],
        "the values changed the panel as they opened"
    );
    assert_eq!(bench.app.settings(), dim());
    bench.detent(true);
    bench.detent(false);
    let nearer = Setting::Brightness.with(dim(), 1);
    assert_eq!(bench.applied, [Setting::Brightness.with(dim(), 2), nearer]);
    bench.key(POWER_KEY);
    assert_eq!(bench.applied.last(), Some(&dim()));
    assert_eq!(bench.kept, []);

    bench.key(BOOT_KEY);
    bench.key(BOOT_KEY);
    assert_eq!(bench.kept, [nearer]);
    assert_eq!(bench.applied.last(), Some(&nearer));
}

#[test]
fn the_tick_on_the_vibration_values_has_the_highlighted_strength() {
    let mut bench = Bench::new();
    bench.open_settings();
    bench.detent(true);
    bench.key(BOOT_KEY);
    for clockwise in [true, false, false, false] {
        bench.detent(clockwise);
    }
    assert_eq!(bench.app.view(), values(Setting::Haptics, 0));
    assert_eq!(
        bench.ticks,
        [
            Haptics::Medium,
            Haptics::Strong,
            Haptics::Medium,
            Haptics::Light
        ],
        "the highlight of no vibration has to stay silent"
    );
    bench.detent(true);
    bench.key(POWER_KEY);
    bench.detent(false);
    assert_eq!(bench.ticks[4..], [Haptics::Light, Haptics::Medium]);
}

#[test]
fn the_tick_on_the_sound_values_has_the_highlighted_loudness() {
    let mut bench = Bench::new();
    bench.open_settings();
    bench.detent(true);
    bench.detent(true);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), values(Setting::Sound, 0));
    assert_eq!(bench.cues, [], "the way to the values cued a sound");
    for clockwise in [true, true, true, false, false, false] {
        bench.detent(clockwise);
    }
    assert_eq!(bench.app.view(), values(Setting::Sound, 0));
    assert_eq!(
        bench.cues,
        [
            Cue::Tick(Loudness::Soft),
            Cue::Tick(Loudness::Medium),
            Cue::Tick(Loudness::Loud),
            Cue::Tick(Loudness::Medium),
            Cue::Tick(Loudness::Soft),
        ],
        "the highlight of no sound has to stay silent"
    );
    bench.detent(true);
    bench.key(POWER_KEY);
    bench.detent(false);
    assert_eq!(
        bench.cues[5..],
        [Cue::Tick(Loudness::Soft)],
        "the power key restores the kept sound, which is off"
    );
    assert_eq!(bench.kept, []);
}

#[test]
fn a_step_on_a_layer_ticks_with_the_kept_strength_and_never_without_one() {
    let mut bench = Bench::keeping(with(Setting::Haptics, 3));
    bench.detent(true);
    assert_eq!(bench.ticks, [Haptics::Strong]);

    let mut bench = Bench::keeping(with(Setting::Haptics, 0));
    bench.detent(true);
    bench.key(BOOT_KEY);
    bench.detent(true);
    assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
    assert_eq!(bench.ticks, []);
    assert_eq!(bench.haptics(), 0);
}

#[test]
fn a_rotation_applies_when_a_key_keeps_it_and_never_before() {
    let mut bench = Bench::new();
    bench.open_display();
    for _ in 0..3 {
        bench.detent(true);
    }
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.detent(true);
    assert_eq!(bench.app.view(), values(Setting::Rotation, 2));
    assert_eq!(bench.applied, [], "a rotation showed before a key kept it");
    assert_eq!(bench.app.settings(), BASE);
    bench.key(BOOT_KEY);
    let half = with(Setting::Rotation, 2);
    assert_eq!(bench.applied, [half]);
    assert_eq!(bench.kept, [half]);
    assert_eq!(bench.app.view(), display(Setting::Rotation));
}

#[test]
fn a_tap_on_the_chosen_row_opens_its_values_and_a_tap_on_the_chosen_value_keeps_it() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.tap_at(row(1));
    assert_eq!(bench.app.view(), DISPLAY_ROW);
    bench.tap_at(row(1));
    assert_eq!(bench.app.view(), display(Setting::Brightness));
    bench.tap_at(row(1));
    assert_eq!(bench.app.view(), values(Setting::Brightness, 2));
    bench.tap_at(row(2));
    assert_eq!(bench.app.view(), values(Setting::Brightness, 3));
    assert_eq!(bench.applied, [with(Setting::Brightness, 3)]);
    bench.tap_at(row(1));
    assert_eq!(bench.app.view(), display(Setting::Brightness));
    assert_eq!(bench.kept, [with(Setting::Brightness, 3)]);
}

#[test]
fn a_tap_beside_the_chosen_row_moves_the_highlight_there_with_a_tick() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    let tools = View::System {
        chosen: SystemRow::Tools,
    };
    bench.tap_at(row(2));
    assert_eq!(bench.app.view(), tools);
    bench.tap_at(row(2));
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Device
        }
    );
    bench.tap_at(row(0));
    assert_eq!(bench.app.view(), tools);
    assert_eq!(bench.haptics(), 3);
    assert_eq!(bench.applied, []);
}

#[test]
fn a_tap_above_a_later_tool_row_moves_the_highlight_to_the_row_before() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.tap_at(row(2));
    bench.key(BOOT_KEY);
    let (first, second) = (ToolRow::ALL[0], ToolRow::ALL[1]);
    assert_eq!(bench.app.view(), View::Tools { chosen: first });
    bench.detent(true);
    assert_eq!(bench.app.view(), View::Tools { chosen: second });
    bench.tap_at(row(0));
    assert_eq!(bench.app.view(), View::Tools { chosen: first });
}

#[test]
fn a_tap_on_an_empty_row_place_and_a_tap_off_the_rows_do_nothing() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.tap_at(row(0));
    bench.tap_at(Point { x: 233, y: 40 });
    assert_eq!(bench.effects, [Logged::System(SystemRow::Settings)]);
    for _ in 0..2 {
        bench.detent(true);
    }
    bench.tap_at(row(2));
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Device
        }
    );
    assert_eq!(bench.haptics(), 2);
}

#[test]
fn a_finger_that_rests_on_a_row_counts_as_a_tap() {
    let mut bench = Bench::new();
    bench.open_display();
    bench.press(row(1), 700_000);
    assert_eq!(bench.app.view(), display(Setting::Brightness));
    bench.lift();
    assert_eq!(bench.app.view(), values(Setting::Brightness, 2));
    bench.press(row(0), 100_000);
    bench.tick(700_000);
    bench.lift();
    assert_eq!(bench.app.view(), values(Setting::Brightness, 1));
}

#[test]
fn a_finger_that_rests_while_the_highlight_moves_does_nothing_when_it_lifts() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.press(row(1), 100_000);
    bench.detent(true);
    bench.lift();
    bench.tick(400_000);
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Tools
        }
    );

    let mut bench = Bench::new();
    bench.key(BOOT_KEY);
    bench.press(CENTER, 100_000);
    bench.detent(true);
    bench.lift();
    bench.tick(400_000);
    assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
}

#[test]
fn a_path_on_a_system_screen_runs_nothing_and_two_taps_count_one_by_one() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.path(Point { x: 233, y: 120 }, Point { x: 233, y: 340 });
    bench.path(Point { x: 233, y: 340 }, Point { x: 233, y: 120 });
    assert_eq!(bench.effects, [Logged::System(SystemRow::Settings)]);
    bench.tap_at(row(2));
    bench.tick(100_000);
    bench.tap_at(row(2));
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Device
        }
    );
    bench.settle();
    assert_eq!(bench.sent(), []);
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn the_system_screens_stay_without_input_and_through_a_link_change() {
    let mut bench = Bench::new();
    bench.open_display();
    bench.tick(60_000_000);
    bench.dispatch(Event::LinkDown);
    bench.dispatch(Event::LinkUp);
    bench.settle();
    assert_eq!(bench.app.view(), display(Setting::Brightness));
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tick(60_000_000);
    bench.dispatch(Event::LinkDown);
    bench.dispatch(Event::LinkUp);
    bench.settle();
    assert_eq!(bench.app.view(), values(Setting::Brightness, 3));
    assert_eq!(
        bench.app.settings(),
        with(Setting::Brightness, 3),
        "the preview has to stay with its values"
    );
}

#[test]
fn a_temporary_layer_stays_under_the_system_screens() {
    let mut bench = Bench::in_layer(QUICK);
    bench.key(POWER_KEY);
    bench.tick(u64::from(TUNING.layer_return_us) + 1_000_000);
    bench.key(BOOT_KEY);
    bench.tick(u64::from(TUNING.layer_return_us) + 1_000_000);
    assert_eq!(bench.app.layer(), QUICK);
    bench.key(POWER_KEY);
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), View::Layer(QUICK));
    bench.tick(u64::from(TUNING.layer_return_us) + 200_000);
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn both_side_keys_of_one_sample_on_the_system_list_open_a_list_and_go_back() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.key(BOTH_KEYS);
    assert_eq!(bench.app.view(), SETTINGS_ROW);
    assert_eq!(bench.effects, [Logged::System(SystemRow::Settings)]);
    assert_eq!(bench.kept, []);
}

#[test]
fn a_tap_at_the_turned_place_of_a_ring_entry_chooses_that_entry() {
    for choice in 0..Setting::Rotation.choices() {
        let settings = with(Setting::Rotation, choice);
        let rotation = settings.rotation();
        let mut bench = Bench::keeping(settings);
        bench.key(BOOT_KEY);
        bench.tap_at(rotation.to_panel(place(SCROLL), TUNING.panel));
        assert_eq!(bench.app.view(), View::Layer(SCROLL), "{rotation:?}");
    }
    let mut bench = Bench::keeping(with(Setting::Rotation, 1));
    bench.key(BOOT_KEY);
    bench.tap_at(place(SCROLL));
    assert_eq!(
        bench.app.view(),
        View::Menu { chosen: VOLUME },
        "an upright place chose under a quarter turn"
    );
}

#[test]
fn a_path_on_a_turned_panel_runs_the_binding_of_the_direction_that_it_shows() {
    let (left, right) = (Point { x: 133, y: 233 }, Point { x: 333, y: 233 });
    let (top, bottom) = (Point { x: 233, y: 133 }, Point { x: 233, y: 333 });
    for (choice, from, to) in [
        (0, right, left),
        (1, bottom, top),
        (2, left, right),
        (3, top, bottom),
    ] {
        let mut bench = Bench::keeping(with(Setting::Rotation, choice));
        bench.path(from, to);
        assert_eq!(
            bench.app.layer(),
            SCROLL,
            "rotation {choice}: the path shows a move to the left"
        );
        bench.path(to, from);
        assert_eq!(bench.app.layer(), VOLUME, "rotation {choice}");
    }
    let mut bench = Bench::keeping(with(Setting::Rotation, 1));
    bench.path(right, left);
    assert_eq!(
        bench.app.layer(),
        VOLUME,
        "a path down the content changed the layer"
    );
}

#[test]
fn a_kept_rotation_turns_the_taps_that_follow_it() {
    let mut bench = Bench::new();
    bench.open_display();
    for _ in 0..3 {
        bench.detent(true);
    }
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tap_at(row(1));
    assert_eq!(bench.app.settings().rotation(), Rotation::Quarter);
    assert_eq!(bench.app.view(), display(Setting::Rotation));
    bench.tap_at(Rotation::Quarter.to_panel(row(0), TUNING.panel));
    assert_eq!(bench.app.view(), display(Setting::SleepAfter));
}

const EDIT: u8 = 0;
const SPARE: u8 = 1;
const MORE: u8 = 5;
const KEY_ROW: View = View::System {
    chosen: SystemRow::Keys,
};

fn soft(text: &str, action: Action) -> SoftKey {
    SoftKey::new(name(text), Icon::Keyboard, action)
}

fn page_of(text: &str, keys: &[SoftKey]) -> Page {
    Page::new(name(text), keys).unwrap_or_else(|| unreachable!("test pages are valid"))
}

fn edit() -> Page {
    page_of(
        "Edit",
        &[
            soft("Undo", Action::Keys(undo())),
            soft("Mute", Action::Consumer(ConsumerUsage::MUTE)),
            soft("Scroll", Action::Layer(LayerChange::To(SCROLL))),
        ],
    )
}

fn paged() -> Profile {
    let spare = page_of(
        "Spare",
        &[
            soft("Play", Action::Consumer(ConsumerUsage::PLAY_PAUSE)),
            soft("Chain", Action::Macro(0)),
        ],
    );
    profile()
        .with_pages(&[edit(), spare])
        .unwrap_or_else(|fault| unreachable!("the paged profile is valid: {fault:?}"))
}

fn shortened() -> Profile {
    let spare = page_of(
        "Spare",
        &[soft("Play", Action::Consumer(ConsumerUsage::PLAY_PAUSE))],
    );
    profile()
        .with_pages(&[edit(), spare])
        .unwrap_or_else(|fault| unreachable!("the shortened profile is valid: {fault:?}"))
}

fn single() -> Profile {
    profile()
        .with_pages(&[edit()])
        .unwrap_or_else(|fault| unreachable!("the profile of one page is valid: {fault:?}"))
}

fn cell(index: usize) -> Point {
    match layout::grid(GRID_CELLS).get(index).copied().flatten() {
        Some(Target::Box {
            left,
            top,
            width,
            height,
        }) => Point {
            x: left + width / 2,
            y: top + height / 2,
        },
        Some(Target::Disc { .. }) | None => unreachable!("the grid holds six boxes"),
    }
}

const fn keys(page: u8, chosen: u8) -> View {
    View::Keys { page, chosen }
}

impl Bench {
    fn swap(&mut self, profile: Profile) -> Vec<Logged> {
        self.profile = profile;
        let seen = self.effects.len();
        self.tick(10_000);
        self.effects.get(seen..).unwrap_or(&[]).to_vec()
    }

    fn on_the_grid(profile: Profile) -> Self {
        let mut bench = Self::linked(Self::offline_under(profile, VOLUME));
        bench.key(POWER_KEY);
        bench.key(BOOT_KEY);
        bench.effects.clear();
        bench.ticks.clear();
        bench
    }
}

const HELD: Holdings = Holdings {
    gauges: true,
    credentials: true,
};

#[test]
fn holdings_changes_request_one_event_and_then_let_the_loop_wait() {
    let states = [
        Holdings {
            gauges: false,
            credentials: false,
        },
        Holdings {
            gauges: true,
            credentials: false,
        },
        Holdings {
            gauges: false,
            credentials: true,
        },
        HELD,
    ];
    let mut bench = Bench::new();
    for current in states {
        bench.dispatch(Event::Holdings(current));
        assert_eq!(bench.app.holdings(), current);
        for observed in states {
            assert_eq!(
                bench.app.holdings_event(observed),
                (current != observed).then_some(Event::Holdings(observed))
            );
        }
    }
}

#[test]
fn the_tool_list_ends_at_the_alarm_until_a_host_gives_gauges() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Alarm);
    bench.key(POWER_KEY);
    bench.detent(true);
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Tool(Tool::Alarm)
        },
        "no gauges row follows the alarm"
    );
    bench.dispatch(Event::Holdings(HELD));
    bench.detent(true);
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Gauges
        }
    );
}

#[test]
fn forgotten_credentials_move_the_highlight_off_the_wifi_row() {
    let mut bench = Bench::on_a_radio_board();
    bench.dispatch(Event::Holdings(HELD));
    bench.key(POWER_KEY);
    for _ in 0..3 {
        bench.detent(true);
    }
    bench.key(BOOT_KEY);
    bench.detent(true);
    assert_eq!(
        bench.app.view(),
        View::Wireless {
            chosen: WirelessRow::Wifi
        }
    );
    bench.dispatch(Event::Holdings(Holdings {
        gauges: true,
        credentials: false,
    }));
    assert_eq!(
        bench.app.view(),
        View::Wireless {
            chosen: WirelessRow::Bluetooth
        }
    );
}

#[test]
fn gauges_that_the_holdings_lose_move_the_highlight_off_the_gauges_row() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Alarm);
    bench.key(POWER_KEY);
    bench.dispatch(Event::Holdings(HELD));
    bench.detent(true);
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Gauges
        }
    );
    bench.dispatch(Event::Holdings(Holdings {
        gauges: false,
        credentials: true,
    }));
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Tool(Tool::Clock)
        },
        "the highlight moves to the first row"
    );
}

#[test]
fn without_a_host_the_layer_view_shows_the_clock() {
    let bench = Bench::offline(VOLUME);
    assert!(
        matches!(bench.app.view(), View::Tool(Readout::Clock(_))),
        "{:?}",
        bench.app.view()
    );
}

#[test]
fn a_host_that_takes_reports_brings_back_the_layer_view() {
    let mut bench = Bench::linked(Bench::offline(VOLUME));
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    bench.dispatch(Event::LinkDown);
    assert!(matches!(bench.app.view(), View::Tool(Readout::Clock(_))));
    bench.dispatch(Event::LinkUp);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
}

#[test]
fn the_clock_without_a_host_takes_no_step_no_gesture_and_no_boot_key() {
    let mut bench = Bench::offline(VOLUME);
    let shown = bench.app.view();
    bench.detent(true);
    bench.detent(false);
    bench.key(BOOT_KEY);
    bench.tap();
    bench.swipe(150);
    bench.press(Point { x: 233, y: 233 }, 900_000);
    bench.lift();
    assert_eq!(bench.app.view(), shown);
    assert_eq!(bench.haptics(), 0, "nothing ticks on the clock");
    assert!(
        bench
            .effects
            .iter()
            .all(|effect| !matches!(effect, Logged::Menu(_))),
        "the ring menu of the layers stays shut"
    );
}

#[test]
fn the_power_key_and_a_pull_down_open_the_system_list_from_the_clock_without_a_host() {
    for pull in [false, true] {
        let mut bench = Bench::offline(VOLUME);
        if pull {
            bench.path(Point { x: 233, y: 20 }, Point { x: 233, y: 220 });
        } else {
            bench.key(POWER_KEY);
        }
        assert_eq!(bench.app.view(), SETTINGS_ROW, "pull {pull}");
    }
}

#[test]
fn a_layer_that_publishes_to_home_assistant_keeps_its_view_and_works_without_a_host() {
    let mut bench = Bench::offline_under(assisting(), 0);
    bench.tick(10_000);
    assert_eq!(bench.app.view(), View::Layer(0));
    bench.tap();
    bench.tick(1_000_000);
    bench.settle();
    assert!(
        bench
            .effects
            .iter()
            .any(|effect| matches!(effect, Logged::Assistant(_))),
        "the tap reaches Home Assistant without a host: {:?}",
        bench.effects
    );
}

#[test]
fn the_system_list_offers_the_soft_keys_while_a_host_takes_reports() {
    let mut offline = Bench::offline_under(paged(), VOLUME);
    offline.key(POWER_KEY);
    assert_eq!(offline.app.view(), SETTINGS_ROW, "no host takes the keys");
    let mut linked = Bench::linked(Bench::offline_under(paged(), VOLUME));
    linked.key(POWER_KEY);
    assert_eq!(linked.app.view(), KEY_ROW);
}

#[test]
fn the_system_list_of_a_profile_with_pages_opens_at_the_key_row() {
    let mut bench = Bench::linked(Bench::offline_under(paged(), VOLUME));
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), KEY_ROW);
    bench.detent(true);
    assert_eq!(bench.app.view(), SETTINGS_ROW);
    bench.detent(false);
    bench.detent(false);
    assert_eq!(bench.app.view(), KEY_ROW);
}

#[test]
fn the_boot_key_opens_the_first_page_at_its_first_key() {
    let mut bench = Bench::linked(Bench::offline_under(paged(), VOLUME));
    bench.key(POWER_KEY);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), keys(EDIT, 0));
    assert_eq!(
        bench.effects,
        [Logged::System(SystemRow::Keys), Logged::Keys(EDIT, 0)]
    );
    bench.settle();
    assert_eq!(bench.sent(), []);

    let mut bench = Bench::linked(Bench::offline_under(paged(), VOLUME));
    bench.key(POWER_KEY);
    bench.tap_at(row(1));
    assert_eq!(bench.app.view(), keys(EDIT, 0));
}

#[test]
fn a_knob_step_on_the_grid_moves_over_the_keys_and_stops_at_both_ends() {
    let mut bench = Bench::on_the_grid(paged());
    let mut seen = Vec::new();
    for clockwise in [true, true, true, true, false, false, false, false] {
        bench.detent(clockwise);
        seen.push(bench.app.view());
    }
    assert_eq!(
        seen,
        [
            keys(EDIT, 1),
            keys(EDIT, 2),
            keys(EDIT, MORE),
            keys(EDIT, MORE),
            keys(EDIT, 2),
            keys(EDIT, 1),
            keys(EDIT, 0),
            keys(EDIT, 0)
        ],
        "a step has to skip the empty cells and stop at both ends"
    );
    assert_eq!(bench.haptics(), 6, "a step at an end ticked");
    bench.settle();
    assert_eq!(bench.sent(), []);
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn the_change_of_page_shows_for_a_profile_with_another_page_alone() {
    let mut bench = Bench::on_the_grid(single());
    for _ in 0..4 {
        bench.detent(true);
    }
    assert_eq!(bench.app.view(), keys(EDIT, 2));
    assert_eq!(bench.haptics(), 2);
    bench.tap_at(cell(5));
    assert_eq!(bench.app.view(), keys(EDIT, 2));
    bench.settle();
    assert_eq!(bench.sent(), []);
}

#[test]
fn the_boot_key_runs_the_action_of_the_highlighted_key_and_stays_on_the_grid() {
    let mut bench = Bench::on_the_grid(paged());
    bench.key(BOOT_KEY);
    bench.settle();
    assert_eq!(bench.sent(), [Report::Keyboard(undo()), KEYBOARD_RELEASE]);
    assert_eq!(bench.app.view(), keys(EDIT, 0));
    assert_eq!(bench.haptics(), 1, "a press has to tick once");
    bench.detent(true);
    bench.key(BOOT_KEY);
    bench.settle();
    assert_eq!(
        bench.sent()[2..],
        [consumer(ConsumerUsage::MUTE), CONSUMER_RELEASE]
    );
    assert_eq!(bench.app.view(), keys(EDIT, 1));
}

#[test]
fn a_tap_on_a_key_moves_the_highlight_there_and_runs_its_action() {
    let mut bench = Bench::on_the_grid(paged());
    bench.tap_at(cell(1));
    bench.settle();
    assert_eq!(bench.app.view(), keys(EDIT, 1));
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::MUTE), CONSUMER_RELEASE]
    );
    assert_eq!(bench.haptics(), 1);
    bench.tap_at(cell(1));
    bench.settle();
    assert_eq!(
        bench.sent().len(),
        4,
        "a tap on the highlighted key ran nothing"
    );
    assert_eq!(bench.haptics(), 2);
    assert_eq!(bench.layers(), []);
}

#[test]
fn a_tap_between_the_keys_or_on_an_empty_cell_does_nothing() {
    let mut bench = Bench::on_the_grid(paged());
    bench.tap_at(CENTER);
    bench.tap_at(cell(3));
    bench.tap_at(cell(4));
    bench.tap_at(Point { x: 233, y: 40 });
    bench.settle();
    assert_eq!(bench.effects, []);
    assert_eq!(bench.app.view(), keys(EDIT, 0));
}

#[test]
fn a_finger_on_a_key_changes_no_view_before_it_lifts() {
    let mut bench = Bench::on_the_grid(paged());
    bench.press(cell(1), 700_000);
    bench.settle();
    assert_eq!(bench.effects, [], "a finger on a key changed the view");
    bench.lift();
    bench.settle();
    assert_eq!(bench.app.view(), keys(EDIT, 1));
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::MUTE), CONSUMER_RELEASE]
    );
}

#[test]
fn the_key_more_opens_the_next_page_and_returns_from_the_last_one() {
    let mut bench = Bench::on_the_grid(paged());
    for _ in 0..3 {
        bench.detent(true);
    }
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), keys(SPARE, 0));
    bench.tap_at(cell(5));
    assert_eq!(bench.app.view(), keys(EDIT, 0));
    bench.tap_at(cell(5));
    bench.detent(true);
    bench.detent(true);
    assert_eq!(
        bench.app.view(),
        keys(SPARE, MORE),
        "a step has to pass the empty cells of a short page"
    );
    bench.settle();
    assert_eq!(bench.sent(), []);
    assert_eq!(
        bench.haptics(),
        3 + 3 + 2,
        "each change of page has to tick"
    );
}

#[test]
fn a_key_runs_the_presses_of_its_macro_in_order() {
    let mut bench = Bench::on_the_grid(paged());
    bench.tap_at(cell(5));
    bench.tap_at(cell(1));
    bench.settle();
    assert_eq!(
        bench.sent(),
        [
            Report::Keyboard(undo()),
            KEYBOARD_RELEASE,
            consumer(ConsumerUsage::PLAY_PAUSE),
            CONSUMER_RELEASE
        ]
    );
    assert_eq!(bench.app.view(), keys(SPARE, 1));
}

#[test]
fn a_key_that_changes_the_layer_leaves_the_grid_for_that_layer() {
    let mut bench = Bench::on_the_grid(paged());
    bench.tap_at(cell(2));
    assert_eq!(bench.app.view(), View::Layer(SCROLL));
    assert_eq!(bench.app.layer(), SCROLL);
    assert_eq!(bench.effects.last(), Some(&Logged::Layer(SCROLL)));

    let mut bench = Bench::on_the_grid(paged());
    bench.detent(true);
    bench.detent(true);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Layer(SCROLL));
}

#[test]
fn the_power_key_returns_from_the_grid_to_the_key_row() {
    let mut bench = Bench::on_the_grid(paged());
    bench.detent(true);
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), KEY_ROW);
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        keys(EDIT, 0),
        "the grid has to open at its first key each time"
    );
    bench.key(POWER_KEY);
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    bench.settle();
    assert_eq!(bench.sent(), []);
}

#[test]
fn the_grid_stays_without_input_and_through_a_link_change() {
    let mut bench = Bench::on_the_grid(paged());
    bench.detent(true);
    bench.tick(60_000_000);
    bench.dispatch(Event::LinkDown);
    bench.dispatch(Event::LinkUp);
    bench.settle();
    assert_eq!(bench.app.view(), keys(EDIT, 1));

    let mut quick = Bench::linked(Bench::offline_under(paged(), QUICK));
    quick.key(POWER_KEY);
    quick.key(BOOT_KEY);
    quick.tick(u64::from(TUNING.layer_return_us) + 1_000_000);
    assert_eq!(
        quick.app.layer(),
        QUICK,
        "a temporary layer returned under the grid"
    );
    assert_eq!(quick.app.view(), keys(EDIT, 0));
}

#[test]
fn a_tap_on_an_empty_cell_before_the_sixth_does_nothing() {
    let mut bench = Bench::on_the_grid(paged());
    bench.tap_at(cell(MORE.into()));
    assert_eq!(bench.app.view(), keys(SPARE, 0));
    bench.effects.clear();
    bench.tap_at(cell(3));
    assert_eq!(bench.effects, [], "the spare page holds two keys");
    assert_eq!(bench.app.view(), keys(SPARE, 0));
}

#[test]
fn a_grid_with_one_page_offers_no_change_of_page() {
    let mut bench = Bench::on_the_grid(single());
    bench.tap_at(cell(MORE.into()));
    assert_eq!(
        bench.effects,
        [],
        "a tap on the sixth cell of one page does nothing"
    );
    assert_eq!(bench.app.view(), keys(EDIT, 0));
    for _ in 0..5 {
        bench.detent(true);
    }
    assert_eq!(
        bench.app.view(),
        keys(EDIT, 2),
        "the highlight stops at the last key of the only page"
    );
}

#[test]
fn a_finger_path_on_the_grid_runs_no_key() {
    let mut bench = Bench::on_the_grid(paged());
    bench.path(Point { x: 233, y: 120 }, Point { x: 233, y: 340 });
    bench.path(Point { x: 233, y: 340 }, Point { x: 233, y: 120 });
    bench.path(
        cell(0),
        Point {
            x: cell(0).x,
            y: 340,
        },
    );
    bench.settle();
    assert_eq!(bench.effects, []);
    bench.swipe(-150);
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Keys
        },
        "a horizontal swipe leaves the grid as the power key does"
    );
}

#[test]
fn a_screen_that_the_profile_no_longer_holds_gives_way_to_one_that_it_holds() {
    let mut bench = Bench::on_the_grid(paged());
    bench.tap_at(cell(5));
    bench.detent(true);
    assert_eq!(bench.app.view(), keys(SPARE, 1));
    assert_eq!(
        bench.swap(shortened()),
        [Logged::Keys(SPARE, 0)],
        "a lost last key has to give way to the first key of its page"
    );
    assert_eq!(bench.app.view(), keys(SPARE, 0));

    let mut bench = Bench::on_the_grid(paged());
    bench.tap_at(cell(5));
    bench.detent(true);
    assert_eq!(bench.app.view(), keys(SPARE, 1));
    assert_eq!(
        bench.swap(single()),
        [Logged::Keys(EDIT, 0)],
        "a lost page has to give way to the first page"
    );
    assert_eq!(bench.app.view(), keys(EDIT, 0));
    assert_eq!(
        bench.swap(profile()),
        [Logged::System(SystemRow::Settings)],
        "a grid without a page has to give way to the system list"
    );
    assert_eq!(bench.app.view(), SETTINGS_ROW);

    let mut bench = Bench::linked(Bench::offline_under(paged(), VOLUME));
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), KEY_ROW);
    assert_eq!(
        bench.swap(profile()),
        [Logged::System(SystemRow::Settings)],
        "a lost row has to give way to the first row"
    );
    assert_eq!(bench.app.view(), SETTINGS_ROW);

    let mut bench = Bench::on_the_grid(paged());
    for _ in 0..3 {
        bench.detent(true);
    }
    assert_eq!(bench.app.view(), keys(EDIT, MORE));
    assert_eq!(
        bench.swap(single()),
        [Logged::Keys(EDIT, 0)],
        "a lost change of page has to give way to the first key"
    );
    assert_eq!(bench.app.view(), keys(EDIT, 0));

    let mut bench = Bench::linked(Bench::offline_under(profile(), VOLUME));
    bench.key(BOOT_KEY);
    bench.detent(true);
    assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
    assert_eq!(
        bench.swap(alone()),
        [Logged::Menu(HOME)],
        "a lost menu entry has to give way to the active layer"
    );
    assert_eq!(bench.app.view(), View::Menu { chosen: HOME });

    let mut bench = Bench::linked(Bench::offline_under(profile(), SCROLL));
    assert_eq!(
        bench.swap(alone()),
        [Logged::Layer(HOME)],
        "a lost layer has to give way to the home layer"
    );
    assert_eq!(bench.app.view(), View::Layer(HOME));
}

const SWITCH: u8 = 0;
const LONE: u8 = 1;

fn command_hold(moves: KeyCode) -> Action {
    Action::Hold(
        Hold::new(Modifiers::LEFT_GUI, KeyCode::TAB, moves)
            .unwrap_or_else(|| unreachable!("the test hold names a modifier")),
    )
}

fn holding() -> Profile {
    holding_with(Action::None)
}

fn holding_with(tap: Action) -> Profile {
    let switch = Layer::new(name("Switch"))
        .bind(Trigger::Tap, tap)
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        )
        .bind(
            Trigger::Counterclockwise,
            Action::Consumer(ConsumerUsage::VOLUME_DECREMENT),
        )
        .bind(Trigger::HeldClockwise, command_hold(KeyCode::TAB))
        .bind(
            Trigger::HeldCounterclockwise,
            command_hold(KeyCode::LEFT_ARROW),
        );
    let lone = Layer::new(name("Lone"))
        .bind(
            Trigger::Counterclockwise,
            Action::Consumer(ConsumerUsage::VOLUME_DECREMENT),
        )
        .bind(Trigger::HeldClockwise, command_hold(KeyCode::TAB));
    Profile::new(name("Holding"), &[switch, lone], &[], SWITCH)
        .unwrap_or_else(|fault| unreachable!("the holding profile is valid: {fault:?}"))
}

fn command(keys: &[KeyCode]) -> Report {
    Report::Keyboard(
        KeyboardReport::chord(Modifiers::LEFT_GUI, keys).unwrap_or(KeyboardReport::RELEASED),
    )
}

fn opened() -> [Report; 3] {
    [command(&[]), command(&[KeyCode::TAB]), command(&[])]
}

const AWAY_FROM_CENTER: Point = Point { x: 333, y: 233 };

impl Bench {
    fn in_a_hold(layer: u8) -> Self {
        Self::in_a_hold_under(holding(), layer)
    }

    fn in_a_hold_under(profile: Profile, layer: u8) -> Self {
        let mut bench = Self::linked(Self::offline_under(profile, layer));
        bench.press(CENTER, 100_000);
        bench.detent(true);
        bench.settle();
        assert_eq!(bench.sent(), opened());
        bench
    }
}

#[test]
fn the_first_step_under_a_resting_finger_opens_and_each_further_step_moves() {
    let mut bench = Bench::linked(Bench::offline_under(holding(), SWITCH));
    bench.press(CENTER, 100_000);
    bench.detent(true);
    bench.detent(true);
    bench.detent(false);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [
            command(&[]),
            command(&[KeyCode::TAB]),
            command(&[]),
            command(&[KeyCode::TAB]),
            command(&[]),
            command(&[KeyCode::LEFT_ARROW]),
            command(&[]),
        ]
    );
    bench.press(CENTER, 2_000_000);
    bench.settle();
    assert_eq!(bench.sent().len(), 7, "a finger that rests ended the hold");
    bench.lift();
    bench.settle();
    assert_eq!(bench.sent()[7..], [KEYBOARD_RELEASE]);
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(
        bench.sent().len(),
        8,
        "the end of a hold sent more than one release"
    );
    assert_eq!(bench.layers(), []);
    assert_eq!(bench.app.view(), View::Layer(SWITCH));
}

#[test]
fn a_second_hold_opens_again_after_the_release_of_the_first_one() {
    let mut bench = Bench::linked(Bench::offline_under(holding(), SWITCH));
    bench.press(CENTER, 100_000);
    bench.detent(false);
    bench.lift();
    bench.press(CENTER, 100_000);
    bench.detent(false);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [
            command(&[]),
            command(&[KeyCode::TAB]),
            KEYBOARD_RELEASE,
            command(&[]),
            command(&[KeyCode::TAB]),
            command(&[]),
        ],
        "the second hold has to open after the modifiers of the first one went up"
    );
}

#[test]
fn a_step_that_runs_another_binding_ends_the_hold_first() {
    let mut bench = Bench::in_a_hold(LONE);
    bench.detent(false);
    bench.settle();
    assert_eq!(
        bench.sent()[3..],
        [
            KEYBOARD_RELEASE,
            consumer(ConsumerUsage::VOLUME_DECREMENT),
            CONSUMER_RELEASE,
        ]
    );
    bench.detent(true);
    bench.settle();
    assert_eq!(
        bench.sent()[6..],
        opened(),
        "the step after another binding has to open again"
    );
}

#[test]
fn a_finger_that_moves_after_a_held_step_keeps_holding_the_knob() {
    let next_track = consumer(ConsumerUsage::SCAN_NEXT_TRACK);
    let mut bench = Bench::new();
    bench.press(CENTER, 100_000);
    bench.detent(true);
    bench.contact(Some(AWAY_FROM_CENTER));
    bench.detent(true);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [next_track, CONSUMER_RELEASE, next_track, CONSUMER_RELEASE],
        "a modifier contact that moved selected the plain binding"
    );
    bench.lift();
    bench.settle();
    assert_eq!(
        bench.sent().len(),
        4,
        "the lift of a modifier contact ran a binding"
    );

    let mut bench = Bench::new();
    bench.press(CENTER, 100_000);
    bench.contact(Some(AWAY_FROM_CENTER));
    bench.detent(true);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::VOLUME_INCREMENT), CONSUMER_RELEASE],
        "a finger that moved before any step held the knob"
    );

    let mut bench = Bench::in_a_hold(SWITCH);
    bench.contact(Some(AWAY_FROM_CENTER));
    bench.settle();
    assert_eq!(bench.sent().len(), 3, "a finger that moved ended the hold");
    bench.detent(false);
    bench.settle();
    assert_eq!(
        bench.sent()[3..],
        [command(&[KeyCode::LEFT_ARROW]), command(&[])]
    );
    bench.lift();
    bench.settle();
    assert_eq!(bench.sent()[5..], [KEYBOARD_RELEASE]);
}

#[test]
fn a_hold_ends_with_its_screen_its_layer_its_contact_and_its_link() {
    let mut bench = Bench::in_a_hold(SWITCH);
    bench.key(BOOT_KEY);
    bench.settle();
    assert_eq!(bench.sent()[3..], [KEYBOARD_RELEASE], "the ring menu");
    bench.lift();
    bench.settle();
    assert_eq!(
        bench.sent().len(),
        4,
        "the lift after an ended hold sent a report"
    );

    let mut bench = Bench::in_a_hold(SWITCH);
    bench.key(POWER_KEY);
    bench.settle();
    assert_eq!(bench.sent()[3..], [KEYBOARD_RELEASE], "the system list");

    let mut bench = Bench::in_a_hold(LONE);
    assert_eq!(
        bench.swap(alone()),
        [Logged::Layer(HOME), Logged::Send(KEYBOARD_RELEASE)],
        "a profile that drops the layer"
    );

    let mut bench = Bench::in_a_hold(SWITCH);
    bench.lose_contact();
    bench.settle();
    assert_eq!(bench.sent()[3..], [KEYBOARD_RELEASE], "a lost contact");

    let mut bench = Bench::in_a_hold_under(holding_with(Action::Assistant(EventType::Tap)), SWITCH);
    bench.dispatch(Event::LinkDown);
    assert_eq!(
        bench.app.view(),
        View::Layer(SWITCH),
        "the step has to reach the binding of the layer"
    );
    bench.detent(true);
    bench.tick(100_000);
    assert_eq!(bench.sent().len(), 3, "a report left without a link");
    bench.dispatch(Event::LinkUp);
    bench.settle();
    assert_eq!(bench.sent()[3..], LINK_UP_RELEASES, "a lost link");
    bench.detent(false);
    bench.settle();
    assert_eq!(
        bench.sent()[6..],
        opened(),
        "a step under the same finger has to open again after the link came back"
    );
}

#[test]
fn a_step_whose_opening_stroke_finds_no_room_opens_again() {
    let mut bench = Bench::linked(Bench::offline_under(holding(), SWITCH));
    for step in 0..2 * ReportPump::SLOTS {
        bench.detent(step % 2 == 0);
    }
    bench.press(CENTER, 100_000);
    bench.detent(true);
    bench.settle();
    assert!(
        bench
            .sent()
            .iter()
            .all(|report| report.id() == ReportId::Consumer),
        "a stroke of a hold that found no room sent a report"
    );
    bench.detent(false);
    bench.settle();
    let sent = bench.sent();
    assert_eq!(
        sent[sent.len() - 3..],
        opened(),
        "the step after a dropped opening has to open"
    );
}

#[derive(Default)]
struct Host {
    down: Modifiers,
    pressed: Option<Report>,
    holds: u32,
}

impl Host {
    fn take(&mut self, report: Report) {
        if let Some(press) = self.pressed.take() {
            assert_eq!(report.id(), press.id(), "a press lost its release");
            match report {
                Report::Keyboard(after) => {
                    assert_eq!(after.keys().count(), 0, "a key stayed down");
                    self.down = after.modifiers();
                }
                Report::Consumer(_) | Report::Pointer(_) => assert!(report.is_released()),
            }
            return;
        }
        match report {
            Report::Keyboard(alone) if alone.keys().count() == 0 => {
                if alone.modifiers() != Modifiers::NONE {
                    assert_eq!(
                        self.down,
                        Modifiers::NONE,
                        "a hold began without the release of the earlier one"
                    );
                    self.holds += 1;
                }
                self.down = alone.modifiers();
            }
            Report::Keyboard(press) => {
                if self.down != Modifiers::NONE {
                    assert_eq!(
                        press.modifiers(),
                        self.down,
                        "another keyboard stroke left under the modifiers of a hold"
                    );
                }
                self.pressed = Some(report);
            }
            Report::Consumer(_) | Report::Pointer(_) if report.is_released() => {}
            Report::Consumer(_) | Report::Pointer(_) => {
                assert_eq!(
                    self.down,
                    Modifiers::NONE,
                    "a stroke of another kind left under the modifiers of a hold"
                );
                self.pressed = Some(report);
            }
        }
    }
}

#[test]
fn any_input_order_leaves_no_modifier_down_at_the_host_without_a_finger() {
    let mut bench = Bench::linked(Bench::offline_under(holding(), SWITCH));
    let mut host = Host::default();
    let mut seen = bench.effects.len();
    let mut state = 0x5EED_1234_u32;
    let mut online = true;
    let mut finger = false;
    let mut checks = 0;
    for _ in 0..12_000 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        match (state >> 24) % 17 {
            0..=2 => bench.detent(true),
            3 | 4 => bench.detent(false),
            5 | 6 => {
                bench.press(CENTER, 60_000);
                finger = true;
            }
            7 => {
                bench.contact(Some(AWAY_FROM_CENTER));
                finger = true;
            }
            8 | 9 => {
                bench.lift();
                finger = false;
            }
            10 => {
                bench.lose_contact();
                finger = false;
            }
            11 => bench.key(BOOT_KEY),
            12 => bench.key(POWER_KEY),
            13 if online => {
                online = false;
                bench.dispatch(Event::LinkDown);
            }
            14 if !online => {
                online = true;
                bench.dispatch(Event::LinkUp);
            }
            15 => bench.tick(100_000),
            _ => {
                bench.dispatch(Event::Sent);
            }
        }
        if online && !finger && (state >> 16).is_multiple_of(4) {
            bench.settle();
        }
        for effect in &bench.effects[seen..] {
            if let Logged::Send(report) = effect {
                assert!(online, "a report left without a link");
                host.take(*report);
            }
        }
        seen = bench.effects.len();
        if !online {
            host = Host {
                holds: host.holds,
                ..Host::default()
            };
        } else if !finger && !bench.in_flight {
            assert_eq!(host.pressed, None);
            assert_eq!(
                host.down,
                Modifiers::NONE,
                "a modifier stayed down at the host without a finger"
            );
            checks += 1;
        }
    }
    assert!(host.holds > 50, "{}", host.holds);
    assert!(checks > 300, "{checks}");
}

#[test]
fn any_input_order_with_a_host_dial_leaves_no_modifier_down_under_the_dial_and_tells_only_its_dial()
{
    let mut bench = Bench::linked(Bench::offline_under(holding(), SWITCH));
    let mut host = Host::default();
    let mut seen = bench.effects.len();
    let mut state = 0xD1A1_0517_u32;
    let (mut told, mut under) = (0, 0);
    for _ in 0..10_000 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let before = bench.app.view();
        let pick = (state >> 24) % 16;
        let value = i16::try_from((state >> 8) % 140).unwrap_or(0) - 20;
        match pick {
            0..=2 => bench.detent(true),
            3 | 4 => bench.detent(false),
            5 | 6 => bench.press(CENTER, 60_000),
            7 | 8 => bench.lift(),
            9 => bench.key(BOOT_KEY),
            10 => bench.key(POWER_KEY),
            11 => {
                bench.dispatch(Event::DialOpened(lamp(value.clamp(0, 100))));
            }
            12 => {
                bench.dispatch(Event::DialSet(value));
            }
            13 => {
                bench.dispatch(Event::DialClosed);
            }
            14 => {
                bench.dispatch(Event::HostLeft);
            }
            _ => bench.tick(100_000),
        }
        for effect in &bench.effects[seen..] {
            if let Logged::Send(report) = effect {
                host.take(*report);
            }
            if matches!(effect, Logged::DialEvent(_) | Logged::DialClosed) {
                assert!(
                    matches!(before, View::Dial(_)),
                    "the host heard of a dial under {before:?} after input {pick}"
                );
                told += 1;
            }
        }
        if matches!(bench.app.view(), View::Dial(_)) {
            bench.settle();
            for effect in &bench.effects[seen..] {
                if let Logged::Send(report) = effect {
                    host.take(*report);
                }
            }
            assert_eq!(
                host.down,
                Modifiers::NONE,
                "a modifier stayed down at the host under the dial after input {pick}"
            );
            under += 1;
        }
        seen = bench.effects.len();
    }
    assert!(told > 300, "{told}");
    assert!(under > 500, "{under}");
    assert!(host.holds > 20, "{}", host.holds);
}

fn place(layer: u8) -> Point {
    match layout::ring(3).get(usize::from(layer)).copied().flatten() {
        Some(Target::Disc { center, .. }) => center,
        Some(Target::Box { .. }) | None => unreachable!("the ring holds a disc for each layer"),
    }
}

const BETWEEN_PLACES: Point = Point { x: 376, y: 151 };

#[test]
fn the_boot_key_opens_the_menu_at_the_active_layer() {
    let mut bench = Bench::in_layer(SCROLL);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
    assert_eq!(bench.effects, [Logged::Menu(SCROLL)]);
    assert_eq!(bench.app.layer(), SCROLL);
}

#[test]
fn a_knob_step_in_the_menu_moves_the_highlight_and_sends_nothing() {
    let mut bench = Bench::new();
    bench.key(BOOT_KEY);
    for (clockwise, chosen) in [
        (true, SCROLL),
        (true, QUICK),
        (true, VOLUME),
        (false, QUICK),
    ] {
        bench.detent(clockwise);
        assert_eq!(bench.app.view(), View::Menu { chosen });
    }
    bench.settle();
    assert_eq!(bench.sent(), []);
    assert_eq!(bench.app.layer(), VOLUME);
    assert_eq!(bench.haptics(), 4);
    assert_eq!(bench.layers(), []);
}

#[test]
fn the_boot_key_chooses_the_highlighted_layer() {
    let mut bench = Bench::new();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.detent(true);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Layer(QUICK));
    assert_eq!(bench.layers(), [QUICK]);
    bench.detent(true);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::VOLUME_DECREMENT), CONSUMER_RELEASE]
    );
}

#[test]
fn the_power_key_closes_the_menu_and_keeps_the_layer() {
    let mut bench = Bench::new();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    assert_eq!(
        bench.effects.last(),
        Some(&Logged::Layer(VOLUME)),
        "the view has to return to the layer"
    );
}

#[test]
fn a_tap_on_a_ring_entry_chooses_that_entry() {
    for layer in [VOLUME, SCROLL, QUICK] {
        let mut bench = Bench::new();
        bench.key(BOOT_KEY);
        bench.tap_at(place(layer));
        assert_eq!(bench.app.view(), View::Layer(layer), "{layer}");
    }
}

#[test]
fn a_tap_on_the_middle_chooses_the_highlighted_layer() {
    let mut bench = Bench::new();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tap();
    assert_eq!(bench.app.view(), View::Layer(SCROLL));
    bench.settle();
    assert_eq!(bench.sent(), []);
}

#[test]
fn a_tap_between_the_ring_entries_chooses_nothing() {
    let mut bench = Bench::new();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tap_at(BETWEEN_PLACES);
    assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn a_long_press_opens_the_menu_and_its_lift_chooses_nothing() {
    for point in [place(QUICK), CENTER] {
        let mut bench = Bench::in_layer(SCROLL);
        bench.press(point, 600_000);
        assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
        bench.lift();
        bench.tick(400_000);
        assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
        assert_eq!(bench.app.layer(), SCROLL);
    }
}

#[test]
fn a_tap_that_waits_when_the_menu_opens_runs_on_its_layer_and_chooses_nothing() {
    let mut bench = Bench::new();
    bench.tap();
    bench.key(BOOT_KEY);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::MUTE), CONSUMER_RELEASE]
    );
    assert_eq!(bench.app.view(), View::Menu { chosen: VOLUME });
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(bench.app.view(), View::Menu { chosen: VOLUME });
    assert_eq!(bench.sent().len(), 2);
}

#[test]
fn a_finger_that_rests_when_the_menu_opens_chooses_nothing_when_it_lifts() {
    let mut bench = Bench::new();
    bench.press(place(QUICK), 100_000);
    bench.key(BOOT_KEY);
    bench.lift();
    bench.tick(400_000);
    assert_eq!(bench.app.view(), View::Menu { chosen: VOLUME });
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn a_finger_that_rests_when_the_menu_closes_runs_no_binding_when_it_lifts() {
    for key in [POWER_KEY, BOOT_KEY] {
        let mut bench = Bench::new();
        bench.key(BOOT_KEY);
        bench.press(BETWEEN_PLACES, 100_000);
        bench.key(key);
        bench.lift();
        bench.tick(400_000);
        bench.settle();
        assert_eq!(bench.sent(), [], "{key:?}");
        assert_eq!(bench.app.view(), View::Layer(VOLUME), "{key:?}");
    }
}

#[test]
fn a_layer_change_after_a_settled_tap_starts_from_the_layer_of_that_tap() {
    let mut bench = Bench::linked(Bench::offline_under(chained(), 0));
    bench.tap();
    bench.detent(true);
    assert_eq!(bench.app.layer(), 2);
    assert_eq!(bench.layers(), [2]);
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(bench.app.layer(), 2);
    assert_eq!(bench.sent(), []);
}

#[test]
fn the_menu_opens_on_the_layer_that_a_settled_tap_entered() {
    let mut bench = Bench::linked(Bench::offline_under(chained(), 0));
    bench.tap();
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.layer(), 1);
    assert_eq!(bench.app.view(), View::Menu { chosen: 1 });
    assert_eq!(bench.effects, [Logged::Menu(1)]);
}

#[test]
fn a_finger_that_rests_on_a_ring_entry_chooses_it_when_it_lifts() {
    let mut bench = Bench::new();
    bench.key(BOOT_KEY);
    bench.press(place(SCROLL), 700_000);
    assert_eq!(bench.app.view(), View::Menu { chosen: VOLUME });
    bench.lift();
    assert_eq!(bench.app.view(), View::Layer(SCROLL));

    bench.key(BOOT_KEY);
    bench.press(CENTER, 100_000);
    bench.tick(700_000);
    assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
    bench.lift();
    assert_eq!(bench.app.view(), View::Layer(SCROLL));
    assert_eq!(bench.sent(), []);
}

#[test]
fn a_tap_that_waits_when_a_step_changes_the_layer_runs_on_its_own_layer() {
    let mut bench = Bench::linked(Bench::offline_under(waiting(), AWAY));
    bench.tap();
    bench.detent(false);
    bench.settle();
    assert_eq!(bench.app.layer(), HOME);
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::MUTE), CONSUMER_RELEASE]
    );
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(bench.sent().len(), 2);
}

#[test]
fn a_tap_that_waits_at_the_end_of_the_quiet_period_keeps_its_temporary_layer() {
    let mut bench = Bench::linked(Bench::offline_under(waiting(), AWAY));
    bench.tick(u64::from(TUNING.layer_return_us) - 150_000);
    bench.tap();
    bench.tick(100_000);
    assert_eq!(bench.app.layer(), AWAY);
    bench.tick(300_000);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::MUTE), CONSUMER_RELEASE]
    );
    bench.tick(u64::from(TUNING.layer_return_us) - 300_000);
    assert_eq!(bench.app.layer(), AWAY);
    bench.tick(400_000);
    assert_eq!(bench.app.layer(), HOME);
    assert_eq!(bench.sent().len(), 2);
}

#[test]
fn a_tap_that_waits_past_a_short_quiet_period_keeps_its_temporary_layer() {
    let brief = Tuning {
        layer_return_us: 200_000,
        ..TUNING
    };
    let mut bench = Bench::linked(Bench::offline_with(brief, waiting(), AWAY));
    bench.tap();
    bench.tick(250_000);
    assert_eq!(bench.app.layer(), AWAY);
    bench.tap();
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::PLAY_PAUSE), CONSUMER_RELEASE]
    );
    assert_eq!(bench.app.layer(), AWAY);
    bench.tick(300_000);
    assert_eq!(bench.app.layer(), HOME);
}

#[test]
fn a_double_tap_across_the_end_of_the_quiet_period_runs_on_its_temporary_layer() {
    let mut bench = Bench::linked(Bench::offline_under(waiting(), AWAY));
    bench.tick(u64::from(TUNING.layer_return_us) - 150_000);
    bench.tap();
    bench.tick(100_000);
    bench.tap();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(bench.app.layer(), AWAY);
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::PLAY_PAUSE), CONSUMER_RELEASE]
    );
}

#[test]
fn a_finger_on_the_panel_at_the_end_of_the_quiet_period_keeps_its_temporary_layer() {
    let mut bench = Bench::in_layer(QUICK);
    bench.tick(u64::from(TUNING.layer_return_us) - 50_000);
    bench.press(CENTER, 100_000);
    assert_eq!(bench.app.layer(), QUICK);
    bench.lift();
    bench.settle();
    assert_eq!(bench.app.layer(), QUICK);
    assert_eq!(bench.sent().first(), Some(&Report::Keyboard(undo())));
    bench.tick(u64::from(TUNING.layer_return_us) - 100_000);
    assert_eq!(bench.app.layer(), QUICK);
    bench.tick(200_000);
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn a_finger_that_completes_no_gesture_still_restarts_the_quiet_period() {
    let mut bench = Bench::in_layer(QUICK);
    bench.tick(u64::from(TUNING.layer_return_us) - 50_000);
    bench.press(CENTER, 30_000);
    bench.press(Point { x: 273, y: 233 }, 100_000);
    bench.lift();
    bench.settle();
    assert_eq!(bench.sent(), []);
    bench.tick(u64::from(TUNING.layer_return_us) - 100_000);
    assert_eq!(bench.app.layer(), QUICK);
    bench.tick(200_000);
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn a_contact_off_the_panel_keeps_no_temporary_layer() {
    let mut bench = Bench::in_layer(QUICK);
    bench.tick(u64::from(TUNING.layer_return_us) - 50_000);
    bench.press(Point { x: 5, y: 5 }, 100_000);
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn a_tap_that_waits_when_the_profile_loses_its_layer_runs_nothing() {
    let mut bench = Bench::linked(Bench::offline_under(waiting(), AWAY));
    bench.tap();
    bench.profile = alone();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(bench.app.layer(), HOME);
    assert_eq!(bench.sent(), []);
}

#[test]
fn a_layer_action_that_keeps_the_layer_leaves_a_waiting_tap_waiting() {
    let mut bench = Bench::linked(Bench::offline_under(waiting(), AWAY));
    bench.tap();
    bench.detent(true);
    bench.tick(50_000);
    bench.tap();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(bench.app.layer(), AWAY);
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::PLAY_PAUSE), CONSUMER_RELEASE]
    );
}

#[test]
fn a_resting_finger_holds_the_knob_on_each_layer_that_its_steps_enter() {
    let mut bench = Bench::linked(Bench::offline_under(waiting(), HOME));
    bench.press(CENTER, 50_000);
    bench.detent(true);
    bench.detent(true);
    bench.lift();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(bench.layers(), [AWAY, HOME]);
    assert_eq!(bench.sent(), []);
}

#[test]
fn a_finger_that_rests_through_the_menu_holds_the_knob_on_the_layer_after_it() {
    for key in [POWER_KEY, BOOT_KEY] {
        let mut bench = Bench::new();
        bench.press(BETWEEN_PLACES, 100_000);
        bench.key(BOOT_KEY);
        bench.key(key);
        bench.detent(true);
        bench.settle();
        bench.lift();
        bench.tick(1_000_000);
        bench.settle();
        assert_eq!(
            bench.sent(),
            [consumer(ConsumerUsage::SCAN_NEXT_TRACK), CONSUMER_RELEASE],
            "{key:?}"
        );
    }
}

#[test]
fn the_menu_keeps_a_temporary_layer_and_its_quiet_period_restarts_after_the_menu() {
    let mut bench = Bench::in_layer(QUICK);
    bench.key(BOOT_KEY);
    bench.tick(u64::from(TUNING.layer_return_us) + 1_000_000);
    assert_eq!(bench.app.view(), View::Menu { chosen: QUICK });
    assert_eq!(bench.app.layer(), QUICK);
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), View::Layer(QUICK));
    bench.tick(u64::from(TUNING.layer_return_us) - 200_000);
    assert_eq!(bench.app.layer(), QUICK);
    bench.tick(400_000);
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn the_menu_stays_open_without_input_and_through_a_link_change() {
    let mut bench = Bench::new();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tick(60_000_000);
    assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
    bench.dispatch(Event::LinkDown);
    bench.dispatch(Event::LinkUp);
    bench.settle();
    assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn a_finger_in_the_menu_runs_no_binding_of_the_layer() {
    let mut bench = Bench::new();
    bench.key(BOOT_KEY);
    bench.swipe(-100);
    assert_eq!(
        bench.app.view(),
        View::Layer(VOLUME),
        "a horizontal swipe leaves the menu as the power key does and changes no layer"
    );
    bench.key(BOOT_KEY);
    bench.path(Point { x: 233, y: 120 }, Point { x: 233, y: 340 });
    assert_eq!(bench.app.view(), View::Menu { chosen: VOLUME });
    bench.press(BETWEEN_PLACES, 100_000);
    bench.detent(true);
    bench.lift();
    bench.settle();
    assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
    assert_eq!(bench.sent(), []);
    assert_eq!(bench.app.layer(), VOLUME);
}

#[test]
fn both_side_keys_of_one_sample_open_and_close_the_menu_and_name_no_view() {
    let mut bench = Bench::new();
    bench.key(BOTH_KEYS);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    assert_eq!(bench.effects, []);
}

#[test]
fn quick_steps_in_one_direction_send_two_and_four_times_the_strokes() {
    let mut bench = Bench::rapid(RAPID);
    assert_eq!(bench.strokes_after(195_000, true), 1);
    assert_eq!(bench.strokes_after(195_000, true), 1);
    assert_eq!(bench.strokes_after(55_000, true), 2);
    assert_eq!(bench.strokes_after(15_000, true), 4);
    assert_eq!(bench.strokes_after(7_500, true), 4);
    assert_eq!(bench.strokes_after(195_000, true), 1);
}

#[test]
fn each_acceleration_limit_counts_a_step_at_the_limit_as_the_slower_one() {
    let (fast, fastest) = (
        u64::from(TUNING.acceleration.fast_us),
        u64::from(TUNING.acceleration.fastest_us),
    );
    for (open_us, strokes) in [
        (fast - 5_000, 1),
        (fast - 5_000 - KNOB_PERIOD, 2),
        (fastest - 5_000, 2),
        (fastest - 5_000 - KNOB_PERIOD, 4),
    ] {
        let mut bench = Bench::rapid(RAPID);
        bench.strokes_after(195_000, true);
        assert_eq!(bench.strokes_after(open_us, true), strokes, "{open_us}");
    }
}

#[test]
fn an_event_at_the_instant_of_the_next_sample_keeps_the_knob_quick() {
    let mut bench = Bench::rapid(RAPID);
    bench.strokes_after(195_000, true);
    assert_eq!(bench.strokes_after(15_000, true), 4);
    bench.dispatch(Event::Tick(Micros(bench.at)));
    assert_eq!(
        bench.strokes_after(15_000, true),
        4,
        "a sample at the instant of the tick moves no time backward"
    );
}

#[test]
fn a_turn_back_starts_slow_and_gathers_speed_again() {
    let mut bench = Bench::rapid(RAPID);
    bench.strokes_after(195_000, true);
    assert_eq!(bench.strokes_after(15_000, true), 4);
    assert_eq!(bench.strokes_after(15_000, false), 1);
    assert_eq!(bench.strokes_after(15_000, false), 4);
    assert_eq!(bench.strokes_after(15_000, true), 1);
}

#[test]
fn a_layer_without_acceleration_keeps_its_strokes_at_any_spacing() {
    let mut bench = Bench::rapid(STEADY);
    for open_us in [195_000, 55_000, 15_000, 7_500] {
        assert_eq!(bench.strokes_after(open_us, true), 1, "{open_us}");
    }
    let mut bench = Bench::in_layer(SCROLL);
    for open_us in [195_000, 55_000, 15_000, 7_500] {
        assert_eq!(bench.strokes_after(open_us, true), 3, "{open_us}");
    }
}

#[test]
fn one_step_sends_at_most_the_longest_run_at_any_spacing_and_loses_no_stroke() {
    let longest = usize::from(TUNING.longest_run);
    let mut bench = Bench::rapid(BURST);
    let mut open_us = 7_500;
    while open_us < 300_000 {
        assert_eq!(bench.strokes_after(open_us, true), longest, "{open_us}");
        open_us += 7_500;
    }
    assert_eq!(bench.app.dropped(), 0);
    let mut bench = Bench::rapid(RAPID);
    let mut open_us = 7_500;
    while open_us < 300_000 {
        assert!(bench.strokes_after(open_us, true) <= 4, "{open_us}");
        open_us += 7_500;
    }
}

#[test]
fn a_host_that_takes_no_report_bounds_the_strokes_that_wait_at_one_run() {
    let mut bench = Bench::rapid(RAPID);
    bench.strokes_after(195_000, true);
    for _ in 0..4 {
        bench.knob(false, false, 15_000);
        bench.knob(true, false, 5_000);
    }
    assert_eq!(bench.app.dropped(), 7);
    let before = bench.sent().len();
    bench.settle();
    let presses = (bench.sent().len() - before) / 2;
    assert_eq!(presses, usize::from(TUNING.longest_run));
}

#[test]
fn a_macro_keeps_the_strokes_of_its_layer_at_any_spacing() {
    let mut bench = Bench::rapid(CHAIN);
    for open_us in [195_000, 55_000, 15_000, 7_500] {
        assert_eq!(bench.strokes_after(open_us, true), 2, "{open_us}");
    }
    assert_eq!(bench.app.dropped(), 0);
}

#[test]
fn a_backward_timestamp_between_two_steps_counts_as_a_slow_step() {
    let mut bench = Bench::rapid(RAPID);
    bench.strokes_after(195_000, true);
    assert_eq!(bench.strokes_after(15_000, true), 4);
    bench.knob(false, false, 7_500);
    bench.at -= 2_000_000;
    assert_eq!(bench.strokes_after(7_500, true), 1);
    assert_eq!(bench.strokes_after(15_000, true), 4);
    bench.knob(false, false, 15_000);
    bench.at -= 2_000_000;
    assert_eq!(bench.strokes_after(0, true), 1);
    bench.knob(false, false, 15_000);
    bench.at += 2_000_000;
    assert_eq!(bench.strokes_after(0, true), 1);
}

#[test]
fn the_app_names_the_view_of_its_layer_after_each_change() {
    let mut bench = Bench::new();
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    bench.swipe(-100);
    assert_eq!(bench.app.view(), View::Layer(SCROLL));
    bench.swipe(100);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    assert_eq!(bench.layers(), [SCROLL, VOLUME]);
}

#[test]
fn a_layer_change_wraps_and_switches_the_bindings() {
    let mut bench = Bench::new();
    bench.swipe(-100);
    assert_eq!(bench.app.layer(), SCROLL);
    bench.swipe(-100);
    bench.swipe(-100);
    assert_eq!(bench.layers(), [SCROLL, QUICK, VOLUME]);
    bench.swipe(100);
    assert_eq!(bench.layers(), [SCROLL, QUICK, VOLUME, QUICK]);
    assert_eq!(bench.app.layer(), QUICK);
    bench.detent(true);
    bench.settle();
    assert_eq!(
        bench.sent(),
        [consumer(ConsumerUsage::VOLUME_DECREMENT), CONSUMER_RELEASE]
    );
}

#[test]
fn a_long_press_opens_the_menu_after_its_rest_and_not_before() {
    let mut bench = Bench::new();
    bench.press(CENTER, 490_000);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    bench.press(CENTER, 100_000);
    assert_eq!(bench.app.view(), View::Menu { chosen: VOLUME });
    assert_eq!(bench.effects, [Logged::Menu(VOLUME)]);
    assert_eq!(bench.sent(), []);
}

#[test]
fn a_temporary_layer_returns_home_after_its_quiet_period() {
    let mut bench = Bench::in_layer(QUICK);
    bench.tick(4_900_000);
    assert_eq!(bench.layers(), []);
    bench.tick(200_000);
    assert_eq!(bench.layers(), [VOLUME]);
    assert_eq!(bench.app.layer(), VOLUME);
    bench.tick(10_000_000);
    assert_eq!(bench.layers(), [VOLUME]);
}

#[test]
fn input_restarts_the_quiet_period_of_a_temporary_layer() {
    let mut bench = Bench::in_layer(QUICK);
    bench.tick(4_000_000);
    bench.detent(true);
    bench.tick(4_000_000);
    assert_eq!(bench.layers(), []);
    bench.tick(1_100_000);
    assert_eq!(bench.layers(), [VOLUME]);
}

#[test]
fn a_lasting_layer_stays_without_input() {
    let mut bench = Bench::in_layer(SCROLL);
    bench.tick(20_000_000);
    assert_eq!(bench.layers(), []);
    assert_eq!(bench.app.layer(), SCROLL);
}

#[test]
fn a_tap_runs_the_presses_of_its_macro_in_order() {
    let mut bench = Bench::in_layer(QUICK);
    bench.tap();
    bench.settle();
    assert_eq!(
        bench.sent(),
        [
            Report::Keyboard(undo()),
            KEYBOARD_RELEASE,
            consumer(ConsumerUsage::PLAY_PAUSE),
            CONSUMER_RELEASE
        ]
    );
}

#[test]
fn a_held_side_key_counts_as_one_press() {
    let mut bench = Bench::new();
    bench.keys(BOOT_KEY, 2_000_000);
    bench.keys(NO_KEY, 30_000);
    assert_eq!(bench.effects, [Logged::Menu(VOLUME)]);
    bench.key(BOOT_KEY);
    assert_eq!(bench.effects, [Logged::Menu(VOLUME), Logged::Layer(VOLUME)]);
    bench.settle();
    assert_eq!(bench.sent(), []);
}

#[test]
fn a_bouncing_side_key_runs_nothing() {
    let mut bench = Bench::new();
    for _ in 0..40 {
        bench.keys(BOOT_KEY, u64::from(TUNING.keys.hold_us));
        bench.keys(NO_KEY, KEY_PERIOD);
    }
    bench.settle();
    assert_eq!(bench.sent(), []);
}

#[test]
fn one_transition_names_the_view_that_it_ends_in_once() {
    let mut bench = Bench::new();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.effects.clear();
    bench.key(BOTH_KEYS);
    assert_eq!(bench.app.layer(), SCROLL);
    assert_eq!(bench.effects, [Logged::System(SystemRow::Settings)]);
}

#[test]
fn key_samples_pass_the_time_that_returns_a_temporary_layer() {
    let mut bench = Bench::in_layer(QUICK);
    bench.keys(NO_KEY, u64::from(TUNING.layer_return_us) - 2 * KEY_PERIOD);
    assert_eq!(bench.app.layer(), QUICK);
    bench.keys(NO_KEY, 4 * KEY_PERIOD);
    assert_eq!(bench.app.layer(), VOLUME);
    assert_eq!(bench.layers(), [VOLUME]);
}

#[test]
fn a_layer_that_the_profile_lacks_gives_way_to_the_home_layer() {
    let mut bench = Bench::in_layer(7);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    assert_eq!(bench.app.layer(), VOLUME);
    bench.detent(true);
    bench.settle();
    assert_eq!(
        bench.sent().first(),
        Some(&consumer(ConsumerUsage::VOLUME_INCREMENT))
    );
}

#[test]
fn any_input_order_keeps_one_report_in_flight_and_pairs_every_press() {
    let mut bench = Bench::offline_under(paged(), VOLUME);
    bench.dispatch(Event::LinkUp);
    let mut state = 0x9E37_79B9_u32;
    let mut online = true;
    let mut session = bench.sent();
    let mut sessions = Vec::new();
    for _ in 0..13_000 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let seen = bench.effects.len();
        match (state >> 24) % 17 {
            0 | 1 => bench.detent(true),
            2 => bench.detent(false),
            3 => bench.tap(),
            4 => bench.swipe(-100),
            5 => bench.tick(100_000),
            6 => {
                bench.key(BOOT_KEY);
            }
            7 if online => {
                online = false;
                bench.dispatch(Event::LinkDown);
                sessions.push(std::mem::take(&mut session));
            }
            8 if !online => {
                online = true;
                bench.dispatch(Event::LinkUp);
            }
            9 => {
                bench.press(CENTER, 30_000);
                bench.lose_contact();
            }
            10 => {
                bench.key(POWER_KEY);
            }
            11 => bench.tap_at(cell(0)),
            12 => bench.tap_at(cell(1)),
            13 => bench.tap_at(cell(5)),
            _ => {
                bench.dispatch(Event::Sent);
            }
        }
        for effect in &bench.effects[seen..] {
            if let Logged::Send(report) = effect {
                assert!(online, "a report left without a link");
                session.push(*report);
            }
        }
    }
    if online {
        let seen = bench.effects.len();
        bench.settle();
        for effect in &bench.effects[seen..] {
            if let Logged::Send(report) = effect {
                session.push(*report);
            }
        }
    }
    sessions.push(session);
    assert!(sessions.len() > 10, "{}", sessions.len());
    let mut pairs = 0;
    for reports in &sessions {
        let lead = reports
            .iter()
            .zip(LINK_UP_RELEASES)
            .take_while(|(report, release)| **report == *release)
            .count();
        assert!(
            lead == LINK_UP_RELEASES.len() || lead == reports.len(),
            "a stroke left before the releases of a new link: {reports:?}"
        );
        for pair in reports[lead..].chunks(2) {
            if let [press, release] = pair {
                assert!(!press.is_released());
                assert_eq!(*release, Report::released(press.id()));
                pairs += 1;
            }
        }
    }
    assert!(pairs > 100, "{pairs}");
    let grids = bench
        .effects
        .iter()
        .filter(|effect| matches!(effect, Logged::Keys(_, _)))
        .count();
    assert!(grids > 100, "the inputs showed the grid {grids} times");
}

impl Bench {
    fn select(&mut self, profile: Profile) -> Vec<Logged> {
        self.profile = profile;
        let seen = self.effects.len();
        self.dispatch(Event::Selected);
        self.settle();
        self.effects.get(seen..).unwrap_or(&[]).to_vec()
    }
}

const SELECTION_RELEASES: [Logged; 3] = [
    Logged::Send(KEYBOARD_RELEASE),
    Logged::Send(CONSUMER_RELEASE),
    Logged::Send(POINTER_RELEASE),
];

#[test]
fn a_selection_lets_go_of_every_key_and_takes_the_home_of_the_new_profile() {
    let mut bench = Bench::in_a_hold(LONE);
    assert_eq!(
        bench.select(profile()),
        [[Logged::Layer(VOLUME)].as_slice(), &SELECTION_RELEASES].concat(),
        "a hold under a finger"
    );
    assert_eq!(bench.app.view(), View::Layer(VOLUME));

    let mut bench = Bench::in_layer(SCROLL);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Menu { chosen: SCROLL });
    assert_eq!(
        bench.select(profile()),
        [[Logged::Layer(VOLUME)].as_slice(), &SELECTION_RELEASES].concat(),
        "the ring menu"
    );

    let mut bench = Bench::in_layer(VOLUME);
    assert_eq!(
        bench.select(profile()),
        SELECTION_RELEASES,
        "a selection of the shown profile at its home"
    );
}

#[test]
fn a_selection_waits_for_the_report_in_flight_and_the_link() {
    let mut bench = Bench::new();
    bench.knob(true, false, 5_000);
    assert!(bench.in_flight, "the press of the step is in flight");
    bench.profile = profile();
    bench.dispatch(Event::Selected);
    bench.settle();
    assert_eq!(
        bench.sent()[1..],
        LINK_UP_RELEASES,
        "the releases follow the press that was in flight"
    );

    let mut bench = Bench::new();
    bench.dispatch(Event::LinkDown);
    assert_eq!(
        bench.select(profile()),
        [],
        "no report leaves without a link"
    );
    bench.dispatch(Event::LinkUp);
    bench.settle();
    assert_eq!(bench.sent(), LINK_UP_RELEASES, "the link releases once");
}

#[test]
fn a_selection_leaves_a_preview_the_grid_and_a_layer_that_the_new_profile_lacks() {
    let mut bench = Bench::new();
    bench.open_display();
    bench.key(BOOT_KEY);
    bench.detent(true);
    assert_eq!(bench.app.view(), values(Setting::Brightness, 3));
    bench.select(profile());
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    assert_eq!(
        bench.applied.last(),
        Some(&BASE),
        "the kept brightness returns"
    );

    let mut bench = Bench::on_the_grid(paged());
    bench.select(profile());
    assert_eq!(bench.app.view(), View::Layer(VOLUME), "the key grid");

    let mut bench = Bench::in_layer(QUICK);
    bench.select(alone());
    assert_eq!(
        bench.app.view(),
        View::Layer(HOME),
        "a layer past the new profile"
    );
}

#[test]
fn a_tap_that_waits_for_a_second_tap_fires_nothing_after_a_selection() {
    let mut bench = Bench::in_layer(VOLUME);
    bench.tap();
    bench.select(profile());
    let sent = bench.sent().len();
    bench.tick(2_000_000);
    bench.settle();
    assert_eq!(
        bench.sent().len(),
        sent,
        "a tap of the earlier profile fired"
    );
}

fn hosting() -> Profile {
    let layer = Layer::new(name("Host")).bind(Trigger::Tap, Action::Host(7));
    Profile::new(name("Hosting"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the hosting profile is valid: {fault:?}"))
}

#[test]
fn a_host_action_asks_the_host_once_without_a_report() {
    {
        let mut bench = Bench::linked(Bench::offline_under(hosting(), 0));
        bench.tap();
        bench.tick(1_000_000);
        bench.settle();
        let asked: Vec<Logged> = bench
            .effects
            .iter()
            .copied()
            .filter(|effect| matches!(effect, Logged::Host(_)))
            .collect();
        assert_eq!(asked, [Logged::Host(7)]);
        assert_eq!(bench.sent(), []);
    }
}

fn switching() -> Profile {
    let layer = Layer::new(name("Switch"))
        .bind(Trigger::Tap, Action::Profile(ProfileChange::Next))
        .bind(Trigger::SwipeLeft, Action::Profile(ProfileChange::Previous))
        .bind(Trigger::SwipeRight, Action::Profile(ProfileChange::To(3)));
    Profile::new(name("Switching"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the switching profile is valid: {fault:?}"))
}

#[test]
fn a_profile_action_asks_for_its_change_once_without_a_report() {
    {
        let mut bench = Bench::linked(Bench::offline_under(switching(), 0));
        bench.tap();
        bench.tick(1_000_000);
        bench.settle();
        assert_eq!(bench.selections, [ProfileChange::Next]);
        assert_eq!(bench.sent(), []);
    }
}

fn assisting() -> Profile {
    let layer = Layer::new(name("Lights"))
        .bind(Trigger::Clockwise, Action::Assistant(EventType::Clockwise))
        .bind(
            Trigger::Counterclockwise,
            Action::Assistant(EventType::Counterclockwise),
        )
        .bind(Trigger::Tap, Action::Assistant(EventType::Tap));
    Profile::new(name("Assisting"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the assisting profile is valid: {fault:?}"))
}

fn published(bench: &Bench) -> Vec<EventType> {
    bench
        .effects
        .iter()
        .filter_map(|effect| {
            if let Logged::Assistant(event) = effect {
                Some(*event)
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn an_assistant_action_publishes_each_detent_and_tap_once_without_a_report() {
    let mut bench = Bench::linked(Bench::offline_under(assisting(), 0));
    bench.detent(true);
    bench.detent(true);
    bench.detent(false);
    bench.tap();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(
        published(&bench),
        [
            EventType::Clockwise,
            EventType::Clockwise,
            EventType::Counterclockwise,
            EventType::Tap
        ]
    );
    assert_eq!(bench.sent(), [], "no report leaves for the dial");
    assert_eq!(
        bench.ticks.len(),
        3,
        "each detent ticks the motor once, and the tap ticks nothing"
    );
}

#[test]
fn a_fast_turn_publishes_one_event_for_each_detent() {
    let layer = Layer::new(name("Fast"))
        .with_feel(KnobFeel::PLAIN.accelerated())
        .bind(Trigger::Clockwise, Action::Assistant(EventType::Clockwise));
    let profile = Profile::new(name("Fast"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the fast profile is valid: {fault:?}"));
    let mut bench = Bench::linked(Bench::offline_under(profile, 0));
    bench.strokes_after(195_000, true);
    for _ in 0..5 {
        bench.strokes_after(15_000, true);
    }
    assert_eq!(
        published(&bench),
        [EventType::Clockwise; 6],
        "the acceleration of strokes leaves the events alone"
    );
}

const SECOND_US: u64 = 1_000_000;

impl Bench {
    fn open_tool(&mut self, tool: Tool) {
        self.key(POWER_KEY);
        let steps = SystemRows::of(&self.profile, self.app.radios(), ReportHost::Present)
            .position(SystemRow::Tools)
            .unwrap_or(0);
        for _ in 0..steps {
            self.detent(true);
        }
        assert_eq!(
            self.app.view(),
            View::System {
                chosen: SystemRow::Tools
            },
            "the steps reach the tools row"
        );
        self.key(BOOT_KEY);
        let listed = if ToolRow::ALL.contains(&ToolRow::Tool(tool)) {
            ToolRow::Tool(tool)
        } else {
            ToolRow::Timers
        };
        let steps = ToolRow::ALL
            .iter()
            .position(|row| *row == listed)
            .unwrap_or(0);
        for _ in 0..steps {
            self.detent(true);
        }
        assert_eq!(self.app.view(), View::Tools { chosen: listed });
        self.key(BOOT_KEY);
        if listed == ToolRow::Timers {
            let steps = Tool::TIMERS
                .iter()
                .position(|timer| *timer == tool)
                .unwrap_or(0);
            for _ in 0..steps {
                self.detent(true);
            }
            assert_eq!(self.app.view(), View::Timers { chosen: tool });
            self.key(BOOT_KEY);
        }
    }

    fn leave_tool(&mut self, tool: Tool) {
        let lists = if ToolRow::ALL.contains(&ToolRow::Tool(tool)) {
            3
        } else {
            4
        };
        for _ in 0..lists {
            self.key(POWER_KEY);
        }
    }

    fn readout(&self) -> Option<Readout> {
        match self.app.view() {
            View::Tool(readout) => Some(readout),
            View::Layer(_)
            | View::Menu { .. }
            | View::System { .. }
            | View::Display { .. }
            | View::Values { .. }
            | View::Keys { .. }
            | View::Tools { .. }
            | View::Timers { .. }
            | View::Dial(_)
            | View::Battery
            | View::Settings { .. }
            | View::Device { .. }
            | View::Wireless { .. }
            | View::Bluetooth { .. }
            | View::Diagnostics { .. }
            | View::Sheet(_) => None,
        }
    }

    fn signals(&self) -> usize {
        self.effects
            .iter()
            .filter(|effect| matches!(effect, Logged::Signal))
            .count()
    }

    fn jump(&mut self, micros: u64) {
        self.at += micros;
        self.dispatch(Event::Tick(Micros(self.at)));
    }
}

fn list_holding(tool: Tool) -> View {
    if ToolRow::ALL.contains(&ToolRow::Tool(tool)) {
        View::Tools {
            chosen: ToolRow::Tool(tool),
        }
    } else {
        View::Timers { chosen: tool }
    }
}

#[test]
fn the_tools_row_opens_the_tool_list_and_the_timers_row_opens_the_timers_list_and_the_power_key_returns()
 {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    let steps = SystemRows::of(&bench.profile, Radios::NONE, ReportHost::Present)
        .position(SystemRow::Tools)
        .unwrap_or(0);
    for _ in 0..steps {
        bench.detent(true);
    }
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Tool(Tool::Clock)
        },
        "the tool list opens on the clock"
    );
    bench.detent(true);
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Timers
        },
        "the timers row follows the clock"
    );
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        View::Timers {
            chosen: Tool::Countdown
        },
        "the timers list opens on the countdown"
    );
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.readout(),
        Some(Readout::Countdown {
            left_s: 300,
            set_s: 300,
            running: false,
            done: false
        })
    );
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        View::Timers {
            chosen: Tool::Countdown
        }
    );
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Timers
        }
    );
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Tools
        }
    );
}

#[test]
fn the_gauges_row_opens_the_gauges_sheet_which_takes_no_step_no_key_and_no_tap() {
    let mut bench = Bench::new();
    bench.dispatch(Event::Holdings(HELD));
    bench.open_tool(Tool::Clock);
    bench.key(POWER_KEY);
    for _ in 0..ToolRow::ALL.len() {
        bench.detent(true);
    }
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Gauges
        },
        "the gauges row ends the tool list"
    );
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Gauges));
    let haptics = bench.haptics();
    bench.detent(true);
    bench.detent(false);
    bench.key(BOOT_KEY);
    bench.tap();
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Gauges));
    assert_eq!(bench.haptics(), haptics, "the sheet ticks nothing");
    assert_eq!(bench.sent(), [], "the sheet sends nothing");
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Gauges
        },
        "the power key returns to the gauges row"
    );
}

#[test]
fn a_countdown_that_ends_on_another_screen_signals_once_and_takes_the_view_until_an_input() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Countdown);
    for _ in 0..4 {
        bench.detent(false);
    }
    assert_eq!(
        bench.readout(),
        Some(Readout::Countdown {
            left_s: 60,
            set_s: 60,
            running: false,
            done: false
        }),
        "a step sets a paused countdown in minutes"
    );
    bench.key(BOOT_KEY);
    bench.leave_tool(Tool::Countdown);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    bench.tick(61 * SECOND_US);
    assert_eq!(bench.signals(), 1);
    assert_eq!(
        bench.app.view(),
        View::Tool(Readout::Countdown {
            left_s: 0,
            set_s: 60,
            running: false,
            done: true
        }),
        "the end takes the view"
    );
    bench.tick(5 * SECOND_US);
    assert_eq!(bench.signals(), 1, "the signal comes once");
    let haptics = bench.haptics();
    bench.detent(true);
    assert_eq!(
        bench.app.view(),
        View::Layer(VOLUME),
        "an input returns to the screen under the end"
    );
    bench.settle();
    assert_eq!(
        bench.sent(),
        [],
        "the input that ends the showing does nothing else"
    );
    assert_eq!(bench.haptics(), haptics);
}

#[test]
fn a_knob_step_resets_a_paused_stopwatch_and_skips_a_paused_phase() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Stopwatch);
    bench.key(BOOT_KEY);
    bench.tick(3 * SECOND_US);
    bench.key(BOOT_KEY);
    assert!(matches!(
        bench.readout(),
        Some(Readout::Stopwatch {
            elapsed_s: 3,
            running: false
        })
    ));
    bench.detent(true);
    assert_eq!(
        bench.readout(),
        Some(Readout::Stopwatch {
            elapsed_s: 0,
            running: false
        })
    );
    bench.key(POWER_KEY);
    bench.detent(true);
    bench.key(BOOT_KEY);
    assert!(matches!(
        bench.readout(),
        Some(Readout::Focus {
            phase: Phase::Work,
            left_s: 1500,
            running: false,
            ..
        })
    ));
    bench.detent(true);
    assert!(matches!(
        bench.readout(),
        Some(Readout::Focus {
            phase: Phase::Rest,
            left_s: 300,
            works: 1,
            ..
        })
    ));
}

#[test]
fn a_host_time_sets_the_clock() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Clock);
    assert_eq!(bench.readout(), Some(Readout::Clock(None)));
    bench.dispatch(Event::Time {
        seconds: 1_794_832_496,
        offset_minutes: 540,
        at: Micros(bench.at),
    });
    assert!(matches!(
        bench.readout(),
        Some(Readout::Clock(Some(TimeOfDay {
            hour: 21,
            minute: 34,
            ..
        })))
    ));
}

#[test]
fn a_network_time_keeps_the_offset_of_the_earlier_time_and_names_itself_for_the_real_time_clock() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Clock);
    bench.dispatch(Event::Time {
        seconds: 1_794_832_496,
        offset_minutes: 540,
        at: Micros(bench.at),
    });
    assert!(
        bench.clocks.is_empty(),
        "a host time writes the clock itself"
    );
    let at = Micros(bench.at);
    bench.dispatch(Event::NetworkTime {
        seconds: 1_794_836_096,
        at,
    });
    assert!(
        matches!(
            bench.readout(),
            Some(Readout::Clock(Some(TimeOfDay {
                hour: 22,
                minute: 34,
                ..
            })))
        ),
        "an hour later in the offset of Japan, not {:?}",
        bench.readout()
    );
    assert_eq!(
        bench.clocks,
        [WallTime {
            seconds: 1_794_836_096,
            offset_minutes: 540,
            at
        }]
    );
}

#[test]
fn a_network_time_without_an_earlier_offset_shows_universal_time() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Clock);
    let at = Micros(bench.at);
    bench.dispatch(Event::NetworkTime {
        seconds: 1_794_832_496,
        at,
    });
    assert!(
        matches!(
            bench.readout(),
            Some(Readout::Clock(Some(TimeOfDay {
                hour: 12,
                minute: 34,
                ..
            })))
        ),
        "12:34 in universal time, not {:?}",
        bench.readout()
    );
    assert_eq!(
        bench.clocks,
        [WallTime {
            seconds: 1_794_832_496,
            offset_minutes: 0,
            at
        }]
    );
}

#[test]
fn a_countdown_that_ends_on_its_view_shows_its_end_until_an_input_that_does_nothing_else() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Countdown);
    for _ in 0..4 {
        bench.detent(false);
    }
    bench.key(BOOT_KEY);
    bench.tick(61 * SECOND_US);
    let ended = |set_s| {
        Some(Readout::Countdown {
            left_s: 0,
            set_s,
            running: false,
            done: true,
        })
    };
    let shown = |set_s| {
        Some(Readout::Countdown {
            left_s: 0,
            set_s,
            running: false,
            done: false,
        })
    };
    assert_eq!(bench.readout(), ended(60));
    assert_eq!(bench.signals(), 1);
    bench.detent(true);
    assert_eq!(bench.readout(), shown(60), "a step ends the showing alone");
    bench.detent(true);
    assert_eq!(
        bench.readout(),
        Some(Readout::Countdown {
            left_s: 120,
            set_s: 120,
            running: false,
            done: false
        }),
        "the next step sets the paused countdown"
    );
    bench.key(BOOT_KEY);
    bench.jump(121 * SECOND_US);
    assert_eq!(bench.readout(), ended(120));
    assert_eq!(bench.signals(), 2);
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.readout(),
        shown(120),
        "the boot key ends the showing alone"
    );
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.readout(),
        Some(Readout::Countdown {
            left_s: 120,
            set_s: 120,
            running: true,
            done: false
        }),
        "the next boot key starts the countdown again from its set time"
    );
}

#[test]
fn a_selection_keeps_the_end_and_its_dismissal_shows_the_home_layer() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Countdown);
    for _ in 0..4 {
        bench.detent(false);
    }
    bench.key(BOOT_KEY);
    bench.jump(61 * SECOND_US);
    bench.dispatch(Event::Selected);
    assert!(matches!(
        bench.readout(),
        Some(Readout::Countdown { done: true, .. })
    ));
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
}

#[test]
fn a_focus_phase_that_ends_takes_the_view_and_waits_for_a_start() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Focus);
    bench.key(BOOT_KEY);
    bench.leave_tool(Tool::Focus);
    bench.jump(25 * 60 * SECOND_US);
    assert_eq!(bench.signals(), 1);
    assert_eq!(
        bench.app.view(),
        View::Tool(Readout::Focus {
            phase: Phase::Rest,
            left_s: 300,
            works: 1,
            running: false,
            done: true
        })
    );
}

#[test]
fn the_boot_key_pauses_a_running_countdown_and_a_running_focus_cycle() {
    for tool in [Tool::Countdown, Tool::Focus] {
        let mut bench = Bench::new();
        bench.open_tool(tool);
        bench.key(BOOT_KEY);
        bench.jump(10 * SECOND_US);
        bench.key(BOOT_KEY);
        let paused = bench.readout();
        assert!(
            matches!(
                paused,
                Some(
                    Readout::Countdown {
                        left_s: 290,
                        running: false,
                        ..
                    } | Readout::Focus {
                        left_s: 1490,
                        running: false,
                        ..
                    }
                )
            ),
            "{tool:?} {paused:?}"
        );
        bench.jump(10 * SECOND_US);
        assert_eq!(bench.readout(), paused, "{tool:?}");
    }
}

#[test]
fn the_clock_takes_no_key_and_no_step() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Clock);
    let haptics = bench.haptics();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.detent(false);
    assert_eq!(bench.readout(), Some(Readout::Clock(None)));
    assert_eq!(
        bench.haptics(),
        haptics,
        "a step that changes nothing ticks nothing"
    );
}

#[test]
fn a_step_on_a_running_tool_changes_nothing_and_ticks_nothing() {
    for tool in [Tool::Countdown, Tool::Stopwatch, Tool::Focus] {
        let mut bench = Bench::new();
        bench.open_tool(tool);
        bench.key(BOOT_KEY);
        let haptics = bench.haptics();
        let running = bench.readout();
        bench.detent(true);
        bench.detent(false);
        assert_eq!(bench.readout(), running, "{tool:?}");
        assert_eq!(bench.haptics(), haptics, "{tool:?}");
    }
}

#[test]
fn a_countdown_holds_between_one_and_ninety_nine_minutes() {
    let minutes = |bench: &Bench| match bench.readout() {
        Some(Readout::Countdown { left_s, .. }) => left_s / 60,
        _ => 0,
    };
    let mut bench = Bench::new();
    bench.open_tool(Tool::Countdown);
    for _ in 0..4 {
        bench.detent(false);
    }
    assert_eq!(minutes(&bench), 1);
    let haptics = bench.haptics();
    bench.detent(false);
    assert_eq!(minutes(&bench), 1);
    assert_eq!(
        bench.haptics(),
        haptics,
        "a step at the shortest time ticks nothing"
    );
    for _ in 0..98 {
        bench.detent(true);
    }
    assert_eq!(minutes(&bench), 99);
    let haptics = bench.haptics();
    bench.detent(true);
    assert_eq!(minutes(&bench), 99);
    assert_eq!(
        bench.haptics(),
        haptics,
        "a step at the longest time ticks nothing"
    );
}

#[test]
fn a_knob_step_on_the_tool_list_and_on_the_timers_list_stops_at_both_ends() {
    let mut bench = Bench::new();
    bench.dispatch(Event::Holdings(HELD));
    bench.open_tool(Tool::Clock);
    bench.key(POWER_KEY);
    let haptics = bench.haptics();
    bench.detent(false);
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Tool(Tool::Clock)
        }
    );
    for _ in 0..ToolRow::ALL.len() {
        bench.detent(true);
    }
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Gauges
        }
    );
    assert_eq!(
        bench.haptics(),
        haptics + ToolRow::ALL.len() - 1,
        "a step at an end ticks nothing"
    );
    let mut timers = Bench::new();
    timers.open_tool(Tool::Countdown);
    timers.key(POWER_KEY);
    let haptics = timers.haptics();
    timers.detent(false);
    for _ in 0..Tool::TIMERS.len() {
        timers.detent(true);
    }
    assert_eq!(
        timers.app.view(),
        View::Timers {
            chosen: Tool::Focus
        }
    );
    assert_eq!(
        timers.haptics(),
        haptics + Tool::TIMERS.len() - 1,
        "a step at an end of the timers list ticks nothing"
    );
}

#[test]
fn a_tap_on_the_tool_list_moves_its_highlight_and_opens_the_chosen_row() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Clock);
    bench.key(POWER_KEY);
    bench.tap_at(row(2));
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Timers
        }
    );
    bench.tap_at(row(1));
    assert_eq!(
        bench.app.view(),
        View::Timers {
            chosen: Tool::Countdown
        }
    );
    bench.tap_at(row(2));
    bench.tap_at(row(1));
    assert!(matches!(
        bench.app.view(),
        View::Tool(Readout::Stopwatch { .. })
    ));
}

#[test]
fn a_tap_ends_the_showing_of_an_end() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Countdown);
    for _ in 0..4 {
        bench.detent(false);
    }
    bench.key(BOOT_KEY);
    bench.tick(61 * SECOND_US);
    assert!(matches!(
        bench.readout(),
        Some(Readout::Countdown { done: true, .. })
    ));
    bench.tap_at(Point { x: 233, y: 233 });
    assert!(matches!(
        bench.readout(),
        Some(Readout::Countdown { done: false, .. })
    ));
}

#[test]
fn a_running_stopwatch_names_each_new_second_once() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Stopwatch);
    bench.key(BOOT_KEY);
    bench.effects.clear();
    bench.tick(3 * SECOND_US);
    let named: Vec<u32> = bench
        .effects
        .iter()
        .filter_map(|effect| {
            if let Logged::Tool(Readout::Stopwatch { elapsed_s, .. }) = effect {
                Some(*elapsed_s)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(named, [1, 2, 3]);
}

const DIM_US: u64 = 30 * SECOND_US;
const OFF_US: u64 = 120 * SECOND_US;

impl Bench {
    fn lights(&self) -> Vec<Light> {
        self.effects
            .iter()
            .filter_map(|effect| {
                if let Logged::Light(light) = effect {
                    Some(*light)
                } else {
                    None
                }
            })
            .collect()
    }

    fn quiet(dim_after_s: u16, sleep_after_s: u16) -> Self {
        let settings = Percent::new(60).and_then(|brightness| {
            Settings::new(
                brightness,
                dim_after_s,
                sleep_after_s,
                Haptics::Medium,
                KeyboardLayout::Us,
                Rotation::Upright,
            )
        });
        assert!(settings.is_some(), "{dim_after_s} {sleep_after_s}");
        let settings = settings.unwrap_or(BASE);
        Self::linked(Self::offline_set(TUNING, profile(), VOLUME, settings))
    }
}

#[test]
fn the_panel_dims_after_the_time_to_dim_and_turns_off_after_the_time_to_turn_off() {
    assert_eq!((BASE.dim_after_s(), BASE.sleep_after_s()), (30, 120));
    let mut bench = Bench::new();
    assert_eq!(bench.app.light(), Light::Full);
    bench.jump(DIM_US - SECOND_US);
    assert_eq!(bench.app.light(), Light::Full);
    bench.jump(SECOND_US);
    assert_eq!(bench.app.light(), Light::Dim);
    bench.jump(OFF_US - DIM_US - SECOND_US);
    assert_eq!(bench.app.light(), Light::Dim);
    bench.jump(SECOND_US);
    assert_eq!(bench.app.light(), Light::Off);
    assert_eq!(bench.lights(), [Light::Dim, Light::Off]);
}

#[test]
fn a_zero_time_never_dims_or_never_turns_off() {
    let day_us = 24 * 60 * 60 * SECOND_US;
    let mut never_dims = Bench::quiet(0, 60);
    never_dims.jump(59 * SECOND_US);
    assert_eq!(never_dims.app.light(), Light::Full);
    never_dims.jump(SECOND_US);
    assert_eq!(never_dims.app.light(), Light::Off);
    let mut never_sleeps = Bench::quiet(30, 0);
    never_sleeps.jump(day_us);
    assert_eq!(never_sleeps.app.light(), Light::Dim);
    let mut never = Bench::quiet(0, 0);
    never.jump(day_us);
    assert_eq!(never.app.light(), Light::Full);
    assert_eq!(never.lights(), []);
}

#[test]
fn an_input_on_a_dim_panel_lights_it_and_acts_as_usual() {
    let mut plain = Bench::new();
    plain.detent(true);
    plain.settle();
    let mut dim = Bench::new();
    dim.jump(DIM_US);
    assert_eq!(dim.app.light(), Light::Dim);
    dim.detent(true);
    dim.settle();
    assert_eq!(dim.app.light(), Light::Full);
    assert_eq!(dim.sent(), plain.sent());
    assert!(!dim.sent().is_empty());
}

#[test]
fn the_input_that_wakes_a_dark_panel_does_nothing_else() {
    for input in ["step", "boot", "power", "tap"] {
        let mut bench = Bench::new();
        bench.jump(OFF_US);
        assert_eq!(bench.app.light(), Light::Off);
        let haptics = bench.haptics();
        match input {
            "step" => bench.detent(true),
            "boot" => bench.key(BOOT_KEY),
            "power" => bench.key(POWER_KEY),
            _ => bench.tap_at(CENTER),
        }
        bench.tick(500_000);
        bench.settle();
        assert_eq!(bench.app.light(), Light::Full, "{input}");
        assert_eq!(bench.app.view(), View::Layer(VOLUME), "{input}");
        assert_eq!(bench.sent(), [], "{input}");
        assert_eq!(bench.haptics(), haptics, "{input}");
    }
}

#[test]
fn a_finger_that_wakes_a_dark_panel_does_nothing_until_it_lifts() {
    let mut bench = Bench::new();
    bench.jump(OFF_US);
    bench.press(CENTER, 800_000);
    assert_eq!(bench.app.light(), Light::Full);
    assert_eq!(
        bench.app.view(),
        View::Layer(VOLUME),
        "the waking finger opens no menu"
    );
    bench.lift();
    bench.tick(500_000);
    bench.settle();
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    assert_eq!(bench.sent(), [], "the waking finger taps nothing");
    bench.tap_at(CENTER);
    bench.tick(500_000);
    bench.settle();
    assert!(!bench.sent().is_empty(), "the next tap mutes");
}

#[test]
fn an_end_lights_a_dark_panel() {
    let mut bench = Bench::quiet(5, 10);
    bench.open_tool(Tool::Countdown);
    for _ in 0..4 {
        bench.detent(false);
    }
    bench.key(BOOT_KEY);
    bench.jump(11 * SECOND_US);
    assert_eq!(bench.app.light(), Light::Off);
    bench.jump(50 * SECOND_US);
    assert_eq!(bench.app.light(), Light::Full);
    assert!(matches!(
        bench.app.view(),
        View::Tool(Readout::Countdown { done: true, .. })
    ));
}

#[test]
fn a_host_message_changes_no_light() {
    let mut bench = Bench::new();
    bench.jump(OFF_US);
    for event in [
        Event::Selected,
        Event::Time {
            seconds: 1_794_832_496,
            offset_minutes: 540,
            at: Micros(bench.at),
        },
        Event::LinkDown,
        Event::LinkUp,
    ] {
        bench.dispatch(event);
        assert_eq!(bench.app.light(), Light::Off, "{event:?}");
    }
    let mut dim = Bench::new();
    dim.jump(DIM_US);
    dim.dispatch(Event::Selected);
    assert_eq!(dim.app.light(), Light::Dim);
}

#[test]
fn the_dim_light_takes_a_quarter_of_the_kept_brightness() {
    let at = |percent| {
        Percent::new(percent)
            .and_then(|brightness| {
                Settings::new(
                    brightness,
                    30,
                    120,
                    Haptics::Medium,
                    KeyboardLayout::Us,
                    Rotation::Upright,
                )
            })
            .unwrap_or(BASE)
    };
    let shown = |light: Light, percent| light.brightness(at(percent)).map(Percent::value);
    assert_eq!(shown(Light::Full, 60), Some(60));
    assert_eq!(shown(Light::Dim, 60), Some(15));
    assert_eq!(shown(Light::Dim, 20), Some(5));
    assert_eq!(
        shown(Light::Dim, 3),
        Some(1),
        "a dim light lights at least one percent"
    );
    assert_eq!(shown(Light::Off, 60), None);
}

const fn display(chosen: Setting) -> View {
    View::Display { chosen }
}

#[test]
fn the_display_row_opens_the_display_list_which_stops_at_both_ends_and_returns() {
    let mut bench = Bench::new();
    bench.open_settings();
    assert_eq!(bench.app.view(), DISPLAY_ROW);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), display(Setting::Brightness));
    let haptics = bench.haptics();
    let mut seen = Vec::new();
    for clockwise in [true, true, true, true, false] {
        bench.detent(clockwise);
        seen.push(bench.app.view());
    }
    assert_eq!(
        seen,
        [
            display(Setting::DimAfter),
            display(Setting::SleepAfter),
            display(Setting::Rotation),
            display(Setting::Rotation),
            display(Setting::SleepAfter)
        ]
    );
    assert_eq!(
        bench.haptics(),
        haptics + 4,
        "a step at an end ticks nothing"
    );
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        DISPLAY_ROW,
        "the display list returns to the settings list"
    );
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), SETTINGS_ROW);
}

#[test]
fn a_quiet_time_opens_on_its_kept_value_and_returns_to_the_display_list() {
    let mut bench = Bench::new();
    bench.open_display();
    bench.detent(true);
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        View::Values {
            setting: Setting::DimAfter,
            chosen: 3
        }
    );
    bench.detent(true);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), display(Setting::DimAfter));
    assert_eq!(bench.kept.last().map(|kept| kept.dim_after_s()), Some(45));
    bench.detent(true);
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        View::Values {
            setting: Setting::SleepAfter,
            chosen: 2
        }
    );
    bench.detent(false);
    assert_eq!(
        bench.app.settings().sleep_after_s(),
        120,
        "a quiet time takes no preview"
    );
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), display(Setting::SleepAfter));
    assert_eq!(bench.app.settings().sleep_after_s(), 120);
}

#[test]
fn a_tap_on_the_display_list_moves_its_highlight_and_opens_the_chosen_setting() {
    let mut bench = Bench::new();
    bench.open_display();
    bench.tap_at(row(2));
    assert_eq!(bench.app.view(), display(Setting::DimAfter));
    bench.tap_at(row(1));
    assert_eq!(
        bench.app.view(),
        View::Values {
            setting: Setting::DimAfter,
            chosen: 3
        }
    );
}

#[test]
fn the_vibration_stays_on_the_settings_list_and_its_values_return_there() {
    let mut bench = Bench::new();
    bench.open_settings();
    bench.detent(true);
    assert_eq!(bench.app.view(), system(Setting::Haptics));
    bench.key(BOOT_KEY);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), system(Setting::Haptics));
}

#[test]
fn a_time_counts_from_the_instant_that_it_names() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Clock);
    bench.at += 5 * SECOND_US;
    bench.dispatch(Event::Time {
        seconds: 1_794_832_496,
        offset_minutes: 540,
        at: Micros(bench.at),
    });
    assert_eq!(
        bench.readout(),
        Some(Readout::Clock(Some(TimeOfDay {
            hour: 21,
            minute: 34,
            second: 56
        }))),
        "a time that arrives after a quiet while shows the second that it names"
    );
    bench.jump(2 * SECOND_US);
    assert_eq!(
        bench.readout(),
        Some(Readout::Clock(Some(TimeOfDay {
            hour: 21,
            minute: 34,
            second: 58
        })))
    );
}

#[test]
fn the_battery_row_opens_the_battery_view_which_takes_no_key_no_step_and_no_tap() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    for _ in 0..2 {
        bench.detent(true);
    }
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Device
        }
    );
    bench.key(BOOT_KEY);
    let battery_row = View::Device {
        chosen: DeviceRow::Battery,
    };
    assert_eq!(bench.app.view(), battery_row);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Battery);
    let haptics = bench.haptics();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tap_at(CENTER);
    assert_eq!(bench.app.view(), View::Battery);
    assert_eq!(
        bench.haptics(),
        haptics,
        "a step that changes nothing ticks nothing"
    );
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), battery_row);
    bench.tap_at(row(1));
    assert_eq!(
        bench.app.view(),
        View::Battery,
        "a tap on the chosen row opens the view"
    );
}

impl Bench {
    fn motion(&mut self) -> Vec<Logged> {
        let at = Micros(self.at);
        self.dispatch(Event::Motion(at))
    }
}

#[test]
fn a_motion_lights_a_dark_panel_and_does_nothing_else() {
    let mut bench = Bench::new();
    bench.jump(OFF_US);
    assert_eq!(bench.app.light(), Light::Off);
    assert_eq!(
        bench.motion(),
        [Logged::Light(Light::Full)],
        "a motion ticks nothing, sends nothing, and names no view"
    );
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
}

#[test]
fn the_first_input_after_a_motion_wake_only_wakes_the_panel_and_the_second_acts() {
    for input in ["step", "boot", "power", "tap"] {
        let mut bench = Bench::new();
        bench.jump(OFF_US);
        bench.motion();
        let haptics = bench.haptics();
        let give = |bench: &mut Bench| {
            match input {
                "step" => bench.detent(true),
                "boot" => bench.key(BOOT_KEY),
                "power" => bench.key(POWER_KEY),
                _ => bench.tap_at(CENTER),
            }
            bench.tick(500_000);
            bench.settle();
        };
        give(&mut bench);
        assert_eq!(bench.app.view(), View::Layer(VOLUME), "{input}");
        assert_eq!(bench.sent(), [], "{input}");
        assert_eq!(bench.haptics(), haptics, "{input}");
        give(&mut bench);
        assert!(
            bench.app.view() != View::Layer(VOLUME) || !bench.sent().is_empty(),
            "the second {input} acts"
        );
    }
}

#[test]
fn a_motion_on_a_lit_panel_restarts_the_time_to_dim_and_the_next_step_acts() {
    let mut bench = Bench::new();
    bench.jump(DIM_US - SECOND_US);
    assert_eq!(bench.motion(), [], "a lit panel stays lit");
    bench.jump(DIM_US - SECOND_US);
    assert_eq!(bench.app.light(), Light::Full);
    bench.jump(SECOND_US);
    assert_eq!(bench.app.light(), Light::Dim);
    let mut lit = Bench::new();
    lit.motion();
    lit.detent(true);
    lit.settle();
    assert!(!lit.sent().is_empty());
}

#[test]
fn a_panel_that_dims_after_a_motion_wake_takes_the_next_input_as_usual() {
    let mut bench = Bench::new();
    bench.jump(OFF_US);
    bench.motion();
    bench.jump(DIM_US);
    assert_eq!(bench.app.light(), Light::Dim);
    bench.detent(true);
    bench.settle();
    assert!(!bench.sent().is_empty());
}

#[test]
fn a_motion_ends_no_end() {
    let mut bench = Bench::quiet(5, 10);
    bench.open_tool(Tool::Countdown);
    for _ in 0..4 {
        bench.detent(false);
    }
    bench.key(BOOT_KEY);
    bench.jump(61 * SECOND_US);
    let ended = |bench: &Bench| {
        matches!(
            bench.app.view(),
            View::Tool(Readout::Countdown { done: true, .. })
        )
    };
    assert!(ended(&bench));
    bench.motion();
    assert!(ended(&bench), "the end still shows after a motion");
}

#[test]
fn an_end_after_a_motion_wake_ends_with_one_input() {
    for input in ["step", "boot", "power", "tap"] {
        let mut bench = Bench::quiet(5, 10);
        bench.open_tool(Tool::Countdown);
        for _ in 0..4 {
            bench.detent(false);
        }
        bench.key(BOOT_KEY);
        bench.key(POWER_KEY);
        bench.jump(56 * SECOND_US);
        assert_eq!(bench.app.light(), Light::Off, "{input}");
        bench.motion();
        bench.jump(5 * SECOND_US);
        assert!(
            matches!(
                bench.app.view(),
                View::Tool(Readout::Countdown { done: true, .. })
            ),
            "the countdown of a minute ends while the motion keeps the panel lit before the {input}"
        );
        let sent = bench.sent().len();
        match input {
            "step" => bench.detent(true),
            "boot" => bench.key(BOOT_KEY),
            "power" => bench.key(POWER_KEY),
            _ => bench.tap_at(CENTER),
        }
        bench.tick(500_000);
        assert_eq!(
            bench.app.view(),
            list_holding(Tool::Countdown),
            "one {input} ends the showing and does nothing else"
        );
        assert_eq!(bench.sent().len(), sent, "{input}");
    }
}

#[test]
fn the_frame_takes_the_next_offset_once_a_minute_and_nothing_else() {
    let mut bench = Bench::quiet(0, 0);
    assert_eq!(bench.app.shift(), Shift::MIDDLE);
    let before = bench.effects.len();
    bench.dispatch(Event::Tick(Micros(START + Shift::STEP_US - 1)));
    assert_eq!(
        bench.effects.len(),
        before,
        "the minute from the first input names nothing"
    );
    assert_eq!(
        bench.dispatch(Event::Tick(Micros(START + Shift::STEP_US))),
        [Logged::Shift(Shift::PATH[1])],
        "the step ticks nothing, sends nothing, and names no view and no light"
    );
    assert_eq!(bench.app.shift(), Shift::PATH[1]);
    bench.dispatch(Event::Tick(Micros(START + 2 * Shift::STEP_US)));
    assert_eq!(bench.app.shift(), Shift::PATH[2]);
}

#[test]
fn a_step_of_the_offset_keeps_the_quiet_time_and_an_end() {
    let mut bench = Bench::new();
    bench.jump(Shift::STEP_US);
    assert_eq!(bench.app.shift(), Shift::PATH[1]);
    bench.jump(OFF_US - Shift::STEP_US);
    assert_eq!(
        bench.app.light(),
        Light::Off,
        "the step at a minute restarts no quiet time"
    );
    let mut ended = Bench::quiet(5, 10);
    ended.open_tool(Tool::Countdown);
    for _ in 0..4 {
        ended.detent(false);
    }
    ended.key(BOOT_KEY);
    ended.jump(61 * SECOND_US);
    let showing = |bench: &Bench| {
        matches!(
            bench.app.view(),
            View::Tool(Readout::Countdown { done: true, .. })
        )
    };
    assert!(showing(&ended));
    let shift = ended.app.shift();
    ended.jump(Shift::STEP_US);
    assert!(ended.app.shift() != shift);
    assert!(showing(&ended), "a step of the offset ends no end");
}

#[test]
fn the_offset_counts_forward_time_so_a_clock_that_steps_back_replays_none() {
    let mut bench = Bench::quiet(0, 0);
    let start = bench.at;
    bench.jump(90 * SECOND_US);
    assert_eq!(bench.app.shift(), Shift::PATH[1]);
    bench.dispatch(Event::Tick(Micros(start + 30 * SECOND_US)));
    assert_eq!(
        bench.app.shift(),
        Shift::PATH[1],
        "a clock back at 30 seconds keeps the offset of 90 seconds"
    );
    bench.at = start + 30 * SECOND_US;
    bench.jump(30 * SECOND_US);
    assert_eq!(bench.app.shift(), Shift::PATH[2]);
}

#[test]
fn the_settings_and_device_rows_open_their_lists_which_return_to_their_rows() {
    let mut bench = Bench::new();
    bench.open_settings();
    assert_eq!(bench.app.view(), DISPLAY_ROW);
    let haptics = bench.haptics();
    for clockwise in [true, true, true] {
        bench.detent(clockwise);
    }
    assert_eq!(
        bench.app.view(),
        View::Settings {
            chosen: SettingsRow::Setting(Setting::Sound)
        },
        "the sound row ends the settings list"
    );
    for clockwise in [false, false, false] {
        bench.detent(clockwise);
    }
    assert_eq!(bench.app.view(), DISPLAY_ROW);
    assert_eq!(
        bench.haptics(),
        haptics + 4,
        "a step at an end of the settings list ticks nothing"
    );
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), SETTINGS_ROW);

    let device = View::System {
        chosen: SystemRow::Device,
    };
    bench.detent(true);
    bench.detent(true);
    assert_eq!(bench.app.view(), device);
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        View::Device {
            chosen: DeviceRow::Battery
        }
    );
    let haptics = bench.haptics();
    bench.detent(true);
    bench.detent(false);
    assert_eq!(
        bench.haptics(),
        haptics + 2,
        "the device list moves between its two rows"
    );
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), device);
}

#[test]
fn the_diagnostics_row_opens_the_bus_page_which_takes_no_key_no_step_and_no_tap() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.detent(true);
    bench.detent(true);
    bench.key(BOOT_KEY);
    bench.detent(true);
    let row = View::Device {
        chosen: DeviceRow::Diagnostics,
    };
    assert_eq!(bench.app.view(), row);
    bench.key(BOOT_KEY);
    let list = View::Diagnostics { chosen: Sheet::Bus };
    assert_eq!(bench.app.view(), list);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Bus));
    let haptics = bench.haptics();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tap_at(CENTER);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Bus));
    assert_eq!(bench.haptics(), haptics, "the page ticks nothing");
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), list);
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), row);
}

#[test]
fn a_step_on_the_diagnostics_list_reaches_the_usb_page_which_takes_no_key_no_step_and_no_tap() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.detent(true);
    bench.detent(true);
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Diagnostics { chosen: Sheet::Bus });
    bench.detent(true);
    let list = View::Diagnostics { chosen: Sheet::Usb };
    assert_eq!(
        bench.app.view(),
        list,
        "the second page follows the bus page"
    );
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Usb));
    let haptics = bench.haptics();
    bench.key(BOOT_KEY);
    bench.detent(false);
    bench.tap_at(CENTER);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Usb));
    assert_eq!(bench.haptics(), haptics, "the page ticks nothing");
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), list);
    assert_eq!(bench.card_checks(), 0, "the other pages check no card");
}

#[test]
fn opening_the_card_page_checks_the_slot_and_the_boot_key_on_it_checks_again() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.detent(true);
    bench.detent(true);
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.detent(true);
    let list = View::Diagnostics {
        chosen: Sheet::Card,
    };
    assert_eq!(bench.app.view(), list, "the card page follows the USB page");
    assert_eq!(bench.card_checks(), 0, "the list checks no card");
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Card));
    assert_eq!(bench.card_checks(), 1, "opening the page checks once");
    let haptics = bench.haptics();
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Card));
    assert_eq!(bench.card_checks(), 2, "the BOOT key checks again");
    bench.detent(false);
    bench.tap_at(CENTER);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Card));
    assert_eq!(bench.card_checks(), 2, "a step and a tap check nothing");
    assert_eq!(bench.haptics(), haptics, "the page ticks nothing");
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), list);
    assert_eq!(bench.card_checks(), 2, "leaving the page checks nothing");
}

#[test]
fn the_pages_after_the_card_page_follow_in_order_and_take_no_key_no_step_and_no_tap() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.detent(true);
    bench.detent(true);
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.key(BOOT_KEY);
    for _ in 0..3 {
        bench.detent(true);
    }
    let link = View::Diagnostics {
        chosen: Sheet::Link,
    };
    assert_eq!(
        bench.app.view(),
        link,
        "the host link page follows the card page"
    );
    bench.detent(true);
    let profiles = View::Diagnostics {
        chosen: Sheet::Profiles,
    };
    assert_eq!(
        bench.app.view(),
        profiles,
        "the profiles page follows the host link page"
    );
    bench.detent(true);
    assert_eq!(bench.app.view(), profiles, "the list ends at its last page");
    for (row, page, back) in [
        (profiles, Sheet::Profiles, false),
        (link, Sheet::Link, true),
    ] {
        bench.key(BOOT_KEY);
        assert_eq!(bench.app.view(), View::Sheet(page));
        let haptics = bench.haptics();
        bench.key(BOOT_KEY);
        bench.detent(true);
        bench.tap_at(CENTER);
        assert_eq!(
            bench.app.view(),
            View::Sheet(page),
            "{page:?} takes nothing"
        );
        assert_eq!(bench.haptics(), haptics, "{page:?} ticks nothing");
        bench.key(POWER_KEY);
        assert_eq!(bench.app.view(), row);
        if back {
            continue;
        }
        bench.detent(false);
    }
    assert_eq!(bench.card_checks(), 0, "the pages check no card");
    assert_eq!(
        Sheet::LISTED.map(Sheet::name)[..],
        ["bus", "usb", "card", "link", "profiles"]
    );
    assert_eq!(
        Sheet::ALL.map(Sheet::name)[..],
        [
            "bus",
            "usb",
            "card",
            "link",
            "profiles",
            "audio",
            "microphones",
            "program",
            "wifi",
            "gauges"
        ],
        "every page has a name, with the pages of the diagnostics list first"
    );
}

#[test]
fn the_wifi_row_follows_the_bluetooth_row_and_opens_a_page_that_takes_no_key_no_step_and_no_tap() {
    let mut bench = Bench::on_a_radio_board();
    bench.dispatch(Event::Holdings(HELD));
    bench.key(POWER_KEY);
    for _ in 0..3 {
        bench.detent(true);
    }
    bench.key(BOOT_KEY);
    bench.detent(true);
    let row = View::Wireless {
        chosen: WirelessRow::Wifi,
    };
    assert_eq!(
        bench.app.view(),
        row,
        "the Wi-Fi row follows the Bluetooth row"
    );
    bench.detent(true);
    assert_eq!(bench.app.view(), row, "the list ends at the Wi-Fi row");
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Wifi));
    let haptics = bench.haptics();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tap_at(CENTER);
    assert_eq!(
        bench.app.view(),
        View::Sheet(Sheet::Wifi),
        "the page takes nothing"
    );
    assert_eq!(bench.haptics(), haptics, "the page ticks nothing");
    assert_eq!(bench.card_checks(), 0, "the page checks no card");
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        row,
        "the PWR key returns to the row of the page"
    );
}

#[test]
fn the_audio_page_ends_the_device_list_and_takes_no_key_no_step_and_no_tap() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    bench.detent(true);
    bench.detent(true);
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.detent(true);
    let row = View::Device {
        chosen: DeviceRow::Audio,
    };
    assert_eq!(
        bench.app.view(),
        row,
        "the audio row follows the diagnostics row"
    );
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Audio));
    assert!(!bench.app.listening(), "the audio page reads no microphone");
    let haptics = bench.haptics();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tap_at(CENTER);
    assert_eq!(
        bench.app.view(),
        View::Sheet(Sheet::Audio),
        "the page takes nothing"
    );
    assert_eq!(bench.haptics(), haptics, "the page ticks nothing");
    assert_eq!(bench.card_checks(), 0, "the page checks no card");
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        row,
        "the PWR key returns to the row of the page"
    );
}

fn open_the_microphones_row(bench: &mut Bench) -> View {
    bench.key(POWER_KEY);
    bench.detent(true);
    bench.detent(true);
    bench.key(BOOT_KEY);
    for _ in 0..3 {
        bench.detent(true);
    }
    View::Device {
        chosen: DeviceRow::Microphones,
    }
}

#[test]
fn the_microphones_page_follows_the_audio_row_and_takes_no_key_no_step_and_no_tap() {
    let mut bench = Bench::new();
    let row = open_the_microphones_row(&mut bench);
    assert_eq!(
        bench.app.view(),
        row,
        "the microphones row follows the audio row"
    );
    assert!(!bench.app.listening());
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Microphones));
    assert!(bench.app.listening(), "the page listens while it shows");
    let haptics = bench.haptics();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tap_at(CENTER);
    assert_eq!(
        bench.app.view(),
        View::Sheet(Sheet::Microphones),
        "the page takes nothing"
    );
    assert_eq!(bench.haptics(), haptics, "the page ticks nothing");
    assert_eq!(bench.card_checks(), 0, "the page checks no card");
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        row,
        "the PWR key returns to the row of the page"
    );
    assert!(
        !bench.app.listening(),
        "the page stops listening as it closes"
    );
}

#[test]
fn a_board_with_a_radio_keeps_a_radio_host_through_the_wireless_and_bluetooth_lists() {
    let mut bench = Bench::on_a_radio_board();
    bench.key(POWER_KEY);
    for _ in 0..3 {
        bench.detent(true);
    }
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Wireless
        },
        "the wireless row follows the device row"
    );
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        View::Wireless {
            chosen: WirelessRow::Bluetooth
        }
    );
    bench.key(BOOT_KEY);
    let row = View::Bluetooth {
        chosen: BluetoothRow::Setting(Setting::RadioHost),
    };
    assert_eq!(bench.app.view(), row);
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        View::Values {
            setting: Setting::RadioHost,
            chosen: 0
        }
    );
    bench.detent(true);
    assert_eq!(
        bench.app.view(),
        View::Values {
            setting: Setting::RadioHost,
            chosen: 1
        }
    );
    assert_eq!(
        bench.app.settings().radio_host(),
        RadioHost::First,
        "a moving highlight switches no host"
    );
    assert!(bench.applied.is_empty() && bench.kept.is_empty());
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), row, "a kept host returns to its row");
    assert_eq!(
        bench.kept.last().map(|kept| kept.radio_host()),
        Some(RadioHost::Second)
    );
    assert_eq!(bench.app.settings().radio_host(), RadioHost::Second);
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        View::Wireless {
            chosen: WirelessRow::Bluetooth
        }
    );
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Wireless
        }
    );
}

#[test]
fn the_pair_row_asks_the_radio_to_pair_and_stays_on_its_list() {
    let mut bench = Bench::on_a_radio_board();
    bench.key(POWER_KEY);
    for _ in 0..3 {
        bench.detent(true);
    }
    bench.key(BOOT_KEY);
    bench.key(BOOT_KEY);
    bench.detent(true);
    let row = View::Bluetooth {
        chosen: BluetoothRow::Pair,
    };
    assert_eq!(bench.app.view(), row, "the pair row follows the host row");
    assert_eq!(bench.pairings(), 0, "a highlight pairs nothing");
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        row,
        "the list stays while the radio pairs"
    );
    assert_eq!(bench.pairings(), 1);
    assert!(bench.kept.is_empty(), "a pairing keeps no setting");
    bench.key(BOOT_KEY);
    assert_eq!(bench.pairings(), 2, "each press asks again");
}

#[test]
fn a_board_with_wifi_alone_opens_the_wifi_row_from_a_wireless_list_of_one_row() {
    let mut bench = Bench::on_a_board_with(Radios {
        bluetooth: false,
        wifi: true,
    });
    bench.dispatch(Event::Holdings(HELD));
    bench.key(POWER_KEY);
    for _ in 0..3 {
        bench.detent(true);
    }
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Wireless
        },
        "a board with Wi-Fi alone offers the wireless row"
    );
    bench.key(BOOT_KEY);
    let listed = View::Wireless {
        chosen: WirelessRow::Wifi,
    };
    assert_eq!(bench.app.view(), listed, "the list opens at its first row");
    let haptics = bench.haptics();
    bench.detent(false);
    bench.detent(true);
    bench.tap_at(row(0));
    bench.tap_at(row(2));
    assert_eq!(
        bench.app.view(),
        listed,
        "a list of one row keeps its highlight"
    );
    assert_eq!(bench.haptics(), haptics, "no step and no tap moved it");
    bench.tap_at(row(1));
    assert_eq!(
        bench.app.view(),
        View::Sheet(Sheet::Wifi),
        "a tap on the row opens its sheet"
    );
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        listed,
        "the PWR key returns to the row of the sheet"
    );
}

#[test]
fn a_board_with_bluetooth_alone_lists_no_wifi_row() {
    let mut bench = Bench::on_a_board_with(Radios {
        bluetooth: true,
        wifi: false,
    });
    bench.key(POWER_KEY);
    for _ in 0..3 {
        bench.detent(true);
    }
    bench.key(BOOT_KEY);
    let listed = View::Wireless {
        chosen: WirelessRow::Bluetooth,
    };
    assert_eq!(bench.app.view(), listed);
    bench.detent(true);
    bench.tap_at(row(2));
    assert_eq!(
        bench.app.view(),
        listed,
        "no Wi-Fi row follows the Bluetooth row"
    );
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        View::Bluetooth {
            chosen: BluetoothRow::Setting(Setting::RadioHost)
        }
    );
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        listed,
        "the PWR key returns to the Bluetooth row"
    );
}

#[test]
fn a_board_without_a_radio_ends_the_system_list_at_the_device_row() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    for _ in 0..3 {
        bench.detent(true);
    }
    assert_eq!(
        bench.app.view(),
        View::System {
            chosen: SystemRow::Device
        }
    );
}

#[test]
fn the_program_page_ends_the_device_list_and_takes_no_key_no_step_and_no_tap() {
    let mut bench = Bench::new();
    open_the_microphones_row(&mut bench);
    bench.detent(true);
    let row = View::Device {
        chosen: DeviceRow::Program,
    };
    assert_eq!(
        bench.app.view(),
        row,
        "the program row follows the microphones row"
    );
    bench.detent(true);
    assert_eq!(bench.app.view(), row, "the list ends at its last row");
    bench.key(BOOT_KEY);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Program));
    assert!(!bench.app.listening(), "the page needs no microphone");
    let haptics = bench.haptics();
    bench.key(BOOT_KEY);
    bench.detent(true);
    bench.tap_at(CENTER);
    assert_eq!(
        bench.app.view(),
        View::Sheet(Sheet::Program),
        "the page takes nothing"
    );
    assert_eq!(bench.haptics(), haptics, "the page ticks nothing");
    assert_eq!(bench.card_checks(), 0, "the page checks no card");
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        row,
        "the PWR key returns to the row of the page"
    );
}

#[test]
fn the_microphones_page_listens_on_a_lit_panel_alone() {
    let mut bench = Bench::new();
    open_the_microphones_row(&mut bench);
    bench.key(BOOT_KEY);
    assert!(bench.app.listening());
    bench.jump(DIM_US);
    assert_eq!(bench.app.light(), Light::Dim);
    assert!(bench.app.listening(), "a dim panel still shows the page");
    bench.jump(OFF_US - DIM_US);
    assert_eq!(bench.app.light(), Light::Off);
    assert!(!bench.app.listening(), "a dark panel listens to nothing");
    bench.detent(true);
    assert_eq!(bench.app.light(), Light::Full);
    assert_eq!(bench.app.view(), View::Sheet(Sheet::Microphones));
    assert!(bench.app.listening(), "the wake shows the page again");
}

fn alarm_view(hour: u8, minute: u8, armed: bool, clock_set: bool) -> Option<Readout> {
    Some(Readout::Alarm {
        at: MinuteOfDay::at(hour, minute).unwrap_or_else(|| unreachable!("test minutes are valid")),
        armed,
        clock_set,
        done: false,
    })
}

fn kept_alarm(bench: &Bench) -> Option<(u8, u8, bool)> {
    bench.kept.last().map(|kept| {
        (
            kept.alarm().at.hour(),
            kept.alarm().at.minute(),
            kept.alarm().armed,
        )
    })
}

#[test]
fn the_boot_key_arms_the_alarm_a_step_moves_a_disarmed_one_and_arming_and_leaving_keep_it() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Alarm);
    assert_eq!(bench.readout(), alarm_view(7, 0, false, false));
    let opened = bench.ticks.len();
    bench.detent(true);
    assert_eq!(bench.readout(), alarm_view(7, 5, false, false));
    bench.detent(false);
    bench.detent(false);
    assert_eq!(bench.readout(), alarm_view(6, 55, false, false));
    assert_eq!(bench.ticks.len(), opened + 3, "each step ticks");
    assert_eq!(bench.kept, [], "a step keeps nothing");
    bench.key(BOOT_KEY);
    assert_eq!(bench.readout(), alarm_view(6, 55, true, false));
    assert_eq!(kept_alarm(&bench), Some((6, 55, true)), "arming keeps");
    bench.detent(true);
    assert_eq!(
        bench.readout(),
        alarm_view(6, 55, true, false),
        "an armed alarm refuses a step"
    );
    assert_eq!(
        bench.ticks.len(),
        opened + 3,
        "a refused step gives no tick"
    );
    bench.key(BOOT_KEY);
    assert_eq!(kept_alarm(&bench), Some((6, 55, false)), "disarming keeps");
    bench.detent(true);
    assert_eq!(bench.kept.len(), 2);
    bench.key(POWER_KEY);
    assert_eq!(
        bench.app.view(),
        View::Tools {
            chosen: ToolRow::Tool(Tool::Alarm)
        }
    );
    assert_eq!(
        kept_alarm(&bench),
        Some((7, 0, false)),
        "leaving the view keeps the set time"
    );
    assert_eq!(bench.kept.len(), 3);
}

#[test]
fn a_step_while_a_contact_holds_the_alarm_view_moves_the_set_time_by_an_hour() {
    let mut bench = Bench::new();
    bench.open_tool(Tool::Alarm);
    bench.press(CENTER, 100_000);
    bench.detent(true);
    bench.press(AWAY_FROM_CENTER, 100_000);
    bench.detent(false);
    bench.detent(false);
    bench.lift();
    bench.settle();
    assert_eq!(
        bench.readout(),
        alarm_view(6, 0, false, false),
        "a finger that wanders after an hour step keeps the hour steps"
    );
    bench.detent(true);
    assert_eq!(
        bench.readout(),
        alarm_view(6, 5, false, false),
        "a step after the lift moves by 5 minutes"
    );
}

#[test]
fn an_armed_alarm_fires_on_the_layer_view_and_shows_until_an_input_that_does_nothing_else() {
    let alarm = Alarm {
        at: MinuteOfDay::at(7, 0).unwrap_or_else(|| unreachable!("07:00 is valid")),
        armed: true,
    };
    let mut bench = Bench::linked(Bench::offline_set(
        TUNING,
        profile(),
        0,
        BASE.with_alarm(alarm),
    ));
    bench.dispatch(Event::Time {
        seconds: 1_794_812_398,
        offset_minutes: 0,
        at: Micros(bench.at),
    });
    bench.jump(SECOND_US);
    assert_eq!(bench.signals(), 0);
    assert_eq!(bench.app.view(), View::Layer(0));
    bench.jump(SECOND_US);
    assert_eq!(bench.signals(), 1, "07:00:00 signals");
    assert_eq!(
        bench.readout(),
        Some(Readout::Alarm {
            at: alarm.at,
            armed: true,
            clock_set: true,
            done: true,
        })
    );
    bench.jump(30 * SECOND_US);
    assert_eq!(bench.signals(), 1, "the minute signals once");
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        View::Layer(0),
        "the input ends the showing"
    );
    assert_eq!(bench.kept, [], "the input arms or disarms nothing");
}

const MIXER_CHANNEL: Channel = match Channel::new(10) {
    Some(channel) => channel,
    None => unreachable!(),
};
const FADER: Controller = match Controller::new(16) {
    Some(controller) => controller,
    None => unreachable!(),
};
const KICK: Data = match Data::new(36) {
    Some(note) => note,
    None => unreachable!(),
};
const SOFT: Velocity = match Velocity::new(100) {
    Some(velocity) => velocity,
    None => unreachable!(),
};
const FIFTH: Data = match Data::new(5) {
    Some(program) => program,
    None => unreachable!(),
};

fn mixer() -> Profile {
    let fader = Action::Midi(MidiAction::Relative {
        controller: FADER,
        encoding: Encoding::BinaryOffset,
    });
    let layer = Layer::new(name("Mixer"))
        .with_channel(MIXER_CHANNEL)
        .with_feel(KnobFeel::PLAIN.accelerated())
        .bind(Trigger::Clockwise, fader)
        .bind(Trigger::Counterclockwise, fader)
        .bind(
            Trigger::Tap,
            Action::Midi(MidiAction::Note {
                note: KICK,
                velocity: SOFT,
            }),
        )
        .bind(Trigger::DoubleTap, Action::Midi(MidiAction::Program(FIFTH)));
    Profile::new(name("Mixer"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the mixer profile is valid: {fault:?}"))
}

fn fader(value: u8) -> Midi {
    Midi::One(Message::ControlChange {
        channel: MIXER_CHANNEL,
        controller: FADER,
        value: Data::new(value).unwrap_or_else(|| unreachable!("test values are data bytes")),
    })
}

impl Bench {
    fn midi(&self) -> Vec<Midi> {
        self.effects
            .iter()
            .filter_map(|effect| {
                if let Logged::Midi(midi) = effect {
                    Some(*midi)
                } else {
                    None
                }
            })
            .collect()
    }

    fn midi_after(&mut self, open_us: u64, clockwise: bool) -> Vec<Midi> {
        self.knob(false, false, open_us);
        let before = self.midi().len();
        self.knob(clockwise, !clockwise, 5_000);
        self.midi().get(before..).unwrap_or_default().to_vec()
    }
}

#[test]
fn a_step_under_a_relative_control_change_sends_its_signed_count_on_the_channel_of_the_layer() {
    let mut bench = Bench::linked(Bench::offline_under(mixer(), 0));
    assert_eq!(bench.midi_after(195_000, true), [fader(65)]);
    assert_eq!(bench.midi_after(195_000, false), [fader(63)]);
    assert_eq!(bench.midi_after(195_000, true), [fader(65)]);
    assert_eq!(
        bench.midi_after(55_000, true),
        [fader(66)],
        "a quick step carries a count of two"
    );
    assert_eq!(
        bench.midi_after(15_000, true),
        [fader(68)],
        "a quicker step carries a count of four"
    );
    bench.settle();
    assert_eq!(bench.sent(), [], "a MIDI step sends no report");
}

#[test]
fn a_tap_sends_the_note_on_and_the_note_off_of_its_note_together() {
    let mut bench = Bench::linked(Bench::offline_under(mixer(), 0));
    bench.tap();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(
        bench.midi(),
        [Midi::Pair(
            Message::NoteOn {
                channel: MIXER_CHANNEL,
                note: KICK,
                velocity: SOFT,
            },
            Message::NoteOff {
                channel: MIXER_CHANNEL,
                note: KICK,
            },
        )]
    );
    bench.tap();
    bench.tick(100_000);
    bench.tap();
    bench.tick(1_000_000);
    bench.settle();
    assert_eq!(
        bench.midi().get(1..),
        Some(
            &[Midi::One(Message::ProgramChange {
                channel: MIXER_CHANNEL,
                program: FIFTH,
            })][..]
        ),
        "a double tap changes the program"
    );
}

#[test]
fn a_tick_cues_the_speaker_at_the_loudness_in_effect() {
    for (sound, loudness) in [
        (Sound::Soft, Loudness::Soft),
        (Sound::Medium, Loudness::Medium),
        (Sound::Loud, Loudness::Loud),
    ] {
        let mut bench = Bench::keeping(BASE.with_sound(sound));
        bench.detent(true);
        bench.detent(false);
        assert_eq!(bench.cues, [Cue::Tick(loudness); 2], "{sound:?}");
        assert_eq!(bench.haptics(), 2, "{sound:?}");
    }
}

#[test]
fn the_sound_that_is_off_cues_no_tick_and_leaves_the_motor_its_tick() {
    let mut bench = Bench::new();
    bench.detent(true);
    assert_eq!(bench.cues, []);
    assert_eq!(bench.haptics(), 1);
}

#[test]
fn a_tick_of_the_speaker_needs_no_tick_of_the_motor() {
    let still = Setting::Haptics.with(BASE, 0).with_sound(Sound::Soft);
    assert_eq!(still.haptics(), Haptics::Off);
    let mut bench = Bench::keeping(still);
    bench.detent(true);
    assert_eq!(bench.haptics(), 0);
    assert_eq!(bench.cues, [Cue::Tick(Loudness::Soft)]);
}

fn before_the_alarm(sound: Sound) -> Bench {
    let alarm = Alarm {
        at: MinuteOfDay::at(7, 0).unwrap_or_else(|| unreachable!("07:00 is valid")),
        armed: true,
    };
    let mut bench = Bench::keeping(BASE.with_alarm(alarm).with_sound(sound));
    bench.dispatch(Event::Time {
        seconds: 1_794_812_398,
        offset_minutes: 0,
        at: Micros(bench.at),
    });
    bench
}

#[test]
fn an_end_cues_the_signal_whatever_the_sound_setting() {
    for sound in [Sound::Off, Sound::Soft, Sound::Loud] {
        let mut bench = before_the_alarm(sound);
        bench.jump(SECOND_US);
        assert_eq!(bench.cues, [], "{sound:?}");
        bench.jump(SECOND_US);
        assert_eq!(bench.signals(), 1, "{sound:?}");
        assert_eq!(bench.cues, [Cue::Signal], "{sound:?}");
        bench.jump(30 * SECOND_US);
        assert_eq!(bench.cues, [Cue::Signal], "the minute cues once");
    }
}

#[test]
fn an_end_and_a_tick_of_one_transition_cue_the_signal() {
    let mut bench = before_the_alarm(Sound::Loud);
    bench.knob(false, false, 2 * SECOND_US - 2_000);
    bench.knob(true, false, 2_000);
    assert_eq!((bench.signals(), bench.haptics()), (0, 0));
    let effects = bench.dispatch(Event::Knob(KnobSample {
        at: Micros(bench.at),
        clockwise_closed: true,
        counterclockwise_closed: false,
    }));
    assert!(effects.contains(&Logged::Signal), "{effects:?}");
    assert!(effects.contains(&Logged::Haptic), "{effects:?}");
    assert_eq!(bench.cues, [Cue::Signal]);
}

fn lamp(value: i16) -> Dial {
    Dial::new(b"Lamp", 0, 100, value)
        .unwrap_or_else(|fault| unreachable!("the test dial is valid: {fault:?}"))
}

const fn turned(clockwise: bool, value: i16) -> Logged {
    Logged::DialEvent(DialEvent::Turned { clockwise, value })
}

const fn tapped(value: i16) -> Logged {
    Logged::DialEvent(DialEvent::Tapped { value })
}

impl Bench {
    fn show_dial(&mut self, dial: Dial) -> Vec<Logged> {
        self.dispatch(Event::DialOpened(dial))
    }

    fn told(&self) -> Vec<Logged> {
        self.effects
            .iter()
            .copied()
            .filter(|effect| matches!(effect, Logged::DialEvent(_) | Logged::DialClosed))
            .collect()
    }
}

#[test]
fn a_host_dial_shows_in_place_of_the_layer_view_and_each_detent_reaches_the_host() {
    let mut bench = Bench::new();
    assert_eq!(bench.show_dial(lamp(30)), [Logged::DialView(lamp(30))]);
    bench.detent(true);
    assert_eq!(bench.app.view(), View::Dial(lamp(31)));
    bench.detent(false);
    bench.detent(false);
    assert_eq!(
        bench.told(),
        [turned(true, 31), turned(false, 30), turned(false, 29)]
    );
    assert_eq!(bench.sent(), [], "the bindings of the layer send nothing");
    assert_eq!(bench.haptics(), 3, "each moved value ticks");
}

#[test]
fn a_detent_at_a_bound_keeps_the_value_ticks_nothing_and_still_reaches_the_host() {
    let mut bench = Bench::new();
    bench.show_dial(lamp(100));
    bench.detent(true);
    assert_eq!(bench.app.view(), View::Dial(lamp(100)));
    assert_eq!(bench.haptics(), 0, "a detent at a bound ticks nothing");
    bench.detent(false);
    assert_eq!(bench.told(), [turned(true, 100), turned(false, 99)]);
    assert_eq!(bench.haptics(), 1);
}

#[test]
fn a_tap_a_long_rest_or_the_boot_key_presses_the_dial_and_a_path_does_nothing() {
    let mut bench = Bench::new();
    bench.show_dial(lamp(42));
    bench.tap();
    assert_eq!(
        bench.told(),
        [tapped(42)],
        "the dial takes the tap at the lift, without the wait for a second tap that the layer binds"
    );
    bench.press(CENTER, 600_000);
    bench.lift();
    assert_eq!(
        bench.app.view(),
        View::Dial(lamp(42)),
        "a long rest opens no menu"
    );
    bench.key(BOOT_KEY);
    assert_eq!(
        bench.app.view(),
        View::Dial(lamp(42)),
        "the boot key opens no menu"
    );
    bench.swipe(-120);
    bench.tick(1_000_000);
    assert_eq!(bench.told(), [tapped(42), tapped(42), tapped(42)]);
    assert_eq!(
        bench.app.view(),
        View::Dial(lamp(42)),
        "a path changes no layer"
    );
    assert_eq!(bench.sent(), [], "no binding of the layer runs");
    assert_eq!(bench.haptics(), 3, "each press ticks");
}

#[test]
fn a_pull_down_on_a_host_dial_keeps_the_dial_like_any_path() {
    let mut bench = Bench::new();
    bench.show_dial(lamp(42));
    bench.path(Point { x: 233, y: 20 }, Point { x: 233, y: 220 });
    bench.tick(1_000_000);
    assert_eq!(bench.app.view(), View::Dial(lamp(42)));
    assert_eq!(bench.told(), [], "the host keeps its dial");
    assert_eq!(bench.sent(), [], "no binding of the layer runs");
}

#[test]
fn the_power_key_closes_the_dial_for_the_host_and_the_next_one_opens_the_system_list() {
    let mut bench = Bench::new();
    bench.show_dial(lamp(5));
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    assert_eq!(bench.told(), [Logged::DialClosed]);
    bench.key(POWER_KEY);
    assert!(matches!(bench.app.view(), View::System { .. }));
    let mut both = Bench::new();
    both.show_dial(lamp(7));
    both.key(BOTH_KEYS);
    assert_eq!(
        both.told(),
        [tapped(7), Logged::DialClosed],
        "both keys of one sample press the dial and then close it"
    );
    assert_eq!(both.app.view(), View::Layer(VOLUME));
}

#[test]
fn a_dial_waits_under_the_screens_over_the_layer_view_and_shows_when_it_returns() {
    let mut bench = Bench::new();
    bench.key(POWER_KEY);
    let opened = bench.app.view();
    assert_eq!(bench.show_dial(lamp(30)), [], "the system list stays");
    bench.detent(true);
    assert!(
        matches!(bench.app.view(), View::System { .. }) && bench.app.view() != opened,
        "a step moves the highlight of the list"
    );
    assert_eq!(bench.told(), [], "a step on the list reaches no host");
    bench.key(POWER_KEY);
    assert_eq!(bench.app.view(), View::Dial(lamp(30)));
}

#[test]
fn a_value_a_close_or_a_departure_of_the_host_changes_the_dial_without_a_word_back() {
    let mut bench = Bench::new();
    bench.show_dial(lamp(30));
    bench.dispatch(Event::DialSet(55));
    assert_eq!(bench.app.view(), View::Dial(lamp(55)));
    bench.dispatch(Event::DialSet(-3));
    assert_eq!(
        bench.app.view(),
        View::Dial(lamp(0)),
        "a value below the bounds takes the lowest bound"
    );
    bench.dispatch(Event::DialClosed);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    bench.dispatch(Event::DialSet(10));
    assert_eq!(
        bench.app.view(),
        View::Layer(VOLUME),
        "a value without a dial changes nothing"
    );
    bench.show_dial(lamp(30));
    bench.dispatch(Event::HostLeft);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
    assert_eq!(bench.told(), [], "the host hears nothing of its own close");
}

#[test]
fn a_step_under_a_resting_finger_moves_the_dial_and_the_finger_taps_nothing() {
    let mut bench = Bench::new();
    bench.show_dial(lamp(30));
    bench.press(CENTER, 100_000);
    bench.detent(true);
    bench.lift();
    bench.tick(500_000);
    assert_eq!(bench.told(), [turned(true, 31)]);
}

#[test]
fn a_dark_panel_and_an_end_take_the_first_input_before_the_dial() {
    let mut dark = Bench::quiet(5, 10);
    dark.show_dial(lamp(30));
    dark.jump(11 * SECOND_US);
    assert_eq!(dark.app.light(), Light::Off);
    dark.detent(true);
    assert_eq!(dark.told(), [], "the step wakes the panel alone");
    dark.detent(true);
    assert_eq!(dark.told(), [turned(true, 31)]);
    let mut ended = Bench::new();
    ended.open_tool(Tool::Countdown);
    for _ in 0..4 {
        ended.detent(false);
    }
    ended.key(BOOT_KEY);
    ended.leave_tool(Tool::Countdown);
    ended.show_dial(lamp(30));
    ended.jump(61 * SECOND_US);
    assert!(matches!(
        ended.app.view(),
        View::Tool(Readout::Countdown { done: true, .. })
    ));
    ended.detent(true);
    assert_eq!(ended.told(), [], "the step ends the showing alone");
    assert_eq!(ended.app.view(), View::Dial(lamp(30)));
}

#[test]
fn a_dial_that_opens_settles_a_waiting_tap_of_the_layer_on_the_layer() {
    let mut bench = Bench::new();
    bench.tap();
    assert_eq!(bench.sent(), [], "the tap waits for a second tap");
    bench.show_dial(lamp(30));
    assert_eq!(
        bench.sent().first(),
        Some(&consumer(ConsumerUsage::MUTE)),
        "the waiting tap runs its binding on the layer where it began"
    );
    assert_eq!(bench.told(), []);
}

#[test]
fn a_departure_or_a_close_without_a_dial_leaves_the_quiet_period_of_a_temporary_layer_alone() {
    let mut bench = Bench::in_layer(QUICK);
    bench.tick(3 * SECOND_US);
    bench.dispatch(Event::HostLeft);
    bench.dispatch(Event::DialClosed);
    bench.tick(2_100_000);
    assert_eq!(
        bench.app.view(),
        View::Layer(VOLUME),
        "the layer returns five seconds after the last input"
    );
}

#[test]
fn a_temporary_layer_stays_under_the_dial_and_returns_a_quiet_period_after_the_close() {
    let mut bench = Bench::in_layer(QUICK);
    bench.show_dial(lamp(1));
    bench.tick(6 * SECOND_US);
    bench.dispatch(Event::DialClosed);
    assert_eq!(bench.app.view(), View::Layer(QUICK));
    bench.tick(6 * SECOND_US);
    assert_eq!(bench.app.view(), View::Layer(VOLUME));
}

use device_core::{
    app::{Acceleration, App, Event, Tuning, View},
    binding::{
        Action, Hold, KnobFeel, Layer, LayerChange, Macro, Name, Page, Profile, SoftKey, Trigger,
    },
    hid::{
        Axis, ConsumerReport, ConsumerUsage, KeyCode, KeyboardReport, Modifiers, PointerReport,
        RELEASES, Report, ReportId,
    },
    host::Dial,
    icon::Icon,
    input::{
        contact::{ContactSample, GestureTiming, Panel, Point},
        keys::{KeySample, KeyTiming},
        knob::{KnobSample, KnobTiming},
    },
    midi::{Channel, Controller, Data, Encoding, MidiAction, Velocity},
    mqtt::EventType,
    registry::DESK,
    settings::Settings,
    system::Radios,
    time::Micros,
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
const START: u64 = 100_000_000;
const KNOB_PERIOD: u64 = 500;
const CONTACT_PERIOD: u64 = 10_000;
const KEY_PERIOD: u64 = 1_000;
const CENTER: Point = Point { x: 233, y: 233 };
const SEEDS: u64 = 64;
const INPUTS: usize = 400;
const SETTLE_US: u64 = 30_000_000;
const LONGEST_DRAIN: usize = 4_096;

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 { 0 } else { self.next() % bound }
    }

    fn between(&mut self, low: u64, high: u64) -> u64 {
        low + self.below(high.saturating_sub(low) + 1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn small<T: TryFrom<u64> + Default>(&mut self, bound: u64) -> T {
        T::try_from(self.below(bound)).unwrap_or_default()
    }
}

fn name(text: &str) -> Name {
    Name::new(text).unwrap_or_else(|| unreachable!("the test names are valid"))
}

fn wheel(lines: i32) -> Report {
    Report::Pointer(PointerReport {
        wheel: Axis::clamped(lines),
        ..PointerReport::RELEASED
    })
}

fn chord(modifiers: Modifiers, keys: &[KeyCode]) -> Report {
    Report::Keyboard(
        KeyboardReport::chord(modifiers, keys)
            .unwrap_or_else(|| unreachable!("the test chords are valid")),
    )
}

fn keys(modifiers: Modifiers, keys: &[KeyCode]) -> Action {
    match chord(modifiers, keys) {
        Report::Keyboard(report) => Action::Keys(report),
        Report::Consumer(_) | Report::Pointer(_) => unreachable!("a chord is a keyboard report"),
    }
}

fn pointer(lines: i32) -> Action {
    match wheel(lines) {
        Report::Pointer(report) => Action::Pointer(report),
        Report::Consumer(_) | Report::Keyboard(_) => unreachable!("a wheel is a pointer report"),
    }
}

fn hold(moves: KeyCode) -> Action {
    Action::Hold(
        Hold::new(Modifiers::LEFT_GUI, KeyCode::TAB, moves)
            .unwrap_or_else(|| unreachable!("the test hold names a modifier")),
    )
}

fn feel(inverted: bool, strokes: u8, haptic: bool) -> KnobFeel {
    KnobFeel::new(inverted, strokes, haptic)
        .unwrap_or_else(|| unreachable!("the test feels are valid"))
}

fn soft(text: &str, action: Action) -> SoftKey {
    SoftKey::new(name(text), Icon::Keyboard, action)
}

fn rich() -> Profile {
    let channel = Channel::new(10).unwrap_or_else(|| unreachable!("channel 10 is a valid channel"));
    let fader = Action::Midi(MidiAction::Relative {
        controller: Controller::new(16).unwrap_or_else(|| unreachable!("16 is a controller")),
        encoding: Encoding::TwosComplement,
    });
    let note = Action::Midi(MidiAction::Note {
        note: Data::new(36).unwrap_or_else(|| unreachable!("36 is a note")),
        velocity: Velocity::new(100).unwrap_or_else(|| unreachable!("100 is a velocity")),
    });
    let mix = Layer::new(name("Mix"))
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        )
        .bind(
            Trigger::Counterclockwise,
            keys(Modifiers::LEFT_GUI, &[KeyCode::Z]),
        )
        .bind(Trigger::HeldClockwise, hold(KeyCode::TAB))
        .bind(Trigger::HeldCounterclockwise, hold(KeyCode::LEFT_ARROW))
        .bind(Trigger::Tap, Action::Macro(0))
        .bind(Trigger::DoubleTap, pointer(1))
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next))
        .bind(Trigger::SwipeRight, Action::Layer(LayerChange::Previous))
        .bind(Trigger::SwipeUp, Action::Host(7))
        .bind(Trigger::SwipeDown, Action::Assistant(EventType::Tap));
    let quick = Layer::new(name("Quick"))
        .temporary()
        .with_channel(channel)
        .with_feel(feel(false, 1, true).accelerated())
        .bind(Trigger::Clockwise, Action::Assistant(EventType::Clockwise))
        .bind(Trigger::Counterclockwise, fader)
        .bind(Trigger::HeldClockwise, fader)
        .bind(Trigger::Tap, note)
        .bind(Trigger::DoubleTap, Action::Layer(LayerChange::To(0)))
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next))
        .bind(Trigger::SwipeRight, Action::Layer(LayerChange::Previous));
    let scroll = Layer::new(name("Scroll"))
        .with_feel(feel(true, 3, false))
        .bind(Trigger::Clockwise, pointer(-1))
        .bind(Trigger::Counterclockwise, pointer(1))
        .bind(
            Trigger::Tap,
            keys(Modifiers::from_bits(0x0A), &[KeyCode::Z, KeyCode::A]),
        )
        .bind(Trigger::DoubleTap, Action::Macro(1))
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next))
        .bind(Trigger::SwipeRight, Action::Layer(LayerChange::Previous));
    let macros: Vec<Macro> = [
        Macro::new(&[
            chord(Modifiers::LEFT_GUI, &[KeyCode::Z]),
            Report::Consumer(ConsumerReport::pressed(ConsumerUsage::PLAY_PAUSE)),
            wheel(-2),
        ]),
        Macro::new(&[
            chord(Modifiers::LEFT_CONTROL, &[KeyCode::C]),
            chord(Modifiers::LEFT_CONTROL, &[KeyCode::V]),
        ]),
    ]
    .into_iter()
    .flatten()
    .collect();
    let edit = Page::new(
        name("Edit"),
        &[
            soft("Undo", keys(Modifiers::LEFT_GUI, &[KeyCode::Z])),
            soft("Mute", Action::Consumer(ConsumerUsage::MUTE)),
            soft("Scroll", Action::Layer(LayerChange::To(2))),
            soft("Chain", Action::Macro(1)),
            soft("Run", Action::Host(3)),
        ],
    )
    .unwrap_or_else(|| unreachable!("the edit page is valid"));
    let spare = Page::new(
        name("Spare"),
        &[
            soft("Play", Action::Consumer(ConsumerUsage::PLAY_PAUSE)),
            soft("Wheel", pointer(2)),
        ],
    )
    .unwrap_or_else(|| unreachable!("the spare page is valid"));
    Profile::new(name("Rich"), &[mix, quick, scroll], &macros, 0)
        .and_then(|profile| profile.with_pages(&[edit, spare]))
        .unwrap_or_else(|fault| unreachable!("the rich profile is valid: {fault:?}"))
}

fn slot(id: ReportId) -> usize {
    match id {
        ReportId::Keyboard => 0,
        ReportId::Consumer => 1,
        ReportId::Pointer => 2,
    }
}

struct Run<'a> {
    app: App,
    profile: &'a Profile,
    random: Random,
    at: u64,
    linked: bool,
    in_flight: bool,
    owed: Vec<Report>,
    host: [Option<Report>; ReportId::ALL.len()],
    dial: bool,
    reports: usize,
}

impl<'a> Run<'a> {
    fn new(profile: &'a Profile, seed: u64) -> Self {
        Self {
            app: App::new(TUNING, profile.home(), Settings::DEFAULT).with_radios(Radios::BOTH),
            profile,
            random: Random(seed),
            at: START,
            linked: false,
            in_flight: false,
            owed: Vec::new(),
            host: [None; ReportId::ALL.len()],
            dial: false,
            reports: 0,
        }
    }

    fn take(&mut self, event: Event) {
        let shown = self.dial
            && !matches!(
                event,
                Event::DialOpened(_) | Event::DialClosed | Event::HostLeft
            );
        let transition = self.app.transition(self.profile, event);
        self.app = transition.state;
        let effects = transition.effects;
        assert!(
            shown || (effects.dial.is_none() && !effects.dial_closed),
            "{event:?} told a host about a dial that it doesn't show: {effects:?}"
        );
        self.dial = match event {
            Event::DialOpened(_) => true,
            Event::DialClosed | Event::HostLeft => false,
            Event::Knob(_)
            | Event::Contact(_)
            | Event::ContactLost(_)
            | Event::Keys(_)
            | Event::Tick(_)
            | Event::LinkUp
            | Event::LinkDown
            | Event::Sent
            | Event::Selected
            | Event::Time { .. }
            | Event::NetworkTime { .. }
            | Event::Motion(_)
            | Event::DialSet(_)
            | Event::Holdings(_) => self.dial && !effects.dial_closed,
        };
        if let Some(report) = effects.send {
            assert!(self.linked, "{event:?} sent {report:?} without a link");
            assert!(
                !self.in_flight,
                "{event:?} sent {report:?} while another report waited for its answer"
            );
            if let Some(owed) = self.owed.first().copied() {
                assert!(
                    report.is_released(),
                    "a new link sent {report:?} before its release of {:?}",
                    owed.id()
                );
                if report == owed {
                    self.owed.remove(0);
                }
            }
            self.in_flight = true;
            self.reports += 1;
            if let Some(last) = self.host.get_mut(slot(report.id())) {
                *last = Some(report);
            }
        }
    }

    fn link_up(&mut self) {
        self.linked = true;
        self.owed = Vec::from(RELEASES);
        self.take(Event::LinkUp);
    }

    fn link_down(&mut self) {
        self.linked = false;
        self.in_flight = false;
        self.owed.clear();
        self.take(Event::LinkDown);
    }

    fn answer(&mut self) {
        if self.linked && self.in_flight {
            self.in_flight = false;
            self.take(Event::Sent);
        }
    }

    fn pass(&mut self, us: u64) {
        self.at += us;
        if self.random.chance(30) {
            self.answer();
        }
    }

    fn knob(&mut self, clockwise: bool, counterclockwise: bool) {
        self.pass(KNOB_PERIOD);
        self.take(Event::Knob(KnobSample {
            at: Micros(self.at),
            clockwise_closed: clockwise,
            counterclockwise_closed: counterclockwise,
        }));
    }

    fn contact(&mut self, point: Option<Point>) {
        self.pass(CONTACT_PERIOD);
        self.take(Event::Contact(ContactSample {
            at: Micros(self.at),
            contact: point,
        }));
    }

    fn key(&mut self, boot: bool, power: bool) {
        self.pass(KEY_PERIOD);
        self.take(Event::Keys(KeySample {
            at: Micros(self.at),
            boot_closed: boot,
            power_closed: power,
        }));
    }

    fn detent(&mut self, clockwise: bool) {
        for _ in 0..self.random.between(2, 8) {
            self.knob(clockwise, !clockwise);
        }
        for _ in 0..self.random.between(4, 40) {
            self.knob(false, false);
        }
    }

    fn press(&mut self, point: Point, samples: u64) {
        for _ in 0..samples {
            self.contact(Some(point));
        }
        self.contact(None);
    }

    fn point(&mut self) -> Point {
        Point {
            x: self.random.small(466),
            y: self.random.small(466),
        }
    }

    fn swipe(&mut self) {
        let (dx, dy): (i32, i32) = match self.random.below(4) {
            0 => (12, 0),
            1 => (-12, 0),
            2 => (0, 12),
            _ => (0, -12),
        };
        let mut point = CENTER;
        for _ in 0..self.random.between(4, 12) {
            self.contact(Some(point));
            point = Point {
                x: u16::try_from(i32::from(point.x) + dx).unwrap_or(point.x),
                y: u16::try_from(i32::from(point.y) + dy).unwrap_or(point.y),
            };
        }
        self.contact(None);
    }

    fn held_turn(&mut self) {
        let clockwise = self.random.chance(50);
        for _ in 0..self.random.between(1, 4) {
            self.contact(Some(CENTER));
            self.detent(clockwise);
        }
        self.contact(Some(CENTER));
        self.contact(None);
    }

    fn key_press(&mut self) {
        let (boot, power) = match self.random.below(3) {
            0 => (true, false),
            1 => (false, true),
            _ => (true, true),
        };
        for _ in 0..self.random.between(5, 60) {
            self.key(boot, power);
        }
        for _ in 0..self.random.between(3, 20) {
            self.key(false, false);
        }
    }

    fn host_event(&mut self) {
        let wait = self.random.between(1, 50_000);
        self.pass(wait);
        let at = Micros(self.at);
        let event = match self.random.below(8) {
            0 => Event::Selected,
            1 => Event::Time {
                seconds: self.random.between(1_700_000_000, 4_100_000_000),
                offset_minutes: i16::try_from(self.random.below(1_561))
                    .map_or(0, |minutes| minutes - 720),
                at,
            },
            2 => Event::NetworkTime {
                seconds: self.random.between(1_700_000_000, 4_100_000_000),
                at,
            },
            3 => Event::Motion(at),
            4 => {
                let lowest = i16::try_from(self.random.below(200)).map_or(0, |low| low - 100);
                let highest = lowest + i16::try_from(self.random.between(1, 200)).unwrap_or(1);
                let value = lowest
                    + i16::try_from(
                        self.random
                            .below(1 + u64::try_from(highest - lowest).unwrap_or(0)),
                    )
                    .unwrap_or(0);
                match Dial::new(b"Volume", lowest, highest, value) {
                    Ok(dial) => Event::DialOpened(dial),
                    Err(fault) => unreachable!("the generated dial is valid: {fault:?}"),
                }
            }
            5 => {
                Event::DialSet(i16::try_from(self.random.below(600)).map_or(0, |value| value - 300))
            }
            6 => Event::DialClosed,
            _ => Event::HostLeft,
        };
        self.take(event);
    }

    fn input(&mut self) {
        match self.random.below(20) {
            0..=4 => {
                let clockwise = self.random.chance(50);
                for _ in 0..self.random.between(1, 6) {
                    self.detent(clockwise);
                }
            }
            5 => {
                for _ in 0..self.random.between(1, 12) {
                    let (clockwise, counterclockwise) =
                        (self.random.chance(50), self.random.chance(50));
                    self.knob(clockwise, counterclockwise);
                }
            }
            6 | 7 => {
                let samples = self.random.between(2, 6);
                self.press(CENTER, samples);
            }
            8 => {
                let point = self.point();
                let samples = self.random.between(1, 80);
                self.press(point, samples);
            }
            9 => self.press(CENTER, 70),
            10 => self.swipe(),
            11 => self.held_turn(),
            12 => {
                let wait = self.random.between(1, 30_000);
                self.pass(wait);
                self.take(Event::ContactLost(Micros(self.at)));
            }
            13 | 14 => self.key_press(),
            15 => {
                let wait = self.random.between(1, 6_000_000);
                self.pass(wait);
                self.take(Event::Tick(Micros(self.at)));
            }
            16 => {
                if self.linked {
                    self.link_down();
                } else {
                    self.link_up();
                }
            }
            17 => self.host_event(),
            18 => self.answer(),
            _ => {
                self.at = self.at.saturating_sub(self.random.between(1, 3_000));
                self.take(Event::Tick(Micros(self.at)));
            }
        }
    }

    fn settle(&mut self) {
        if !self.linked {
            self.link_up();
        }
        for _ in 0..40 {
            self.knob(false, false);
        }
        for _ in 0..5 {
            self.contact(None);
        }
        for _ in 0..20 {
            self.key(false, false);
        }
        let end = self.at + SETTLE_US;
        while self.at < end {
            self.drain();
            self.at += 100_000;
            self.take(Event::Tick(Micros(self.at)));
        }
        self.drain();
    }

    fn drain(&mut self) {
        for _ in 0..LONGEST_DRAIN {
            if !self.in_flight {
                return;
            }
            self.answer();
        }
        assert!(
            !self.in_flight,
            "the link answered {LONGEST_DRAIN} reports and another waits"
        );
    }
}

fn sequence(profile: &Profile, seed: u64) -> usize {
    let mut run = Run::new(profile, seed);
    for _ in 0..INPUTS {
        run.input();
    }
    run.settle();
    for (id, last) in ReportId::ALL.iter().zip(run.host) {
        if let Some(report) = last {
            assert!(
                report.is_released(),
                "seed {seed}: the host holds {report:?} of {id:?} after every input lifted"
            );
        }
    }
    if let View::Layer(layer) = run.app.view() {
        assert!(
            profile
                .layer(layer)
                .is_none_or(|shown| !shown.is_temporary()),
            "seed {seed}: the temporary layer {layer} stayed through a quiet period"
        );
    }
    run.reports
}

#[test]
fn random_sequences_keep_the_report_and_dial_contracts_and_lift_every_press() {
    let rich = rich();
    let mut reports = 0;
    for seed in 0..SEEDS {
        reports += sequence(&DESK, seed);
        reports += sequence(&rich, seed ^ 0x5EED);
    }
    assert!(
        reports > usize::try_from(SEEDS).unwrap_or(usize::MAX) * 20,
        "the sequences sent {reports} reports, too few to reach the pump"
    );
}

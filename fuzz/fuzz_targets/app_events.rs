#![no_main]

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
    mqtt::EventType,
    registry::DESK,
    settings::Settings,
    system::Radios,
    time::Micros,
};
use libfuzzer_sys::fuzz_target;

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
const CENTER: Point = Point { x: 233, y: 233 };
const SETTLE_US: u64 = 30_000_000;
const LONGEST_DRAIN: usize = 4_096;
const MOST_INPUTS: usize = 256;

fn name(text: &str) -> Name {
    Name::new(text).expect("the target names are valid")
}

fn wheel(lines: i32) -> PointerReport {
    PointerReport {
        wheel: Axis::clamped(lines),
        ..PointerReport::RELEASED
    }
}

fn undo() -> KeyboardReport {
    KeyboardReport::chord(Modifiers::LEFT_GUI, &[KeyCode::Z]).expect("undo is a chord")
}

fn hold(moves: KeyCode) -> Action {
    Action::Hold(
        Hold::new(Modifiers::LEFT_GUI, KeyCode::TAB, moves).expect("the hold names a modifier"),
    )
}

fn rich() -> Profile {
    let mix = Layer::new(name("Mix"))
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        )
        .bind(Trigger::Counterclockwise, Action::Keys(undo()))
        .bind(Trigger::HeldClockwise, hold(KeyCode::TAB))
        .bind(Trigger::HeldCounterclockwise, hold(KeyCode::LEFT_ARROW))
        .bind(Trigger::Tap, Action::Macro(0))
        .bind(Trigger::DoubleTap, Action::Pointer(wheel(1)))
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next))
        .bind(Trigger::SwipeRight, Action::Layer(LayerChange::Previous))
        .bind(Trigger::SwipeUp, Action::Host(7))
        .bind(Trigger::SwipeDown, Action::Assistant(EventType::Tap));
    let quick = Layer::new(name("Quick"))
        .temporary()
        .with_feel(
            KnobFeel::new(false, 1, true)
                .expect("the feel is valid")
                .accelerated(),
        )
        .bind(Trigger::Clockwise, Action::Assistant(EventType::Clockwise))
        .bind(Trigger::Counterclockwise, Action::Pointer(wheel(-1)))
        .bind(Trigger::Tap, Action::Macro(1))
        .bind(Trigger::DoubleTap, Action::Layer(LayerChange::To(0)))
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next));
    let macros: Vec<Macro> = [
        Macro::new(&[
            Report::Keyboard(undo()),
            Report::Consumer(ConsumerReport::pressed(ConsumerUsage::PLAY_PAUSE)),
            Report::Pointer(wheel(-2)),
        ]),
        Macro::new(&[Report::Keyboard(undo()), Report::Keyboard(undo())]),
    ]
    .into_iter()
    .flatten()
    .collect();
    let page = Page::new(
        name("Edit"),
        &[
            SoftKey::new(name("Undo"), Icon::Keyboard, Action::Keys(undo())),
            SoftKey::new(
                name("Mute"),
                Icon::Keyboard,
                Action::Consumer(ConsumerUsage::MUTE),
            ),
            SoftKey::new(
                name("Quick"),
                Icon::Keyboard,
                Action::Layer(LayerChange::To(1)),
            ),
        ],
    )
    .expect("the page is valid");
    Profile::new(name("Rich"), &[mix, quick], &macros, 0)
        .and_then(|profile| profile.with_pages(&[page]))
        .expect("the rich profile is valid")
}

struct Run<'a> {
    app: App,
    profile: &'a Profile,
    data: &'a [u8],
    read: usize,
    at: u64,
    linked: bool,
    in_flight: bool,
    owed: Vec<Report>,
    host: [Option<Report>; 3],
    dial: bool,
}

impl<'a> Run<'a> {
    fn byte(&mut self) -> u8 {
        let byte = self.data.get(self.read).copied().unwrap_or(0);
        self.read += 1;
        byte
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
            "{event:?} told a host about a dial that it doesn't show"
        );
        self.dial = match event {
            Event::DialOpened(_) => true,
            Event::DialClosed | Event::HostLeft => false,
            _ => self.dial && !effects.dial_closed,
        };
        if let Some(report) = effects.send {
            assert!(self.linked, "{event:?} sent {report:?} without a link");
            assert!(
                !self.in_flight,
                "{event:?} sent {report:?} while another report waited"
            );
            if let Some(owed) = self.owed.first().copied() {
                assert!(
                    report.is_released(),
                    "a new link sent {report:?} before its releases"
                );
                if report == owed {
                    self.owed.remove(0);
                }
            }
            self.in_flight = true;
            let slot = match report.id() {
                ReportId::Keyboard => 0,
                ReportId::Consumer => 1,
                ReportId::Pointer => 2,
            };
            self.host[slot] = Some(report);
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

    fn knob(&mut self, clockwise: bool, counterclockwise: bool) {
        self.at += 500;
        self.take(Event::Knob(KnobSample {
            at: Micros(self.at),
            clockwise_closed: clockwise,
            counterclockwise_closed: counterclockwise,
        }));
    }

    fn contact(&mut self, point: Option<Point>) {
        self.at += 10_000;
        self.take(Event::Contact(ContactSample {
            at: Micros(self.at),
            contact: point,
        }));
    }

    fn key(&mut self, boot: bool, power: bool) {
        self.at += 1_000;
        self.take(Event::Keys(KeySample {
            at: Micros(self.at),
            boot_closed: boot,
            power_closed: power,
        }));
    }

    fn input(&mut self) {
        let kind = self.byte();
        let value = self.byte();
        match kind % 16 {
            0..=3 => {
                let clockwise = kind & 0x10 == 0;
                for _ in 0..(value % 8 + 1) {
                    self.knob(clockwise, !clockwise);
                }
                for _ in 0..(value / 8 % 40 + 1) {
                    self.knob(false, false);
                }
            }
            4 => self.knob(value & 1 == 1, value & 2 == 2),
            5 => {
                let point = Point {
                    x: u16::from(self.byte()) * 2,
                    y: u16::from(self.byte()) * 2,
                };
                for _ in 0..(value % 80) {
                    self.contact(Some(point));
                }
                self.contact(None);
            }
            6 => {
                let step = i32::from(value % 32) - 16;
                let mut point = CENTER;
                for _ in 0..10 {
                    self.contact(Some(point));
                    let x = i32::from(point.x) + if kind & 0x10 == 0 { step } else { 0 };
                    let y = i32::from(point.y) + if kind & 0x10 == 0 { 0 } else { step };
                    point = Point {
                        x: u16::try_from(x).unwrap_or(point.x),
                        y: u16::try_from(y).unwrap_or(point.y),
                    };
                }
                self.contact(None);
            }
            7 => {
                let clockwise = value & 1 == 1;
                for _ in 0..(value % 4 + 1) {
                    self.contact(Some(CENTER));
                    for _ in 0..4 {
                        self.knob(clockwise, !clockwise);
                    }
                    for _ in 0..30 {
                        self.knob(false, false);
                    }
                }
                self.contact(None);
            }
            8 => {
                self.at += u64::from(value) * 100;
                self.take(Event::ContactLost(Micros(self.at)));
            }
            9 => {
                let (boot, power) = (value & 1 == 1, value & 2 == 2);
                for _ in 0..(value / 4 % 60 + 1) {
                    self.key(boot, power);
                }
                for _ in 0..5 {
                    self.key(false, false);
                }
            }
            10 => {
                self.at += u64::from(value) * 50_000;
                self.take(Event::Tick(Micros(self.at)));
            }
            11 => {
                if self.linked {
                    self.link_down();
                } else {
                    self.link_up();
                }
            }
            12 => self.answer(),
            13 => {
                self.at += 1_000;
                let at = Micros(self.at);
                let event = match value % 8 {
                    0 => Event::Selected,
                    1 => Event::Time {
                        seconds: 1_700_000_000 + u64::from(self.byte()) * 86_400,
                        offset_minutes: i16::from(self.byte() as i8) * 5,
                        at,
                    },
                    2 => Event::NetworkTime {
                        seconds: 1_700_000_000 + u64::from(self.byte()) * 86_400,
                        at,
                    },
                    3 => Event::Motion(at),
                    4 => {
                        let lowest = i16::from(self.byte() as i8);
                        let highest = lowest + 1 + i16::from(self.byte());
                        match Dial::new(b"Volume", lowest, highest, lowest) {
                            Ok(dial) => Event::DialOpened(dial),
                            Err(fault) => panic!("the dial is valid: {fault:?}"),
                        }
                    }
                    5 => Event::DialSet(i16::from(self.byte() as i8) * 4),
                    6 => Event::DialClosed,
                    _ => Event::HostLeft,
                };
                self.take(event);
            }
            14 => {
                self.at = self.at.saturating_sub(u64::from(value) * 10);
                self.take(Event::Tick(Micros(self.at)));
            }
            _ => self.contact(Some(CENTER)),
        }
        if value & 0x80 == 0x80 {
            self.answer();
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
        panic!("the link answered {LONGEST_DRAIN} reports and another waits");
    }
}

fuzz_target!(|data: &[u8]| {
    let rich = rich();
    let profile = if data.first().is_some_and(|byte| byte & 1 == 1) {
        &rich
    } else {
        &DESK
    };
    let mut run = Run {
        app: App::new(TUNING, profile.home(), Settings::DEFAULT).with_radios(Radios::BOTH),
        profile,
        data,
        read: 1,
        at: START,
        linked: false,
        in_flight: false,
        owed: Vec::new(),
        host: [None; 3],
        dial: false,
    };
    let mut inputs = 0;
    while run.read < data.len() && inputs < MOST_INPUTS {
        run.input();
        inputs += 1;
    }
    run.settle();
    for last in run.host.into_iter().flatten() {
        assert!(
            last.is_released(),
            "the host holds {last:?} after every input lifted"
        );
    }
    if let View::Layer(layer) = run.app.view() {
        assert!(
            profile
                .layer(layer)
                .is_none_or(|shown| !shown.is_temporary()),
            "the temporary layer {layer} stayed through a quiet period"
        );
    }
});

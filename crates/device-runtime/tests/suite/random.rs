use device_core::{
    binding::{Action, Hold, KnobFeel, Layer, LayerChange, Macro, Name, Profile, Trigger},
    hid::{
        Axis, ConsumerReport, ConsumerUsage, KeyCode, KeyboardReport, Modifiers, PointerReport,
        Report, ReportId,
    },
    input::contact::Point,
    mqtt::{EventType, Status},
    registry::DESK,
    settings::RadioHost,
    update,
};
use device_preview::{
    bench,
    board::{Incoming, Key, Output, Turn},
};
use device_runtime::ports::LinkLost;
use host_link::message::{DialLabel, ImageChunk, Level, Message, Offset};
use std::io;

const SEEDS: u64 = 4;
const INPUTS: usize = 120;
const SETTLE_US: u64 = 6_000_000;
const CENTER: Point = Point { x: 233, y: 233 };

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

    fn point(&mut self) -> Point {
        Point {
            x: u16::try_from(self.below(466)).unwrap_or(233),
            y: u16::try_from(self.below(466)).unwrap_or(233),
        }
    }
}

fn name(text: &str) -> Name {
    Name::new(text).unwrap_or_else(|| unreachable!("the test names are valid"))
}

fn undo() -> KeyboardReport {
    KeyboardReport::chord(Modifiers::LEFT_GUI, &[KeyCode::Z])
        .unwrap_or_else(|| unreachable!("undo is a chord"))
}

fn wheel(lines: i32) -> PointerReport {
    PointerReport {
        wheel: Axis::clamped(lines),
        ..PointerReport::RELEASED
    }
}

fn hold(moves: KeyCode) -> Action {
    Action::Hold(
        Hold::new(Modifiers::LEFT_GUI, KeyCode::TAB, moves)
            .unwrap_or_else(|| unreachable!("the test hold names a modifier")),
    )
}

fn varied() -> Profile {
    let home = Layer::new(name("Home"))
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
        .bind(Trigger::SwipeRight, Action::Layer(LayerChange::Previous));
    let quick = Layer::new(name("Quick"))
        .temporary()
        .with_feel(
            KnobFeel::new(false, 1, true)
                .unwrap_or(KnobFeel::PLAIN)
                .accelerated(),
        )
        .bind(Trigger::Clockwise, Action::Assistant(EventType::Clockwise))
        .bind(
            Trigger::Counterclockwise,
            Action::Assistant(EventType::Counterclockwise),
        )
        .bind(Trigger::Tap, Action::Assistant(EventType::Tap))
        .bind(Trigger::DoubleTap, Action::Pointer(wheel(-2)))
        .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next));
    let macros: Vec<Macro> = Macro::new(&[
        Report::Keyboard(undo()),
        Report::Consumer(ConsumerReport::pressed(ConsumerUsage::PLAY_PAUSE)),
    ])
    .into_iter()
    .collect();
    Profile::new(name("Varied"), &[home, quick], &macros, 0)
        .unwrap_or_else(|fault| unreachable!("the varied profile is valid: {fault:?}"))
}

fn image_start() -> Vec<u8> {
    let mut image = Vec::from([0_u8; update::PREFIX_BYTES + 64]);
    let length = u32::try_from(update::DESCRIPTOR_BYTES).unwrap_or(u32::MAX);
    let mut place = |at: usize, bytes: &[u8]| {
        if let Some(target) = image.get_mut(at..at + bytes.len()) {
            target.copy_from_slice(bytes);
        }
    };
    place(0, &[update::IMAGE_MAGIC]);
    place(update::SEGMENT_COUNT_AT, &[1]);
    place(update::CHIP_AT, &update::ESP32P4.to_le_bytes());
    place(
        update::HEADER_BYTES + update::SEGMENT_LENGTH_AT,
        &length.to_le_bytes(),
    );
    place(
        update::HEADER_BYTES + update::SEGMENT_HEADER_BYTES,
        &update::DESCRIPTOR_MAGIC.to_le_bytes(),
    );
    image
}

struct Trace {
    outputs: Vec<Output>,
    sent: Vec<Report>,
    frames: usize,
}

fn trace(profile: Profile, seed: u64) -> io::Result<Trace> {
    bench!(rig, bench, profile);
    let mut random = Random(seed);
    let mut linked = false;
    let mut radio = false;
    let image = image_start();
    let open_update = Message::Update {
        length: u32::try_from(image.len() * 4).unwrap_or(u32::MAX),
    };
    for _ in 0..INPUTS {
        match random.below(24) {
            0..=5 => {
                let turn = if random.chance(50) {
                    Turn::Clockwise
                } else {
                    Turn::Counterclockwise
                };
                for _ in 0..random.between(1, 5) {
                    bench.detent(turn)?;
                    bench.advance_us(random.between(1_000, 60_000))?;
                }
            }
            6 => bench.press(if random.chance(50) {
                Key::Boot
            } else {
                Key::Power
            })?,
            7 | 8 => {
                let point = if random.chance(60) {
                    CENTER
                } else {
                    random.point()
                };
                bench.rest(point, random.between(10_000, 800_000))?;
                bench.lift()?;
            }
            9 => {
                let to = random.point();
                bench.swipe(CENTER, to, random.between(50_000, 300_000))?;
            }
            10 => {
                bench.finger(Some(CENTER));
                bench.advance_us(30_000)?;
                for _ in 0..random.between(1, 3) {
                    bench.detent(Turn::Clockwise)?;
                    bench.advance_us(20_000)?;
                }
                bench.lift()?;
            }
            11 => {
                linked = !linked;
                bench.link(linked)?;
            }
            12 => {
                radio = !radio;
                bench.radio(radio)?;
            }
            13 => {
                let host = match random.below(3) {
                    0 => RadioHost::First,
                    1 => RadioHost::Second,
                    _ => RadioHost::Third,
                };
                bench.radio_host(host, random.chance(50))?;
            }
            14 => bench.network(random.chance(60))?,
            15 => bench.broker(random.chance(60))?,
            16 => bench.assistant(if random.chance(70) {
                Status::Online
            } else {
                Status::Offline
            })?,
            17 => {
                let line = match random.below(7) {
                    0 => "help",
                    1 => "info",
                    2 => "wifi status",
                    3 => "wifi join bench-net\tbench-passphrase",
                    4 => "broker 192.0.2.10:1883\tknob\tbench-secret",
                    5 => "broker status",
                    _ => "broker forget",
                };
                bench.type_line(line)?;
            }
            18 => bench.host(if random.chance(60) {
                Incoming::Arrive
            } else {
                Incoming::Leave
            })?,
            19 => {
                let message = match random.below(5) {
                    0 => Message::Hello,
                    1 => Message::Volume {
                        level: Level::new(u8::try_from(random.below(101)).unwrap_or(50))
                            .unwrap_or(Level::FULL),
                        muted: random.chance(30),
                    },
                    2 => Message::Time {
                        seconds: random.between(1_700_000_000, 4_000_000_000),
                        offset: Offset::new(
                            i16::try_from(random.below(1_561)).map_or(0, |minutes| minutes - 720),
                        )
                        .unwrap_or_else(|| unreachable!("the offset lies within a day")),
                    },
                    3 => Message::Dial {
                        lowest: 0,
                        highest: 10,
                        value: 5,
                        label: DialLabel::new(b"Volume")
                            .unwrap_or_else(|| unreachable!("the label is valid")),
                    },
                    _ => {
                        if random.chance(50) {
                            Message::Set {
                                value: i16::try_from(random.below(12)).unwrap_or(0),
                            }
                        } else {
                            Message::Close
                        }
                    }
                };
                bench.host(Incoming::Arrive)?;
                bench.host_sends(&message)?;
            }
            20 => {
                bench.host(Incoming::Arrive)?;
                bench.host_sends(&open_update)?;
                bench.host_sends(&Message::Chunk {
                    offset: 0,
                    bytes: ImageChunk::new(&image)
                        .unwrap_or_else(|| unreachable!("the chunk fits a message")),
                })?;
                bench.host(Incoming::Leave)?;
            }
            21 => {
                if linked {
                    bench.prompt = false;
                    let (cable, wireless) = (bench.sent.len(), bench.radio_sent.len());
                    bench.detent(Turn::Clockwise)?;
                    if bench.sent.len() > cable {
                        bench.answer(Err(LinkLost))?;
                    }
                    if bench.radio_sent.len() > wireless {
                        bench.answer_radio(Ok(()))?;
                    }
                    bench.prompt = true;
                    linked = false;
                    bench.link(false)?;
                }
            }
            22 => bench.step_back_us(random.between(1, 3_000)),
            _ => bench.advance_us(random.between(1_000, 3_000_000))?,
        }
    }
    bench.finger(None);
    if radio {
        bench.radio(false)?;
    }
    if !linked {
        bench.link(true)?;
    }
    bench.advance_us(SETTLE_US)?;
    Ok(Trace {
        outputs: bench.outputs.clone(),
        sent: bench.sent.clone(),
        frames: bench.frames.len(),
    })
}

fn check(profile: fn() -> Profile, seed: u64) -> io::Result<usize> {
    let first = trace(profile(), seed)?;
    let second = trace(profile(), seed)?;
    assert!(
        first.outputs == second.outputs,
        "seed {seed}: two runs of one seed gave other outputs"
    );
    for id in ReportId::ALL {
        if let Some(last) = first.sent.iter().rev().find(|report| report.id() == id) {
            assert!(
                last.is_released(),
                "seed {seed}: the cable link ended with {last:?} of {id:?} down"
            );
        }
    }
    Ok(first.frames)
}

#[test]
fn random_inputs_keep_the_tasks_quiet_and_their_log_fixed_and_leave_no_key_down() -> io::Result<()>
{
    let mut frames = 0;
    for seed in 0..SEEDS {
        frames += check(|| DESK, seed)?;
        frames += check(varied, seed ^ 0xB0A5)?;
    }
    assert!(
        frames > usize::try_from(SEEDS).unwrap_or(usize::MAX) * 10,
        "the runs showed {frames} frames, too few to reach the screens"
    );
    Ok(())
}

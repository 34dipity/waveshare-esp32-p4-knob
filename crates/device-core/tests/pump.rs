use device_core::{
    hid::{
        Axis, ConsumerReport, ConsumerUsage, KeyCode, KeyboardReport, Modifiers, PointerReport,
        Report, ReportId,
    },
    pump::ReportPump,
};

const LONGEST_RUN: u8 = 4;
const VOLUME_UP: Report =
    Report::Consumer(ConsumerReport::pressed(ConsumerUsage::VOLUME_INCREMENT));
const VOLUME_DOWN: Report =
    Report::Consumer(ConsumerReport::pressed(ConsumerUsage::VOLUME_DECREMENT));
const MUTE: Report = Report::Consumer(ConsumerReport::pressed(ConsumerUsage::MUTE));
const CONSUMER_RELEASE: Report = Report::released(ReportId::Consumer);
const KEYBOARD_RELEASE: Report = Report::released(ReportId::Keyboard);
const POINTER_RELEASE: Report = Report::released(ReportId::Pointer);

fn undo() -> Report {
    Report::Keyboard(
        KeyboardReport::chord(Modifiers::LEFT_GUI, &[KeyCode::Z])
            .unwrap_or(KeyboardReport::RELEASED),
    )
}

fn scroll(lines: i32) -> Report {
    Report::Pointer(PointerReport {
        wheel: Axis::clamped(lines),
        ..PointerReport::RELEASED
    })
}

fn pump() -> ReportPump {
    ReportPump::new(LONGEST_RUN)
}

fn drain(mut pump: ReportPump) -> (ReportPump, Vec<Report>) {
    let mut sent = Vec::new();
    for _ in 0..1_000 {
        let (next, report) = pump.next();
        pump = next;
        match report {
            Some(report) => sent.push(report),
            None => break,
        }
    }
    (pump, sent)
}

#[test]
fn an_idle_pump_has_nothing_to_send() {
    let pump = pump();
    assert!(pump.is_idle());
    assert_eq!(pump.next(), (pump, None));
    assert_eq!(pump.dropped(), 0);
}

#[test]
fn a_stroke_goes_out_as_a_press_and_its_release() {
    let pump = pump().stroke(VOLUME_UP);
    assert!(!pump.is_idle());
    let (pump, first) = pump.next();
    assert_eq!(first, Some(VOLUME_UP));
    assert!(!pump.is_idle());
    let (pump, second) = pump.next();
    assert_eq!(second, Some(CONSUMER_RELEASE));
    assert!(pump.is_idle());
    assert_eq!(pump.next().1, None);
}

#[test]
fn strokes_keep_their_order_across_report_kinds() {
    let pump = pump().stroke(VOLUME_UP).stroke(undo()).stroke(scroll(-3));
    let (pump, sent) = drain(pump);
    assert_eq!(
        sent,
        [
            VOLUME_UP,
            CONSUMER_RELEASE,
            undo(),
            KEYBOARD_RELEASE,
            scroll(-3),
            POINTER_RELEASE
        ]
    );
    assert!(pump.is_idle());
}

#[test]
fn equal_strokes_each_keep_their_own_press_and_release() {
    let pump = pump().stroke(VOLUME_UP).stroke(VOLUME_UP).stroke(VOLUME_UP);
    let (pump, sent) = drain(pump);
    assert_eq!(
        sent,
        [
            VOLUME_UP,
            CONSUMER_RELEASE,
            VOLUME_UP,
            CONSUMER_RELEASE,
            VOLUME_UP,
            CONSUMER_RELEASE
        ]
    );
    assert_eq!(pump.dropped(), 0);
}

#[test]
fn a_run_of_equal_strokes_stops_at_its_limit() {
    let mut pump = pump();
    for _ in 0..usize::from(LONGEST_RUN) + 3 {
        pump = pump.stroke(VOLUME_UP);
    }
    assert_eq!(pump.dropped(), 3);
    let (pump, sent) = drain(pump);
    assert_eq!(sent.len(), usize::from(LONGEST_RUN) * 2);
    assert!(pump.is_idle());
    assert_eq!(pump.dropped(), 3);
}

#[test]
fn a_pump_whose_runs_hold_no_stroke_drops_each_stroke() {
    let pump = ReportPump::new(0).stroke(VOLUME_UP).stroke(VOLUME_DOWN);
    assert_eq!(pump.dropped(), 2);
    let (pump, sent) = drain(pump);
    assert_eq!(sent, []);
    assert!(pump.is_idle());
}

#[test]
fn a_run_takes_one_slot_and_a_new_run_starts_after_another_stroke() {
    let mut pump = pump();
    for stroke in [VOLUME_UP, VOLUME_UP, VOLUME_DOWN, VOLUME_UP] {
        pump = pump.stroke(stroke);
    }
    let (_, sent) = drain(pump);
    let presses: Vec<Report> = sent
        .into_iter()
        .filter(|report| !report.is_released())
        .collect();
    assert_eq!(presses, [VOLUME_UP, VOLUME_UP, VOLUME_DOWN, VOLUME_UP]);
}

#[test]
fn a_full_queue_drops_the_newest_stroke() {
    let mut pump = pump();
    let cycle = [VOLUME_UP, VOLUME_DOWN, MUTE];
    for index in 0..ReportPump::SLOTS + 2 {
        pump = pump.stroke(cycle[index % cycle.len()]);
    }
    assert_eq!(pump.dropped(), 2);
    let (pump, sent) = drain(pump);
    assert_eq!(sent.len(), ReportPump::SLOTS * 2);
    assert_eq!(sent.first(), Some(&VOLUME_UP));
    assert_eq!(sent.get(sent.len() - 2), Some(&VOLUME_DOWN));
    assert!(pump.is_idle());
}

#[test]
fn a_stroke_that_equals_the_last_waiting_run_joins_a_full_queue() {
    let mut pump = pump();
    let cycle = [VOLUME_UP, VOLUME_DOWN];
    for index in 0..ReportPump::SLOTS {
        pump = pump.stroke(cycle[index % cycle.len()]);
    }
    let pump = pump.stroke(VOLUME_UP).stroke(VOLUME_DOWN);
    assert_eq!(pump.dropped(), 1);
    let (_, sent) = drain(pump);
    assert_eq!(sent.len(), (ReportPump::SLOTS + 1) * 2);
}

#[test]
fn room_returns_as_the_link_takes_reports() {
    let mut pump = pump();
    for _ in 0..LONGEST_RUN {
        pump = pump.stroke(MUTE);
    }
    let (next, first) = pump.next();
    assert_eq!(first, Some(MUTE));
    let pump = next.stroke(MUTE);
    assert_eq!(pump.dropped(), 0);
    let (_, sent) = drain(pump);
    assert_eq!(sent.first(), Some(&CONSUMER_RELEASE));
    assert_eq!(sent.len(), 1 + usize::from(LONGEST_RUN) * 2);
}

#[test]
fn a_release_report_is_no_stroke() {
    let pump = pump()
        .stroke(CONSUMER_RELEASE)
        .stroke(KEYBOARD_RELEASE)
        .stroke(POINTER_RELEASE);
    assert!(pump.is_idle());
    assert_eq!(pump.dropped(), 0);
    assert_eq!(pump.next().1, None);
}

#[test]
fn a_reset_forgets_waiting_strokes_and_the_owed_release() {
    let pump = pump().stroke(VOLUME_UP).stroke(undo());
    let (pump, first) = pump.next();
    assert_eq!(first, Some(VOLUME_UP));
    let pump = pump.reset();
    assert!(pump.is_idle());
    assert_eq!(pump.next().1, None);
    let (_, sent) = drain(pump.stroke(MUTE));
    assert_eq!(sent, [MUTE, CONSUMER_RELEASE]);
}

#[test]
fn owing_every_release_sends_each_identifier_before_any_stroke() {
    let pump = pump().stroke(VOLUME_UP).release_all();
    assert!(!pump.is_idle());
    let (pump, sent) = drain(pump);
    assert_eq!(
        sent,
        [
            KEYBOARD_RELEASE,
            CONSUMER_RELEASE,
            POINTER_RELEASE,
            VOLUME_UP,
            CONSUMER_RELEASE
        ]
    );
    assert!(pump.is_idle());
}

#[test]
fn owing_every_release_twice_sends_each_identifier_once() {
    let (pump, sent) = drain(pump().release_all().release_all());
    assert_eq!(sent, [KEYBOARD_RELEASE, CONSUMER_RELEASE, POINTER_RELEASE]);
    assert!(pump.is_idle());
}

#[test]
fn a_press_before_every_release_is_owed_keeps_one_release_of_its_identifier() {
    let (pump, press) = pump().stroke(scroll(2)).next();
    assert_eq!(press, Some(scroll(2)));
    let (_, sent) = drain(pump.release_all());
    assert_eq!(sent, [KEYBOARD_RELEASE, CONSUMER_RELEASE, POINTER_RELEASE]);
}

#[test]
fn a_reset_forgets_every_owed_release() {
    let (pump, first) = pump().release_all().next();
    assert_eq!(first, Some(KEYBOARD_RELEASE));
    let pump = pump.reset();
    assert!(pump.is_idle());
    assert_eq!(pump.next().1, None);
}

#[test]
fn every_press_is_followed_at_once_by_the_release_of_its_identifier() {
    let strokes = [VOLUME_UP, VOLUME_DOWN, MUTE, undo(), scroll(1), scroll(-1)];
    let mut state = 0x2545_F491_u32;
    let mut pump = pump();
    let mut sent = Vec::new();
    for _ in 0..5_000 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let choice = usize::try_from(state >> 24).unwrap_or(0);
        if choice % 3 == 0 {
            let (next, report) = pump.next();
            pump = next;
            sent.extend(report);
        } else {
            pump = pump.stroke(strokes[choice % strokes.len()]);
        }
    }
    let (pump, rest) = drain(pump);
    sent.extend(rest);
    assert!(pump.is_idle());
    assert!(sent.len() > 1_000);
    assert_eq!(sent.len() % 2, 0);
    for pair in sent.chunks(2) {
        let (press, release) = (pair[0], pair[1]);
        assert!(!press.is_released());
        assert_eq!(release, Report::released(press.id()));
    }
}

const GUI: Modifiers = Modifiers::LEFT_GUI;
const ALT: Modifiers = Modifiers::LEFT_ALT;

fn keys(modifiers: Modifiers, keys: &[KeyCode]) -> Report {
    Report::Keyboard(KeyboardReport::chord(modifiers, keys).unwrap_or(KeyboardReport::RELEASED))
}

fn held(pump: ReportPump, modifiers: Modifiers, key: KeyCode) -> ReportPump {
    let (pump, queued) = pump.held_stroke(modifiers, key);
    assert!(queued, "the stroke of the hold found no room");
    pump
}

#[test]
fn the_first_stroke_of_a_hold_sends_its_modifiers_alone_and_keeps_them_down() {
    let (pump, sent) = drain(held(pump(), GUI, KeyCode::TAB));
    assert_eq!(
        sent,
        [keys(GUI, &[]), keys(GUI, &[KeyCode::TAB]), keys(GUI, &[])]
    );
    assert!(pump.is_idle(), "a hold between two strokes sends nothing");
    let (pump, sent) = drain(pump.let_go());
    assert_eq!(sent, [KEYBOARD_RELEASE]);
    assert!(pump.is_idle());
    assert_eq!(
        drain(pump.let_go()).1,
        [],
        "a second end sent a second release"
    );
}

#[test]
fn further_strokes_of_a_hold_send_their_key_under_the_modifiers_that_stayed_down() {
    let pump = held(pump(), GUI, KeyCode::TAB);
    let pump = held(pump, GUI, KeyCode::LEFT_ARROW);
    let (pump, sent) = drain(held(pump, GUI, KeyCode::LEFT_ARROW));
    assert_eq!(
        sent,
        [
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::TAB]),
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::LEFT_ARROW]),
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::LEFT_ARROW]),
            keys(GUI, &[]),
        ]
    );
    let (_, sent) = drain(held(pump, GUI, KeyCode::TAB));
    assert_eq!(
        sent,
        [keys(GUI, &[KeyCode::TAB]), keys(GUI, &[])],
        "a stroke after a pause sent its modifiers alone again"
    );
}

#[test]
fn the_end_of_a_hold_follows_every_stroke_that_waits() {
    let pump = held(pump(), GUI, KeyCode::TAB);
    let (pump, sent) = drain(held(pump, GUI, KeyCode::LEFT_ARROW).let_go());
    assert_eq!(
        sent,
        [
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::TAB]),
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::LEFT_ARROW]),
            KEYBOARD_RELEASE,
        ]
    );
    assert!(pump.is_idle());

    let (pump, first) = held(pump, GUI, KeyCode::TAB).next();
    let (pump, second) = pump.next();
    assert_eq!(
        (first, second),
        (Some(keys(GUI, &[])), Some(keys(GUI, &[KeyCode::TAB])))
    );
    let (pump, sent) = drain(pump.let_go());
    assert_eq!(
        sent,
        [KEYBOARD_RELEASE],
        "an end during the press of the last stroke lifts the key and the modifiers together"
    );

    let mut shared = pump;
    for _ in 0..3 {
        shared = held(shared, GUI, KeyCode::TAB);
    }
    let (_, sent) = drain(shared.let_go());
    assert_eq!(
        sent,
        [
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::TAB]),
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::TAB]),
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::TAB]),
            KEYBOARD_RELEASE,
        ],
        "the end has to follow the last of the equal strokes that share a slot"
    );
}

#[test]
fn two_holds_reach_the_link_with_a_release_between_them() {
    let pump = held(pump(), GUI, KeyCode::TAB).let_go();
    let (pump, sent) = drain(held(pump, GUI, KeyCode::TAB));
    assert_eq!(
        sent,
        [
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::TAB]),
            KEYBOARD_RELEASE,
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::TAB]),
            keys(GUI, &[]),
        ]
    );
    let (_, sent) = drain(pump.let_go());
    assert_eq!(sent, [KEYBOARD_RELEASE]);
}

#[test]
fn a_stroke_of_another_kind_ends_a_hold_before_it_leaves() {
    for other in [VOLUME_UP, undo(), scroll(1)] {
        let (pump, sent) = drain(held(pump(), GUI, KeyCode::TAB).stroke(other));
        assert_eq!(
            sent,
            [
                keys(GUI, &[]),
                keys(GUI, &[KeyCode::TAB]),
                KEYBOARD_RELEASE,
                other,
                Report::released(other.id()),
            ],
            "{other:?}"
        );
        assert_eq!(drain(pump.let_go()).1, [], "{other:?}");

        let (pump, _) = drain(held(pump, GUI, KeyCode::TAB));
        let (_, sent) = drain(pump.stroke(other));
        assert_eq!(
            sent,
            [KEYBOARD_RELEASE, other, Report::released(other.id())],
            "{other:?}"
        );
    }
}

#[test]
fn a_hold_with_other_modifiers_ends_the_earlier_hold() {
    let pump = held(pump(), GUI, KeyCode::TAB);
    let (_, sent) = drain(held(pump, ALT, KeyCode::TAB));
    assert_eq!(
        sent,
        [
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::TAB]),
            KEYBOARD_RELEASE,
            keys(ALT, &[]),
            keys(ALT, &[KeyCode::TAB]),
            keys(ALT, &[]),
        ]
    );
}

#[test]
fn equal_strokes_of_a_hold_share_a_slot_up_to_the_limit() {
    let mut pump = pump();
    let mut queued = Vec::new();
    for _ in 0..usize::from(LONGEST_RUN) + 2 {
        let (next, found) = pump.held_stroke(GUI, KeyCode::TAB);
        pump = next;
        queued.push(found);
    }
    assert_eq!(queued, [true, true, true, true, false, false]);
    assert_eq!(pump.dropped(), 2);
    let (_, sent) = drain(pump);
    assert_eq!(sent.len(), 1 + 2 * usize::from(LONGEST_RUN));
}

#[test]
fn a_stroke_of_a_hold_without_room_sends_nothing() {
    let mut pump = pump();
    for index in 0..ReportPump::SLOTS {
        pump = pump.stroke(if index % 2 == 0 {
            VOLUME_UP
        } else {
            VOLUME_DOWN
        });
    }
    let (pump, queued) = pump.held_stroke(GUI, KeyCode::TAB);
    assert!(!queued);
    assert_eq!(pump.dropped(), 1);
    let (_, sent) = drain(pump);
    assert_eq!(sent.len(), 2 * ReportPump::SLOTS);
    assert!(
        sent.iter().all(|report| report.id() == ReportId::Consumer),
        "{sent:?}"
    );
}

#[test]
fn a_reset_forgets_a_hold() {
    let (pump, first) = held(pump(), GUI, KeyCode::TAB).next();
    assert_eq!(first, Some(keys(GUI, &[])));
    let pump = pump.reset();
    assert!(pump.is_idle());
    assert_eq!(
        drain(pump.let_go()).1,
        [],
        "a forgotten hold owed a release"
    );
    let (pump, sent) = drain(held(pump, GUI, KeyCode::TAB));
    assert_eq!(
        sent.first(),
        Some(&keys(GUI, &[])),
        "a hold after a reset has to send its modifiers again"
    );
    let (pump, sent) = drain(pump.reset().release_all());
    assert_eq!(sent, [KEYBOARD_RELEASE, CONSUMER_RELEASE, POINTER_RELEASE]);
    assert_eq!(drain(pump.let_go()).1, []);
}

#[test]
fn owing_every_release_ends_a_hold() {
    let (pump, _) = drain(held(pump(), GUI, KeyCode::TAB));
    let (pump, sent) = drain(pump.release_all());
    assert_eq!(sent, [KEYBOARD_RELEASE, CONSUMER_RELEASE, POINTER_RELEASE]);
    let (pump, sent) = drain(held(pump, GUI, KeyCode::LEFT_ARROW));
    assert_eq!(
        sent,
        [
            keys(GUI, &[]),
            keys(GUI, &[KeyCode::LEFT_ARROW]),
            keys(GUI, &[])
        ]
    );

    let (pump, press) = held(pump, GUI, KeyCode::TAB).next();
    assert_eq!(press, Some(keys(GUI, &[KeyCode::TAB])));
    let (_, sent) = drain(pump.release_all());
    assert_eq!(
        sent,
        [KEYBOARD_RELEASE, CONSUMER_RELEASE, POINTER_RELEASE],
        "the release that a link asks for kept the modifiers of a hold down"
    );
}

#[test]
fn the_pump_names_the_modifiers_of_the_hold_that_a_stroke_can_join() {
    assert_eq!(pump().held(), Modifiers::NONE);
    let waiting = held(pump(), GUI, KeyCode::TAB);
    assert_eq!(waiting.held(), GUI, "a hold whose stroke waits");
    assert_eq!(waiting.let_go().held(), Modifiers::NONE);
    assert_eq!(waiting.stroke(VOLUME_UP).held(), Modifiers::NONE);
    assert_eq!(waiting.reset().held(), Modifiers::NONE);
    assert_eq!(held(waiting, ALT, KeyCode::TAB).held(), ALT);

    let (pressing, _) = waiting.next();
    let (pressing, press) = pressing.next();
    assert_eq!(press, Some(keys(GUI, &[KeyCode::TAB])));
    assert_eq!(pressing.held(), GUI, "a hold whose press is in flight");
    assert_eq!(pressing.let_go().held(), Modifiers::NONE);
    assert_eq!(pressing.release_all().held(), Modifiers::NONE);

    let (idle, _) = drain(waiting);
    assert_eq!(idle.held(), GUI, "a hold between two strokes");
    assert_eq!(idle.let_go().held(), Modifiers::NONE);
    assert_eq!(idle.stroke(VOLUME_UP).held(), Modifiers::NONE);
    assert_eq!(idle.release_all().held(), Modifiers::NONE);
    assert_eq!(idle.reset().held(), Modifiers::NONE);
}

#[test]
fn no_other_press_leaves_while_the_modifiers_of_a_hold_are_down() {
    let plain = [
        VOLUME_UP,
        keys(Modifiers::LEFT_CONTROL, &[KeyCode::TAB]),
        scroll(1),
    ];
    let held_keys = [KeyCode::TAB, KeyCode::LEFT_ARROW];
    let mut state = 0x1234_5678_u32;
    let mut pump = pump();
    let mut host = Host::default();
    let mut ends = 0;
    for _ in 0..8_000 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let choice = usize::try_from(state >> 20).unwrap_or(0);
        match choice % 8 {
            0..=3 => {
                let (next, report) = pump.next();
                pump = next;
                report.iter().for_each(|report| host.take(*report));
            }
            4 | 5 => {
                let modifiers = if (choice / 8) % 4 == 0 { ALT } else { GUI };
                let key = held_keys[(choice / 32) % held_keys.len()];
                pump = pump.held_stroke(modifiers, key).0;
            }
            6 if (choice / 8) % 2 == 0 => pump = pump.let_go(),
            6 => {
                let (next, rest) = drain(pump.let_go());
                pump = next;
                rest.iter().for_each(|report| host.take(*report));
                assert_eq!(host.pressed, None);
                assert_eq!(
                    host.down,
                    Modifiers::NONE,
                    "a modifier stayed down after the end of a hold"
                );
                ends += 1;
            }
            _ => pump = pump.stroke(plain[(choice / 8) % plain.len()]),
        }
    }
    assert!(host.holds > 100, "{}", host.holds);
    assert!(ends > 100, "{ends}");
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
                if alone.modifiers() == Modifiers::NONE {
                    assert_ne!(
                        self.down,
                        Modifiers::NONE,
                        "a release left with nothing down"
                    );
                } else {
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

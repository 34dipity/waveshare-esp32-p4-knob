use device_core::{
    input::contact::{
        ContactSample, Expect, Gesture, GestureTiming, Gestures, PULL_DOWN_BAND_PX, Panel, Point,
        Swipe,
    },
    time::Micros,
};

const TIMING: GestureTiming = GestureTiming {
    long_press_us: 500_000,
    double_tap_shortest_us: 40_000,
    double_tap_longest_us: 300_000,
    slop_px: 16,
    double_tap_reach_px: 166,
    swipe_px: 80,
};
const PANEL: Panel = Panel { diameter: 466 };
const PERIOD: u64 = 10_000;
const START: u64 = 50_000_000;
const TAP: u64 = 80_000;
const CENTER: Point = Point { x: 233, y: 233 };

const fn point(x: u16, y: u16) -> Point {
    Point { x, y }
}

struct Bench {
    gestures: Gestures,
    at: u64,
    await_double_tap: bool,
    long_press: bool,
    seen: Vec<Gesture>,
}

impl Bench {
    fn new(await_double_tap: bool) -> Self {
        Self {
            gestures: Gestures::new(TIMING, PANEL),
            at: START,
            await_double_tap,
            long_press: true,
            seen: Vec::new(),
        }
    }

    fn expect(&self) -> Expect {
        Expect {
            double_tap: self.await_double_tap,
            long_press: self.long_press,
        }
    }

    fn read(&mut self, contact: Option<Point>) -> Option<Gesture> {
        let (gestures, gesture) = self.gestures.sample(
            ContactSample {
                at: Micros(self.at),
                contact,
            },
            self.expect(),
        );
        self.gestures = gestures;
        self.seen.extend(gesture);
        gesture
    }

    fn press(&mut self, point: Point, micros: u64) -> Vec<u64> {
        self.drag(point, point, micros)
    }

    fn drag(&mut self, from: Point, to: Point, micros: u64) -> Vec<u64> {
        let mut completed = Vec::new();
        let steps = (micros / PERIOD).max(1);
        for step in 0..steps {
            let along = |start: u16, end: u16| {
                let travelled = (i64::from(end) - i64::from(start))
                    * i64::try_from(step).unwrap_or(0)
                    / i64::try_from(steps - 1).unwrap_or(1).max(1);
                u16::try_from(i64::from(start) + travelled).unwrap_or(start)
            };
            if self
                .read(Some(point(along(from.x, to.x), along(from.y, to.y))))
                .is_some()
            {
                completed.push(step * PERIOD);
            }
            self.at += PERIOD;
        }
        completed
    }

    fn release(&mut self) -> Option<Gesture> {
        let gesture = self.read(None);
        self.at += PERIOD;
        gesture
    }

    fn tap(&mut self, point: Point) -> Option<Gesture> {
        self.press(point, TAP);
        self.release()
    }

    fn wait(&mut self, micros: u64) -> Vec<u64> {
        let mut completed = Vec::new();
        let mut offset = 0;
        while offset < micros {
            offset += PERIOD;
            self.at += PERIOD;
            let (gestures, gesture) = self.gestures.advance(Micros(self.at), self.expect());
            self.gestures = gestures;
            if gesture.is_some() {
                completed.push(offset);
            }
            self.seen.extend(gesture);
        }
        completed
    }

    fn skip(&mut self, micros: i64) {
        self.at = self.at.saturating_add_signed(micros);
    }

    fn cancel(&mut self) {
        self.gestures = self.gestures.cancel();
    }

    fn settle(&mut self) -> Option<Gesture> {
        let (gestures, gesture) = self.gestures.settle();
        self.gestures = gestures;
        self.seen.extend(gesture);
        gesture
    }
}

#[test]
fn a_rest_counts_as_a_tap_where_the_screen_expects_no_long_press() {
    let mut bench = Bench::new(false);
    bench.long_press = false;
    assert_eq!(bench.press(CENTER, 400_000), []);
    assert_eq!(bench.wait(400_000), [], "a tick completed a long press");
    assert_eq!(bench.press(CENTER, 400_000), []);
    assert!(bench.gestures.resting());
    assert_eq!(bench.release(), Some(Gesture::Tap(CENTER)));
    assert_eq!(bench.seen, [Gesture::Tap(CENTER)]);
}

#[test]
fn a_finger_on_the_panel_and_a_waiting_tap_engage_the_recognizer() {
    let mut bench = Bench::new(true);
    assert!(!bench.gestures.engaged());
    bench.press(CENTER, TAP);
    assert!(bench.gestures.engaged());
    assert_eq!(bench.release(), None);
    assert!(bench.gestures.engaged(), "a tap that waits is no rest");
    assert_eq!(bench.wait(400_000).len(), 1);
    assert!(!bench.gestures.engaged());

    bench.press(point(5, 5), TAP);
    assert!(
        !bench.gestures.engaged(),
        "a contact off the panel engaged the recognizer"
    );
    bench.release();
    bench.press(CENTER, TAP);
    bench.cancel();
    assert!(!bench.gestures.engaged());
}

#[test]
fn settling_completes_a_tap_that_waits_for_a_second_tap_at_once() {
    let mut bench = Bench::new(true);
    assert_eq!(bench.tap(CENTER), None);
    assert_eq!(bench.settle(), Some(Gesture::Tap(CENTER)));
    assert_eq!(bench.wait(1_000_000), []);
    assert_eq!(bench.tap(CENTER), None);
    assert_eq!(bench.wait(400_000).len(), 1);
    assert_eq!(bench.seen, [Gesture::Tap(CENTER), Gesture::Tap(CENTER)]);
}

#[test]
fn a_contact_that_rests_through_a_settle_completes_nothing() {
    let mut bench = Bench::new(false);
    bench.press(CENTER, TAP);
    assert_eq!(bench.settle(), None);
    assert!(
        bench.gestures.resting(),
        "a settled contact still rests on the panel"
    );
    assert_eq!(bench.release(), None);

    bench.press(CENTER, 100_000);
    assert_eq!(bench.settle(), None);
    assert_eq!(bench.press(CENTER, 600_000), []);
    assert_eq!(bench.release(), None);

    bench.drag(point(300, 233), point(150, 233), 100_000);
    assert_eq!(bench.settle(), None);
    assert_eq!(bench.release(), None);
    assert_eq!(bench.wait(1_000_000), []);
    assert_eq!(bench.seen, []);
    assert_eq!(bench.tap(CENTER), Some(Gesture::Tap(CENTER)));
}

#[test]
fn the_second_contact_of_a_double_tap_completes_nothing_after_a_settle() {
    let mut bench = Bench::new(true);
    assert_eq!(bench.tap(CENTER), None);
    assert_eq!(bench.wait(100_000), []);
    bench.press(CENTER, TAP);
    assert_eq!(bench.settle(), None);
    assert_eq!(bench.release(), None);
    assert_eq!(bench.wait(1_000_000), []);
    assert_eq!(bench.seen, []);
}

#[test]
fn settling_without_a_contact_changes_nothing() {
    let mut bench = Bench::new(false);
    assert_eq!(bench.settle(), None);
    assert_eq!(bench.tap(CENTER), Some(Gesture::Tap(CENTER)));
    assert_eq!(bench.settle(), None);
    assert_eq!(bench.seen, [Gesture::Tap(CENTER)]);
}

#[test]
fn a_cancelled_contact_completes_nothing_when_its_finger_lifts() {
    let mut bench = Bench::new(false);
    bench.press(CENTER, TAP);
    assert!(bench.gestures.resting());
    bench.cancel();
    assert!(!bench.gestures.resting());
    assert_eq!(bench.release(), None);
    assert_eq!(bench.wait(1_000_000), []);

    bench.drag(point(300, 233), point(150, 233), 100_000);
    bench.cancel();
    assert_eq!(bench.release(), None);
    assert_eq!(bench.seen, []);
}

#[test]
fn a_cancelled_contact_never_becomes_a_long_press() {
    let mut bench = Bench::new(false);
    bench.press(CENTER, 400_000);
    bench.cancel();
    assert_eq!(bench.wait(1_000_000), []);
    assert_eq!(bench.seen, []);
}

#[test]
fn a_cancel_keeps_a_tap_that_waits_for_a_second_tap() {
    let mut bench = Bench::new(true);
    assert_eq!(bench.tap(CENTER), None);
    bench.cancel();
    assert_eq!(bench.wait(400_000).len(), 1);
    assert_eq!(bench.seen, [Gesture::Tap(CENTER)]);
}

#[test]
fn a_contact_begins_right_after_a_cancel() {
    let mut bench = Bench::new(false);
    bench.press(CENTER, TAP);
    bench.cancel();
    assert_eq!(bench.tap(CENTER), Some(Gesture::Tap(CENTER)));

    bench.press(point(5, 5), TAP);
    bench.cancel();
    assert_eq!(
        bench.tap(CENTER),
        Some(Gesture::Tap(CENTER)),
        "a contact off the panel outlived its cancel"
    );

    let mut bench = Bench::new(false);
    bench.cancel();
    assert_eq!(bench.tap(CENTER), Some(Gesture::Tap(CENTER)));
}

#[test]
fn the_panel_is_the_circle_inside_its_square() {
    for inside in [
        CENTER,
        point(233, 0),
        point(232, 465),
        point(0, 233),
        point(465, 232),
        point(0, 218),
        point(0, 247),
        point(68, 68),
        point(397, 397),
    ] {
        assert!(PANEL.contains(inside), "{inside:?}");
    }
    for outside in [
        point(0, 0),
        point(465, 465),
        point(0, 465),
        point(0, 217),
        point(0, 248),
        point(67, 67),
        point(398, 398),
        point(466, 233),
        point(233, 466),
        point(u16::MAX, u16::MAX),
    ] {
        assert!(!PANEL.contains(outside), "{outside:?}");
    }
}

#[test]
fn a_short_contact_completes_a_tap_at_its_first_point_on_release() {
    let mut bench = Bench::new(false);
    assert_eq!(bench.press(point(200, 240), TAP), []);
    assert_eq!(bench.release(), Some(Gesture::Tap(point(200, 240))));
    assert_eq!(bench.wait(1_000_000), []);
    assert_eq!(bench.seen, [Gesture::Tap(point(200, 240))]);
}

#[test]
fn a_resting_contact_becomes_one_long_press_while_it_lasts() {
    let mut bench = Bench::new(false);
    assert_eq!(
        bench.press(CENTER, 900_000),
        [u64::from(TIMING.long_press_us)]
    );
    assert_eq!(bench.release(), None);
    assert_eq!(bench.seen, [Gesture::LongPress(CENTER)]);
}

#[test]
fn a_contact_just_shorter_than_a_long_press_is_a_tap() {
    let mut bench = Bench::new(false);
    assert_eq!(bench.press(CENTER, u64::from(TIMING.long_press_us)), []);
    assert_eq!(bench.release(), Some(Gesture::Tap(CENTER)));
}

#[test]
fn a_silent_controller_still_completes_a_long_press() {
    let mut bench = Bench::new(false);
    bench.press(CENTER, 100_000);
    assert_eq!(bench.wait(600_000), [400_000]);
    assert_eq!(bench.release(), None);
    assert_eq!(bench.seen, [Gesture::LongPress(CENTER)]);
}

#[test]
fn a_contact_that_wanders_inside_the_slop_still_rests() {
    let mut bench = Bench::new(false);
    bench.drag(CENTER, point(233 + TIMING.slop_px, 233), TAP);
    assert_eq!(bench.release(), Some(Gesture::Tap(CENTER)));

    let mut bench = Bench::new(false);
    bench.drag(CENTER, point(233 + TIMING.slop_px + 1, 233), TAP);
    assert_eq!(bench.release(), None);
    assert_eq!(bench.seen, []);
}

#[test]
fn a_swipe_names_the_axis_and_direction_that_it_travels_most() {
    for (to, swipe) in [
        (point(333, 243), Swipe::Right),
        (point(133, 233), Swipe::Left),
        (point(223, 133), Swipe::Up),
        (point(233, 333), Swipe::Down),
    ] {
        let mut bench = Bench::new(false);
        assert_eq!(bench.drag(CENTER, to, 150_000), []);
        assert_eq!(bench.release(), Some(Gesture::Swipe(swipe)), "{to:?}");
    }
}

#[test]
fn a_swipe_down_from_the_band_along_the_top_pulls_down() {
    let last_in_band = PULL_DOWN_BAND_PX - 1;
    for (from, gesture) in [
        (point(233, 10), Gesture::PullDown),
        (point(233, last_in_band), Gesture::PullDown),
        (point(233, PULL_DOWN_BAND_PX), Gesture::Swipe(Swipe::Down)),
        (CENTER, Gesture::Swipe(Swipe::Down)),
    ] {
        let mut bench = Bench::new(false);
        let to = point(from.x, from.y + 160);
        assert_eq!(bench.drag(from, to, 150_000), []);
        assert_eq!(bench.release(), Some(gesture), "{from:?}");
    }
}

#[test]
fn a_swipe_from_the_band_in_another_direction_keeps_its_direction() {
    for (to, swipe) in [
        (point(333, 40), Swipe::Right),
        (point(133, 40), Swipe::Left),
    ] {
        let mut bench = Bench::new(false);
        bench.drag(point(233, 40), to, 150_000);
        assert_eq!(bench.release(), Some(Gesture::Swipe(swipe)), "{to:?}");
    }
}

#[test]
fn a_swipe_needs_its_full_distance_along_one_axis() {
    for (travel, swipes) in [(TIMING.swipe_px - 1, false), (TIMING.swipe_px, true)] {
        let mut bench = Bench::new(false);
        bench.drag(CENTER, point(233 + travel, 233), 150_000);
        assert_eq!(bench.release().is_some(), swipes, "travel {travel}");
        let mut bench = Bench::new(false);
        bench.drag(CENTER, point(233, 233 + travel), 150_000);
        assert_eq!(
            bench.release().is_some(),
            swipes,
            "downward travel {travel}"
        );
    }
    let mut bench = Bench::new(false);
    bench.drag(CENTER, point(233 + 70, 233 + 70), 150_000);
    assert_eq!(bench.release(), None);
}

#[test]
fn a_moving_contact_completes_no_long_press() {
    let mut bench = Bench::new(false);
    assert_eq!(bench.drag(CENTER, point(333, 233), 900_000), []);
    assert_eq!(bench.release(), Some(Gesture::Swipe(Swipe::Right)));
}

#[test]
fn a_contact_that_begins_outside_the_round_panel_completes_nothing() {
    let mut bench = Bench::new(false);
    bench.press(point(5, 5), TAP);
    assert_eq!(bench.release(), None);
    bench.drag(point(5, 5), CENTER, 900_000);
    assert_eq!(bench.release(), None);
    assert_eq!(bench.seen, []);
    assert_eq!(bench.tap(CENTER), Some(Gesture::Tap(CENTER)));
}

#[test]
fn without_a_double_tap_binding_two_taps_complete_at_once() {
    let mut bench = Bench::new(false);
    assert_eq!(bench.tap(CENTER), Some(Gesture::Tap(CENTER)));
    bench.wait(100_000);
    assert_eq!(bench.tap(CENTER), Some(Gesture::Tap(CENTER)));
}

#[test]
fn two_taps_inside_the_window_complete_one_double_tap() {
    let mut bench = Bench::new(true);
    assert_eq!(bench.tap(CENTER), None);
    assert_eq!(bench.wait(100_000), []);
    assert_eq!(bench.press(point(240, 230), TAP), []);
    assert_eq!(bench.release(), Some(Gesture::DoubleTap(point(240, 230))));
    assert_eq!(bench.wait(1_000_000), []);
    assert_eq!(bench.seen, [Gesture::DoubleTap(point(240, 230))]);
}

#[test]
fn a_second_tap_counts_from_the_shortest_double_tap_interval() {
    let shortest = u64::from(TIMING.double_tap_shortest_us);
    let mut bench = Bench::new(true);
    assert_eq!(bench.tap(CENTER), None);
    bench.wait(shortest - 2 * PERIOD);
    bench.press(CENTER, TAP);
    assert_eq!(
        bench.release(),
        None,
        "a contact before the shortest interval joins the first tap"
    );
    let mut bench = Bench::new(true);
    assert_eq!(bench.tap(CENTER), None);
    bench.wait(shortest - PERIOD);
    bench.press(CENTER, TAP);
    assert_eq!(bench.release(), Some(Gesture::DoubleTap(CENTER)));
}

#[test]
fn a_lone_tap_completes_when_the_double_tap_window_closes() {
    let mut bench = Bench::new(true);
    assert_eq!(bench.tap(CENTER), None);
    let completed = bench.wait(1_000_000);
    assert_eq!(completed.len(), 1);
    let waited = completed.first().copied().unwrap_or(0) + PERIOD;
    assert!(waited > u64::from(TIMING.double_tap_longest_us), "{waited}");
    assert!(
        waited <= u64::from(TIMING.double_tap_longest_us) + 2 * PERIOD,
        "{waited}"
    );
    assert_eq!(bench.seen, [Gesture::Tap(CENTER)]);
}

#[test]
fn a_second_tap_after_the_window_is_a_tap_of_its_own() {
    let mut bench = Bench::new(true);
    bench.tap(CENTER);
    bench.wait(400_000);
    assert_eq!(bench.seen, [Gesture::Tap(CENTER)]);
    assert_eq!(bench.tap(CENTER), None);
    bench.wait(400_000);
    assert_eq!(bench.seen, [Gesture::Tap(CENTER), Gesture::Tap(CENTER)]);
}

#[test]
fn a_second_tap_out_of_reach_completes_two_taps() {
    let far = point(233, 233 + TIMING.double_tap_reach_px + 1);
    let mut bench = Bench::new(true);
    bench.tap(CENTER);
    bench.wait(100_000);
    assert_eq!(bench.press(far, TAP), [0]);
    assert_eq!(bench.seen, [Gesture::Tap(CENTER)]);
    assert_eq!(bench.release(), None);
    bench.wait(400_000);
    assert_eq!(bench.seen, [Gesture::Tap(CENTER), Gesture::Tap(far)]);
}

#[test]
fn a_flicker_shorter_than_the_shortest_pause_stays_one_tap() {
    let mut bench = Bench::new(true);
    bench.press(CENTER, TAP);
    assert_eq!(bench.release(), None);
    assert_eq!(bench.wait(10_000), []);
    bench.press(CENTER, TAP);
    assert_eq!(bench.release(), None);
    bench.wait(400_000);
    assert_eq!(bench.seen, [Gesture::Tap(CENTER)]);
}

#[test]
fn a_second_contact_that_rests_becomes_a_long_press_alone() {
    let mut bench = Bench::new(true);
    bench.tap(CENTER);
    bench.wait(100_000);
    bench.press(CENTER, 900_000);
    assert_eq!(bench.release(), None);
    bench.wait(400_000);
    assert_eq!(bench.seen, [Gesture::LongPress(CENTER)]);
}

#[test]
fn a_consumed_contact_completes_nothing() {
    let mut bench = Bench::new(true);
    bench.press(CENTER, 100_000);
    bench.gestures = bench.gestures.consume();
    bench.press(CENTER, 900_000);
    assert_eq!(bench.release(), None);
    bench.wait(400_000);
    assert_eq!(bench.seen, []);
    bench.tap(CENTER);
    bench.wait(400_000);
    assert_eq!(bench.seen, [Gesture::Tap(CENTER)]);
}

#[test]
fn consuming_without_a_contact_changes_nothing() {
    let mut bench = Bench::new(false);
    bench.gestures = bench.gestures.consume();
    assert_eq!(bench.tap(CENTER), Some(Gesture::Tap(CENTER)));
}

#[test]
fn a_contact_rests_until_it_moves_or_lifts() {
    let mut bench = Bench::new(false);
    assert!(!bench.gestures.resting());
    bench.press(CENTER, 50_000);
    assert!(bench.gestures.resting());
    bench.drag(CENTER, point(300, 233), 50_000);
    assert!(!bench.gestures.resting());
    bench.release();
    assert!(!bench.gestures.resting());

    bench.press(point(5, 5), 50_000);
    assert!(!bench.gestures.resting());
    bench.release();

    bench.press(CENTER, 700_000);
    assert!(bench.gestures.resting());
}

#[test]
fn a_backward_timestamp_adds_no_time_to_a_long_press() {
    let mut bench = Bench::new(false);
    assert_eq!(bench.press(CENTER, 300_000), []);
    bench.skip(-5_000_000);
    assert_eq!(bench.press(CENTER, 400_000), [210_000]);
    assert_eq!(bench.seen, [Gesture::LongPress(CENTER)]);
}

#[test]
fn a_backward_timestamp_adds_no_time_to_the_double_tap_window() {
    let mut bench = Bench::new(true);
    bench.tap(CENTER);
    bench.wait(200_000);
    bench.skip(-5_000_000);
    assert_eq!(bench.wait(80_000), []);
    assert_eq!(bench.tap(CENTER), Some(Gesture::DoubleTap(CENTER)));
}

#[test]
fn a_contact_that_a_knob_step_used_holds_the_knob_until_it_ends() {
    let mut bench = Bench::new(false);
    assert!(!bench.gestures.holds());
    bench.press(CENTER, 50_000);
    assert!(bench.gestures.holds(), "a resting contact holds the knob");
    bench.gestures = bench.gestures.consume();
    bench.drag(CENTER, point(300, 233), 50_000);
    assert!(!bench.gestures.resting());
    assert!(
        bench.gestures.holds(),
        "a contact that a step used stopped holding when it moved"
    );
    assert_eq!(bench.release(), None);
    assert!(!bench.gestures.holds());

    bench.press(CENTER, 50_000);
    bench.gestures = bench.gestures.consume();
    bench.drag(CENTER, point(300, 233), 50_000);
    bench.cancel();
    assert!(
        !bench.gestures.holds(),
        "a lost contact still held the knob"
    );
    assert_eq!(bench.seen, []);
}

#[test]
fn a_contact_that_no_knob_step_used_holds_the_knob_while_it_rests_alone() {
    let mut bench = Bench::new(false);
    bench.drag(CENTER, point(300, 233), 50_000);
    assert!(!bench.gestures.holds());
    assert_eq!(bench.settle(), None);
    assert!(
        !bench.gestures.holds(),
        "a moving contact that a settle closed held the knob"
    );
    assert_eq!(bench.release(), None);

    bench.press(CENTER, 50_000);
    assert_eq!(bench.settle(), None);
    assert!(
        bench.gestures.holds(),
        "a settled contact that rests has to hold the knob"
    );
    bench.drag(CENTER, point(300, 233), 50_000);
    assert!(
        !bench.gestures.holds(),
        "a settled contact that no step used held the knob after it moved"
    );
}

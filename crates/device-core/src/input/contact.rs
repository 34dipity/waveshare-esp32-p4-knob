use crate::time::Micros;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

impl Point {
    const fn offset_to(self, other: Self) -> (i32, i32) {
        (
            other.x as i32 - self.x as i32,
            other.y as i32 - self.y as i32,
        )
    }

    const fn within(self, other: Self, reach_px: u16) -> bool {
        let (across, down) = self.offset_to(other);
        let reach = reach_px as i64;
        (across as i64) * (across as i64) + (down as i64) * (down as i64) <= reach * reach
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panel {
    pub diameter: u16,
}

impl Panel {
    #[must_use]
    pub const fn contains(self, point: Point) -> bool {
        let diameter = self.diameter as i64;
        let across = 2 * point.x as i64 - (diameter - 1);
        let down = 2 * point.y as i64 - (diameter - 1);
        across * across + down * down <= diameter * diameter
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContactSample {
    pub at: Micros,
    pub contact: Option<Point>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swipe {
    Up,
    Down,
    Left,
    Right,
}

pub const PULL_DOWN_BAND_PX: u16 = 70;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Tap(Point),
    DoubleTap(Point),
    LongPress(Point),
    Swipe(Swipe),
    PullDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expect {
    pub double_tap: bool,
    pub long_press: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GestureTiming {
    pub long_press_us: u32,
    pub double_tap_shortest_us: u32,
    pub double_tap_longest_us: u32,
    pub slop_px: u16,
    pub double_tap_reach_px: u16,
    pub swipe_px: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Contact {
    origin: Point,
    last: Point,
    held_us: u32,
    moved: bool,
    long_pressed: bool,
    consumed: bool,
    modifier: bool,
    second: bool,
}

impl Contact {
    const fn begun(origin: Point, last: Point, second: bool) -> Self {
        Self {
            origin,
            last,
            held_us: 0,
            moved: false,
            long_pressed: false,
            consumed: false,
            modifier: false,
            second,
        }
    }

    const fn rest(mut self, elapsed_us: u32, long_press_us: Option<u32>) -> (Self, bool) {
        self.held_us = self.held_us.saturating_add(elapsed_us);
        let completes = match long_press_us {
            Some(rest_us) => {
                !self.moved && !self.long_pressed && !self.consumed && self.held_us >= rest_us
            }
            None => false,
        };
        self.long_pressed = self.long_pressed || completes;
        (self, completes)
    }

    const fn swipe(self, swipe_px: u16) -> Option<Swipe> {
        let (across, down) = self.origin.offset_to(self.last);
        if across.abs() < swipe_px as i32 && down.abs() < swipe_px as i32 {
            None
        } else if across.abs() >= down.abs() {
            Some(if across.is_positive() {
                Swipe::Right
            } else {
                Swipe::Left
            })
        } else {
            Some(if down.is_positive() {
                Swipe::Down
            } else {
                Swipe::Up
            })
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Outside,
    Down(Contact),
    Waiting { tap: Point, waited_us: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gestures {
    timing: GestureTiming,
    panel: Panel,
    state: State,
    previous_at: Option<Micros>,
}

impl Gestures {
    #[must_use]
    pub const fn new(timing: GestureTiming, panel: Panel) -> Self {
        Self {
            timing,
            panel,
            state: State::Idle,
            previous_at: None,
        }
    }

    fn elapse(&mut self, at: Micros) -> u32 {
        let elapsed = self
            .previous_at
            .replace(at)
            .map_or(0, |previous| at.forward_since(previous));
        u32::try_from(elapsed).unwrap_or(u32::MAX)
    }

    #[must_use]
    pub fn sample(mut self, sample: ContactSample, expect: Expect) -> (Self, Option<Gesture>) {
        let elapsed_us = self.elapse(sample.at);
        let (state, gesture) = match (self.state, sample.contact) {
            (State::Idle, None) | (State::Outside, None) => (State::Idle, None),
            (State::Outside, Some(_)) => (State::Outside, None),
            (State::Idle, Some(point)) => (self.begin(point, point, false), None),
            (State::Down(contact), Some(point)) => self.hold(contact, point, elapsed_us, expect),
            (State::Down(contact), None) => self.lift(contact, expect.double_tap),
            (State::Waiting { tap, waited_us }, None) => {
                self.wait(tap, waited_us.saturating_add(elapsed_us))
            }
            (State::Waiting { tap, waited_us }, Some(point)) => {
                self.follow(tap, waited_us.saturating_add(elapsed_us), point)
            }
        };
        self.state = state;
        (self, gesture)
    }

    #[must_use]
    pub fn advance(mut self, at: Micros, expect: Expect) -> (Self, Option<Gesture>) {
        let elapsed_us = self.elapse(at);
        let (state, gesture) = match self.state {
            State::Idle | State::Outside => (self.state, None),
            State::Down(contact) => self.hold(contact, contact.last, elapsed_us, expect),
            State::Waiting { tap, waited_us } => {
                self.wait(tap, waited_us.saturating_add(elapsed_us))
            }
        };
        self.state = state;
        (self, gesture)
    }

    fn begin(&self, origin: Point, last: Point, second: bool) -> State {
        if self.panel.contains(last) {
            State::Down(Contact::begun(origin, last, second))
        } else {
            State::Outside
        }
    }

    fn hold(
        &self,
        mut contact: Contact,
        point: Point,
        elapsed_us: u32,
        expect: Expect,
    ) -> (State, Option<Gesture>) {
        contact.last = point;
        contact.moved = contact.moved || !contact.origin.within(point, self.timing.slop_px);
        let rest_us = expect.long_press.then_some(self.timing.long_press_us);
        let (contact, completes) = contact.rest(elapsed_us, rest_us);
        (
            State::Down(contact),
            completes.then_some(Gesture::LongPress(contact.origin)),
        )
    }

    fn lift(&self, contact: Contact, await_double_tap: bool) -> (State, Option<Gesture>) {
        if contact.consumed || contact.long_pressed {
            (State::Idle, None)
        } else if contact.moved {
            let gesture = contact.swipe(self.timing.swipe_px).map(|swipe| {
                if swipe == Swipe::Down && contact.origin.y < PULL_DOWN_BAND_PX {
                    Gesture::PullDown
                } else {
                    Gesture::Swipe(swipe)
                }
            });
            (State::Idle, gesture)
        } else if contact.second {
            (State::Idle, Some(Gesture::DoubleTap(contact.origin)))
        } else if await_double_tap {
            (
                State::Waiting {
                    tap: contact.origin,
                    waited_us: 0,
                },
                None,
            )
        } else {
            (State::Idle, Some(Gesture::Tap(contact.origin)))
        }
    }

    fn wait(&self, tap: Point, waited_us: u32) -> (State, Option<Gesture>) {
        if waited_us > self.timing.double_tap_longest_us {
            (State::Idle, Some(Gesture::Tap(tap)))
        } else {
            (State::Waiting { tap, waited_us }, None)
        }
    }

    fn follow(&self, tap: Point, waited_us: u32, point: Point) -> (State, Option<Gesture>) {
        if waited_us < self.timing.double_tap_shortest_us && self.panel.contains(point) {
            return (self.begin(tap, point, false), None);
        }
        let second = waited_us <= self.timing.double_tap_longest_us
            && tap.within(point, self.timing.double_tap_reach_px)
            && self.panel.contains(point);
        if second {
            (self.begin(point, point, true), None)
        } else {
            (self.begin(point, point, false), Some(Gesture::Tap(tap)))
        }
    }

    #[must_use]
    pub const fn resting(self) -> bool {
        matches!(self.state, State::Down(contact) if !contact.moved)
    }

    #[must_use]
    pub const fn holds(self) -> bool {
        matches!(self.state, State::Down(contact) if contact.modifier || !contact.moved)
    }

    #[must_use]
    pub const fn engaged(self) -> bool {
        matches!(self.state, State::Down(_) | State::Waiting { .. })
    }

    #[must_use]
    pub const fn cancel(mut self) -> Self {
        if matches!(self.state, State::Down(_) | State::Outside) {
            self.state = State::Idle;
        }
        self
    }

    #[must_use]
    pub const fn settle(mut self) -> (Self, Option<Gesture>) {
        match self.state {
            State::Waiting { tap, .. } => {
                self.state = State::Idle;
                (self, Some(Gesture::Tap(tap)))
            }
            State::Down(mut contact) => {
                contact.consumed = true;
                self.state = State::Down(contact);
                (self, None)
            }
            State::Idle | State::Outside => (self, None),
        }
    }

    #[must_use]
    pub const fn consume(mut self) -> Self {
        if let State::Down(mut contact) = self.state {
            contact.consumed = true;
            contact.modifier = true;
            self.state = State::Down(contact);
        }
        self
    }

    #[must_use]
    pub const fn timing(self) -> GestureTiming {
        self.timing
    }

    #[must_use]
    pub const fn panel(self) -> Panel {
        self.panel
    }
}

use crate::time::Micros;

const SECOND_US: u64 = 1_000_000;
const MINUTE_US: u64 = 60 * SECOND_US;
const DAY_SECONDS: i64 = 24 * 60 * 60;

const fn passed(since: Micros, at: Micros) -> (u64, Micros) {
    match at.0.checked_sub(since.0) {
        Some(passed) => (passed, at),
        None => (0, since),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Countdown {
    set_us: u64,
    left_us: u64,
    since: Option<Micros>,
}

impl Countdown {
    #[must_use]
    pub const fn new(set_us: u64) -> Self {
        Self {
            set_us,
            left_us: set_us,
            since: None,
        }
    }

    #[must_use]
    pub const fn set_us(&self) -> u64 {
        self.set_us
    }

    #[must_use]
    pub const fn left_us(&self) -> u64 {
        self.left_us
    }

    #[must_use]
    pub const fn running(&self) -> bool {
        self.since.is_some()
    }

    pub const fn start(&mut self, at: Micros) {
        if self.left_us == 0 {
            self.left_us = self.set_us;
        }
        if self.left_us > 0 && self.since.is_none() {
            self.since = Some(at);
        }
    }

    pub const fn pause(&mut self, at: Micros) {
        self.advance(at);
        self.since = None;
    }

    pub const fn set(&mut self, set_us: u64) {
        self.set_us = set_us;
        self.left_us = set_us;
        self.since = None;
    }

    pub const fn advance(&mut self, at: Micros) -> bool {
        let Some(since) = self.since else {
            return false;
        };
        let (elapsed, next) = passed(since, at);
        self.left_us = self.left_us.saturating_sub(elapsed);
        if self.left_us == 0 {
            self.since = None;
            return true;
        }
        self.since = Some(next);
        false
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stopwatch {
    elapsed_us: u64,
    since: Option<Micros>,
}

impl Stopwatch {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            elapsed_us: 0,
            since: None,
        }
    }

    #[must_use]
    pub const fn elapsed_us(&self) -> u64 {
        self.elapsed_us
    }

    #[must_use]
    pub const fn running(&self) -> bool {
        self.since.is_some()
    }

    pub const fn start(&mut self, at: Micros) {
        if self.since.is_none() {
            self.since = Some(at);
        }
    }

    pub const fn pause(&mut self, at: Micros) {
        self.advance(at);
        self.since = None;
    }

    pub const fn reset(&mut self) {
        *self = Self::new();
    }

    pub const fn advance(&mut self, at: Micros) {
        if let Some(since) = self.since {
            let (elapsed, next) = passed(since, at);
            self.elapsed_us = self.elapsed_us.saturating_add(elapsed);
            self.since = Some(next);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Work,
    Rest,
    LongRest,
}

impl Phase {
    #[must_use]
    pub const fn length_us(self) -> u64 {
        match self {
            Self::Work => 25 * MINUTE_US,
            Self::Rest => 5 * MINUTE_US,
            Self::LongRest => 15 * MINUTE_US,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    phase: Phase,
    works: u8,
    countdown: Countdown,
}

impl Focus {
    pub const LONG_REST_EVERY: u8 = 4;

    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: Phase::Work,
            works: 0,
            countdown: Countdown::new(Phase::Work.length_us()),
        }
    }

    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    #[must_use]
    pub const fn works(&self) -> u8 {
        self.works
    }

    #[must_use]
    pub const fn left_us(&self) -> u64 {
        self.countdown.left_us()
    }

    #[must_use]
    pub const fn running(&self) -> bool {
        self.countdown.running()
    }

    pub const fn start(&mut self, at: Micros) {
        self.countdown.start(at);
    }

    pub const fn pause(&mut self, at: Micros) {
        self.countdown.pause(at);
    }

    pub const fn skip(&mut self) {
        self.next();
    }

    pub const fn advance(&mut self, at: Micros) -> bool {
        if self.countdown.advance(at) {
            self.next();
            return true;
        }
        false
    }

    const fn next(&mut self) {
        self.phase = match self.phase {
            Phase::Work => {
                self.works = self.works.saturating_add(1);
                if self.works.is_multiple_of(Self::LONG_REST_EVERY) {
                    Phase::LongRest
                } else {
                    Phase::Rest
                }
            }
            Phase::Rest | Phase::LongRest => Phase::Work,
        };
        self.countdown.set(self.phase.length_us());
    }
}

impl Default for Focus {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallTime {
    pub seconds: u64,
    pub offset_minutes: i16,
    pub at: Micros,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WallClock {
    set: Option<(u64, i16, Micros)>,
}

impl WallClock {
    #[must_use]
    pub const fn new() -> Self {
        Self { set: None }
    }

    pub const fn set(&mut self, seconds: u64, offset_minutes: i16, at: Micros) {
        self.set = Some((seconds, offset_minutes, at));
    }

    #[must_use]
    pub const fn offset(&self) -> Option<i16> {
        match self.set {
            Some((_, offset_minutes, _)) => Some(offset_minutes),
            None => None,
        }
    }

    #[must_use]
    pub fn local(&self, at: Micros) -> Option<TimeOfDay> {
        let of_day = self.local_seconds(at)?.rem_euclid(DAY_SECONDS);
        Some(TimeOfDay {
            hour: u8::try_from(of_day / 3600).ok()?,
            minute: u8::try_from(of_day / 60 % 60).ok()?,
            second: u8::try_from(of_day % 60).ok()?,
        })
    }

    #[must_use]
    pub fn local_seconds(&self, at: Micros) -> Option<i64> {
        let (seconds, offset_minutes, since) = self.set?;
        let (elapsed, _) = passed(since, at);
        let utc = i64::try_from(seconds.saturating_add(elapsed / SECOND_US)).ok()?;
        Some(utc + i64::from(offset_minutes) * 60)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MinuteOfDay(u16);

impl MinuteOfDay {
    pub const DAY: u16 = 24 * 60;

    #[must_use]
    pub const fn new(minute: u16) -> Option<Self> {
        if minute < Self::DAY {
            Some(Self(minute))
        } else {
            None
        }
    }

    #[must_use]
    pub fn at(hour: u8, minute: u8) -> Option<Self> {
        if hour < 24 && minute < 60 {
            Some(Self(u16::from(hour) * 60 + u16::from(minute)))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }

    #[must_use]
    pub fn hour(self) -> u8 {
        u8::try_from(self.0 / 60).unwrap_or(u8::MAX)
    }

    #[must_use]
    pub fn minute(self) -> u8 {
        u8::try_from(self.0 % 60).unwrap_or(u8::MAX)
    }

    #[must_use]
    pub fn moved(self, minutes: i16) -> Self {
        let day = i32::from(Self::DAY);
        let moved = (i32::from(self.0) + i32::from(minutes)).rem_euclid(day);
        u16::try_from(moved).map_or(self, Self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Alarm {
    pub at: MinuteOfDay,
    pub armed: bool,
}

impl Alarm {
    pub const DEFAULT: Self = Self {
        at: MinuteOfDay(7 * 60),
        armed: false,
    };
    pub const STEP_MINUTES: (i16, i16) = (5, 60);

    #[must_use]
    pub fn stepped(self, clockwise: bool, held: bool) -> Option<Self> {
        if self.armed {
            return None;
        }
        let (step, hour) = Self::STEP_MINUTES;
        let minutes = if held { hour } else { step };
        Some(Self {
            at: self.at.moved(if clockwise { minutes } else { -minutes }),
            ..self
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Clock,
    Countdown,
    Stopwatch,
    Focus,
    Alarm,
}

impl Tool {
    pub const ALL: [Self; 5] = [
        Self::Clock,
        Self::Countdown,
        Self::Stopwatch,
        Self::Focus,
        Self::Alarm,
    ];
    pub const TIMERS: [Self; 3] = [Self::Countdown, Self::Stopwatch, Self::Focus];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readout {
    Clock(Option<TimeOfDay>),
    Countdown {
        left_s: u32,
        set_s: u32,
        running: bool,
        done: bool,
    },
    Stopwatch {
        elapsed_s: u32,
        running: bool,
    },
    Focus {
        phase: Phase,
        left_s: u32,
        works: u8,
        running: bool,
        done: bool,
    },
    Alarm {
        at: MinuteOfDay,
        armed: bool,
        clock_set: bool,
        done: bool,
    },
}

impl Readout {
    #[must_use]
    pub const fn tool(self) -> Tool {
        match self {
            Self::Clock(_) => Tool::Clock,
            Self::Countdown { .. } => Tool::Countdown,
            Self::Stopwatch { .. } => Tool::Stopwatch,
            Self::Focus { .. } => Tool::Focus,
            Self::Alarm { .. } => Tool::Alarm,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tools {
    clock: WallClock,
    countdown: Countdown,
    stopwatch: Stopwatch,
    focus: Focus,
    ended: Option<Tool>,
    now: Micros,
    read: Option<i64>,
    fired: Option<i64>,
}

fn whole_seconds_up(us: u64) -> u32 {
    u32::try_from(us.div_ceil(SECOND_US)).unwrap_or(u32::MAX)
}

impl Tools {
    pub const COUNTDOWN_US: u64 = 5 * MINUTE_US;
    pub const COUNTDOWN_LIMITS_US: (u64, u64) = (MINUTE_US, 99 * MINUTE_US);

    #[must_use]
    pub const fn new() -> Self {
        Self {
            clock: WallClock::new(),
            countdown: Countdown::new(Self::COUNTDOWN_US),
            stopwatch: Stopwatch::new(),
            focus: Focus::new(),
            ended: None,
            now: Micros(0),
            read: None,
            fired: None,
        }
    }

    pub fn advance(&mut self, at: Micros, alarm: Alarm) -> bool {
        self.now = Micros(self.now.0.max(at.0));
        self.stopwatch.advance(at);
        let counted = self.countdown.advance(at);
        let phased = self.focus.advance(at);
        let fired = self.fire(alarm);
        if counted {
            self.ended = Some(Tool::Countdown);
        }
        if phased {
            self.ended = Some(Tool::Focus);
        }
        if fired {
            self.ended = Some(Tool::Alarm);
        }
        counted || phased || fired
    }

    fn fire(&mut self, alarm: Alarm) -> bool {
        let read = self.clock.local_seconds(self.now);
        let previous = core::mem::replace(&mut self.read, read);
        let (Some(previous), Some(read), true) = (previous, read, alarm.armed) else {
            return false;
        };
        let day = read.div_euclid(DAY_SECONDS);
        let start = day * DAY_SECONDS + i64::from(alarm.at.value()) * 60;
        let fires =
            previous < start && (start..start + 60).contains(&read) && self.fired != Some(start);
        if fires {
            self.fired = Some(start);
        }
        fires
    }

    pub const fn acknowledge(&mut self) {
        self.ended = None;
    }

    #[must_use]
    pub const fn ended(&self) -> Option<Tool> {
        self.ended
    }

    pub const fn set_time(&mut self, seconds: u64, offset_minutes: i16, at: Micros) {
        self.clock.set(seconds, offset_minutes, at);
    }

    pub const fn set_universal_time(&mut self, seconds: u64, at: Micros) -> WallTime {
        let offset_minutes = match self.clock.offset() {
            Some(offset_minutes) => offset_minutes,
            None => 0,
        };
        self.clock.set(seconds, offset_minutes, at);
        WallTime {
            seconds,
            offset_minutes,
            at,
        }
    }

    pub const fn toggle(&mut self, tool: Tool, at: Micros) {
        match tool {
            Tool::Clock | Tool::Alarm => {}
            Tool::Countdown => {
                if self.countdown.running() {
                    self.countdown.pause(at);
                } else {
                    self.countdown.start(at);
                }
            }
            Tool::Stopwatch => {
                if self.stopwatch.running() {
                    self.stopwatch.pause(at);
                } else {
                    self.stopwatch.start(at);
                }
            }
            Tool::Focus => {
                if self.focus.running() {
                    self.focus.pause(at);
                } else {
                    self.focus.start(at);
                }
            }
        }
    }

    pub fn step(&mut self, tool: Tool, clockwise: bool) -> bool {
        match tool {
            Tool::Clock | Tool::Alarm => false,
            Tool::Countdown => {
                if self.countdown.running() {
                    return false;
                }
                let (shortest, longest) = Self::COUNTDOWN_LIMITS_US;
                let set = self.countdown.set_us();
                let next = if clockwise {
                    set.saturating_add(MINUTE_US)
                } else {
                    set.saturating_sub(MINUTE_US)
                }
                .clamp(shortest, longest);
                self.countdown.set(next);
                next != set
            }
            Tool::Stopwatch => {
                if self.stopwatch.running() {
                    return false;
                }
                self.stopwatch.reset();
                true
            }
            Tool::Focus => {
                if self.focus.running() {
                    return false;
                }
                self.focus.skip();
                true
            }
        }
    }

    #[must_use]
    pub fn readout(&self, tool: Tool, alarm: Alarm) -> Readout {
        match tool {
            Tool::Clock => Readout::Clock(self.clock.local(self.now)),
            Tool::Countdown => Readout::Countdown {
                left_s: whole_seconds_up(self.countdown.left_us()),
                set_s: whole_seconds_up(self.countdown.set_us()),
                running: self.countdown.running(),
                done: matches!(self.ended, Some(Tool::Countdown)),
            },
            Tool::Stopwatch => Readout::Stopwatch {
                elapsed_s: u32::try_from(self.stopwatch.elapsed_us() / SECOND_US)
                    .unwrap_or(u32::MAX),
                running: self.stopwatch.running(),
            },
            Tool::Focus => Readout::Focus {
                phase: self.focus.phase(),
                left_s: whole_seconds_up(self.focus.left_us()),
                works: self.focus.works(),
                running: self.focus.running(),
                done: matches!(self.ended, Some(Tool::Focus)),
            },
            Tool::Alarm => Readout::Alarm {
                at: alarm.at,
                armed: alarm.armed,
                clock_set: self.clock.local_seconds(self.now).is_some(),
                done: matches!(self.ended, Some(Tool::Alarm)),
            },
        }
    }
}

impl Default for Tools {
    fn default() -> Self {
        Self::new()
    }
}

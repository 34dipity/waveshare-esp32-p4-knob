use crate::hid::{KeyCode, KeyboardReport, Modifiers, Report, ReportId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Run {
    press: Report,
    strokes: u8,
    kept: Modifiers,
    ends: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Owed([bool; ReportId::ALL.len()]);

impl Owed {
    const NONE: Self = Self([false; ReportId::ALL.len()]);
    const EVERY: Self = Self([true; ReportId::ALL.len()]);

    const fn place(id: ReportId) -> usize {
        match id {
            ReportId::Keyboard => 0,
            ReportId::Consumer => 1,
            ReportId::Pointer => 2,
        }
    }

    const fn with(mut self, id: ReportId) -> Self {
        self.0[Self::place(id)] = true;
        self
    }

    const fn holds(self, id: ReportId) -> bool {
        self.0[Self::place(id)]
    }

    const fn take(mut self) -> (Self, Option<ReportId>) {
        let mut rest: &[ReportId] = &ReportId::ALL;
        while let [id, later @ ..] = rest {
            if self.holds(*id) {
                self.0[Self::place(*id)] = false;
                return (self, Some(*id));
            }
            rest = later;
        }
        (self, None)
    }

    const fn is_empty(self) -> bool {
        let mut rest: &[bool] = &self.0;
        while let [owed, later @ ..] = rest {
            if *owed {
                return false;
            }
            rest = later;
        }
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportPump {
    longest_run: u8,
    runs: [Option<Run>; ReportPump::SLOTS],
    owed: Owed,
    owed_kept: Modifiers,
    down: Modifiers,
    dropped: u32,
}

impl ReportPump {
    pub const SLOTS: usize = 8;

    #[must_use]
    pub const fn new(longest_run: u8) -> Self {
        Self {
            longest_run,
            runs: [None; Self::SLOTS],
            owed: Owed::NONE,
            owed_kept: Modifiers::NONE,
            down: Modifiers::NONE,
            dropped: 0,
        }
    }

    #[must_use]
    pub fn stroke(self, press: Report) -> Self {
        if press.is_released() {
            return self;
        }
        self.let_go().queue(press, Modifiers::NONE).0
    }

    #[must_use]
    pub fn held_stroke(self, modifiers: Modifiers, key: KeyCode) -> (Self, bool) {
        let press = Report::Keyboard(KeyboardReport::stroke(modifiers, key));
        if self.held() == modifiers {
            self.queue(press, modifiers)
        } else {
            self.let_go().queue(press, modifiers)
        }
    }

    #[must_use]
    pub fn let_go(mut self) -> Self {
        if let Some(run) = self.last_waiting() {
            run.ends = run.kept != Modifiers::NONE;
        } else if self.owed.holds(ReportId::Keyboard) {
            self.owed_kept = Modifiers::NONE;
        } else if self.down != Modifiers::NONE {
            self.owed = self.owed.with(ReportId::Keyboard);
        }
        self
    }

    #[must_use]
    pub fn next(mut self) -> (Self, Option<Report>) {
        let (owed, id) = self.owed.take();
        self.owed = owed;
        if let Some(id) = id {
            if id != ReportId::Keyboard {
                return (self, Some(Report::released(id)));
            }
            self.down = self.owed_kept;
            self.owed_kept = Modifiers::NONE;
            return (self, Some(Self::alone(self.down)));
        }
        let Some(run) = self.runs[0] else {
            return (self, None);
        };
        if run.kept != Modifiers::NONE && self.down != run.kept {
            self.down = run.kept;
            return (self, Some(Self::alone(run.kept)));
        }
        let last = match run.strokes.checked_sub(1) {
            Some(0) | None => {
                self.runs.rotate_left(1);
                self.runs[Self::SLOTS - 1] = None;
                true
            }
            Some(strokes) => {
                self.runs[0] = Some(Run { strokes, ..run });
                false
            }
        };
        self.owed = self.owed.with(run.press.id());
        if run.press.id() == ReportId::Keyboard {
            self.owed_kept = if run.ends && last {
                Modifiers::NONE
            } else {
                run.kept
            };
        }
        (self, Some(run.press))
    }

    #[must_use]
    pub const fn is_idle(self) -> bool {
        self.owed.is_empty() && self.runs[0].is_none()
    }

    #[must_use]
    pub const fn dropped(self) -> u32 {
        self.dropped
    }

    #[must_use]
    pub const fn release_all(mut self) -> Self {
        self.owed = Owed::EVERY;
        self.owed_kept = Modifiers::NONE;
        self
    }

    #[must_use]
    pub const fn reset(mut self) -> Self {
        self.runs = [None; Self::SLOTS];
        self.owed = Owed::NONE;
        self.owed_kept = Modifiers::NONE;
        self.down = Modifiers::NONE;
        self
    }

    const fn alone(modifiers: Modifiers) -> Report {
        Report::Keyboard(KeyboardReport::modifiers_alone(modifiers))
    }

    fn last_place(&self) -> Option<usize> {
        self.runs.iter().flatten().count().checked_sub(1)
    }

    fn last_waiting(&mut self) -> Option<&mut Run> {
        self.last_place()
            .and_then(|index| self.runs.get_mut(index))
            .and_then(Option::as_mut)
    }

    #[must_use]
    pub fn held(&self) -> Modifiers {
        let last = self
            .last_place()
            .and_then(|index| self.runs.get(index))
            .copied()
            .flatten();
        match last {
            Some(run) if run.ends => Modifiers::NONE,
            Some(run) => run.kept,
            None if self.owed.holds(ReportId::Keyboard) => self.owed_kept,
            None => self.down,
        }
    }

    fn queue(mut self, press: Report, kept: Modifiers) -> (Self, bool) {
        let longest_run = self.longest_run;
        let waiting = self.runs.iter().flatten().count();
        let joined = self
            .last_waiting()
            .filter(|run| run.press == press && run.kept == kept && !run.ends);
        let queued = match joined {
            Some(run) if run.strokes < longest_run => {
                run.strokes += 1;
                true
            }
            Some(_) => false,
            None => match self.runs.get_mut(waiting) {
                Some(slot) if longest_run > 0 => {
                    *slot = Some(Run {
                        press,
                        strokes: 1,
                        kept,
                        ends: false,
                    });
                    true
                }
                Some(_) | None => false,
            },
        };
        if !queued {
            self.dropped = self.dropped.saturating_add(1);
        }
        (self, queued)
    }
}

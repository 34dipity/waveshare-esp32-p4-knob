use crate::time::Micros;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Switch {
    accepted_closed: bool,
    raw_closed: bool,
    stable_us: u32,
}

impl Switch {
    pub(crate) const fn resting(closed: bool) -> Self {
        Self {
            accepted_closed: closed,
            raw_closed: closed,
            stable_us: 0,
        }
    }

    pub(crate) const fn accepted_closed(self) -> bool {
        self.accepted_closed
    }

    pub(crate) const fn advance(
        self,
        raw_closed: bool,
        credit_us: u32,
        hold_us: u32,
    ) -> (Self, bool) {
        let stable_us = if raw_closed == self.raw_closed {
            self.stable_us.saturating_add(credit_us)
        } else {
            0
        };
        let accepts = raw_closed != self.accepted_closed && stable_us >= hold_us;
        let next = Self {
            accepted_closed: if accepts {
                raw_closed
            } else {
                self.accepted_closed
            },
            raw_closed,
            stable_us,
        };
        (next, accepts && raw_closed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Elapsed {
    pub(crate) forward_us: u64,
    pub(crate) credit_us: u32,
}

impl Elapsed {
    pub(crate) fn between(previous: Micros, at: Micros, longest_gap_us: u32) -> Self {
        let forward_us = at.forward_since(previous);
        Self {
            forward_us,
            credit_us: u32::try_from(forward_us)
                .unwrap_or(u32::MAX)
                .min(longest_gap_us),
        }
    }
}

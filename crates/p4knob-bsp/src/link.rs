use device_core::time::Micros;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    next_us: u64,
}

impl Backoff {
    pub const SHORTEST_US: u64 = 500;
    pub const LONGEST_US: u64 = 8_000;

    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_us: Self::SHORTEST_US,
        }
    }

    pub fn quiet(&mut self) -> u64 {
        let wait = self.next_us;
        self.next_us = wait.saturating_mul(2).min(Self::LONGEST_US);
        wait
    }

    pub const fn found(&mut self) {
        self.next_us = Self::SHORTEST_US;
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkWatch {
    reported_up: bool,
    downs_seen: u32,
    lost: bool,
}

impl LinkWatch {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            reported_up: false,
            downs_seen: 0,
            lost: false,
        }
    }

    pub fn change(&mut self, ready: bool, downs: u32) -> Option<bool> {
        if self.reported_up && (self.lost || !ready || downs != self.downs_seen) {
            self.reported_up = false;
            self.lost = false;
            self.downs_seen = downs;
            return Some(false);
        }
        if !self.reported_up && ready {
            self.reported_up = true;
            self.lost = false;
            self.downs_seen = downs;
            return Some(true);
        }
        None
    }

    pub const fn lose(&mut self) {
        self.lost = self.reported_up;
    }

    #[must_use]
    pub const fn up(&self) -> bool {
        self.reported_up
    }

    #[must_use]
    pub const fn downs(&self) -> u32 {
        self.downs_seen
    }
}

impl Default for LinkWatch {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkLevel {
    up: bool,
    downs: u32,
}

impl LinkLevel {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            up: false,
            downs: 0,
        }
    }

    pub const fn take(&mut self, up: bool) {
        if self.up && !up {
            self.downs = self.downs.wrapping_add(1);
        }
        self.up = up;
    }

    #[must_use]
    pub const fn up(&self) -> bool {
        self.up
    }

    #[must_use]
    pub const fn downs(&self) -> u32 {
        self.downs
    }
}

impl Default for LinkLevel {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Central(Option<[u8; 6]>);

impl Central {
    #[must_use]
    pub const fn new() -> Self {
        Self(None)
    }

    pub const fn connect(&mut self, address: [u8; 6]) {
        if self.0.is_none() {
            self.0 = Some(address);
        }
    }

    pub const fn lose(&mut self) {
        self.0 = None;
    }

    #[must_use]
    pub const fn address(&self) -> Option<[u8; 6]> {
        self.0
    }

    #[must_use]
    pub const fn met(&self, untaken: bool) -> bool {
        self.0.is_some() || untaken
    }
}

impl Default for Central {
    fn default() -> Self {
        Self::new()
    }
}

pub const DISCONNECT_AGAIN_US: u64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dropping(Option<([u8; 6], Micros)>);

impl Dropping {
    #[must_use]
    pub const fn new() -> Self {
        Self(None)
    }

    pub const fn ask(&mut self, central: [u8; 6], at: Micros) {
        self.0 = Some((central, at));
    }

    pub fn due(&mut self, holder: Option<[u8; 6]>, now: Micros) -> Option<[u8; 6]> {
        let (central, at) = self.0?;
        if holder != Some(central) {
            self.0 = None;
            return None;
        }
        if now.forward_since(at) < DISCONNECT_AGAIN_US {
            return None;
        }
        self.0 = Some((central, now));
        Some(central)
    }
}

impl Default for Dropping {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chunk {
    Current,
    Later,
    Stale,
}

impl Chunk {
    #[must_use]
    pub const fn sort(seen: u32, arrival: u32, departures: u32) -> Self {
        if arrival != departures {
            Self::Stale
        } else if arrival == seen {
            Self::Current
        } else {
            Self::Later
        }
    }
}

pub const DELIVERY_LIMIT_US: u64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Taken,
    Lost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delivery {
    taken: u32,
    downs: u32,
    failed: u32,
}

impl Delivery {
    #[must_use]
    pub const fn new(taken: u32, downs: u32, failed: u32) -> Self {
        Self {
            taken,
            downs,
            failed,
        }
    }

    #[must_use]
    pub const fn outcome(
        &self,
        ready: bool,
        taken: u32,
        downs: u32,
        failed: u32,
        waited_us: u64,
    ) -> Outcome {
        if taken != self.taken {
            Outcome::Taken
        } else if !ready
            || downs != self.downs
            || failed != self.failed
            || waited_us >= DELIVERY_LIMIT_US
        {
            Outcome::Lost
        } else {
            Outcome::Pending
        }
    }
}

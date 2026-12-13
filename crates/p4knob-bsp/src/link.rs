use device_core::time::Micros;

/// The wait between two reads of a port that found nothing new, which doubles from the shortest wait up to the longest.
///
/// A host takes about 100 ms to configure the port, and a message waits for a person, so a quiet port needs no read every 500 µs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    next_us: u64,
}

impl Backoff {
    /// The wait after a read that found something.
    pub const SHORTEST_US: u64 = 500;
    /// The longest wait, which bounds the delay of a host that arrives and of a message.
    pub const LONGEST_US: u64 = 8_000;

    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_us: Self::SHORTEST_US,
        }
    }

    /// The wait after a read that found nothing, which doubles the wait after the next such read.
    pub fn quiet(&mut self) -> u64 {
        let wait = self.next_us;
        self.next_us = wait.saturating_mul(2).min(Self::LONGEST_US);
        wait
    }

    /// A read that found a change, a byte, or a departure starts the waits from the shortest again.
    pub const fn found(&mut self) {
        self.next_us = Self::SHORTEST_US;
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

/// Turns the state of a host port into the changes of the link that the runtime takes.
///
/// The port counts each time its link went down, so a departure and a return between two reads still show as a down and an up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkWatch {
    /// The state of the link that the runtime took last.
    reported_up: bool,
    /// The count of downs that the reported state includes.
    downs_seen: u32,
    /// A report went astray, so the link has to show a down.
    lost: bool,
}

impl LinkWatch {
    /// Starts with a link that the runtime takes as down.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            reported_up: false,
            downs_seen: 0,
            lost: false,
        }
    }

    /// The next change to report for a port, from its readiness and the times that its link went down.
    ///
    /// Returns `true` for an up, `false` for a down, and `None` while the reported state holds.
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

    /// Records that the port lost a report, so a link that the runtime takes as up shows a down next.
    pub const fn lose(&mut self) {
        self.lost = self.reported_up;
    }

    /// The state of the link that the runtime took last.
    #[must_use]
    pub const fn up(&self) -> bool {
        self.reported_up
    }

    /// The count of downs that the reported state includes.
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

/// The state of a port that reports each level of its link as an event, kept the way a counting port keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkLevel {
    /// The level that the port reported last.
    up: bool,
    /// The count of the falls of the level.
    downs: u32,
}

impl LinkLevel {
    /// Starts with a link that the port reported as down.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            up: false,
            downs: 0,
        }
    }

    /// Takes one reported level, and counts a fall as a down.
    pub const fn take(&mut self, up: bool) {
        if self.up && !up {
            self.downs = self.downs.wrapping_add(1);
        }
        self.up = up;
    }

    /// The level that the port reported last.
    #[must_use]
    pub const fn up(&self) -> bool {
        self.up
    }

    /// The count of the falls of the level.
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

/// The central that holds a radio link, as the connection events of the stack name it, which a disconnect addresses.
///
/// The input profile serves one central, ignores a connection while another one holds the link, and forgets the link at each loss.
/// The rule keeps the same view, so a disconnect reaches the central that the profile serves.
/// The central needs no secured link for the disconnect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Central(Option<[u8; 6]>);

impl Central {
    /// Starts without a central.
    #[must_use]
    pub const fn new() -> Self {
        Self(None)
    }

    /// Takes a connection, which names its central unless another central holds the link.
    pub const fn connect(&mut self, address: [u8; 6]) {
        if self.0.is_none() {
            self.0 = Some(address);
        }
    }

    /// Takes a loss of the link, which forgets the central.
    pub const fn lose(&mut self) {
        self.0 = None;
    }

    /// The address of the central that holds the link.
    #[must_use]
    pub const fn address(&self) -> Option<[u8; 6]> {
        self.0
    }

    /// Whether a central met the advertising that the radio stopped, given whether the profile holds a connection that the core hasn't taken.
    ///
    /// A central that connected and left before the look leaves no central, and its connection still waits in the profile.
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

/// The wait after an ask to drop a central before the radio thread asks again while that central still holds the link.
pub const DISCONNECT_AGAIN_US: u64 = 1_000_000;

/// The central that the radio thread asked to drop, with the instant of its last ask.
///
/// The stack can refuse the ask at its queue and the controller can miss it, so the thread asks again each second while the central stays.
/// A loss or another central ends the asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dropping(Option<([u8; 6], Micros)>);

impl Dropping {
    /// Starts without an ask.
    #[must_use]
    pub const fn new() -> Self {
        Self(None)
    }

    /// Takes an ask to drop this central at this instant.
    pub const fn ask(&mut self, central: [u8; 6], at: Micros) {
        self.0 = Some((central, at));
    }

    /// The central to ask again at this instant, given the central that holds the link, which takes the instant as its last ask.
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

/// What a reader of the serial interface does with one chunk, by the count of departures at its arrival.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chunk {
    /// The chunk belongs to the program that the reader holds.
    Current,
    /// The chunk belongs to the present program, which arrived after the last look of the reader, so the departure goes before its bytes.
    Later,
    /// The chunk belongs to a program that left, so its bytes drop unread.
    Stale,
}

impl Chunk {
    /// Sorts a chunk by the count of departures at its arrival, the count that the reader holds, and the present count.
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

/// The longest wait for the host to take a report, after which the report counts as lost.
///
/// A host polls the input endpoint every few milliseconds, so a report that waits a second waits on a host that doesn't poll.
pub const DELIVERY_LIMIT_US: u64 = 1_000_000;

/// What became of one report that a port queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The host hasn't taken the report, and the link holds.
    Pending,
    /// The host took the report.
    Taken,
    /// The link went down or the bus failed the report before the host took it.
    Lost,
}

/// The counters of a port at the time it queued one report.
///
/// The runtime keeps one report in flight, so the next report that the host takes is that one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delivery {
    taken: u32,
    downs: u32,
    failed: u32,
}

impl Delivery {
    /// Starts a delivery from the counts of taken reports, downs, and failed reports.
    #[must_use]
    pub const fn new(taken: u32, downs: u32, failed: u32) -> Self {
        Self {
            taken,
            downs,
            failed,
        }
    }

    /// The outcome under the present readiness and counts of the port, after a wait of this many microseconds.
    ///
    /// A port that stopped being ready dropped the report, because a bus reset clears the endpoint without a count.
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

use core::cell::Cell;

pub(super) struct Scan<T, const N: usize> {
    open: Cell<bool>,
    peers: [Cell<Option<(T, i32)>>; N],
    reports: Cell<u32>,
    dropped: Cell<u32>,
}

pub(super) struct Results<T, const N: usize> {
    pub(super) peers: [Option<(T, i32)>; N],
    pub(super) reports: u32,
    pub(super) dropped: u32,
}

impl<T: Copy, const N: usize> Scan<T, N> {
    pub(super) const fn new() -> Self {
        Self {
            open: Cell::new(false),
            peers: [const { Cell::new(None) }; N],
            reports: Cell::new(0),
            dropped: Cell::new(0),
        }
    }

    pub(super) fn start(&self) {
        self.open.set(true);
    }

    pub(super) fn record(&self, peer: T, rssi: i32) {
        if !self.open.get() {
            return;
        }
        self.reports.set(self.reports.get().saturating_add(1));
        for slot in &self.peers {
            if slot.get().is_none() {
                slot.set(Some((peer, rssi)));
                return;
            }
        }
        self.dropped.set(self.dropped.get().saturating_add(1));
    }

    pub(super) fn finish(&self) -> Results<T, N> {
        self.open.set(false);
        Results {
            peers: self.peers.each_ref().map(Cell::take),
            reports: self.reports.take(),
            dropped: self.dropped.take(),
        }
    }
}

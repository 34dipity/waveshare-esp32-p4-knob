use device_core::hid::Payload;
use device_core::midi::Packets;
use heapless::{Deque, Vec};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Counts {
    pub taken: u32,
    pub downs: u32,
    pub failed: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    Line(bool),
    Configured,
    Detached,
    Reset,
    Suspend,
    Resume,
}

const SUSPENDED_ENDPOINTS: u8 = 0b1_1100;

#[derive(Default)]
pub struct Usb {
    counts: Counts,
    open: bool,
    departures: u32,
    rx: SerialQueue,
    tx: SerialQueue,
    next: u32,
    midi: Deque<Vec<[u8; 4], { Packets::MOST }>, 16>,
    dropped: u32,
    sent: usize,
    waiting: Deque<Transfer, 16>,
    active: Option<u32>,
    discard: u8,
    configured: bool,
    suspended: bool,
}

impl Usb {
    pub fn event(&mut self, event: Event) {
        match event {
            Event::Line(open) => return self.line(open),
            Event::Resume => {
                self.suspended = false;
                return;
            }
            Event::Suspend => self.suspended = true,
            Event::Configured | Event::Detached | Event::Reset => {
                self.configured = matches!(event, Event::Configured);
                self.suspended = false;
            }
        }
        self.line(false);
        self.abandon();
        self.discard = if event == Event::Suspend {
            SUSPENDED_ENDPOINTS
        } else {
            0
        };
        self.dropped = self.dropped.wrapping_add(self.midi.len() as u32);
        self.midi.clear();
        self.sent = 0;
        if !matches!(event, Event::Reset) {
            self.counts.downs = self.counts.downs.wrapping_add(1);
        }
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    pub fn mounted(&self) -> bool {
        self.configured
    }

    pub fn ready(&self) -> bool {
        self.configured && !self.suspended
    }
}

impl Usb {
    pub fn queue_midi(&mut self, packets: &[[u8; 4]], downs: u32) -> bool {
        if self.ready()
            && self.counts.downs == downs
            && !packets.is_empty()
            && let Ok(set) = Vec::from_slice(packets)
            && self.midi.push_back(set).is_ok()
        {
            return true;
        }
        self.dropped = self.dropped.wrapping_add(1);
        false
    }

    pub fn midi_packets(&self) -> &[[u8; 4]] {
        self.midi.front().map_or(&[], |set| &set[self.sent..])
    }

    pub fn midi_written(&mut self, downs: u32, sent: usize) {
        if downs != self.counts.downs || self.midi.is_empty() {
            return;
        }
        if sent == 0 && self.sent == 0 {
            self.dropped = self.dropped.wrapping_add(1);
        } else if sent < self.midi_packets().len() {
            self.sent += sent;
            return;
        }
        self.midi.pop_front();
        self.sent = 0;
    }

    pub fn midi_dropped(&self) -> u32 {
        self.dropped
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Transfer {
    pub token: u32,
    bytes: [u8; Payload::CAPACITY + 1],
    len: usize,
}

impl Transfer {
    pub fn packet(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Usb {
    pub fn queue_report(&mut self, id: u8, data: &[u8], downs: u32) -> bool {
        if !self.ready()
            || downs != self.counts.downs
            || self.waiting.is_full()
            || data.len() > Payload::CAPACITY
        {
            return false;
        }
        let mut bytes = [0; Payload::CAPACITY + 1];
        bytes[0] = id;
        bytes[1..=data.len()].copy_from_slice(data);
        self.next = self.next.wrapping_add(1);
        self.waiting
            .push_back(Transfer {
                token: self.next,
                bytes,
                len: data.len() + 1,
            })
            .is_ok()
    }

    pub fn offer(&self) -> Option<Transfer> {
        if self.active.is_some() {
            None
        } else {
            self.waiting.front().copied()
        }
    }

    pub fn armed(&mut self, token: u32) {
        if self.offer().is_some_and(|transfer| transfer.token == token) {
            self.waiting.pop_front();
            self.active = Some(token);
        }
    }

    pub fn abandon(&mut self) {
        if self.active.take().is_some() {
            self.discard |= 1 << 3;
        }
        self.waiting.clear();
    }

    pub fn complete(&mut self, token: u32, success: bool) {
        if self.active == Some(token) {
            self.active = None;
            let counter = if success {
                &mut self.counts.taken
            } else {
                &mut self.counts.failed
            };
            *counter = counter.wrapping_add(1);
        }
    }
}

pub const SERIAL_CHUNK: usize = 64;
type Chunk = Vec<u8, SERIAL_CHUNK>;
type SerialQueue = Deque<Chunk, 40>;

fn enqueue(queue: &mut SerialQueue, bytes: &[u8]) -> bool {
    let parts = bytes.chunks(SERIAL_CHUNK);
    if parts.len() > queue.capacity() - queue.len() {
        return false;
    }
    for part in parts {
        let Ok(chunk) = Chunk::from_slice(part) else {
            return false;
        };
        if queue.push_back(chunk).is_err() {
            return false;
        }
    }
    true
}

impl Usb {
    pub fn line(&mut self, open: bool) {
        if self.open && !open {
            self.departures = self.departures.wrapping_add(1);
            self.discard |= 1 << 2;
            self.rx.clear();
            self.tx.clear();
        }
        self.open = self.ready() && open;
    }

    pub fn serial_epoch(&self, blocked: bool) -> Option<u32> {
        (!blocked && self.serial_open()).then_some(self.departures())
    }
    pub fn serial_open(&self) -> bool {
        self.open
    }

    pub fn departures(&self) -> u32 {
        self.departures
    }

    pub fn can_receive(&self, bytes: usize) -> bool {
        bytes.div_ceil(SERIAL_CHUNK) <= self.rx.capacity() - self.rx.len()
    }

    pub fn receive(&mut self, bytes: &[u8], epoch: u32) -> bool {
        self.open && self.departures == epoch && enqueue(&mut self.rx, bytes)
    }

    pub fn read(&mut self) -> Option<Chunk> {
        self.rx.pop_front()
    }

    pub fn write(&mut self, bytes: &[u8], epoch: u32) -> bool {
        self.open && self.departures == epoch && enqueue(&mut self.tx, bytes)
    }

    pub fn outgoing(&self) -> Option<&[u8]> {
        self.tx.front().map(|chunk| chunk.as_slice())
    }

    pub fn written(&mut self, epoch: u32) {
        if self.departures == epoch {
            self.tx.pop_front();
        }
    }
}

impl Usb {
    pub fn discard_pending(&mut self, mut release: impl FnMut(usize) -> bool) -> bool {
        for index in 2..=4 {
            let bit = 1 << index;
            if self.discard & bit != 0 && release(index) {
                self.discard &= !bit;
            }
        }
        self.discard == 0
    }
}

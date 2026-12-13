//! Connection state shared by the three USB interfaces.

use device_core::hid::Payload;
use heapless::Deque;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Counts {
    pub taken: u32,
    pub downs: u32,
    pub failed: u32,
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Configured,
    Detached,
    Reset,
    Suspend,
    Resume,
}

#[derive(Default)]
pub struct Usb {
    counts: Counts,
    next: u32,
    waiting: Deque<Transfer, 16>,
    active: Option<u32>,
    configured: bool,
    suspended: bool,
}

impl Usb {
    pub fn event(&mut self, event: Event) {
        match event {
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
        self.abandon();
        // A reset invalidates the endpoint immediately and the next configuration counts the loss.
        if !matches!(event, Event::Reset) {
            self.counts.downs = self.counts.downs.wrapping_add(1);
        }
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    pub fn ready(&self) -> bool {
        self.configured && !self.suspended
    }
}

impl Usb {
    pub fn queue_midi(&mut self, _packets: &[[u8; 4]], _downs: u32) -> bool {
        false
    }
    pub fn midi_packets(&self) -> &[[u8; 4]] {
        &[]
    }
    pub fn midi_written(&mut self, _downs: u32, _sent: usize) {}
    pub fn midi_dropped(&self) -> u32 {
        0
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
        self.active = None;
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

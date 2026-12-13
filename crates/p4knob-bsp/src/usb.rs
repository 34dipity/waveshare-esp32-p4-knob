//! Connection state shared by the three USB interfaces.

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Transfer {
    pub token: u32,
    bytes: [u8; 9],
    len: usize,
}

impl Transfer {
    pub fn packet(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Usb {
    pub fn queue_report(&mut self, _id: u8, _data: &[u8], _downs: u32) -> bool {
        false
    }

    pub fn offer(&self) -> Option<Transfer> {
        None
    }

    pub fn armed(&mut self, _token: u32) {}

    pub fn complete(&mut self, _token: u32, _success: bool) {}
}

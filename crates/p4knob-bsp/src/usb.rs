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

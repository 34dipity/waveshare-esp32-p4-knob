#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Usb,
    Radio,
}

#[must_use]
pub const fn handover(carrying: Option<Transport>, usb: bool, radio: bool) -> Option<Transport> {
    match carrying {
        Some(Transport::Usb) if usb => carrying,
        Some(Transport::Radio) if radio => carrying,
        Some(Transport::Usb | Transport::Radio) | None => None,
    }
}

#[must_use]
pub const fn carrier(usb: bool, radio: bool) -> Option<Transport> {
    if usb {
        Some(Transport::Usb)
    } else if radio {
        Some(Transport::Radio)
    } else {
        None
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Generation(pub u32);

impl Generation {
    pub fn change(&mut self) {
        self.0 = self.0.wrapping_add(1);
    }
    #[must_use]
    pub fn route(self, queued: Self, link: Option<Transport>) -> Option<Transport> {
        link.filter(|_| self == queued)
    }
}

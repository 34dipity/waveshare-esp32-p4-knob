use device_core::{
    radio::{Hosts, Radio, RadioAsk, RadioEvent},
    settings::RadioHost,
};

const CAPACITY: usize = 6;

pub const SENT: u32 = 0x00;
pub const QUEUED: u32 = 0x8F;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartCause {
    PowerOn,
    Pin,
    Software,
    Fault,
    Other,
}

#[must_use]
pub const fn restart_after_failed_start(cause: StartCause) -> bool {
    matches!(cause, StartCause::PowerOn | StartCause::Pin)
}

#[must_use]
pub const fn carried(status: u32) -> bool {
    matches!(status, SENT | QUEUED)
}

pub fn protected(hosts: &Hosts) -> impl Iterator<Item = [u8; 6]> + '_ {
    hosts
        .slots
        .iter()
        .filter_map(|slot| slot.peer)
        .map(|peer| peer.address)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Steps {
    asks: [RadioAsk; CAPACITY],
    count: usize,
}

impl Steps {
    const fn new() -> Self {
        Self {
            asks: [RadioAsk::Disconnect; CAPACITY],
            count: 0,
        }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[RadioAsk] {
        self.asks.get(..self.count).unwrap_or(&self.asks)
    }

    fn take(&mut self, ask: RadioAsk) {
        match ask {
            RadioAsk::Advertise(_) => self.drop_advertising(),
            RadioAsk::Disconnect if self.as_slice().contains(&RadioAsk::Disconnect) => return,
            RadioAsk::Disconnect
            | RadioAsk::Accept(_)
            | RadioAsk::Keep(_)
            | RadioAsk::Forget(_)
            | RadioAsk::Link(_) => {}
        }
        if let Some(slot) = self.asks.get_mut(self.count) {
            *slot = ask;
            self.count += 1;
        }
    }

    fn drop_advertising(&mut self) {
        let mut kept = 0;
        for index in 0..self.count {
            let ask = self.asks.get(index).copied();
            if let Some(ask) = ask.filter(|ask| !matches!(ask, RadioAsk::Advertise(_)))
                && let Some(slot) = self.asks.get_mut(kept)
            {
                *slot = ask;
                kept += 1;
            }
        }
        self.count = kept;
    }
}

pub fn pair(radio: &mut Radio, host: RadioHost) -> Steps {
    let mut steps = Steps::new();
    for event in [RadioEvent::Choose(host), RadioEvent::Pair] {
        for ask in radio.take(event).as_slice() {
            steps.take(*ask);
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use device_core::radio::Advertisement;

    #[test]
    fn replacing_an_advertisement_preserves_other_commands_in_order() {
        let announce = |discoverable| {
            RadioAsk::Advertise(Advertisement {
                address: [1; 6],
                discoverable,
            })
        };
        let mut steps = Steps::new();
        for ask in [
            RadioAsk::Link(true),
            announce(false),
            RadioAsk::Accept(false),
            announce(true),
        ] {
            steps.take(ask);
        }
        assert_eq!(
            steps.as_slice(),
            &[
                RadioAsk::Link(true),
                RadioAsk::Accept(false),
                announce(true)
            ]
        );
    }
}

use crate::{
    record::{self, CHECKSUM_BYTES, HEADER_BYTES, RecordFault},
    settings::RadioHost,
};

pub const MAGIC: [u8; 4] = *b"P4KH";
pub const FORMAT: u8 = 1;
const SLOT_BYTES: usize = 9;
pub const RECORD_CAPACITY: usize =
    HEADER_BYTES + RadioHost::ALL.len() * SLOT_BYTES + CHECKSUM_BYTES;
const STATIC_BITS: u8 = 0xC0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peer {
    pub random: bool,
    pub address: [u8; 6],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Slot {
    pub count: u8,
    pub peer: Option<Peer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hosts {
    pub slots: [Slot; 3],
}

const fn index(host: RadioHost) -> usize {
    match host {
        RadioHost::First => 0,
        RadioHost::Second => 1,
        RadioHost::Third => 2,
    }
}

pub fn encode(hosts: &Hosts, out: &mut [u8]) -> Result<usize, RecordFault> {
    record::write(out, MAGIC, FORMAT, |writer| {
        for slot in &hosts.slots {
            writer.byte(slot.count);
            match slot.peer {
                Some(peer) => {
                    writer.byte(1);
                    writer.byte(u8::from(peer.random));
                    writer.bytes(&peer.address);
                }
                None => writer.bytes(&[0; SLOT_BYTES - 1]),
            }
        }
    })
}

fn flag(byte: u8) -> Result<bool, RecordFault> {
    match byte {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(RecordFault::Tag(other)),
    }
}

pub fn decode(bytes: &[u8]) -> Result<Hosts, RecordFault> {
    let mut reader = record::open(bytes, MAGIC, FORMAT)?;
    let mut hosts = Hosts::default();
    for slot in &mut hosts.slots {
        let count = reader.byte()?;
        let bonded = flag(reader.byte()?)?;
        let random = flag(reader.byte()?)?;
        let address: [u8; 6] = reader
            .bytes(6)?
            .try_into()
            .map_err(|_| RecordFault::Truncated)?;
        *slot = Slot {
            count,
            peer: bonded.then_some(Peer { random, address }),
        };
    }
    reader.finish()?;
    Ok(hosts)
}

#[must_use]
pub const fn address(chip: [u8; 6], host: RadioHost, count: u8) -> [u8; 6] {
    let [high, second, third, fourth, fifth, low] = chip;
    let mut moved = [
        high | STATIC_BITS,
        second,
        third,
        fourth ^ host.number(),
        fifth ^ count,
        low,
    ];
    let zeros = moved[0] & !STATIC_BITS == 0
        && moved[1] == 0
        && moved[2] == 0
        && moved[3] == 0
        && moved[4] == 0
        && moved[5] == 0;
    let ones = moved[0] == 0xFF
        && moved[1] == 0xFF
        && moved[2] == 0xFF
        && moved[3] == 0xFF
        && moved[4] == 0xFF
        && moved[5] == 0xFF;
    if zeros || ones {
        moved[5] ^= 1;
    }
    moved
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Advertisement {
    pub address: [u8; 6],
    pub discoverable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioEvent {
    Choose(RadioHost),
    Pair,
    Connected,
    StaleCentral,
    Disconnected,
    SecurityRequest,
    Secured(Peer),
    Unsecured,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioAsk {
    Disconnect,
    Advertise(Advertisement),
    Accept(bool),
    Keep(Hosts),
    Forget(Peer),
    Link(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadioAsks {
    asks: [RadioAsk; 3],
    count: usize,
}

impl RadioAsks {
    const NONE: Self = Self {
        asks: [RadioAsk::Disconnect; 3],
        count: 0,
    };

    fn push(&mut self, ask: RadioAsk) {
        if let Some(slot) = self.asks.get_mut(self.count) {
            *slot = ask;
            self.count += 1;
        }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[RadioAsk] {
        self.asks.get(..self.count).unwrap_or(&self.asks)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Radio {
    chip: [u8; 6],
    hosts: Hosts,
    chosen: RadioHost,
    pairing: bool,
    connected: bool,
    secured: bool,
    dropping: bool,
    awaiting_choice: bool,
}

impl Radio {
    #[must_use]
    pub const fn new(chip: [u8; 6], hosts: Hosts, chosen: RadioHost) -> Self {
        Self {
            chip,
            hosts,
            chosen,
            pairing: false,
            connected: false,
            secured: false,
            dropping: false,
            awaiting_choice: true,
        }
    }

    #[must_use]
    pub const fn hosts(&self) -> Hosts {
        self.hosts
    }

    const fn slot(&self) -> Slot {
        self.hosts.slots[index(self.chosen)]
    }

    const fn accepting(&self) -> bool {
        self.pairing || self.slot().peer.is_none()
    }

    const fn count(&self) -> u8 {
        self.slot().count.wrapping_add(self.pairing as u8)
    }

    #[must_use]
    pub const fn advertisement(&self) -> Advertisement {
        Advertisement {
            address: address(self.chip, self.chosen, self.count()),
            discoverable: self.accepting(),
        }
    }

    pub fn take(&mut self, event: RadioEvent) -> RadioAsks {
        let mut asks = RadioAsks::NONE;
        match event {
            RadioEvent::Choose(host)
                if host == self.chosen && !self.pairing && !self.awaiting_choice => {}
            RadioEvent::Choose(host) => {
                self.chosen = host;
                self.pairing = false;
                self.awaiting_choice = false;
                self.moved(&mut asks);
            }
            RadioEvent::Pair => {
                self.pairing = true;
                self.awaiting_choice = false;
                self.moved(&mut asks);
            }
            RadioEvent::Connected => self.connected = true,
            RadioEvent::StaleCentral => {
                self.connected = true;
                self.drop_link(&mut asks);
            }
            RadioEvent::Disconnected => {
                if self.secured {
                    asks.push(RadioAsk::Link(false));
                }
                self.connected = false;
                self.secured = false;
                self.dropping = false;
                asks.push(RadioAsk::Advertise(self.advertisement()));
            }
            RadioEvent::SecurityRequest if self.dropping => asks.push(RadioAsk::Accept(false)),
            RadioEvent::SecurityRequest => asks.push(RadioAsk::Accept(self.accepting())),
            RadioEvent::Secured(_) | RadioEvent::Unsecured if self.dropping => {}
            RadioEvent::Secured(peer) if self.accepting() => self.bond(peer, &mut asks),
            RadioEvent::Secured(peer) if self.slot().peer == Some(peer) => {
                self.secured = true;
                asks.push(RadioAsk::Link(true));
            }
            RadioEvent::Secured(_) => self.drop_link(&mut asks),
            RadioEvent::Unsecured if self.connected => self.drop_link(&mut asks),
            RadioEvent::Unsecured => {}
        }
        asks
    }

    fn drop_link(&mut self, asks: &mut RadioAsks) {
        if self.secured {
            asks.push(RadioAsk::Link(false));
        }
        self.secured = false;
        self.dropping = true;
        asks.push(RadioAsk::Disconnect);
    }

    fn moved(&mut self, asks: &mut RadioAsks) {
        if self.connected {
            self.drop_link(asks);
        } else {
            asks.push(RadioAsk::Advertise(self.advertisement()));
        }
    }

    fn bond(&mut self, peer: Peer, asks: &mut RadioAsks) {
        let chosen = index(self.chosen);
        let earlier = self.slot().peer;
        let count = self.count();
        for (place, slot) in self.hosts.slots.iter_mut().enumerate() {
            if place == chosen {
                *slot = Slot {
                    count,
                    peer: Some(peer),
                };
            } else if slot.peer == Some(peer) {
                slot.peer = None;
            }
        }
        self.pairing = false;
        self.secured = true;
        if let Some(earlier) = earlier.filter(|earlier| *earlier != peer) {
            asks.push(RadioAsk::Forget(earlier));
        }
        asks.push(RadioAsk::Keep(self.hosts));
        asks.push(RadioAsk::Link(true));
    }
}

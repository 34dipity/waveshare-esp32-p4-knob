use core::fmt;

use crate::record::{self, CHECKSUM_BYTES, HEADER_BYTES, RecordFault};

pub const MAGIC: [u8; 4] = *b"P4KW";
pub const FORMAT: u8 = 1;
pub const SSID_CAPACITY: usize = 32;
pub const SHORTEST_PASSPHRASE: usize = 8;
pub const LONGEST_PASSPHRASE: usize = 63;
pub const KEY_DIGITS: usize = 64;
pub const RECORD_CAPACITY: usize =
    HEADER_BYTES + 1 + SSID_CAPACITY + 1 + 1 + KEY_DIGITS + CHECKSUM_BYTES;

const OPEN: u8 = 0;
const PROTECTED: u8 = 1;
const FIRST_CHARACTER: u8 = 0x20;
const LAST_CHARACTER: u8 = 0x7E;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SsidFault {
    Empty,
    Long,
    Zero,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassphraseFault {
    Short,
    Long,
    Character,
    Digit,
}

#[derive(PartialEq, Eq)]
pub struct Ssid {
    octets: [u8; SSID_CAPACITY],
    length: u8,
}

impl Ssid {
    pub fn new(octets: &[u8]) -> Result<Self, SsidFault> {
        let length = match octets.len() {
            0 => return Err(SsidFault::Empty),
            length @ 1..=SSID_CAPACITY => length,
            _ => return Err(SsidFault::Long),
        };
        if octets.contains(&0) {
            return Err(SsidFault::Zero);
        }
        let mut held = [0; SSID_CAPACITY];
        held[..length].copy_from_slice(octets);
        Ok(Self {
            octets: held,
            length: length as u8,
        })
    }

    fn octets(&self) -> &[u8] {
        &self.octets[..usize::from(self.length)]
    }
}

impl fmt::Debug for Ssid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Ssid")
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}

#[derive(PartialEq, Eq)]
pub struct Passphrase {
    bytes: [u8; KEY_DIGITS],
    length: u8,
}

impl Passphrase {
    pub fn new(bytes: &[u8]) -> Result<Self, PassphraseFault> {
        let (fits, fault): (fn(&u8) -> bool, PassphraseFault) = match bytes.len() {
            0..SHORTEST_PASSPHRASE => return Err(PassphraseFault::Short),
            SHORTEST_PASSPHRASE..=LONGEST_PASSPHRASE => (is_character, PassphraseFault::Character),
            KEY_DIGITS => (u8::is_ascii_hexdigit, PassphraseFault::Digit),
            _ => return Err(PassphraseFault::Long),
        };
        if !bytes.iter().all(fits) {
            return Err(fault);
        }
        let mut held = [0; KEY_DIGITS];
        held[..bytes.len()].copy_from_slice(bytes);
        Ok(Self {
            bytes: held,
            length: bytes.len() as u8,
        })
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.length)]
    }
}

impl fmt::Debug for Passphrase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Passphrase")
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}

const fn is_character(byte: &u8) -> bool {
    matches!(*byte, FIRST_CHARACTER..=LAST_CHARACTER)
}

#[derive(PartialEq, Eq)]
pub struct Credentials {
    ssid: Ssid,
    passphrase: Option<Passphrase>,
}

impl Credentials {
    #[must_use]
    pub const fn open(ssid: Ssid) -> Self {
        Self {
            ssid,
            passphrase: None,
        }
    }

    #[must_use]
    pub const fn protected(ssid: Ssid, passphrase: Passphrase) -> Self {
        Self {
            ssid,
            passphrase: Some(passphrase),
        }
    }

    #[must_use]
    pub fn reveal(&self) -> Revealed<'_> {
        Revealed {
            ssid: self.ssid.octets(),
            passphrase: self.passphrase.as_ref().map(Passphrase::bytes),
        }
    }

    #[must_use]
    pub fn lengths(&self) -> Lengths {
        Lengths {
            ssid: self.ssid.length,
            passphrase: self.passphrase.as_ref().map(|passphrase| passphrase.length),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lengths {
    pub ssid: u8,
    pub passphrase: Option<u8>,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Credentials")
            .field("ssid", &self.ssid)
            .field("passphrase", &self.passphrase)
            .finish()
    }
}

pub struct Revealed<'a> {
    pub ssid: &'a [u8],
    pub passphrase: Option<&'a [u8]>,
}

pub fn encode(credentials: &Credentials, out: &mut [u8]) -> Result<usize, RecordFault> {
    record::write(out, MAGIC, FORMAT, |writer| {
        writer.byte(credentials.ssid.length);
        writer.bytes(credentials.ssid.octets());
        match &credentials.passphrase {
            None => writer.byte(OPEN),
            Some(passphrase) => {
                writer.byte(PROTECTED);
                writer.byte(passphrase.length);
                writer.bytes(passphrase.bytes());
            }
        }
    })
}

pub fn decode(bytes: &[u8]) -> Result<Credentials, RecordFault> {
    let mut reader = record::open(bytes, MAGIC, FORMAT)?;
    let length = reader.byte()?;
    let ssid = Ssid::new(reader.bytes(usize::from(length))?).map_err(ssid_fault)?;
    let credentials = match reader.byte()? {
        OPEN => Credentials::open(ssid),
        PROTECTED => {
            let length = reader.byte()?;
            let passphrase =
                Passphrase::new(reader.bytes(usize::from(length))?).map_err(passphrase_fault)?;
            Credentials::protected(ssid, passphrase)
        }
        kind => return Err(RecordFault::Tag(kind)),
    };
    reader.finish()?;
    Ok(credentials)
}

const fn ssid_fault(fault: SsidFault) -> RecordFault {
    match fault {
        SsidFault::Empty | SsidFault::Long => RecordFault::Capacity,
        SsidFault::Zero => RecordFault::Text,
    }
}

const fn passphrase_fault(fault: PassphraseFault) -> RecordFault {
    match fault {
        PassphraseFault::Short | PassphraseFault::Long => RecordFault::Capacity,
        PassphraseFault::Character | PassphraseFault::Digit => RecordFault::Text,
    }
}

pub const FIRST_WAIT_US: u64 = 2_000_000;
pub const LONGEST_WAIT_US: u64 = 300_000_000;
pub const SYNCHRONIZED_WAIT_US: u64 = 3_600_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StationEvent {
    Kept,
    Forgotten,
    Joined,
    Failed,
    Lost,
    Waited,
    Synchronized,
    Unsynchronized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StationAsk {
    Join,
    Leave,
    Wait(u64),
    Synchronize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Station {
    Unset,
    Joining { failures: u16 },
    Waiting { failures: u16 },
    Up { failures: u16 },
}

impl Station {
    #[must_use]
    pub const fn take(self, event: StationEvent) -> (Self, Option<StationAsk>) {
        match (self, event) {
            (_, StationEvent::Kept) | (Self::Up { .. }, StationEvent::Lost) => {
                (Self::Joining { failures: 0 }, Some(StationAsk::Join))
            }
            (Self::Unset, StationEvent::Forgotten) => (Self::Unset, None),
            (
                Self::Joining { .. } | Self::Waiting { .. } | Self::Up { .. },
                StationEvent::Forgotten,
            ) => (Self::Unset, Some(StationAsk::Leave)),
            (Self::Joining { .. }, StationEvent::Joined) => {
                (Self::Up { failures: 0 }, Some(StationAsk::Synchronize))
            }
            (Self::Up { .. }, StationEvent::Synchronized) => (
                Self::Up { failures: 0 },
                Some(StationAsk::Wait(SYNCHRONIZED_WAIT_US)),
            ),
            (Self::Up { failures }, StationEvent::Unsynchronized) => {
                let failures = failures.saturating_add(1);
                (
                    Self::Up { failures },
                    Some(StationAsk::Wait(wait_after(failures))),
                )
            }
            (Self::Up { failures }, StationEvent::Waited) => {
                (Self::Up { failures }, Some(StationAsk::Synchronize))
            }
            (Self::Joining { failures }, StationEvent::Failed) => {
                let failures = failures.saturating_add(1);
                (
                    Self::Waiting { failures },
                    Some(StationAsk::Wait(wait_after(failures))),
                )
            }
            (Self::Waiting { failures }, StationEvent::Waited) => {
                (Self::Joining { failures }, Some(StationAsk::Join))
            }
            (
                Self::Unset,
                StationEvent::Joined
                | StationEvent::Failed
                | StationEvent::Lost
                | StationEvent::Waited
                | StationEvent::Synchronized
                | StationEvent::Unsynchronized,
            )
            | (
                Self::Joining { .. },
                StationEvent::Lost
                | StationEvent::Waited
                | StationEvent::Synchronized
                | StationEvent::Unsynchronized,
            )
            | (
                Self::Waiting { .. },
                StationEvent::Joined
                | StationEvent::Failed
                | StationEvent::Lost
                | StationEvent::Synchronized
                | StationEvent::Unsynchronized,
            )
            | (Self::Up { .. }, StationEvent::Joined | StationEvent::Failed) => (self, None),
        }
    }
}

const LONGEST_DOUBLINGS: u16 = (LONGEST_WAIT_US / FIRST_WAIT_US).ilog2() as u16 + 1;

#[must_use]
pub const fn wait_after(failures: u16) -> u64 {
    let doublings = failures.saturating_sub(1);
    if doublings < LONGEST_DOUBLINGS {
        FIRST_WAIT_US << doublings
    } else {
        LONGEST_WAIT_US
    }
}

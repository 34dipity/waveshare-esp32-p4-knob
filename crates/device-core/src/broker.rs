use core::{fmt, num::NonZeroU16};

use crate::record::{self, CHECKSUM_BYTES, HEADER_BYTES, RecordFault};

pub const MAGIC: [u8; 4] = *b"P4KB";
pub const FORMAT: u8 = 1;
pub const HOST_CAPACITY: usize = 64;
pub const LABEL_CAPACITY: usize = 63;
pub const SECRET_CAPACITY: usize = 64;
pub const DEFAULT_PORT: u16 = 1883;
pub const RECORD_CAPACITY: usize = HEADER_BYTES
    + 1
    + HOST_CAPACITY
    + 2
    + 1
    + 1
    + SECRET_CAPACITY
    + 1
    + SECRET_CAPACITY
    + CHECKSUM_BYTES;

const ANONYMOUS: u8 = 0;
const USER: u8 = 1;
const LOGIN: u8 = 2;
const FIRST_CHARACTER: u8 = 0x20;
const LAST_CHARACTER: u8 = 0x7E;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostFault {
    Empty,
    Long,
    Character,
    Label,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortFault {
    Digits,
    Zero,
    Large,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressFault {
    Host(HostFault),
    Port(PortFault),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretFault {
    Empty,
    Long,
    Character,
}

#[derive(PartialEq, Eq)]
pub struct Host {
    bytes: [u8; HOST_CAPACITY],
    length: u8,
}

impl Host {
    pub fn new(text: &[u8]) -> Result<Self, HostFault> {
        let length = match text.len() {
            0 => return Err(HostFault::Empty),
            length @ 1..=HOST_CAPACITY => length,
            _ => return Err(HostFault::Long),
        };
        if !text
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'))
        {
            return Err(HostFault::Character);
        }
        let fits = |label: &[u8]| {
            (1..=LABEL_CAPACITY).contains(&label.len())
                && label.first() != Some(&b'-')
                && label.last() != Some(&b'-')
        };
        if !text.split(|byte| *byte == b'.').all(fits) {
            return Err(HostFault::Label);
        }
        let mut bytes = [0; HOST_CAPACITY];
        bytes[..length].copy_from_slice(text);
        Ok(Self {
            bytes,
            length: length as u8,
        })
    }

    #[must_use]
    pub const fn length(&self) -> u8 {
        self.length
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.length)]
    }
}

impl fmt::Debug for Host {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Host")
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}

#[derive(PartialEq, Eq)]
pub struct Secret {
    bytes: [u8; SECRET_CAPACITY],
    length: u8,
}

impl Secret {
    pub fn new(bytes: &[u8]) -> Result<Self, SecretFault> {
        let length = match bytes.len() {
            0 => return Err(SecretFault::Empty),
            length @ 1..=SECRET_CAPACITY => length,
            _ => return Err(SecretFault::Long),
        };
        if !bytes
            .iter()
            .all(|byte| matches!(byte, FIRST_CHARACTER..=LAST_CHARACTER))
        {
            return Err(SecretFault::Character);
        }
        let mut held = [0; SECRET_CAPACITY];
        held[..length].copy_from_slice(bytes);
        Ok(Self {
            bytes: held,
            length: length as u8,
        })
    }

    #[must_use]
    pub const fn length(&self) -> u8 {
        self.length
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.length)]
    }
}

fn text(bytes: &[u8]) -> &str {
    core::str::from_utf8(bytes).unwrap_or_default()
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Secret")
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}

#[derive(PartialEq, Eq)]
pub struct Broker {
    host: Host,
    port: NonZeroU16,
    user: Option<Secret>,
    password: Option<Secret>,
}

impl Broker {
    #[must_use]
    pub const fn anonymous(host: Host, port: NonZeroU16) -> Self {
        Self {
            host,
            port,
            user: None,
            password: None,
        }
    }

    #[must_use]
    pub const fn with_user(host: Host, port: NonZeroU16, user: Secret) -> Self {
        Self {
            host,
            port,
            user: Some(user),
            password: None,
        }
    }

    #[must_use]
    pub const fn with_login(host: Host, port: NonZeroU16, user: Secret, password: Secret) -> Self {
        Self {
            host,
            port,
            user: Some(user),
            password: Some(password),
        }
    }

    #[must_use]
    pub fn reveal(&self) -> Revealed<'_> {
        Revealed {
            host: text(self.host.bytes()),
            port: self.port.get(),
            user: self.user.as_ref().map(|user| text(user.bytes())),
            password: self
                .password
                .as_ref()
                .map(|password| text(password.bytes())),
        }
    }

    #[must_use]
    pub fn lengths(&self) -> Lengths {
        Lengths {
            host: self.host.length,
            port: self.port.get(),
            user: self.user.as_ref().map(Secret::length),
            password: self.password.as_ref().map(Secret::length),
        }
    }
}

impl fmt::Debug for Broker {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Broker")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("password", &self.password)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lengths {
    pub host: u8,
    pub port: u16,
    pub user: Option<u8>,
    pub password: Option<u8>,
}

pub struct Revealed<'a> {
    pub host: &'a str,
    pub port: u16,
    pub user: Option<&'a str>,
    pub password: Option<&'a str>,
}

pub fn address(text: &str) -> Result<(Host, NonZeroU16), AddressFault> {
    let (host, port) = match text.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (text, None),
    };
    let host = Host::new(host.as_bytes()).map_err(AddressFault::Host)?;
    let port = match port {
        None => NonZeroU16::new(DEFAULT_PORT).ok_or(AddressFault::Port(PortFault::Zero))?,
        Some(digits) => number(digits).map_err(AddressFault::Port)?,
    };
    Ok((host, port))
}

fn number(digits: &str) -> Result<NonZeroU16, PortFault> {
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(PortFault::Digits);
    }
    let value: u16 = digits.parse().map_err(|_| PortFault::Large)?;
    NonZeroU16::new(value).ok_or(PortFault::Zero)
}

pub fn encode(broker: &Broker, out: &mut [u8]) -> Result<usize, RecordFault> {
    record::write(out, MAGIC, FORMAT, |writer| {
        writer.byte(broker.host.length);
        writer.bytes(broker.host.bytes());
        writer.bytes(&broker.port.get().to_le_bytes());
        match (&broker.user, &broker.password) {
            (None, _) => writer.byte(ANONYMOUS),
            (Some(user), None) => {
                writer.byte(USER);
                writer.byte(user.length);
                writer.bytes(user.bytes());
            }
            (Some(user), Some(password)) => {
                writer.byte(LOGIN);
                writer.byte(user.length);
                writer.bytes(user.bytes());
                writer.byte(password.length);
                writer.bytes(password.bytes());
            }
        }
    })
}

pub fn decode(bytes: &[u8]) -> Result<Broker, RecordFault> {
    let mut reader = record::open(bytes, MAGIC, FORMAT)?;
    let length = reader.byte()?;
    let host = Host::new(reader.bytes(usize::from(length))?).map_err(host_fault)?;
    let [low, high] = reader.bytes(2)? else {
        return Err(RecordFault::Truncated);
    };
    let port = NonZeroU16::new(u16::from_le_bytes([*low, *high])).ok_or(RecordFault::Usage)?;
    let secret = |reader: &mut record::Reader<'_>| {
        let length = reader.byte()?;
        Secret::new(reader.bytes(usize::from(length))?).map_err(secret_fault)
    };
    let broker = match reader.byte()? {
        ANONYMOUS => Broker::anonymous(host, port),
        USER => Broker::with_user(host, port, secret(&mut reader)?),
        LOGIN => {
            let user = secret(&mut reader)?;
            Broker::with_login(host, port, user, secret(&mut reader)?)
        }
        kind => return Err(RecordFault::Tag(kind)),
    };
    reader.finish()?;
    Ok(broker)
}

const fn host_fault(fault: HostFault) -> RecordFault {
    match fault {
        HostFault::Empty | HostFault::Long => RecordFault::Capacity,
        HostFault::Character | HostFault::Label => RecordFault::Text,
    }
}

const fn secret_fault(fault: SecretFault) -> RecordFault {
    match fault {
        SecretFault::Empty | SecretFault::Long => RecordFault::Capacity,
        SecretFault::Character => RecordFault::Text,
    }
}

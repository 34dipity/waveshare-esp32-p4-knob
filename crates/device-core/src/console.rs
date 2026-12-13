use crate::{
    broker::{self, AddressFault, Broker, HostFault, PortFault, Secret, SecretFault},
    diagnostics::{LinkCounters, TimeSync, WifiReading},
    mqtt::ClientPhase,
    wifi::{Credentials, Lengths, Passphrase, PassphraseFault, Ssid, SsidFault, Station},
};
use core::fmt;

pub const LINE_CAPACITY: usize = 224;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineFault {
    TooLong,
    NotText,
    Control,
}

pub struct LineBuffer {
    bytes: [u8; LINE_CAPACITY],
    length: usize,
    fault: Option<LineFault>,
}

impl LineBuffer {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [0; LINE_CAPACITY],
            length: 0,
            fault: None,
        }
    }

    pub fn push(&mut self, byte: u8) -> Option<Result<&str, LineFault>> {
        if byte == b'\n' || byte == b'\r' {
            let length = core::mem::take(&mut self.length);
            return Some(match self.fault.take() {
                Some(fault) => Err(fault),
                None => self
                    .bytes
                    .get(..length)
                    .and_then(|line| core::str::from_utf8(line).ok())
                    .ok_or(LineFault::NotText),
            });
        }
        if self.fault == Some(LineFault::TooLong) {
            return None;
        }
        if byte != b'\t' && byte.is_ascii_control() {
            self.fault = Some(LineFault::Control);
        }
        match self.bytes.get_mut(self.length) {
            Some(slot) => {
                *slot = byte;
                self.length += 1;
            }
            None => self.fault = Some(LineFault::TooLong),
        }
        None
    }

    pub fn feed<R>(
        &mut self,
        byte: u8,
        handle: impl FnOnce(Result<&str, LineFault>) -> R,
    ) -> Option<R> {
        let handled = self.push(byte).map(handle);
        if handled.is_some() {
            self.wipe();
        }
        handled
    }

    pub fn wipe(&mut self) {
        self.bytes.fill(0);
        self.length = 0;
        self.fault = None;
    }

    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.bytes.iter().all(|byte| *byte == 0)
    }
}

impl Default for LineBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for LineBuffer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LineBuffer")
            .field("length", &self.length)
            .field("fault", &self.fault)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Empty,
    Help,
    Info,
    WifiJoin(Credentials),
    WifiForget,
    WifiStatus,
    BrokerKeep(Broker),
    BrokerForget,
    BrokerStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandFault {
    Unknown,
    Name(SsidFault),
    Passphrase(PassphraseFault),
    Address(AddressFault),
    User(SecretFault),
    Password(SecretFault),
}

impl Command {
    pub fn parse(line: &str) -> Result<Self, CommandFault> {
        let line = line.trim_start();
        if let Some(arguments) = line.strip_prefix(JOIN) {
            let (name, passphrase) = match arguments.split_once('\t') {
                Some((name, passphrase)) => (name, Some(passphrase)),
                None => (arguments, None),
            };
            let ssid = Ssid::new(name.as_bytes()).map_err(CommandFault::Name)?;
            return Ok(Self::WifiJoin(match passphrase {
                Some(passphrase) => Credentials::protected(
                    ssid,
                    Passphrase::new(passphrase.as_bytes()).map_err(CommandFault::Passphrase)?,
                ),
                None => Credentials::open(ssid),
            }));
        }
        let plain = line.trim_end();
        if plain == "broker forget" {
            return Ok(Self::BrokerForget);
        }
        if plain == "broker status" {
            return Ok(Self::BrokerStatus);
        }
        if let Some(arguments) = line.strip_prefix(BROKER) {
            return kept_broker(arguments).map(Self::BrokerKeep);
        }
        match plain {
            "" => Ok(Self::Empty),
            "help" => Ok(Self::Help),
            "info" => Ok(Self::Info),
            "wifi forget" => Ok(Self::WifiForget),
            "wifi status" => Ok(Self::WifiStatus),
            _ => Err(CommandFault::Unknown),
        }
    }
}

fn kept_broker(arguments: &str) -> Result<Broker, CommandFault> {
    let mut parts = arguments.splitn(3, '\t');
    let address = parts.next().unwrap_or_default().trim();
    let (host, port) = broker::address(address).map_err(CommandFault::Address)?;
    let user = |text: &str| Secret::new(text.as_bytes()).map_err(CommandFault::User);
    let password = |text: &str| Secret::new(text.as_bytes()).map_err(CommandFault::Password);
    Ok(match (parts.next(), parts.next()) {
        (None, _) => Broker::anonymous(host, port),
        (Some(name), None) => Broker::with_user(host, port, user(name)?),
        (Some(name), Some(secret)) => {
            Broker::with_login(host, port, user(name)?, password(secret)?)
        }
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Help,
    Kept(Lengths),
    Forgotten,
    StoreRefused,
    Status(WifiReading),
    Info {
        version: &'static str,
        slot: u8,
        link: LinkCounters,
        wifi: WifiReading,
    },
    Refused(CommandFault),
    Dropped(LineFault),
    BrokerKept(broker::Lengths),
    BrokerForgotten,
    BrokerStoreRefused,
    BrokerStatus(ClientPhase),
}

const PREFIX: &str = "console ";
const JOIN: &str = "wifi join ";
const BROKER: &str = "broker ";

const fn station(reading: WifiReading) -> (&'static str, u16) {
    match reading.station {
        Station::Unset => ("unset", 0),
        Station::Joining { failures } => ("joining", failures),
        Station::Waiting { failures } => ("waiting", failures),
        Station::Up { .. } => ("up", 0),
    }
}

const fn synchronization(reading: WifiReading) -> &'static str {
    match reading.time {
        TimeSync::Unsynced => "unsynced",
        TimeSync::Synced => "synced",
        TimeSync::Failed => "failed",
    }
}

const fn name_fault(fault: SsidFault) -> &'static str {
    match fault {
        SsidFault::Empty => "empty",
        SsidFault::Long => "longer than 32 octets",
        SsidFault::Zero => "zero octet",
    }
}

const fn passphrase_fault(fault: PassphraseFault) -> &'static str {
    match fault {
        PassphraseFault::Short => "shorter than 8 characters",
        PassphraseFault::Long => "longer than 64 characters",
        PassphraseFault::Character => "character outside 32 to 126",
        PassphraseFault::Digit => "64 characters that aren't all hexadecimal digits",
    }
}

const fn host_fault(fault: HostFault) -> &'static str {
    match fault {
        HostFault::Empty => "empty",
        HostFault::Long => "longer than 64 bytes",
        HostFault::Character => "character outside letters, digits, hyphens, and dots",
        HostFault::Label => {
            "label that is empty, longer than 63 characters, or starts or ends with a hyphen"
        }
    }
}

const fn port_fault(fault: PortFault) -> &'static str {
    match fault {
        PortFault::Digits => "not decimal digits",
        PortFault::Zero => "zero",
        PortFault::Large => "larger than 65535",
    }
}

const fn secret_fault(fault: SecretFault) -> &'static str {
    match fault {
        SecretFault::Empty => "empty",
        SecretFault::Long => "longer than 64 characters",
        SecretFault::Character => "character outside 32 to 126",
    }
}

fn written(formatter: &mut fmt::Formatter<'_>, length: Option<u8>) -> fmt::Result {
    match length {
        Some(length) => write!(formatter, "{length}"),
        None => formatter.write_str("none"),
    }
}

const fn line_fault(fault: LineFault) -> &'static str {
    match fault {
        LineFault::TooLong => "too long",
        LineFault::NotText => "not text",
        LineFault::Control => "control character",
    }
}

impl fmt::Display for Reply {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(PREFIX)?;
        match *self {
            Self::Help => formatter.write_str(
                "commands: help, info, wifi join NAME<TAB>PASSPHRASE, wifi join NAME, wifi forget, wifi status, broker HOST[:PORT][<TAB>USER[<TAB>PASSWORD]], broker forget, broker status",
            ),
            Self::Kept(lengths) => {
                write!(formatter, "wifi kept name={} passphrase=", lengths.ssid)?;
                match lengths.passphrase {
                    Some(characters) => write!(formatter, "{characters}"),
                    None => formatter.write_str("open"),
                }
            }
            Self::Forgotten => formatter.write_str("wifi forgot"),
            Self::StoreRefused => formatter.write_str("wifi store refused"),
            Self::Status(reading) => {
                let (state, failures) = station(reading);
                write!(
                    formatter,
                    "wifi state={state} failures={failures} time={}",
                    synchronization(reading)
                )
            }
            Self::Info {
                version,
                slot,
                link,
                wifi,
            } => write!(
                formatter,
                "info version={version} slot={slot} frames={} refused={} departures={} wifi={} time={}",
                link.frames,
                link.refused,
                link.departures,
                station(wifi).0,
                synchronization(wifi)
            ),
            Self::Refused(CommandFault::Unknown) => {
                formatter.write_str("unknown command, and help lists the commands")
            }
            Self::Refused(CommandFault::Name(fault)) => {
                write!(formatter, "wifi refused the name: {}", name_fault(fault))
            }
            Self::Refused(CommandFault::Passphrase(fault)) => write!(
                formatter,
                "wifi refused the passphrase: {}",
                passphrase_fault(fault)
            ),
            Self::Dropped(fault) => write!(formatter, "line dropped: {}", line_fault(fault)),
            Self::BrokerKept(lengths) => {
                write!(
                    formatter,
                    "broker kept host={} port={} user=",
                    lengths.host, lengths.port
                )?;
                written(formatter, lengths.user)?;
                formatter.write_str(" password=")?;
                written(formatter, lengths.password)
            }
            Self::BrokerForgotten => formatter.write_str("broker forgot"),
            Self::BrokerStoreRefused => formatter.write_str("broker store refused"),
            Self::BrokerStatus(phase) => write!(
                formatter,
                "broker state={}",
                match phase {
                    ClientPhase::Unset => "unset",
                    ClientPhase::Parked => "waiting",
                    ClientPhase::Connecting => "connecting",
                    ClientPhase::Connected => "connected",
                }
            ),
            Self::Refused(CommandFault::Address(AddressFault::Host(fault))) => {
                write!(formatter, "broker refused the host: {}", host_fault(fault))
            }
            Self::Refused(CommandFault::Address(AddressFault::Port(fault))) => {
                write!(formatter, "broker refused the port: {}", port_fault(fault))
            }
            Self::Refused(CommandFault::User(fault)) => {
                write!(formatter, "broker refused the user: {}", secret_fault(fault))
            }
            Self::Refused(CommandFault::Password(fault)) => write!(
                formatter,
                "broker refused the password: {}",
                secret_fault(fault)
            ),
        }
    }
}

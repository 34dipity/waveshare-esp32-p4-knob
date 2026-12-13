use device_core::broker::{self, AddressFault, Broker, HostFault, PortFault, Secret, SecretFault};
use std::{
    fmt,
    io::{self, BufRead},
};

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Keep(Broker),
    Forget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerFault {
    Usage,
    Address(AddressFault),
    User(SecretFault),
    NoPassword,
    Input(io::ErrorKind),
    Password { fault: SecretFault, length: usize },
}

impl fmt::Display for BrokerFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => formatter.write_str(
                "broker takes an address, an address with --user and a user, the same with --no-password, or --forget",
            ),
            Self::Address(AddressFault::Host(fault)) => write!(
                formatter,
                "the host of the address {}",
                match fault {
                    HostFault::Empty => "is empty",
                    HostFault::Long => "holds more than 64 bytes",
                    HostFault::Character => {
                        "holds a byte other than a letter, a digit, a hyphen, or a dot"
                    }
                    HostFault::Label => {
                        "holds a label that is empty, longer than 63 bytes, or starts or ends with a hyphen"
                    }
                }
            ),
            Self::Address(AddressFault::Port(fault)) => write!(
                formatter,
                "the port of the address {}",
                match fault {
                    PortFault::Digits => "isn't a decimal number",
                    PortFault::Zero => "is zero",
                    PortFault::Large => "passes 65535",
                }
            ),
            Self::User(fault) => write!(formatter, "the user {}", secret_fault(*fault)),
            Self::NoPassword => formatter.write_str(
                "the first line of the input holds no password, and --no-password names a user without one",
            ),
            Self::Input(kind) => write!(formatter, "the input failed: {kind}"),
            Self::Password { fault, length } => write!(
                formatter,
                "the password of {length} bytes {}",
                secret_fault(*fault)
            ),
        }
    }
}

const fn secret_fault(fault: SecretFault) -> &'static str {
    match fault {
        SecretFault::Empty => "is empty",
        SecretFault::Long => "holds more than 64 characters",
        SecretFault::Character => "holds a byte outside the characters from 32 to 126",
    }
}

impl std::error::Error for BrokerFault {}

pub fn request(words: &[&str], mut input: impl BufRead) -> Result<Request, BrokerFault> {
    let (address, user, unprotected) = match words {
        ["--forget"] => return Ok(Request::Forget),
        [address] => (*address, None, false),
        [address, "--user", user] => (*address, Some(*user), false),
        [address, "--user", user, "--no-password"] => (*address, Some(*user), true),
        _ => return Err(BrokerFault::Usage),
    };
    if address.starts_with("--") || user.is_some_and(|user| user.starts_with("--")) {
        return Err(BrokerFault::Usage);
    }
    let (host, port) = broker::address(address).map_err(BrokerFault::Address)?;
    let Some(user) = user else {
        return Ok(Request::Keep(Broker::anonymous(host, port)));
    };
    let user = Secret::new(user.as_bytes()).map_err(BrokerFault::User)?;
    if unprotected {
        return Ok(Request::Keep(Broker::with_user(host, port, user)));
    }
    let mut line = Vec::new();
    input
        .read_until(b'\n', &mut line)
        .map_err(|error| BrokerFault::Input(error.kind()))?;
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    }
    if line.is_empty() {
        return Err(BrokerFault::NoPassword);
    }
    let password = Secret::new(&line).map_err(|fault| BrokerFault::Password {
        fault,
        length: line.len(),
    });
    line.fill(0);
    Ok(Request::Keep(Broker::with_login(
        host, port, user, password?,
    )))
}

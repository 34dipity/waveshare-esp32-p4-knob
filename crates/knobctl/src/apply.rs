use crate::client::{Client, ClientFault, Transport, Welcome};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyFault {
    Client(ClientFault),
    Gone,
    Mismatch(u8),
}

impl fmt::Display for ApplyFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Client(fault) => fault.fmt(formatter),
            Self::Gone => formatter.write_str("the device never returned after the write"),
            Self::Mismatch(slot) => write!(
                formatter,
                "slot {slot} holds another profile after the write"
            ),
        }
    }
}

impl std::error::Error for ApplyFault {}

pub fn apply<T: Transport>(
    client: Client<T>,
    slot: u8,
    record: &[u8],
    mut reopen: impl FnMut() -> Option<Client<T>>,
) -> Result<Welcome, ApplyFault> {
    let mut client = client;
    match client.write(slot, record) {
        Ok(()) | Err(ClientFault::Silent | ClientFault::Channel(_)) => {}
        Err(fault) => return Err(ApplyFault::Client(fault)),
    }
    drop(client);
    let mut client = reopen().ok_or(ApplyFault::Gone)?;
    let stored = client.read(slot).map_err(ApplyFault::Client)?;
    if stored != record {
        return Err(ApplyFault::Mismatch(slot));
    }
    client.hello().map_err(ApplyFault::Client)
}

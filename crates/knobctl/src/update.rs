use crate::client::{Client, ClientFault, Transport};
use device_core::update::PREFIX_BYTES;
use host_link::message::{CHUNK_LIMIT, Refusal};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Open,
    Chunk { offset: u32 },
    Finish,
}

impl fmt::Display for Step {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open => formatter.write_str("the update"),
            Self::Chunk { offset } => write!(formatter, "the chunk at offset {offset}"),
            Self::Finish => formatter.write_str("the end of the image"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateFault {
    Long(usize),
    Refused { step: Step, reason: Refusal },
    Client(ClientFault),
}

impl fmt::Display for UpdateFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Long(length) => write!(
                formatter,
                "the image holds {length} bytes, and an update names at most {} bytes",
                u32::MAX
            ),
            Self::Refused { step, reason } => {
                write!(formatter, "the device refused {step}, because ")?;
                because(formatter, *step, *reason)
            }
            Self::Client(fault) => fault.fmt(formatter),
        }
    }
}

impl std::error::Error for UpdateFault {}

fn because(formatter: &mut fmt::Formatter<'_>, step: Step, reason: Refusal) -> fmt::Result {
    match reason {
        Refusal::Image => formatter.write_str(
            "the update check refuses its first bytes for the chip revision of the device",
        ),
        Refusal::Order => formatter.write_str("the image so far ends at another offset"),
        Refusal::Length => match step {
            Step::Open => write!(
                formatter,
                "an image holds at least the {PREFIX_BYTES} bytes that the update check reads"
            ),
            Step::Chunk { .. } => {
                formatter.write_str("the chunk ends past the length of the update")
            }
            Step::Finish => {
                formatter.write_str("the image holds fewer bytes than the length of the update")
            }
        },
        Refusal::Closed => formatter.write_str("it holds no open update"),
        Refusal::Store => formatter.write_str("its update slot failed, and no update stays open"),
        Refusal::Format => formatter.write_str("it reads another format of the host link"),
        Refusal::Slot | Refusal::Record | Refusal::Unexpected | Refusal::Dial | Refusal::Gauge => {
            formatter.write_str("it takes no such message from a host")
        }
    }
}

pub fn send<T: Transport>(client: &mut Client<T>, image: &[u8]) -> Result<(), UpdateFault> {
    let length = u32::try_from(image.len()).map_err(|_| UpdateFault::Long(image.len()))?;
    client
        .open_update(length)
        .map_err(|fault| refused(Step::Open, fault))?;
    let mut offset = 0_u32;
    for chunk in image.chunks(CHUNK_LIMIT) {
        client
            .send_chunk(offset, chunk)
            .map_err(|fault| refused(Step::Chunk { offset }, fault))?;
        offset = offset.saturating_add(u32::try_from(chunk.len()).unwrap_or(u32::MAX));
    }
    client
        .finish_update()
        .map_err(|fault| refused(Step::Finish, fault))
}

fn refused(step: Step, fault: ClientFault) -> UpdateFault {
    match fault {
        ClientFault::Refused(reason) => UpdateFault::Refused { step, reason },
        ClientFault::Channel(_)
        | ClientFault::Silent
        | ClientFault::Slot(_)
        | ClientFault::Record => UpdateFault::Client(fault),
    }
}

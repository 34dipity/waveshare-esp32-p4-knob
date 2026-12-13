use crate::{broker::ANNOUNCE_BYTES, ports::ProfileStore};
use device_core::{
    binding::Profile,
    console::LineBuffer,
    profile::{self, RECORD_CAPACITY},
};
use host_link::{
    FRAME_CAPACITY,
    message::{Filled, PAYLOAD_CAPACITY, RECORD_LIMIT, Slot},
};

pub const SLOTS: usize = Slot::COUNT as usize;

const _: () = assert!(
    RECORD_CAPACITY <= RECORD_LIMIT,
    "a host message has to carry the longest profile record"
);

const _: () = assert!(
    SLOTS == profile::SLOTS,
    "the host link names each profile slot of the core"
);

#[derive(Debug, Clone, Copy)]
pub struct Slots<'a> {
    profiles: &'a [Option<Profile>],
    first: &'a Profile,
}

impl<'a> Slots<'a> {
    #[must_use]
    pub fn new(profiles: &'a [Option<Profile>]) -> Option<Self> {
        let first = profiles.first()?.as_ref()?;
        (profiles.len() == SLOTS).then_some(Self { profiles, first })
    }

    #[must_use]
    pub fn get(&self, slot: u8) -> Option<&'a Profile> {
        self.profiles.get(usize::from(slot))?.as_ref()
    }

    #[must_use]
    pub const fn first(&self) -> &'a Profile {
        self.first
    }

    #[must_use]
    pub fn filled(&self) -> Filled {
        let mut filled = [false; SLOTS];
        for (full, profile) in filled.iter_mut().zip(self.profiles) {
            *full = profile.is_some();
        }
        filled
    }
}

pub fn stored(
    store: &mut impl ProfileStore,
    slot: u8,
    record: &mut [u8; RECORD_CAPACITY],
) -> Option<Profile> {
    let length = store.load(slot, record).ok()?;
    profile::decode(record.get(..length)?).ok()
}

pub struct LinkMemory<'a> {
    pub line: &'a mut LineBuffer,
    pub frame: &'a mut [u8; FRAME_CAPACITY],
    pub out: &'a mut [u8; FRAME_CAPACITY],
    pub payload: &'a mut [u8; PAYLOAD_CAPACITY],
    pub record: &'a mut [u8; RECORD_CAPACITY],
    pub announce: &'a mut [u8; ANNOUNCE_BYTES],
}

impl<'a> LinkMemory<'a> {
    #[must_use]
    pub fn split(
        self,
    ) -> (
        HostMemory<'a>,
        &'a mut LineBuffer,
        &'a mut [u8; ANNOUNCE_BYTES],
    ) {
        let Self {
            line,
            frame,
            out,
            payload,
            record,
            announce,
        } = self;
        (
            HostMemory {
                frame,
                out,
                payload,
                record,
            },
            line,
            announce,
        )
    }
}

pub struct HostMemory<'a> {
    pub frame: &'a mut [u8; FRAME_CAPACITY],
    pub out: &'a mut [u8; FRAME_CAPACITY],
    pub payload: &'a mut [u8; PAYLOAD_CAPACITY],
    pub record: &'a mut [u8; RECORD_CAPACITY],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restart;

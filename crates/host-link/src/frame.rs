use crate::{
    Room,
    cobs::{CobsFault, Encoder, decode_in_place},
    crc::crc32,
};

const CHECK_BYTES: usize = 4;

#[must_use]
pub const fn capacity(payload: usize) -> usize {
    crate::cobs::encoded_capacity(payload + CHECK_BYTES) + 1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameFault {
    Overlong,
    Cobs(CobsFault),
    Short,
    Checksum,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Feed<'s> {
    Pending,
    Frame(&'s [u8]),
    Fault(FrameFault),
}

pub fn encode(payload: &[u8], out: &mut [u8]) -> Result<usize, Room> {
    let check = crc32(payload).to_le_bytes();
    let mut encoder = Encoder::new(out);
    for &byte in payload.iter().chain(&check) {
        encoder.push(byte)?;
    }
    let length = encoder.finish()?;
    *out.get_mut(length).ok_or(Room)? = 0;
    Ok(length + 1)
}

#[derive(Debug)]
pub struct Decoder<'b> {
    buffer: &'b mut [u8],
    length: usize,
    dropping: bool,
}

impl<'b> Decoder<'b> {
    pub const fn new(buffer: &'b mut [u8]) -> Self {
        Self {
            buffer,
            length: 0,
            dropping: false,
        }
    }

    pub const fn reset(&mut self) {
        self.length = 0;
        self.dropping = false;
    }

    pub fn feed(&mut self, byte: u8) -> Feed<'_> {
        if byte != 0 {
            if self.dropping {
                return Feed::Pending;
            }
            return match self.buffer.get_mut(self.length) {
                Some(slot) => {
                    *slot = byte;
                    self.length += 1;
                    Feed::Pending
                }
                None => {
                    self.dropping = true;
                    self.length = 0;
                    Feed::Fault(FrameFault::Overlong)
                }
            };
        }
        if core::mem::take(&mut self.dropping) {
            return Feed::Pending;
        }
        let length = core::mem::take(&mut self.length);
        if length == 0 {
            return Feed::Pending;
        }
        let Some(stuffed) = self.buffer.get_mut(..length) else {
            return Feed::Fault(FrameFault::Overlong);
        };
        let decoded = match decode_in_place(stuffed) {
            Ok(decoded) => decoded,
            Err(fault) => return Feed::Fault(FrameFault::Cobs(fault)),
        };
        let stuffed: &[u8] = stuffed;
        let Some(payload_length) = decoded.checked_sub(CHECK_BYTES).filter(|&bytes| bytes > 0)
        else {
            return Feed::Fault(FrameFault::Short);
        };
        let (payload, rest) = stuffed.split_at(payload_length);
        let check = match rest {
            [first, second, third, fourth, ..] => {
                u32::from_le_bytes([*first, *second, *third, *fourth])
            }
            _ => return Feed::Fault(FrameFault::Short),
        };
        if crc32(payload) == check {
            Feed::Frame(payload)
        } else {
            Feed::Fault(FrameFault::Checksum)
        }
    }
}

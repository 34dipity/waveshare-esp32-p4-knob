#![no_std]

pub mod cobs;
pub mod crc;
pub mod frame;
pub mod message;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room;

pub const FRAME_CAPACITY: usize = frame::capacity(message::PAYLOAD_CAPACITY);

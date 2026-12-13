//! SIP packets exchanged with the ESP32 coprocessor.

use crate::sdio::Fault;

const HEADER: usize = 12;
const WRITE: usize = HEADER + 8;

fn word(bytes: &[u8]) -> Result<u32, Fault> {
    Ok(u32::from_le_bytes(*bytes.first_chunk().ok_or(Fault::Size)?))
}

fn segments(
    firmware: &[u8],
    mut visit: impl FnMut(u32, &[u8]) -> Result<(), Fault>,
) -> Result<u32, Fault> {
    let (header, mut rest) = firmware.split_first_chunk::<24>().ok_or(Fault::Size)?;
    if header[0] != 0xe9 || header[1] == 0 {
        return Err(Fault::Size);
    }
    for _ in 0..header[1] {
        let (block, data) = rest.split_first_chunk::<8>().ok_or(Fault::Size)?;
        let address = word(block)?;
        let len = word(&block[4..])?;
        address
            .checked_add(len.checked_next_multiple_of(4).ok_or(Fault::Size)?)
            .ok_or(Fault::Size)?;
        let (bytes, next) = data.split_at_checked(len as usize).ok_or(Fault::Size)?;
        visit(address, bytes)?;
        rest = next;
    }
    word(&header[4..])
}

fn header(packet: &mut [u8], kind: u8, flags: u8, detail: [u8; 4], seq: u32) {
    let length = packet.len() as u16;
    packet[0] = kind;
    packet[1] = flags;
    packet[2..4].copy_from_slice(&length.to_le_bytes());
    packet[4..8].copy_from_slice(&detail);
    packet[8..HEADER].copy_from_slice(&seq.to_le_bytes());
}

/// The boot ROM accepts 256 bytes per write, including the SIP and address headers.
pub fn download(
    firmware: &[u8],
    mut send: impl FnMut(&mut [u8]) -> Result<(), Fault>,
) -> Result<u32, Fault> {
    segments(firmware, |_, _| Ok(()))?;
    let mut sequence = 0u32;
    segments(firmware, |mut address, bytes| {
        for chunk in bytes.chunks(256 - WRITE) {
            let len = chunk.len().next_multiple_of(4);
            let mut storage = [0; 256];
            let packet = &mut storage[..WRITE + len];
            header(packet, 0, 0, 1u32.to_le_bytes(), sequence);
            packet[HEADER..16].copy_from_slice(&address.to_le_bytes());
            packet[16..WRITE].copy_from_slice(&(len as u32).to_le_bytes());
            packet[WRITE..WRITE + chunk.len()].copy_from_slice(chunk);
            send(packet)?;
            address += len as u32;
            sequence = sequence.wrapping_add(1);
        }
        Ok(())
    })
}

#[derive(Debug, Eq, PartialEq)]
pub enum Event<'a> {
    Initialize,
    Ready([u8; 6]),
    Wifi(&'a mut [u8]),
    Coexist([u16; 3]),
    Other,
}

pub fn boot(_entry: u32) -> [u8; 20] {
    [0; 20]
}
pub fn initialize(_calibration: &[u8; 144]) -> [u8; 156] {
    [0; 156]
}

#[derive(Default)]
pub struct Session;

impl Session {
    pub fn receive<'a>(&mut self, bytes: &'a mut [u8]) -> Result<(Event<'a>, &'a mut [u8]), Fault> {
        Ok((Event::Other, bytes))
    }
}

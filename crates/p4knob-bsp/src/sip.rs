//! SIP packets exchanged with the ESP32 coprocessor.

use crate::sdio::Fault;

pub fn download(
    _firmware: &[u8],
    _send: impl FnMut(&mut [u8]) -> Result<(), Fault>,
) -> Result<u32, Fault> {
    Ok(0)
}

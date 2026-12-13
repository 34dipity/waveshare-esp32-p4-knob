//! The serial interface of the USB port as the byte channel of the host link.

use crate::ffi::usb::{SERIAL_CHUNK, UsbDevice};
use core::future::pending;
use device_runtime::ports::{ByteLink, LinkLost};
use embassy_time::Timer;
use p4knob_bsp::link::{Backoff, Chunk};

/// The time between two tries to queue bytes while the serial queue stays full.
const POLL_MICROSECONDS: u64 = 500;

/// The host serial port over the serial interface of the USB component.
///
/// A channel without a started port never holds a program.
pub struct SerialLink {
    device: Option<UsbDevice>,
    /// The count of departures that the last read reported, which names the program that the replies go to.
    seen: u32,
    /// A chunk that the port gave and the reader hasn't passed on yet.
    chunk: [u8; SERIAL_CHUNK],
    start: usize,
    end: usize,
    /// The wait between two reads that found no byte and no departure.
    backoff: Backoff,
}

impl SerialLink {
    #[must_use]
    pub const fn new(device: Option<UsbDevice>) -> Self {
        Self {
            device,
            seen: 0,
            chunk: [0; SERIAL_CHUNK],
            start: 0,
            end: 0,
            backoff: Backoff::new(),
        }
    }
}

impl ByteLink for SerialLink {
    async fn read(&mut self, buffer: &mut [u8]) -> Result<usize, LinkLost> {
        let Some(device) = self.device else {
            return pending().await;
        };
        loop {
            let departures = device.serial_departures();
            if departures != self.seen {
                self.seen = departures;
                self.start = 0;
                self.end = 0;
                self.backoff.found();
                return Err(LinkLost);
            }
            if self.start < self.end {
                let count = (self.end - self.start).min(buffer.len());
                if let (Some(into), Some(from)) = (
                    buffer.get_mut(..count),
                    self.chunk.get(self.start..self.start + count),
                ) {
                    into.copy_from_slice(from);
                }
                self.start += count;
                self.backoff.found();
                return Ok(count);
            }
            if let Some((count, arrival)) = device.serial_read(&mut self.chunk) {
                match Chunk::sort(self.seen, arrival, device.serial_departures()) {
                    Chunk::Current => (self.start, self.end) = (0, count),
                    Chunk::Later => {
                        (self.start, self.end) = (0, count);
                        self.seen = arrival;
                        self.backoff.found();
                        return Err(LinkLost);
                    }
                    // A departure can count before it empties the queue, so a chunk of the program that left drops unread.
                    Chunk::Stale => {}
                }
                continue;
            }
            Timer::after_micros(self.backoff.quiet()).await;
        }
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), LinkLost> {
        let Some(device) = self.device else {
            return Err(LinkLost);
        };
        loop {
            if !device.serial_open() || device.serial_departures() != self.seen {
                return Err(LinkLost);
            }
            if device.serial_write(bytes, self.seen) {
                return Ok(());
            }
            Timer::after_micros(POLL_MICROSECONDS).await;
        }
    }
}

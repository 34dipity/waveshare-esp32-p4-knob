use crate::{ffi::usb::UsbDevice, time};
use core::future::pending;
use device_core::{diagnostics::UsbCounters, hid::Report};
use device_runtime::ports::{HidIo, LinkLost, MidiIo, MidiRefused, UsbWatch};
use embassy_time::Timer;
use p4knob_bsp::link::{Backoff, Delivery, LinkWatch, Outcome};

const POLL_MICROSECONDS: u64 = 500;

pub struct UsbLink {
    device: Option<UsbDevice>,
    watch: LinkWatch,
    backoff: Backoff,
}

impl UsbLink {
    #[must_use]
    pub const fn new(device: Option<UsbDevice>) -> Self {
        Self {
            device,
            watch: LinkWatch::new(),
            backoff: Backoff::new(),
        }
    }
}

pub struct UsbWatcher {
    device: Option<UsbDevice>,
}

impl UsbWatcher {
    #[must_use]
    pub const fn new(device: Option<UsbDevice>) -> Self {
        Self { device }
    }
}

impl UsbWatch for UsbWatcher {
    fn counters(&mut self) -> UsbCounters {
        let Some(device) = &self.device else {
            return UsbCounters::UNREAD;
        };
        let counts = device.counts();
        UsbCounters {
            ready: device.ready(),
            taken: counts.taken,
            failed: counts.failed,
            downs: counts.downs,
            midi_dropped: device.midi_dropped(),
        }
    }
}

pub struct UsbMidi {
    device: Option<UsbDevice>,
}

impl UsbMidi {
    #[must_use]
    pub const fn new(device: Option<UsbDevice>) -> Self {
        Self { device }
    }
}

impl MidiIo for UsbMidi {
    fn send(&mut self, packets: &[[u8; 4]]) -> Result<(), MidiRefused> {
        let device = self.device.as_ref().ok_or(MidiRefused)?;
        device
            .midi(packets, device.counts().downs)
            .then_some(())
            .ok_or(MidiRefused)
    }
}

impl HidIo for UsbLink {
    async fn changed(&mut self) -> bool {
        let Some(device) = &self.device else {
            return pending().await;
        };
        loop {
            if let Some(up) = self.watch.change(device.ready(), device.counts().downs) {
                self.backoff.found();
                return up;
            }
            Timer::after_micros(self.backoff.quiet()).await;
        }
    }

    async fn send(&mut self, report: Report) -> Result<(), LinkLost> {
        let Some(device) = &self.device else {
            return Err(LinkLost);
        };
        let start = device.counts();
        if !self.watch.up()
            || start.downs != self.watch.downs()
            || !device.report(report, start.downs)
        {
            self.watch.lose();
            return Err(LinkLost);
        }
        let delivery = Delivery::new(start.taken, start.downs, start.failed);
        let started = time::now();
        loop {
            let now = device.counts();
            let waited = time::now().forward_since(started);
            match delivery.outcome(device.ready(), now.taken, now.downs, now.failed, waited) {
                Outcome::Taken => return Ok(()),
                Outcome::Lost => {
                    device.abandon();
                    self.watch.lose();
                    return Err(LinkLost);
                }
                Outcome::Pending => Timer::after_micros(POLL_MICROSECONDS).await,
            }
        }
    }
}

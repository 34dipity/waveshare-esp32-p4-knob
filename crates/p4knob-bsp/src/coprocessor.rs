use crate::{
    pins::{Level, RADIO_ENABLED},
    sdio::{
        Bus, Fault,
        Function::{self, Bluetooth, Wifi as Wireless},
        Link,
    },
    sip::{self, Event, Hci, Session, Wifi},
};

pub fn reset<E>(mut drive: impl FnMut(Level, u64) -> Result<(), E>) -> Result<(), E> {
    const PULSE_MS: u64 = 30;
    const DOWNLOAD_MS: u64 = 1_000;
    for wait in [PULSE_MS + DOWNLOAD_MS, PULSE_MS] {
        drive(RADIO_ENABLED.when(false), PULSE_MS)?;
        drive(RADIO_ENABLED, wait)?;
    }
    Ok(())
}

pub trait Driver: Bus {
    fn millis(&self) -> u64;
    fn delay(&mut self, ms: u32);
    fn pending(&mut self, ticks: u32) -> Result<bool, Fault>;
}

pub trait Receiver {
    fn wifi(&mut self, bytes: &mut [u8]);
    fn bluetooth(&mut self, bytes: &mut [u8]);
    fn coexist(&mut self, state: [u16; 3]);
}

pub struct Transport<B> {
    link: Link<B>,
    session: Session,
    hci: Hci,
    calibration: &'static [u8; 144],
    mac: Option<[u8; 6]>,
}

impl<B: Driver> Transport<B> {
    pub fn start(
        bus: B,
        image: &[u8],
        calibration: &'static [u8; 144],
        rx: &mut [u8],
        host: &mut impl Receiver,
    ) -> Result<Self, Fault> {
        let mut link = Link::open(bus)?;
        let entry = sip::download(image, |bytes| {
            link.bus.delay(1);
            link.download(bytes)
        })?;
        let mut boot = sip::boot(entry);
        let len = boot.len();
        link.send(Wireless, &mut boot, len)?;
        let mut worker = Self {
            link,
            session: Session::default(),
            hci: Hci::default(),
            calibration,
            mac: None,
        };
        let start = worker.link.bus.millis();
        while worker.mac.is_none() {
            if worker.link.bus.millis().saturating_sub(start) >= 10_000 {
                return Err(Fault::Timeout);
            }
            worker.poll(rx, host, 1)?;
        }
        Ok(worker)
    }

    #[must_use]
    pub fn address(&self) -> [u8; 6] {
        self.mac.unwrap_or_default()
    }

    pub fn poll(
        &mut self,
        rx: &mut [u8],
        host: &mut impl Receiver,
        ticks: u32,
    ) -> Result<(), Fault> {
        if !self.link.bus.pending(ticks)? {
            return Ok(());
        }
        let events = self.link.interrupts()?;
        if events.credit {
            self.hci.grant();
        }
        if events.wifi {
            let count = self.read(Wireless, rx)?;
            let mut bytes = &mut rx[..count];
            while !bytes.is_empty() {
                let (event, rest) = self.session.receive(bytes)?;
                match event {
                    Event::Initialize => {
                        let mut init = sip::initialize(self.calibration);
                        let len = init.len();
                        self.link.send(Wireless, &mut init, len)?;
                    }
                    Event::Ready(address) => self.mac = Some(address),
                    Event::Wifi(frame) => host.wifi(frame),
                    Event::Coexist(state) => host.coexist(state),
                    Event::Other => {}
                }
                bytes = rest;
            }
        }
        if events.bluetooth {
            let count = self.read(Bluetooth, rx)?;
            host.bluetooth(Hci::receive(&mut rx[..count])?);
        }
        Ok(())
    }

    fn read(&mut self, function: Function, rx: &mut [u8]) -> Result<usize, Fault> {
        for _ in 0..50 {
            let count = self.link.receive(function, rx)?;
            if count != 0 {
                return Ok(count);
            }
            self.link.bus.delay(1);
        }
        Err(Fault::Timeout)
    }

    pub fn wifi(&mut self, packet: Wifi<'_>, out: &mut [u8]) -> Result<bool, Fault> {
        let len = self.session.encode(packet, out)?;
        if (self.link.credits()? as usize) < len.div_ceil(512) {
            return Ok(false);
        }
        self.link.send(Wireless, out, len)?;
        self.session.sent();
        Ok(true)
    }
    pub fn bluetooth_ready(&self) -> bool {
        self.hci.available()
    }
    pub fn bluetooth(&mut self, packet: &[u8], out: &mut [u8]) -> Result<bool, Fault> {
        let mut staged = self.hci.clone();
        let Some(len) = staged.encode(packet, out)? else {
            return Ok(false);
        };
        self.link.send(Bluetooth, out, len)?;
        self.hci = staged;
        Ok(true)
    }
}

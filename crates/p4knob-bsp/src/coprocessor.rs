use crate::{
    sdio::{Bus, Fault},
    sip::Wifi,
};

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

pub struct Transport<B>(B);
impl<B: Driver> Transport<B> {
    pub fn start(
        bus: B,
        _image: &[u8],
        _calibration: &'static [u8; 144],
        _rx: &mut [u8],
        _host: &mut impl Receiver,
    ) -> Result<Self, Fault> {
        Ok(Self(bus))
    }
    pub fn address(&self) -> [u8; 6] {
        [0; 6]
    }
    pub fn poll(
        &mut self,
        _rx: &mut [u8],
        _host: &mut impl Receiver,
        _ticks: u32,
    ) -> Result<(), Fault> {
        Ok(())
    }
    pub fn wifi(&mut self, _packet: Wifi<'_>, _out: &mut [u8]) -> Result<bool, Fault> {
        Ok(false)
    }
    pub fn bluetooth(&mut self, _packet: &[u8], _out: &mut [u8]) -> Result<bool, Fault> {
        Ok(false)
    }
}

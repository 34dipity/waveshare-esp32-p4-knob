//! SDIO functions of the ESP32 radio on the second SDMMC slot.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Function {
    Wifi = 1,
    Bluetooth = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    Bus(i32),
    NoMemory,
    Size,
}

pub trait Bus {
    fn idle(&mut self) -> Result<(), Fault>;
    fn control(&mut self, address: u32, write: Option<u8>) -> Result<u8, Fault>;
    fn transfer(
        &mut self,
        function: Function,
        address: u32,
        write: bool,
        blocks: bool,
        buffer: &mut [u8],
    ) -> Result<(), Fault>;
}

pub struct Link<B> {
    bus: B,
}

impl<B: Bus> Link<B> {
    pub fn open(bus: B) -> Result<Self, Fault> {
        let mut link = Self { bus };
        link.bus.idle()?;
        link.bus.control(2, Some(6))?;
        link.bus.control(4, Some(7))?;
        let width = link.bus.control(7, None)?;
        link.bus.control(7, Some(width | 0x20))?;
        for base in [0x100, 0x200] {
            link.bus.control(base + 0x10, Some(0))?;
            link.bus.control(base + 0x11, Some(2))?;
        }
        Ok(link)
    }
}

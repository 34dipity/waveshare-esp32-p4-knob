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
        link.window(0x60 / 4, (1 << 5) | (1 << 6))?;
        link.window(0xe4 / 4, 1 << 24)?;
        let interrupts = link.register(0xdc)?;
        link.write(0xdc, interrupts | (1 << 25))?;
        Ok(link)
    }

    fn register(&mut self, address: u32) -> Result<u32, Fault> {
        let mut value = [0; 4];
        self.bus
            .transfer(Function::Wifi, address, false, false, &mut value)?;
        Ok(u32::from_le_bytes(value))
    }

    fn write(&mut self, address: u32, value: u32) -> Result<(), Fault> {
        self.bus.transfer(
            Function::Wifi,
            address,
            true,
            false,
            &mut value.to_le_bytes(),
        )
    }

    fn window_read(&mut self, index: u8) -> Result<u32, Fault> {
        self.write(0x84, u32::from(index) | 0x8000)?;
        self.register(0x64)
    }

    fn window(&mut self, index: u8, mask: u32) -> Result<(), Fault> {
        let value = self.window_read(index)? | mask;
        let mut command = [0, 0, 0, 0, index, 0xc0, 0, 0];
        command[..4].copy_from_slice(&value.to_le_bytes());
        self.bus
            .transfer(Function::Wifi, 0x80, true, false, &mut command)?;
        self.window_read(index)?;
        Ok(())
    }
}

impl<B: Bus> Link<B> {
    pub fn credits(&mut self) -> Result<u32, Fault> {
        Ok(0)
    }
    pub fn send(
        &mut self,
        _function: Function,
        _buffer: &mut [u8],
        _length: usize,
    ) -> Result<(), Fault> {
        Ok(())
    }
    pub fn download(&mut self, _bytes: &mut [u8]) -> Result<(), Fault> {
        Ok(())
    }
}

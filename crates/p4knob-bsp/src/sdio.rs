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
    sent: u32,
    received: u32,
}

impl<B: Bus> Link<B> {
    pub fn open(bus: B) -> Result<Self, Fault> {
        let mut link = Self {
            bus,
            sent: 0,
            received: 0,
        };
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

const END: u32 = 0x1f800;
const BLOCK: usize = 512;

impl<B: Bus> Link<B> {
    pub fn credits(&mut self) -> Result<u32, Fault> {
        Ok((self.register(0x44)? >> 16).wrapping_sub(self.sent) & 0xfff)
    }

    pub fn download(&mut self, bytes: &mut [u8]) -> Result<(), Fault> {
        if bytes.is_empty() || bytes.len() > 256 || !bytes.len().is_multiple_of(4) {
            return Err(Fault::Size);
        }
        self.bus
            .transfer(Function::Wifi, END - bytes.len() as u32, true, false, bytes)
    }

    pub fn send(
        &mut self,
        function: Function,
        buffer: &mut [u8],
        length: usize,
    ) -> Result<(), Fault> {
        self.packet(function, buffer, length, true)?;
        if function == Function::Wifi {
            self.sent = self.sent.wrapping_add(length.div_ceil(BLOCK) as u32);
        }
        Ok(())
    }

    fn packet(
        &mut self,
        function: Function,
        buffer: &mut [u8],
        length: usize,
        write: bool,
    ) -> Result<(), Fault> {
        if length == 0 || length > END as usize {
            return Err(Fault::Size);
        }
        let data = buffer
            .get_mut(..length.next_multiple_of(4))
            .ok_or(Fault::Size)?;
        data[length..].fill(0);
        let (blocks, tail) = data.split_at_mut(length / BLOCK * BLOCK);
        let mut address = match function {
            Function::Wifi => END - length as u32,
            Function::Bluetooth => 0,
        };
        if !blocks.is_empty() {
            self.bus.transfer(function, address, write, true, blocks)?;
            if !write && function == Function::Wifi {
                address += blocks.len() as u32;
            }
        }
        if !tail.is_empty() {
            self.bus.transfer(function, address, write, false, tail)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Interrupts {
    pub wifi: bool,
    pub bluetooth: bool,
    pub credit: bool,
}

impl<B: Bus> Link<B> {
    pub fn interrupts(&mut self) -> Result<Interrupts, Fault> {
        let first = self.register(0x50)?;
        let second = self.register(0x54)?;
        if first != 0 {
            self.write(0xd4, first)?;
        }
        let mut credit = false;
        if second & 1 != 0 {
            self.write(0xd8, 1)?;
            credit = self.register(0x70)? & 1 != 0;
        }
        Ok(Interrupts {
            wifi: first & (1 << 23) != 0,
            bluetooth: second & (1 << 25) != 0,
            credit,
        })
    }

    pub fn receive(&mut self, function: Function, buffer: &mut [u8]) -> Result<usize, Fault> {
        let length = match function {
            Function::Wifi => self.register(0x60)?.wrapping_sub(self.received) & 0xfffff,
            Function::Bluetooth => self.register(0x4c)?.swap_bytes() & 0xffffff,
        };
        if length != 0 {
            self.packet(function, buffer, length as usize, false)?;
            if function == Function::Wifi {
                self.received = self.received.wrapping_add(length);
            }
        }
        Ok(length as usize)
    }
}

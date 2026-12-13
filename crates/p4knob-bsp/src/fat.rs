//! Read-only access to the card volume.

pub type Sector = [u8; 512];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    Silent,
    Unformatted,
}

pub trait Disk {
    fn sectors(&self) -> u32;
    fn read(&mut self, index: u32, buffer: &mut Sector) -> Result<(), Fault>;
}

pub struct Volume;
impl Volume {
    pub fn mount(_disk: &mut impl Disk) -> Result<Self, Fault> {
        Ok(Self)
    }
    pub fn free(&self, _disk: &mut impl Disk) -> Result<u64, Fault> {
        Ok(0)
    }
}

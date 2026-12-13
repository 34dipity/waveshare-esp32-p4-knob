//! The card slot, whose signals take their supply from a regulator channel that the coprocessor link shares.

/// The regulator channel that supplies the card signals and the coprocessor link together.
///
/// The board helper of the publisher claims this channel when the card runs without the wireless link.
pub const REGULATOR_CHANNEL: u8 = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Slot {
    Card,
    Radio,
}

pub trait Driver {
    type Error;
    fn start(&mut self) -> Result<(), Self::Error>;
    fn open(&mut self, slot: Slot) -> Result<(), Self::Error>;
    fn close(&mut self, slot: Slot) -> Result<(), Self::Error>;
    fn stop(&mut self, empty_host: bool) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Claim<E> {
    Busy,
    Failed(E),
}

pub struct Controller<D> {
    driver: D,
}

impl<D: Driver> Controller<D> {
    pub const fn new(driver: D) -> Self {
        Self { driver }
    }
    pub fn driver(&self) -> &D {
        &self.driver
    }
    pub fn claim(&mut self, _slot: Slot) -> Result<(), Claim<D::Error>> {
        Ok(())
    }
    pub fn release(&mut self, _slot: Slot) -> Result<(), Claim<D::Error>> {
        Ok(())
    }
}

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
    held: [bool; 2],
    stopping: Option<bool>,
}

impl<D: Driver> Controller<D> {
    pub const fn new(driver: D) -> Self {
        Self {
            driver,
            held: [false; 2],
            stopping: None,
        }
    }
    pub fn driver(&self) -> &D {
        &self.driver
    }

    fn shutdown(&mut self, empty: bool) -> Result<(), Claim<D::Error>> {
        self.stopping = Some(empty);
        self.driver.stop(empty).map_err(Claim::Failed)?;
        self.stopping = None;
        Ok(())
    }

    pub fn claim(&mut self, slot: Slot) -> Result<(), Claim<D::Error>> {
        if self.held[slot as usize] {
            return Err(Claim::Busy);
        }
        let first = self.held == [false; 2];
        if let Some(empty) = self.stopping {
            self.shutdown(empty)?;
        }
        if first {
            self.driver.start().map_err(Claim::Failed)?;
        }
        if let Err(error) = self.driver.open(slot) {
            if first {
                self.shutdown(true)?;
            }
            return Err(Claim::Failed(error));
        }
        self.held[slot as usize] = true;
        Ok(())
    }

    pub fn release(&mut self, slot: Slot) -> Result<(), Claim<D::Error>> {
        if !self.held[slot as usize] {
            return Err(Claim::Busy);
        }
        self.driver.close(slot).map_err(Claim::Failed)?;
        self.held[slot as usize] = false;
        if self.held == [false; 2] {
            self.shutdown(false)?;
        }
        Ok(())
    }
}

use crate::fat::{Disk, Fault, Volume};
use device_core::diagnostics::CardAnswer;

pub trait Media: Disk {
    fn ready(&mut self) -> bool;
}

pub struct Reader<M>(Option<(M, Volume)>);

impl<M> Default for Reader<M> {
    fn default() -> Self {
        Self(None)
    }
}

impl<M: Media> Reader<M> {
    pub const fn new() -> Self {
        Self(None)
    }
    pub fn check(&mut self, open: impl FnOnce() -> Result<M, Fault>) -> CardAnswer {
        if let Some((disk, _)) = &mut self.0
            && !disk.ready()
        {
            self.0 = None;
        }
        match self.inspect(open) {
            Ok(answer) => answer,
            Err(fault) => {
                self.0 = None;
                match fault {
                    Fault::Silent => CardAnswer::Silent,
                    Fault::Unformatted => CardAnswer::Unformatted,
                }
            }
        }
    }

    fn inspect(&mut self, open: impl FnOnce() -> Result<M, Fault>) -> Result<CardAnswer, Fault> {
        if self.0.is_none() {
            let mut disk = open()?;
            let volume = Volume::mount(&mut disk)?;
            self.0 = Some((disk, volume));
        }
        let (disk, volume) = self.0.as_mut().ok_or(Fault::Silent)?;
        Ok(CardAnswer::Ready {
            size: u64::from(disk.sectors()) * 512,
            free: volume.free(disk)?,
        })
    }

    pub fn root_entries(&mut self) -> Result<u64, Fault> {
        let (disk, volume) = self.0.as_mut().ok_or(Fault::Silent)?;
        volume.root_entries(disk)
    }
}

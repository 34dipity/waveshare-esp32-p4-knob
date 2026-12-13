use crate::broker_wire::Connect;
use device_core::mqtt::Status;
use std::{
    io::{self, Read, Write},
    time::Duration,
};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Event {
    Connected,
    Assistant(Status),
}

pub struct Session<S>(S);
impl<S: Read + Write> Session<S> {
    pub fn open(socket: S, _: &Connect<'_>, _: &str, _: Duration) -> io::Result<Self> {
        Ok(Self(socket))
    }
    pub fn poll(&mut self, _: Duration) -> io::Result<Option<Event>> {
        Ok(None)
    }
}

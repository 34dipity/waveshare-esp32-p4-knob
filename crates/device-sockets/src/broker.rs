use crate::broker_wire::{self, Connect, Packet};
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Connect,
    Subscribe,
    Ready,
}

const REPLY_LIMIT: Duration = Duration::from_secs(10);
pub struct Session<S> {
    due: Duration,
    ping_period: Duration,
    waiting: bool,
    socket: S,
    phase: Phase,
    incoming: Vec<u8>,
    status: String,
}

impl<S: Read + Write> Session<S> {
    pub fn open(
        mut socket: S,
        config: &Connect<'_>,
        status: &str,
        now: Duration,
    ) -> io::Result<Self> {
        let mut request = broker_wire::connect(config);
        let sent = socket.write_all(&request);
        request.fill(0);
        sent?;
        Ok(Self {
            due: now.saturating_add(REPLY_LIMIT),
            ping_period: Duration::from_secs(u64::from(config.keep_alive)) / 2,
            waiting: false,
            socket,
            phase: Phase::Connect,
            incoming: Vec::new(),
            status: status.into(),
        })
    }
    fn read(&mut self) -> io::Result<Option<Packet>> {
        let frame = if let Some(packet) = broker_wire::next(&self.incoming) {
            Some(packet)
        } else {
            let mut bytes = [0; 512];
            match self.socket.read(&mut bytes) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.incoming.extend_from_slice(&bytes[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    return Ok(None);
                }
                Err(e) => return Err(e),
            }
            broker_wire::next(&self.incoming)
        };
        Ok(frame.map(|(packet, used)| {
            self.incoming.drain(..used);
            packet
        }))
    }
    pub fn poll(&mut self, now: Duration) -> io::Result<Option<Event>> {
        if now >= self.due {
            if self.phase != Phase::Ready || self.waiting {
                return Err(io::ErrorKind::TimedOut.into());
            }
            if !self.ping_period.is_zero() {
                self.socket.write_all(&broker_wire::PING)?;
                self.waiting = true;
                self.due = now.saturating_add(self.ping_period);
            }
        }
        let Some(packet) = self.read()? else {
            return Ok(None);
        };
        match packet {
            Packet::ConnectAnswer { code: 0 } if self.phase == Phase::Connect => {
                if !self.status.is_empty() {
                    self.socket
                        .write_all(&broker_wire::subscribe(1, &self.status))?;
                    self.phase = Phase::Subscribe;
                    return Ok(None);
                }
            }
            Packet::Subscription {
                identifier: 1,
                granted: 0,
            } if self.phase == Phase::Subscribe => {}
            Packet::Message {
                topic,
                payload,
                once,
            } if self.phase != Phase::Connect => {
                if let Some(id) = once {
                    self.socket.write_all(&broker_wire::acknowledge(id))?;
                }
                return Ok(if topic == self.status {
                    Status::parse(&payload).map(Event::Assistant)
                } else {
                    None
                });
            }
            Packet::Pong if self.waiting => {
                self.waiting = false;
                return Ok(None);
            }
            Packet::ConnectAnswer { .. }
            | Packet::Subscription { .. }
            | Packet::Message { .. }
            | Packet::Acknowledged(_)
            | Packet::Pong
            | Packet::Invalid => return Err(io::ErrorKind::InvalidData.into()),
        }
        self.phase = Phase::Ready;
        self.due = now.saturating_add(self.ping_period);
        Ok(Some(Event::Connected))
    }
}

impl<S: Read + Write> Session<S> {
    pub fn publish(&mut self, _: &str, _: &[u8], _: bool, _: bool, _: Duration) -> io::Result<()> {
        Ok(())
    }
    pub fn disconnect(self) -> io::Result<()> {
        Ok(())
    }
}

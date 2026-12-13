use crate::broker_wire::{self, Connect, Packet};
use device_core::{
    broker::{Broker, Secret, address},
    mqtt::Status,
};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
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
    will_topic: String,
    will_payload: Vec<u8>,
    announced: bool,
    identifier: u16,
    pending: VecDeque<(u16, Duration)>,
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
        if status.len() > broker_wire::BODY_LIMIT - 5 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut request = broker_wire::connect(config);
        if request.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let sent = socket.write_all(&request);
        request.fill(0);
        sent?;
        Ok(Self {
            will_topic: config.will_topic.into(),
            will_payload: config.will_payload.to_vec(),
            announced: false,
            identifier: 0,
            pending: VecDeque::new(),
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
        if self.pending.front().is_some_and(|(_, due)| now >= *due) {
            return Err(io::ErrorKind::TimedOut.into());
        }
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
            Packet::Acknowledged(id)
                if self.pending.front().is_some_and(|(sent, _)| *sent == id) =>
            {
                self.pending.pop_front();
                return Ok(None);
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
    pub fn publish(
        &mut self,
        topic: &str,
        payload: &[u8],
        once: bool,
        retain: bool,
        now: Duration,
    ) -> io::Result<()> {
        if self.phase != Phase::Ready {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let bytes = topic
            .len()
            .saturating_add(payload.len())
            .saturating_add(if once { 4 } else { 2 });
        if bytes > broker_wire::BODY_LIMIT || topic.is_empty() || topic.contains(['\0', '#', '+']) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let id = if once {
            if self.pending.len() >= 8 {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            self.identifier = self.identifier.wrapping_add(1).max(1);
            Some(self.identifier)
        } else {
            None
        };
        self.socket
            .write_all(&broker_wire::publish(topic, payload, id, retain))?;
        if topic == self.will_topic {
            self.announced = retain && once && payload == self.will_payload;
        }
        if let Some(id) = id {
            self.pending
                .push_back((id, now.saturating_add(REPLY_LIMIT)));
        }
        Ok(())
    }
    pub fn disconnect(mut self) -> io::Result<()> {
        self.socket.write_all(&broker_wire::DISCONNECT)
    }
}

pub fn connect(
    host: &str,
    port: u16,
    config: &Connect<'_>,
    status: &str,
    now: Duration,
) -> io::Result<Session<TcpStream>> {
    let mut error = io::ErrorKind::AddrNotAvailable.into();
    for remote in (host, port).to_socket_addrs()?.take(2) {
        match TcpStream::connect_timeout(&remote, Duration::from_secs(3)) {
            Ok(socket) => {
                socket.set_read_timeout(Some(Duration::from_millis(10)))?;
                socket.set_write_timeout(Some(Duration::from_secs(2)))?;
                return Session::open(socket, config, status, now);
            }
            Err(e) => error = e,
        }
    }
    Err(error)
}

fn secret(field: &str) -> Option<Secret> {
    let mut bytes = field.bytes();
    let mut data = Vec::new();
    while let Some(b) = bytes.next() {
        data.push(if b == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            b
        });
    }
    let secret = Secret::new(&data).ok();
    data.fill(0);
    secret
}

#[must_use]
pub fn diagnostic(url: &str) -> Option<Broker> {
    let raw = url.strip_prefix("mqtt://")?;
    let authority = raw.strip_suffix('/').unwrap_or(raw);
    if authority.contains('/') {
        return None;
    }
    let (credentials, target) = authority
        .split_once('@')
        .map_or((None, authority), |(login, host)| (Some(login), host));
    let (host, port) = address(target).ok()?;
    Some(match credentials {
        None => Broker::anonymous(host, port),
        Some(login) => match login.split_once(':') {
            None => Broker::with_user(host, port, secret(login)?),
            Some((name, password)) => {
                Broker::with_login(host, port, secret(name)?, secret(password)?)
            }
        },
    })
}

pub struct Worker<S> {
    session: Option<Session<S>>,
    retry: Duration,
}

impl<S> Default for Worker<S> {
    fn default() -> Self {
        Self {
            session: None,
            retry: Duration::ZERO,
        }
    }
}

impl<S: Read + Write> Worker<S> {
    fn failed(&mut self, now: Duration) {
        self.session = None;
        self.retry = now.saturating_add(Duration::from_secs(10));
    }
    pub fn poll(
        &mut self,
        now: Duration,
        dial: impl FnOnce() -> io::Result<Session<S>>,
    ) -> io::Result<Option<Event>> {
        if now < self.retry {
            return Ok(None);
        }
        let session = match self.session.as_mut() {
            Some(current) => current,
            None => match dial() {
                Ok(s) => self.session.insert(s),
                Err(e) => {
                    self.failed(now);
                    return Err(e);
                }
            },
        };
        let result = session.poll(now);
        if result.is_err() {
            self.failed(now);
        }
        result
    }
    pub fn publish(
        &mut self,
        topic: &str,
        payload: &[u8],
        once: bool,
        retain: bool,
        now: Duration,
    ) -> io::Result<()> {
        let current = self.session.as_mut().ok_or(io::ErrorKind::NotConnected)?;
        let result = current.publish(topic, payload, once, retain, now);
        if result.is_err() {
            self.failed(now);
        }
        result
    }
    pub fn stop(self, now: Duration) -> io::Result<()> {
        if let Some(mut client) = self.session
            && client.phase == Phase::Ready
        {
            if !client.will_topic.is_empty() && !client.announced {
                let topic = core::mem::take(&mut client.will_topic);
                let payload = core::mem::take(&mut client.will_payload);
                client.publish(&topic, &payload, true, true, now)?;
            }
            client.disconnect()?;
        }
        Ok(())
    }
}

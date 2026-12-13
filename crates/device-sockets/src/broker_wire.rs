const LEVEL: u8 = 4;
const USER_FLAG: u8 = 0x80;
const PASSWORD_FLAG: u8 = 0x40;
const WILL_RETAIN_FLAG: u8 = 0x20;
const WILL_ONCE_FLAG: u8 = 0x08;
const WILL_FLAG: u8 = 0x04;
const CLEAN_FLAG: u8 = 0x02;

pub const DISCONNECT: [u8; 2] = [0xE0, 0x00];
pub const PING: [u8; 2] = [0xC0, 0x00];

pub struct Connect<'a> {
    pub client: &'a str,
    pub will_topic: &'a str,
    pub will_payload: &'a [u8],
    pub user: Option<&'a str>,
    pub password: Option<&'a str>,
    pub keep_alive: u16,
}

#[must_use]
pub fn remaining_length(mut length: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    for _ in 0..4 {
        let mut byte = u8::try_from(length % 128).unwrap_or(0);
        length /= 128;
        if length > 0 {
            byte |= 0x80;
        }
        bytes.push(byte);
        if length == 0 {
            return bytes;
        }
    }
    Vec::new()
}

fn text(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend(u16::try_from(bytes.len()).unwrap_or(u16::MAX).to_be_bytes());
    out.extend(bytes);
}

fn framed(first: u8, body: &[u8]) -> Vec<u8> {
    if body.len() > BODY_LIMIT {
        return Vec::new();
    }
    let mut packet = Vec::from([first]);
    packet.extend(remaining_length(body.len()));
    packet.extend(body);
    packet
}

#[must_use]
pub fn connect(connect: &Connect<'_>) -> Vec<u8> {
    let mut flags = CLEAN_FLAG;
    if !connect.will_topic.is_empty() {
        flags |= WILL_FLAG | WILL_ONCE_FLAG | WILL_RETAIN_FLAG;
    }
    if connect.user.is_some() {
        flags |= USER_FLAG;
    }
    if connect.password.is_some() {
        flags |= PASSWORD_FLAG;
    }
    let mut body = Vec::new();
    text(&mut body, b"MQTT");
    body.push(LEVEL);
    body.push(flags);
    body.extend(connect.keep_alive.to_be_bytes());
    text(&mut body, connect.client.as_bytes());
    if flags & WILL_FLAG != 0 {
        text(&mut body, connect.will_topic.as_bytes());
        text(&mut body, connect.will_payload);
    }
    if let Some(user) = connect.user {
        text(&mut body, user.as_bytes());
    }
    if let Some(password) = connect.password {
        text(&mut body, password.as_bytes());
    }
    framed(0x10, &body)
}

#[must_use]
pub fn publish(topic: &str, payload: &[u8], once: Option<u16>, retain: bool) -> Vec<u8> {
    let mut first = 0x30;
    if retain {
        first |= 0x01;
    }
    let mut body = Vec::new();
    text(&mut body, topic.as_bytes());
    if let Some(identifier) = once {
        first |= 0x02;
        body.extend(identifier.to_be_bytes());
    }
    body.extend(payload);
    framed(first, &body)
}

#[must_use]
pub fn subscribe(identifier: u16, topic: &str) -> Vec<u8> {
    let mut body = Vec::from(identifier.to_be_bytes());
    text(&mut body, topic.as_bytes());
    body.push(0);
    framed(0x82, &body)
}

#[must_use]
pub fn acknowledge(identifier: u16) -> Vec<u8> {
    framed(0x40, &identifier.to_be_bytes())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    Acknowledged(u16),
    Subscription {
        identifier: u16,
        granted: u8,
    },
    Pong,
    ConnectAnswer {
        code: u8,
    },
    Message {
        topic: String,
        payload: Vec<u8>,
        once: Option<u16>,
    },
    Invalid,
}

pub const BODY_LIMIT: usize = 4_096;

fn identifier(bytes: &[u8]) -> Option<u16> {
    let number = u16::from_be_bytes(bytes.get(..2)?.try_into().ok()?);
    (number != 0).then_some(number)
}

fn decode(first: u8, body: &[u8]) -> Option<Packet> {
    match (first, body) {
        (0x20, [0, code @ 0..=5]) => Some(Packet::ConnectAnswer { code: *code }),
        (0x30..=0x33 | 0x3a..=0x3b, _) => {
            let length = usize::from(identifier(body)?);
            let (topic, rest) = body.get(2..)?.split_at_checked(length)?;
            let topic = std::str::from_utf8(topic).ok()?;
            if topic.contains(['\0', '#', '+']) {
                return None;
            }
            let (once, payload) = if first & 2 != 0 {
                (Some(identifier(rest)?), rest.get(2..)?)
            } else {
                (None, rest)
            };
            Some(Packet::Message {
                topic: topic.into(),
                payload: payload.to_vec(),
                once,
            })
        }
        (0x40, [_, _]) => Some(Packet::Acknowledged(identifier(body)?)),
        (0x90, [_, _, granted @ (0..=2 | 0x80)]) => Some(Packet::Subscription {
            identifier: identifier(body)?,
            granted: *granted,
        }),
        (0xd0, []) => Some(Packet::Pong),
        _ => None,
    }
}

#[must_use]
pub fn next(bytes: &[u8]) -> Option<(Packet, usize)> {
    let first = *bytes.first()?;
    let invalid = (Packet::Invalid, bytes.len());
    let mut length = 0;
    for i in 0..4 {
        let part = *bytes.get(1 + i)?;
        length |= usize::from(part & 0x7f) << (7 * i);
        if length > BODY_LIMIT || (i > 0 && part == 0) {
            return Some(invalid);
        }
        if part & 0x80 == 0 {
            let start = 2 + i;
            let end = start + length;
            let body = bytes.get(start..end)?;
            return Some(decode(first, body).map_or(invalid, |packet| (packet, end)));
        }
    }
    Some(invalid)
}

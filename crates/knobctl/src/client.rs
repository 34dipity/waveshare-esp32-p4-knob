use device_core::{
    broker::{self, Broker},
    host::Dial,
    wifi::{self, Credentials},
};
use host_link::{
    FRAME_CAPACITY,
    frame::{self, Decoder, Feed},
    message::{
        self, BrokerRecord, CredentialsRecord, DialLabel, GAUGE_LABEL_LIMIT, GAUGES_LIMIT, Gauge,
        GaugeList, ImageChunk, Kind, Level, Message, PAYLOAD_CAPACITY, Refusal, Slot,
    },
};
use std::{collections::VecDeque, fmt, io, time::Duration};

pub trait Transport {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()>;

    fn receive(&mut self, buffer: &mut [u8], wait: Duration) -> io::Result<usize>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Welcome {
        active: u8,
        filled: [bool; Slot::COUNT as usize],
        firmware: String,
    },
    Record {
        slot: u8,
        record: Vec<u8>,
    },
    Action {
        id: u16,
    },
    Written {
        slot: u8,
    },
    Refused {
        kind: Kind,
        reason: Refusal,
    },
    Kept,
    Forgotten,
    Opened,
    Taken {
        end: u32,
    },
    Updated,
    Shown,
    Turned {
        clockwise: bool,
        value: i16,
    },
    Tapped {
        value: i16,
    },
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientFault {
    Channel(io::ErrorKind),
    Silent,
    Refused(Refusal),
    Slot(u8),
    Record,
}

impl fmt::Display for ClientFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Channel(kind) => write!(formatter, "the channel failed: {kind}"),
            Self::Silent => formatter.write_str("the device gave no answer"),
            Self::Refused(reason) => {
                write!(formatter, "the device refused the request: {reason:?}")
            }
            Self::Slot(slot) => write!(formatter, "slot {slot} is outside the slots of the device"),
            Self::Record => formatter.write_str("the record doesn't fit one message"),
        }
    }
}

impl std::error::Error for ClientFault {}

impl From<io::Error> for ClientFault {
    fn from(error: io::Error) -> Self {
        Self::Channel(error.kind())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Welcome {
    pub active: u8,
    pub filled: [bool; Slot::COUNT as usize],
    pub firmware: String,
}

const ANSWER_WAIT: Duration = Duration::from_secs(2);
const RECEIVE_WAIT: Duration = Duration::from_millis(100);

pub struct Client<T> {
    transport: T,
    pending: Vec<u8>,
    answers: VecDeque<Answer>,
    actions: VecDeque<u16>,
    dial_events: VecDeque<Answer>,
}

fn owned(message: Message<'_>) -> Answer {
    match message {
        Message::Welcome {
            active,
            filled,
            firmware,
        } => Answer::Welcome {
            active: active.index(),
            filled,
            firmware: firmware.escape_ascii().to_string(),
        },
        Message::Record { slot, record } => Answer::Record {
            slot: slot.index(),
            record: record.to_vec(),
        },
        Message::Action { id } => Answer::Action { id },
        Message::Written { slot } => Answer::Written { slot: slot.index() },
        Message::Refused { kind, reason } => Answer::Refused { kind, reason },
        Message::Kept => Answer::Kept,
        Message::Forgotten => Answer::Forgotten,
        Message::Opened => Answer::Opened,
        Message::Taken { end } => Answer::Taken { end },
        Message::Updated => Answer::Updated,
        Message::Shown => Answer::Shown,
        Message::Turned { clockwise, value } => Answer::Turned { clockwise, value },
        Message::Tapped { value } => Answer::Tapped { value },
        Message::Closed => Answer::Closed,
        Message::Hello
        | Message::Select { .. }
        | Message::Write { .. }
        | Message::Read { .. }
        | Message::Volume { .. }
        | Message::Time { .. }
        | Message::Credentials { .. }
        | Message::Forget
        | Message::Broker { .. }
        | Message::ForgetBroker
        | Message::Update { .. }
        | Message::Chunk { .. }
        | Message::Finish
        | Message::Dial { .. }
        | Message::Set { .. }
        | Message::Close
        | Message::Gauges { .. } => Answer::Refused {
            kind: message.kind(),
            reason: Refusal::Unexpected,
        },
    }
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            pending: Vec::new(),
            answers: VecDeque::new(),
            actions: VecDeque::new(),
            dial_events: VecDeque::new(),
        }
    }

    pub fn into_transport(self) -> T {
        self.transport
    }

    pub fn send(&mut self, message: &Message<'_>) -> Result<(), ClientFault> {
        let mut payload = vec![0; PAYLOAD_CAPACITY];
        let length = message
            .encode(&mut payload)
            .map_err(|_| ClientFault::Record)?;
        let mut out = vec![0; FRAME_CAPACITY];
        let framed = frame::encode(payload.get(..length).unwrap_or_default(), &mut out)
            .map_err(|_| ClientFault::Record)?;
        self.transport.send(out.get(..framed).unwrap_or_default())?;
        Ok(())
    }

    pub fn next_answer(&mut self, wait: Duration) -> Result<Option<Answer>, ClientFault> {
        let mut waited = Duration::ZERO;
        let mut bytes = [0; 64];
        loop {
            if let Some(answer) = self.answers.pop_front() {
                return Ok(Some(answer));
            }
            if waited >= wait {
                return Ok(None);
            }
            let slice = RECEIVE_WAIT.min(wait);
            let count = self.transport.receive(&mut bytes, slice)?;
            if count == 0 {
                waited += slice;
            }
            for &byte in bytes.get(..count).unwrap_or_default() {
                self.take(byte);
            }
        }
    }

    fn take(&mut self, byte: u8) {
        self.pending.push(byte);
        if byte != 0 {
            if self.pending.len() > FRAME_CAPACITY {
                self.pending.clear();
            }
            return;
        }
        let stream = core::mem::take(&mut self.pending);
        let mut buffer = vec![0; FRAME_CAPACITY];
        let mut decoder = Decoder::new(&mut buffer);
        for &byte in &stream {
            if let Feed::Frame(payload) = decoder.feed(byte)
                && let Ok(message) = message::decode(payload)
            {
                self.answers.push_back(owned(message));
            }
        }
    }

    fn answer(&mut self, request: Kind) -> Result<Answer, ClientFault> {
        loop {
            match self.next_answer(ANSWER_WAIT)? {
                None => return Err(ClientFault::Silent),
                Some(Answer::Action { id }) => self.actions.push_back(id),
                Some(Answer::Refused { kind, reason }) if kind == request => {
                    return Err(ClientFault::Refused(reason));
                }
                Some(answer @ Answer::Welcome { .. }) if request == Kind::Hello => {
                    return Ok(answer);
                }
                Some(answer @ Answer::Record { .. }) if request == Kind::Read => return Ok(answer),
                Some(answer @ Answer::Written { .. }) if request == Kind::Write => {
                    return Ok(answer);
                }
                Some(Answer::Kept) if matches!(request, Kind::Credentials | Kind::Broker) => {
                    return Ok(Answer::Kept);
                }
                Some(Answer::Forgotten) if matches!(request, Kind::Forget | Kind::ForgetBroker) => {
                    return Ok(Answer::Forgotten);
                }
                Some(Answer::Opened) if request == Kind::Update => return Ok(Answer::Opened),
                Some(answer @ Answer::Taken { .. }) if request == Kind::Chunk => return Ok(answer),
                Some(Answer::Updated) if request == Kind::Finish => return Ok(Answer::Updated),
                Some(Answer::Shown) if request == Kind::Dial => return Ok(Answer::Shown),
                Some(event @ (Answer::Turned { .. } | Answer::Tapped { .. } | Answer::Closed)) => {
                    self.dial_events.push_back(event);
                }
                Some(
                    Answer::Welcome { .. }
                    | Answer::Record { .. }
                    | Answer::Written { .. }
                    | Answer::Refused { .. }
                    | Answer::Kept
                    | Answer::Forgotten
                    | Answer::Opened
                    | Answer::Taken { .. }
                    | Answer::Updated
                    | Answer::Shown,
                ) => {}
            }
        }
    }

    pub fn take_action(&mut self) -> Option<u16> {
        self.actions.pop_front()
    }

    pub fn hello(&mut self) -> Result<Welcome, ClientFault> {
        self.forget_stale();
        self.send(&Message::Hello)?;
        match self.answer(Kind::Hello)? {
            Answer::Welcome {
                active,
                filled,
                firmware,
            } => Ok(Welcome {
                active,
                filled,
                firmware,
            }),
            Answer::Record { .. }
            | Answer::Action { .. }
            | Answer::Written { .. }
            | Answer::Refused { .. }
            | Answer::Kept
            | Answer::Forgotten
            | Answer::Opened
            | Answer::Taken { .. }
            | Answer::Updated
            | Answer::Shown
            | Answer::Turned { .. }
            | Answer::Tapped { .. }
            | Answer::Closed => Err(ClientFault::Refused(Refusal::Unexpected)),
        }
    }

    pub fn select(&mut self, slot: u8) -> Result<(), ClientFault> {
        let slot = Slot::new(slot).ok_or(ClientFault::Slot(slot))?;
        self.forget_stale();
        self.send(&Message::Select { slot })?;
        self.send(&Message::Hello)?;
        let mut refusal = None;
        loop {
            match self.next_answer(ANSWER_WAIT)? {
                None => return Err(ClientFault::Silent),
                Some(Answer::Action { id }) => self.actions.push_back(id),
                Some(Answer::Refused { reason, .. }) => refusal = Some(reason),
                Some(Answer::Welcome { active, .. }) => {
                    return match refusal {
                        Some(reason) => Err(ClientFault::Refused(reason)),
                        None if active == slot.index() => Ok(()),
                        None => Err(ClientFault::Refused(Refusal::Slot)),
                    };
                }
                Some(
                    Answer::Record { .. }
                    | Answer::Written { .. }
                    | Answer::Kept
                    | Answer::Forgotten
                    | Answer::Opened
                    | Answer::Taken { .. }
                    | Answer::Updated
                    | Answer::Shown
                    | Answer::Turned { .. }
                    | Answer::Tapped { .. }
                    | Answer::Closed,
                ) => {}
            }
        }
    }

    fn forget_stale(&mut self) {
        while let Some(answer) = self.answers.pop_front() {
            if let Answer::Action { id } = answer {
                self.actions.push_back(id);
            }
        }
    }

    pub fn read(&mut self, slot: u8) -> Result<Vec<u8>, ClientFault> {
        let slot = Slot::new(slot).ok_or(ClientFault::Slot(slot))?;
        self.forget_stale();
        self.send(&Message::Read { slot })?;
        match self.answer(Kind::Read)? {
            Answer::Record { record, .. } => Ok(record),
            Answer::Welcome { .. }
            | Answer::Action { .. }
            | Answer::Written { .. }
            | Answer::Refused { .. }
            | Answer::Kept
            | Answer::Forgotten
            | Answer::Opened
            | Answer::Taken { .. }
            | Answer::Updated
            | Answer::Shown
            | Answer::Turned { .. }
            | Answer::Tapped { .. }
            | Answer::Closed => Err(ClientFault::Refused(Refusal::Unexpected)),
        }
    }

    pub fn write(&mut self, slot: u8, record: &[u8]) -> Result<(), ClientFault> {
        let slot = Slot::new(slot).ok_or(ClientFault::Slot(slot))?;
        self.forget_stale();
        self.send(&Message::Write { slot, record })?;
        match self.answer(Kind::Write)? {
            Answer::Written { .. } => Ok(()),
            Answer::Welcome { .. }
            | Answer::Record { .. }
            | Answer::Action { .. }
            | Answer::Refused { .. }
            | Answer::Kept
            | Answer::Forgotten
            | Answer::Opened
            | Answer::Taken { .. }
            | Answer::Updated
            | Answer::Shown
            | Answer::Turned { .. }
            | Answer::Tapped { .. }
            | Answer::Closed => Err(ClientFault::Refused(Refusal::Unexpected)),
        }
    }

    pub fn keep_credentials(&mut self, credentials: &Credentials) -> Result<(), ClientFault> {
        let mut record = [0; wifi::RECORD_CAPACITY];
        let length = wifi::encode(credentials, &mut record).map_err(|_| ClientFault::Record)?;
        let record = record
            .get(..length)
            .and_then(CredentialsRecord::new)
            .ok_or(ClientFault::Record)?;
        self.forget_stale();
        self.send(&Message::Credentials { record })?;
        match self.answer(Kind::Credentials)? {
            Answer::Kept => Ok(()),
            Answer::Welcome { .. }
            | Answer::Record { .. }
            | Answer::Action { .. }
            | Answer::Written { .. }
            | Answer::Refused { .. }
            | Answer::Forgotten
            | Answer::Opened
            | Answer::Taken { .. }
            | Answer::Updated
            | Answer::Shown
            | Answer::Turned { .. }
            | Answer::Tapped { .. }
            | Answer::Closed => Err(ClientFault::Refused(Refusal::Unexpected)),
        }
    }

    pub fn forget_credentials(&mut self) -> Result<(), ClientFault> {
        self.forget_stale();
        self.send(&Message::Forget)?;
        match self.answer(Kind::Forget)? {
            Answer::Forgotten => Ok(()),
            Answer::Welcome { .. }
            | Answer::Record { .. }
            | Answer::Action { .. }
            | Answer::Written { .. }
            | Answer::Refused { .. }
            | Answer::Kept
            | Answer::Opened
            | Answer::Taken { .. }
            | Answer::Updated
            | Answer::Shown
            | Answer::Turned { .. }
            | Answer::Tapped { .. }
            | Answer::Closed => Err(ClientFault::Refused(Refusal::Unexpected)),
        }
    }

    pub fn keep_broker(&mut self, kept: &Broker) -> Result<(), ClientFault> {
        let mut record = [0; broker::RECORD_CAPACITY];
        let sent = broker::encode(kept, &mut record)
            .map_err(|_| ClientFault::Record)
            .and_then(|length| {
                let record = record
                    .get(..length)
                    .and_then(BrokerRecord::new)
                    .ok_or(ClientFault::Record)?;
                self.forget_stale();
                self.send(&Message::Broker { record })
            });
        record.fill(0);
        sent?;
        match self.answer(Kind::Broker)? {
            Answer::Kept => Ok(()),
            Answer::Welcome { .. }
            | Answer::Record { .. }
            | Answer::Action { .. }
            | Answer::Written { .. }
            | Answer::Refused { .. }
            | Answer::Forgotten
            | Answer::Opened
            | Answer::Taken { .. }
            | Answer::Updated
            | Answer::Shown
            | Answer::Turned { .. }
            | Answer::Tapped { .. }
            | Answer::Closed => Err(ClientFault::Refused(Refusal::Unexpected)),
        }
    }

    pub fn forget_broker(&mut self) -> Result<(), ClientFault> {
        self.forget_stale();
        self.send(&Message::ForgetBroker)?;
        match self.answer(Kind::ForgetBroker)? {
            Answer::Forgotten => Ok(()),
            Answer::Welcome { .. }
            | Answer::Record { .. }
            | Answer::Action { .. }
            | Answer::Written { .. }
            | Answer::Refused { .. }
            | Answer::Kept
            | Answer::Opened
            | Answer::Taken { .. }
            | Answer::Updated
            | Answer::Shown
            | Answer::Turned { .. }
            | Answer::Tapped { .. }
            | Answer::Closed => Err(ClientFault::Refused(Refusal::Unexpected)),
        }
    }

    pub fn open_update(&mut self, length: u32) -> Result<(), ClientFault> {
        self.forget_stale();
        self.send(&Message::Update { length })?;
        match self.answer(Kind::Update)? {
            Answer::Opened => Ok(()),
            Answer::Welcome { .. }
            | Answer::Record { .. }
            | Answer::Action { .. }
            | Answer::Written { .. }
            | Answer::Refused { .. }
            | Answer::Kept
            | Answer::Forgotten
            | Answer::Taken { .. }
            | Answer::Updated
            | Answer::Shown
            | Answer::Turned { .. }
            | Answer::Tapped { .. }
            | Answer::Closed => Err(ClientFault::Refused(Refusal::Unexpected)),
        }
    }

    pub fn send_chunk(&mut self, offset: u32, bytes: &[u8]) -> Result<(), ClientFault> {
        let end = u32::try_from(bytes.len())
            .ok()
            .and_then(|length| offset.checked_add(length))
            .ok_or(ClientFault::Record)?;
        let bytes = ImageChunk::new(bytes).ok_or(ClientFault::Record)?;
        self.forget_stale();
        self.send(&Message::Chunk { offset, bytes })?;
        loop {
            match self.answer(Kind::Chunk)? {
                Answer::Taken { end: taken } if taken == end => return Ok(()),
                Answer::Taken { .. } => {}
                Answer::Welcome { .. }
                | Answer::Record { .. }
                | Answer::Action { .. }
                | Answer::Written { .. }
                | Answer::Refused { .. }
                | Answer::Kept
                | Answer::Forgotten
                | Answer::Opened
                | Answer::Updated
                | Answer::Shown
                | Answer::Turned { .. }
                | Answer::Tapped { .. }
                | Answer::Closed => return Err(ClientFault::Refused(Refusal::Unexpected)),
            }
        }
    }

    pub fn show_dial(&mut self, dial: &Dial) -> Result<(), ClientFault> {
        let label = DialLabel::new(dial.label().as_str().as_bytes()).ok_or(ClientFault::Record)?;
        self.forget_stale();
        self.dial_events.clear();
        self.send(&Message::Dial {
            lowest: dial.lowest(),
            highest: dial.highest(),
            value: dial.value(),
            label,
        })?;
        match self.answer(Kind::Dial)? {
            Answer::Shown => Ok(()),
            Answer::Welcome { .. }
            | Answer::Record { .. }
            | Answer::Action { .. }
            | Answer::Written { .. }
            | Answer::Refused { .. }
            | Answer::Kept
            | Answer::Forgotten
            | Answer::Opened
            | Answer::Taken { .. }
            | Answer::Updated
            | Answer::Turned { .. }
            | Answer::Tapped { .. }
            | Answer::Closed => Err(ClientFault::Refused(Refusal::Unexpected)),
        }
    }

    pub fn set_dial(&mut self, value: i16) -> Result<(), ClientFault> {
        self.send(&Message::Set { value })
    }

    pub fn close_dial(&mut self) -> Result<(), ClientFault> {
        self.send(&Message::Close)
    }

    pub fn next_dial_event(&mut self, wait: Duration) -> Result<Option<Answer>, ClientFault> {
        if let Some(event) = self.dial_events.pop_front() {
            return Ok(Some(event));
        }
        loop {
            match self.next_answer(wait)? {
                None => return Ok(None),
                Some(Answer::Action { id }) => self.actions.push_back(id),
                Some(event @ (Answer::Turned { .. } | Answer::Tapped { .. } | Answer::Closed)) => {
                    return Ok(Some(event));
                }
                Some(
                    Answer::Welcome { .. }
                    | Answer::Record { .. }
                    | Answer::Written { .. }
                    | Answer::Refused { .. }
                    | Answer::Kept
                    | Answer::Forgotten
                    | Answer::Opened
                    | Answer::Taken { .. }
                    | Answer::Updated
                    | Answer::Shown,
                ) => {}
            }
        }
    }

    pub fn send_gauges(&mut self, gauges: &[(&str, u8)]) -> Result<(), ClientFault> {
        let list: Option<Vec<Gauge<'_>>> = gauges
            .iter()
            .map(|(label, percent)| {
                Some(Gauge {
                    label: label.as_bytes(),
                    percent: Level::new(*percent)?,
                })
            })
            .collect();
        let mut out = [0; 1 + GAUGES_LIMIT * (2 + GAUGE_LABEL_LIMIT)];
        let gauges = list
            .and_then(|list| GaugeList::write(&list, &mut out))
            .ok_or(ClientFault::Record)?;
        self.send(&Message::Gauges { gauges })
    }

    pub fn finish_update(&mut self) -> Result<(), ClientFault> {
        self.forget_stale();
        self.send(&Message::Finish)?;
        match self.answer(Kind::Finish)? {
            Answer::Updated => Ok(()),
            Answer::Welcome { .. }
            | Answer::Record { .. }
            | Answer::Action { .. }
            | Answer::Written { .. }
            | Answer::Refused { .. }
            | Answer::Kept
            | Answer::Forgotten
            | Answer::Opened
            | Answer::Taken { .. }
            | Answer::Shown
            | Answer::Turned { .. }
            | Answer::Tapped { .. }
            | Answer::Closed => Err(ClientFault::Refused(Refusal::Unexpected)),
        }
    }
}

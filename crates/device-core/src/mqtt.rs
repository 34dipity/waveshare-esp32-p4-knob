pub const STATUS_TOPIC: &str = "homeassistant/status";
pub const AVAILABLE: &str = "online";
pub const UNAVAILABLE: &str = "offline";
pub const TOPIC_CAPACITY: usize = "homeassistant/device/".len() + NodeId::MOST + "/config".len();
pub const EVENT_CAPACITY: usize = r#"{"event_type":"counterclockwise"}"#.len();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeFault {
    Empty,
    Long,
    Character { at: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeId<'a>(&'a str);

impl<'a> NodeId<'a> {
    pub const MOST: usize = 32;

    pub const fn new(text: &'a str) -> Result<Self, NodeFault> {
        let bytes = text.as_bytes();
        if bytes.is_empty() {
            return Err(NodeFault::Empty);
        }
        if bytes.len() > Self::MOST {
            return Err(NodeFault::Long);
        }
        let mut at = 0;
        while at < bytes.len() {
            let byte = bytes[at];
            if !(byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-') {
                return Err(NodeFault::Character { at });
            }
            at += 1;
        }
        Ok(Self(text))
    }

    #[must_use]
    pub const fn as_str(self) -> &'a str {
        self.0
    }

    pub fn discovery_topic(self, out: &mut [u8]) -> Result<usize, Room> {
        write(out, |topic| topic.texts(&self.discovery_parts()))
    }

    pub fn state_topic(self, out: &mut [u8]) -> Result<usize, Room> {
        write(out, |topic| topic.texts(&self.state_parts()))
    }

    pub fn availability_topic(self, out: &mut [u8]) -> Result<usize, Room> {
        write(out, |topic| topic.texts(&self.availability_parts()))
    }

    const fn discovery_parts(self) -> [&'a str; 3] {
        ["homeassistant/device/", self.0, "/config"]
    }

    const fn state_parts(self) -> [&'a str; 3] {
        ["p4knob/", self.0, "/dial"]
    }

    const fn availability_parts(self) -> [&'a str; 3] {
        ["p4knob/", self.0, "/availability"]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Device<'a> {
    pub node: NodeId<'a>,
    pub name: &'a str,
    pub firmware: &'a str,
}

impl Device<'_> {
    pub fn discovery_payload(&self, out: &mut [u8]) -> Result<usize, Room> {
        let node = self.node;
        write(out, |json| {
            json.text("{\"device\":{\"identifiers\":[")?;
            json.string(&[node.0])?;
            json.text("],\"name\":")?;
            json.string(&[self.name])?;
            json.text(",\"manufacturer\":\"Waveshare\",\"model\":\"ESP32-P4-Knob-Touch-AMOLED-1.75\",\"sw_version\":")?;
            json.string(&[self.firmware])?;
            json.text("},\"origin\":{\"name\":\"P4 knob firmware\"},\"availability_topic\":")?;
            json.string(&node.availability_parts())?;
            json.text(",\"components\":{\"dial\":{\"platform\":\"event\",\"name\":\"Dial\",\"unique_id\":")?;
            json.string(&[node.0, "_dial"])?;
            json.text(",\"state_topic\":")?;
            json.string(&node.state_parts())?;
            json.text(",\"event_types\":[")?;
            for (index, event) in EventType::ALL.into_iter().enumerate() {
                if index > 0 {
                    json.text(",")?;
                }
                json.string(&[event.event_type()])?;
            }
            json.text("]}}}")
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventType {
    Clockwise,
    Counterclockwise,
    Tap,
}

impl EventType {
    pub const ALL: [Self; 3] = [Self::Clockwise, Self::Counterclockwise, Self::Tap];

    pub fn payload(self, out: &mut [u8]) -> Result<usize, Room> {
        write(out, |json| {
            json.text("{\"event_type\":")?;
            json.string(&[self.event_type()])?;
            json.text("}")
        })
    }

    const fn event_type(self) -> &'static str {
        match self {
            Self::Clockwise => "clockwise",
            Self::Counterclockwise => "counterclockwise",
            Self::Tap => "tap",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Online,
    Offline,
}

impl Status {
    #[must_use]
    pub const fn parse(payload: &[u8]) -> Option<Self> {
        match payload {
            b"online" => Some(Self::Online),
            b"offline" => Some(Self::Offline),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeName {
    id: [u8; Self::ID_BYTES],
    device: [u8; Self::DEVICE_BYTES],
}

impl NodeName {
    const ID_BYTES: usize = 13;
    const DEVICE_BYTES: usize = 14;

    #[must_use]
    pub const fn of(chip: [u8; 6]) -> Self {
        let [.., fourth, fifth, sixth] = chip;
        let digits = [
            hex(fourth >> 4),
            hex(fourth & 0x0F),
            hex(fifth >> 4),
            hex(fifth & 0x0F),
            hex(sixth >> 4),
            hex(sixth & 0x0F),
        ];
        let mut id = *b"p4knob-000000";
        let mut device = *b"P4 knob 000000";
        let (_, id_digits) = id.split_at_mut(7);
        id_digits.copy_from_slice(&digits);
        let (_, device_digits) = device.split_at_mut(8);
        device_digits.copy_from_slice(&digits);
        Self { id, device }
    }

    #[must_use]
    pub fn id(&self) -> NodeId<'_> {
        NodeId(text(&self.id))
    }

    #[must_use]
    pub fn device(&self) -> &str {
        text(&self.device)
    }
}

fn text(bytes: &[u8]) -> &str {
    core::str::from_utf8(bytes).unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEvent {
    Kept,
    Forgotten,
    LinkUp,
    LinkDown,
    Connected,
    Disconnected,
    AssistantOnline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAsk {
    Start,
    Restart,
    Stop,
    Announce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientPhase {
    Unset,
    Parked,
    Connecting,
    Connected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    link: bool,
    phase: ClientPhase,
}

impl Session {
    pub const START: Self = Self {
        link: false,
        phase: ClientPhase::Unset,
    };

    #[must_use]
    pub const fn phase(self) -> ClientPhase {
        self.phase
    }

    #[must_use]
    pub const fn take(self, event: SessionEvent) -> (Self, Option<SessionAsk>) {
        let Self { link, phase } = self;
        let (link, phase, ask) = match (phase, event) {
            (ClientPhase::Unset | ClientPhase::Parked, SessionEvent::Kept) => {
                if link {
                    (link, ClientPhase::Connecting, Some(SessionAsk::Start))
                } else {
                    (link, ClientPhase::Parked, None)
                }
            }
            (ClientPhase::Connecting | ClientPhase::Connected, SessionEvent::Kept) => {
                (link, ClientPhase::Connecting, Some(SessionAsk::Restart))
            }
            (ClientPhase::Unset | ClientPhase::Parked, SessionEvent::Forgotten) => {
                (link, ClientPhase::Unset, None)
            }
            (ClientPhase::Connecting | ClientPhase::Connected, SessionEvent::Forgotten) => {
                (link, ClientPhase::Unset, Some(SessionAsk::Stop))
            }
            (ClientPhase::Parked, SessionEvent::LinkUp) => {
                (true, ClientPhase::Connecting, Some(SessionAsk::Start))
            }
            (
                ClientPhase::Unset | ClientPhase::Connecting | ClientPhase::Connected,
                SessionEvent::LinkUp,
            ) => (true, phase, None),
            (_, SessionEvent::LinkDown) => (false, phase, None),
            (ClientPhase::Connecting | ClientPhase::Connected, SessionEvent::Connected)
            | (ClientPhase::Connected, SessionEvent::AssistantOnline) => {
                (link, ClientPhase::Connected, Some(SessionAsk::Announce))
            }
            (ClientPhase::Connected, SessionEvent::Disconnected) => {
                (link, ClientPhase::Connecting, None)
            }
            (
                ClientPhase::Unset | ClientPhase::Parked,
                SessionEvent::Connected
                | SessionEvent::Disconnected
                | SessionEvent::AssistantOnline,
            )
            | (
                ClientPhase::Connecting,
                SessionEvent::Disconnected | SessionEvent::AssistantOnline,
            ) => (link, phase, None),
        };
        (Self { link, phase }, ask)
    }
}

struct Writer<'o> {
    out: &'o mut [u8],
    at: usize,
}

impl Writer<'_> {
    fn bytes(&mut self, bytes: &[u8]) -> Result<(), Room> {
        let end = self.at.checked_add(bytes.len()).ok_or(Room)?;
        self.out
            .get_mut(self.at..end)
            .ok_or(Room)?
            .copy_from_slice(bytes);
        self.at = end;
        Ok(())
    }

    fn text(&mut self, text: &str) -> Result<(), Room> {
        self.bytes(text.as_bytes())
    }

    fn texts(&mut self, texts: &[&str]) -> Result<(), Room> {
        texts.iter().try_for_each(|text| self.text(text))
    }

    fn string(&mut self, texts: &[&str]) -> Result<(), Room> {
        self.bytes(b"\"")?;
        for byte in texts.iter().flat_map(|text| text.bytes()) {
            match byte {
                b'"' => self.bytes(b"\\\"")?,
                b'\\' => self.bytes(b"\\\\")?,
                0x08 => self.bytes(b"\\b")?,
                b'\t' => self.bytes(b"\\t")?,
                b'\n' => self.bytes(b"\\n")?,
                0x0C => self.bytes(b"\\f")?,
                b'\r' => self.bytes(b"\\r")?,
                0x00..=0x1F => {
                    self.bytes(&[b'\\', b'u', b'0', b'0', hex(byte >> 4), hex(byte & 0x0F)])?
                }
                _ => self.bytes(&[byte])?,
            }
        }
        self.bytes(b"\"")
    }
}

const fn hex(nibble: u8) -> u8 {
    if nibble < 10 {
        b'0' + nibble
    } else {
        b'a' + nibble - 10
    }
}

fn write(
    out: &mut [u8],
    fill: impl FnOnce(&mut Writer<'_>) -> Result<(), Room>,
) -> Result<usize, Room> {
    let mut writer = Writer { out, at: 0 };
    fill(&mut writer)?;
    Ok(writer.at)
}

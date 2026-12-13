#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Channel(u8);

impl Channel {
    pub const FIRST: Self = Self(0);

    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        if number >= 1 && number <= 16 {
            Some(Self(number - 1))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn number(self) -> u8 {
        self.0 + 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Data(u8);

impl Data {
    #[must_use]
    pub const fn new(value: u8) -> Option<Self> {
        if value <= 127 {
            Some(Self(value))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn value(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Controller(u8);

impl Controller {
    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        if number <= 119 {
            Some(Self(number))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Velocity(u8);

impl Velocity {
    #[must_use]
    pub const fn new(value: u8) -> Option<Self> {
        if value >= 1 && value <= 127 {
            Some(Self(value))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn value(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    TwosComplement,
    BinaryOffset,
    SignedBit,
}

impl Encoding {
    pub const ALL: [Self; 3] = [Self::TwosComplement, Self::BinaryOffset, Self::SignedBit];
    pub const MOST: u8 = 63;
    const CARRIED: u16 = Self::MOST as u16;

    #[must_use]
    pub const fn value(self, count: i16) -> Option<Data> {
        let magnitude = match count.unsigned_abs() {
            0 => return None,
            carried @ 1..=Self::CARRIED => carried as u8,
            _ => Self::MOST,
        };
        let up = count.is_positive();
        Some(Data(match self {
            Self::TwosComplement if up => magnitude,
            Self::TwosComplement => 128 - magnitude,
            Self::BinaryOffset if up => 64 + magnitude,
            Self::BinaryOffset => 64 - magnitude,
            Self::SignedBit if up => magnitude,
            Self::SignedBit => 0x40 + magnitude,
        }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    NoteOn {
        channel: Channel,
        note: Data,
        velocity: Velocity,
    },
    NoteOff {
        channel: Channel,
        note: Data,
    },
    ControlChange {
        channel: Channel,
        controller: Controller,
        value: Data,
    },
    ProgramChange {
        channel: Channel,
        program: Data,
    },
}

impl Message {
    const RELEASE: u8 = 64;

    #[must_use]
    pub const fn packet(self) -> [u8; 4] {
        match self {
            Self::NoteOn {
                channel,
                note,
                velocity,
            } => [0x09, 0x90 + channel.0, note.0, velocity.0],
            Self::NoteOff { channel, note } => [0x08, 0x80 + channel.0, note.0, Self::RELEASE],
            Self::ControlChange {
                channel,
                controller,
                value,
            } => [0x0B, 0xB0 + channel.0, controller.0, value.0],
            Self::ProgramChange { channel, program } => [0x0C, 0xC0 + channel.0, program.0, 0],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiAction {
    Relative {
        controller: Controller,
        encoding: Encoding,
    },
    Control {
        controller: Controller,
        value: Data,
    },
    Note {
        note: Data,
        velocity: Velocity,
    },
    Program(Data),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Midi {
    One(Message),
    Pair(Message, Message),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packets {
    packets: [[u8; 4]; Packets::MOST],
    count: usize,
}

impl Packets {
    pub const MOST: usize = 2;

    #[must_use]
    pub fn as_slice(&self) -> &[[u8; 4]] {
        self.packets.get(..self.count).unwrap_or(&[])
    }
}

impl Midi {
    #[must_use]
    pub const fn packets(self) -> Packets {
        match self {
            Self::One(message) => Packets {
                packets: [message.packet(), [0; 4]],
                count: 1,
            },
            Self::Pair(first, second) => Packets {
                packets: [first.packet(), second.packet()],
                count: 2,
            },
        }
    }
}

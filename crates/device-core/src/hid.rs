pub static REPORT_DESCRIPTOR: [u8; 171] = [
    0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x85, 0x01, 0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00,
    0x25, 0x01, 0x95, 0x08, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75, 0x08, 0x81, 0x01, 0x05, 0x08,
    0x19, 0x01, 0x29, 0x05, 0x95, 0x05, 0x75, 0x01, 0x91, 0x02, 0x95, 0x01, 0x75, 0x03, 0x91, 0x01,
    0x05, 0x07, 0x19, 0x00, 0x2A, 0xFF, 0x00, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x95, 0x06, 0x75, 0x08,
    0x81, 0x00, 0xC0, 0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x02, 0x15, 0x00, 0x26, 0xFF, 0x03,
    0x19, 0x00, 0x2A, 0xFF, 0x03, 0x95, 0x01, 0x75, 0x10, 0x81, 0x00, 0xC0, 0x05, 0x01, 0x09, 0x02,
    0xA1, 0x01, 0x85, 0x03, 0x09, 0x01, 0xA1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x05, 0x15, 0x00,
    0x25, 0x01, 0x95, 0x05, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75, 0x03, 0x81, 0x01, 0x05, 0x01,
    0x09, 0x30, 0x09, 0x31, 0x15, 0x81, 0x25, 0x7F, 0x95, 0x02, 0x75, 0x08, 0x81, 0x06, 0x09, 0x38,
    0x15, 0x81, 0x25, 0x7F, 0x95, 0x01, 0x75, 0x08, 0x81, 0x06, 0x05, 0x0C, 0x0A, 0x38, 0x02, 0x15,
    0x81, 0x25, 0x7F, 0x95, 0x01, 0x75, 0x08, 0x81, 0x06, 0xC0, 0xC0,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ReportId {
    Keyboard = 1,
    Consumer = 2,
    Pointer = 3,
}

impl ReportId {
    pub const ALL: [Self; 3] = [Self::Keyboard, Self::Consumer, Self::Pointer];
}

pub const RELEASES: [Report; ReportId::ALL.len()] = {
    let mut releases = [Report::released(ReportId::Keyboard); ReportId::ALL.len()];
    let mut index = 0;
    while index < ReportId::ALL.len() {
        releases[index] = Report::released(ReportId::ALL[index]);
        index += 1;
    }
    releases
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Input,
    Output,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub id: ReportId,
    pub direction: Direction,
    pub bytes: usize,
}

pub const LAYOUTS: [Layout; 4] = [
    Layout {
        id: ReportId::Keyboard,
        direction: Direction::Input,
        bytes: KeyboardReport::BYTES,
    },
    Layout {
        id: ReportId::Keyboard,
        direction: Direction::Output,
        bytes: 1,
    },
    Layout {
        id: ReportId::Consumer,
        direction: Direction::Input,
        bytes: ConsumerReport::BYTES,
    },
    Layout {
        id: ReportId::Pointer,
        direction: Direction::Input,
        bytes: PointerReport::BYTES,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const LEFT_CONTROL: Self = Self(0x01);
    pub const LEFT_SHIFT: Self = Self(0x02);
    pub const LEFT_ALT: Self = Self(0x04);
    pub const LEFT_GUI: Self = Self(0x08);
    pub const RIGHT_CONTROL: Self = Self(0x10);
    pub const RIGHT_SHIFT: Self = Self(0x20);
    pub const RIGHT_ALT: Self = Self(0x40);
    pub const RIGHT_GUI: Self = Self(0x80);

    #[must_use]
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }

    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCode(u8);

impl KeyCode {
    const FIRST: u8 = 0x04;
    const LAST: u8 = 0xDD;

    pub const A: Self = Self(0x04);
    pub const C: Self = Self(0x06);
    pub const V: Self = Self(0x19);
    pub const X: Self = Self(0x1B);
    pub const Z: Self = Self(0x1D);
    pub const TAB: Self = Self(0x2B);
    pub const MINUS: Self = Self(0x2D);
    pub const EQUAL: Self = Self(0x2E);
    pub const RIGHT_ARROW: Self = Self(0x4F);
    pub const LEFT_ARROW: Self = Self(0x50);
    pub const DOWN_ARROW: Self = Self(0x51);
    pub const UP_ARROW: Self = Self(0x52);
    pub const F13: Self = Self(0x68);
    pub const F14: Self = Self(0x69);
    pub const F15: Self = Self(0x6A);
    pub const F16: Self = Self(0x6B);
    pub const F17: Self = Self(0x6C);
    pub const F18: Self = Self(0x6D);
    pub const F19: Self = Self(0x6E);
    pub const F24: Self = Self(0x73);

    #[must_use]
    pub const fn new(usage: u8) -> Option<Self> {
        if usage >= Self::FIRST && usage <= Self::LAST {
            Some(Self(usage))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn usage(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyboardReport {
    modifiers: Modifiers,
    keys: [Option<KeyCode>; KeyboardReport::KEYS],
}

const fn repeats(key: KeyCode, later: &[KeyCode]) -> bool {
    let mut rest = later;
    while let [other, more @ ..] = rest {
        if other.0 == key.0 {
            return true;
        }
        rest = more;
    }
    false
}

impl KeyboardReport {
    pub const KEYS: usize = 6;
    pub const BYTES: usize = 8;
    pub const RELEASED: Self = Self {
        modifiers: Modifiers::NONE,
        keys: [None; Self::KEYS],
    };

    #[must_use]
    pub const fn chord(modifiers: Modifiers, keys: &[KeyCode]) -> Option<Self> {
        if keys.len() > Self::KEYS {
            return None;
        }
        let mut held = [None; Self::KEYS];
        let mut place = 0;
        let mut rest = keys;
        while let [key, later @ ..] = rest {
            if repeats(*key, later) {
                return None;
            }
            held[place] = Some(*key);
            place += 1;
            rest = later;
        }
        Some(Self {
            modifiers,
            keys: held,
        })
    }

    #[must_use]
    pub const fn modifiers_alone(modifiers: Modifiers) -> Self {
        Self {
            modifiers,
            keys: [None; Self::KEYS],
        }
    }

    #[must_use]
    pub const fn stroke(modifiers: Modifiers, key: KeyCode) -> Self {
        let mut keys = [None; Self::KEYS];
        keys[0] = Some(key);
        Self { modifiers, keys }
    }

    #[must_use]
    pub const fn modifiers(self) -> Modifiers {
        self.modifiers
    }

    pub fn keys(&self) -> impl Iterator<Item = KeyCode> + '_ {
        self.keys.iter().flatten().copied()
    }

    #[must_use]
    pub const fn encode(self) -> [u8; Self::BYTES] {
        let mut bytes = [0; Self::BYTES];
        bytes[0] = self.modifiers.0;
        let mut index = 0;
        while index < Self::KEYS {
            if let Some(key) = self.keys[index] {
                bytes[index + 2] = key.0;
            }
            index += 1;
        }
        bytes
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConsumerUsage(u16);

impl ConsumerUsage {
    pub const HIGHEST: u16 = 0x03FF;
    pub const VOLUME_INCREMENT: Self = Self(0x00E9);
    pub const VOLUME_DECREMENT: Self = Self(0x00EA);
    pub const MUTE: Self = Self(0x00E2);
    pub const PLAY_PAUSE: Self = Self(0x00CD);
    pub const SCAN_NEXT_TRACK: Self = Self(0x00B5);
    pub const SCAN_PREVIOUS_TRACK: Self = Self(0x00B6);
    pub const DISPLAY_BRIGHTNESS_INCREMENT: Self = Self(0x006F);
    pub const DISPLAY_BRIGHTNESS_DECREMENT: Self = Self(0x0070);

    #[must_use]
    pub const fn new(usage: u16) -> Option<Self> {
        if usage >= 1 && usage <= Self::HIGHEST {
            Some(Self(usage))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn usage(self) -> u16 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConsumerReport(Option<ConsumerUsage>);

impl ConsumerReport {
    pub const BYTES: usize = 2;
    pub const RELEASED: Self = Self(None);

    #[must_use]
    pub const fn pressed(usage: ConsumerUsage) -> Self {
        Self(Some(usage))
    }

    #[must_use]
    pub const fn usage(self) -> Option<ConsumerUsage> {
        self.0
    }

    #[must_use]
    pub const fn encode(self) -> [u8; Self::BYTES] {
        match self.0 {
            Some(usage) => usage.0.to_le_bytes(),
            None => [0; Self::BYTES],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Axis(i8);

impl Axis {
    pub const LIMIT: i8 = 127;

    #[must_use]
    pub const fn clamped(movement: i32) -> Self {
        const HIGHEST: i32 = Axis::LIMIT as i32;
        const LOWEST: i32 = -HIGHEST;
        match movement {
            ..LOWEST => Self(-Self::LIMIT),
            LOWEST..=HIGHEST => Self(movement as i8),
            _ => Self(Self::LIMIT),
        }
    }

    #[must_use]
    pub const fn new(movement: i8) -> Option<Self> {
        if movement >= -Self::LIMIT {
            Some(Self(movement))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn movement(self) -> i8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Buttons(u8);

impl Buttons {
    pub const NONE: Self = Self(0);
    pub const PRIMARY: Self = Self(0x01);
    pub const SECONDARY: Self = Self(0x02);
    pub const MIDDLE: Self = Self(0x04);
    pub const BACK: Self = Self(0x08);
    pub const FORWARD: Self = Self(0x10);
    const DECLARED: u8 = 0x1F;

    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !Self::DECLARED == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PointerReport {
    pub buttons: Buttons,
    pub x: Axis,
    pub y: Axis,
    pub wheel: Axis,
    pub pan: Axis,
}

impl PointerReport {
    pub const BYTES: usize = 5;
    pub const RELEASED: Self = Self {
        buttons: Buttons::NONE,
        x: Axis(0),
        y: Axis(0),
        wheel: Axis(0),
        pan: Axis(0),
    };

    #[must_use]
    pub const fn encode(self) -> [u8; Self::BYTES] {
        [
            self.buttons.0,
            self.x.0.to_le_bytes()[0],
            self.y.0.to_le_bytes()[0],
            self.wheel.0.to_le_bytes()[0],
            self.pan.0.to_le_bytes()[0],
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Payload {
    bytes: [u8; Payload::CAPACITY],
    length: usize,
}

impl Payload {
    pub const CAPACITY: usize = KeyboardReport::BYTES;

    const fn of<const N: usize>(encoded: [u8; N]) -> Self {
        const { assert!(N <= Self::CAPACITY, "every report fits the payload") };
        let mut bytes = [0; Self::CAPACITY];
        let (head, _) = bytes.split_at_mut(N);
        head.copy_from_slice(&encoded);
        Self { bytes, length: N }
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes.get(..self.length).unwrap_or(&[])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    Keyboard(KeyboardReport),
    Consumer(ConsumerReport),
    Pointer(PointerReport),
}

impl Report {
    #[must_use]
    pub const fn id(self) -> ReportId {
        match self {
            Self::Keyboard(_) => ReportId::Keyboard,
            Self::Consumer(_) => ReportId::Consumer,
            Self::Pointer(_) => ReportId::Pointer,
        }
    }

    #[must_use]
    pub const fn released(id: ReportId) -> Self {
        match id {
            ReportId::Keyboard => Self::Keyboard(KeyboardReport::RELEASED),
            ReportId::Consumer => Self::Consumer(ConsumerReport::RELEASED),
            ReportId::Pointer => Self::Pointer(PointerReport::RELEASED),
        }
    }

    #[must_use]
    pub const fn is_released(self) -> bool {
        let payload = self.payload();
        let mut index = 0;
        while index < payload.bytes.len() {
            if payload.bytes[index] != 0 {
                return false;
            }
            index += 1;
        }
        true
    }

    #[must_use]
    pub const fn payload(self) -> Payload {
        match self {
            Self::Keyboard(report) => Payload::of(report.encode()),
            Self::Consumer(report) => Payload::of(report.encode()),
            Self::Pointer(report) => Payload::of(report.encode()),
        }
    }
}

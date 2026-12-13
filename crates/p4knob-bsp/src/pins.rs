#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pin(u8);

impl Pin {
    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Low,
    High,
}

impl Level {
    #[must_use]
    pub const fn matches(self, high: bool) -> bool {
        matches!((self, high), (Self::High, true) | (Self::Low, false))
    }

    #[must_use]
    pub const fn when(self, active: bool) -> Self {
        match (self, active) {
            (Self::Low, true) | (Self::High, false) => Self::Low,
            (Self::High, true) | (Self::Low, false) => Self::High,
        }
    }

    #[must_use]
    pub const fn is_high(self) -> bool {
        matches!(self, Self::High)
    }
}

pub const BOOT_KEY_PRESSED: Level = Level::Low;
pub const POWER_KEY_PRESSED: Level = Level::High;
pub const KNOB_SWITCH_CLOSED: Level = Level::Low;
pub const PANEL_IN_RESET: Level = Level::Low;
pub const CONTROLLER_IN_RESET: Level = Level::Low;
pub const CONTROLLER_HAS_REPORT: Level = Level::Low;
pub const AMPLIFIER_ENABLED: Level = Level::High;
pub const RADIO_ENABLED: Level = Level::High;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wire {
    pub name: &'static str,
    pub pin: Pin,
}

impl Wire {
    #[must_use]
    pub const fn new(name: &'static str, pin: u8) -> Self {
        Self {
            name,
            pin: Pin(pin),
        }
    }
}

pub const POWER_KEY: Wire = Wire::new("power key", 2);
pub const CLOCK_INTERRUPT: Wire = Wire::new("clock interrupt", 3);
pub const MOTION_INTERRUPTS: [Wire; 2] = [
    Wire::new("motion interrupt 1", 4),
    Wire::new("motion interrupt 2", 5),
];
pub const RADIO_BOOT_STRAP: Wire = Wire::new("radio boot strap", 6);
pub const BUS_DATA: Wire = Wire::new("bus data", 7);
pub const BUS_CLOCK: Wire = Wire::new("bus clock", 8);
pub const AUDIO_DATA_OUT: Wire = Wire::new("audio data out", 9);
pub const AUDIO_WORD_SELECT: Wire = Wire::new("audio word select", 10);
pub const AUDIO_DATA_IN: Wire = Wire::new("audio data in", 11);
pub const AUDIO_BIT_CLOCK: Wire = Wire::new("audio bit clock", 12);
pub const AUDIO_MASTER_CLOCK: Wire = Wire::new("audio master clock", 13);
pub const RADIO_DATA: [Wire; 4] = [
    Wire::new("radio data 0", 14),
    Wire::new("radio data 1", 15),
    Wire::new("radio data 2", 16),
    Wire::new("radio data 3", 17),
];
pub const RADIO_CLOCK: Wire = Wire::new("radio clock", 18);
pub const RADIO_COMMAND: Wire = Wire::new("radio command", 19);
pub const KNOB_CLOCKWISE: Wire = Wire::new("knob clockwise", 20);
pub const KNOB_COUNTERCLOCKWISE: Wire = Wire::new("knob counterclockwise", 21);
pub const MOTOR_INPUTS: [Wire; 2] = [Wire::new("motor in 1", 22), Wire::new("motor in 2", 23)];
pub const CONTROLLER_INTERRUPT: Wire = Wire::new("controller interrupt", 26);
pub const CONTROLLER_RESET: Wire = Wire::new("controller reset", 27);
pub const PANEL_RESET: Wire = Wire::new("panel reset", 29);
pub const BOOT_KEY: Wire = Wire::new("boot key", 35);
pub const CONSOLE_TRANSMIT: Wire = Wire::new("console transmit", 37);
pub const CONSOLE_RECEIVE: Wire = Wire::new("console receive", 38);
pub const CARD_DATA: [Wire; 4] = [
    Wire::new("card data 0", 39),
    Wire::new("card data 1", 40),
    Wire::new("card data 2", 41),
    Wire::new("card data 3", 42),
];
pub const CARD_CLOCK: Wire = Wire::new("card clock", 43);
pub const CARD_COMMAND: Wire = Wire::new("card command", 44);
pub const AMPLIFIER_ENABLE: Wire = Wire::new("amplifier enable", 53);
pub const RADIO_ENABLE: Wire = Wire::new("radio enable", 54);

pub const FIRST_LEVELS: [(Wire, Level); 7] = [
    (MOTOR_INPUTS[0], Level::Low),
    (MOTOR_INPUTS[1], Level::Low),
    (CONTROLLER_RESET, CONTROLLER_IN_RESET),
    (PANEL_RESET, PANEL_IN_RESET),
    (AMPLIFIER_ENABLE, AMPLIFIER_ENABLED.when(false)),
    (RADIO_BOOT_STRAP, Level::Low),
    (RADIO_ENABLE, RADIO_ENABLED.when(false)),
];

#[must_use]
pub const fn first_level(wire: Wire) -> Option<Level> {
    let mut index = 0;
    while index < FIRST_LEVELS.len() {
        if FIRST_LEVELS[index].0.pin.number() == wire.pin.number() {
            return Some(FIRST_LEVELS[index].1);
        }
        index += 1;
    }
    None
}

pub const RESERVED: [Wire; 36] = [
    POWER_KEY,
    CLOCK_INTERRUPT,
    MOTION_INTERRUPTS[0],
    MOTION_INTERRUPTS[1],
    RADIO_BOOT_STRAP,
    BUS_DATA,
    BUS_CLOCK,
    AUDIO_DATA_OUT,
    AUDIO_WORD_SELECT,
    AUDIO_DATA_IN,
    AUDIO_BIT_CLOCK,
    AUDIO_MASTER_CLOCK,
    RADIO_DATA[0],
    RADIO_DATA[1],
    RADIO_DATA[2],
    RADIO_DATA[3],
    RADIO_CLOCK,
    RADIO_COMMAND,
    KNOB_CLOCKWISE,
    KNOB_COUNTERCLOCKWISE,
    MOTOR_INPUTS[0],
    MOTOR_INPUTS[1],
    CONTROLLER_INTERRUPT,
    CONTROLLER_RESET,
    PANEL_RESET,
    BOOT_KEY,
    CONSOLE_TRANSMIT,
    CONSOLE_RECEIVE,
    CARD_DATA[0],
    CARD_DATA[1],
    CARD_DATA[2],
    CARD_DATA[3],
    CARD_CLOCK,
    CARD_COMMAND,
    AMPLIFIER_ENABLE,
    RADIO_ENABLE,
];

const _: () = assert!(
    shared(&RESERVED).is_none(),
    "two wires of the board share a pin"
);

#[must_use]
pub const fn field_number(field: &str) -> Option<u8> {
    const PREFIX: &[u8] = b"gpio";
    let bytes = field.as_bytes();
    if bytes.len() <= PREFIX.len() {
        return None;
    }
    let mut index = 0;
    while index < PREFIX.len() {
        if bytes[index] != PREFIX[index] {
            return None;
        }
        index += 1;
    }
    if bytes[index] == b'0' && bytes.len() > PREFIX.len() + 1 {
        return None;
    }
    let mut number: u16 = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            return None;
        }
        number = number * 10 + (bytes[index] - b'0') as u16;
        if number > u8::MAX as u16 {
            return None;
        }
        index += 1;
    }
    Some(number as u8)
}

#[macro_export]
macro_rules! wire {
    ($pins:ident . $field:ident, $wire:expr) => {{
        const _: () = assert!(
            matches!(
                $crate::pins::field_number(stringify!($field)),
                Some(number) if number == $wire.pin.number()
            ),
            concat!(
                stringify!($field),
                " isn't the pin of the wire that the code names"
            )
        );
        $pins.$field
    }};
}

#[must_use]
pub const fn shared(wires: &[Wire]) -> Option<Pin> {
    let mut first = 0;
    while first < wires.len() {
        let mut other = first + 1;
        while other < wires.len() {
            if wires[first].pin.0 == wires[other].pin.0 {
                return Some(wires[first].pin);
            }
            other += 1;
        }
        first += 1;
    }
    None
}

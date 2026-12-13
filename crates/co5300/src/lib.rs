#![no_std]

pub const PARAMETER_CAPACITY: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    opcode: u8,
    parameters: [u8; PARAMETER_CAPACITY],
    length: u8,
}

impl Command {
    const fn new<const N: usize>(opcode: u8, parameters: [u8; N]) -> Self {
        const { assert!(N <= PARAMETER_CAPACITY) };
        let mut stored = [0; PARAMETER_CAPACITY];
        let mut index = 0;
        while index < N {
            stored[index] = parameters[index];
            index += 1;
        }
        Self {
            opcode,
            parameters: stored,
            length: N as u8,
        }
    }

    #[must_use]
    pub const fn opcode(&self) -> u8 {
        self.opcode
    }

    #[must_use]
    pub fn parameters(&self) -> &[u8] {
        &self.parameters[..usize::from(self.length)]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetStep {
    Line { asserted: bool },
    Wait { ms: u16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Wait { ms: u16 },
    Read { opcode: u8, length: u8 },
    Write(Command),
    Stream,
}

const fn write<const N: usize>(opcode: u8, parameters: [u8; N]) -> Step {
    Step::Write(Command::new(opcode, parameters))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Brightness(u8);

impl Brightness {
    pub const FULL: Self = Self(100);

    #[must_use]
    pub const fn percent(percent: u8) -> Option<Self> {
        if percent <= Self::FULL.0 {
            Some(Self(percent))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn level(self) -> u8 {
        (self.0 as u16 * 255 / 100) as u8
    }

    #[must_use]
    pub const fn command(self) -> Command {
        Command::new(0x51, [self.level()])
    }
}

pub const RESET: [ResetStep; 6] = [
    ResetStep::Line { asserted: false },
    ResetStep::Wait { ms: 5 },
    ResetStep::Line { asserted: true },
    ResetStep::Wait { ms: 10 },
    ResetStep::Line { asserted: false },
    ResetStep::Wait { ms: 120 },
];

pub const START_STEPS: usize = 19;

#[must_use]
pub const fn start(brightness: Brightness) -> [Step; START_STEPS] {
    [
        Step::Read {
            opcode: 0x04,
            length: 3,
        },
        write(0x36, [0x00]),
        write(0x3A, [0x55]),
        write(0xFE, [0x20]),
        write(0xF4, [0x5A]),
        write(0xF5, [0x59]),
        write(0xFE, [0x80]),
        write(0x03, [0x00]),
        write(0xFE, [0x00]),
        write(0x35, [0x00]),
        write(0x53, [0x20]),
        Step::Write(brightness.command()),
        write(0x63, [0xAB]),
        write(0x2A, [0x00, 0x06, 0x01, 0xD7]),
        write(0x2B, [0x00, 0x00, 0x01, 0xD1]),
        write(0x11, []),
        Step::Wait { ms: 400 },
        write(0x29, []),
        Step::Stream,
    ]
}

pub const DISPLAY_ON: Command = Command::new(0x29, []);
pub const DISPLAY_OFF: Command = Command::new(0x28, []);
pub const SLEEP_IN: Command = Command::new(0x10, []);
pub const SLEEP_OUT: Command = Command::new(0x11, []);
pub const SLEEP_SETTLE_MS: u16 = 120;
pub const SLEEP_COMMAND_GAP_MS: u16 = 5;

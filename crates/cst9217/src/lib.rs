#![no_std]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetStep {
    Line { asserted: bool },
    Wait { ms: u16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Wait { ms: u16 },
    Write([u8; 2]),
    Read { length: u8 },
}

const COMMAND_MODE: [u8; 2] = [0xD1, 0x01];
const CHECK_CODE: [u8; 2] = [0xD1, 0xFC];
const RESOLUTION: [u8; 2] = [0xD1, 0xF8];
const PROJECT: [u8; 2] = [0xD2, 0x04];
const REPORT: [u8; 2] = [0xD0, 0x00];
const SELECT_MS: u16 = 2;
const ANSWER_BYTES: u8 = 4;
const ACKNOWLEDGE: u8 = 0xAB;
const CONTACT_STATUS: u8 = 0x06;

pub const RESET: [ResetStep; 4] = [
    ResetStep::Line { asserted: true },
    ResetStep::Wait { ms: 10 },
    ResetStep::Line { asserted: false },
    ResetStep::Wait { ms: 50 },
];

pub const START: [Step; 13] = [
    Step::Write(COMMAND_MODE),
    Step::Wait { ms: SELECT_MS },
    Step::Write(COMMAND_MODE),
    Step::Wait { ms: 10 },
    Step::Write(CHECK_CODE),
    Step::Wait { ms: SELECT_MS },
    Step::Read {
        length: ANSWER_BYTES,
    },
    Step::Write(RESOLUTION),
    Step::Wait { ms: SELECT_MS },
    Step::Read {
        length: ANSWER_BYTES,
    },
    Step::Write(PROJECT),
    Step::Wait { ms: SELECT_MS },
    Step::Read {
        length: ANSWER_BYTES,
    },
];

pub const REPORT_BYTES: usize = 10;

pub const REPORT_EXCHANGE: [Step; 3] = [
    Step::Write(REPORT),
    Step::Wait { ms: SELECT_MS },
    Step::Read {
        length: REPORT_BYTES as u8,
    },
];

pub const ATTEMPTS: u8 = 5;

pub const RETRY_WAIT_MS: u16 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    Contact { x: u16, y: u16 },
    Released,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFault {
    Acknowledge(u8),
}

pub const fn report(bytes: &[u8; REPORT_BYTES]) -> Result<Report, ReportFault> {
    if bytes[6] != ACKNOWLEDGE {
        return Err(ReportFault::Acknowledge(bytes[6]));
    }
    let contacts = bytes[5] & 0x7F;
    if contacts == 0 || bytes[0] & 0x0F != CONTACT_STATUS {
        return Ok(Report::Released);
    }
    Ok(Report::Contact {
        x: (bytes[1] as u16) << 4 | (bytes[3] >> 4) as u16,
        y: (bytes[2] as u16) << 4 | (bytes[3] & 0x0F) as u16,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    pub check_code: [u8; 4],
    pub width: u16,
    pub height: u16,
    pub project: u16,
    pub chip: u16,
}

impl Identity {
    #[must_use]
    pub const fn read(answers: &[[u8; 4]; 3]) -> Self {
        let [check_code, resolution, project] = *answers;
        Self {
            check_code,
            width: u16::from_le_bytes([resolution[0], resolution[1]]),
            height: u16::from_le_bytes([resolution[2], resolution[3]]),
            project: u16::from_le_bytes([project[0], project[1]]),
            chip: u16::from_le_bytes([project[2], project[3]]),
        }
    }
}

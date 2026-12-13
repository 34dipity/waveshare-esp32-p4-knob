#![no_std]

pub const REGISTERS: [u8; 4] = [IDENTITY, STATUS_1, STATUS_2, PERCENT];

const IDENTITY: u8 = 0x03;
const STATUS_1: u8 = 0x00;
const STATUS_2: u8 = 0x01;
const PERCENT: u8 = 0xA4;
const IDENTITIES: [u8; 2] = [0x47, 0x4A];
const BATTERY_CONNECTED: u8 = 1 << 3;
const FULL: u8 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    Charging,
    Charged,
    Discharging,
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    Absent,
    Present { percent: u8, charge: Charge },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerFault {
    Identity(u8),
    Percent(u8),
}

pub fn read(values: [u8; REGISTERS.len()]) -> Result<Reading, PowerFault> {
    let [identity, status_1, status_2, percent] = values;
    if !IDENTITIES.contains(&identity) {
        return Err(PowerFault::Identity(identity));
    }
    if status_1 & BATTERY_CONNECTED == 0 {
        return Ok(Reading::Absent);
    }
    if percent > FULL {
        return Err(PowerFault::Percent(percent));
    }
    let charge = match ((status_2 >> 5) & 0x07, status_2 & 0x07) {
        (1, _) => Charge::Charging,
        (2, _) => Charge::Discharging,
        (_, 4) => Charge::Charged,
        _ => Charge::Idle,
    };
    Ok(Reading::Present { percent, charge })
}

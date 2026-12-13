#![no_std]

pub const IDENTITY_REGISTER: u8 = 0x00;
pub const IDENTITY: u8 = 0x05;

const CTRL1: u8 = 0x02;
const CTRL2: u8 = 0x03;
const CTRL7: u8 = 0x08;
const AUTO_INCREMENT_LITTLE_ENDIAN: u8 = 0x40;
const RANGE_FIELD: u8 = 0x70;
const RANGE_8G: u8 = 0b010 << 4;
const RATE_1000_HZ: u8 = 0x03;
const ACCELEROMETER_ON: u8 = 0x01;

pub const SETUP: [[u8; 2]; 3] = [
    [CTRL1, AUTO_INCREMENT_LITTLE_ENDIAN],
    [CTRL2, RANGE_8G | RATE_1000_HZ],
    [CTRL7, ACCELEROMETER_ON],
];

pub const SAMPLE_START: u8 = 0x35;
pub const SAMPLE_BYTES: usize = 6;

pub const COUNTS_PER_G: u16 = 32_768 / 8;

const _: () = assert!(
    SETUP[1][1] & RANGE_FIELD == RANGE_8G,
    "the counts of one standard gravity follow the range of the setup"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub x: i16,
    pub y: i16,
    pub z: i16,
}

#[must_use]
pub const fn sample(bytes: [u8; SAMPLE_BYTES]) -> Sample {
    let [x_low, x_high, y_low, y_high, z_low, z_high] = bytes;
    Sample {
        x: i16::from_le_bytes([x_low, x_high]),
        y: i16::from_le_bytes([y_low, y_high]),
        z: i16::from_le_bytes([z_low, z_high]),
    }
}

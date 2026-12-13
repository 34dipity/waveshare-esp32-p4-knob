#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Address(u8);

impl Address {
    #[must_use]
    pub const fn value(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Device {
    pub name: &'static str,
    pub address: Address,
}

impl Device {
    #[must_use]
    pub const fn new(name: &'static str, address: u8) -> Self {
        Self {
            name,
            address: Address(address),
        }
    }
}

pub const HERTZ: u32 = 400_000;

pub const AUDIO_OUTPUT: Device = Device::new("audio output", 0x10);
pub const POWER: Device = Device::new("power", 0x34);
pub const AUDIO_INPUT: Device = Device::new("audio input", 0x40);
pub const CLOCK: Device = Device::new("clock", 0x51);
pub const CAPACITIVE_CONTROLLER: Device = Device::new("capacitive controller", 0x5A);
pub const MOTION_SENSOR: Device = Device::new("motion sensor", 0x6B);

pub const DEVICES: [Device; 6] = [
    AUDIO_OUTPUT,
    POWER,
    AUDIO_INPUT,
    CLOCK,
    CAPACITIVE_CONTROLLER,
    MOTION_SENSOR,
];

const _: () = assert!(
    shared(&DEVICES).is_none(),
    "two devices of the board share a bus address"
);

#[must_use]
pub const fn shared(devices: &[Device]) -> Option<Address> {
    let mut first = 0;
    while first < devices.len() {
        let mut other = first + 1;
        while other < devices.len() {
            if devices[first].address.0 == devices[other].address.0 {
                return Some(devices[first].address);
            }
            other += 1;
        }
        first += 1;
    }
    None
}

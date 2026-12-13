use crate::pins::Level;
use device_core::settings::Haptics;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pulse {
    pub spin_ms: u16,
    pub brake_ms: u16,
}

pub const SPIN: [Level; 2] = [Level::High, Level::Low];
pub const BRAKE: [Level; 2] = [Level::High, Level::High];
pub const COAST: [Level; 2] = [Level::Low, Level::Low];

pub const LONGEST_SPIN_MS: u16 = 500;

pub const SIGNAL_PULSE: Pulse = Pulse {
    spin_ms: 200,
    brake_ms: 30,
};
pub const SIGNAL_REST_MS: u16 = 170;
pub const SIGNAL_PULSES: u8 = 3;

#[must_use]
pub const fn pulse(strength: Haptics) -> Option<Pulse> {
    let (spin_ms, brake_ms) = match strength {
        Haptics::Off => return None,
        Haptics::Light => (22, 12),
        Haptics::Medium => (35, 15),
        Haptics::Strong => (50, 18),
    };
    Some(Pulse { spin_ms, brake_ms })
}

const _: () = {
    let strengths = [Haptics::Light, Haptics::Medium, Haptics::Strong];
    let mut index = 0;
    while index < strengths.len() {
        if let Some(pulse) = pulse(strengths[index]) {
            assert!(pulse.spin_ms <= LONGEST_SPIN_MS);
        }
        index += 1;
    }
    assert!(SIGNAL_PULSE.spin_ms <= LONGEST_SPIN_MS);
};

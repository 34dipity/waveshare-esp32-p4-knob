use device_core::{binding::Trigger, icon::Icon};

pub const TRIGGERS: [(&str, Trigger); 10] = [
    ("clockwise", Trigger::Clockwise),
    ("counterclockwise", Trigger::Counterclockwise),
    ("held_clockwise", Trigger::HeldClockwise),
    ("held_counterclockwise", Trigger::HeldCounterclockwise),
    ("tap", Trigger::Tap),
    ("double_tap", Trigger::DoubleTap),
    ("swipe_up", Trigger::SwipeUp),
    ("swipe_down", Trigger::SwipeDown),
    ("swipe_left", Trigger::SwipeLeft),
    ("swipe_right", Trigger::SwipeRight),
];

pub const MODIFIERS: [(&str, u8); 8] = [
    ("left_control", 0x01),
    ("left_shift", 0x02),
    ("left_alt", 0x04),
    ("left_gui", 0x08),
    ("right_control", 0x10),
    ("right_shift", 0x20),
    ("right_alt", 0x40),
    ("right_gui", 0x80),
];

const KEYS: [(&str, u8); 32] = [
    ("enter", 0x28),
    ("escape", 0x29),
    ("backspace", 0x2A),
    ("tab", 0x2B),
    ("space", 0x2C),
    ("minus", 0x2D),
    ("equal", 0x2E),
    ("left_bracket", 0x2F),
    ("right_bracket", 0x30),
    ("backslash", 0x31),
    ("semicolon", 0x33),
    ("quote", 0x34),
    ("grave", 0x35),
    ("comma", 0x36),
    ("period", 0x37),
    ("slash", 0x38),
    ("caps_lock", 0x39),
    ("print_screen", 0x46),
    ("scroll_lock", 0x47),
    ("pause", 0x48),
    ("insert", 0x49),
    ("home", 0x4A),
    ("page_up", 0x4B),
    ("delete", 0x4C),
    ("end", 0x4D),
    ("page_down", 0x4E),
    ("right", 0x4F),
    ("left", 0x50),
    ("down", 0x51),
    ("up", 0x52),
    ("menu", 0x76),
    ("non_us_backslash", 0x64),
];

const CONTROLS: [(&str, u16); 10] = [
    ("brightness_increment", 0x6F),
    ("brightness_decrement", 0x70),
    ("next_track", 0xB5),
    ("previous_track", 0xB6),
    ("stop", 0xB7),
    ("play_pause", 0xCD),
    ("mute", 0xE2),
    ("volume_increment", 0xE9),
    ("volume_decrement", 0xEA),
    ("pan", 0x238),
];

fn number(name: &str) -> Option<u32> {
    let digits = name.strip_prefix("0x")?;
    u32::from_str_radix(digits, 16).ok()
}

#[must_use]
pub fn key_usage(name: &str) -> Option<u8> {
    let mut letters = name.chars();
    if let (Some(letter @ 'a'..='z'), None) = (letters.next(), letters.next()) {
        return u8::try_from(u32::from(letter) - u32::from('a') + 0x04).ok();
    }
    match name {
        "0" => return Some(0x27),
        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
            return name.parse::<u8>().ok().map(|digit| 0x1E + digit - 1);
        }
        _ => {}
    }
    if let Some(function) = name
        .strip_prefix('f')
        .and_then(|rest| rest.parse::<u8>().ok())
    {
        return match function {
            1..=12 => Some(0x3A + function - 1),
            13..=24 => Some(0x68 + function - 13),
            _ => None,
        };
    }
    KEYS.iter()
        .find(|(known, _)| *known == name)
        .map(|(_, usage)| *usage)
        .or_else(|| number(name).and_then(|usage| u8::try_from(usage).ok()))
}

#[must_use]
pub fn key_name(usage: u8) -> String {
    match usage {
        0x04..=0x1D => char::from(b'a' + usage - 0x04).to_string(),
        0x1E..=0x26 => (usage - 0x1E + 1).to_string(),
        0x27 => "0".to_owned(),
        0x3A..=0x45 => format!("f{}", usage - 0x3A + 1),
        0x68..=0x73 => format!("f{}", usage - 0x68 + 13),
        _ => KEYS
            .iter()
            .find(|(_, known)| *known == usage)
            .map_or_else(|| format!("0x{usage:02X}"), |(name, _)| (*name).to_owned()),
    }
}

#[must_use]
pub fn control_usage(name: &str) -> Option<u16> {
    CONTROLS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, usage)| *usage)
        .or_else(|| number(name).and_then(|usage| u16::try_from(usage).ok()))
}

#[must_use]
pub fn control_name(usage: u16) -> String {
    CONTROLS
        .iter()
        .find(|(_, known)| *known == usage)
        .map_or_else(|| format!("0x{usage:X}"), |(name, _)| (*name).to_owned())
}

#[must_use]
pub fn icon(name: &str) -> Option<Icon> {
    Icon::ALL.into_iter().find(|icon| icon.name() == name)
}

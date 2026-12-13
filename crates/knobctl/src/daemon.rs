use host_link::message::{Offset, Slot};
use serde::Deserialize;
use std::{collections::BTreeMap, fmt, num::NonZeroU32, time::Duration};

const GAUGE_INTERVAL_S: u64 = 2;
const LONGEST_GAUGE_INTERVAL_S: u64 = 60 * 60;

const fn default_gauge_interval_s() -> u64 {
    GAUGE_INTERVAL_S
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub default_slot: u8,
    #[serde(default)]
    pub apps: BTreeMap<String, u8>,
    #[serde(default)]
    pub actions: BTreeMap<String, Vec<String>>,
    #[serde(default = "default_gauge_interval_s")]
    pub gauge_interval_s: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            default_slot: 0,
            apps: BTreeMap::new(),
            actions: BTreeMap::new(),
            gauge_interval_s: GAUGE_INTERVAL_S,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigFault {
    Syntax(String),
    Slot(u8),
    Action(String),
    Command(String),
    Interval(u64),
}

impl fmt::Display for ConfigFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(message) => write!(formatter, "the text is no configuration: {message}"),
            Self::Slot(slot) => write!(formatter, "slot {slot} is outside the slots of the device"),
            Self::Action(key) => write!(formatter, "host action {key:?} is no number"),
            Self::Command(key) => write!(formatter, "host action {key} names no command"),
            Self::Interval(seconds) => write!(
                formatter,
                "the gauges take an interval from 1 to {LONGEST_GAUGE_INTERVAL_S} seconds, not {seconds}"
            ),
        }
    }
}

impl std::error::Error for ConfigFault {}

pub fn config(text: &str) -> Result<Config, ConfigFault> {
    let config: Config =
        toml::from_str(text).map_err(|error| ConfigFault::Syntax(error.message().to_owned()))?;
    for slot in config.apps.values().chain([&config.default_slot]) {
        if *slot >= Slot::COUNT {
            return Err(ConfigFault::Slot(*slot));
        }
    }
    for (key, command) in &config.actions {
        if key.parse::<u16>().is_err() {
            return Err(ConfigFault::Action(key.clone()));
        }
        if command.first().is_none_or(String::is_empty) {
            return Err(ConfigFault::Command(key.clone()));
        }
    }
    if !(1..=LONGEST_GAUGE_INTERVAL_S).contains(&config.gauge_interval_s) {
        return Err(ConfigFault::Interval(config.gauge_interval_s));
    }
    Ok(config)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Load {
    pub processor: u8,
    pub memory: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub app: Option<String>,
    pub volume: Option<(u8, bool)>,
    pub time: Option<(u64, Offset)>,
    pub load: Option<Load>,
    pub at: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    Select(u8),
    Volume { percent: u8, muted: bool },
    Run(Vec<String>),
    Time { seconds: u64, offset: Offset },
    Gauges(Load),
}

#[derive(Debug, Clone)]
pub struct Daemon {
    config: Config,
    slot: Option<u8>,
    volume: Option<(u8, bool)>,
    filled: [bool; Slot::COUNT as usize],
    clock: Option<(u64, Offset)>,
    gauges_at: Option<Duration>,
}

impl Daemon {
    #[must_use]
    pub const fn new(config: Config) -> Self {
        Self {
            config,
            slot: None,
            volume: None,
            filled: [true; Slot::COUNT as usize],
            clock: None,
            gauges_at: None,
        }
    }

    #[must_use]
    pub fn wants_load(&self, at: Duration) -> bool {
        let interval = Duration::from_secs(self.config.gauge_interval_s);
        self.gauges_at
            .is_none_or(|sent| at.saturating_sub(sent) >= interval)
    }

    const CLOCK_PERIOD_S: u64 = 60 * 60;

    pub fn look(&mut self, look: &Look) -> Vec<Deed> {
        let mut deeds = Vec::new();
        let holds = |slot: &u8| {
            self.filled
                .get(usize::from(*slot))
                .copied()
                .unwrap_or(false)
        };
        let slot = look
            .app
            .as_ref()
            .and_then(|app| self.config.apps.get(app).copied())
            .filter(holds)
            .or(Some(self.config.default_slot).filter(holds))
            .unwrap_or(0);
        if self.slot != Some(slot) {
            self.slot = Some(slot);
            deeds.push(Deed::Select(slot));
        }
        if let Some((percent, muted)) = look.volume
            && self.volume != look.volume
        {
            self.volume = look.volume;
            deeds.push(Deed::Volume { percent, muted });
        }
        if let Some((seconds, offset)) = look.time
            && self.clock.is_none_or(|(sent, sent_offset)| {
                sent_offset != offset
                    || seconds < sent
                    || seconds.saturating_sub(sent) >= Self::CLOCK_PERIOD_S
            })
        {
            self.clock = look.time;
            deeds.push(Deed::Time { seconds, offset });
        }
        if let Some(load) = look.load
            && self.wants_load(look.at)
        {
            self.gauges_at = Some(look.at);
            deeds.push(Deed::Gauges(load));
        }
        deeds
    }

    #[must_use]
    pub fn action(&self, id: u16) -> Option<Deed> {
        self.config
            .actions
            .get(&id.to_string())
            .map(|words| Deed::Run(words.clone()))
    }

    pub fn connected(&mut self, welcome: &crate::client::Welcome) {
        self.slot = Some(welcome.active);
        self.filled = welcome.filled;
    }

    pub fn refused(&mut self, slot: u8) {
        if let Some(full) = self.filled.get_mut(usize::from(slot)) {
            *full = false;
        }
        self.slot = None;
    }

    pub const fn forget(&mut self) {
        self.slot = None;
        self.volume = None;
        self.clock = None;
        self.gauges_at = None;
    }
}

fn hundredths(text: &str) -> Option<u32> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(fraction) {
        return None;
    }
    let mut cents = 0;
    for (place, scale) in fraction.bytes().zip([10, 1]) {
        cents += u32::from(place - b'0') * scale;
    }
    whole
        .parse::<u32>()
        .ok()?
        .checked_mul(100)?
        .checked_add(cents)
}

#[must_use]
pub fn load_average(printed: &str) -> Option<u32> {
    let inside = printed.trim().strip_prefix('{')?.strip_suffix('}')?;
    hundredths(inside.split_whitespace().next()?)
}

#[must_use]
pub fn processors(printed: &str) -> Option<NonZeroU32> {
    printed.trim().parse().ok()
}

#[must_use]
pub fn free_memory(printed: &str) -> Option<u8> {
    printed
        .trim()
        .parse()
        .ok()
        .filter(|percent| *percent <= 100)
}

#[must_use]
pub const fn memory_pressure(free: u8) -> u8 {
    100_u8.saturating_sub(free)
}

#[must_use]
pub const fn processor_load(hundredths: u32, processors: NonZeroU32) -> u8 {
    let share = hundredths / processors.get();
    if share > 100 { 100 } else { share as u8 }
}

#[must_use]
pub fn utc_offset(printed: &str) -> Option<Offset> {
    let text = printed.trim();
    let (sign, digits) = match text.strip_prefix('+') {
        Some(rest) => (1, rest),
        None => (-1, text.strip_prefix('-')?),
    };
    if digits.len() != 4 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let hours: i16 = digits.get(..2)?.parse().ok()?;
    let minutes: i16 = digits.get(2..)?.parse().ok()?;
    if minutes >= 60 {
        return None;
    }
    Offset::new(sign * (hours * 60 + minutes))
}

#[must_use]
pub fn front_asn(printed: &str) -> Option<&str> {
    Some(printed.trim()).filter(|asn| asn.starts_with("ASN:"))
}

#[must_use]
pub fn front_app(printed: &str) -> Option<String> {
    printed.lines().find_map(|line| {
        line.trim()
            .strip_prefix("bundleID=\"")
            .and_then(|rest| rest.strip_suffix('"'))
            .filter(|app| !app.is_empty())
            .map(str::to_owned)
    })
}

#[must_use]
pub fn volume_settings(printed: &str) -> Option<(u8, bool)> {
    let field = |name: &str| {
        printed
            .trim()
            .split(", ")
            .find_map(|part| part.strip_prefix(name))
    };
    let percent = field("output volume:")?.parse::<u8>().ok()?;
    let muted = match field("output muted:")? {
        "true" => true,
        "false" => false,
        _ => return None,
    };
    Some((percent.min(100), muted))
}

use crate::{time::Micros, wifi::Station};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    Bus,
    Usb,
    Card,
    Link,
    Profiles,
    Audio,
    Microphones,
    Program,
    Wifi,
    Gauges,
}

impl Sheet {
    pub const LISTED: [Self; 5] = [Self::Bus, Self::Usb, Self::Card, Self::Link, Self::Profiles];
    pub const ALL: [Self; 10] = [
        Self::Bus,
        Self::Usb,
        Self::Card,
        Self::Link,
        Self::Profiles,
        Self::Audio,
        Self::Microphones,
        Self::Program,
        Self::Wifi,
        Self::Gauges,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bus => "bus",
            Self::Usb => "usb",
            Self::Card => "card",
            Self::Link => "link",
            Self::Profiles => "profiles",
            Self::Audio => "audio",
            Self::Microphones => "microphones",
            Self::Program => "program",
            Self::Wifi => "wifi",
            Self::Gauges => "gauges",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeSync {
    Unsynced,
    Synced,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WifiReading {
    pub station: Station,
    pub time: TimeSync,
}

impl WifiReading {
    pub const START: Self = Self {
        station: Station::Unset,
        time: TimeSync::Unsynced,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkCounters {
    pub frames: u32,
    pub refused: u32,
    pub departures: u32,
}

impl LinkCounters {
    pub const START: Self = Self {
        frames: 0,
        refused: 0,
        departures: 0,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecPath {
    Running,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MicrophoneReading {
    pub path: Option<CodecPath>,
    pub peaks: [Option<u16>; 2],
}

impl MicrophoneReading {
    pub const START: Self = Self {
        path: None,
        peaks: [None; 2],
    };

    #[must_use]
    pub fn with_peaks(self, peaks: [u16; 2]) -> Self {
        let mut merged = self;
        for (kept, new) in merged.peaks.iter_mut().zip(peaks) {
            *kept = Some(kept.map_or(new, |old| old.max(new)));
        }
        merged
    }

    #[must_use]
    pub const fn without_peaks(self) -> Self {
        Self {
            path: self.path,
            peaks: [None; 2],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeakLevel {
    Unread,
    Silent,
    Below(u8),
}

const DECIBEL_RATIO: f64 = 0.891_250_938_133_745_6;
const DEEPEST: u8 = 90;
const SMALLEST: [u16; DEEPEST as usize] = {
    let mut sizes = [0; DEEPEST as usize];
    let mut bound = 32_768.0;
    let mut below = 0;
    while below < sizes.len() {
        bound *= DECIBEL_RATIO;
        sizes[below] = bound as u16 + 1;
        below += 1;
    }
    sizes
};

impl PeakLevel {
    #[must_use]
    pub const fn of(peak: Option<u16>) -> Self {
        let Some(size) = peak else {
            return Self::Unread;
        };
        if size == 0 {
            return Self::Silent;
        }
        let mut below = 0;
        let mut rest: &[u16] = &SMALLEST;
        while let [smallest, later @ ..] = rest {
            if size >= *smallest {
                return Self::Below(below);
            }
            below += 1;
            rest = later;
        }
        Self::Below(DEEPEST)
    }
}

#[must_use]
pub fn loudest(frames: &[[i16; 2]]) -> Option<[u16; 2]> {
    if frames.is_empty() {
        return None;
    }
    Some(frames.iter().fold([0, 0], |[left, right], [l, r]| {
        [left.max(l.unsigned_abs()), right.max(r.unsigned_abs())]
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramStart {
    pub usb: bool,
    pub guard: bool,
    pub store: bool,
    pub stream: bool,
}

impl ProgramStart {
    pub const STARTED: Self = Self {
        usb: true,
        guard: true,
        store: true,
        stream: true,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramCounters {
    pub reads: u32,
    pub lost: u32,
    pub repairs: u32,
    pub stack_free: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramReading {
    pub start: Option<ProgramStart>,
    pub read_rate: Option<u32>,
    pub lost: u32,
    pub repairs: u32,
    pub panel_starts: u32,
    pub stack_free: Option<u32>,
}

impl ProgramReading {
    pub const UNREAD: Self = Self {
        start: None,
        read_rate: None,
        lost: 0,
        repairs: 0,
        panel_starts: 0,
        stack_free: None,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counted {
    pub at: Micros,
    pub count: u32,
}

#[must_use]
pub fn per_second(earlier: Counted, later: Counted) -> Option<u32> {
    let elapsed = later.at.0.checked_sub(earlier.at.0)?;
    if elapsed == 0 {
        return None;
    }
    let growth = u64::from(later.count.wrapping_sub(earlier.count)) * 1_000_000;
    let rate = growth.saturating_add(elapsed / 2) / elapsed;
    Some(u32::try_from(rate).unwrap_or(u32::MAX))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioCounters {
    pub path: Option<CodecPath>,
    pub sounds: u32,
    pub refused: u32,
    pub dropped: u32,
}

impl AudioCounters {
    pub const START: Self = Self {
        path: None,
        sounds: 0,
        refused: 0,
        dropped: 0,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAnswer {
    Silent,
    Unformatted,
    Ready { size: u64, free: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbCounters {
    pub ready: bool,
    pub taken: u32,
    pub failed: u32,
    pub downs: u32,
    pub midi_dropped: u32,
}

impl UsbCounters {
    pub const UNREAD: Self = Self {
        ready: false,
        taken: 0,
        failed: 0,
        downs: 0,
        midi_dropped: 0,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer<T> {
    Unread,
    Silent,
    Foreign(u8),
    Read(T),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerRegisters {
    pub identity: u8,
    pub status_1: u8,
    pub status_2: u8,
    pub percent: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionAnswer {
    pub identity: u8,
    pub set_up: bool,
    pub sample: Option<[i16; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockAnswer {
    pub stopped: bool,
    pub free_byte: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusAnswers {
    pub power: Answer<PowerRegisters>,
    pub motion: Answer<MotionAnswer>,
    pub clock: Answer<ClockAnswer>,
}

impl BusAnswers {
    pub const UNREAD: Self = Self {
        power: Answer::Unread,
        motion: Answer::Unread,
        clock: Answer::Unread,
    };
}

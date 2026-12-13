use crate::binding::Name;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dial {
    label: Name,
    lowest: i16,
    highest: i16,
    value: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialFault {
    Label,
    Bounds,
    Value,
}

impl Dial {
    pub fn new(label: &[u8], lowest: i16, highest: i16, value: i16) -> Result<Self, DialFault> {
        let text = core::str::from_utf8(label).map_err(|_| DialFault::Label)?;
        let label = Name::new(text).ok_or(DialFault::Label)?;
        if lowest >= highest {
            return Err(DialFault::Bounds);
        }
        if value < lowest || value > highest {
            return Err(DialFault::Value);
        }
        Ok(Self {
            label,
            lowest,
            highest,
            value,
        })
    }

    #[must_use]
    pub const fn label(&self) -> &Name {
        &self.label
    }

    #[must_use]
    pub const fn lowest(self) -> i16 {
        self.lowest
    }

    #[must_use]
    pub const fn highest(self) -> i16 {
        self.highest
    }

    #[must_use]
    pub const fn value(self) -> i16 {
        self.value
    }

    #[must_use]
    pub const fn turned(self, clockwise: bool) -> (Self, bool) {
        let value = if clockwise {
            if self.value < self.highest {
                self.value + 1
            } else {
                self.value
            }
        } else if self.value > self.lowest {
            self.value - 1
        } else {
            self.value
        };
        (Self { value, ..self }, value != self.value)
    }

    #[must_use]
    pub fn with_value(self, value: i16) -> Self {
        let value = value.clamp(self.lowest, self.highest);
        Self { value, ..self }
    }

    #[must_use]
    pub fn share(self) -> u8 {
        let range = i32::from(self.highest) - i32::from(self.lowest);
        let part = i32::from(self.value) - i32::from(self.lowest);
        (part * 100)
            .checked_div(range)
            .and_then(|share| u8::try_from(share.clamp(0, 100)).ok())
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialEvent {
    Turned { clockwise: bool, value: i16 },
    Tapped { value: i16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GaugeLabel {
    bytes: [u8; Self::CAPACITY],
    length: u8,
}

impl GaugeLabel {
    pub const CAPACITY: usize = 8;

    #[must_use]
    pub fn new(label: &[u8]) -> Option<Self> {
        if label.is_empty()
            || label.len() > Self::CAPACITY
            || !label.iter().all(|byte| (b' '..=b'~').contains(byte))
        {
            return None;
        }
        let mut bytes = [0; Self::CAPACITY];
        let mut length = 0;
        for (place, byte) in bytes.iter_mut().zip(label) {
            *place = *byte;
            length += 1;
        }
        Some(Self { bytes, length })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.bytes
            .get(..usize::from(self.length))
            .and_then(|bytes| core::str::from_utf8(bytes).ok())
            .unwrap_or("")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gauge {
    label: GaugeLabel,
    percent: u8,
}

impl Gauge {
    pub const FULL: u8 = 100;

    #[must_use]
    pub fn new(label: &[u8], percent: u8) -> Option<Self> {
        (percent <= Self::FULL).then_some(())?;
        Some(Self {
            label: GaugeLabel::new(label)?,
            percent,
        })
    }

    #[must_use]
    pub const fn label(&self) -> &GaugeLabel {
        &self.label
    }

    #[must_use]
    pub const fn percent(self) -> u8 {
        self.percent
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gauges {
    list: [Gauge; Self::MOST],
    count: u8,
}

impl Gauges {
    pub const MOST: usize = 4;

    #[must_use]
    pub fn new(gauges: &[Gauge]) -> Option<Self> {
        if gauges.len() > Self::MOST {
            return None;
        }
        let first = *gauges.first()?;
        let mut list = [first; Self::MOST];
        let mut count = 0;
        for (place, gauge) in list.iter_mut().zip(gauges) {
            *place = *gauge;
            count += 1;
        }
        Some(Self { list, count })
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Gauge] {
        self.list
            .get(..usize::from(self.count))
            .unwrap_or(&self.list)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostGauges {
    Unset,
    Live(Gauges),
    Left(Gauges),
}

impl HostGauges {
    #[must_use]
    pub const fn given(self, gauges: Gauges) -> Self {
        let _replaced = self;
        Self::Live(gauges)
    }

    #[must_use]
    pub const fn left(self) -> Self {
        match self {
            Self::Live(gauges) | Self::Left(gauges) => Self::Left(gauges),
            Self::Unset => Self::Unset,
        }
    }
}

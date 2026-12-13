use crate::{
    binding::Profile, host::HostGauges, link::Transport, settings::Setting, tools::Tool,
    wifi::Station,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemRow {
    Keys,
    Settings,
    Tools,
    Device,
    Wireless,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportHost {
    Present,
    Absent,
}

impl ReportHost {
    #[must_use]
    pub const fn carried_by(carrier: Option<Transport>) -> Self {
        match carrier {
            Some(_) => Self::Present,
            None => Self::Absent,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Radios {
    pub bluetooth: bool,
    pub wifi: bool,
}

impl Radios {
    pub const NONE: Self = Self {
        bluetooth: false,
        wifi: false,
    };
    pub const BOTH: Self = Self {
        bluetooth: true,
        wifi: true,
    };

    #[must_use]
    pub const fn any(self) -> bool {
        self.bluetooth || self.wifi
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WirelessRow {
    Bluetooth,
    Wifi,
}

impl WirelessRow {
    pub const ALL: [Self; 2] = [Self::Bluetooth, Self::Wifi];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WirelessRows {
    rows: [WirelessRow; WirelessRow::ALL.len()],
    count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Holdings {
    pub gauges: bool,
    pub credentials: bool,
}

impl Holdings {
    #[must_use]
    pub fn of(gauges: HostGauges, station: Station) -> Self {
        Self {
            gauges: gauges != HostGauges::Unset,
            credentials: station != Station::Unset,
        }
    }
}

impl WirelessRows {
    #[must_use]
    pub fn of(radios: Radios, holdings: Holdings) -> Self {
        let listed = WirelessRow::ALL.into_iter().filter(|row| match row {
            WirelessRow::Bluetooth => radios.bluetooth,
            WirelessRow::Wifi => radios.wifi && holdings.credentials,
        });
        let mut rows = WirelessRow::ALL;
        let mut count = 0;
        for (row, listed) in rows.iter_mut().zip(listed) {
            *row = listed;
            count += 1;
        }
        Self { rows, count }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[WirelessRow] {
        self.rows.get(..self.count).unwrap_or(&self.rows)
    }

    #[must_use]
    pub fn position(&self, row: WirelessRow) -> Option<usize> {
        self.as_slice().iter().position(|listed| *listed == row)
    }

    #[must_use]
    pub fn beside(&self, row: WirelessRow, forward: bool) -> Option<WirelessRow> {
        beside(self.as_slice(), row, forward)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BluetoothRow {
    Setting(Setting),
    Pair,
}

impl BluetoothRow {
    pub const ALL: [Self; 2] = [Self::Setting(Setting::RadioHost), Self::Pair];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsRow {
    Display,
    Setting(Setting),
}

impl SettingsRow {
    pub const ALL: [Self; 3] = [
        Self::Display,
        Self::Setting(Setting::Haptics),
        Self::Setting(Setting::Sound),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceRow {
    Battery,
    Diagnostics,
    Audio,
    Microphones,
    Program,
}

impl DeviceRow {
    pub const ALL: [Self; 5] = [
        Self::Battery,
        Self::Diagnostics,
        Self::Audio,
        Self::Microphones,
        Self::Program,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolRow {
    Tool(Tool),
    Timers,
    Gauges,
}

impl ToolRow {
    pub const ALL: [Self; 4] = [
        Self::Tool(Tool::Clock),
        Self::Timers,
        Self::Tool(Tool::Alarm),
        Self::Gauges,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolRows {
    rows: [ToolRow; ToolRow::ALL.len()],
    count: usize,
}

impl ToolRows {
    #[must_use]
    pub fn of(holdings: Holdings) -> Self {
        let listed = ToolRow::ALL
            .into_iter()
            .filter(|row| *row != ToolRow::Gauges || holdings.gauges);
        let mut rows = ToolRow::ALL;
        let mut count = 0;
        for (row, listed) in rows.iter_mut().zip(listed) {
            *row = listed;
            count += 1;
        }
        Self { rows, count }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[ToolRow] {
        self.rows.get(..self.count).unwrap_or(&self.rows)
    }

    #[must_use]
    pub fn position(&self, row: ToolRow) -> Option<usize> {
        self.as_slice().iter().position(|listed| *listed == row)
    }

    #[must_use]
    pub fn beside(&self, row: ToolRow, forward: bool) -> Option<ToolRow> {
        beside(self.as_slice(), row, forward)
    }
}

pub fn beside<T: Copy + PartialEq>(rows: &[T], row: T, forward: bool) -> Option<T> {
    let place = rows.iter().position(|listed| *listed == row)?;
    let next = if forward {
        place.checked_add(1)?
    } else {
        place.checked_sub(1)?
    };
    rows.get(next).copied()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemRows {
    rows: [SystemRow; Self::MOST],
    count: usize,
}

impl SystemRows {
    pub const MOST: usize = 5;

    #[must_use]
    pub fn of(profile: &Profile, radios: Radios, host: ReportHost) -> Self {
        let keys =
            (profile.page_count() > 0 && host == ReportHost::Present).then_some(SystemRow::Keys);
        let wireless = radios.any().then_some(SystemRow::Wireless);
        let listed = keys
            .into_iter()
            .chain([SystemRow::Settings, SystemRow::Tools, SystemRow::Device])
            .chain(wireless);
        let mut rows = [SystemRow::Keys; Self::MOST];
        let mut count = 0;
        for (row, listed) in rows.iter_mut().zip(listed) {
            *row = listed;
            count += 1;
        }
        Self { rows, count }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[SystemRow] {
        self.rows.get(..self.count).unwrap_or(&self.rows)
    }

    #[must_use]
    pub fn position(&self, row: SystemRow) -> Option<usize> {
        self.as_slice().iter().position(|listed| *listed == row)
    }

    #[must_use]
    pub fn beside(&self, row: SystemRow, forward: bool) -> Option<SystemRow> {
        beside(self.as_slice(), row, forward)
    }
}

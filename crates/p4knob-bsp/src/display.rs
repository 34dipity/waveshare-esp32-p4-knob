use device_core::{layout::PANEL, time::Micros};

pub const COPY_LIMIT_US: u64 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    Running,
    Done,
    Stuck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameCopy {
    Idle,
    Running(Micros),
    Stuck,
}

impl FrameCopy {
    pub const fn start(&mut self, at: Micros) {
        *self = Self::Running(at);
    }

    pub const fn look(&mut self, ended: bool, now: Micros) -> Copied {
        match *self {
            Self::Idle => Copied::Done,
            Self::Running(_) | Self::Stuck if ended => {
                *self = Self::Idle;
                Copied::Done
            }
            Self::Running(at) if now.forward_since(at) < COPY_LIMIT_US => Copied::Running,
            Self::Running(_) | Self::Stuck => {
                *self = Self::Stuck;
                Copied::Stuck
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blanking {
    pub back_porch: u16,
    pub pulse: u16,
    pub front_porch: u16,
}

impl Blanking {
    const fn total(self) -> u32 {
        self.back_porch as u32 + self.pulse as u32 + self.front_porch as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    pub side: u16,
    pub lanes: u8,
    pub lane_megabits: u16,
    pub pixel_megahertz: u16,
    pub horizontal: Blanking,
    pub vertical: Blanking,
    pub reference_clock_source: u32,
    pub regulator_channel: u8,
    pub regulator_millivolts: u16,
}

impl Link {
    #[must_use]
    pub const fn line_clocks(self) -> u32 {
        self.side as u32 + self.horizontal.total()
    }

    #[must_use]
    pub const fn frame_lines(self) -> u32 {
        self.side as u32 + self.vertical.total()
    }

    #[must_use]
    pub const fn millihertz(self) -> u32 {
        let clocks_per_frame = self.line_clocks() as u64 * self.frame_lines() as u64;
        (self.pixel_megahertz as u64 * 1_000_000_000 / clocks_per_frame) as u32
    }
}

pub const LINK: Link = Link {
    side: PANEL.diameter,
    lanes: 1,
    lane_megabits: 480,
    pixel_megahertz: 16,
    horizontal: Blanking {
        back_porch: 32,
        pulse: 4,
        front_porch: 32,
    },
    vertical: Blanking {
        back_porch: 12,
        pulse: 4,
        front_porch: 18,
    },
    reference_clock_source: 0,
    regulator_channel: 3,
    regulator_millivolts: 2_500,
};

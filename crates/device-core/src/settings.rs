use crate::{
    input::contact::{Panel, Point},
    record::{self, CHECKSUM_BYTES, HEADER_BYTES, RecordFault},
    sound::Loudness,
    tools::{Alarm, MinuteOfDay},
};

pub const MAGIC: [u8; 4] = *b"P4KS";
pub const FORMAT: u8 = 4;
const BODY_BYTES: usize = 13;
pub const RECORD_BYTES: usize = HEADER_BYTES + BODY_BYTES + CHECKSUM_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Percent(u8);

impl Percent {
    const FULL: u8 = 100;
    const STEP: u8 = 20;

    #[must_use]
    pub const fn new(value: u8) -> Option<Self> {
        if value >= 1 && value <= Self::FULL {
            Some(Self(value))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn value(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haptics {
    Off,
    Light,
    Medium,
    Strong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Off,
    Soft,
    Medium,
    Loud,
}

impl Sound {
    #[must_use]
    pub const fn loudness(self) -> Option<Loudness> {
        match self {
            Self::Off => None,
            Self::Soft => Some(Loudness::Soft),
            Self::Medium => Some(Loudness::Medium),
            Self::Loud => Some(Loudness::Loud),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardLayout {
    Us,
    Jis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    Upright,
    Quarter,
    Half,
    ThreeQuarter,
}

impl Rotation {
    #[must_use]
    pub const fn to_panel(self, content: Point, panel: Panel) -> Point {
        let Point { x, y } = content;
        if x >= panel.diameter || y >= panel.diameter {
            return content;
        }
        let last = panel.diameter - 1;
        match self {
            Self::Upright => content,
            Self::Quarter => Point { x: last - y, y: x },
            Self::Half => Point {
                x: last - x,
                y: last - y,
            },
            Self::ThreeQuarter => Point { x: y, y: last - x },
        }
    }

    #[must_use]
    pub const fn to_content(self, shown: Point, panel: Panel) -> Point {
        self.reverse().to_panel(shown, panel)
    }

    const fn reverse(self) -> Self {
        match self {
            Self::Upright => Self::Upright,
            Self::Quarter => Self::ThreeQuarter,
            Self::Half => Self::Half,
            Self::ThreeQuarter => Self::Quarter,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioHost {
    First,
    Second,
    Third,
}

impl RadioHost {
    pub const ALL: [Self; 3] = [Self::First, Self::Second, Self::Third];

    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::First => 1,
            Self::Second => 2,
            Self::Third => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
    Display,
    Settings,
    Bluetooth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    brightness: Percent,
    dim_after_s: u16,
    sleep_after_s: u16,
    haptics: Haptics,
    layout: KeyboardLayout,
    rotation: Rotation,
    alarm: Alarm,
    sound: Sound,
    radio_host: RadioHost,
}

impl Settings {
    pub const SHORTEST_IDLE_S: u16 = 5;
    pub const DEFAULT: Self = Self {
        brightness: Percent(60),
        dim_after_s: 10,
        sleep_after_s: 60,
        haptics: Haptics::Off,
        layout: KeyboardLayout::Us,
        rotation: Rotation::Upright,
        alarm: Alarm::DEFAULT,
        sound: Sound::Off,
        radio_host: RadioHost::First,
    };

    #[must_use]
    pub const fn new(
        brightness: Percent,
        dim_after_s: u16,
        sleep_after_s: u16,
        haptics: Haptics,
        layout: KeyboardLayout,
        rotation: Rotation,
    ) -> Option<Self> {
        let dims = dim_after_s == 0 || dim_after_s >= Self::SHORTEST_IDLE_S;
        let sleeps = sleep_after_s == 0
            || (sleep_after_s >= Self::SHORTEST_IDLE_S && sleep_after_s > dim_after_s);
        if dims && sleeps {
            Some(Self {
                brightness,
                dim_after_s,
                sleep_after_s,
                haptics,
                layout,
                rotation,
                alarm: Alarm::DEFAULT,
                sound: Sound::Off,
                radio_host: RadioHost::First,
            })
        } else {
            None
        }
    }

    #[must_use]
    pub const fn brightness(self) -> Percent {
        self.brightness
    }

    #[must_use]
    pub const fn dim_after_s(self) -> u16 {
        self.dim_after_s
    }

    #[must_use]
    pub const fn sleep_after_s(self) -> u16 {
        self.sleep_after_s
    }

    #[must_use]
    pub const fn haptics(self) -> Haptics {
        self.haptics
    }

    #[must_use]
    pub const fn layout(self) -> KeyboardLayout {
        self.layout
    }

    #[must_use]
    pub const fn rotation(self) -> Rotation {
        self.rotation
    }

    #[must_use]
    pub const fn alarm(self) -> Alarm {
        self.alarm
    }

    #[must_use]
    pub const fn sound(self) -> Sound {
        self.sound
    }

    #[must_use]
    pub const fn with_sound(self, sound: Sound) -> Self {
        Self { sound, ..self }
    }

    #[must_use]
    pub const fn with_alarm(self, alarm: Alarm) -> Self {
        Self { alarm, ..self }
    }

    #[must_use]
    pub const fn radio_host(self) -> RadioHost {
        self.radio_host
    }

    #[must_use]
    pub const fn with_radio_host(self, radio_host: RadioHost) -> Self {
        Self { radio_host, ..self }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Brightness,
    DimAfter,
    SleepAfter,
    Haptics,
    Sound,
    Rotation,
    RadioHost,
}

impl Setting {
    pub const ALL: [Self; 7] = [
        Self::Brightness,
        Self::DimAfter,
        Self::SleepAfter,
        Self::Haptics,
        Self::Sound,
        Self::Rotation,
        Self::RadioHost,
    ];
    pub const DISPLAY: [Self; 4] = [
        Self::Brightness,
        Self::DimAfter,
        Self::SleepAfter,
        Self::Rotation,
    ];
    pub const BLUETOOTH: [Self; 1] = [Self::RadioHost];
    pub const MOST_CHOICES: u8 = 5;

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Brightness => "brightness",
            Self::DimAfter => "dim_after",
            Self::SleepAfter => "sleep_after",
            Self::Haptics => "haptics",
            Self::Sound => "sound",
            Self::Rotation => "rotation",
            Self::RadioHost => "radio_host",
        }
    }

    #[must_use]
    pub const fn home(self) -> Home {
        match self {
            Self::Brightness | Self::DimAfter | Self::SleepAfter | Self::Rotation => Home::Display,
            Self::Haptics | Self::Sound => Home::Settings,
            Self::RadioHost => Home::Bluetooth,
        }
    }

    #[must_use]
    pub const fn choices(self) -> u8 {
        match self {
            Self::Brightness => Percent::FULL / Percent::STEP,
            Self::DimAfter | Self::SleepAfter => 5,
            Self::Haptics | Self::Sound | Self::Rotation => 4,
            Self::RadioHost => 3,
        }
    }

    #[must_use]
    pub const fn quiet_s(self, choice: u8) -> u16 {
        match (self, choice) {
            (Self::DimAfter, 1) => 10,
            (Self::DimAfter, 2) => 20,
            (Self::DimAfter, 3) => 30,
            (Self::DimAfter, 4..) => 45,
            (Self::SleepAfter, 1) => 60,
            (Self::SleepAfter, 2) => 120,
            (Self::SleepAfter, 3) => 300,
            (Self::SleepAfter, 4..) => 600,
            (Self::DimAfter | Self::SleepAfter, 0)
            | (
                Self::Brightness | Self::Haptics | Self::Sound | Self::Rotation | Self::RadioHost,
                _,
            ) => 0,
        }
    }

    fn nearest(self, value: u16) -> u8 {
        if value == 0 {
            return 0;
        }
        (2..self.choices()).fold(1, |best, choice| {
            if value.abs_diff(self.quiet_s(choice)) <= value.abs_diff(self.quiet_s(best)) {
                choice
            } else {
                best
            }
        })
    }

    #[must_use]
    pub fn chosen(self, settings: Settings) -> u8 {
        match self {
            Self::Brightness => {
                let steps = (settings.brightness.0 + Percent::STEP / 2) / Percent::STEP;
                if steps == 0 { 0 } else { steps - 1 }
            }
            Self::DimAfter => self.nearest(settings.dim_after_s),
            Self::SleepAfter => self.nearest(settings.sleep_after_s),
            Self::Haptics => match settings.haptics {
                Haptics::Off => 0,
                Haptics::Light => 1,
                Haptics::Medium => 2,
                Haptics::Strong => 3,
            },
            Self::Sound => match settings.sound {
                Sound::Off => 0,
                Sound::Soft => 1,
                Sound::Medium => 2,
                Sound::Loud => 3,
            },
            Self::Rotation => match settings.rotation {
                Rotation::Upright => 0,
                Rotation::Quarter => 1,
                Rotation::Half => 2,
                Rotation::ThreeQuarter => 3,
            },
            Self::RadioHost => settings.radio_host.number() - 1,
        }
    }

    #[must_use]
    pub const fn previews(self) -> bool {
        match self {
            Self::Brightness | Self::Haptics | Self::Sound => true,
            Self::DimAfter | Self::SleepAfter | Self::Rotation | Self::RadioHost => false,
        }
    }

    #[must_use]
    pub fn with(self, mut settings: Settings, choice: u8) -> Settings {
        let choice = choice.min(self.choices() - 1);
        match self {
            Self::Brightness => settings.brightness = Percent((choice + 1) * Percent::STEP),
            Self::DimAfter => settings.dim_after_s = self.quiet_s(choice),
            Self::SleepAfter => settings.sleep_after_s = self.quiet_s(choice),
            Self::Haptics => {
                settings.haptics = match choice {
                    0 => Haptics::Off,
                    1 => Haptics::Light,
                    2 => Haptics::Medium,
                    _ => Haptics::Strong,
                };
            }
            Self::Sound => {
                settings.sound = match choice {
                    0 => Sound::Off,
                    1 => Sound::Soft,
                    2 => Sound::Medium,
                    _ => Sound::Loud,
                };
            }
            Self::Rotation => {
                settings.rotation = match choice {
                    0 => Rotation::Upright,
                    1 => Rotation::Quarter,
                    2 => Rotation::Half,
                    _ => Rotation::ThreeQuarter,
                };
            }
            Self::RadioHost => {
                settings.radio_host = match choice {
                    0 => RadioHost::First,
                    1 => RadioHost::Second,
                    _ => RadioHost::Third,
                };
            }
        }
        settings
    }
}

pub fn encode(settings: &Settings, out: &mut [u8]) -> Result<usize, RecordFault> {
    record::write(out, MAGIC, FORMAT, |writer| {
        writer.byte(settings.brightness.value());
        writer.bytes(&settings.dim_after_s.to_le_bytes());
        writer.bytes(&settings.sleep_after_s.to_le_bytes());
        writer.bytes(&[
            match settings.haptics {
                Haptics::Off => 0,
                Haptics::Light => 1,
                Haptics::Medium => 2,
                Haptics::Strong => 3,
            },
            match settings.layout {
                KeyboardLayout::Us => 0,
                KeyboardLayout::Jis => 1,
            },
            match settings.rotation {
                Rotation::Upright => 0,
                Rotation::Quarter => 1,
                Rotation::Half => 2,
                Rotation::ThreeQuarter => 3,
            },
        ]);
        writer.bytes(&settings.alarm.at.value().to_le_bytes());
        writer.byte(u8::from(settings.alarm.armed));
        writer.byte(match settings.sound {
            Sound::Off => 0,
            Sound::Soft => 1,
            Sound::Medium => 2,
            Sound::Loud => 3,
        });
        writer.byte(settings.radio_host.number() - 1);
    })
}

pub fn decode(bytes: &[u8]) -> Result<Settings, RecordFault> {
    let mut reader = record::open(bytes, MAGIC, FORMAT)?;
    let brightness = Percent::new(reader.byte()?).ok_or(RecordFault::Usage)?;
    let dim_after_s = u16::from_le_bytes([reader.byte()?, reader.byte()?]);
    let sleep_after_s = u16::from_le_bytes([reader.byte()?, reader.byte()?]);
    let haptics = match reader.byte()? {
        0 => Haptics::Off,
        1 => Haptics::Light,
        2 => Haptics::Medium,
        3 => Haptics::Strong,
        tag => return Err(RecordFault::Tag(tag)),
    };
    let layout = match reader.byte()? {
        0 => KeyboardLayout::Us,
        1 => KeyboardLayout::Jis,
        tag => return Err(RecordFault::Tag(tag)),
    };
    let rotation = match reader.byte()? {
        0 => Rotation::Upright,
        1 => Rotation::Quarter,
        2 => Rotation::Half,
        3 => Rotation::ThreeQuarter,
        tag => return Err(RecordFault::Tag(tag)),
    };
    let at = MinuteOfDay::new(u16::from_le_bytes([reader.byte()?, reader.byte()?]))
        .ok_or(RecordFault::Usage)?;
    let armed = match reader.byte()? {
        0 => false,
        1 => true,
        tag => return Err(RecordFault::Tag(tag)),
    };
    let sound = match reader.byte()? {
        0 => Sound::Off,
        1 => Sound::Soft,
        2 => Sound::Medium,
        3 => Sound::Loud,
        tag => return Err(RecordFault::Tag(tag)),
    };
    let radio_host = match reader.byte()? {
        0 => RadioHost::First,
        1 => RadioHost::Second,
        2 => RadioHost::Third,
        tag => return Err(RecordFault::Tag(tag)),
    };
    reader.finish()?;
    Settings::new(
        brightness,
        dim_after_s,
        sleep_after_s,
        haptics,
        layout,
        rotation,
    )
    .map(|settings| {
        settings
            .with_alarm(Alarm { at, armed })
            .with_sound(sound)
            .with_radio_host(radio_host)
    })
    .ok_or(RecordFault::Usage)
}

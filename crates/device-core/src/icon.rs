macro_rules! icons {
    ($($name:ident = $code:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon {
            $($name),+
        }

        impl Icon {
            pub const ALL: [Self; [$(Self::$name),+].len()] = [$(Self::$name),+];

            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$name => stringify!($name)),+
                }
            }

            #[must_use]
            pub const fn code(self) -> u8 {
                match self {
                    $(Self::$name => $code),+
                }
            }

            #[must_use]
            pub const fn from_code(code: u8) -> Option<Self> {
                match code {
                    $($code => Some(Self::$name),)+
                    _ => None,
                }
            }
        }
    };
}

icons! {
    Alarm = 37,
    Apps = 27,
    ArrowBack = 1,
    ArrowForward = 29,
    BatteryFull = 2,
    Bedtime = 3,
    Bluetooth = 4,
    Build = 32,
    Check = 5,
    ContentCopy = 6,
    ContentCut = 28,
    ContentPaste = 7,
    DisplaySettings = 36,
    HourglassTop = 33,
    Info = 8,
    Keyboard = 9,
    KeyboardDoubleArrowLeft = 30,
    KeyboardDoubleArrowRight = 31,
    LightMode = 10,
    Lock = 11,
    Mic = 39,
    MicOff = 12,
    PlayPause = 13,
    Redo = 14,
    Schedule = 34,
    ScreenRotation = 15,
    SdCard = 38,
    Settings = 16,
    Speed = 40,
    SwapHoriz = 24,
    SwapVert = 17,
    Tab = 25,
    Target = 35,
    Timer = 18,
    Undo = 19,
    Usb = 20,
    Vibration = 21,
    VolumeUp = 22,
    Wifi = 23,
    ZoomIn = 26,
}

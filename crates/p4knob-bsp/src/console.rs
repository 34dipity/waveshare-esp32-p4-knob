use core::fmt;

pub use device_core::console::{LINE_CAPACITY, LineBuffer, LineFault};

pub const NETWORK_CAPACITY: usize = 32;
pub const SHORTEST_PASSWORD: usize = 8;
pub const PASSWORD_CAPACITY: usize = 64;

pub const HELP: &str = "commands: info, timer, restart, i2c probe, usb status, display probe, card info, audio clock, ota slots, radio init, wifi scan, wifi join NETWORK<TAB>PASSWORD, sntp sync, mqtt URL, bt scan, ble hid, bt hid";

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Secret<'a>(&'a str);

impl<'a> Secret<'a> {
    #[must_use]
    pub const fn reveal(self) -> &'a str {
        self.0
    }
}

impl fmt::Debug for Secret<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(..)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command<'a> {
    Empty,
    Info,
    Timer,
    Restart,
    BusProbe,
    UsbStatus,
    DisplayProbe,
    CardInfo,
    AudioClock,
    OtaSlots,
    RadioInit,
    WifiScan,
    WifiJoin {
        network: &'a str,
        password: Secret<'a>,
    },
    SntpSync,
    Broker(Secret<'a>),
    BluetoothScan,
    LowEnergyHid,
    ClassicHid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandFault {
    Unknown,
    Network,
    Password,
    Broker,
}

impl<'a> Command<'a> {
    pub fn parse(line: &'a str) -> Result<Self, CommandFault> {
        let line = line.trim_start();
        if let Some(arguments) = line.strip_prefix("wifi join ") {
            let (network, password) = arguments.split_once('\t').unwrap_or((arguments, ""));
            if network.is_empty() || network.len() > NETWORK_CAPACITY {
                return Err(CommandFault::Network);
            }
            if !password.is_empty()
                && !(SHORTEST_PASSWORD..=PASSWORD_CAPACITY).contains(&password.len())
            {
                return Err(CommandFault::Password);
            }
            return Ok(Self::WifiJoin {
                network,
                password: Secret(password),
            });
        }
        if let Some(address) = line.strip_prefix("mqtt ") {
            let address = address.trim();
            return if address.is_empty() {
                Err(CommandFault::Broker)
            } else {
                Ok(Self::Broker(Secret(address)))
            };
        }
        match line.trim_end() {
            "" => Ok(Self::Empty),
            "info" => Ok(Self::Info),
            "timer" => Ok(Self::Timer),
            "restart" => Ok(Self::Restart),
            "i2c probe" => Ok(Self::BusProbe),
            "usb status" => Ok(Self::UsbStatus),
            "display probe" => Ok(Self::DisplayProbe),
            "card info" => Ok(Self::CardInfo),
            "audio clock" => Ok(Self::AudioClock),
            "ota slots" => Ok(Self::OtaSlots),
            "radio init" => Ok(Self::RadioInit),
            "wifi scan" => Ok(Self::WifiScan),
            "sntp sync" => Ok(Self::SntpSync),
            "bt scan" => Ok(Self::BluetoothScan),
            "ble hid" => Ok(Self::LowEnergyHid),
            "bt hid" => Ok(Self::ClassicHid),
            _ => Err(CommandFault::Unknown),
        }
    }
}

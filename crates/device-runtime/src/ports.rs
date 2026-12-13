use core::future::Future;
use device_core::{
    broker::Revealed,
    console::Reply,
    diagnostics::{CardAnswer, ProgramCounters, ProgramStart, UsbCounters},
    hid::Report,
    input::{keys::KeySample, knob::KnobSample},
    mqtt::Status,
    settings::{RECORD_BYTES, RadioHost},
    time::Micros,
    update::Revision,
};

pub trait Timebase {
    fn now(&self) -> Micros;

    fn wait_until(&self, at: Micros) -> impl Future<Output = ()>;
}

pub trait KnobIo {
    fn next(&mut self) -> impl Future<Output = KnobSample>;
}

pub trait KeysIo {
    fn next(&mut self) -> impl Future<Output = KeySample>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControllerFault;

pub trait ControllerIo {
    fn reset(&mut self, asserted: bool) -> Result<(), ControllerFault>;

    fn write(&mut self, bytes: &[u8]) -> Result<(), ControllerFault>;

    fn read(&mut self, bytes: &mut [u8]) -> Result<(), ControllerFault>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockFault;

pub trait ClockIo {
    fn write(&mut self, bytes: &[u8]) -> Result<(), ClockFault>;

    fn read(&mut self, bytes: &mut [u8]) -> Result<(), ClockFault>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerFault;

pub trait PowerIo {
    fn read(&mut self, register: u8) -> Result<u8, PowerFault>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionFault;

pub trait MotionIo {
    fn write(&mut self, bytes: [u8; 2]) -> Result<(), MotionFault>;

    fn read(&mut self, register: u8, bytes: &mut [u8]) -> Result<(), MotionFault>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackFault;

pub trait PlaybackIo {
    fn write(&mut self, register: u8, value: u8) -> Result<(), PlaybackFault>;

    fn read(&mut self, register: u8) -> Result<u8, PlaybackFault>;

    fn amplify(&mut self, on: bool);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureFault;

pub trait CaptureIo {
    fn write(&mut self, register: u8, value: u8) -> Result<(), CaptureFault>;

    fn read(&mut self, register: u8) -> Result<u8, CaptureFault>;
}

pub trait AudioIo {
    fn play(&mut self, samples: &[i16]) -> usize;

    fn listen(&mut self, frames: &mut [[i16; 2]]) -> usize;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelFault;

pub trait PanelIo {
    fn reset(&mut self, asserted: bool) -> Result<(), PanelFault>;

    fn write(&mut self, opcode: u8, parameters: &[u8]) -> Result<(), PanelFault>;

    fn read(&mut self, opcode: u8, bytes: &mut [u8]) -> Result<(), PanelFault>;

    fn stream(&mut self) -> Result<(), PanelFault>;

    fn frame(&mut self) -> &mut [u8];

    fn present(&mut self) -> impl Future<Output = Result<(), PanelFault>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    Coast,
    Spin,
    Brake,
}

pub trait MotorIo {
    fn drive(&mut self, drive: Drive);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreFault;

pub trait SettingsStore {
    fn load(&mut self, record: &mut [u8; RECORD_BYTES]) -> Result<(), StoreFault>;

    fn save(&mut self, record: &[u8; RECORD_BYTES]) -> Result<(), StoreFault>;
}

pub trait ProfileStore {
    fn load(&mut self, slot: u8, record: &mut [u8]) -> Result<usize, StoreFault>;

    fn save(&mut self, slot: u8, record: &[u8]) -> Result<(), StoreFault>;
}

pub trait ConsoleIo {
    fn read(&mut self, buffer: &mut [u8]) -> impl Future<Output = usize>;

    fn reply(&mut self, reply: &Reply);
}

pub trait CredentialsStore {
    fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault>;

    fn keep(&self, record: &[u8]) -> Result<(), StoreFault>;

    fn forget(&self) -> Result<(), StoreFault>;
}

impl<T: CredentialsStore> CredentialsStore for &T {
    fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault> {
        (**self).load(record)
    }

    fn keep(&self, record: &[u8]) -> Result<(), StoreFault> {
        (**self).keep(record)
    }

    fn forget(&self) -> Result<(), StoreFault> {
        (**self).forget()
    }
}

pub trait BrokerStore {
    fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault>;

    fn keep(&self, record: &[u8]) -> Result<(), StoreFault>;

    fn forget(&self) -> Result<(), StoreFault>;
}

impl<T: BrokerStore> BrokerStore for &T {
    fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault> {
        (**self).load(record)
    }

    fn keep(&self, record: &[u8]) -> Result<(), StoreFault> {
        (**self).keep(record)
    }

    fn forget(&self) -> Result<(), StoreFault> {
        (**self).forget()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerChange {
    Connected,
    Disconnected,
    Assistant(Status),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    AtMostOnce,
    AtLeastOnce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Publish<'a> {
    pub topic: &'a str,
    pub payload: &'a [u8],
    pub delivery: Delivery,
    pub retain: bool,
}

pub struct Connection<'a> {
    pub broker: Revealed<'a>,
    pub client: &'a str,
    pub will: &'a str,
    pub status: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokerFault;

pub trait BrokerIo {
    fn chip(&self) -> [u8; 6];

    fn start(&mut self, connection: &Connection<'_>);

    fn stop(&mut self);

    fn publish(&mut self, message: &Publish<'_>) -> Result<(), BrokerFault>;

    fn changed(&mut self) -> impl Future<Output = BrokerChange>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiChange {
    Joined,
    Failed,
    Lost,
}

pub trait WifiIo {
    fn present(&self) -> bool;

    fn join(&mut self, ssid: &[u8], passphrase: Option<&[u8]>);

    fn leave(&mut self);

    fn changed(&mut self) -> impl Future<Output = WifiChange>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeFault;

pub trait NetworkTime {
    fn synchronize(&mut self) -> impl Future<Output = Result<u64, TimeFault>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateFault;

pub trait UpdateIo {
    fn revision(&self) -> Revision;
    fn begin(&mut self, length: u32) -> impl Future<Output = Result<(), UpdateFault>>;
    fn write(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(), UpdateFault>>;
    fn verify(&mut self) -> impl Future<Output = Result<(), UpdateFault>>;
    fn activate(&mut self) -> impl Future<Output = Result<(), UpdateFault>>;
    fn abandon(&mut self) -> impl Future<Output = ()>;
    fn boot(&mut self) -> impl Future<Output = ()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkLost;

pub trait ByteLink {
    fn current(&self) -> bool;

    fn read(&mut self, buffer: &mut [u8]) -> impl Future<Output = Result<usize, LinkLost>>;

    fn write(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(), LinkLost>>;
}

pub trait HidIo {
    fn changed(&mut self) -> impl Future<Output = bool>;

    fn send(&mut self, report: Report) -> impl Future<Output = Result<(), LinkLost>>;
}

pub trait BluetoothIo {
    fn present(&self) -> bool;

    fn choose(&mut self, host: RadioHost);

    fn pair(&mut self);
}

pub trait UsbWatch {
    fn counters(&mut self) -> UsbCounters;
}

pub trait ProgramIo {
    fn start(&self) -> ProgramStart;

    fn counters(&mut self) -> ProgramCounters;
}

pub trait CardIo {
    fn request(&mut self);
    fn answer(&mut self) -> Option<CardAnswer>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiRefused;

pub trait MidiIo {
    fn send(&mut self, packets: &[[u8; 4]]) -> Result<(), MidiRefused>;
}

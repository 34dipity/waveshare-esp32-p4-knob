use core::cell::Cell;
use device_core::{
    app::{Event, Light, View},
    diagnostics::{
        AudioCounters, BusAnswers, CardAnswer, CodecPath, LinkCounters, MicrophoneReading,
        ProgramReading, UsbCounters, WifiReading,
    },
    hid::Report,
    host::{DialEvent, HostGauges},
    link::{Generation, Transport},
    mqtt::{ClientPhase, EventType},
    power::Battery,
    settings::{Haptics, RadioHost, Settings, Sound},
    shift::Shift,
    sound::Loudness,
    system::Radios,
    time::Micros,
};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel::Channel, signal::Signal};
use pcf85063::Kept;

pub const EVENTS: usize = 16;
pub const ASKS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostAsk {
    Action(u16),
    Dial(DialEvent),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outgoing {
    pub link_changes: Generation,
    pub report: Report,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scene {
    pub view: View,
    pub settings: Settings,
    pub slot: u8,
    pub volume: Option<u8>,
    pub light: Light,
    pub battery: Battery,
    pub shift: Shift,
    pub bus: BusAnswers,
    pub usb: UsbCounters,
    pub card: Option<CardAnswer>,
    pub link: LinkCounters,
    pub audio: AudioCounters,
    pub microphones: MicrophoneReading,
    pub program: ProgramReading,
    pub wifi: WifiReading,
    pub broker: ClientPhase,
    pub gauges: HostGauges,
    pub radios: Radios,
    pub carrier: Option<Transport>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusReport {
    pub battery: Battery,
    pub answers: BusAnswers,
}

pub struct System {
    pub events: Channel<NoopRawMutex, Event, EVENTS>,
    pub outbox: Channel<NoopRawMutex, Outgoing, 1>,
    pub scene: Signal<NoopRawMutex, Scene>,
    pub haptic: Signal<NoopRawMutex, Haptics>,
    pub reports: Signal<NoopRawMutex, BusReport>,
    pub clock_writes: Signal<NoopRawMutex, (Kept, Micros)>,
    pub signal: Signal<NoopRawMutex, ()>,
    pub sound_signal: Signal<NoopRawMutex, ()>,
    pub sound_tick: Signal<NoopRawMutex, Loudness>,
    pub sounds: Signal<NoopRawMutex, Sound>,
    pub path_asks: Signal<NoopRawMutex, bool>,
    pub path_answers: Signal<NoopRawMutex, CodecPath>,
    pub input_asks: Signal<NoopRawMutex, bool>,
    pub input_answers: Signal<NoopRawMutex, CodecPath>,
    pub listening: Signal<NoopRawMutex, bool>,
    pub active: Cell<u8>,
    pub carrier: Cell<Option<Transport>>,
    pub selections: Signal<NoopRawMutex, u8>,
    pub volumes: Signal<NoopRawMutex, u8>,
    pub asks: Channel<NoopRawMutex, HostAsk, ASKS>,
    pub dial_closed: Signal<NoopRawMutex, ()>,
    pub gauges: Cell<HostGauges>,
    pub link: Cell<LinkCounters>,
    pub audio: Cell<AudioCounters>,
    pub microphones: Cell<MicrophoneReading>,
    pub panel_starts: Cell<u32>,
    pub radio_hosts: Signal<NoopRawMutex, RadioHost>,
    pub pairings: Signal<NoopRawMutex, ()>,
    pub credentials: Signal<NoopRawMutex, ()>,
    pub wifi: Cell<WifiReading>,
    pub online: Signal<NoopRawMutex, bool>,
    pub brokers: Signal<NoopRawMutex, ()>,
    pub assistant: Channel<NoopRawMutex, EventType, ASKS>,
    pub broker: Cell<ClientPhase>,
}

impl Default for System {
    fn default() -> Self {
        Self::new()
    }
}

impl System {
    pub const fn new() -> Self {
        Self {
            events: Channel::new(),
            outbox: Channel::new(),
            scene: Signal::new(),
            haptic: Signal::new(),
            signal: Signal::new(),
            sound_signal: Signal::new(),
            sound_tick: Signal::new(),
            sounds: Signal::new(),
            path_asks: Signal::new(),
            path_answers: Signal::new(),
            input_asks: Signal::new(),
            input_answers: Signal::new(),
            listening: Signal::new(),
            clock_writes: Signal::new(),
            reports: Signal::new(),
            active: Cell::new(0),
            carrier: Cell::new(None),
            selections: Signal::new(),
            volumes: Signal::new(),
            asks: Channel::new(),
            dial_closed: Signal::new(),
            gauges: Cell::new(HostGauges::Unset),
            link: Cell::new(LinkCounters::START),
            audio: Cell::new(AudioCounters::START),
            microphones: Cell::new(MicrophoneReading::START),
            panel_starts: Cell::new(0),
            radio_hosts: Signal::new(),
            pairings: Signal::new(),
            credentials: Signal::new(),
            wifi: Cell::new(WifiReading::START),
            online: Signal::new(),
            brokers: Signal::new(),
            assistant: Channel::new(),
            broker: Cell::new(ClientPhase::Unset),
        }
    }
}

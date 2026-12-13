use crate::ports::{
    AudioIo, BluetoothIo, BrokerIo, BrokerStore, ByteLink, CaptureIo, CardIo, ClockIo, ConsoleIo,
    ControllerIo, CredentialsStore, HidIo, KeysIo, KnobIo, MidiIo, MotionIo, MotorIo, NetworkTime,
    PanelIo, PlaybackIo, PowerIo, ProfileStore, ProgramIo, SettingsStore, Timebase, UpdateIo,
    UsbWatch, WifiIo,
};

pub trait Ports {
    type Time: Timebase;
    type Knob: KnobIo;
    type Keys: KeysIo;
    type Bus: ControllerIo + ClockIo + PowerIo + MotionIo + PlaybackIo + CaptureIo;
    type Panel: PanelIo;
    type Motor: MotorIo;
    type Audio: AudioIo;
    type Store: SettingsStore;
    type Hid: HidIo;
    type Midi: MidiIo;
    type Usb: UsbWatch;
    type Card: CardIo;
    type Profiles: ProfileStore;
    type Credentials: CredentialsStore;
    type Brokers: BrokerStore;
    type Update: UpdateIo;
    type Serial: ByteLink;
    type Program: ProgramIo;
    type Radio: HidIo + BluetoothIo;
    type Wifi: WifiIo;
    type NetworkTime: NetworkTime;
    type Console: ConsoleIo;
    type Broker: BrokerIo;
}

pub struct Board<P: Ports> {
    pub time: P::Time,
    pub knob: P::Knob,
    pub keys: P::Keys,
    pub bus: P::Bus,
    pub panel: P::Panel,
    pub motor: P::Motor,
    pub audio: P::Audio,
    pub store: P::Store,
    pub hid: P::Hid,
    pub midi: P::Midi,
    pub usb: P::Usb,
    pub card: P::Card,
    pub profiles: P::Profiles,
    pub credentials: P::Credentials,
    pub brokers: P::Brokers,
    pub update: P::Update,
    pub serial: P::Serial,
    pub program: P::Program,
    pub radio: P::Radio,
    pub wifi: P::Wifi,
    pub network_time: P::NetworkTime,
    pub console: P::Console,
    pub broker: P::Broker,
}

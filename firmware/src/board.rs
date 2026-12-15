use crate::{
    audio::{self, Stream},
    broker::EspBroker,
    bus::Bus,
    card::SdCard,
    console::StdioConsole,
    ffi::{ble, extconn::RadioLink, guard::Guard, usb::UsbDevice},
    link::{UsbLink, UsbMidi, UsbWatcher},
    motor::Motor,
    network_time::SntpTime,
    output::output,
    panel::Panel,
    program::Program,
    radio::{self, RadioHid},
    sampler::{Keys, Knob, Sampler, Switches},
    serial::SerialLink,
    store::{NvsBroker, NvsCredentials, NvsProfiles, NvsStore},
    time::SystemTime,
    update::OtaSlots,
    wifi::{RadioParts, RadioWifi},
};
use device_core::diagnostics::ProgramStart;
use device_runtime::board::{Board, Ports};
use esp_idf_svc::{
    eventloop::EspSystemEventLoop,
    hal::{
        gpio::{PinDriver, Pull},
        i2c::{I2cConfig, I2cDriver},
        i2s::I2sDriver,
        peripherals::Peripherals,
        units::Hertz,
    },
    nvs::EspDefaultNvsPartition,
    sys::EspError,
};
use p4knob_bsp::{
    bus,
    pins::{
        AMPLIFIER_ENABLE, AUDIO_BIT_CLOCK, AUDIO_DATA_IN, AUDIO_DATA_OUT, AUDIO_MASTER_CLOCK,
        AUDIO_WORD_SELECT, BOOT_KEY, BUS_CLOCK, BUS_DATA, CARD_CLOCK, CARD_COMMAND, CARD_DATA,
        CONSOLE_RECEIVE, CONTROLLER_RESET, KNOB_CLOCKWISE, KNOB_COUNTERCLOCKWISE, MOTOR_INPUTS,
        PANEL_RESET, POWER_KEY, RADIO_BOOT_STRAP, RADIO_ENABLE,
    },
    wire,
};

#[derive(Debug, Clone, Copy)]
pub struct Onboard;

impl Ports for Onboard {
    type Time = SystemTime;
    type Knob = Knob;
    type Keys = Keys;
    type Bus = Bus;
    type Panel = Panel;
    type Motor = Motor;
    type Audio = Stream;
    type Store = NvsStore;
    type Hid = UsbLink;
    type Midi = UsbMidi;
    type Usb = UsbWatcher;
    type Card = SdCard;
    type Profiles = NvsProfiles;
    type Credentials = NvsCredentials;
    type Brokers = NvsBroker;
    type Update = OtaSlots;
    type Serial = SerialLink;
    type Program = Program;
    type Radio = RadioHid;
    type Wifi = RadioWifi;
    type NetworkTime = SntpTime;
    type Console = StdioConsole;
    type Broker = EspBroker;
}

pub struct Started {
    pub board: Board<Onboard>,
    pub sampler: Sampler,
    pub boot_key_high: bool,
    pub power_key_high: bool,
    pub usb_started: bool,
    pub guard_started: bool,
    pub store_opened: bool,
    pub stream_started: bool,
}

pub fn start(peripherals: Peripherals) -> Result<Started, EspError> {
    let pins = peripherals.pins;
    let boot_key = PinDriver::input(wire!(pins.gpio35, BOOT_KEY), Pull::Up)?;
    let power_key = PinDriver::input(wire!(pins.gpio2, POWER_KEY), Pull::Up)?;
    let boot_key_high = boot_key.is_high();
    let power_key_high = power_key.is_high();
    let guard = Guard::start()
        .inspect_err(|error| {
            log::warn!("timer guard failed to start, so the motor stays silent: {error}")
        })
        .ok();
    let guard_started = guard.is_some();
    let motor = Motor::new(
        [
            output(wire!(pins.gpio22, MOTOR_INPUTS[0]), MOTOR_INPUTS[0])?,
            output(wire!(pins.gpio23, MOTOR_INPUTS[1]), MOTOR_INPUTS[1])?,
        ],
        guard,
    );
    let amplifier = output(wire!(pins.gpio53, AMPLIFIER_ENABLE), AMPLIFIER_ENABLE)?;
    RadioLink::bind(
        wire!(pins.gpio54, RADIO_ENABLE),
        wire!(pins.gpio6, RADIO_BOOT_STRAP),
    )?;
    let stream = Stream::start(I2sDriver::new_std_bidir(
        peripherals.i2s1,
        &audio::format(),
        wire!(pins.gpio12, AUDIO_BIT_CLOCK),
        wire!(pins.gpio11, AUDIO_DATA_IN),
        wire!(pins.gpio9, AUDIO_DATA_OUT),
        Some(wire!(pins.gpio13, AUDIO_MASTER_CLOCK)),
        wire!(pins.gpio10, AUDIO_WORD_SELECT),
    ));
    let stream_started = stream.started();
    let i2c = I2cDriver::new(
        peripherals.i2c1,
        wire!(pins.gpio7, BUS_DATA),
        wire!(pins.gpio8, BUS_CLOCK),
        &I2cConfig::new().baudrate(Hertz(bus::HERTZ)),
    )?;
    let bus = Bus::new(
        i2c,
        output(wire!(pins.gpio27, CONTROLLER_RESET), CONTROLLER_RESET)?,
        amplifier,
        stream_started,
    );
    let panel = Panel::start(
        peripherals.ldo3,
        peripherals.dsi,
        output(wire!(pins.gpio29, PANEL_RESET), PANEL_RESET)?,
    )?;
    let usb = UsbDevice::start()
        .inspect_err(|error| log::warn!("usb failed to start: {error}"))
        .ok();
    let usb_started = usb.is_some();
    let partition = EspDefaultNvsPartition::take()
        .inspect_err(|error| log::warn!("storage partition failed to open: {error}"))
        .ok();
    let store = NvsStore::open(partition.clone());
    let credentials = NvsCredentials::open(partition.clone());
    let brokers = NvsBroker::open(partition.clone());
    let events = EspSystemEventLoop::take()
        .inspect_err(|error| {
            log::warn!("system event loop failed to start, so the device joins no network: {error}")
        })
        .ok();
    let (wifi_modem, bluetooth_modem) = peripherals.modem.split();
    let radio = RadioHid::start(partition.clone().map(|storage| radio::RadioParts {
        modem: bluetooth_modem,
        storage,
    }));
    let wifi = RadioWifi::start(events.map(|events| RadioParts {
        modem: wifi_modem,
        events,
    }));
    let profiles = NvsProfiles::open(partition);
    let store_opened = store.opened();
    let sampler = Sampler::start(Switches {
        clockwise: PinDriver::input(wire!(pins.gpio20, KNOB_CLOCKWISE), Pull::Up)?,
        counterclockwise: PinDriver::input(wire!(pins.gpio21, KNOB_COUNTERCLOCKWISE), Pull::Up)?,
        boot_key,
        power_key,
    })?;
    Ok(Started {
        board: Board {
            time: SystemTime,
            knob: Knob,
            keys: Keys,
            bus,
            panel,
            motor,
            audio: stream,
            store,
            hid: UsbLink::new(usb),
            midi: UsbMidi::new(usb),
            usb: UsbWatcher::new(usb),
            card: SdCard::new(
                wire!(pins.gpio43, CARD_CLOCK).into(),
                wire!(pins.gpio44, CARD_COMMAND).into(),
                [
                    wire!(pins.gpio39, CARD_DATA[0]).into(),
                    wire!(pins.gpio40, CARD_DATA[1]).into(),
                    wire!(pins.gpio41, CARD_DATA[2]).into(),
                    wire!(pins.gpio42, CARD_DATA[3]).into(),
                ],
            ),
            profiles,
            credentials,
            brokers,
            update: OtaSlots::start(usb),
            serial: SerialLink::new(usb),
            program: Program::new(ProgramStart {
                usb: usb_started,
                guard: guard_started,
                store: store_opened,
                stream: stream_started,
            }),
            radio,
            wifi,
            network_time: SntpTime::new(),
            console: StdioConsole::start(peripherals.uart0, wire!(pins.gpio38, CONSOLE_RECEIVE)),
            broker: EspBroker::start(ble::chip_address().unwrap_or_else(|error| {
                log::warn!(
                    "the fuses hold no base address, so the knob names its node from zeros: {error}"
                );
                [0; 6]
            })),
        },
        sampler,
        boot_key_high,
        power_key_high,
        usb_started,
        guard_started,
        store_opened,
        stream_started,
    })
}

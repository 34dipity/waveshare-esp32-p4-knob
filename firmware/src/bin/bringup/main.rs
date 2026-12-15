mod onboard;
mod services;
mod wireless;

use device_core::hid::{ConsumerReport, ConsumerUsage, Report, ReportId};
use embassy_time::Timer;
use esp_idf_svc::{
    eventloop::EspSystemEventLoop,
    hal::{
        delay::BLOCK,
        gpio::{Input, PinDriver, Pull},
        i2c::{I2cConfig, I2cDriver},
        i2s::I2sDriver,
        peripherals::Peripherals,
        reset,
        task::block_on,
        units::Hertz,
    },
    nvs::EspDefaultNvsPartition,
    sys::EspError,
};
use onboard::{AudioStream, CardParts, DisplayParts, Onboard, audio_format};
use p4knob_bsp::{
    bus,
    console::{Command, HELP, LineBuffer},
    display::LINK,
    pins::{
        AUDIO_BIT_CLOCK, AUDIO_DATA_OUT, AUDIO_MASTER_CLOCK, AUDIO_WORD_SELECT, BOOT_KEY,
        BOOT_KEY_PRESSED, BUS_CLOCK, BUS_DATA, CARD_CLOCK, CARD_COMMAND, CARD_DATA,
        CONSOLE_RECEIVE, PANEL_RESET, RADIO_BOOT_STRAP, RADIO_ENABLE,
    },
    wire,
};
use p4knob_firmware::{
    console::StdioConsole,
    ffi::{chip::ChipReport, extconn::RadioLink, usb::UsbDevice},
    output::output,
    time,
};
use services::Services;
use std::{io::Write, thread, time::Duration};
use wireless::Wireless;

const TIMER_MILLISECONDS: u64 = 100;
const FIRST_BUS_ADDRESS: u8 = 0x08;
const LAST_BUS_ADDRESS: u8 = 0x77;
const POLL: Duration = Duration::from_millis(20);
const VOLUME_STEP: [Report; 2] = [
    Report::Consumer(ConsumerReport::pressed(ConsumerUsage::VOLUME_INCREMENT)),
    Report::released(ReportId::Consumer),
];

const _: () = assert!(LINK.regulator_channel == 3);

struct Bench<A> {
    bus: I2cDriver<'static>,
    receiver: StdioConsole,
    boot_key: PinDriver<'static, Input>,
    boot_key_closed: bool,
    usb: Option<UsbDevice>,
    onboard: Onboard<A>,
    services: Services,
    wireless: Wireless,
}

fn start() -> Result<Bench<impl AudioStream>, EspError> {
    let peripherals = Peripherals::take()?;
    let pins = peripherals.pins;
    let receiver = StdioConsole::start(peripherals.uart0, wire!(pins.gpio38, CONSOLE_RECEIVE));
    println!("bringup source={}", p4knob_firmware::source());
    RadioLink::bind(
        wire!(pins.gpio54, RADIO_ENABLE),
        wire!(pins.gpio6, RADIO_BOOT_STRAP),
    )?;
    let bus = I2cDriver::new(
        peripherals.i2c1,
        wire!(pins.gpio7, BUS_DATA),
        wire!(pins.gpio8, BUS_CLOCK),
        &I2cConfig::new().baudrate(Hertz(bus::HERTZ)),
    )?;
    let usb = match UsbDevice::start() {
        Ok(usb) => Some(usb),
        Err(error) => {
            println!("usb failed to start: {error}");
            None
        }
    };
    Ok(Bench {
        bus,
        receiver,
        boot_key: PinDriver::input(wire!(pins.gpio35, BOOT_KEY), Pull::Up)?,
        boot_key_closed: false,
        usb,
        onboard: Onboard::new(
            DisplayParts {
                regulator: peripherals.ldo3,
                link: peripherals.dsi,
                reset: output(wire!(pins.gpio29, PANEL_RESET), PANEL_RESET)?,
            },
            CardParts {
                _regulator: peripherals.ldo4,
                _slot: peripherals.sdmmc0,
                _clock: wire!(pins.gpio43, CARD_CLOCK).into(),
                _command: wire!(pins.gpio44, CARD_COMMAND).into(),
                _data: [
                    wire!(pins.gpio39, CARD_DATA[0]).into(),
                    wire!(pins.gpio40, CARD_DATA[1]).into(),
                    wire!(pins.gpio41, CARD_DATA[2]).into(),
                    wire!(pins.gpio42, CARD_DATA[3]).into(),
                ],
            },
            move || {
                I2sDriver::new_std_tx(
                    peripherals.i2s0,
                    &audio_format(),
                    wire!(pins.gpio12, AUDIO_BIT_CLOCK),
                    wire!(pins.gpio9, AUDIO_DATA_OUT),
                    Some(wire!(pins.gpio13, AUDIO_MASTER_CLOCK)),
                    wire!(pins.gpio10, AUDIO_WORD_SELECT),
                )
            },
        ),
        services: Services::new(),
        wireless: Wireless::new(
            peripherals.modem,
            EspSystemEventLoop::take()?,
            EspDefaultNvsPartition::take()?,
        ),
    })
}

impl<A: AudioStream> Bench<A> {
    fn info() {
        let report = ChipReport::read();
        println!(
            "chip cores={} revision={} free_heap_bytes={}",
            report.cores, report.revision, report.free_heap_bytes
        );
    }

    fn timer() {
        let started = time::now();
        block_on(Timer::after_millis(TIMER_MILLISECONDS));
        println!("timer fired after {} ms", time::since(started).as_millis());
    }

    fn probe(&mut self) {
        for address in FIRST_BUS_ADDRESS..=LAST_BUS_ADDRESS {
            if self.bus.write(address, &[], BLOCK).is_ok() {
                let name = bus::DEVICES
                    .iter()
                    .find(|device| device.address.value() == address)
                    .map_or("unlisted", |device| device.name);
                println!("i2c device at {address:#04x}: {name}");
            }
        }
        println!("i2c probe finished");
    }

    fn usb_status(&self) {
        match &self.usb {
            Some(usb) => println!("usb mounted={}", usb.mounted()),
            None => println!("usb unavailable"),
        }
    }

    fn poll_boot_key(&mut self) {
        let closed = BOOT_KEY_PRESSED.matches(self.boot_key.is_high());
        if closed && !self.boot_key_closed {
            let queued = self.usb.as_ref().is_some_and(|usb| {
                let downs = usb.counts().downs;
                VOLUME_STEP.iter().all(|report| usb.report(*report, downs))
            });
            println!(
                "boot key closed, usb report queued={queued}, radio report={:?}",
                self.wireless.send(&VOLUME_STEP)
            );
        }
        self.boot_key_closed = closed;
    }

    fn run(&mut self, command: Command<'_>) -> Result<(), EspError> {
        match command {
            Command::Empty => Ok(()),
            Command::Info => {
                Self::info();
                Ok(())
            }
            Command::Timer => {
                Self::timer();
                Ok(())
            }
            Command::Restart => reset::restart(),
            Command::BusProbe => {
                self.probe();
                Ok(())
            }
            Command::UsbStatus => {
                self.usb_status();
                Ok(())
            }
            Command::DisplayProbe => self.onboard.display(),
            Command::CardInfo => self.onboard.card(),
            Command::AudioClock => self.onboard.audio(),
            Command::OtaSlots => Services::slots(),
            Command::RadioInit => self.wireless.radio(),
            Command::WifiScan => self.wireless.scan(),
            Command::WifiJoin { network, password } => {
                self.wireless.join(network, password.reveal())
            }
            Command::SntpSync => self.services.time(),
            Command::Broker(address) => self.services.broker(address.reveal()),
            Command::BluetoothScan => self.wireless.bluetooth_scan(),
            Command::LowEnergyHid => self.wireless.low_energy_hid(),
            Command::ClassicHid => self.wireless.classic_hid(),
        }
    }
}

fn console(bench: &mut Bench<impl AudioStream>) {
    let mut line = LineBuffer::new();
    let mut byte = [0_u8; 1];
    println!("{HELP}");
    loop {
        bench.poll_boot_key();
        bench.wireless.poll();
        match bench.receiver.try_read(&mut byte) {
            1 => match line.push(byte[0]).map(|typed| typed.map(Command::parse)) {
                Some(Ok(Ok(command))) => {
                    if let Err(error) = bench.run(command) {
                        println!("error: {error}");
                    }
                }
                Some(Ok(Err(fault))) => println!("no command: {fault:?}\n{HELP}"),
                Some(Err(fault)) => println!("line dropped: {fault:?}"),
                None => {}
            },
            _ => thread::sleep(POLL),
        }
        if std::io::stdout().flush().is_err() {
            thread::sleep(POLL);
        }
    }
}

fn main() {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    match start() {
        Ok(mut bench) => console(&mut bench),
        Err(error) => log::error!("bring-up failed to start: {error}"),
    }
}

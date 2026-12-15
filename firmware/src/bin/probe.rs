use device_core::diagnostics::CardAnswer;
use embassy_time::Timer;
use esp_idf_svc::{
    eventloop::EspSystemEventLoop,
    hal::{
        cpu::Core,
        lcd::{DSI, LcdDriver},
        peripherals::Peripherals,
        task::{block_on, thread::ThreadSpawnConfiguration},
    },
    sys::EspError,
};
use p4knob_bsp::{
    card::Reader,
    pins::{RADIO_BOOT_STRAP, RADIO_ENABLE},
    wire,
};
use p4knob_firmware::{
    display::link_config,
    ffi::{
        card::{Card, radio_delay},
        chip::ChipReport,
        extconn::RadioLink,
        hid::parsed_reports,
    },
    time,
    wifi::in_memory_driver,
};
use std::{
    net::{Ipv4Addr, TcpListener, UdpSocket},
    sync::mpsc::{RecvTimeoutError, sync_channel},
    thread,
    time::Duration,
};

const TIMER_MILLISECONDS: u64 = 100;
const LINK_STACK_BYTES: usize = 8192;
const LINK_WAIT: Duration = Duration::from_millis(300);
const RADIO_STACK_BYTES: usize = 8192;
const RADIO_WAIT: Duration = Duration::from_secs(40);
const RADIO_DELAY_SAMPLES: usize = 8;

fn radio_start(name: &str) {
    let (outcome, observed) = sync_channel(1);
    let started = thread::Builder::new()
        .stack_size(RADIO_STACK_BYTES)
        .spawn(move || {
            let result = RadioLink::start().map(drop);
            if outcome.send(result).is_err() {
                println!("probe radio outcome was dropped");
            }
        });
    if let Err(error) = started {
        println!("probe {name} thread failed: {error}");
        return;
    }
    match observed.recv_timeout(RADIO_WAIT) {
        Ok(Ok(())) => println!("probe {name} started"),
        Ok(Err(error)) => println!("probe {name} failed: {error}"),
        Err(RecvTimeoutError::Timeout) => println!("probe {name} waiting"),
        Err(RecvTimeoutError::Disconnected) => println!("probe {name} thread stopped"),
    }
}

fn card_check(name: &str) {
    let answer = match Reader::new().check(Card::open) {
        CardAnswer::Ready { .. } => "ready",
        CardAnswer::Unformatted => "unformatted",
        CardAnswer::Silent => "silent",
    };
    println!("probe {name} answered {answer}");
}

fn display_clock(link: DSI<'static>) -> Result<(), EspError> {
    let (outcome, observed) = sync_channel(1);
    ThreadSpawnConfiguration {
        pin_to_core: Some(Core::Core1),
        stack_size: LINK_STACK_BYTES,
        ..ThreadSpawnConfiguration::default()
    }
    .set()?;
    let started = thread::Builder::new().spawn(move || {
        let result = LcdDriver::new(link, &link_config()).map(drop);
        if outcome.send(result).is_err() {
            println!("probe display link outcome was dropped");
        }
    });
    ThreadSpawnConfiguration::default().set()?;
    if let Err(error) = started {
        println!("probe display link thread failed: {error}");
        return Ok(());
    }
    match observed.recv_timeout(LINK_WAIT) {
        Ok(Ok(())) | Err(RecvTimeoutError::Timeout) => println!("probe display clock accepted"),
        Ok(Err(error)) => println!("probe display link failed: {error}"),
        Err(RecvTimeoutError::Disconnected) => println!("probe display link thread stopped"),
    }
    Ok(())
}

fn offline_sockets() -> std::io::Result<()> {
    p4knob_firmware::initialize_network_stack()?;
    let address = (Ipv4Addr::LOCALHOST, 0);
    let _udp = UdpSocket::bind(address)?;
    let _tcp = TcpListener::bind(address)?;
    Ok(())
}

fn main() {
    esp_idf_svc::sys::link_patches();
    println!("probe started");
    println!("probe source={}", p4knob_firmware::source());
    let chip = ChipReport::read();
    println!("probe chip cores={} revision={}", chip.cores, chip.revision);
    let started = time::now();
    block_on(Timer::after_millis(TIMER_MILLISECONDS));
    println!(
        "probe timer requested_ms={TIMER_MILLISECONDS} elapsed_ms={}",
        time::since(started).as_millis()
    );
    let minimum_us = (0..RADIO_DELAY_SAMPLES)
        .map(|_| {
            let start = time::now();
            radio_delay(1);
            time::since(start).as_micros()
        })
        .min()
        .unwrap_or(0);
    println!("probe sdio minimum_us={minimum_us}");
    let peripherals = match Peripherals::take() {
        Ok(peripherals) => peripherals,
        Err(error) => {
            println!("probe peripherals unavailable: {error}");
            return;
        }
    };
    let pins = peripherals.pins;
    if let Err(error) = RadioLink::bind(
        wire!(pins.gpio54, RADIO_ENABLE),
        wire!(pins.gpio6, RADIO_BOOT_STRAP),
    ) {
        println!("probe radio pin setup failed: {error}");
        return;
    }
    if let Err(error) = display_clock(peripherals.dsi) {
        println!("probe display link setup failed: {error}");
    }
    match parsed_reports() {
        Some(reports) => {
            for report in reports {
                println!(
                    "probe report id={} type={} protocol={} bytes={}",
                    report.identifier, report.kind, report.protocol, report.bytes
                );
            }
        }
        None => println!("probe report map rejected"),
    }
    radio_start("radio");
    card_check("card");
    radio_start("radio again");
    card_check("card again");
    match offline_sockets() {
        Ok(()) => println!("probe sockets ready"),
        Err(error) => println!("probe sockets failed: {error}"),
    }
    let wifi =
        EspSystemEventLoop::take().and_then(|events| in_memory_driver(peripherals.modem, events));
    match wifi {
        Ok(_driver) => println!("probe wifi initialized"),
        Err(error) => println!("probe wifi failed: {error}"),
    }
    println!("probe finished");
}

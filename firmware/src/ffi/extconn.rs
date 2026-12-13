use crate::ffi::{
    card::{Dma, Radio},
    wireless::{self, Host},
};
use crate::output::output;
use core::sync::atomic::{AtomicU8, Ordering};
use esp_idf_svc::{
    hal::gpio::{Output, OutputPin, PinDriver},
    sys::{self, EspError},
};
use p4knob_bsp::{
    coprocessor::{self, Transport},
    pins::{RADIO_BOOT_STRAP, RADIO_ENABLE},
    sdio::Fault,
};
use std::{
    sync::{OnceLock, mpsc::sync_channel},
    thread,
    time::Duration,
};

const OFF: u8 = 0;
const STARTING: u8 = 1;
const RUNNING: u8 = 2;
const IMAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/radio.bin"));
const CALIBRATION: &[u8; 144] = include_bytes!(concat!(env!("OUT_DIR"), "/calibration.bin"));
static STATE: AtomicU8 = AtomicU8::new(OFF);

struct ResetPins {
    enable: PinDriver<'static, Output>,
    _strap: PinDriver<'static, Output>,
}

#[expect(
    clippy::disallowed_types,
    reason = "the Bluetooth and Wi-Fi threads can each start the radio"
)]
static RESET: OnceLock<std::sync::Mutex<ResetPins>> = OnceLock::new();

fn reset() -> Result<(), EspError> {
    let mut pins = RESET
        .get()
        .ok_or_else(EspError::from_infallible::<{ sys::ESP_ERR_INVALID_STATE }>)?
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    coprocessor::reset(|level, milliseconds| {
        pins.enable.set_level(level.is_high().into())?;
        thread::sleep(Duration::from_millis(milliseconds));
        Ok(())
    })
}

fn status(error: Fault) -> EspError {
    let value = match error {
        Fault::Bus(code) => code,
        Fault::Timeout => sys::ESP_ERR_TIMEOUT,
        Fault::NoMemory => sys::ESP_ERR_NO_MEM,
        Fault::Size => sys::ESP_ERR_INVALID_SIZE,
    };
    EspError::from(value).unwrap_or_else(EspError::from_infallible::<{ sys::ESP_FAIL }>)
}

struct Worker {
    link: Transport<Radio>,
    rx: Dma<32768>,
    tx: Dma<2048>,
}
impl Worker {
    fn start() -> Result<Self, EspError> {
        reset()?;
        let radio = Radio::open()?;
        let mut rx = Dma::new().map_err(status)?;
        let tx = Dma::new().map_err(status)?;
        let link =
            Transport::start(radio, IMAGE, CALIBRATION, rx.bytes(), &mut Host).map_err(status)?;
        thread::sleep(Duration::from_millis(
            100_000 / u64::from(sys::CONFIG_FREERTOS_HZ),
        ));
        wireless::attach(link.address())?;
        Ok(Self { link, rx, tx })
    }
}

#[derive(Debug)]
pub struct RadioLink(());
impl RadioLink {
    pub fn bind(
        enable: impl OutputPin + 'static,
        strap: impl OutputPin + 'static,
    ) -> Result<(), EspError> {
        let pins = ResetPins {
            enable: output(enable, RADIO_ENABLE)?,
            _strap: output(strap, RADIO_BOOT_STRAP)?,
        };
        RESET
            .set(pins.into())
            .map_err(|_| EspError::from_infallible::<{ sys::ESP_ERR_INVALID_STATE }>())
    }
    pub fn start() -> Result<Self, EspError> {
        loop {
            match STATE.compare_exchange(OFF, STARTING, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    let result = Self::boot();
                    STATE.store(
                        if result.is_ok() { RUNNING } else { OFF },
                        Ordering::Release,
                    );
                    return result.map(|()| Self(()));
                }
                Err(RUNNING) => return Ok(Self(())),
                Err(_) => thread::sleep(Duration::from_millis(20)),
            }
        }
    }
    fn boot() -> Result<(), EspError> {
        let (outcome, observed) = sync_channel(1);
        let worker = thread::Builder::new()
            .stack_size(16384)
            .spawn(move || match Worker::start() {
                Err(error) => {
                    let _sent = outcome.send(Err(error));
                }
                Ok(mut worker) => {
                    if outcome.send(Ok(())).is_ok() {
                        wireless::serve(worker.link, worker.rx.bytes(), worker.tx.bytes());
                    }
                }
            })
            .map_err(|_| EspError::from_infallible::<{ sys::ESP_ERR_NO_MEM }>())?;
        let result = observed
            .recv()
            .unwrap_or_else(|_| Err(EspError::from_infallible::<{ sys::ESP_FAIL }>()));
        if result.is_err() {
            worker
                .join()
                .map_err(|_| EspError::from_infallible::<{ sys::ESP_FAIL }>())?;
        }
        result
    }
}

#![expect(
    unsafe_code,
    reason = "the board controls the radio pins and publishes the address to the Wi-Fi stack"
)]

use crate::ffi::{
    card::{Dma, Radio},
    wireless::{self, Host},
};
use core::sync::atomic::{AtomicU8, Ordering};
use esp_idf_svc::sys::{self, EspError, esp};
use p4knob_bsp::{
    coprocessor::Transport,
    pins::{RADIO_BOOT_STRAP, RADIO_ENABLE, RADIO_ENABLED},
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
static MAC: OnceLock<[u8; 6]> = OnceLock::new();
static STATE: AtomicU8 = AtomicU8::new(OFF);

#[unsafe(no_mangle)]
extern "C" fn esp_extconn_get_mac() -> *mut u8 {
    MAC.get().unwrap_or(&[0; 6]).as_ptr().cast_mut()
}

fn reset() -> Result<(), EspError> {
    let strap = RADIO_BOOT_STRAP.pin.number() as sys::gpio_num_t;
    let enable = RADIO_ENABLE.pin.number() as sys::gpio_num_t;
    let config = sys::gpio_config_t {
        pin_bit_mask: (1u64 << strap) | (1u64 << enable),
        mode: sys::gpio_mode_t_GPIO_MODE_OUTPUT,
        ..Default::default()
    };
    // SAFETY: The starter owns both radio pins and the driver copies the configuration.
    esp!(unsafe { sys::gpio_config(&config) })?;
    // SAFETY: The strap is an output and remains low during both resets.
    esp!(unsafe { sys::gpio_set_level(strap, 0) })?;
    for attempt in 0..2 {
        if attempt != 0 {
            thread::sleep(Duration::from_millis(1000));
        }
        for on in [false, true] {
            let high = RADIO_ENABLED.when(on).is_high();
            // SAFETY: The starter drives the configured enable output at the board level.
            esp!(unsafe { sys::gpio_set_level(enable, u32::from(high)) })?;
            thread::sleep(Duration::from_millis(30));
        }
    }
    Ok(())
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
        wireless::attach()?;
        let _address = MAC.get_or_init(|| link.address());
        Ok(Self { link, rx, tx })
    }
}

#[derive(Debug)]
pub struct RadioLink(());
impl RadioLink {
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

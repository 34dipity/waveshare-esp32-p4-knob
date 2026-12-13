use crate::time;
use core::sync::atomic::{AtomicU32, Ordering};
use device_core::input::{keys::KeySample, knob::KnobSample};
use device_runtime::ports::{KeysIo, KnobIo};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use esp_idf_svc::{
    hal::gpio::{Input, PinDriver},
    sys::EspError,
    timer::{EspTaskTimerService, EspTimer},
};
use p4knob_bsp::{
    pins::{BOOT_KEY_PRESSED, KNOB_SWITCH_CLOSED, POWER_KEY_PRESSED},
    sampling::{Offer, Settle},
    timing::{KEY_SAMPLE_US, KEY_SETTLE_SAMPLES, KNOB_SAMPLE_US, KNOB_SETTLE_SAMPLES},
};
use std::time::Duration;

const KNOB_QUEUE: usize = 512;
const KEY_QUEUE: usize = 32;
const KEY_DIVIDER: u32 = KEY_SAMPLE_US / KNOB_SAMPLE_US;
const _: () = assert!(KEY_SAMPLE_US.is_multiple_of(KNOB_SAMPLE_US) && KEY_DIVIDER > 0);

static KNOB: Channel<CriticalSectionRawMutex, KnobSample, KNOB_QUEUE> = Channel::new();
static KEYS: Channel<CriticalSectionRawMutex, KeySample, KEY_QUEUE> = Channel::new();
static READS: AtomicU32 = AtomicU32::new(0);
static LOST: AtomicU32 = AtomicU32::new(0);

pub struct Switches {
    pub clockwise: PinDriver<'static, Input>,
    pub counterclockwise: PinDriver<'static, Input>,
    pub boot_key: PinDriver<'static, Input>,
    pub power_key: PinDriver<'static, Input>,
}

pub struct Sampler {
    _timer: EspTimer<'static>,
}

impl Sampler {
    pub fn start(switches: Switches) -> Result<Self, EspError> {
        let mut knob = Settle::new(KNOB_SETTLE_SAMPLES);
        let mut keys = Settle::new(KEY_SETTLE_SAMPLES);
        let mut until_keys = 0_u32;
        let timer = EspTaskTimerService::new()?.timer(move || {
            let at = time::now();
            READS.fetch_add(1, Ordering::Relaxed);
            let turned = (
                KNOB_SWITCH_CLOSED.matches(switches.clockwise.is_high()),
                KNOB_SWITCH_CLOSED.matches(switches.counterclockwise.is_high()),
            );
            let sample = KnobSample {
                at,
                clockwise_closed: turned.0,
                counterclockwise_closed: turned.1,
            };
            if knob.offer(turned, || KNOB.try_send(sample).is_ok()) == Offer::Lost {
                LOST.fetch_add(1, Ordering::Relaxed);
            }
            if until_keys == 0 {
                until_keys = KEY_DIVIDER;
                let pressed = (
                    BOOT_KEY_PRESSED.matches(switches.boot_key.is_high()),
                    POWER_KEY_PRESSED.matches(switches.power_key.is_high()),
                );
                let sample = KeySample {
                    at,
                    boot_closed: pressed.0,
                    power_closed: pressed.1,
                };
                if keys.offer(pressed, || KEYS.try_send(sample).is_ok()) == Offer::Lost {
                    LOST.fetch_add(1, Ordering::Relaxed);
                }
            }
            until_keys -= 1;
        })?;
        timer.every(Duration::from_micros(u64::from(KNOB_SAMPLE_US)))?;
        Ok(Self { _timer: timer })
    }

    #[must_use]
    pub fn reads() -> u32 {
        READS.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn lost() -> u32 {
        LOST.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Knob;

impl KnobIo for Knob {
    fn next(&mut self) -> impl Future<Output = KnobSample> {
        KNOB.receive()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Keys;

impl KeysIo for Keys {
    fn next(&mut self) -> impl Future<Output = KeySample> {
        KEYS.receive()
    }
}

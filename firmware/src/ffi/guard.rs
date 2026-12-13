/*
 * SPDX-FileCopyrightText: 2026 Waveshare
 * SPDX-License-Identifier: Apache-2.0
 */

#![expect(
    unsafe_code,
    reason = "a dedicated interrupt repairs the two system timer counters through device registers"
)]

use esp_idf_svc::sys::{self, EspError, esp};
use p4knob_bsp::guard::{Counter, Guard as Schedule, PERIOD_US, TAIL_US};
use std::{
    cell::UnsafeCell,
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

struct Clock {
    busy: AtomicBool,
    counter: UnsafeCell<Option<Counter>>,
}

// SAFETY: Every borrow requires the exclusive flag and ends before the flag is released.
unsafe impl Sync for Clock {}

static CLOCK: Clock = Clock {
    busy: AtomicBool::new(false),
    counter: UnsafeCell::new(None),
};
static REPAIRS: AtomicU32 = AtomicU32::new(0);

#[inline(always)]
fn cycles() -> u32 {
    let value;
    // SAFETY: The processor exposes the read-only cycle counter in both thread and interrupt context.
    unsafe { core::arch::asm!("rdcycle {value}",value=out(reg)value,options(nomem,nostack)) };
    value
}

const BASE: usize = sys::DR_REG_SYSTIMER_BASE as usize;

#[inline(always)]
fn read(offset: usize) -> u32 {
    // SAFETY: The private callers use aligned offsets of readable system timer registers.
    unsafe { ptr::read_volatile(ptr::without_provenance(BASE + offset)) }
}

#[inline(always)]
fn write(offset: usize, value: u32) {
    // SAFETY: The private callers use aligned system timer command or reload registers.
    unsafe { ptr::write_volatile(ptr::without_provenance_mut(BASE + offset), value) };
}

#[inline(always)]
fn sample(unit: usize) -> u64 {
    let op = 0x04 + unit * 4;
    write(op, 1 << 30);
    while read(op) & (1 << 29) == 0 {
        core::hint::spin_loop();
    }
    let value = 0x40 + unit * 8;
    let mut low = read(value + 4);
    loop {
        let high = read(value) & 0x000f_ffff;
        let again = read(value + 4);
        if again == low {
            return u64::from(high) << 32 | u64::from(low);
        }
        low = again;
    }
}

#[inline(always)]
fn snapshot() -> [u64; 2] {
    [sample(0), sample(1)]
}

#[inline(always)]
fn access(change: impl FnOnce(&mut Option<Counter>)) -> bool {
    if CLOCK.busy.swap(true, Ordering::Acquire) {
        return false;
    }
    // SAFETY: The atomic flag excludes the other interrupt and thread borrows until change returns.
    change(unsafe { &mut *CLOCK.counter.get() });
    CLOCK.busy.store(false, Ordering::Release);
    true
}

#[inline(always)]
fn reload(load: usize, trigger: usize, ticks: Option<u64>) {
    if let Some(ticks) = ticks {
        write(load, (ticks >> 32) as u32 & 0x000f_ffff);
        write(load + 4, ticks as u32);
        write(trigger, 1);
        REPAIRS.fetch_add(1, Ordering::Relaxed);
    }
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".iram1.p4knob_repair_clock")]
extern "C" fn p4knob_repair_clock(
    _: sys::gptimer_handle_t,
    _: *const sys::gptimer_alarm_event_data_t,
    _: *mut c_void,
) -> bool {
    access(|state| {
        if let Some(clock) = state {
            let [first, second] = clock.sample(cycles(), snapshot());
            reload(0x0c, 0x5c, first);
            reload(0x14, 0x60, second);
        }
    });
    false
}

struct Hardware {
    timer: sys::gptimer_handle_t,
    tail: sys::esp_timer_handle_t,
    schedule: Schedule,
    per_us: u32,
}

// SAFETY: The task mutex serializes the driver handles and the interrupt uses separate storage.
unsafe impl Send for Hardware {}

#[expect(
    clippy::disallowed_types,
    reason = "the motor task and the timer task share the alarm lifetime outside interrupt context"
)]
static DRIVER: std::sync::Mutex<Option<Hardware>> = std::sync::Mutex::new(None);

fn driver() -> std::sync::MutexGuard<'static, Option<Hardware>> {
    DRIVER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

extern "C" fn stop(_: *mut c_void) {
    if let Some(driver) = driver().as_mut() {
        let timer = driver.timer;
        driver.schedule.stop(crate::time::now().0, || {
            // SAFETY: The schedule holds the timer lock and verified that the latest tail expired.
            unsafe { sys::gptimer_stop(timer) == sys::ESP_OK }
        });
    }
}

fn configure(timer: sys::gptimer_handle_t) -> Result<(), EspError> {
    let mut alarm = sys::gptimer_alarm_config_t {
        alarm_count: u64::from(PERIOD_US),
        ..Default::default()
    };
    alarm.flags.set_auto_reload_on_alarm(1);
    let callbacks = sys::gptimer_event_callbacks_t {
        on_alarm: Some(p4knob_repair_clock),
    };
    // SAFETY: The timer is new and the driver copies the alarm settings.
    esp!(unsafe { sys::gptimer_set_alarm_action(timer, &alarm) })?;
    // SAFETY: The static handler uses no context and runs from internal instruction memory.
    esp!(unsafe { sys::gptimer_register_event_callbacks(timer, &callbacks, ptr::null_mut()) })?;
    // SAFETY: The registered timer has no other task user during setup.
    esp!(unsafe { sys::gptimer_enable(timer) })
}

impl Hardware {
    fn new() -> Result<Self, EspError> {
        // SAFETY: The clock calibration is available after startup and takes no pointer.
        let per_us = unsafe { sys::esp_rom_get_cpu_ticks_per_us() };
        if per_us == 0 {
            return Err(EspError::from_infallible::<{ sys::ESP_ERR_INVALID_STATE }>());
        }
        let config = sys::gptimer_config_t {
            clk_src: sys::soc_periph_gptimer_clk_src_t_GPTIMER_CLK_SRC_DEFAULT,
            direction: sys::gptimer_count_direction_t_GPTIMER_COUNT_UP,
            resolution_hz: 1_000_000,
            ..Default::default()
        };
        let tail_config = sys::esp_timer_create_args_t {
            callback: Some(stop),
            arg: ptr::null_mut(),
            dispatch_method: sys::esp_timer_dispatch_t_ESP_TIMER_TASK,
            name: c"motor".as_ptr(),
            skip_unhandled_events: false,
        };
        let mut timer = ptr::null_mut();
        let mut tail = ptr::null_mut();
        // SAFETY: The configuration is live and the driver writes a fresh timer handle.
        esp!(unsafe { sys::gptimer_new_timer(&config, &mut timer) })?;
        // SAFETY: The task callback and name live for the program and the handle has exclusive storage.
        if let Err(error) = esp!(unsafe { sys::esp_timer_create(&tail_config, &mut tail) }) {
            // SAFETY: The new timer has no user and is still disabled.
            unsafe { sys::gptimer_del_timer(timer) };
            return Err(error);
        }
        if let Err(error) = configure(timer) {
            // SAFETY: The tail has never started and holds no pending callback.
            unsafe { sys::esp_timer_delete(tail) };
            // SAFETY: The failed configuration leaves the timer disabled.
            unsafe { sys::gptimer_del_timer(timer) };
            return Err(error);
        }
        Ok(Self {
            timer,
            tail,
            schedule: Schedule::default(),
            per_us,
        })
    }
}

#[derive(Debug)]
pub struct Guard(());
impl Guard {
    pub fn start() -> Result<Self, EspError> {
        let mut driver = driver();
        if driver.is_none() {
            *driver = Some(Hardware::new()?);
        }
        Ok(Self(()))
    }
    #[must_use]
    pub fn hold(&self) -> bool {
        let mut driver = driver();
        let Some(driver) = driver.as_mut() else {
            return false;
        };
        driver.schedule.hold(
            || Counter::new(cycles(), snapshot(), driver.per_us),
            |sample| {
                if !access(|state| *state = Some(sample)) {
                    return false;
                }
                // SAFETY: The driver holds an enabled idle timer with a fresh sample for the first interrupt.
                unsafe { sys::gptimer_start(driver.timer) == sys::ESP_OK }
            },
        )
    }
    pub fn release(&self) {
        let mut driver = driver();
        let Some(driver) = driver.as_mut() else {
            return;
        };
        if driver.schedule.release(crate::time::now().0) {
            // SAFETY: The task lock protects the tail timer even when no earlier stop is pending.
            unsafe { sys::esp_timer_stop(driver.tail) };
            // SAFETY: The task holds the tail timer and the callback checks the latest deadline.
            if let Err(error) = esp!(unsafe { sys::esp_timer_start_once(driver.tail, TAIL_US) }) {
                log::warn!("The motor clock guard stays active: {error}");
            }
        }
    }
}

#[must_use]
pub fn repairs() -> u32 {
    REPAIRS.load(Ordering::Relaxed)
}

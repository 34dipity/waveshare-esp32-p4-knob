#![expect(
    unsafe_code,
    reason = "the framework reports chip identity, free memory, the free stack of a task, and the run time of an idle task through C alone"
)]

use esp_idf_svc::sys;
use p4knob_bsp::load::IdleReading;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChipReport {
    pub cores: u8,
    pub revision: u16,
    pub free_heap_bytes: u32,
}

impl ChipReport {
    #[must_use]
    pub fn read() -> Self {
        let mut info = sys::esp_chip_info_t::default();
        // SAFETY: `info` is a valid, writable structure during the call.
        unsafe { sys::esp_chip_info(&mut info) };
        // SAFETY: the function reads allocator counters and takes no arguments.
        let free_heap_bytes = unsafe { sys::esp_get_free_heap_size() };
        Self {
            cores: info.cores,
            revision: info.revision,
            free_heap_bytes,
        }
    }
}

#[must_use]
pub fn main_stack_free() -> Option<u32> {
    // SAFETY: the name is a valid NUL-terminated string, and the function only reads the task list.
    let task = unsafe { sys::xTaskGetHandle(c"main".as_ptr()) };
    if task.is_null() {
        return None;
    }
    // SAFETY: `task` names the main task, which runs as long as the program does.
    Some(unsafe { sys::uxTaskGetStackHighWaterMark(task) })
}

#[must_use]
pub fn idle_reading(core: u8) -> IdleReading {
    // SAFETY: the function reads the timer of the framework and takes no arguments.
    let at = unsafe { sys::esp_timer_get_time() };
    // SAFETY: the kernel reads the counter of the idle task of the core, and a core past the last one reads as zero.
    let idle_us = unsafe { sys::ulTaskGetIdleRunTimeCounterForCore(i32::from(core)) };
    IdleReading {
        at_us: u64::try_from(at).unwrap_or(0),
        idle_us,
    }
}

#[must_use]
pub fn own_stack_free() -> u32 {
    // SAFETY: a null handle names the calling task, which runs for the length of the call.
    unsafe { sys::uxTaskGetStackHighWaterMark(core::ptr::null_mut()) }
}

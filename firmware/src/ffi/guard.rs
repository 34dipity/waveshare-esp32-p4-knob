#![expect(
    unsafe_code,
    reason = "the guard component writes the system timer counters through C alone"
)]
use esp_idf_svc::sys::{self, EspError, esp};

#[derive(Debug)]
pub struct Guard(());

impl Guard {
    pub fn start() -> Result<Self, EspError> {
        // SAFETY: the function creates the guard once, takes no arguments, and returns at once on a later call.
        esp!(unsafe { sys::knob_guard_init() })?;
        Ok(Self(()))
    }

    #[must_use]
    pub fn hold(&self) -> bool {
        // SAFETY: the function takes the lock of the component and takes no arguments.
        unsafe { sys::knob_guard_hold() }
    }

    pub fn release(&self) {
        // SAFETY: the function arms the tail timer of the component and takes no arguments.
        unsafe { sys::knob_guard_release() }
    }
}

#[must_use]
pub fn repairs() -> u32 {
    // SAFETY: the function reads one atomic counter of static storage, which holds zero before any start, and takes no arguments.
    unsafe { sys::knob_guard_repairs() }
}

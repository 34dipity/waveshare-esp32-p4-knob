#![expect(
    unsafe_code,
    reason = "the secondary core enters the scheduler through the framework startup routine"
)]

use esp_idf_svc::sys;

#[unsafe(no_mangle)]
extern "C" fn esp_startup_start_app_other_cores() {
    const POLL_US: u32 = 10;
    // SAFETY: The scheduler state is available on both cores before the first task runs.
    while unsafe { sys::xTaskGetSchedulerState() }
        == sys::P4KNOB_SCHEDULER_NOT_STARTED as sys::BaseType_t
    {
        // SAFETY: The boot code set up the clock for the ROM delay before starting core 1.
        unsafe { sys::esp_rom_delay_us(POLL_US) };
    }
    // SAFETY: Core 1 enters the original startup routine once, after core 0 creates the first tasks.
    unsafe { sys::p4knob_start_secondary_scheduler() };
}

#![expect(
    unsafe_code,
    reason = "the framework starts the pixel panel of the display link and runs the steps of a restart through C alone"
)]

use esp_idf_svc::{
    hal::lcd::{LcdDriver, WithDpiPanel},
    sys::{self, EspError, esp},
};
use p4knob_bsp::pins::{PANEL_IN_RESET, PANEL_RESET};

const RESET_HOLD_MICROSECONDS: u32 = 1000;

extern "C" fn hold_panel_in_reset() {
    // SAFETY: the board drives the reset wire as an output from its start, and a level write touches no other state.
    unsafe {
        sys::gpio_set_level(
            i32::from(PANEL_RESET.pin.number()),
            u32::from(PANEL_IN_RESET.is_high()),
        );
    }
    // SAFETY: the read-only memory delay spins on the clock of the calling core alone.
    unsafe { sys::esp_rom_delay_us(RESET_HOLD_MICROSECONDS) };
}

pub fn darken_at_restart() -> Result<(), EspError> {
    // SAFETY: the handler is a function of the program, which lives through each restart.
    esp!(unsafe { sys::esp_register_shutdown_handler(Some(hold_panel_in_reset)) })
}

pub fn start_stream(driver: &LcdDriver<'static, WithDpiPanel>) -> Result<(), EspError> {
    // SAFETY: the driver owns a live pixel panel in its streaming state, and the init reads only that panel and its bus.
    esp!(unsafe { sys::esp_lcd_panel_init(driver.panel_handle()) })
}

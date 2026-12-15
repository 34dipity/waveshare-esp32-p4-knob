#![expect(
    unsafe_code,
    reason = "the framework can drain the serial output before the driver starts"
)]

use esp_idf_svc::{
    hal::uart::{UART0, Uart},
    sys::{self, EspError, esp},
};

pub(crate) fn drain(_: &UART0<'_>) -> Result<(), EspError> {
    // SAFETY: The board owns the boot console and the call reads its output state before driver setup.
    esp!(unsafe { sys::uart_wait_tx_idle_polling(UART0::port()) })
}

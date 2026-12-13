use esp_idf_svc::{
    hal::gpio::{Output, OutputPin, PinDriver},
    sys::{ESP_ERR_INVALID_ARG, EspError},
};
use p4knob_bsp::pins::{Wire, first_level};

pub fn output(
    pin: impl OutputPin + 'static,
    wire: Wire,
) -> Result<PinDriver<'static, Output>, EspError> {
    let level = first_level(wire).ok_or(EspError::from_infallible::<ESP_ERR_INVALID_ARG>())?;
    let mut driver = PinDriver::output(pin)?;
    driver.set_level(level.is_high().into())?;
    Ok(driver)
}

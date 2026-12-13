//! Composite device for the knob's high-speed USB port.

use embassy_usb::{Builder, Config, UsbDevice, driver::Driver};

pub struct Buffers {
    configuration: [u8; 512],
    bos: [u8; 64],
    control: [u8; 256],
}

impl Default for Buffers {
    fn default() -> Self {
        Self {
            configuration: [0; 512],
            bos: [0; 64],
            control: [0; 256],
        }
    }
}

pub struct Composite<'d, D: Driver<'d>> {
    pub device: UsbDevice<'d, D>,
}

pub fn build<'d, D: Driver<'d>>(driver: D, buffers: &'d mut Buffers) -> Composite<'d, D> {
    // The pid.codes test allocation serves development builds.
    let mut config = Config::new(0x1209, 0x0001);
    config.bcd_usb = embassy_usb::UsbVersion::Two;
    config.device_release = 0x0100;
    config.max_power = 500;
    config.manufacturer = Some("P4 knob firmware");
    config.product = Some("P4 knob");
    config.serial_number = Some("000000000001");
    let builder = Builder::new(
        driver,
        config,
        &mut buffers.configuration,
        &mut buffers.bos,
        &mut [],
        &mut buffers.control,
    );
    Composite {
        device: builder.build(),
    }
}

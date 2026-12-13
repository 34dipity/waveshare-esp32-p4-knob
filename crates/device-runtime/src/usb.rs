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
    let config = Config::new(0, 0);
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

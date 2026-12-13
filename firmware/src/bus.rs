use device_runtime::ports::{
    CaptureFault, CaptureIo, ClockFault, ClockIo, ControllerFault, ControllerIo, MotionFault,
    MotionIo, PlaybackFault, PlaybackIo, PowerFault, PowerIo,
};
use esp_idf_svc::hal::{
    delay::TickType,
    gpio::{Output, PinDriver},
    i2c::I2cDriver,
};
use p4knob_bsp::{
    bus::{AUDIO_INPUT, AUDIO_OUTPUT, CAPACITIVE_CONTROLLER, CLOCK, MOTION_SENSOR, POWER},
    pins::{AMPLIFIER_ENABLED, CONTROLLER_IN_RESET},
};

const TRANSFER_TIMEOUT_MS: u64 = 20;

pub struct Bus {
    bus: I2cDriver<'static>,
    reset: PinDriver<'static, Output>,
    amplifier: PinDriver<'static, Output>,
    clocked: bool,
}

impl Bus {
    #[must_use]
    pub const fn new(
        bus: I2cDriver<'static>,
        reset: PinDriver<'static, Output>,
        amplifier: PinDriver<'static, Output>,
        clocked: bool,
    ) -> Self {
        Self {
            bus,
            reset,
            amplifier,
            clocked,
        }
    }
}

impl ControllerIo for Bus {
    fn reset(&mut self, asserted: bool) -> Result<(), ControllerFault> {
        self.reset
            .set_level(CONTROLLER_IN_RESET.when(asserted).is_high().into())
            .map_err(|_| ControllerFault)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), ControllerFault> {
        self.bus
            .write(
                CAPACITIVE_CONTROLLER.address.value(),
                bytes,
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| ControllerFault)
    }

    fn read(&mut self, bytes: &mut [u8]) -> Result<(), ControllerFault> {
        self.bus
            .read(
                CAPACITIVE_CONTROLLER.address.value(),
                bytes,
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| ControllerFault)
    }
}

impl ClockIo for Bus {
    fn write(&mut self, bytes: &[u8]) -> Result<(), ClockFault> {
        self.bus
            .write(
                CLOCK.address.value(),
                bytes,
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| ClockFault)
    }

    fn read(&mut self, bytes: &mut [u8]) -> Result<(), ClockFault> {
        self.bus
            .read(
                CLOCK.address.value(),
                bytes,
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| ClockFault)
    }
}

impl PowerIo for Bus {
    fn read(&mut self, register: u8) -> Result<u8, PowerFault> {
        let mut value = [0];
        self.bus
            .write_read(
                POWER.address.value(),
                &[register],
                &mut value,
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| PowerFault)?;
        let [read] = value;
        Ok(read)
    }
}

impl CaptureIo for Bus {
    fn write(&mut self, register: u8, value: u8) -> Result<(), CaptureFault> {
        if !self.clocked {
            return Err(CaptureFault);
        }
        self.bus
            .write(
                AUDIO_INPUT.address.value(),
                &[register, value],
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| CaptureFault)
    }

    fn read(&mut self, register: u8) -> Result<u8, CaptureFault> {
        if !self.clocked {
            return Err(CaptureFault);
        }
        let mut value = [0];
        self.bus
            .write_read(
                AUDIO_INPUT.address.value(),
                &[register],
                &mut value,
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| CaptureFault)?;
        let [read] = value;
        Ok(read)
    }
}

impl PlaybackIo for Bus {
    fn write(&mut self, register: u8, value: u8) -> Result<(), PlaybackFault> {
        if !self.clocked {
            return Err(PlaybackFault);
        }
        self.bus
            .write(
                AUDIO_OUTPUT.address.value(),
                &[register, value],
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| PlaybackFault)
    }

    fn read(&mut self, register: u8) -> Result<u8, PlaybackFault> {
        if !self.clocked {
            return Err(PlaybackFault);
        }
        let mut value = [0];
        self.bus
            .write_read(
                AUDIO_OUTPUT.address.value(),
                &[register],
                &mut value,
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| PlaybackFault)?;
        let [read] = value;
        Ok(read)
    }

    fn amplify(&mut self, on: bool) {
        let level = AMPLIFIER_ENABLED.when(on && self.clocked);
        if let Err(error) = self.amplifier.set_level(level.is_high().into()) {
            log::warn!("amplifier line took no level: {error}");
        }
    }
}

impl MotionIo for Bus {
    fn write(&mut self, bytes: [u8; 2]) -> Result<(), MotionFault> {
        self.bus
            .write(
                MOTION_SENSOR.address.value(),
                &bytes,
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| MotionFault)
    }

    fn read(&mut self, register: u8, bytes: &mut [u8]) -> Result<(), MotionFault> {
        self.bus
            .write_read(
                MOTION_SENSOR.address.value(),
                &[register],
                bytes,
                TickType::new_millis(TRANSFER_TIMEOUT_MS).0,
            )
            .map_err(|_| MotionFault)
    }
}

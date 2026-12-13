use device_runtime::ports::AudioIo;
use esp_idf_svc::{
    hal::{
        delay::NON_BLOCK,
        i2s::{
            I2sBiDir, I2sDriver,
            config::{
                ClockSource, Config, DataBitWidth, MclkMultiple, SlotMode, StdClkConfig, StdConfig,
                StdGpioConfig, StdSlotConfig,
            },
        },
    },
    sys::{CONFIG_ESP32P4_REV_MIN_FULL, EspError},
};
use p4knob_bsp::audio::{
    FRAME_BYTES, MASTER_CLOCK_MULTIPLE, SAMPLE_BITS, SAMPLE_HZ, STREAM_BUFFER_FRAMES,
    STREAM_BUFFERS, STREAM_CHANNELS, frames, unpack,
};

const BUFFER_BYTES: usize = STREAM_BUFFER_FRAMES as usize * FRAME_BYTES;

const _: () = assert!(SAMPLE_BITS == 16);
const _: () = assert!(STREAM_CHANNELS == 2);
const _: () = assert!(MASTER_CLOCK_MULTIPLE == 256);
const _: () = assert!(STREAM_BUFFERS > 2);
const _: () = assert!(CONFIG_ESP32P4_REV_MIN_FULL >= 300);
const _: () =
    assert!(MASTER_CLOCK_MULTIPLE as usize / (STREAM_CHANNELS * SAMPLE_BITS as usize) >= 6);

#[must_use]
pub fn format() -> StdConfig {
    StdConfig::new(
        Config::default()
            .dma_buffer_count(STREAM_BUFFERS)
            .frames_per_buffer(STREAM_BUFFER_FRAMES)
            .auto_clear(true),
        StdClkConfig::new(SAMPLE_HZ, ClockSource::Pll160M, MclkMultiple::M256),
        StdSlotConfig::philips_slot_default(DataBitWidth::Bits16, SlotMode::Stereo)
            .left_align(true),
        StdGpioConfig::default(),
    )
}

pub struct Stream {
    driver: Option<I2sDriver<'static, I2sBiDir>>,
}

impl Stream {
    #[must_use]
    pub fn start(driver: Result<I2sDriver<'static, I2sBiDir>, EspError>) -> Self {
        let driver = driver
            .and_then(|mut driver| {
                driver.rx_enable()?;
                driver.tx_enable()?;
                Ok(driver)
            })
            .inspect_err(|error| {
                log::warn!("stream failed to start, so the speaker stays silent: {error}")
            })
            .ok();
        Self { driver }
    }

    #[must_use]
    pub const fn started(&self) -> bool {
        self.driver.is_some()
    }
}

impl AudioIo for Stream {
    fn play(&mut self, samples: &[i16]) -> usize {
        let Some(driver) = self.driver.as_mut() else {
            return 0;
        };
        let mut bytes = [0_u8; BUFFER_BYTES];
        let packed = frames(samples, &mut bytes);
        bytes
            .get(..packed * FRAME_BYTES)
            .and_then(|filled| driver.write(filled, NON_BLOCK).ok())
            .map_or(0, |written| written / FRAME_BYTES)
    }

    fn listen(&mut self, frames: &mut [[i16; 2]]) -> usize {
        let Some(driver) = self.driver.as_mut() else {
            return 0;
        };
        let mut bytes = [0_u8; BUFFER_BYTES];
        let wanted = frames.len().min(STREAM_BUFFER_FRAMES as usize) * FRAME_BYTES;
        let Some(room) = bytes.get_mut(..wanted) else {
            return 0;
        };
        let read = driver.read(room, NON_BLOCK).unwrap_or(0);
        bytes.get(..read).map_or(0, |filled| unpack(filled, frames))
    }
}

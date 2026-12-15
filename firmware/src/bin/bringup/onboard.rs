use co5300::{RESET, ResetStep};
use device_core::diagnostics::CardAnswer;
use esp_idf_svc::{
    hal::{
        delay::BLOCK,
        gpio::{AnyIOPin, Output, PinDriver},
        i2s::{
            I2sDriver, I2sTx,
            config::{DataBitWidth, StdConfig},
        },
        lcd::{DSI, LcdDriver},
        ldo::{Adjustable, LDO3, LDO4, LdoChannel, config::LdoChannelConfig},
        sd::mmc::SDMMC0,
    },
    sys::{ESP_ERR_INVALID_STATE, EspError},
};
use p4knob_bsp::{card::Reader, display::LINK, pins::PANEL_IN_RESET};
use p4knob_firmware::{display::link_config, ffi::card::Card};
use std::{thread, time::Duration};

const READ_POWER_MODE: i32 = 0x0A;

const MEBIBYTE: u64 = 1024 * 1024;

const SAMPLE_HERTZ: u32 = 48_000;
const SILENCE_BYTES: usize = 1920;
const SILENCE_BLOCKS: usize = 100;

pub struct DisplayParts {
    pub regulator: LDO3<'static, Adjustable>,
    pub link: DSI<'static>,
    pub reset: PinDriver<'static, Output>,
}

pub struct CardParts {
    pub _regulator: LDO4<'static, Adjustable>,
    pub _slot: SDMMC0<'static>,
    pub _clock: AnyIOPin<'static>,
    pub _command: AnyIOPin<'static>,
    pub _data: [AnyIOPin<'static>; 4],
}

pub trait AudioStream: FnOnce() -> Result<I2sDriver<'static, I2sTx>, EspError> {}

impl<F: FnOnce() -> Result<I2sDriver<'static, I2sTx>, EspError>> AudioStream for F {}

#[must_use]
pub fn audio_format() -> StdConfig {
    StdConfig::philips(SAMPLE_HERTZ, DataBitWidth::Bits16)
}

pub struct Onboard<A> {
    display: Option<DisplayParts>,
    _card: CardParts,
    audio: Option<A>,
}

impl<A: AudioStream> Onboard<A> {
    pub const fn new(display: DisplayParts, card: CardParts, audio: A) -> Self {
        Self {
            display: Some(display),
            _card: card,
            audio: Some(audio),
        }
    }

    pub fn display(&mut self) -> Result<(), EspError> {
        let Some(parts) = self.display.take() else {
            println!("restart before running the display probe again");
            return Err(EspError::from_infallible::<ESP_ERR_INVALID_STATE>());
        };
        let _supply = LdoChannel::new(
            parts.regulator,
            &LdoChannelConfig::new(i32::from(LINK.regulator_millivolts)),
        )?;
        let mut reset = parts.reset;
        for step in RESET {
            match step {
                ResetStep::Line { asserted } => {
                    reset.set_level(PANEL_IN_RESET.when(asserted).is_high().into())?;
                }
                ResetStep::Wait { ms } => thread::sleep(Duration::from_millis(u64::from(ms))),
            }
        }
        let link = LcdDriver::new(parts.link, &link_config())?;
        let mut mode = [0_u8; 1];
        match link.rx_param(READ_POWER_MODE, &mut mode) {
            Ok(()) => println!("display power mode {:#04x}", mode[0]),
            Err(error) => println!("display power mode read failed: {error}"),
        }
        let panel = link.create_dpi_panel()?;
        let address = panel.frame_buffer()? as usize;
        panel
            .close()
            .inspect_err(|_| println!("display cleanup failed, restart required"))?;
        println!("display frame buffer at {address:#x}");
        Ok(())
    }

    pub fn card(&mut self) -> Result<(), EspError> {
        let mut reader = Reader::new();
        match reader.check(Card::open) {
            CardAnswer::Ready { size, free } => {
                println!("card capacity {} MiB", size / MEBIBYTE);
                println!("card free {} MiB", free / MEBIBYTE);
                match reader.root_entries() {
                    Ok(entries) => println!("card root entries {entries}"),
                    Err(error) => println!("card root read failed: {error:?}"),
                }
            }
            CardAnswer::Silent => println!("card silent"),
            CardAnswer::Unformatted => println!("card unformatted"),
        }
        Ok(())
    }
    pub fn audio(&mut self) -> Result<(), EspError> {
        let Some(stream) = self.audio.take() else {
            println!("audio clock already ran in this boot");
            return Ok(());
        };
        let mut driver = stream()?;
        driver.tx_enable()?;
        let silence = [0_u8; SILENCE_BYTES];
        for _ in 0..SILENCE_BLOCKS {
            driver.write_all(&silence, BLOCK)?;
        }
        println!("audio clocks ran for one second");
        Ok(())
    }
}

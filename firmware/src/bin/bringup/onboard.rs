use co5300::{RESET, ResetStep};
use esp_idf_svc::{
    fs::fatfs::Fatfs,
    hal::{
        delay::BLOCK,
        gpio::{AnyIOPin, Output, PinDriver},
        i2s::{
            I2sDriver, I2sTx,
            config::{DataBitWidth, StdConfig},
        },
        lcd::{DSI, LcdDriver},
        ldo::{Adjustable, LDO3, LDO4, LdoChannel, config::LdoChannelConfig},
        sd::{
            SdCardConfiguration, SdCardDriver,
            mmc::{SDMMC0, SdMmcHostConfiguration, SdMmcHostDriver},
        },
    },
    io::vfs::MountedFatfs,
    sys::EspError,
};
use p4knob_bsp::{display::LINK, pins::PANEL_IN_RESET};
use p4knob_firmware::display::link_config;
use std::{thread, time::Duration};

const READ_POWER_MODE: i32 = 0x0A;

const CARD_SUPPLY_MILLIVOLTS: i32 = 3300;
const CARD_DRIVE: u8 = 0;
const CARD_PATH: &str = "/card";
const CARD_OPEN_FILES: usize = 2;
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
    pub regulator: LDO4<'static, Adjustable>,
    pub slot: SDMMC0<'static>,
    pub clock: AnyIOPin<'static>,
    pub command: AnyIOPin<'static>,
    pub data: [AnyIOPin<'static>; 4],
}

pub trait AudioStream: FnOnce() -> Result<I2sDriver<'static, I2sTx>, EspError> {}

impl<F: FnOnce() -> Result<I2sDriver<'static, I2sTx>, EspError>> AudioStream for F {}

#[must_use]
pub fn audio_format() -> StdConfig {
    StdConfig::philips(SAMPLE_HERTZ, DataBitWidth::Bits16)
}

pub struct Onboard<A> {
    display: Option<DisplayParts>,
    card: Option<CardParts>,
    audio: Option<A>,
}

impl<A: AudioStream> Onboard<A> {
    pub const fn new(display: DisplayParts, card: CardParts, audio: A) -> Self {
        Self {
            display: Some(display),
            card: Some(card),
            audio: Some(audio),
        }
    }

    pub fn display(&mut self) -> Result<(), EspError> {
        let Some(parts) = self.display.take() else {
            println!("display probe already ran in this boot");
            return Ok(());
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
        println!("display frame buffer at {:p}", panel.frame_buffer()?);
        Ok(())
    }

    pub fn card(&mut self, radio_started: bool) -> Result<(), EspError> {
        if radio_started {
            println!("card info runs before radio init, because both share one bus controller");
            return Ok(());
        }
        let Some(parts) = self.card.take() else {
            println!("card info already ran in this boot");
            return Ok(());
        };
        let _supply = LdoChannel::new(
            parts.regulator,
            &LdoChannelConfig::new(CARD_SUPPLY_MILLIVOLTS),
        )?;
        let [data0, data1, data2, data3] = parts.data;
        let host = SdMmcHostDriver::new_4bits(
            parts.slot,
            parts.command,
            parts.clock,
            data0,
            data1,
            data2,
            data3,
            None::<AnyIOPin<'static>>,
            None::<AnyIOPin<'static>>,
            &SdMmcHostConfiguration::new(),
        )?;
        let card = SdCardDriver::new_mmc(host, &SdCardConfiguration::new())?;
        let description = card.card().csd;
        let bytes = u64::try_from(description.capacity).unwrap_or(0)
            * u64::try_from(description.sector_size).unwrap_or(0);
        println!("card capacity {} MiB", bytes / MEBIBYTE);
        let _mounted = MountedFatfs::mount(
            Fatfs::new_sdcard(CARD_DRIVE, card)?,
            CARD_PATH,
            CARD_OPEN_FILES,
        )?;
        match std::fs::read_dir(CARD_PATH) {
            Ok(entries) => println!("card root entries {}", entries.count()),
            Err(error) => println!("card root read failed: {error}"),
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

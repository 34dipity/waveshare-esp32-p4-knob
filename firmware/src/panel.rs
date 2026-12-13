use crate::{display::link_config, time};
use core::sync::atomic::{AtomicU32, Ordering};
use device_runtime::ports::{PanelFault, PanelIo};
use embassy_time::Timer;
use esp_idf_svc::{
    hal::{
        cpu::Core,
        gpio::{Output, PinDriver},
        lcd::{DSI, LcdDriver, NoDpiPanel, WithDpiPanel},
        ldo::{Adjustable, LDO3, LdoChannel, config::LdoChannelConfig},
        task::thread::ThreadSpawnConfiguration,
    },
    sys::{ESP_FAIL, EspError},
};
use p4knob_bsp::{
    display::{Copied, FrameCopy, LINK},
    pins::PANEL_IN_RESET,
};
use std::{
    sync::mpsc::{Receiver, TryRecvError, sync_channel},
    thread,
};

const FRAME_BYTES: usize = 2 * LINK.side as usize * LINK.side as usize;
const START_STACK_BYTES: usize = 8192;
const COPY_POLL_MICROSECONDS: u64 = 250;

const _: () = assert!(LINK.regulator_channel == 3);

static RESETS: AtomicU32 = AtomicU32::new(0);

enum Driver {
    Commands(LcdDriver<'static, NoDpiPanel>),
    Streaming(LcdDriver<'static, WithDpiPanel>),
    Gone,
}

struct Link {
    _supply: LdoChannel<'static, Adjustable>,
    driver: Driver,
}

pub struct Panel {
    reset: PinDriver<'static, Output>,
    arriving: Option<Receiver<Result<Link, EspError>>>,
    link: Option<Link>,
    frame: Vec<u8>,
    copy: FrameCopy,
}

impl Panel {
    pub fn start(
        regulator: LDO3<'static, Adjustable>,
        dsi: DSI<'static>,
        reset: PinDriver<'static, Output>,
    ) -> Result<Self, EspError> {
        let (sender, receiver) = sync_channel(1);
        ThreadSpawnConfiguration {
            pin_to_core: Some(Core::Core1),
            stack_size: START_STACK_BYTES,
            ..ThreadSpawnConfiguration::default()
        }
        .set()?;
        let spawned = thread::Builder::new()
            .stack_size(START_STACK_BYTES)
            .spawn(move || {
                let supply = LdoChannel::new(
                    regulator,
                    &LdoChannelConfig::new(i32::from(LINK.regulator_millivolts)),
                );
                let link = supply.and_then(|supply| {
                    LcdDriver::new(dsi, &link_config()).map(|driver| Link {
                        _supply: supply,
                        driver: Driver::Commands(driver),
                    })
                });
                if sender.send(link).is_err() {
                    log::warn!("display link outlived its panel");
                }
            });
        ThreadSpawnConfiguration::default().set()?;
        spawned.map_err(|error| {
            log::warn!("display link thread failed to start: {error}");
            EspError::from_infallible::<ESP_FAIL>()
        })?;
        if let Err(error) = crate::ffi::display::darken_at_restart() {
            log::warn!("display stays lit through a restart: {error}");
        }
        Ok(Self {
            reset,
            arriving: Some(receiver),
            link: None,
            frame: Vec::new(),
            copy: FrameCopy::Idle,
        })
    }

    fn look_at_copy(&mut self) -> Copied {
        let ended = match &self.link {
            Some(Link {
                driver: Driver::Streaming(driver),
                ..
            }) => driver.draw_finished(),
            _ => false,
        };
        self.copy.look(ended, time::now())
    }

    #[must_use]
    pub fn resets() -> u32 {
        RESETS.load(Ordering::Relaxed)
    }

    fn link(&mut self) -> Result<&mut Link, PanelFault> {
        if self.link.is_none()
            && let Some(arriving) = &self.arriving
        {
            match arriving.try_recv() {
                Ok(Ok(link)) => {
                    self.link = Some(link);
                    self.arriving = None;
                    let mut frame = Vec::new();
                    if frame.try_reserve_exact(FRAME_BYTES).is_ok() {
                        frame.extend(core::iter::repeat_n(0, FRAME_BYTES));
                        self.frame = frame;
                    } else {
                        log::warn!("no memory holds the frame of the panel");
                    }
                }
                Ok(Err(error)) => {
                    log::warn!("display link failed to start: {error}");
                    self.arriving = None;
                }
                Err(TryRecvError::Disconnected) => self.arriving = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        self.link.as_mut().ok_or(PanelFault)
    }
}

impl PanelIo for Panel {
    fn reset(&mut self, asserted: bool) -> Result<(), PanelFault> {
        RESETS.fetch_add(1, Ordering::Relaxed);
        self.link()?;
        self.reset
            .set_level(PANEL_IN_RESET.when(asserted).is_high().into())
            .map_err(|_| PanelFault)
    }

    fn write(&mut self, opcode: u8, parameters: &[u8]) -> Result<(), PanelFault> {
        let sent = match &self.link()?.driver {
            Driver::Commands(driver) => driver.tx_param(i32::from(opcode), parameters),
            Driver::Streaming(driver) => driver.tx_param(i32::from(opcode), parameters),
            Driver::Gone => return Err(PanelFault),
        };
        sent.map_err(|_| PanelFault)
    }

    fn read(&mut self, opcode: u8, bytes: &mut [u8]) -> Result<(), PanelFault> {
        let read = match &self.link()?.driver {
            Driver::Commands(driver) => driver.rx_param(i32::from(opcode), bytes),
            Driver::Streaming(driver) => driver.rx_param(i32::from(opcode), bytes),
            Driver::Gone => return Err(PanelFault),
        };
        read.map_err(|_| PanelFault)
    }

    fn stream(&mut self) -> Result<(), PanelFault> {
        let link = self.link()?;
        link.driver = match core::mem::replace(&mut link.driver, Driver::Gone) {
            Driver::Commands(driver) => {
                let started = driver.create_dpi_panel().and_then(|streaming| {
                    crate::ffi::display::start_stream(&streaming).map(|()| streaming)
                });
                match started {
                    Ok(streaming) => Driver::Streaming(streaming),
                    Err(error) => {
                        log::warn!("display pixel stream failed to start: {error}");
                        return Err(PanelFault);
                    }
                }
            }
            Driver::Streaming(driver) => Driver::Streaming(driver),
            Driver::Gone => return Err(PanelFault),
        };
        Ok(())
    }

    fn frame(&mut self) -> &mut [u8] {
        if self.look_at_copy() != Copied::Done {
            return &mut [];
        }
        &mut self.frame
    }

    async fn present(&mut self) -> Result<(), PanelFault> {
        let side = i32::from(LINK.side);
        if self.frame.len() != FRAME_BYTES || self.look_at_copy() != Copied::Done {
            return Err(PanelFault);
        }
        let Some(Link {
            driver: Driver::Streaming(driver),
            ..
        }) = &self.link
        else {
            return Err(PanelFault);
        };
        driver
            .draw_bitmap(0, 0, side, side, &self.frame)
            .map_err(|_| PanelFault)?;
        self.copy.start(time::now());
        loop {
            match self.copy.look(driver.draw_finished(), time::now()) {
                Copied::Done => return Ok(()),
                Copied::Stuck => {
                    log::warn!("display copy of a frame outlasted its limit");
                    return Err(PanelFault);
                }
                Copied::Running => Timer::after_micros(COPY_POLL_MICROSECONDS).await,
            }
        }
    }
}

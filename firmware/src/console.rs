use core::future::pending;
use device_core::console::{LINE_CAPACITY, Reply};
use device_runtime::ports::ConsoleIo;
use embassy_time::Timer;
use esp_idf_svc::hal::{
    delay::NON_BLOCK,
    gpio::{AnyInputPin, AnyOutputPin, InputPin},
    uart::{
        UART0, UartRxDriver,
        config::{Config, EventConfig},
    },
};

const POLL_MILLISECONDS: u64 = 20;
const RECEIVE_BYTES: usize = 4 * (LINE_CAPACITY + 2);
const RX_FIFO_THRESHOLD_BYTES: u8 = 64;

pub struct StdioConsole {
    receiver: Option<UartRxDriver<'static>>,
}

impl StdioConsole {
    #[must_use]
    pub fn start(uart: UART0<'static>, pin: impl InputPin + 'static) -> Self {
        let config = Config {
            rx_fifo_size: RECEIVE_BYTES,
            queue_size: 0,
            event_config: EventConfig {
                rx_fifo_full: Some(RX_FIFO_THRESHOLD_BYTES),
                tx_fifo_empty: None,
                ..EventConfig::new()
            },
            ..Config::new()
        };
        let receiver = crate::ffi::console::drain(&uart)
            .and_then(|()| {
                UartRxDriver::new(
                    uart,
                    pin,
                    AnyInputPin::none(),
                    AnyOutputPin::none(),
                    &config,
                )
            })
            .inspect_err(|error| log::warn!("console receiver failed to start: {error}"))
            .ok();
        Self { receiver }
    }

    pub fn try_read(&self, buffer: &mut [u8]) -> usize {
        self.receiver
            .as_ref()
            .and_then(|rx| rx.read(buffer, NON_BLOCK).ok())
            .unwrap_or(0)
    }
}

impl ConsoleIo for StdioConsole {
    async fn read(&mut self, buffer: &mut [u8]) -> usize {
        if self.receiver.is_none() {
            return pending().await;
        }
        loop {
            let count = self.try_read(buffer);
            if count > 0 {
                return count;
            }
            Timer::after_millis(POLL_MILLISECONDS).await;
        }
    }

    fn reply(&mut self, reply: &Reply) {
        println!("{reply}");
    }
}

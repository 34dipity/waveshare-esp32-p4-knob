use crate::{
    ffi::{extconn::RadioLink, station::Station},
    order::offer,
};
use core::future::pending;
use device_runtime::ports::{WifiChange, WifiIo};
use embassy_time::Timer;
use esp_idf_svc::{
    eventloop::EspSystemEventLoop,
    hal::{
        cpu::Core,
        modem::{WifiModem, WifiModemPeripheral},
        task::thread::ThreadSpawnConfiguration,
    },
    sys::{ESP_ERR_INVALID_STATE, EspError},
    wifi::{BlockingWifi, ClientConfiguration, Configuration, EspWifi},
};
use p4knob_bsp::order::{Held as HeldOrder, Offer, Placed};
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel},
    thread,
    time::Duration,
};

const STACK_BYTES: usize = 16_384;
const QUEUE: usize = 4;
const POLL_MILLISECONDS: u64 = 50;
const WATCH: Duration = Duration::from_millis(500);
const LEAVE_LIMIT: Duration = Duration::from_secs(5);

#[expect(
    clippy::disallowed_methods,
    reason = "the shared constructor keeps the Wi-Fi driver out of the settings partition"
)]
pub fn in_memory_driver<'d>(
    modem: impl WifiModemPeripheral + 'd,
    events: EspSystemEventLoop,
) -> Result<EspWifi<'d>, EspError> {
    EspWifi::new(modem, events, None)
}

pub struct RadioParts {
    pub modem: WifiModem<'static>,
    pub events: EspSystemEventLoop,
}

enum Order {
    Join { number: u32, station: Station },
    Leave { number: u32 },
}

pub struct RadioWifi {
    orders: Option<SyncSender<Order>>,
    changes: Option<Receiver<(u32, WifiChange)>>,
    number: u32,
    owed: Option<WifiChange>,
    held: HeldOrder<u32>,
}

impl RadioWifi {
    #[must_use]
    pub fn start(parts: Option<RadioParts>) -> Self {
        let Some(parts) = parts else {
            return Self {
                orders: None,
                changes: None,
                number: 0,
                owed: None,
                held: HeldOrder::new(),
            };
        };
        let (orders, taken) = sync_channel(QUEUE);
        let (reports, changes) = sync_channel(QUEUE);
        let pinned = ThreadSpawnConfiguration {
            pin_to_core: Some(Core::Core1),
            stack_size: STACK_BYTES,
            ..ThreadSpawnConfiguration::default()
        }
        .set();
        let spawned = thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn(move || serve(parts, &taken, &reports));
        if let Err(error) = pinned.and_then(|()| ThreadSpawnConfiguration::default().set()) {
            log::warn!("radio thread takes the default spawn settings: {error}");
        }
        let started = match spawned {
            Ok(_) => Some((orders, changes)),
            Err(error) => {
                log::warn!("radio thread failed to start, so the device joins no network: {error}");
                None
            }
        };
        let (orders, changes) = started.unzip();
        Self {
            orders,
            changes,
            number: 0,
            owed: None,
            held: HeldOrder::new(),
        }
    }

    fn order_join(&mut self, number: u32, station: Station) {
        let refused = match offer(self.orders.as_ref(), Order::Join { number, station }) {
            Offer::Taken => {
                self.held.clear();
                return;
            }
            Offer::Full(_) => "the radio thread is busy",
            Offer::Gone => "the radio thread is gone",
        };
        log::warn!("wifi order dropped: {refused}");
        self.owed = Some(WifiChange::Failed);
    }

    fn retry(&mut self) {
        let orders = self.orders.as_ref();
        match self.held.retry(|number| offer_leave(orders, number)) {
            Some(Placed::Queued) => log::info!("wifi leave reached the radio thread after a wait"),
            Some(Placed::Dropped) => log::warn!("wifi order dropped: the radio thread is gone"),
            Some(Placed::Held) | None => {}
        }
    }
}

fn offer_leave(orders: Option<&SyncSender<Order>>, number: u32) -> Offer<u32> {
    match offer(orders, Order::Leave { number }) {
        Offer::Taken => Offer::Taken,
        Offer::Full(_) => Offer::Full(number),
        Offer::Gone => Offer::Gone,
    }
}

impl WifiIo for RadioWifi {
    fn present(&self) -> bool {
        self.orders.is_some()
    }

    fn join(&mut self, ssid: &[u8], passphrase: Option<&[u8]>) {
        self.number = self.number.wrapping_add(1);
        self.owed = None;
        let passphrase_length = passphrase.map_or(0, <[u8]>::len);
        log::info!(
            "wifi joins a network name of {} octets with a passphrase of {passphrase_length} characters",
            ssid.len()
        );
        match Station::new(ssid, passphrase) {
            Some(station) => self.order_join(self.number, station),
            None => {
                log::warn!(
                    "wifi can't carry a network name of {} octets with a passphrase of {passphrase_length} characters",
                    ssid.len()
                );
                self.owed = Some(WifiChange::Failed);
            }
        }
    }

    fn leave(&mut self) {
        self.number = self.number.wrapping_add(1);
        self.owed = None;
        let orders = self.orders.as_ref();
        match self
            .held
            .order(self.number, |number| offer_leave(orders, number))
        {
            Placed::Queued => {}
            Placed::Held => log::warn!("wifi leave waits, because the radio thread is busy"),
            Placed::Dropped => log::warn!("wifi order dropped: the radio thread is gone"),
        }
    }

    async fn changed(&mut self) -> WifiChange {
        loop {
            self.retry();
            if let Some(change) = self.owed.take() {
                return change;
            }
            let Some(changes) = self.changes.as_ref() else {
                return pending().await;
            };
            match changes.try_recv() {
                Ok((number, change)) if number == self.number => return change,
                Ok(_) => {}
                Err(TryRecvError::Empty) => Timer::after_millis(POLL_MILLISECONDS).await,
                Err(TryRecvError::Disconnected) => return pending().await,
            }
        }
    }
}

fn disconnect(driver: &mut BlockingWifi<EspWifi<'static>>) -> Result<(), EspError> {
    driver.wifi_mut().disconnect()?;
    driver.wifi_wait_while(|| driver.wifi().is_connected(), Some(LEAVE_LIMIT))
}

struct Radio {
    modem: Option<WifiModem<'static>>,
    events: EspSystemEventLoop,
    link: Option<RadioLink>,
    driver: Option<BlockingWifi<EspWifi<'static>>>,
}

impl Radio {
    fn join(&mut self, station: Station) -> Result<(), EspError> {
        if self.link.is_none() {
            self.link = Some(RadioLink::start()?);
            log::info!("coprocessor started");
        }
        if self.driver.is_none() {
            let modem = self
                .modem
                .take()
                .ok_or_else(EspError::from_infallible::<ESP_ERR_INVALID_STATE>)?;
            let driver = in_memory_driver(modem, self.events.clone())?;
            self.driver = Some(BlockingWifi::wrap(driver, self.events.clone())?);
        }
        let driver = self
            .driver
            .as_mut()
            .ok_or_else(EspError::from_infallible::<ESP_ERR_INVALID_STATE>)?;
        if !driver.is_started()? {
            driver.set_configuration(&Configuration::Client(ClientConfiguration::default()))?;
            driver.start()?;
        }
        if driver.is_connected()? {
            disconnect(driver)?;
        }
        station.apply()?;
        driver.connect()?;
        driver.wait_netif_up()
    }

    fn leave(&mut self) {
        if let Some(driver) = self.driver.as_mut()
            && driver.is_connected().unwrap_or(false)
            && let Err(error) = disconnect(driver)
        {
            log::warn!("wifi kept its link at a leave: {error}");
        }
    }

    fn holds(&self) -> bool {
        self.driver
            .as_ref()
            .is_some_and(|driver| driver.is_connected().unwrap_or(false))
    }
}

fn serve(parts: RadioParts, orders: &Receiver<Order>, reports: &SyncSender<(u32, WifiChange)>) {
    let RadioParts { modem, events } = parts;
    let mut radio = Radio {
        modem: Some(modem),
        events,
        link: None,
        driver: None,
    };
    let mut watched = None;
    loop {
        let order = match orders.recv_timeout(WATCH) {
            Ok(order) => order,
            Err(RecvTimeoutError::Timeout) => {
                if let Some(number) = watched
                    && !radio.holds()
                {
                    watched = None;
                    report(reports, number, WifiChange::Lost);
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        watched = None;
        match order {
            Order::Join { number, station } => match radio.join(station) {
                Ok(()) => {
                    log::info!("wifi joined its network");
                    watched = Some(number);
                    report(reports, number, WifiChange::Joined);
                }
                Err(error) => {
                    log::warn!("wifi failed to join its network: {error}");
                    report(reports, number, WifiChange::Failed);
                }
            },
            Order::Leave { number } => {
                radio.leave();
                log::info!("wifi left its network after order {number}");
            }
        }
    }
}

fn report(reports: &SyncSender<(u32, WifiChange)>, number: u32, change: WifiChange) {
    if reports.try_send((number, change)).is_err() {
        log::warn!("wifi change dropped, because the port took none of the earlier ones");
    }
}

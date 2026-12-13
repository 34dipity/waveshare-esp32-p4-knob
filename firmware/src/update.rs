use crate::ffi::{chip::ChipReport, usb::UsbDevice};
use device_core::update::Revision;
use device_runtime::ports::{UpdateFault, UpdateIo};
use embassy_time::Timer;
use esp_idf_svc::{
    hal::reset::restart,
    ota::{EspOta, SlotState},
    sys::{ESP_ERR_INVALID_STATE, ESP_ERR_TIMEOUT, EspError, OTA_WITH_SEQUENTIAL_WRITES},
};
use std::{
    sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel},
    thread,
    time::Duration,
};

const STACK_BYTES: usize = 8192;
const CONFIRMATION_WAIT: Duration = Duration::from_millis(300);
const CONFIRM_LIMIT: Duration = Duration::from_secs(2);
const SEQUENTIAL: usize = OTA_WITH_SEQUENTIAL_WRITES as usize;

enum Order {
    Begin,
    Write(Vec<u8>),
    Verify,
    Activate,
    Abandon,
    Confirm(SyncSender<Confirmed>),
}

type Outcome = Result<(), EspError>;

#[derive(Debug, Clone, Copy)]
pub struct Confirmation {
    pub state: &'static str,
    pub confirmed: bool,
}

pub type Confirmed = Result<Confirmation, EspError>;

#[derive(Clone)]
pub struct Confirmer(SyncSender<Order>);

impl Confirmer {
    pub fn confirm(&self) -> Confirmed {
        let timeout = EspError::from_infallible::<ESP_ERR_TIMEOUT>();
        let (reply, answer) = sync_channel(1);
        self.0.send(Order::Confirm(reply)).map_err(|_| timeout)?;
        answer.recv_timeout(CONFIRM_LIMIT).map_err(|_| timeout)?
    }
}

pub struct OtaSlots {
    worker: Option<(SyncSender<Order>, Receiver<Outcome>)>,
    revision: Revision,
}

impl OtaSlots {
    #[must_use]
    pub fn start(usb: Option<UsbDevice>) -> Self {
        let revision = Revision::new(ChipReport::read().revision);
        let (orders, taken) = sync_channel(1);
        let (answers, outcomes) = sync_channel(1);
        let spawned = thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn(move || serve(&taken, &answers, usb));
        let worker = match spawned {
            Ok(_) => Some((orders, outcomes)),
            Err(error) => {
                log::warn!("update thread failed to start, so the device takes no update: {error}");
                None
            }
        };
        Self { worker, revision }
    }

    #[must_use]
    pub fn confirmer(&self) -> Option<Confirmer> {
        self.worker
            .as_ref()
            .map(|(orders, _)| Confirmer(orders.clone()))
    }

    async fn order(&self, mut order: Order) -> Result<(), UpdateFault> {
        let (orders, outcomes) = self.worker.as_ref().ok_or(UpdateFault)?;
        loop {
            match orders.try_send(order) {
                Ok(()) => break,
                Err(TrySendError::Disconnected(_)) => return Err(UpdateFault),
                Err(TrySendError::Full(back)) => order = back,
            }
            Timer::after_millis(1).await;
        }
        loop {
            match outcomes.try_recv() {
                Ok(result) => return result.map_err(|_| UpdateFault),
                Err(TryRecvError::Disconnected) => return Err(UpdateFault),
                Err(TryRecvError::Empty) => Timer::after_millis(1).await,
            }
        }
    }
}

impl UpdateIo for OtaSlots {
    fn revision(&self) -> Revision {
        self.revision
    }

    async fn begin(&mut self, length: u32) -> Result<(), UpdateFault> {
        log::info!("update opens an image of {length} bytes");
        self.order(Order::Begin).await
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), UpdateFault> {
        self.order(Order::Write(bytes.to_vec())).await
    }

    async fn verify(&mut self) -> Result<(), UpdateFault> {
        self.order(Order::Verify).await
    }
    async fn activate(&mut self) -> Result<(), UpdateFault> {
        self.order(Order::Activate).await
    }

    async fn abandon(&mut self) {
        let _abandoned = self.order(Order::Abandon).await;
    }

    async fn boot(&mut self) {
        log::info!("update finished, so the chip restarts into the new image");
        Timer::after_millis(CONFIRMATION_WAIT.as_millis() as u64).await;
        restart();
    }
}

fn serve(orders: &Receiver<Order>, outcomes: &SyncSender<Outcome>, usb: Option<UsbDevice>) {
    let mut ota = match EspOta::new() {
        Ok(ota) => ota,
        Err(error) => {
            log::warn!("update API failed to start, so each update fails: {error}");
            for order in orders {
                match order {
                    Order::Confirm(reply) => reply_to(&reply, Err(error)),
                    Order::Begin
                    | Order::Write(_)
                    | Order::Verify
                    | Order::Activate
                    | Order::Abandon => {
                        answer(outcomes, Err(error));
                    }
                }
            }
            return;
        }
    };
    let mut next = orders.recv().ok();
    while let Some(order) = next {
        next = match order {
            Order::Begin => session(&mut ota, orders, outcomes, usb),
            Order::Write(_) | Order::Verify | Order::Activate => {
                answer(
                    outcomes,
                    Err(EspError::from_infallible::<ESP_ERR_INVALID_STATE>()),
                );
                orders.recv().ok()
            }
            Order::Abandon => {
                answer(outcomes, Ok(()));
                orders.recv().ok()
            }
            Order::Confirm(reply) => {
                reply_to(&reply, confirm(&mut ota));
                orders.recv().ok()
            }
        };
    }
}

fn confirm(ota: &mut EspOta) -> Confirmed {
    let state = ota.get_running_slot()?.state;
    let word = match state {
        SlotState::Valid => "valid",
        SlotState::Unverified => "unverified",
        SlotState::Invalid => "invalid",
        SlotState::Factory => "factory",
        SlotState::Unknown => "unknown",
    };
    let confirmed = state == SlotState::Unverified;
    if confirmed {
        ota.mark_running_slot_valid()?;
    }
    Ok(Confirmation {
        state: word,
        confirmed,
    })
}

fn session(
    ota: &mut EspOta,
    orders: &Receiver<Order>,
    outcomes: &SyncSender<Outcome>,
    usb: Option<UsbDevice>,
) -> Option<Order> {
    let Some(departure) = usb.and_then(|device| device.serial_epoch()) else {
        answer(
            outcomes,
            Err(EspError::from_infallible::<ESP_ERR_INVALID_STATE>()),
        );
        return orders.recv().ok();
    };
    let confirmed = confirm(ota);
    if let Err(error) = confirmed {
        log::warn!("running image stays unconfirmed before an update: {error}");
    }
    let mut update = match ota.initiate_update_with_known_size(SEQUENTIAL) {
        Ok(update) => update,
        Err(error) => {
            answer(outcomes, Err(error));
            return orders.recv().ok();
        }
    };
    answer(outcomes, Ok(()));
    loop {
        match orders.recv().ok()? {
            Order::Write(bytes) => answer(outcomes, update.write(&bytes)),
            Order::Activate => return Some(Order::Activate),
            Order::Verify => {
                let verified = match update.finish() {
                    Ok(verified) => verified,
                    Err(error) => {
                        answer(outcomes, Err(error));
                        return orders.recv().ok();
                    }
                };
                answer(outcomes, Ok(()));
                loop {
                    match orders.recv().ok()? {
                        Order::Confirm(reply) => reply_to(&reply, confirmed),
                        Order::Activate => {
                            let current =
                                usb.and_then(|device| device.serial_epoch()) == Some(departure);
                            let result = if current {
                                verified.activate()
                            } else {
                                Err(EspError::from_infallible::<ESP_ERR_INVALID_STATE>())
                            };
                            answer(outcomes, result);
                            return orders.recv().ok();
                        }
                        order @ (Order::Begin
                        | Order::Write(_)
                        | Order::Verify
                        | Order::Abandon) => return Some(order),
                    }
                }
            }
            Order::Abandon => {
                drop(update);
                answer(outcomes, Ok(()));
                return orders.recv().ok();
            }
            Order::Begin => return Some(Order::Begin),
            Order::Confirm(reply) => reply_to(&reply, confirmed),
        }
    }
}

fn answer(outcomes: &SyncSender<Outcome>, outcome: Outcome) {
    if let Err(error) = &outcome {
        log::warn!("update order failed: {error}");
    }
    if outcomes.send(outcome).is_err() {
        log::warn!("update port left before the outcome of its order");
    }
}

fn reply_to(reply: &SyncSender<Confirmed>, outcome: Confirmed) {
    if reply.send(outcome).is_err() {
        log::warn!("the thread that asked for a confirmation left before its outcome");
    }
}

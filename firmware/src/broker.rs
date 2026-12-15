use crate::order::offer;
use core::future::pending;
use device_core::mqtt::UNAVAILABLE;
use device_runtime::ports::{BrokerChange, BrokerFault, BrokerIo, Connection, Delivery, Publish};
use device_sockets::{
    broker::{self, Event, Worker},
    broker_wire::Connect,
};
use embassy_time::Timer;
use esp_idf_svc::{
    hal::{cpu::Core, task::thread::ThreadSpawnConfiguration},
    sys::{self, EspError},
};
use p4knob_bsp::order::{Held as HeldOrder, Placed};
use std::{
    net::TcpStream,
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel},
    thread,
    time::Duration,
};

const STACK_BYTES: usize = 8_192;
const QUEUE: usize = 8;
const POLL_MILLISECONDS: u64 = 50;
const WAIT: Duration = Duration::from_millis(50);

struct Start {
    number: u32,
    host: String,
    port: u16,
    client: String,
    user: Option<String>,
    password: Option<String>,
    will: String,
    status: String,
}

impl Drop for Start {
    fn drop(&mut self) {
        if let Some(password) = self.password.take() {
            password.into_bytes().fill(0);
        }
    }
}

enum Order {
    Start(Start),
    Stop,
    Publish {
        topic: String,
        payload: Vec<u8>,
        once: bool,
        retain: bool,
    },
}

struct Held {
    start: Start,
    client: Worker<TcpStream>,
}

pub struct EspBroker {
    chip: [u8; 6],
    orders: Option<SyncSender<Order>>,
    changes: Option<Receiver<(u32, BrokerChange)>>,
    number: u32,
    connected: bool,
    held: HeldOrder<Order>,
}

impl EspBroker {
    #[must_use]
    pub fn start(chip: [u8; 6]) -> Self {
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
            .spawn(move || serve(&taken, &reports));
        if let Err(error) = pinned.and_then(|()| ThreadSpawnConfiguration::default().set()) {
            log::warn!("broker thread takes the default spawn settings: {error}");
        }
        let started = match spawned {
            Ok(_) => Some((orders, changes)),
            Err(error) => {
                log::warn!("broker thread failed to start, so the dial reaches no broker: {error}");
                None
            }
        };
        let (orders, changes) = started.unzip();
        Self {
            chip,
            orders,
            changes,
            number: 0,
            connected: false,
            held: HeldOrder::new(),
        }
    }

    pub fn diagnostic(url: &str) -> Result<Self, EspError> {
        let config = broker::diagnostic(url)
            .ok_or_else(EspError::from_infallible::<{ sys::ESP_ERR_INVALID_ARG }>)?;
        let mut worker = Self::start([0; 6]);
        if worker.orders.is_none() {
            return Err(EspError::from_infallible::<{ sys::ESP_ERR_NO_MEM }>());
        }
        let client = format!("probe{:x}", crate::time::now().0);
        BrokerIo::start(
            &mut worker,
            &Connection {
                broker: config.reveal(),
                client: &client,
                will: "",
                status: "",
            },
        );
        Ok(worker)
    }

    fn control(&mut self, order: Order) {
        let orders = self.orders.as_ref();
        match self.held.order(order, |order| offer(orders, order)) {
            Placed::Queued => {}
            Placed::Held => log::warn!("broker order waits, because the thread is busy"),
            Placed::Dropped => log::warn!("broker thread took no order"),
        }
    }

    fn retry(&mut self) {
        let orders = self.orders.as_ref();
        match self.held.retry(|order| offer(orders, order)) {
            Some(Placed::Queued) => log::info!("broker order reached the thread after a wait"),
            Some(Placed::Dropped) => log::warn!("broker thread took no order"),
            Some(Placed::Held) | None => {}
        }
    }
}

impl BrokerIo for EspBroker {
    fn chip(&self) -> [u8; 6] {
        self.chip
    }

    fn start(&mut self, connection: &Connection<'_>) {
        self.number = self.number.wrapping_add(1);
        self.connected = false;
        let fields = &connection.broker;
        log::info!(
            "broker client starts host={} port={} user={:?} password={:?}",
            fields.host.len(),
            fields.port,
            fields.user.map(str::len),
            fields.password.map(str::len)
        );
        self.control(Order::Start(Start {
            number: self.number,
            host: fields.host.to_owned(),
            port: fields.port,
            client: connection.client.to_owned(),
            user: fields.user.map(str::to_owned),
            password: fields.password.map(str::to_owned),
            will: connection.will.to_owned(),
            status: connection.status.to_owned(),
        }));
    }

    fn stop(&mut self) {
        self.number = self.number.wrapping_add(1);
        self.connected = false;
        self.control(Order::Stop);
    }

    fn publish(&mut self, message: &Publish<'_>) -> Result<(), BrokerFault> {
        if !self.connected {
            return Err(BrokerFault);
        }

        self.orders
            .as_ref()
            .ok_or(BrokerFault)?
            .try_send(Order::Publish {
                topic: message.topic.to_owned(),
                payload: message.payload.to_vec(),
                once: message.delivery == Delivery::AtLeastOnce,
                retain: message.retain,
            })
            .map_err(|_| BrokerFault)
    }

    async fn changed(&mut self) -> BrokerChange {
        loop {
            self.retry();
            let Some(changes) = self.changes.as_ref() else {
                return pending().await;
            };
            match changes.try_recv() {
                Ok((number, change)) if number == self.number => {
                    match change {
                        BrokerChange::Connected => self.connected = true,
                        BrokerChange::Disconnected => self.connected = false,
                        BrokerChange::Assistant(_) => {}
                    }
                    return change;
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => Timer::after_millis(POLL_MILLISECONDS).await,
                Err(TryRecvError::Disconnected) => return pending().await,
            }
        }
    }
}

fn now() -> Duration {
    Duration::from_micros(crate::time::now().0)
}

impl Held {
    fn report(&self, changes: &SyncSender<(u32, BrokerChange)>, change: BrokerChange) {
        if self.start.status.is_empty() {
            println!("mqtt {change:?}");
        } else {
            let _ = changes.send((self.start.number, change));
        }
    }

    fn poll(&mut self, changes: &SyncSender<(u32, BrokerChange)>) {
        let start = &self.start;
        let at = now();
        let change = match self.client.poll(at, || {
            crate::initialize_network_stack()?;
            broker::connect(
                &start.host,
                start.port,
                &Connect {
                    client: &start.client,
                    will_topic: &start.will,
                    will_payload: UNAVAILABLE.as_bytes(),
                    user: start.user.as_deref(),
                    password: start.password.as_deref(),
                    keep_alive: 120,
                },
                &start.status,
                at,
            )
        }) {
            Ok(Some(Event::Connected)) => BrokerChange::Connected,
            Ok(Some(Event::Assistant(status))) => BrokerChange::Assistant(status),
            Ok(None) => return,
            Err(error) => {
                log::warn!("broker connection failed: {error}");
                BrokerChange::Disconnected
            }
        };
        self.report(changes, change);
    }
}

fn end(held: Option<Held>) {
    if let Some(active) = held
        && let Err(error) = active.client.stop(now())
    {
        log::warn!("broker disconnect failed: {error}");
    }
}

fn serve(orders: &Receiver<Order>, changes: &SyncSender<(u32, BrokerChange)>) {
    let mut held: Option<Held> = None;
    loop {
        match orders.recv_timeout(WAIT) {
            Ok(Order::Start(start)) => {
                end(held.take());
                held = Some(Held {
                    start,
                    client: Worker::default(),
                });
            }
            Ok(Order::Stop) => end(held.take()),
            Ok(Order::Publish {
                topic,
                payload,
                once,
                retain,
            }) => {
                if let Some(current) = held.as_mut()
                    && let Err(error) =
                        current
                            .client
                            .publish(&topic, &payload, once, retain, now())
                {
                    log::warn!("broker publish failed: {error}");
                    current.report(changes, BrokerChange::Disconnected);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                end(held);
                return;
            }
        }
        if let Some(current) = held.as_mut() {
            current.poll(changes);
        }
    }
}

use crate::order::offer;
use core::future::pending;
use device_core::mqtt::{Status, UNAVAILABLE};
use device_runtime::ports::{BrokerChange, BrokerFault, BrokerIo, Connection, Delivery, Publish};
use embassy_time::Timer;
use esp_idf_svc::{
    hal::{cpu::Core, task::thread::ThreadSpawnConfiguration},
    mqtt::client::{EspMqttClient, EventPayload, LwtConfiguration, MqttClientConfiguration, QoS},
};
use p4knob_bsp::order::{Held as HeldOrder, Placed};
use std::{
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
    url: String,
    client: String,
    user: Option<String>,
    password: Option<String>,
    will: String,
    status: String,
}

enum Order {
    Start(Start),
    Stop,
    Publish {
        topic: String,
        payload: Vec<u8>,
        qos: QoS,
        retain: bool,
    },
}

#[derive(Clone, Copy)]
enum Heard {
    Connected(u32),
    Disconnected(u32),
    Assistant(u32, Status),
}

impl Heard {
    const fn number(self) -> u32 {
        match self {
            Self::Connected(number) | Self::Disconnected(number) | Self::Assistant(number, _) => {
                number
            }
        }
    }
}

struct Held {
    client: EspMqttClient<'static>,
    number: u32,
    status: String,
    will: String,
    connected: bool,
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
            url: format!("mqtt://{}:{}", fields.host, fields.port),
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
        let qos = match message.delivery {
            Delivery::AtMostOnce => QoS::AtMostOnce,
            Delivery::AtLeastOnce => QoS::AtLeastOnce,
        };
        self.orders
            .as_ref()
            .ok_or(BrokerFault)?
            .try_send(Order::Publish {
                topic: message.topic.to_owned(),
                payload: message.payload.to_vec(),
                qos,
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

fn serve(orders: &Receiver<Order>, changes: &SyncSender<(u32, BrokerChange)>) {
    let (reporter, heard) = sync_channel(QUEUE);
    let mut held: Option<Held> = None;
    loop {
        match orders.recv_timeout(WAIT) {
            Ok(Order::Start(start)) => {
                end(held.take());
                held = connect(start, &reporter);
            }
            Ok(Order::Stop) => end(held.take()),
            Ok(Order::Publish {
                topic,
                payload,
                qos,
                retain,
            }) => {
                if let Some(Held { client, .. }) = held.as_mut()
                    && let Err(error) = client.publish(&topic, qos, retain, &payload)
                {
                    log::warn!("broker client took no message: {error}");
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                end(held.take());
                return;
            }
        }
        while let Ok(report) = heard.try_recv() {
            let Some(current) = held.as_mut() else {
                continue;
            };
            if Heard::number(report) != current.number {
                continue;
            }
            let change = match report {
                Heard::Connected(number) => {
                    current.connected = true;
                    if let Err(error) = current.client.subscribe(&current.status, QoS::AtMostOnce) {
                        log::warn!("broker client took no subscription: {error}");
                    }
                    (number, BrokerChange::Connected)
                }
                Heard::Disconnected(number) => {
                    current.connected = false;
                    (number, BrokerChange::Disconnected)
                }
                Heard::Assistant(number, status) => (number, BrokerChange::Assistant(status)),
            };
            if changes.try_send(change).is_err() {
                log::warn!("broker port took no change");
            }
        }
    }
}

fn end(held: Option<Held>) {
    let Some(mut held) = held else {
        return;
    };
    if held.connected
        && let Err(error) =
            held.client
                .publish(&held.will, QoS::AtLeastOnce, true, UNAVAILABLE.as_bytes())
    {
        log::warn!("broker client took no last word: {error}");
    }
}

fn connect(start: Start, reporter: &SyncSender<Heard>) -> Option<Held> {
    let Start {
        number,
        url,
        client,
        user,
        password,
        will,
        status,
    } = start;
    let made = {
        let configuration = MqttClientConfiguration {
            client_id: Some(&client),
            username: user.as_deref(),
            password: password.as_deref(),
            lwt: Some(LwtConfiguration {
                topic: &will,
                payload: UNAVAILABLE.as_bytes(),
                qos: QoS::AtLeastOnce,
                retain: true,
            }),
            ..MqttClientConfiguration::default()
        };
        let reports = reporter.clone();
        let topic = status.clone();
        EspMqttClient::new_cb(&url, &configuration, move |event| {
            let report = match event.payload() {
                EventPayload::Connected(_) => Some(Heard::Connected(number)),
                EventPayload::Disconnected => Some(Heard::Disconnected(number)),
                EventPayload::Received {
                    topic: Some(received),
                    data,
                    ..
                } if received == topic => {
                    Status::parse(data).map(|status| Heard::Assistant(number, status))
                }
                EventPayload::BeforeConnect
                | EventPayload::Subscribed(_)
                | EventPayload::Unsubscribed(_)
                | EventPayload::Published(_)
                | EventPayload::Received { .. }
                | EventPayload::Deleted(_)
                | EventPayload::Error(_) => None,
            };
            if let Some(report) = report
                && reports.try_send(report).is_err()
            {
                log::warn!("broker thread took no report of the client");
            }
        })
    };
    if let Some(password) = password {
        password.into_bytes().fill(0);
    }
    match made {
        Ok(client) => Some(Held {
            client,
            number,
            status,
            will,
            connected: false,
        }),
        Err(error) => {
            log::warn!("broker client failed to start: {error}");
            None
        }
    }
}

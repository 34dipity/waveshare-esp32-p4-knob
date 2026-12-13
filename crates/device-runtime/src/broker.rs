use crate::{
    ports::{BrokerChange, BrokerIo, BrokerStore, Connection, Delivery, Publish},
    state::System,
};
use core::convert::Infallible;
use device_core::{
    broker::{self, Broker, RECORD_CAPACITY},
    mqtt::{
        AVAILABLE, ClientPhase, Device, EVENT_CAPACITY, EventType, NodeName, Room, STATUS_TOPIC,
        Session, SessionAsk, SessionEvent, Status, TOPIC_CAPACITY, UNAVAILABLE,
    },
};
use embassy_futures::select::{Either4, select4};

pub const ANNOUNCE_BYTES: usize = 640;

const FIRMWARE: &str = env!("CARGO_PKG_VERSION");

pub struct BrokerPorts<'a, S, C> {
    pub store: &'a S,
    pub client: C,
}

fn kept(store: &impl BrokerStore) -> Option<Broker> {
    let mut record = [0; RECORD_CAPACITY];
    let decoded = store
        .load(&mut record)
        .ok()
        .and_then(|length| record.get(..length))
        .and_then(|bytes| broker::decode(bytes).ok());
    record.fill(0);
    decoded
}

struct Topic {
    bytes: [u8; TOPIC_CAPACITY],
    length: usize,
}

impl Topic {
    fn written(write: impl FnOnce(&mut [u8]) -> Result<usize, Room>) -> Self {
        let mut bytes = [0; TOPIC_CAPACITY];
        let length = write(&mut bytes).unwrap_or(0);
        Self { bytes, length }
    }

    fn as_str(&self) -> &str {
        self.bytes
            .get(..self.length)
            .and_then(|bytes| core::str::from_utf8(bytes).ok())
            .unwrap_or_default()
    }
}

fn start(store: &impl BrokerStore, client: &mut impl BrokerIo, node: &NodeName) -> bool {
    let Some(kept) = kept(store) else {
        return false;
    };
    let will = Topic::written(|out| node.id().availability_topic(out));
    client.start(&Connection {
        broker: kept.reveal(),
        client: node.id().as_str(),
        will: will.as_str(),
        status: STATUS_TOPIC,
    });
    true
}

fn leave(client: &mut impl BrokerIo, node: &NodeName, was: ClientPhase) {
    if was == ClientPhase::Connected {
        let availability = Topic::written(|out| node.id().availability_topic(out));
        let _ = client.publish(&Publish {
            topic: availability.as_str(),
            payload: UNAVAILABLE.as_bytes(),
            delivery: Delivery::AtLeastOnce,
            retain: true,
        });
    }
    client.stop();
}

fn announce(client: &mut impl BrokerIo, node: &NodeName, out: &mut [u8; ANNOUNCE_BYTES]) {
    let device = Device {
        node: node.id(),
        name: node.device(),
        firmware: FIRMWARE,
    };
    let discovery = Topic::written(|topic| node.id().discovery_topic(topic));
    if let Ok(length) = device.discovery_payload(out) {
        let _ = client.publish(&Publish {
            topic: discovery.as_str(),
            payload: out.get(..length).unwrap_or_default(),
            delivery: Delivery::AtLeastOnce,
            retain: false,
        });
    }
    let availability = Topic::written(|topic| node.id().availability_topic(topic));
    let _ = client.publish(&Publish {
        topic: availability.as_str(),
        payload: AVAILABLE.as_bytes(),
        delivery: Delivery::AtLeastOnce,
        retain: true,
    });
}

fn publish_event(client: &mut impl BrokerIo, node: &NodeName, event: EventType) {
    let state = Topic::written(|topic| node.id().state_topic(topic));
    let mut payload = [0; EVENT_CAPACITY];
    if let Ok(length) = event.payload(&mut payload) {
        let _ = client.publish(&Publish {
            topic: state.as_str(),
            payload: payload.get(..length).unwrap_or_default(),
            delivery: Delivery::AtMostOnce,
            retain: false,
        });
    }
}

pub async fn broker_task(
    system: &System,
    ports: BrokerPorts<'_, impl BrokerStore, impl BrokerIo>,
    out: &mut [u8; ANNOUNCE_BYTES],
) -> Infallible {
    let BrokerPorts { store, mut client } = ports;
    let node = NodeName::of(client.chip());
    let mut session = Session::START;
    let mut event = kept(store).map(|_| SessionEvent::Kept);
    loop {
        while let Some(happened) = event.take() {
            let was = session.phase();
            let (next, ask) = session.take(happened);
            session = next;
            match ask {
                Some(SessionAsk::Start) => {
                    if !start(store, &mut client, &node) {
                        event = Some(SessionEvent::Forgotten);
                    }
                }
                Some(SessionAsk::Restart) => {
                    leave(&mut client, &node, was);
                    if !start(store, &mut client, &node) {
                        event = Some(SessionEvent::Forgotten);
                    }
                }
                Some(SessionAsk::Stop) => leave(&mut client, &node, was),
                Some(SessionAsk::Announce) => announce(&mut client, &node, out),
                None => {}
            }
        }
        system.broker.set(session.phase());
        event = match select4(
            client.changed(),
            system.brokers.wait(),
            system.online.wait(),
            system.assistant.receive(),
        )
        .await
        {
            Either4::First(BrokerChange::Connected) => Some(SessionEvent::Connected),
            Either4::First(BrokerChange::Disconnected) => Some(SessionEvent::Disconnected),
            Either4::First(BrokerChange::Assistant(Status::Online)) => {
                Some(SessionEvent::AssistantOnline)
            }
            Either4::First(BrokerChange::Assistant(Status::Offline)) => None,
            Either4::Second(()) => Some(if kept(store).is_some() {
                SessionEvent::Kept
            } else {
                SessionEvent::Forgotten
            }),
            Either4::Third(up) => Some(if up {
                SessionEvent::LinkUp
            } else {
                SessionEvent::LinkDown
            }),
            Either4::Fourth(published) => {
                if session.phase() == ClientPhase::Connected {
                    publish_event(&mut client, &node, published);
                }
                None
            }
        };
    }
}

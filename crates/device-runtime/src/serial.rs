use crate::{
    ports::{BrokerStore, ByteLink, CredentialsStore, LinkLost, ProfileStore, Timebase, UpdateIo},
    slots::{HostMemory, Restart, Slots},
    state::{HostAsk, System},
};
use device_core::{
    app::Event,
    binding::Name,
    broker,
    diagnostics::LinkCounters,
    host::{Dial, DialEvent, Gauge, GaugeLabel, Gauges},
    profile::{self, RECORD_CAPACITY},
    update::{self, Transfer, TransferFault},
    wifi,
};
use embassy_futures::select::{Either3, select3};
use host_link::{
    frame::{self, Decoder, Feed},
    message::{
        self, BROKER_LIMIT, CHUNK_LIMIT, CREDENTIALS_LIMIT, DIAL_LABEL_LIMIT, GAUGE_LABEL_LIMIT,
        GAUGES_LIMIT, GaugeList, Kind, Message, MessageFault, Refusal, Slot,
    },
};
use pcf85063::Kept;

const _: () = assert!(
    wifi::RECORD_CAPACITY <= CREDENTIALS_LIMIT,
    "a host message has to carry the longest credentials record"
);

const _: () = assert!(
    broker::RECORD_CAPACITY <= BROKER_LIMIT,
    "a host message has to carry the longest broker record"
);

const _: () = assert!(
    DIAL_LABEL_LIMIT == Name::CAPACITY && GAUGE_LABEL_LIMIT == GaugeLabel::CAPACITY,
    "a host message carries each label that the core takes and no longer one"
);

const _: () = assert!(
    GAUGES_LIMIT == Gauges::MOST,
    "a host message carries as many gauges as the core takes"
);

const _: () = assert!(
    update::PREFIX_BYTES <= CHUNK_LIMIT,
    "the first chunk has to carry the bytes that the update check reads"
);

fn tally(system: &System, change: impl FnOnce(&mut LinkCounters)) {
    let mut counters = system.link.get();
    change(&mut counters);
    system.link.set(counters);
}

const FIRMWARE: &[u8] = concat!("knob ", env!("CARGO_PKG_VERSION")).as_bytes();
const CHUNK: usize = 64;

enum Answer<'r> {
    Nothing,
    Reply(Message<'r>),
    Select(u8),
    Volume(u8),
    Time { seconds: u64, offset_minutes: i16 },
    Restart(Message<'r>),
    Boot(Message<'r>),
    Dial(Dial),
    Event(Event),
}

const fn refused(kind: Kind, reason: Refusal) -> Answer<'static> {
    Answer::Reply(Message::Refused { kind, reason })
}

const fn reason(fault: TransferFault) -> Refusal {
    match fault {
        TransferFault::Prefix { .. } | TransferFault::Long { .. } | TransferFault::Short { .. } => {
            Refusal::Length
        }
        TransferFault::Order { .. } => Refusal::Order,
        TransferFault::Image(_) => Refusal::Image,
    }
}

fn gauges_of(list: GaugeList<'_>) -> Option<Gauges> {
    let mut given = list.gauges();
    let first = given.next()?;
    let first = Gauge::new(first.label, first.percent.percent())?;
    let mut held = [first; Gauges::MOST];
    let mut count = 1;
    for (place, gauge) in held.iter_mut().skip(1).zip(given) {
        *place = Gauge::new(gauge.label, gauge.percent.percent())?;
        count += 1;
    }
    Gauges::new(held.get(..count)?)
}

struct Updating<U> {
    port: U,
    open: Option<Transfer>,
}

impl<U: UpdateIo> Updating<U> {
    async fn open(&mut self, length: u32) -> Answer<'static> {
        self.abandon().await;
        let Ok(transfer) = Transfer::open(length) else {
            return refused(Kind::Update, Refusal::Length);
        };
        if self.port.begin(length).await.is_err() {
            return refused(Kind::Update, Refusal::Store);
        }
        self.open = Some(transfer);
        Answer::Reply(Message::Opened)
    }

    async fn take(&mut self, offset: u32, chunk: &[u8]) -> Answer<'static> {
        let Some(transfer) = self.open else {
            return refused(Kind::Chunk, Refusal::Closed);
        };
        let next = match transfer.take(offset, chunk, self.port.revision()) {
            Ok(next) => next,
            Err(fault) => return refused(Kind::Chunk, reason(fault)),
        };
        if self.port.write(chunk).await.is_err() {
            self.abandon().await;
            return refused(Kind::Chunk, Refusal::Store);
        }
        self.open = Some(next);
        Answer::Reply(Message::Taken { end: next.taken() })
    }

    async fn finish(&mut self, serial: &impl ByteLink) -> Answer<'static> {
        let Some(transfer) = self.open else {
            return refused(Kind::Finish, Refusal::Closed);
        };
        let complete = match transfer.finish() {
            Ok(complete) => complete,
            Err(fault) => return refused(Kind::Finish, reason(fault)),
        };
        let verified = self.port.verify().await.is_ok();
        if !complete.can_activate(verified, serial.current()) || self.port.activate().await.is_err()
        {
            self.abandon().await;
            return refused(Kind::Finish, Refusal::Store);
        }
        self.open = None;
        Answer::Boot(Message::Updated)
    }

    async fn abandon(&mut self) {
        if self.open.take().is_some() {
            self.port.abandon().await;
        }
    }
}

fn answer<'r>(
    message: Message<'_>,
    system: &System,
    slots: Slots<'_>,
    store: &mut impl ProfileStore,
    secrets: &Secrets<impl CredentialsStore, impl BrokerStore>,
    record: &'r mut [u8; RECORD_CAPACITY],
) -> Answer<'r> {
    match message {
        Message::Hello => Answer::Reply(Message::Welcome {
            active: Slot::new(system.active.get()).unwrap_or(Slot::FIRST),
            filled: slots.filled(),
            firmware: FIRMWARE,
        }),
        Message::Select { slot } => {
            if slots.get(slot.index()).is_some() {
                Answer::Select(slot.index())
            } else {
                refused(Kind::Select, Refusal::Slot)
            }
        }
        Message::Read { slot } => {
            let length = slots
                .get(slot.index())
                .and_then(|profile| profile::encode(profile, record).ok());
            match length.and_then(|length| record.get(..length)) {
                Some(record) => Answer::Reply(Message::Record { slot, record }),
                None => refused(Kind::Read, Refusal::Slot),
            }
        }
        Message::Write {
            slot,
            record: written,
        } => {
            if profile::decode(written).is_err() {
                refused(Kind::Write, Refusal::Record)
            } else if store.save(slot.index(), written).is_err() {
                refused(Kind::Write, Refusal::Store)
            } else {
                Answer::Restart(Message::Written { slot })
            }
        }
        Message::Volume { level, muted } => Answer::Volume(if muted { 0 } else { level.percent() }),
        Message::Time { seconds, offset } => Answer::Time {
            seconds,
            offset_minutes: offset.minutes(),
        },
        Message::Credentials { record: given } => {
            if wifi::decode(given.bytes()).is_err() {
                refused(Kind::Credentials, Refusal::Record)
            } else if secrets.credentials.keep(given.bytes()).is_err() {
                refused(Kind::Credentials, Refusal::Store)
            } else {
                system.credentials.signal(());
                Answer::Reply(Message::Kept)
            }
        }
        Message::Forget => {
            if secrets.credentials.forget().is_err() {
                refused(Kind::Forget, Refusal::Store)
            } else {
                system.credentials.signal(());
                Answer::Reply(Message::Forgotten)
            }
        }
        Message::Broker { record: given } => {
            if broker::decode(given.bytes()).is_err() {
                refused(Kind::Broker, Refusal::Record)
            } else if secrets.brokers.keep(given.bytes()).is_err() {
                refused(Kind::Broker, Refusal::Store)
            } else {
                system.brokers.signal(());
                Answer::Reply(Message::Kept)
            }
        }
        Message::ForgetBroker => {
            if secrets.brokers.forget().is_err() {
                refused(Kind::ForgetBroker, Refusal::Store)
            } else {
                system.brokers.signal(());
                Answer::Reply(Message::Forgotten)
            }
        }
        Message::Dial {
            lowest,
            highest,
            value,
            label,
        } => match Dial::new(label.bytes(), lowest, highest, value) {
            Ok(dial) => Answer::Dial(dial),
            Err(_) => refused(Kind::Dial, Refusal::Dial),
        },
        Message::Set { value } => Answer::Event(Event::DialSet(value)),
        Message::Close => Answer::Event(Event::DialClosed),
        Message::Gauges { gauges } => match gauges_of(gauges) {
            Some(gauges) => {
                system.gauges.set(system.gauges.get().given(gauges));
                Answer::Nothing
            }
            None => refused(Kind::Gauges, Refusal::Gauge),
        },
        Message::Update { .. }
        | Message::Chunk { .. }
        | Message::Finish
        | Message::Welcome { .. }
        | Message::Record { .. }
        | Message::Action { .. }
        | Message::Written { .. }
        | Message::Refused { .. }
        | Message::Kept
        | Message::Forgotten
        | Message::Opened
        | Message::Taken { .. }
        | Message::Updated
        | Message::Shown
        | Message::Turned { .. }
        | Message::Tapped { .. }
        | Message::Closed => refused(message.kind(), Refusal::Unexpected),
    }
}

struct Secrets<C, R> {
    credentials: C,
    brokers: R,
}

pub struct HostPorts<B, P, C, R, U> {
    pub serial: B,
    pub profiles: P,
    pub credentials: C,
    pub brokers: R,
    pub update: U,
}

async fn send(
    serial: &mut impl ByteLink,
    message: &Message<'_>,
    payload: &mut [u8],
    out: &mut [u8],
) -> Result<(), LinkLost> {
    let Ok(length) = message.encode(payload) else {
        return Ok(());
    };
    let Ok(framed) = frame::encode(payload.get(..length).unwrap_or_default(), out) else {
        return Ok(());
    };
    serial.write(out.get(..framed).unwrap_or_default()).await
}

pub async fn serial_task(
    system: &System,
    time: &impl Timebase,
    ports: HostPorts<
        impl ByteLink,
        impl ProfileStore,
        impl CredentialsStore,
        impl BrokerStore,
        impl UpdateIo,
    >,
    slots: Slots<'_>,
    memory: HostMemory<'_>,
) -> Restart {
    let HostPorts {
        mut serial,
        profiles: mut store,
        credentials,
        brokers,
        update,
    } = ports;
    let secrets = Secrets {
        credentials,
        brokers,
    };
    let mut updating = Updating {
        port: update,
        open: None,
    };
    let HostMemory {
        frame,
        out,
        payload,
        record,
    } = memory;
    let mut decoder = Decoder::new(frame);
    let mut chunk = [0; CHUNK];
    loop {
        let waited = select3(
            serial.read(&mut chunk),
            system.asks.receive(),
            system.dial_closed.wait(),
        )
        .await;
        let count = match waited {
            Either3::First(Ok(count)) => count,
            Either3::First(Err(LinkLost)) => {
                decoder.reset();
                updating.abandon().await;
                tally(system, |counters| {
                    counters.departures = counters.departures.saturating_add(1);
                });
                system.gauges.set(system.gauges.get().left());
                system.events.send(Event::HostLeft).await;
                continue;
            }
            Either3::Second(ask) => {
                let told = match ask {
                    HostAsk::Action(id) => Message::Action { id },
                    HostAsk::Dial(DialEvent::Turned { clockwise, value }) => {
                        Message::Turned { clockwise, value }
                    }
                    HostAsk::Dial(DialEvent::Tapped { value }) => Message::Tapped { value },
                };
                let _gone = send(&mut serial, &told, payload, out).await;
                continue;
            }
            Either3::Third(()) => {
                let _gone = send(&mut serial, &Message::Closed, payload, out).await;
                continue;
            }
        };
        for &byte in chunk.get(..count).unwrap_or_default() {
            let bytes = match decoder.feed(byte) {
                Feed::Pending => continue,
                Feed::Fault(_) => {
                    tally(system, |counters| {
                        counters.refused = counters.refused.saturating_add(1);
                    });
                    continue;
                }
                Feed::Frame(bytes) => bytes,
            };
            tally(system, |counters| {
                counters.frames = counters.frames.saturating_add(1);
            });
            if !serial.current() {
                updating.abandon().await;
                decoder.reset();
                break;
            }
            let decoded = message::decode(bytes);
            if decoded.is_err() {
                tally(system, |counters| {
                    counters.refused = counters.refused.saturating_add(1);
                });
            }
            let next = match decoded {
                Ok(Message::Update { length }) => updating.open(length).await,
                Ok(Message::Chunk { offset, bytes }) => updating.take(offset, bytes.bytes()).await,
                Ok(Message::Finish) => updating.finish(&serial).await,
                Ok(message) => answer(message, system, slots, &mut store, &secrets, record),
                Err(MessageFault::Format(_)) => refused(Kind::Hello, Refusal::Format),
                Err(
                    MessageFault::Empty
                    | MessageFault::Kind(_)
                    | MessageFault::Length { .. }
                    | MessageFault::Field { .. },
                ) => Answer::Nothing,
            };
            if !serial.current() && !matches!(next, Answer::Boot(_) | Answer::Restart(_)) {
                updating.abandon().await;
                decoder.reset();
                break;
            }
            match next {
                Answer::Nothing => {}
                Answer::Reply(reply) => {
                    let _gone = send(&mut serial, &reply, payload, out).await;
                }
                Answer::Select(slot) => {
                    system.active.set(slot);
                    system.selections.signal(slot);
                }
                Answer::Volume(percent) => system.volumes.signal(percent),
                Answer::Time {
                    seconds,
                    offset_minutes,
                } => {
                    let at = time.now();
                    system.clock_writes.signal((
                        Kept {
                            seconds,
                            offset_minutes,
                        },
                        at,
                    ));
                    system
                        .events
                        .send(Event::Time {
                            seconds,
                            offset_minutes,
                            at,
                        })
                        .await;
                }
                Answer::Restart(reply) => {
                    let _gone = send(&mut serial, &reply, payload, out).await;
                    return Restart;
                }
                Answer::Boot(reply) => {
                    let _gone = send(&mut serial, &reply, payload, out).await;
                    updating.port.boot().await;
                }
                Answer::Dial(dial) => {
                    system.events.send(Event::DialOpened(dial)).await;
                    let _gone = send(&mut serial, &Message::Shown, payload, out).await;
                }
                Answer::Event(event) => system.events.send(event).await,
            }
        }
    }
}

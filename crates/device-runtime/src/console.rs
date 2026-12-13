use crate::{
    ports::{BrokerStore, ConsoleIo, CredentialsStore},
    state::System,
};
use core::convert::Infallible;
use device_core::{
    broker::{self, Broker},
    console::{Command, LineBuffer, LineFault, Reply},
    wifi::{self, Credentials, RECORD_CAPACITY},
};

const CHUNK: usize = 16;
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub async fn console_task(
    system: &System,
    mut console: impl ConsoleIo,
    credentials: &impl CredentialsStore,
    brokers: &impl BrokerStore,
    line: &mut LineBuffer,
) -> Infallible {
    let mut chunk = [0; CHUNK];
    loop {
        let count = console.read(&mut chunk).await;
        for &byte in chunk.get(..count).unwrap_or_default() {
            if let Some(Some(reply)) =
                line.feed(byte, |typed| reply(system, credentials, brokers, typed))
            {
                console.reply(&reply);
            }
        }
        chunk.fill(0);
    }
}

fn reply(
    system: &System,
    credentials: &impl CredentialsStore,
    brokers: &impl BrokerStore,
    typed: Result<&str, LineFault>,
) -> Option<Reply> {
    let command = match typed.map(Command::parse) {
        Err(fault) => return Some(Reply::Dropped(fault)),
        Ok(Err(fault)) => return Some(Reply::Refused(fault)),
        Ok(Ok(command)) => command,
    };
    Some(match command {
        Command::Empty => return None,
        Command::Help => Reply::Help,
        Command::Info => Reply::Info {
            version: VERSION,
            slot: system.active.get(),
            link: system.link.get(),
            wifi: system.wifi.get(),
        },
        Command::WifiStatus => Reply::Status(system.wifi.get()),
        Command::WifiJoin(typed) => match keep(credentials, &typed) {
            Ok(()) => {
                system.credentials.signal(());
                Reply::Kept(typed.lengths())
            }
            Err(Refused) => Reply::StoreRefused,
        },
        Command::WifiForget => match credentials.forget() {
            Ok(()) => {
                system.credentials.signal(());
                Reply::Forgotten
            }
            Err(_) => Reply::StoreRefused,
        },
        Command::BrokerKeep(typed) => match keep_broker(brokers, &typed) {
            Ok(()) => {
                system.brokers.signal(());
                Reply::BrokerKept(typed.lengths())
            }
            Err(Refused) => Reply::BrokerStoreRefused,
        },
        Command::BrokerForget => match brokers.forget() {
            Ok(()) => {
                system.brokers.signal(());
                Reply::BrokerForgotten
            }
            Err(_) => Reply::BrokerStoreRefused,
        },
        Command::BrokerStatus => Reply::BrokerStatus(system.broker.get()),
    })
}

struct Refused;

fn keep(credentials: &impl CredentialsStore, typed: &Credentials) -> Result<(), Refused> {
    let mut record = [0; RECORD_CAPACITY];
    let kept = wifi::encode(typed, &mut record)
        .ok()
        .and_then(|length| record.get(..length))
        .ok_or(Refused)
        .and_then(|bytes| credentials.keep(bytes).map_err(|_| Refused));
    record.fill(0);
    kept
}

fn keep_broker(brokers: &impl BrokerStore, typed: &Broker) -> Result<(), Refused> {
    let mut record = [0; broker::RECORD_CAPACITY];
    let kept = broker::encode(typed, &mut record)
        .ok()
        .and_then(|length| record.get(..length))
        .ok_or(Refused)
        .and_then(|bytes| brokers.keep(bytes).map_err(|_| Refused));
    record.fill(0);
    kept
}

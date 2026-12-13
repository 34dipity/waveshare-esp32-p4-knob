use crate::{
    ports::{CredentialsStore, NetworkTime, TimeFault, Timebase, WifiChange, WifiIo},
    state::System,
};
use core::{convert::Infallible, future::pending};
use device_core::{
    app::Event,
    diagnostics::{TimeSync, WifiReading},
    time::Micros,
    wifi::{self, Credentials, RECORD_CAPACITY, Station, StationAsk, StationEvent},
};
use embassy_futures::select::{Either4, select4};

pub struct NetworkPorts<'a, C, W, T> {
    pub credentials: &'a C,
    pub wifi: W,
    pub time: T,
}

fn kept(credentials: &impl CredentialsStore) -> Option<Credentials> {
    let mut record = [0; RECORD_CAPACITY];
    let length = credentials.load(&mut record).ok()?;
    wifi::decode(record.get(..length)?).ok()
}

fn join_kept(credentials: &impl CredentialsStore, wifi: &mut impl WifiIo) -> bool {
    let Some(credentials) = kept(credentials) else {
        return false;
    };
    let revealed = credentials.reveal();
    wifi.join(revealed.ssid, revealed.passphrase);
    true
}

async fn until(time: &impl Timebase, due: Option<Micros>) {
    match due {
        Some(at) => time.wait_until(at).await,
        None => pending().await,
    }
}

async fn asked(clock: &mut impl NetworkTime, owed: bool) -> Result<u64, TimeFault> {
    if owed {
        clock.synchronize().await
    } else {
        pending().await
    }
}

enum Woke {
    Radio(WifiChange),
    Credentials,
    Due,
    Time(Result<u64, TimeFault>),
}

pub async fn network_task(
    system: &System,
    time: &impl Timebase,
    ports: NetworkPorts<'_, impl CredentialsStore, impl WifiIo, impl NetworkTime>,
) -> Infallible {
    let NetworkPorts {
        credentials,
        mut wifi,
        time: mut clock,
    } = ports;
    let mut reading = WifiReading::START;
    let mut due = None;
    let mut owed = false;
    let mut online = false;
    let mut event = kept(credentials).map(|_| StationEvent::Kept);
    loop {
        while let Some(happened) = event.take() {
            let (station, ask) = reading.station.take(happened);
            if station != reading.station {
                (due, owed) = (None, false);
            }
            reading.station = station;
            let up = matches!(station, Station::Up { .. });
            if up != online {
                online = up;
                system.online.signal(up);
            }
            match ask {
                Some(StationAsk::Join) => {
                    if !join_kept(credentials, &mut wifi) {
                        event = Some(StationEvent::Forgotten);
                    }
                }
                Some(StationAsk::Leave) => wifi.leave(),
                Some(StationAsk::Wait(wait_us)) => {
                    due = Some(Micros(time.now().0.saturating_add(wait_us)));
                }
                Some(StationAsk::Synchronize) => owed = true,
                None => {}
            }
        }
        system.wifi.set(reading);
        let woke = match select4(
            wifi.changed(),
            system.credentials.wait(),
            until(time, due),
            asked(&mut clock, owed),
        )
        .await
        {
            Either4::First(change) => Woke::Radio(change),
            Either4::Second(()) => Woke::Credentials,
            Either4::Third(()) => Woke::Due,
            Either4::Fourth(answer) => Woke::Time(answer),
        };
        event = match woke {
            Woke::Radio(WifiChange::Joined) => Some(StationEvent::Joined),
            Woke::Radio(WifiChange::Failed) => Some(StationEvent::Failed),
            Woke::Radio(WifiChange::Lost) => Some(StationEvent::Lost),
            Woke::Credentials => Some(if kept(credentials).is_some() {
                StationEvent::Kept
            } else {
                StationEvent::Forgotten
            }),
            Woke::Due => {
                due = None;
                Some(StationEvent::Waited)
            }
            Woke::Time(answer) => {
                owed = false;
                Some(match answer {
                    Ok(seconds) => {
                        let at = time.now();
                        system.events.send(Event::NetworkTime { seconds, at }).await;
                        reading.time = TimeSync::Synced;
                        StationEvent::Synchronized
                    }
                    Err(TimeFault) => {
                        reading.time = TimeSync::Failed;
                        StationEvent::Unsynchronized
                    }
                })
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::{
        cell::Cell,
        pin::pin,
        task::{Context, Poll, Waker},
    };

    struct Alarm(Cell<Option<Micros>>);
    impl Timebase for Alarm {
        fn now(&self) -> Micros {
            Micros(0)
        }
        async fn wait_until(&self, at: Micros) {
            self.0.set(Some(at));
            pending().await
        }
    }

    #[test]
    fn idle_and_armed_waits_do_not_wake_immediately() {
        let clock = Alarm(Cell::new(None));
        let mut context = Context::from_waker(Waker::noop());
        for due in [None, Some(Micros(500))] {
            let mut wait = pin!(until(&clock, due));
            assert_eq!(wait.as_mut().poll(&mut context), Poll::Pending);
            assert_eq!(clock.0.get(), due);
        }
    }

    use crate::ports::StoreFault;

    struct Saved;
    impl CredentialsStore for Saved {
        fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault> {
            let ssid = wifi::Ssid::new(b"clock").map_err(|_| StoreFault)?;
            wifi::encode(&Credentials::open(ssid), record).map_err(|_| StoreFault)
        }
        fn keep(&self, _: &[u8]) -> Result<(), StoreFault> {
            Err(StoreFault)
        }
        fn forget(&self) -> Result<(), StoreFault> {
            Err(StoreFault)
        }
    }

    struct Radio<'a>(&'a Cell<Option<WifiChange>>, usize);
    impl WifiIo for Radio<'_> {
        fn present(&self) -> bool {
            true
        }
        fn join(&mut self, _: &[u8], _: Option<&[u8]>) {}
        fn leave(&mut self) {}
        fn changed(&mut self) -> impl Future<Output = WifiChange> {
            self.1 += 1;
            assert!(self.1 <= 6);
            core::future::poll_fn(|_| self.0.take().map_or(Poll::Pending, Poll::Ready))
        }
    }

    struct Delayed<'a>(&'a Cell<usize>);
    impl NetworkTime for Delayed<'_> {
        async fn synchronize(&mut self) -> Result<u64, TimeFault> {
            self.0.set(self.0.get() + 1);
            pending().await
        }
    }

    #[test]
    fn losing_the_link_cancels_a_pending_time_request_until_the_next_join() {
        let clock = Alarm(Cell::new(None));
        let signal = Cell::new(Some(WifiChange::Joined));
        let attempts = Cell::new(0);
        let system = System::new();
        let ports = NetworkPorts {
            credentials: &Saved,
            wifi: Radio(&signal, 0),
            time: Delayed(&attempts),
        };
        let mut network = pin!(network_task(&system, &clock, ports));
        let mut context = Context::from_waker(Waker::noop());
        assert!(network.as_mut().poll(&mut context).is_pending());
        assert_eq!(attempts.get(), 1);
        signal.set(Some(WifiChange::Lost));
        assert!(network.as_mut().poll(&mut context).is_pending());
        assert_eq!(attempts.get(), 1);
        signal.set(Some(WifiChange::Joined));
        assert!(network.as_mut().poll(&mut context).is_pending());
        assert_eq!(attempts.get(), 2);
    }
}

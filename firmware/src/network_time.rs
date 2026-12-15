use crate::time;
use device_core::time::Micros;
use device_runtime::ports::{NetworkTime, TimeFault};
use device_sockets::sntp;
use embassy_time::Timer;
use std::{
    sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    thread,
    time::Duration,
};

const SERVERS: [(&str, u16); 4] = [
    ("0.pool.ntp.org", 123),
    ("1.pool.ntp.org", 123),
    ("2.pool.ntp.org", 123),
    ("3.pool.ntp.org", 123),
];
const SYNC_LIMIT: Duration = Duration::from_secs(30);

struct Sample {
    utc: Duration,
    at: Micros,
}
impl Sample {
    fn seconds(&self) -> u64 {
        self.utc.saturating_add(time::since(self.at)).as_secs()
    }
}

struct Request {
    started: Micros,
    limit: Duration,
    reply: SyncSender<Sample>,
}

fn serve(requests: &Receiver<Request>) {
    while let Ok(request) = requests.recv() {
        let left = request.limit.saturating_sub(time::since(request.started));
        if let Ok(utc) = sntp::synchronize(&SERVERS, left, || Duration::from_micros(time::now().0))
        {
            let _ = request.reply.try_send(Sample {
                utc,
                at: time::now(),
            });
        }
    }
}

#[derive(Default)]
pub struct SntpTime {
    work: Option<SyncSender<Request>>,
}

impl SntpTime {
    #[must_use]
    pub const fn new() -> Self {
        Self { work: None }
    }

    fn request(&mut self, started: Micros, limit: Duration) -> Result<Receiver<Sample>, TimeFault> {
        if self.work.is_none() {
            crate::initialize_network_stack().map_err(|_| TimeFault)?;
            let (work, requests) = sync_channel(1);
            thread::Builder::new()
                .stack_size(8192)
                .spawn(move || serve(&requests))
                .map_err(|error| {
                    log::warn!("time worker failed to start: {error}");
                    TimeFault
                })?;
            self.work = Some(work);
        }
        let (reply, samples) = sync_channel(1);
        self.work
            .as_ref()
            .ok_or(TimeFault)?
            .try_send(Request {
                started,
                limit,
                reply,
            })
            .map_err(|_| TimeFault)?;
        Ok(samples)
    }

    #[must_use]
    pub fn diagnostic(&mut self, limit: Duration) -> Option<u64> {
        let started = time::now();
        self.request(started, limit)
            .ok()?
            .recv_timeout(limit.saturating_sub(time::since(started)))
            .ok()
            .map(|sample| sample.seconds())
    }
}

impl NetworkTime for SntpTime {
    async fn synchronize(&mut self) -> Result<u64, TimeFault> {
        let started = time::now();
        let samples = self.request(started, SYNC_LIMIT)?;
        while time::since(started) < SYNC_LIMIT {
            match samples.try_recv() {
                Ok(sample) => {
                    let seconds = sample.seconds();
                    log::info!("time client synchronized the clock at {seconds} seconds");
                    return Ok(seconds);
                }
                Err(TryRecvError::Empty) => Timer::after_millis(200).await,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        log::warn!("time client got no answer");
        Err(TimeFault)
    }
}

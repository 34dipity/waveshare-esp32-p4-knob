use esp_idf_svc::{
    mqtt::client::{EspMqttClient, MqttClientConfiguration},
    ota::EspOta,
    sntp::{EspSntp, SyncStatus},
    sys::EspError,
};
use p4knob_firmware::time;
use std::{
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const SYNC_LIMIT: Duration = Duration::from_secs(15);
const SYNC_POLL: Duration = Duration::from_millis(200);

pub struct Services {
    broker: Option<EspMqttClient<'static>>,
}

impl Services {
    pub const fn new() -> Self {
        Self { broker: None }
    }

    pub fn slots() -> Result<(), EspError> {
        let ota = EspOta::new()?;
        let running = ota.get_running_slot()?;
        let next = ota.get_update_slot()?;
        println!(
            "ota running={} state={:?} next={}",
            running.label, running.state, next.label
        );
        Ok(())
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "the bring-up program prints the raw system time that the framework set"
    )]
    pub fn time() -> Result<(), EspError> {
        let sntp = EspSntp::new_default()?;
        let started = time::now();
        while sntp.get_sync_status() != SyncStatus::Completed && time::since(started) < SYNC_LIMIT {
            thread::sleep(SYNC_POLL);
        }
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        println!(
            "sntp status={:?} unix_seconds={seconds}",
            sntp.get_sync_status()
        );
        Ok(())
    }

    pub fn broker(&mut self, url: &str) -> Result<(), EspError> {
        self.broker = None;
        self.broker = Some(EspMqttClient::new_cb(
            url,
            &MqttClientConfiguration::default(),
            |event| println!("mqtt {:?}", event.payload()),
        )?);
        println!("mqtt client started");
        Ok(())
    }
}

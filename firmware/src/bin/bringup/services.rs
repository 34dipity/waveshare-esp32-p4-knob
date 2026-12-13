use esp_idf_svc::{
    mqtt::client::{EspMqttClient, MqttClientConfiguration},
    ota::EspOta,
    sys::EspError,
};
use p4knob_firmware::network_time::SntpTime;
use std::time::Duration;
const SYNC_LIMIT: Duration = Duration::from_secs(15);

pub struct Services {
    clock: SntpTime,
    broker: Option<EspMqttClient<'static>>,
}

impl Services {
    pub const fn new() -> Self {
        Self {
            clock: SntpTime::new(),
            broker: None,
        }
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

    pub fn time(&mut self) -> Result<(), EspError> {
        let answer = self.clock.diagnostic(SYNC_LIMIT);
        let status = if answer.is_some() {
            "Completed"
        } else {
            "Reset"
        };
        println!("sntp status={status} unix_seconds={}", answer.unwrap_or(0));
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

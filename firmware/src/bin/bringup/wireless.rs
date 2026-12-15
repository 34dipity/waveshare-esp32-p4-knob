#[deny(clippy::print_stdout, clippy::print_stderr)]
mod scan;

use critical_section::Mutex;
use device_core::hid::Report;
use esp_idf_svc::{
    bt::{
        BdAddr, Ble, BtDriver, BtUuid,
        ble::gap::{
            AdvConfiguration, AppearanceCategory, AuthenticationRequest, BleAddrType, BleGapEvent,
            EspBleGap, GapSearchEvent, IOCapabilities, KeyMask, ScanParams, SecurityConfiguration,
        },
    },
    eventloop::EspSystemEventLoop,
    hal::modem::{BluetoothModem, Modem, WifiModem},
    nvs::EspDefaultNvsPartition,
    sys::{ESP_ERR_INVALID_ARG, ESP_ERR_INVALID_STATE, EspError},
    wifi::{BlockingWifi, ClientConfiguration, Configuration, EspWifi},
};
use p4knob_firmware::{
    ffi::{
        extconn::RadioLink,
        hid::{HidDevice, Refused, Transport},
    },
    wifi::in_memory_driver,
};
use scan::Scan;
use std::{
    ffi::CStr,
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread,
    time::Duration,
};

const DEVICE_NAME: &CStr = c"P4 knob";
const SCAN_SECONDS: u32 = 5;
const SCAN_PEERS: usize = 32;
const PAIRING_QUEUE: usize = 4;
const INPUT_SERVICE: u128 = 0x0000_1812_0000_1000_8000_0080_5F9B_34FB;
const SHORTEST_CONNECTION_INTERVAL: i32 = 0x0006;
const LONGEST_CONNECTION_INTERVAL: i32 = 0x0010;
const GENERAL_DISCOVERY_ON_LOW_ENERGY_ALONE: u8 = 0x06;
const KEY_BYTES: u8 = 16;

type Gap = EspBleGap<'static, Ble, BtDriver<'static, Ble>>;
type Peer = (BdAddr, BleAddrType);

static SCAN: Mutex<Scan<Peer, SCAN_PEERS>> = Mutex::new(Scan::new());

#[deny(clippy::print_stdout, clippy::print_stderr)]
fn report(requests: &SyncSender<BdAddr>, event: &BleGapEvent<'_>) {
    let BleGapEvent::ScanResult(search) = event else {
        return report_pairing(requests, event);
    };
    if let GapSearchEvent::InquiryResult(result)
    | GapSearchEvent::DiscoveryResult(result)
    | GapSearchEvent::DiscoveryBleResult(result) = search
    {
        critical_section::with(|section| {
            SCAN.borrow(section)
                .record((result.bda, result.ble_addr_type), result.rssi);
        });
    }
}

fn report_pairing(requests: &SyncSender<BdAddr>, event: &BleGapEvent<'_>) {
    if let BleGapEvent::SecurityRequest { bd_addr } = event {
        if requests.try_send(*bd_addr).is_err() {
            println!("bt pairing request from {bd_addr} was dropped");
        }
    } else if let BleGapEvent::AuthenticationComplete {
        bd_addr, status, ..
    } = event
    {
        println!("bt pairing with {bd_addr} finished with {status:?}");
    }
}

pub struct Wireless {
    link: Option<RadioLink>,
    wifi_modem: Option<WifiModem<'static>>,
    bluetooth_modem: Option<BluetoothModem<'static>>,
    wifi: Option<BlockingWifi<EspWifi<'static>>>,
    gap: Option<Gap>,
    hid: Option<HidDevice>,
    pairing: Receiver<BdAddr>,
    pairing_requests: SyncSender<BdAddr>,
    events: EspSystemEventLoop,
    storage: EspDefaultNvsPartition,
}

impl Wireless {
    pub fn new(
        modem: Modem<'static>,
        events: EspSystemEventLoop,
        storage: EspDefaultNvsPartition,
    ) -> Self {
        let (wifi_modem, bluetooth_modem) = modem.split();
        let (pairing_requests, pairing) = sync_channel(PAIRING_QUEUE);
        Self {
            link: None,
            wifi_modem: Some(wifi_modem),
            bluetooth_modem: Some(bluetooth_modem),
            wifi: None,
            gap: None,
            hid: None,
            pairing,
            pairing_requests,
            events,
            storage,
        }
    }

    pub fn radio(&mut self) -> Result<(), EspError> {
        if self.link.is_none() {
            self.link = Some(RadioLink::start()?);
        }
        println!("radio link started");
        Ok(())
    }

    fn wifi(&mut self) -> Result<&mut BlockingWifi<EspWifi<'static>>, EspError> {
        self.radio()?;
        if let Some(modem) = self.wifi_modem.take() {
            let driver = in_memory_driver(modem, self.events.clone())?;
            let mut wifi = BlockingWifi::wrap(driver, self.events.clone())?;
            wifi.set_configuration(&Configuration::Client(ClientConfiguration::default()))?;
            wifi.start()?;
            self.wifi = Some(wifi);
        }
        self.wifi
            .as_mut()
            .ok_or_else(EspError::from_infallible::<ESP_ERR_INVALID_STATE>)
    }

    pub fn scan(&mut self) -> Result<(), EspError> {
        for network in self.wifi()?.scan()? {
            println!(
                "wifi ssid={} channel={} rssi={}",
                network.ssid, network.channel, network.signal_strength
            );
        }
        println!("wifi scan finished");
        Ok(())
    }

    pub fn join(&mut self, ssid: &str, password: &str) -> Result<(), EspError> {
        let invalid = EspError::from_infallible::<ESP_ERR_INVALID_ARG>;
        let client = ClientConfiguration {
            ssid: ssid.try_into().map_err(|_| invalid())?,
            password: password.try_into().map_err(|_| invalid())?,
            ..ClientConfiguration::default()
        };
        let wifi = self.wifi()?;
        wifi.set_configuration(&Configuration::Client(client))?;
        wifi.connect()?;
        wifi.wait_netif_up()?;
        let address = wifi.wifi().sta_netif().get_ip_info()?;
        println!("wifi joined ip={}", address.ip);
        Ok(())
    }

    fn gap(&mut self) -> Result<&Gap, EspError> {
        self.radio()?;
        if let Some(modem) = self.bluetooth_modem.take() {
            let gap = EspBleGap::new(BtDriver::new(modem, Some(self.storage.clone()))?)?;
            let requests = self.pairing_requests.clone();
            gap.subscribe(move |event| report(&requests, &event))?;
            self.gap = Some(gap);
        }
        self.gap
            .as_ref()
            .ok_or_else(EspError::from_infallible::<ESP_ERR_INVALID_STATE>)
    }

    pub fn bluetooth_scan(&mut self) -> Result<(), EspError> {
        let gap = self.gap()?;
        gap.set_scan_params(&ScanParams::default())?;
        critical_section::with(|section| SCAN.borrow(section).start());
        let started = gap.start_scanning(SCAN_SECONDS);
        if started.is_ok() {
            thread::sleep(Duration::from_secs(u64::from(SCAN_SECONDS) + 1));
        }
        let results = critical_section::with(|section| SCAN.borrow(section).finish());
        started?;
        let mut peers = 0;
        for ((address, kind), rssi) in results.peers.into_iter().flatten() {
            println!("bt peer={address} type={kind:?} rssi={rssi}");
            peers += 1;
        }
        println!(
            "bt scan peers={peers} reports={} dropped={}",
            results.reports, results.dropped
        );
        println!("bt scan finished");
        Ok(())
    }

    pub fn low_energy_hid(&mut self) -> Result<(), EspError> {
        let keys = KeyMask::EncryptionKey | KeyMask::IdentityResolvingKey;
        let gap = self.gap()?;
        gap.set_security_conf(&SecurityConfiguration {
            auth_req_mode: AuthenticationRequest::SecureBonding,
            io_capabilities: IOCapabilities::NoInputNoOutput,
            initiator_key: Some(keys),
            responder_key: Some(keys),
            max_key_size: Some(KEY_BYTES),
            ..SecurityConfiguration::default()
        })?;
        gap.set_device_name_cstr(DEVICE_NAME)?;
        gap.set_adv_conf(&AdvConfiguration {
            include_name: true,
            include_txpower: true,
            min_interval: SHORTEST_CONNECTION_INTERVAL,
            max_interval: LONGEST_CONNECTION_INTERVAL,
            appearance: AppearanceCategory::HumanInterfaceDevice,
            service_uuid: Some(BtUuid::uuid128(INPUT_SERVICE)),
            flag: GENERAL_DISCOVERY_ON_LOW_ENERGY_ALONE,
            ..AdvConfiguration::default()
        })?;
        self.hid = Some(HidDevice::start(Transport::LowEnergy, DEVICE_NAME)?);
        println!("ble hid starting");
        Ok(())
    }

    pub fn classic_hid(&mut self) -> Result<(), EspError> {
        self.gap()?;
        self.hid = Some(HidDevice::start(Transport::Classic, DEVICE_NAME)?);
        println!("bt hid starting");
        Ok(())
    }

    fn show(&self, hid: &HidDevice) -> Result<(), EspError> {
        match hid.transport() {
            Transport::LowEnergy => self
                .gap
                .as_ref()
                .ok_or_else(EspError::from_infallible::<ESP_ERR_INVALID_STATE>)?
                .start_advertising(),
            Transport::Classic => hid.set_discoverable(true),
        }
    }

    pub fn poll(&mut self) {
        while let Ok(peer) = self.pairing.try_recv() {
            let reply = self.gap.as_ref().map(|gap| gap.security_rsp(peer, true));
            println!("bt pairing request from {peer}, reply={reply:?}");
        }
        let Some(hid) = &self.hid else {
            return;
        };
        let events = hid.events();
        if events.connected() {
            println!("hid host connected");
            if hid.transport() == Transport::Classic {
                println!("hid hidden from hosts: {:?}", hid.set_discoverable(false));
            }
        }
        if events.disconnected() {
            println!("hid host disconnected");
        }
        if events.started() || events.disconnected() {
            println!("hid visible to hosts: {:?}", self.show(hid));
        }
    }

    pub fn send(&self, reports: &[Report]) -> Option<Result<(), Refused>> {
        let hid = self.hid.as_ref().filter(|hid| hid.connected())?;
        Some(reports.iter().try_for_each(|report| hid.report(*report)))
    }
}

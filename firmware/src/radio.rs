use crate::{
    ffi::{
        ble,
        extconn::RadioLink,
        hid::{HidDevice, Transport},
    },
    order::offer,
    store::NvsHosts,
    time,
};
use core::{
    future::pending,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};
use device_core::{
    hid::Report,
    radio::{Advertisement, Hosts, Peer, Radio, RadioAsk, RadioEvent},
    settings::RadioHost,
};
use device_runtime::ports::{BluetoothIo, HidIo, LinkLost, StoreFault};
use embassy_time::Timer;
use esp_idf_svc::{
    bt::{
        BdAddr, Ble, BtDriver, BtStatus, BtUuid,
        ble::gap::{
            AdvConfiguration, AppearanceCategory, AuthenticationRequest, BleGapEvent, EspBleGap,
            IOCapabilities, KeyMask, SecurityConfiguration,
        },
    },
    hal::{
        cpu::Core,
        modem::BluetoothModem,
        reset::{self, ResetReason},
        task::thread::ThreadSpawnConfiguration,
    },
    nvs::EspDefaultNvsPartition,
    sys::{ESP_FAIL, EspError},
};
use p4knob_bsp::{
    link::{Dropping, LinkLevel, LinkWatch},
    order::{Held as HeldOrder, Placed},
    radio::{StartCause, pair, protected, restart_after_failed_start},
};
use std::{
    collections::VecDeque,
    ffi::CStr,
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel},
    thread,
    time::Duration,
};

const DEVICE_NAME: &CStr = c"P4 knob";
const STACK_BYTES: usize = 12_288;
const QUEUE: usize = 16;
const POLL_MILLISECONDS: u64 = 20;
const ANSWER_POLL_MILLISECONDS: u64 = 1;
const ANSWER_LIMIT: Duration = Duration::from_secs(5);
const CONGESTION_WAIT: Duration = Duration::from_millis(10);
const CONGESTION_LIMIT: Duration = Duration::from_millis(250);
const WATCH: Duration = Duration::from_millis(10);
const STEP_LIMIT: Duration = Duration::from_millis(500);
const SETTLE: Duration = Duration::from_millis(500);
const PROFILE_LIMIT: Duration = Duration::from_secs(5);
const FIRST_RETRY: Duration = Duration::from_secs(30);
const LONGEST_RETRY: Duration = Duration::from_secs(600);
const INPUT_SERVICE: u128 = 0x0000_1812_0000_1000_8000_0080_5F9B_34FB;
const DISCOVERABLE: u8 = 0x06;
const HIDDEN: u8 = 0x04;
const KEY_BYTES: u8 = 16;

static SETTLED: AtomicBool = AtomicBool::new(false);
static ABANDONED: AtomicU32 = AtomicU32::new(0);

#[must_use]
pub fn settled() -> bool {
    SETTLED.load(Ordering::Acquire)
}

type Gap = EspBleGap<'static, Ble, BtDriver<'static, Ble>>;

pub struct RadioParts {
    pub modem: BluetoothModem<'static>,
    pub storage: EspDefaultNvsPartition,
}

enum Order {
    Choose { generation: u32, host: RadioHost },
    Pair { generation: u32, host: RadioHost },
    Report { number: u32, report: Report },
}

pub struct RadioHid {
    orders: Option<SyncSender<Order>>,
    changes: Option<Receiver<(u32, bool)>>,
    answers: Option<Receiver<(u32, bool)>>,
    generation: u32,
    level: LinkLevel,
    watch: LinkWatch,
    number: u32,
    held: HeldOrder<Order>,
    chosen: RadioHost,
}

impl RadioHid {
    #[must_use]
    pub fn start(parts: Option<RadioParts>) -> Self {
        let absent = Self {
            orders: None,
            changes: None,
            answers: None,
            generation: 0,
            level: LinkLevel::new(),
            watch: LinkWatch::new(),
            number: 0,
            held: HeldOrder::new(),
            chosen: RadioHost::First,
        };
        let Some(parts) = parts else {
            SETTLED.store(true, Ordering::Release);
            return absent;
        };
        let (orders, taken) = sync_channel(QUEUE);
        let (reports, changes) = sync_channel(QUEUE);
        let (answer, answers) = sync_channel(QUEUE);
        let pinned = ThreadSpawnConfiguration {
            pin_to_core: Some(Core::Core1),
            stack_size: STACK_BYTES,
            ..ThreadSpawnConfiguration::default()
        }
        .set();
        let spawned = thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn(move || serve(parts, &taken, &reports, &answer));
        if let Err(error) = pinned.and_then(|()| ThreadSpawnConfiguration::default().set()) {
            log::warn!("radio thread takes the default spawn settings: {error}");
        }
        match spawned {
            Ok(_) => Self {
                orders: Some(orders),
                changes: Some(changes),
                answers: Some(answers),
                ..absent
            },
            Err(error) => {
                log::warn!(
                    "radio thread failed to start, so no host takes reports over the radio: {error}"
                );
                SETTLED.store(true, Ordering::Release);
                absent
            }
        }
    }

    fn order(&self, order: Order) -> bool {
        self.orders
            .as_ref()
            .is_some_and(|orders| orders.try_send(order).is_ok())
    }

    fn begin(&mut self) -> u32 {
        self.generation = self.generation.wrapping_add(1);
        self.level = LinkLevel::new();
        self.watch = LinkWatch::new();
        self.generation
    }

    fn control(&mut self, order: Order) {
        let orders = self.orders.as_ref();
        match self.held.order(order, |order| offer(orders, order)) {
            Placed::Queued => {}
            Placed::Held => log::warn!("radio order waits, because the thread is busy"),
            Placed::Dropped => log::warn!("radio thread took no order"),
        }
    }

    fn retry(&mut self) {
        let orders = self.orders.as_ref();
        match self.held.retry(|order| offer(orders, order)) {
            Some(Placed::Queued) => log::info!("radio order reached the thread after a wait"),
            Some(Placed::Dropped) => log::warn!("radio thread took no order"),
            Some(Placed::Held) | None => {}
        }
    }

    async fn deliver(&mut self, report: Report) -> bool {
        if !self.watch.up() || !self.level.up() || self.level.downs() != self.watch.downs() {
            return false;
        }
        self.number = self.number.wrapping_add(1).max(1);
        let number = self.number;
        if !self.order(Order::Report { number, report }) {
            return false;
        }
        let Some(answers) = self.answers.as_ref() else {
            return false;
        };
        let started = time::now();
        loop {
            match answers.try_recv() {
                Ok((answered, taken)) if answered == number => return taken,
                Ok(_) => {}
                Err(TryRecvError::Empty) if time::since(started) < ANSWER_LIMIT => {
                    Timer::after_millis(ANSWER_POLL_MILLISECONDS).await;
                }
                Err(TryRecvError::Empty) => {
                    ABANDONED.store(number, Ordering::Release);
                    return false;
                }
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }
}

impl BluetoothIo for RadioHid {
    fn present(&self) -> bool {
        self.orders.is_some()
    }

    fn choose(&mut self, host: RadioHost) {
        self.chosen = host;
        let generation = self.begin();
        self.control(Order::Choose { generation, host });
    }

    fn pair(&mut self) {
        let host = self.chosen;
        let generation = self.begin();
        self.control(Order::Pair { generation, host });
    }
}

impl HidIo for RadioHid {
    async fn changed(&mut self) -> bool {
        loop {
            self.retry();
            if let Some(up) = self.watch.change(self.level.up(), self.level.downs()) {
                return up;
            }
            let Some(changes) = self.changes.as_ref() else {
                return pending().await;
            };
            match changes.try_recv() {
                Ok((generation, up)) if generation == self.generation => self.level.take(up),
                Ok(_) => {}
                Err(TryRecvError::Empty) => Timer::after_millis(POLL_MILLISECONDS).await,
                Err(TryRecvError::Disconnected) => return pending().await,
            }
        }
    }

    async fn send(&mut self, report: Report) -> Result<(), LinkLost> {
        if self.deliver(report).await {
            Ok(())
        } else {
            self.watch.lose();
            Err(LinkLost)
        }
    }
}

#[derive(Clone, Copy)]
enum Stack {
    AdvertisingStopped,
    AddressSet,
    AdvertisingConfigured,
    AdvertisingStarted,
    SecurityRequest(BdAddr),
    Authenticated {
        address: BdAddr,
        random: bool,
        success: bool,
    },
}

fn stack(event: &BleGapEvent<'_>) -> Option<Stack> {
    if let BleGapEvent::SecurityRequest { bd_addr } = event {
        return Some(Stack::SecurityRequest(*bd_addr));
    }
    if let BleGapEvent::AuthenticationComplete {
        bd_addr,
        random,
        status,
    } = event
    {
        return Some(Stack::Authenticated {
            address: *bd_addr,
            random: *random,
            success: matches!(status, BtStatus::Success),
        });
    }
    if let BleGapEvent::AdvertisingStopped(_) = event {
        return Some(Stack::AdvertisingStopped);
    }
    if let BleGapEvent::StaticRandomAddressConfigured(_) = event {
        return Some(Stack::AddressSet);
    }
    if let BleGapEvent::AdvertisingConfigured(_) = event {
        return Some(Stack::AdvertisingConfigured);
    }
    if let BleGapEvent::AdvertisingStarted(_) = event {
        return Some(Stack::AdvertisingStarted);
    }
    None
}

struct Host {
    gap: Gap,
    hid: HidDevice,
    events: Receiver<Stack>,
    held: VecDeque<Stack>,
    radio: Radio,
    store: NvsHosts,
    peer: Option<BdAddr>,
    generation: u32,
    advertised: Option<Advertisement>,
    dropping: Dropping,
}

fn start_cause() -> StartCause {
    match ResetReason::get() {
        ResetReason::PowerOn => StartCause::PowerOn,
        ResetReason::ExternalPin => StartCause::Pin,
        ResetReason::Software => StartCause::Software,
        ResetReason::Panic
        | ResetReason::InterruptWatchdog
        | ResetReason::TaskWatchdog
        | ResetReason::Watchdog
        | ResetReason::Brownout
        | ResetReason::EfuseError
        | ResetReason::PowerGlitch
        | ResetReason::CPULockup => StartCause::Fault,
        ResetReason::Sdio
        | ResetReason::Unknown
        | ResetReason::DeepSleep
        | ResetReason::USBPeripheral
        | ResetReason::JTAG => StartCause::Other,
    }
}

fn start_link() -> RadioLink {
    let mut wait = FIRST_RETRY;
    loop {
        match RadioLink::start() {
            Ok(link) => {
                if !SETTLED.swap(true, Ordering::AcqRel) {
                    println!("knob radio started");
                }
                return link;
            }
            Err(error) => {
                if !SETTLED.swap(true, Ordering::AcqRel) {
                    println!("knob radio failed: {error}");
                    if restart_after_failed_start(start_cause()) {
                        println!("knob radio restarts the program to start the coprocessor again");
                        reset::restart();
                    }
                }
                log::warn!(
                    "radio failed to start the coprocessor and tries again in {} s: {error}",
                    wait.as_secs()
                );
                thread::sleep(wait);
                wait = (wait * 2).min(LONGEST_RETRY);
            }
        }
    }
}

fn protect(hosts: &Hosts) {
    for address in protected(hosts) {
        if let Err(error) = ble::protect_bond(address) {
            log::warn!("radio bond of a slot host stays open to eviction: {error}");
        }
    }
}

fn start_host(parts: RadioParts) -> Result<Host, EspError> {
    let RadioParts { modem, storage } = parts;
    let gap = EspBleGap::new(BtDriver::new(modem, Some(storage.clone()))?)?;
    let (stacked, events) = sync_channel(QUEUE);
    gap.subscribe(move |event| {
        if let Some(event) = stack(&event)
            && stacked.try_send(event).is_err()
        {
            log::warn!("radio event of the stack dropped");
        }
    })?;
    gap.set_security_conf(&SecurityConfiguration {
        auth_req_mode: AuthenticationRequest::SecureBonding,
        io_capabilities: IOCapabilities::NoInputNoOutput,
        initiator_key: Some(KeyMask::EncryptionKey | KeyMask::IdentityResolvingKey),
        responder_key: Some(KeyMask::EncryptionKey),
        max_key_size: Some(KEY_BYTES),
        ..SecurityConfiguration::default()
    })?;
    gap.set_device_name_cstr(DEVICE_NAME)?;
    let hid = HidDevice::start(Transport::LowEnergy, DEVICE_NAME)?;
    let started = time::now();
    while !hid.events().started() {
        if time::since(started) > PROFILE_LIMIT {
            log::warn!("radio input profile reported no start");
            break;
        }
        thread::sleep(WATCH);
    }
    let chip = ble::chip_address()?;
    let mut store = NvsHosts::open(Some(storage));
    let hosts = store.load().unwrap_or_default();
    protect(&hosts);
    Ok(Host {
        gap,
        hid,
        events,
        held: VecDeque::new(),
        radio: Radio::new(chip, hosts, RadioHost::First),
        store,
        peer: None,
        generation: 0,
        advertised: None,
        dropping: Dropping::new(),
    })
}

impl Host {
    fn deliver(&self, number: u32, report: Report) -> bool {
        let started = time::now();
        loop {
            if ABANDONED.load(Ordering::Acquire) == number {
                return false;
            }
            match self.hid.report(report) {
                Ok(()) => return true,
                Err(_) if self.hid.connected() && time::since(started) < CONGESTION_LIMIT => {
                    thread::sleep(CONGESTION_WAIT);
                }
                Err(error) => {
                    log::warn!("radio report dropped: {error}");
                    return false;
                }
            }
        }
    }

    fn observe(&mut self, reports: &SyncSender<(u32, bool)>) {
        let profile = self.hid.events();
        if profile.connected() {
            self.take(RadioEvent::Connected, reports);
        }
        while let Some(event) = self
            .held
            .pop_front()
            .or_else(|| self.events.try_recv().ok())
        {
            if let Some(event) = self.stacked(event) {
                self.take(event, reports);
            }
        }
        if profile.disconnected() {
            self.take(RadioEvent::Disconnected, reports);
        }
    }

    fn await_event(&mut self, wanted: fn(&Stack) -> bool) -> bool {
        let started = time::now();
        while let Some(left) = STEP_LIMIT
            .checked_sub(time::since(started))
            .filter(|left| !left.is_zero())
        {
            match self.events.recv_timeout(left) {
                Ok(event) if wanted(&event) => return true,
                Ok(event) => self.held.push_back(event),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return false,
            }
        }
        false
    }

    fn advertise(
        &mut self,
        advertisement: Advertisement,
        reports: &SyncSender<(u32, bool)>,
    ) -> Result<(), EspError> {
        if self.gap.stop_advertising().is_ok() {
            self.await_event(|event| matches!(event, Stack::AdvertisingStopped));
        }
        if self
            .advertised
            .is_some_and(|earlier| earlier != advertisement)
        {
            thread::sleep(SETTLE);
        }
        if self.hid.met() {
            self.take(RadioEvent::StaleCentral, reports);
            return Ok(());
        }
        ble::set_static_address(advertisement.address)?;
        self.await_event(|event| matches!(event, Stack::AddressSet));
        self.gap.set_adv_conf(&AdvConfiguration {
            include_name: true,
            include_txpower: true,
            appearance: AppearanceCategory::HumanInterfaceDevice,
            service_uuid: Some(BtUuid::uuid128(INPUT_SERVICE)),
            flag: if advertisement.discoverable {
                DISCOVERABLE
            } else {
                HIDDEN
            },
            ..AdvConfiguration::default()
        })?;
        self.await_event(|event| matches!(event, Stack::AdvertisingConfigured));
        ble::advertise()?;
        self.await_event(|event| matches!(event, Stack::AdvertisingStarted));
        self.advertised = Some(advertisement);
        Ok(())
    }

    fn take(&mut self, event: RadioEvent, reports: &SyncSender<(u32, bool)>) {
        let asks = self.radio.take(event);
        self.carry(asks.as_slice(), reports);
    }

    fn carry(&mut self, asks: &[RadioAsk], reports: &SyncSender<(u32, bool)>) {
        for ask in asks {
            let done = match *ask {
                RadioAsk::Disconnect => match self.hid.central() {
                    Some(central) => {
                        self.dropping.ask(central, time::now());
                        self.gap.disconnect(central.into())
                    }
                    None => Ok(()),
                },
                RadioAsk::Advertise(advertisement) => self.advertise(advertisement, reports),
                RadioAsk::Accept(accept) => match self.peer {
                    Some(peer) => self.gap.security_rsp(peer, accept),
                    None => Ok(()),
                },
                RadioAsk::Keep(hosts) => self.keep(&hosts),
                RadioAsk::Forget(peer) => ble::forget_bond(peer.address),
                RadioAsk::Link(up) => {
                    if reports.try_send((self.generation, up)).is_err() {
                        log::warn!("radio change of the link dropped");
                    }
                    Ok(())
                }
            };
            if let Err(error) = done {
                log::warn!("radio step failed: {error}");
            }
        }
    }

    fn drop_again(&mut self) {
        if let Some(central) = self.dropping.due(self.hid.central(), time::now()) {
            log::info!("radio asks again to drop a central that stayed");
            if let Err(error) = self.gap.disconnect(central.into()) {
                log::warn!("radio step failed: {error}");
            }
        }
    }

    fn keep(&mut self, hosts: &Hosts) -> Result<(), EspError> {
        protect(hosts);
        self.store
            .save(hosts)
            .map_err(|StoreFault| EspError::from_infallible::<ESP_FAIL>())
    }

    fn stacked(&mut self, event: Stack) -> Option<RadioEvent> {
        match event {
            Stack::SecurityRequest(peer) => {
                log::info!("radio security request of {peer}");
                self.peer = Some(peer);
                Some(RadioEvent::SecurityRequest)
            }
            Stack::Authenticated {
                address,
                random,
                success,
            } => Some(if success {
                log::info!("radio security of {address}, random {random}");
                RadioEvent::Secured(Peer {
                    random,
                    address: address.into(),
                })
            } else {
                log::info!("radio security of {address} failed, random {random}");
                RadioEvent::Unsecured
            }),
            Stack::AdvertisingStopped
            | Stack::AddressSet
            | Stack::AdvertisingConfigured
            | Stack::AdvertisingStarted => None,
        }
    }
}

fn serve(
    parts: RadioParts,
    orders: &Receiver<Order>,
    reports: &SyncSender<(u32, bool)>,
    answers: &SyncSender<(u32, bool)>,
) {
    let _link = start_link();
    let mut host = match start_host(parts) {
        Ok(host) => host,
        Err(error) => {
            log::warn!(
                "radio failed to start the Bluetooth host, so no host takes reports over the radio: {error}"
            );
            return;
        }
    };
    loop {
        let order = orders.recv_timeout(WATCH);
        host.observe(reports);
        host.drop_again();
        match order {
            Ok(Order::Choose {
                generation,
                host: chosen,
            }) => {
                host.generation = generation;
                host.take(RadioEvent::Choose(chosen), reports);
            }
            Ok(Order::Pair {
                generation,
                host: chosen,
            }) => {
                host.generation = generation;
                let steps = pair(&mut host.radio, chosen);
                host.carry(steps.as_slice(), reports);
            }
            Ok(Order::Report { number, report }) => {
                let taken = host.deliver(number, report);
                if answers.try_send((number, taken)).is_err() {
                    log::warn!("radio answer to report {number} dropped");
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

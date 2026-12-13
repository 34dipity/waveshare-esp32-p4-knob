use device_core::{
    binding::Profile,
    console::LineBuffer,
    profile::RECORD_CAPACITY,
    registry::DESK,
    update::{self, PROOF_STATEMENTS, Progress},
};
use device_runtime::{
    System,
    broker::ANNOUNCE_BYTES,
    run,
    slots::{LinkMemory, Restart, SLOTS, Slots, stored},
};
use device_ui::canvas::PIXELS;
use esp_idf_svc::{
    hal::{peripherals::Peripherals, reset::restart, task::block_on},
    sys::EspError,
};
use host_link::{FRAME_CAPACITY, message::PAYLOAD_CAPACITY};
use log::LevelFilter;
use p4knob_bsp::{
    load::{IdleReading, idle_permille},
    stack::TASKS_FUTURE_BYTES,
};
use p4knob_firmware::{
    board::{self, Started},
    ffi::chip,
    panel::Panel,
    radio,
    sampler::Sampler,
    store::NvsProfiles,
    time,
    update::{Confirmation, Confirmed, Confirmer},
};
use std::{thread, time::Duration};

const STATUS_PERIOD: Duration = Duration::from_millis(1500);
const STATUS_STACK_BYTES: usize = 4096;
const LOAD_PERIOD: Duration = Duration::from_secs(30);
const RADIO_LIMIT: Duration = Duration::from_secs(60);

fn main_stack_free() -> String {
    chip::main_stack_free().map_or_else(|| "unknown".to_owned(), |bytes| bytes.to_string())
}

fn report_confirmation(outcome: Confirmed) {
    match outcome {
        Ok(Confirmation { state, confirmed }) => println!(
            "knob image state={state} confirmed={}",
            if confirmed { "yes" } else { "no" }
        ),
        Err(error) => println!("knob image state=unread confirmed=failed error=\"{error}\""),
    }
}

fn settle_image(confirmer: Option<&Confirmer>, statements: &[Progress; PROOF_STATEMENTS]) {
    if !update::proven(statements) {
        println!("knob image state=unproven confirmed=no");
        return;
    }
    match confirmer {
        Some(confirmer) => report_confirmation(confirmer.confirm()),
        None => println!("knob image state=unread confirmed=no"),
    }
}

struct IdleShares([IdleReading; 2]);

impl IdleShares {
    fn read() -> Self {
        Self([0, 1].map(chip::idle_reading))
    }

    fn field(&mut self) -> String {
        let later = Self::read();
        let shares: Vec<String> = self
            .0
            .iter()
            .zip(later.0)
            .map(|(earlier, later)| {
                idle_permille(*earlier, later)
                    .map_or_else(|| "unread".to_owned(), |share| share.to_string())
            })
            .collect();
        *self = later;
        shares.join("/")
    }
}

fn report_status(confirmer: Option<Confirmer>) {
    let printed = thread::Builder::new()
        .stack_size(STATUS_STACK_BYTES)
        .spawn(move || {
            let mut statements = [Progress { reads: 0, waits: 0 }; PROOF_STATEMENTS];
            let mut idle = IdleShares::read();
            for statement in &mut statements {
                thread::sleep(STATUS_PERIOD);
                *statement = Progress {
                    reads: Sampler::reads(),
                    waits: time::waits(),
                };
                println!(
                    "knob status reads={} waits={} panel_resets={} lost={} main_stack_free={} idle_permille={}",
                    statement.reads,
                    statement.waits,
                    Panel::resets(),
                    Sampler::lost(),
                    main_stack_free(),
                    idle.field()
                );
            }
            settle_image(confirmer.as_ref(), &statements);
            let waited = time::now();
            while !radio::settled() && time::since(waited) < RADIO_LIMIT {
                thread::sleep(STATUS_PERIOD);
            }
            thread::sleep(STATUS_PERIOD);
            println!(
                "knob later reads={} waits={} panel_resets={} lost={} main_stack_free={} idle_permille={}",
                Sampler::reads(),
                time::waits(),
                Panel::resets(),
                Sampler::lost(),
                main_stack_free(),
                idle.field()
            );
            loop {
                thread::sleep(LOAD_PERIOD);
                println!("knob load idle_permille={}", idle.field());
            }
        });
    if let Err(error) = printed {
        println!("knob status thread failed: {error}");
    }
}

fn sized<const N: usize>(bytes: &mut [u8]) -> Result<&mut [u8; N], EspError> {
    bytes
        .try_into()
        .map_err(|_| EspError::from_infallible::<{ esp_idf_svc::sys::ESP_ERR_INVALID_SIZE }>())
}

#[inline(never)]
fn load_slots(store: &mut NvsProfiles) -> Result<Vec<Option<Profile>>, EspError> {
    let mut record = vec![0_u8; RECORD_CAPACITY];
    let record = sized::<RECORD_CAPACITY>(&mut record)?;
    let mut profiles = Vec::with_capacity(SLOTS);
    for slot in (0..SLOTS).filter_map(|slot| u8::try_from(slot).ok()) {
        profiles.push(stored(store, slot, record));
    }
    if let Some(first @ None) = profiles.first_mut() {
        *first = Some(DESK);
    }
    Ok(profiles)
}

fn task_sizes<F>(_: &F) -> (usize, usize) {
    const {
        let future = size_of::<F>();
        let shared = size_of::<System>();
        assert!(future + shared <= TASKS_FUTURE_BYTES as usize);
        (future, shared)
    }
}

fn start(frame: &mut [u8; PIXELS]) -> Result<Restart, EspError> {
    let Started {
        mut board,
        sampler: _sampler,
        boot_key_high,
        power_key_high,
        usb_started,
        guard_started,
        store_opened,
        stream_started,
    } = board::start(Peripherals::take()?)?;
    println!(
        "knob started boot_key_high={boot_key_high} power_key_high={power_key_high} usb={usb_started} guard={guard_started} store={store_opened} stream={stream_started}"
    );
    let profiles = load_slots(&mut board.profiles)?;
    let slots = Slots::new(&profiles)
        .ok_or_else(EspError::from_infallible::<{ esp_idf_svc::sys::ESP_ERR_INVALID_STATE }>)?;
    let (mut frame_in, mut frame_out) = (vec![0_u8; FRAME_CAPACITY], vec![0_u8; FRAME_CAPACITY]);
    let (mut payload, mut answer) = (vec![0_u8; PAYLOAD_CAPACITY], vec![0_u8; RECORD_CAPACITY]);
    let mut announce = vec![0_u8; ANNOUNCE_BYTES];
    let mut line = LineBuffer::new();
    let memory = LinkMemory {
        line: &mut line,
        frame: sized(&mut frame_in)?,
        out: sized(&mut frame_out)?,
        payload: sized(&mut payload)?,
        record: sized(&mut answer)?,
        announce: sized(&mut announce)?,
    };
    let system = System::new();
    let confirmer = board.update.confirmer();
    let tasks = run(board, &system, slots, frame, memory);
    let (bytes, shared) = task_sizes(&tasks);
    println!("knob future bytes={bytes} shared={shared}");
    report_status(confirmer.clone());
    let restart = block_on(tasks);
    if let Some(confirmer) = &confirmer {
        report_confirmation(confirmer.confirm());
    }
    Ok(restart)
}

const QUIET_TARGETS: [(&str, LevelFilter); 3] = [
    ("esp_idf_svc::wifi", LevelFilter::Info),
    ("wifi", LevelFilter::Warn),
    ("esp-tls", LevelFilter::Off),
];

fn main() {
    esp_idf_svc::sys::link_patches();
    println!("knob source={}", p4knob_firmware::source());
    let logger = esp_idf_svc::log::init_from_esp_idf();
    for (target, level) in QUIET_TARGETS {
        if let Err(error) = logger.filter().set_target_level(target, level) {
            log::warn!("log level of {target} stays as configured: {error}");
        }
    }
    let mut pixels = vec![0_u8; PIXELS].into_boxed_slice();
    match <&mut [u8; PIXELS]>::try_from(&mut *pixels) {
        Ok(frame) => match start(frame) {
            Ok(Restart) => {
                println!("knob restarts after a profile write");
                thread::sleep(Duration::from_millis(300));
                restart();
            }
            Err(error) => log::error!("knob failed to start: {error}"),
        },
        Err(error) => log::error!("knob frame has another size: {error}"),
    }
}

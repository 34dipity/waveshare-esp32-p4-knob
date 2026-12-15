pub use device_core::hid::Direction;
use device_core::hid::LAYOUTS;
use std::fmt;

pub const TIMER_SLACK_MILLISECONDS: u64 = 100;

const MINIMUM_RADIO_WAIT_US: u64 = 1_000;
const FUSE_BYTES: usize = 1024;
const FUSE_VERSION_WORD: usize = 32;
const FUSE_WAFER_MAJOR: u32 = 3;
const FUSE_WAFER_MINOR: u32 = 1;
const FUSE_BLOCK_MINOR: u32 = 1;
const PREFIX: &str = "probe ";
const DEVICE_PREFIX: &str = "knob ";
const STARTED: &str = "started";
const FINISHED: &str = "finished";
const REJECTED_MAP: &str = "report map rejected";
const DISPLAY_CLOCK: &str = "display clock accepted";
const RADIO: &str = "radio ";
const RADIO_AGAIN: &str = "radio again ";
const LATER: &str = "later ";
const CARD: &str = "card answered ";
const CARD_AGAIN: &str = "card again answered ";
const REPORT_PROTOCOL: u64 = 1;
const CRASH_MARKERS: [&str; 5] = [
    "Guru Meditation Error",
    "abort() was called",
    "assert failed:",
    "panicked at",
    "task_wdt: Task watchdog got triggered",
];
const BOOT_FAULT_TAGS: [&str; 4] = [
    ") boot: ",
    ") esp_image: ",
    ") flash_parts: ",
    ") boot_comm: ",
];

fn direction(report_type: u64) -> Option<Direction> {
    match report_type {
        1 => Some(Direction::Input),
        2 => Some(Direction::Output),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub identifier: u8,
    pub direction: Direction,
    pub bytes: u16,
}

pub fn required_reports() -> [Report; LAYOUTS.len()] {
    LAYOUTS.map(|layout| Report {
        identifier: layout.id as u8,
        direction: layout.direction,
        bytes: u16::try_from(layout.bytes).unwrap_or(u16::MAX),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RadioStart {
    Started,
    Failed(String),
    Waiting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardCheck {
    Ready,
    Unformatted,
    Silent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub cores: u8,
    pub revision: u16,
    pub elapsed_ms: u64,
    pub reports: Vec<Report>,
    pub radio: RadioStart,
    pub radio_again: RadioStart,
    pub card: CardCheck,
    pub card_again: CardCheck,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeFault {
    Crashed(String),
    NeverStarted,
    NoChip,
    Revision {
        found: u16,
        lowest: u16,
    },
    NoTimer,
    Timer {
        requested_ms: u64,
        elapsed_ms: u64,
    },
    RadioDelay,
    NoSockets,
    NoWifi,
    WifiStorage,
    WifiAddress,
    NoDisplayClock,
    ReportMapRejected,
    MissingReport(Report),
    RadioMemory,
    NoRadioOutcome,
    NoSecondRadioOutcome,
    Retry {
        first: RadioStart,
        again: RadioStart,
    },
    PinConflict(String),
    NoCardOutcome,
    NoSecondCardOutcome,
    CardRetry {
        first: CardCheck,
        again: CardCheck,
    },
    Unfinished,
}

impl fmt::Display for ProbeFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Crashed(line) => write!(formatter, "program stopped with: {line}"),
            Self::NeverStarted => formatter.write_str("probe never started"),
            Self::NoChip => formatter.write_str("probe reported no chip identity"),
            Self::Revision { found, lowest } => write!(
                formatter,
                "chip revision {found} is older than the lowest accepted revision {lowest}"
            ),
            Self::NoTimer => formatter.write_str("probe reported no timer result"),
            Self::Timer {
                requested_ms,
                elapsed_ms,
            } => write!(
                formatter,
                "timer for {requested_ms} ms fired after {elapsed_ms} ms"
            ),
            Self::RadioDelay => write!(
                formatter,
                "probe must report a minimum radio wait of at least {MINIMUM_RADIO_WAIT_US} microseconds"
            ),
            Self::NoSockets => {
                formatter.write_str("probe must open UDP and TCP sockets before Wi-Fi starts")
            }
            Self::NoWifi => formatter.write_str("probe needs one successful Wi-Fi initialization"),
            Self::WifiStorage => {
                formatter.write_str("the Wi-Fi driver must report NVS flash disabled at startup")
            }
            Self::WifiAddress => {
                formatter.write_str("probe requested a Wi-Fi address from the host chip")
            }
            Self::NoDisplayClock => {
                formatter.write_str("probe never reported an accepted display clock source")
            }
            Self::ReportMapRejected => {
                formatter.write_str("framework parser rejected the report descriptor")
            }
            Self::MissingReport(report) => write!(
                formatter,
                "framework parser found no {:?} report {} with {} bytes",
                report.direction, report.identifier, report.bytes
            ),
            Self::RadioMemory => formatter.write_str("radio startup ran out of memory"),
            Self::NoRadioOutcome => {
                formatter.write_str("probe reported no outcome of the start of the coprocessor")
            }
            Self::NoSecondRadioOutcome => formatter
                .write_str("probe reported no outcome of a second start of the coprocessor"),
            Self::Retry { first, again } => write!(
                formatter,
                "a retry of the coprocessor met {again:?} after a first start that met {first:?}"
            ),
            Self::PinConflict(line) => write!(formatter, "probe found a pin conflict: {line}"),
            Self::NoCardOutcome => {
                formatter.write_str("probe reported no answer of the card check between the starts")
            }
            Self::NoSecondCardOutcome => formatter
                .write_str("probe reported no answer of the card check after the second start"),
            Self::CardRetry { first, again } => write!(
                formatter,
                "a card check after a failed start of the coprocessor met {again:?} after a check that met {first:?}"
            ),
            Self::Unfinished => formatter.write_str("probe never finished"),
        }
    }
}

impl std::error::Error for ProbeFault {}

fn crash(line: &str) -> bool {
    CRASH_MARKERS.iter().any(|marker| line.contains(marker))
        || (line.starts_with("E (") && BOOT_FAULT_TAGS.iter().any(|tag| line.contains(tag)))
}

fn statements(transcript: &str) -> impl Iterator<Item = &str> {
    transcript
        .lines()
        .filter_map(|line| line.trim_end().strip_prefix(PREFIX))
}

fn out_of_memory(statement: &str) -> bool {
    ["radio failed: ", "radio again failed: "]
        .iter()
        .any(|prefix| {
            statement
                .strip_prefix(prefix)
                .and_then(|reason| reason.split_whitespace().next())
                == Some("ESP_ERR_NO_MEM")
        })
}

fn radio_outcome(transcript: &str, prefix: &str) -> Option<RadioStart> {
    statements(transcript)
        .filter_map(|statement| statement.strip_prefix(prefix))
        .find_map(|outcome| match outcome {
            "started" => Some(RadioStart::Started),
            "waiting" => Some(RadioStart::Waiting),
            failed => failed
                .strip_prefix("failed: ")
                .map(|error| RadioStart::Failed(error.to_owned())),
        })
}

fn card_outcome(transcript: &str, prefix: &str) -> Option<CardCheck> {
    statements(transcript)
        .filter_map(|statement| statement.strip_prefix(prefix))
        .find_map(|answer| match answer {
            "ready" => Some(CardCheck::Ready),
            "unformatted" => Some(CardCheck::Unformatted),
            "silent" => Some(CardCheck::Silent),
            _ => None,
        })
}

fn field<T: std::str::FromStr>(statement: &str, key: &str) -> Option<T> {
    statement
        .split_whitespace()
        .filter_map(|token| token.split_once('='))
        .find(|(name, _)| *name == key)
        .and_then(|(_, value)| value.parse().ok())
}

fn report(statement: &str) -> Option<Report> {
    let fields = statement.strip_prefix("report ")?;
    if field::<u64>(fields, "protocol")? != REPORT_PROTOCOL {
        return None;
    }
    Some(Report {
        identifier: field(fields, "id")?,
        direction: direction(field(fields, "type")?)?,
        bytes: field(fields, "bytes")?,
    })
}

pub fn settled(transcript: &str) -> bool {
    transcript.lines().any(crash) || statements(transcript).any(|statement| statement == FINISHED)
}

pub fn verdict(transcript: &str, lowest_revision: u16) -> Result<Observation, ProbeFault> {
    if let Some(line) = transcript.lines().find(|line| crash(line)) {
        return Err(ProbeFault::Crashed(line.trim_end().to_owned()));
    }
    if !statements(transcript).any(|statement| statement == STARTED) {
        return Err(ProbeFault::NeverStarted);
    }
    let (cores, revision) = statements(transcript)
        .filter_map(|statement| statement.strip_prefix("chip "))
        .find_map(|fields| Some((field(fields, "cores")?, field(fields, "revision")?)))
        .ok_or(ProbeFault::NoChip)?;
    if revision < lowest_revision {
        return Err(ProbeFault::Revision {
            found: revision,
            lowest: lowest_revision,
        });
    }
    let (requested_ms, elapsed_ms) = statements(transcript)
        .filter_map(|statement| statement.strip_prefix("timer "))
        .find_map(|fields| {
            Some((
                field::<u64>(fields, "requested_ms")?,
                field::<u64>(fields, "elapsed_ms")?,
            ))
        })
        .ok_or(ProbeFault::NoTimer)?;
    if !(requested_ms..=requested_ms.saturating_add(TIMER_SLACK_MILLISECONDS)).contains(&elapsed_ms)
    {
        return Err(ProbeFault::Timer {
            requested_ms,
            elapsed_ms,
        });
    }
    let mut delays = statements(transcript).filter_map(|line| line.strip_prefix("sdio "));
    let minimum = delays
        .next()
        .and_then(|fields| field::<u64>(fields, "minimum_us"));
    if !matches!(minimum, Some(MINIMUM_RADIO_WAIT_US..)) || delays.next().is_some() {
        return Err(ProbeFault::RadioDelay);
    }
    if transcript.lines().any(|line| {
        line.contains("system_api: 0 mac type is incorrect")
            || line.contains("system_api: 1 mac type is incorrect")
    }) {
        return Err(ProbeFault::WifiAddress);
    }
    let mut network = transcript.lines().map(str::trim_end).filter(|line| {
        line.starts_with("probe sockets ")
            || line.starts_with("probe wifi ")
            || line.contains("wifi:config NVS flash:")
    });
    if network.next() != Some("probe sockets ready") {
        return Err(ProbeFault::NoSockets);
    }
    let storage = network
        .next()
        .and_then(|line| line.strip_prefix("I ("))
        .and_then(|line| line.split_once(") wifi:config NVS flash: "));
    if !matches!(storage, Some((time, "disabled")) if time.parse::<u64>().is_ok()) {
        return Err(ProbeFault::WifiStorage);
    }
    if network.next() != Some("probe wifi initialized") || network.next().is_some() {
        return Err(ProbeFault::NoWifi);
    }
    if !statements(transcript).any(|statement| statement == DISPLAY_CLOCK) {
        return Err(ProbeFault::NoDisplayClock);
    }
    if statements(transcript).any(|statement| statement == REJECTED_MAP) {
        return Err(ProbeFault::ReportMapRejected);
    }
    let reports: Vec<Report> = statements(transcript).filter_map(report).collect();
    if let Some(missing) = required_reports()
        .into_iter()
        .find(|required| !reports.contains(required))
    {
        return Err(ProbeFault::MissingReport(missing));
    }
    if statements(transcript).any(out_of_memory) {
        return Err(ProbeFault::RadioMemory);
    }
    if let Some(conflict) = transcript
        .lines()
        .find(|line| line.contains("gpio: conflict found for GPIO["))
    {
        return Err(ProbeFault::PinConflict(conflict.to_owned()));
    }
    let radio = radio_outcome(transcript, RADIO).ok_or(ProbeFault::NoRadioOutcome)?;
    let card = card_outcome(transcript, CARD).ok_or(ProbeFault::NoCardOutcome)?;
    let radio_again =
        radio_outcome(transcript, RADIO_AGAIN).ok_or(ProbeFault::NoSecondRadioOutcome)?;
    let card_again = card_outcome(transcript, CARD_AGAIN).ok_or(ProbeFault::NoSecondCardOutcome)?;
    if matches!(radio, RadioStart::Failed(_)) && radio_again != radio {
        return Err(ProbeFault::Retry {
            first: radio,
            again: radio_again,
        });
    }
    if matches!(radio_again, RadioStart::Failed(_)) && card_again != card {
        return Err(ProbeFault::CardRetry {
            first: card,
            again: card_again,
        });
    }
    if !statements(transcript).any(|statement| statement == FINISHED) {
        return Err(ProbeFault::Unfinished);
    }
    Ok(Observation {
        cores,
        revision,
        elapsed_ms,
        reports,
        radio,
        radio_again,
        card,
        card_again,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceObservation {
    pub future_bytes: u32,
    pub shared_bytes: u32,
    pub reads: u32,
    pub waits: u32,
    pub main_stack_free: u32,
    pub boot_key_high: bool,
    pub power_key_high: bool,
    pub usb_started: bool,
    pub guard_started: bool,
    pub store_opened: bool,
    pub radio: RadioStart,
    pub image: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceFault {
    Crashed(String),
    NeverStarted,
    NoStream,
    NoFuture,
    Future { bytes: u64, bound: u32 },
    FewStatuses { seen: usize },
    ReadsStandStill { earlier: u32, later: u32 },
    WaitsStandStill { first: u32, last: u32 },
    NoConsoleReply(&'static str),
    ConsoleEcho,
    RadioMemory,
    NoRadioOutcome,
    NoStatusAfterRadio,
    NoImageState,
}

impl fmt::Display for DeviceFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Crashed(line) => write!(formatter, "program stopped with: {line}"),
            Self::NeverStarted => formatter.write_str("device program never started"),
            Self::NoStream => formatter.write_str(
                "the stream never started both channels, so its driver refused the format or the wires",
            ),
            Self::NoFuture => formatter.write_str("device program needs the future and shared state sizes"),
            Self::Future { bytes, bound } => write!(
                formatter,
                "the future and shared state take {bytes} bytes, and the bound is {bound}"
            ),
            Self::FewStatuses { seen } => write!(
                formatter,
                "device program printed {seen} of {DEVICE_STATUSES} status statements"
            ),
            Self::ReadsStandStill { earlier, later } => write!(
                formatter,
                "the sampler read count went from {earlier} to {later}"
            ),
            Self::WaitsStandStill { first, last } => write!(
                formatter,
                "the count of waits went from {first} to {last}, so the tasks stand still"
            ),
            Self::NoConsoleReply(reply) => {
                write!(formatter, "the console gave no reply that starts with {reply:?}")
            }
            Self::ConsoleEcho => {
                formatter.write_str("a line of the transcript shows the passphrase that the probe typed")
            }
            Self::RadioMemory => formatter.write_str("radio startup ran out of memory"),
            Self::NoRadioOutcome => {
                formatter.write_str("device program stated no outcome of the start of the radio")
            }
            Self::NoStatusAfterRadio => formatter.write_str(
                "no status after the outcome of the radio shows a wait count that grew",
            ),
            Self::NoImageState => formatter.write_str(
                "device program stated no slot state of its image and no outcome of its confirmation",
            ),
        }
    }
}

impl std::error::Error for DeviceFault {}

pub const DEVICE_STATUSES: usize = 3;

pub const CONSOLE_PASSPHRASE: &str = "correct horse battery";
pub const CONSOLE_REPLIES: [&str; 6] = [
    "console wifi kept name=12 passphrase=21",
    "console wifi state=",
    "console wifi forgot",
    "console info version=",
    "console line dropped: too long",
    "console broker state=",
];

static CONSOLE_LINES: std::sync::LazyLock<[String; CONSOLE_REPLIES.len()]> =
    std::sync::LazyLock::new(|| {
        use device_core::console::LINE_CAPACITY;
        [
            format!("wifi join emulated-net\t{CONSOLE_PASSPHRASE}"),
            String::from("wifi status"),
            String::from("wifi forget"),
            format!("{:<width$}", "info", width = LINE_CAPACITY),
            format!("{:<width$}", "info", width = LINE_CAPACITY + 1),
            String::from("broker status"),
        ]
    });

fn missing_reply(transcript: &str, replies: &[&'static str]) -> Option<&'static str> {
    let mut lines = transcript.lines();
    replies
        .iter()
        .copied()
        .find(|reply| !lines.any(|line| line.starts_with(reply)))
}

#[must_use]
pub fn console_typing_due(transcript: &str, typed: usize) -> Option<&'static str> {
    let line = CONSOLE_LINES.get(typed)?;
    if transcript
        .lines()
        .any(|statement| statement.starts_with("knob status "))
        && missing_reply(transcript, CONSOLE_REPLIES.get(..typed)?).is_none()
    {
        Some(line.as_str())
    } else {
        None
    }
}

pub fn device_settled(transcript: &str) -> bool {
    transcript.lines().any(crash)
        || (statuses(transcript).count() >= DEVICE_STATUSES
            && missing_reply(transcript, &CONSOLE_REPLIES).is_none()
            && later_waits(transcript).is_some())
}

fn device_statements(transcript: &str) -> impl Iterator<Item = &str> {
    transcript
        .lines()
        .filter_map(|line| line.trim_end().strip_prefix(DEVICE_PREFIX))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Status {
    reads: u32,
    waits: u32,
    main_stack_free: u32,
}

fn statuses(transcript: &str) -> impl Iterator<Item = Status> {
    device_statements(transcript)
        .filter_map(|statement| statement.strip_prefix("status "))
        .filter_map(|fields| {
            Some(Status {
                reads: field(fields, "reads")?,
                waits: field(fields, "waits")?,
                main_stack_free: field(fields, "main_stack_free")?,
            })
        })
}

fn device_radio(transcript: &str) -> Option<(RadioStart, impl Iterator<Item = &str>)> {
    let mut statements = device_statements(transcript);
    let outcome =
        statements
            .by_ref()
            .find_map(|statement| match statement.strip_prefix(RADIO)? {
                "started" => Some(RadioStart::Started),
                failed => failed
                    .strip_prefix("failed: ")
                    .map(|error| RadioStart::Failed(error.to_owned())),
            })?;
    Some((outcome, statements))
}

fn later_waits(transcript: &str) -> Option<u32> {
    let (_, mut after) = device_radio(transcript)?;
    after.find_map(|statement| field(statement.strip_prefix(LATER)?, "waits"))
}

fn task_sizes(transcript: &str, bound: u32) -> Result<(u32, u32), DeviceFault> {
    let mut measured = None;
    let mut awaiting_sizes = false;
    for statement in device_statements(transcript) {
        if statement.starts_with("started ") {
            if awaiting_sizes {
                return Err(DeviceFault::NoFuture);
            }
            awaiting_sizes = true;
            continue;
        }
        let Some(fields) = statement.strip_prefix("future ") else {
            continue;
        };
        if !awaiting_sizes {
            return Err(DeviceFault::NoFuture);
        }
        awaiting_sizes = false;
        let size = |name| {
            field::<u32>(fields, name)
                .filter(|&bytes| bytes > 0)
                .ok_or(DeviceFault::NoFuture)
        };
        let future = size("bytes")?;
        let shared = size("shared")?;
        let bytes = u64::from(future) + u64::from(shared);
        if bytes > u64::from(bound) {
            return Err(DeviceFault::Future { bytes, bound });
        }
        measured = Some((future, shared));
    }
    if awaiting_sizes {
        return Err(DeviceFault::NoFuture);
    }
    measured.ok_or(DeviceFault::NoFuture)
}

pub fn device_verdict(
    transcript: &str,
    future_bound: u32,
) -> Result<DeviceObservation, DeviceFault> {
    if let Some(line) = transcript.lines().find(|line| crash(line)) {
        return Err(DeviceFault::Crashed(line.trim_end().to_owned()));
    }
    let (boot_key_high, power_key_high, usb_started, guard_started, store_opened, stream_started) =
        device_statements(transcript)
            .filter_map(|statement| statement.strip_prefix("started "))
            .find_map(|fields| {
                Some((
                    field(fields, "boot_key_high")?,
                    field(fields, "power_key_high")?,
                    field(fields, "usb")?,
                    field(fields, "guard")?,
                    field(fields, "store")?,
                    field::<bool>(fields, "stream")?,
                ))
            })
            .ok_or(DeviceFault::NeverStarted)?;
    if !stream_started {
        return Err(DeviceFault::NoStream);
    }
    let (future_bytes, shared_bytes) = task_sizes(transcript, future_bound)?;
    let seen: Vec<Status> = statuses(transcript).take(DEVICE_STATUSES).collect();
    let (Some(first), Some(last), true) =
        (seen.first(), seen.last(), seen.len() == DEVICE_STATUSES)
    else {
        return Err(DeviceFault::FewStatuses { seen: seen.len() });
    };
    if let Some((earlier, later)) = seen
        .iter()
        .zip(seen.iter().skip(1))
        .find(|(earlier, later)| later.reads <= earlier.reads)
    {
        return Err(DeviceFault::ReadsStandStill {
            earlier: earlier.reads,
            later: later.reads,
        });
    }
    if last.waits <= first.waits {
        return Err(DeviceFault::WaitsStandStill {
            first: first.waits,
            last: last.waits,
        });
    }
    if let Some(reply) = missing_reply(transcript, &CONSOLE_REPLIES) {
        return Err(DeviceFault::NoConsoleReply(reply));
    }
    if transcript.contains(CONSOLE_PASSPHRASE) {
        return Err(DeviceFault::ConsoleEcho);
    }
    if device_statements(transcript).any(out_of_memory) {
        return Err(DeviceFault::RadioMemory);
    }
    let (radio, _) = device_radio(transcript).ok_or(DeviceFault::NoRadioOutcome)?;
    if later_waits(transcript).is_none_or(|waits| waits <= last.waits) {
        return Err(DeviceFault::NoStatusAfterRadio);
    }
    let image = device_statements(transcript)
        .filter_map(|statement| statement.strip_prefix("image "))
        .find_map(|fields| {
            field::<String>(fields, "confirmed")?;
            field::<String>(fields, "state")
        })
        .ok_or(DeviceFault::NoImageState)?;
    Ok(DeviceObservation {
        future_bytes,
        shared_bytes,
        reads: last.reads,
        waits: last.waits,
        main_stack_free: last.main_stack_free,
        boot_key_high,
        power_key_high,
        usb_started,
        guard_started,
        store_opened,
        radio,
        image,
    })
}

const ENDING_LINES: usize = 5;

#[must_use]
pub fn emulator_ending(exit: Option<&str>, errors: &str) -> String {
    let how = exit.map_or_else(
        || "the emulator ran until the probe stopped it".to_owned(),
        |status| format!("the emulator ended with {status}"),
    );
    let lines: Vec<&str> = errors
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let last = lines
        .get(lines.len().saturating_sub(ENDING_LINES)..)
        .unwrap_or_default();
    if last.is_empty() {
        format!("{how}, and its error stream stayed empty")
    } else {
        format!(
            "{how}, and its error stream ended with: {}",
            last.join(" | ")
        )
    }
}

pub fn emulated_fuses() -> Vec<u8> {
    let word = FUSE_WAFER_MINOR
        | ((FUSE_WAFER_MAJOR & 0x3) << 4)
        | (FUSE_BLOCK_MINOR << 8)
        | ((FUSE_WAFER_MAJOR >> 2) << 23);
    let mut fuses = Vec::from([0_u8; FUSE_BYTES]);
    if let Some(target) = fuses.get_mut(FUSE_VERSION_WORD..FUSE_VERSION_WORD + 4) {
        target.copy_from_slice(&word.to_le_bytes());
    }
    fuses
}

#[must_use]
pub fn console_emulator_arguments(image: &str, fuses: &str) -> Vec<String> {
    emulator_arguments(image, fuses, "")
        .into_iter()
        .map(|argument| {
            if argument == "file:" {
                "stdio".to_owned()
            } else {
                argument
            }
        })
        .collect()
}

pub fn emulator_arguments(image: &str, fuses: &str, transcript: &str) -> Vec<String> {
    Vec::from([
        "-machine".to_owned(),
        "esp32p4".to_owned(),
        "-display".to_owned(),
        "none".to_owned(),
        "-monitor".to_owned(),
        "none".to_owned(),
        "-serial".to_owned(),
        format!("file:{transcript}"),
        "-drive".to_owned(),
        format!("file={image},if=mtd,format=raw"),
        "-drive".to_owned(),
        format!("file={fuses},if=none,format=raw,id=efuse"),
        "-global".to_owned(),
        "driver=nvram.esp32p4.efuse,property=drive,value=efuse".to_owned(),
    ])
}

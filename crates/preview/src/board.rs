use co5300::{Brightness, DISPLAY_OFF, DISPLAY_ON};
use device_core::{
    binding::Profile,
    broker,
    console::{LineBuffer, Reply},
    diagnostics::{CardAnswer, ProgramCounters, ProgramStart, UsbCounters, WifiReading},
    hid::Report,
    host::HostGauges,
    input::{contact::Point, keys::KeySample, knob::KnobSample},
    layout::PANEL,
    midi::Packets,
    mqtt::Status,
    power::Charge,
    profile::{self, RECORD_CAPACITY},
    settings::{RECORD_BYTES, RadioHost, Settings, decode, encode},
    system::ReportHost,
    time::Micros,
    update::Revision,
    wifi::{self, Lengths},
};
pub use device_runtime::{System, run, slots::Slots};
use device_runtime::{
    board::{Board, Ports},
    broker::ANNOUNCE_BYTES,
    ports::{
        AudioIo, BluetoothIo, BrokerChange, BrokerFault, BrokerIo, BrokerStore, ByteLink,
        CaptureFault, CaptureIo, CardIo, ClockFault, ClockIo, Connection, ConsoleIo,
        ControllerFault, ControllerIo, CredentialsStore, Delivery, Drive, HidIo, KeysIo, KnobIo,
        LinkLost, MidiIo, MidiRefused, MotionFault, MotionIo, MotorIo, NetworkTime, PanelFault,
        PanelIo, PlaybackFault, PlaybackIo, PowerFault, PowerIo, ProfileStore, ProgramIo, Publish,
        SettingsStore, StoreFault, TimeFault, Timebase, UpdateFault, UpdateIo, UsbWatch,
        WifiChange, WifiIo,
    },
    slots::{LinkMemory, Restart, SLOTS, stored},
};
pub use device_ui::canvas::PIXELS;
use host_link::{
    FRAME_CAPACITY,
    frame::{self, Decoder, Feed},
    message::{self, Kind, Message, PAYLOAD_CAPACITY},
};
use p4knob_bsp::{
    audio::{SAMPLE_HZ, STREAM_BUFFER_FRAMES, STREAM_BUFFERS, STREAM_LAG_MS},
    timing::{
        CONTROLLER_PERIOD_US, KEY_SAMPLE_US, KEY_SETTLE_SAMPLES, KNOB_SAMPLE_US,
        KNOB_SETTLE_SAMPLES,
    },
};
use std::{
    cell::Cell,
    fmt, fs,
    future::{Future, poll_fn},
    io,
    marker::PhantomData,
    path::{Path, PathBuf},
    pin::Pin,
    sync::mpsc::{Receiver, Sender, channel},
    task::{Context, Poll, Waker},
};

/// The most polls that one settling takes before the bench calls the tasks stuck.
const POLL_LIMIT: usize = 10_000;
/// How long a knob switch stays closed in one detent, which is the shortest closure that the publisher measured.
const DETENT_CLOSED_US: u64 = 5_000;

/// The clock of one bench, in microseconds.
pub struct Clock(Cell<u64>);

impl Clock {
    pub const fn new() -> Self {
        Self(Cell::new(0))
    }

    fn now(&self) -> Micros {
        Micros(self.0.get())
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}

/// The last pixel of the panel on each axis.
const LAST: u16 = PANEL.diameter - 1;
const REPORT_REGISTER: [u8; 2] = [0xD0, 0x00];
const CHECK_CODE_REGISTER: [u8; 2] = [0xD1, 0xFC];
const RESOLUTION_REGISTER: [u8; 2] = [0xD1, 0xF8];
const PROJECT_REGISTER: [u8; 2] = [0xD2, 0x04];
const REPORT_BYTES: usize = 10;
const ANSWER_BYTES: usize = 4;
/// The bytes of one frame as the panel takes it, two per pixel.
pub const FRAME_BYTES: usize = 2 * PIXELS;

/// The capacitive controller behind its port, with the finger that the bench moves.
pub struct Controller {
    /// The finger position in the controller's own axes.
    finger: Cell<Option<(u16, u16)>>,
    silent: Cell<bool>,
    garbled: Cell<u32>,
    held_in_reset: Cell<bool>,
    resets: Cell<u32>,
    selected: Cell<[u8; 2]>,
}

impl Controller {
    const fn new() -> Self {
        Self {
            finger: Cell::new(None),
            silent: Cell::new(false),
            garbled: Cell::new(0),
            held_in_reset: Cell::new(false),
            resets: Cell::new(0),
            selected: Cell::new([0; 2]),
        }
    }

    /// Makes the controller take no transfer, or lets it answer again.
    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    /// Gives the next reports a wrong acknowledge byte.
    pub fn garble(&self, reports: u32) {
        self.garbled.set(reports);
    }

    /// How often the reset line held the controller and let it run again.
    pub fn resets(&self) -> u32 {
        self.resets.get()
    }

    /// Puts a finger at a position in the controller's own axes, or lifts it.
    pub fn place(&self, position: Option<(u16, u16)>) {
        self.finger.set(position);
    }

    /// The report that the controller gives for its finger.
    pub fn report(&self) -> [u8; REPORT_BYTES] {
        let mut report = [0; REPORT_BYTES];
        let garbled = self.garbled.get();
        report[6] = if garbled > 0 { 0x00 } else { 0xAB };
        self.garbled.set(garbled.saturating_sub(1));
        if let Some((x, y)) = self.finger.get() {
            let [x_high, x_low] = (x << 4).to_be_bytes();
            let [y_high, y_low] = (y << 4).to_be_bytes();
            report[0] = 0x06;
            report[1] = x_high;
            report[2] = y_high;
            report[3] = x_low | (y_low >> 4);
            report[5] = 1;
        }
        report
    }
}

/// The real-time clock behind the bus, as the registers that a write sets and a read takes.
///
/// The model counts no time, so a read gives the time of the last write.
pub struct Calendar {
    registers: Cell<[u8; Self::REGISTERS]>,
    /// The register that the next transfer starts from.
    pointer: Cell<u8>,
    silent: Cell<bool>,
    transfers: Cell<u32>,
}

impl Calendar {
    /// The registers `00h` through `11h`, after which the address wraps to `00h`.
    const REGISTERS: usize = 0x12;
    /// The registers after a start of the chip: the oscillator flag set and 2000-01-01, a Saturday.
    const RESET: [u8; Self::REGISTERS] = [
        0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x01, 0x06, 0x01, 0x00, 0x80, 0x80, 0x80, 0x80,
        0x80, 0x00, 0x18,
    ];

    const fn new() -> Self {
        Self {
            registers: Cell::new(Self::RESET),
            pointer: Cell::new(0),
            silent: Cell::new(false),
            transfers: Cell::new(0),
        }
    }

    /// Takes the bytes of a write as a chip that kept them before the start.
    pub fn keep(&self, written: &[u8]) {
        self.store(written);
    }

    /// The registers from `Control_1` through the years register.
    pub fn registers(&self) -> [u8; 11] {
        let mut shown = [0; 11];
        shown.copy_from_slice(&self.registers.get()[..11]);
        shown
    }

    /// Makes the chip take no transfer, or lets it answer again.
    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    /// How many transfers the bus task began with the chip, the refused ones included.
    pub fn transfers(&self) -> u32 {
        self.transfers.get()
    }

    /// The register after one, which wraps from the last register to the first.
    fn next(register: u8) -> u8 {
        if usize::from(register) + 1 >= Self::REGISTERS {
            0
        } else {
            register + 1
        }
    }

    fn store(&self, written: &[u8]) {
        let Some((first, bytes)) = written.split_first() else {
            return;
        };
        let mut registers = self.registers.get();
        let mut register = *first;
        for byte in bytes {
            if let Some(place) = registers.get_mut(usize::from(register)) {
                *place = *byte;
            }
            register = Self::next(register);
        }
        self.registers.set(registers);
        self.pointer.set(register);
    }

    fn begin(&self) -> Result<(), ClockFault> {
        self.transfers.set(self.transfers.get() + 1);
        if self.silent.get() {
            Err(ClockFault)
        } else {
            Ok(())
        }
    }
}

/// The power manager behind the bus, as the registers that the bench sets.
pub struct PowerManager {
    identity: Cell<u8>,
    status: Cell<[u8; 2]>,
    percent: Cell<u8>,
    silent: Cell<bool>,
    transfers: Cell<u32>,
}

impl PowerManager {
    /// Status 1 with a connected battery.
    pub const CONNECTED: u8 = 1 << 3;
    /// Status 2 in charge mode 1, which charges.
    pub const CHARGING: u8 = 1 << 5;
    /// Status 2 in charge mode 2, which discharges.
    pub const DISCHARGING: u8 = 2 << 5;
    /// Status 2 with the charger done outside both charge modes.
    pub const CHARGER_DONE: u8 = 4;

    /// Status 2 that states what the charger does.
    #[must_use]
    pub const fn charger(charge: Charge) -> u8 {
        match charge {
            Charge::Charging => Self::CHARGING,
            Charge::Charged => Self::CHARGER_DONE,
            Charge::Discharging => Self::DISCHARGING,
            Charge::Idle => 0,
        }
    }

    /// An AXP2101 with a connected battery at 82 percent that runs the device.
    const fn new() -> Self {
        Self {
            identity: Cell::new(0x4A),
            status: Cell::new([Self::CONNECTED, Self::DISCHARGING]),
            percent: Cell::new(82),
            silent: Cell::new(false),
            transfers: Cell::new(0),
        }
    }

    /// Sets the identity register, which names the chip.
    pub fn set_identity(&self, identity: u8) {
        self.identity.set(identity);
    }

    /// Sets the two status registers and the battery percentage.
    pub fn state(&self, status: [u8; 2], percent: u8) {
        self.status.set(status);
        self.percent.set(percent);
    }

    /// Makes the power manager take no transfer, or lets it answer again.
    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    /// How many transfers the bus task began with the power manager, the refused ones included.
    pub fn transfers(&self) -> u32 {
        self.transfers.get()
    }

    fn value(&self, register: u8) -> u8 {
        let [status_1, status_2] = self.status.get();
        match register {
            0x00 => status_1,
            0x01 => status_2,
            0x03 => self.identity.get(),
            0xA4 => self.percent.get(),
            _ => 0,
        }
    }
}

/// The motion sensor behind the bus, held at the reading that the bench gives it.
///
/// It gives that reading once the bus task read its identity and wrote each setup register of the publisher's example, and zeros before.
pub struct MotionSensor {
    identity: Cell<u8>,
    identified: Cell<bool>,
    /// The values of the setup registers, in the order of the setup.
    setup: Cell<[u8; qmi8658::SETUP.len()]>,
    sample: Cell<[i16; 3]>,
    silent: Cell<bool>,
    refusing: Cell<bool>,
    transfers: Cell<u32>,
}

impl MotionSensor {
    /// A QMI8658 that lies flat, with one standard gravity along its Z axis.
    const fn new() -> Self {
        Self {
            identity: Cell::new(qmi8658::IDENTITY),
            identified: Cell::new(false),
            setup: Cell::new([0; qmi8658::SETUP.len()]),
            sample: Cell::new([0, 0, 4096]),
            silent: Cell::new(false),
            refusing: Cell::new(false),
            transfers: Cell::new(0),
        }
    }

    /// Holds the sensor at a reading in counts along X, Y, and Z.
    pub fn hold(&self, sample: [i16; 3]) {
        self.sample.set(sample);
    }

    /// Turns the sensor a quarter turn about its X axis.
    pub fn tilt(&self) {
        let [x, y, z] = self.sample.get();
        self.sample.set([x, z.saturating_neg(), y]);
    }

    /// Sets the identity register, which names the chip.
    pub fn set_identity(&self, identity: u8) {
        self.identity.set(identity);
    }

    /// Makes the sensor take no transfer, or lets it answer again.
    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    /// Makes the sensor refuse each write, or take writes again.
    pub fn refuse_writes(&self, refusing: bool) {
        self.refusing.set(refusing);
    }

    /// How many transfers the bus task began with the sensor, the refused ones included.
    pub fn transfers(&self) -> u32 {
        self.transfers.get()
    }

    /// Whether the bus task read the identity and wrote each setup value of the example.
    fn running(&self) -> bool {
        self.identified.get() && self.setup.get() == qmi8658::SETUP.map(|[_, value]| value)
    }

    fn count(&self) {
        self.transfers.set(self.transfers.get().saturating_add(1));
    }
}

/// The register of the playback codec whose two lowest bits silence the two channels of the output path.
const OUTPUT_FORMAT_REGISTER: u8 = 0x40;
const OUTPUT_SILENT_BITS: u8 = 0x03;

/// One transfer that the playback codec took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecTransfer {
    Write { register: u8, value: u8 },
    Read { register: u8, value: u8 },
}

/// The playback codec behind the bus, with the amplifier that follows it and the stream clocks that it needs.
///
/// The speaker sounds while the amplifier is on and a start over running clocks ended the silence of the output path.
pub struct Codec {
    registers: Cell<[u8; 256]>,
    amplifier: Cell<bool>,
    silent: Cell<bool>,
    /// The transfers that the codec still takes before it refuses the rest, or none while it takes each one.
    takes: Cell<Option<u32>>,
    refusals: Cell<u32>,
    clocked: Cell<bool>,
    sounding: Cell<bool>,
    transfers: Cell<Vec<CodecTransfer>>,
    /// Each switch of the amplifier with its time.
    switches: Cell<Vec<(u64, bool)>>,
}

impl Codec {
    /// A codec whose registers read as zeros, whose amplifier is off, and whose stream clocks run.
    const fn new() -> Self {
        Self {
            registers: Cell::new([0; 256]),
            amplifier: Cell::new(false),
            silent: Cell::new(false),
            takes: Cell::new(None),
            refusals: Cell::new(0),
            clocked: Cell::new(true),
            sounding: Cell::new(false),
            transfers: Cell::new(Vec::new()),
            switches: Cell::new(Vec::new()),
        }
    }

    /// Makes the codec take no transfer, or lets it answer again.
    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    /// Lets the codec take this many transfers and refuse each later one.
    pub fn refuse_after(&self, transfers: u32) {
        self.takes.set(Some(transfers));
    }

    /// Lets the codec take each transfer again.
    pub fn take_all(&self) {
        self.takes.set(None);
    }

    /// Stops the clocks of the stream, which no adapter may do, so the output path loses its supply.
    pub fn stall_clocks(&self) {
        self.clocked.set(false);
        self.sounding.set(false);
    }

    /// How many transfers the codec refused, which is one for each walk that it ended.
    pub fn refusals(&self) -> u32 {
        self.refusals.get()
    }

    /// Whether the amplifier is on.
    pub fn amplifies(&self) -> bool {
        self.amplifier.get()
    }

    /// Whether a sample that leaves the stream now reaches the ear.
    pub fn sounds(&self) -> bool {
        self.sounding.get()
    }

    /// Takes the transfers that the codec took since the last call, in order.
    pub fn transfers(&self) -> Vec<CodecTransfer> {
        self.transfers.take()
    }

    fn note(&self, transfer: CodecTransfer) {
        let mut transfers = self.transfers.take();
        transfers.push(transfer);
        self.transfers.set(transfers);
    }

    /// Counts one transfer and reports whether the codec refuses it.
    fn refuses(&self) -> bool {
        let refused = self.silent.get()
            || match self.takes.get() {
                Some(0) => true,
                Some(left) => {
                    self.takes.set(Some(left - 1));
                    false
                }
                None => false,
            };
        if refused {
            self.refusals.set(self.refusals.get().saturating_add(1));
        }
        refused
    }
}

/// The input codec behind the bus, as the registers that its transfers set and take.
///
/// The input path runs from the end of the silence of its inputs until their silence returns.
pub struct InputCodec {
    registers: Cell<[u8; 256]>,
    silent: Cell<bool>,
    takes: Cell<Option<u32>>,
    refusals: Cell<u32>,
    running: Cell<bool>,
    transfers: Cell<Vec<CodecTransfer>>,
    /// Each start and stop of the input path with its time.
    switches: Cell<Vec<(u64, bool)>>,
}

impl InputCodec {
    /// A codec whose registers read as zeros.
    const fn new() -> Self {
        Self {
            registers: Cell::new([0; 256]),
            silent: Cell::new(false),
            takes: Cell::new(None),
            refusals: Cell::new(0),
            running: Cell::new(false),
            transfers: Cell::new(Vec::new()),
            switches: Cell::new(Vec::new()),
        }
    }

    /// Makes the codec take no transfer, or lets it answer again.
    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    /// Lets the codec take this many transfers and refuse each later one.
    pub fn refuse_after(&self, transfers: u32) {
        self.takes.set(Some(transfers));
    }

    /// Lets the codec take each transfer again.
    pub fn take_all(&self) {
        self.takes.set(None);
    }

    /// How many transfers the codec refused, which is one for each walk that it ended.
    pub fn refusals(&self) -> u32 {
        self.refusals.get()
    }

    /// Whether the input path runs.
    pub fn runs(&self) -> bool {
        self.running.get()
    }

    /// The contents of the registers.
    pub fn registers(&self) -> [u8; 256] {
        self.registers.get()
    }

    /// Takes the transfers that the codec took since the last call, in order.
    pub fn transfers(&self) -> Vec<CodecTransfer> {
        self.transfers.take()
    }

    fn note(&self, transfer: CodecTransfer) {
        let mut transfers = self.transfers.take();
        transfers.push(transfer);
        self.transfers.set(transfers);
    }

    /// Counts one transfer and reports whether the codec refuses it.
    fn refuses(&self) -> bool {
        let refused = self.silent.get()
            || match self.takes.get() {
                Some(0) => true,
                Some(left) => {
                    self.takes.set(Some(left - 1));
                    false
                }
                None => false,
            };
        if refused {
            self.refusals.set(self.refusals.get().saturating_add(1));
        }
        refused
    }
}

/// The two registers that silence the first and the second pair of inputs of the input codec, and their two bits.
const INPUT_SILENCE_REGISTERS: [u8; 2] = [0x15, 0x14];
const INPUT_SILENT_BITS: u8 = 0x03;

/// The frames that the input channel holds, one buffer fewer than the ring, as the framework queues them.
const INPUT_CAPACITY: u64 = (STREAM_BUFFERS as u64 - 1) * STREAM_BUFFER_FRAMES as u64;

/// The microphones behind the input channel, which give one frame at each tick of the sample rate.
///
/// A frame carries the size of each microphone in force at its tick while the input path runs.
/// It carries the sizes that a stopped codec leaves on the data in wire otherwise, zero unless a case sets them.
/// The sign of each sample turns at each tick, and the channel keeps the frames that its queue holds and drops older ones.
pub struct Microphones {
    /// Each change of the sizes with the tick from which it holds, the first at tick zero.
    voices: Cell<Vec<(u64, [i16; 2])>>,
    /// Each change of the sizes that a stopped codec leaves, with the tick from which it holds.
    idle: Cell<Vec<(u64, [i16; 2])>>,
    /// Each start and stop of the input path with the tick from which it holds.
    runs: Cell<Vec<(u64, bool)>>,
    /// The tick up to which the channel has given or dropped its frames.
    given: Cell<u64>,
    /// Whether the channel gives no frame at all, as an input channel that never started gives none.
    stalled: Cell<bool>,
}

impl Microphones {
    const fn new() -> Self {
        Self {
            voices: Cell::new(Vec::new()),
            idle: Cell::new(Vec::new()),
            runs: Cell::new(Vec::new()),
            given: Cell::new(0),
            stalled: Cell::new(false),
        }
    }

    /// Makes the input channel give no frame, or lets it give frames again.
    pub fn stall(&self, stalled: bool) {
        self.stalled.set(stalled);
    }

    /// Gives the microphones the sizes of the left and the right sample from an instant on.
    fn speak(&self, now_us: u64, sizes: [i16; 2]) {
        let mut voices = self.voices.take();
        voices.push((Speaker::ticks_at(now_us), sizes));
        self.voices.set(voices);
    }

    /// Gives the frames of a stopped codec these sizes from an instant on.
    fn leave(&self, now_us: u64, sizes: [i16; 2]) {
        let mut idle = self.idle.take();
        idle.push((Speaker::ticks_at(now_us), sizes));
        self.idle.set(idle);
    }

    /// Notes a start or a stop of the input path at an instant.
    fn run(&self, now_us: u64, running: bool) {
        let mut runs = self.runs.take();
        runs.push((Speaker::ticks_at(now_us), running));
        self.runs.set(runs);
    }

    /// The sizes in force at a tick.
    fn sizes_at(voices: &[(u64, [i16; 2])], tick: u64) -> [i16; 2] {
        voices
            .iter()
            .rev()
            .find(|(from, _)| *from <= tick)
            .map_or([0, 0], |(_, sizes)| *sizes)
    }

    /// Gives the frames that arrived up to an instant and that the queue still holds, oldest first.
    fn listen(&self, now_us: u64, frames: &mut [[i16; 2]]) -> usize {
        if self.stalled.get() {
            return 0;
        }
        let now = Speaker::ticks_at(now_us);
        let first = self.given.get().max(now.saturating_sub(INPUT_CAPACITY));
        let waiting = usize::try_from(now.saturating_sub(first)).unwrap_or(usize::MAX);
        let given = waiting.min(frames.len());
        let (voices, idle, runs) = (self.voices.take(), self.idle.take(), self.runs.take());
        for (tick, frame) in (first..).zip(frames.iter_mut().take(given)) {
            let sign = if tick % 2 == 0 { 1 } else { -1 };
            let running = runs
                .iter()
                .rev()
                .find(|(from, _)| *from <= tick)
                .is_some_and(|(_, running)| *running);
            let sizes = Self::sizes_at(if running { &voices } else { &idle }, tick);
            *frame = sizes.map(|size| size.saturating_mul(sign));
        }
        self.voices.set(voices);
        self.idle.set(idle);
        self.runs.set(runs);
        self.given.set(first + given as u64);
        given
    }
}

/// How many samples the stream holds, which take the lag of the board crate to play.
const STREAM_CAPACITY: u64 = STREAM_LAG_MS as u64 * SAMPLE_HZ as u64 / 1_000;

/// One row of samples that the speaker played without a pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Burst {
    /// When the first sample entered the empty stream.
    pub started_us: u64,
    /// When the last sample left.
    pub ended_us: u64,
    pub samples: u64,
    /// The largest size of a sample.
    pub peak: u16,
    /// The samples that left while no sample reached the ear.
    pub lost: u64,
}

/// The speaker behind the stream, which plays one waiting sample at each tick of the sample rate.
pub struct Speaker {
    waiting: Cell<u64>,
    /// The ticks of the sample rate that the speaker has passed.
    ticks: Cell<u64>,
    /// The row of samples that plays, with the instant of its start in `started_us`.
    playing: Cell<Option<Burst>>,
    blocked: Cell<bool>,
    starts: Cell<Vec<u64>>,
    sounds: Cell<Vec<Burst>>,
}

impl Speaker {
    const fn new() -> Self {
        Self {
            waiting: Cell::new(0),
            ticks: Cell::new(0),
            playing: Cell::new(None),
            blocked: Cell::new(false),
            starts: Cell::new(Vec::new()),
            sounds: Cell::new(Vec::new()),
        }
    }

    /// Makes the stream take no sample, or lets it take samples again.
    pub fn block(&self, blocked: bool) {
        self.blocked.set(blocked);
    }

    const fn ticks_at(now_us: u64) -> u64 {
        now_us * SAMPLE_HZ as u64 / 1_000_000
    }

    /// Plays the waiting samples up to an instant, and counts each one as lost that leaves while nothing reaches the ear.
    fn settle(&self, now_us: u64, audible: bool) {
        let ticks = Self::ticks_at(now_us);
        let passed = ticks.saturating_sub(self.ticks.replace(ticks.max(self.ticks.get())));
        let left = passed.min(self.waiting.get());
        self.waiting.set(self.waiting.get() - left);
        let Some(mut playing) = self.playing.get() else {
            return;
        };
        if !audible {
            playing.lost += left;
        }
        if self.waiting.get() > 0 {
            self.playing.set(Some(playing));
            return;
        }
        // The last sample left at the tick that emptied the stream.
        let last_tick = ticks - (passed - left);
        playing.ended_us = (last_tick * 1_000_000).div_ceil(u64::from(SAMPLE_HZ));
        self.playing.set(None);
        let mut sounds = self.sounds.take();
        sounds.push(playing);
        self.sounds.set(sounds);
    }

    /// Takes the samples that fit and returns how many it took.
    fn take(&self, now_us: u64, audible: bool, samples: &[i16]) -> usize {
        self.settle(now_us, audible);
        if self.blocked.get() {
            return 0;
        }
        let room = STREAM_CAPACITY.saturating_sub(self.waiting.get());
        let taken = samples
            .len()
            .min(usize::try_from(room).unwrap_or(usize::MAX));
        let Some(taken_samples) = samples.get(..taken).filter(|taken| !taken.is_empty()) else {
            return 0;
        };
        let peak = taken_samples
            .iter()
            .map(|sample| sample.unsigned_abs())
            .max()
            .unwrap_or(0);
        let mut playing = self.playing.get().unwrap_or_else(|| {
            let mut starts = self.starts.take();
            starts.push(now_us);
            self.starts.set(starts);
            Burst {
                started_us: now_us,
                ended_us: now_us,
                samples: 0,
                peak: 0,
                lost: 0,
            }
        });
        playing.samples += taken as u64;
        playing.peak = playing.peak.max(peak);
        self.playing.set(Some(playing));
        self.waiting.set(self.waiting.get() + taken as u64);
        taken
    }
}

/// The shared bus behind its adapter, with the devices that the bench models on it.
pub struct FakeBus<'a> {
    controller: &'a Controller,
    calendar: &'a Calendar,
    power: &'a PowerManager,
    motion: &'a MotionSensor,
    codec: &'a Codec,
    input: &'a InputCodec,
    microphones: &'a Microphones,
    speaker: &'a Speaker,
    clock: &'a Clock,
}

impl FakeBus<'_> {
    /// Plays the waiting samples under the state of the codec before a transfer changes it.
    fn settle_speaker(&self) {
        self.speaker.settle(self.clock.now().0, self.codec.sounds());
    }
}

impl PlaybackIo for FakeBus<'_> {
    fn write(&mut self, register: u8, value: u8) -> Result<(), PlaybackFault> {
        let codec = self.codec;
        if codec.refuses() {
            return Err(PlaybackFault);
        }
        self.settle_speaker();
        codec.note(CodecTransfer::Write { register, value });
        let mut registers = codec.registers.get();
        registers[usize::from(register)] = value;
        codec.registers.set(registers);
        if register == OUTPUT_FORMAT_REGISTER {
            // A start that ends the silence over running clocks reaches the ear, and each silence ends the sound.
            codec.sounding.set(
                value & OUTPUT_SILENT_BITS == 0 && codec.amplifier.get() && codec.clocked.get(),
            );
        }
        Ok(())
    }

    fn read(&mut self, register: u8) -> Result<u8, PlaybackFault> {
        let codec = self.codec;
        if codec.refuses() {
            return Err(PlaybackFault);
        }
        let value = codec.registers.get()[usize::from(register)];
        codec.note(CodecTransfer::Read { register, value });
        Ok(value)
    }

    fn amplify(&mut self, on: bool) {
        self.settle_speaker();
        let codec = self.codec;
        if codec.amplifier.replace(on) != on {
            let mut switches = codec.switches.take();
            switches.push((self.clock.now().0, on));
            codec.switches.set(switches);
        }
        if !on {
            codec.sounding.set(false);
        }
    }
}

impl CaptureIo for FakeBus<'_> {
    fn write(&mut self, register: u8, value: u8) -> Result<(), CaptureFault> {
        let input = self.input;
        if input.refuses() {
            return Err(CaptureFault);
        }
        input.note(CodecTransfer::Write { register, value });
        let mut registers = input.registers.get();
        registers[usize::from(register)] = value;
        input.registers.set(registers);
        if INPUT_SILENCE_REGISTERS.contains(&register) {
            let running = INPUT_SILENCE_REGISTERS
                .iter()
                .all(|silence| registers[usize::from(*silence)] & INPUT_SILENT_BITS == 0);
            if input.running.replace(running) != running {
                let mut switches = input.switches.take();
                switches.push((self.clock.now().0, running));
                input.switches.set(switches);
                self.microphones.run(self.clock.now().0, running);
            }
        }
        Ok(())
    }

    fn read(&mut self, register: u8) -> Result<u8, CaptureFault> {
        let input = self.input;
        if input.refuses() {
            return Err(CaptureFault);
        }
        let value = input.registers.get()[usize::from(register)];
        input.note(CodecTransfer::Read { register, value });
        Ok(value)
    }
}

/// The stream behind its port, which hands each sample to the speaker and takes each frame of the microphones of the bench.
pub struct FakeAudio<'a> {
    speaker: &'a Speaker,
    codec: &'a Codec,
    microphones: &'a Microphones,
    clock: &'a Clock,
}

impl AudioIo for FakeAudio<'_> {
    fn play(&mut self, samples: &[i16]) -> usize {
        self.speaker
            .take(self.clock.now().0, self.codec.sounds(), samples)
    }

    fn listen(&mut self, frames: &mut [[i16; 2]]) -> usize {
        self.microphones.listen(self.clock.now().0, frames)
    }
}

impl MotionIo for FakeBus<'_> {
    fn write(&mut self, bytes: [u8; 2]) -> Result<(), MotionFault> {
        let motion = self.motion;
        motion.count();
        if motion.silent.get() || motion.refusing.get() {
            return Err(MotionFault);
        }
        let [register, value] = bytes;
        let mut setup = motion.setup.get();
        for (held, [setup_register, _]) in setup.iter_mut().zip(qmi8658::SETUP) {
            if setup_register == register {
                *held = value;
            }
        }
        motion.setup.set(setup);
        Ok(())
    }

    fn read(&mut self, register: u8, bytes: &mut [u8]) -> Result<(), MotionFault> {
        let motion = self.motion;
        motion.count();
        if motion.silent.get() {
            return Err(MotionFault);
        }
        bytes.fill(0);
        if register == qmi8658::IDENTITY_REGISTER {
            motion.identified.set(true);
            if let Some(first) = bytes.first_mut() {
                *first = motion.identity.get();
            }
        } else if register == qmi8658::SAMPLE_START && motion.running() {
            let sample = motion.sample.get().map(i16::to_le_bytes);
            for (byte, value) in bytes.iter_mut().zip(sample.into_iter().flatten()) {
                *byte = value;
            }
        }
        Ok(())
    }
}

impl PowerIo for FakeBus<'_> {
    fn read(&mut self, register: u8) -> Result<u8, PowerFault> {
        let power = self.power;
        power.transfers.set(power.transfers.get().saturating_add(1));
        if power.silent.get() {
            return Err(PowerFault);
        }
        Ok(power.value(register))
    }
}

impl ClockIo for FakeBus<'_> {
    fn write(&mut self, bytes: &[u8]) -> Result<(), ClockFault> {
        self.calendar.begin()?;
        if bytes.is_empty() {
            return Err(ClockFault);
        }
        self.calendar.store(bytes);
        Ok(())
    }

    fn read(&mut self, bytes: &mut [u8]) -> Result<(), ClockFault> {
        let calendar = self.calendar;
        calendar.begin()?;
        let registers = calendar.registers.get();
        let mut register = calendar.pointer.get();
        for byte in bytes {
            *byte = registers
                .get(usize::from(register))
                .copied()
                .unwrap_or_default();
            register = Calendar::next(register);
        }
        calendar.pointer.set(register);
        Ok(())
    }
}

impl ControllerIo for FakeBus<'_> {
    fn reset(&mut self, asserted: bool) -> Result<(), ControllerFault> {
        let controller = self.controller;
        if controller.held_in_reset.replace(asserted) && !asserted {
            controller.resets.set(controller.resets.get() + 1);
        }
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), ControllerFault> {
        let controller = self.controller;
        if controller.silent.get() || controller.held_in_reset.get() {
            return Err(ControllerFault);
        }
        let selected = bytes.try_into().map_err(|_| ControllerFault)?;
        controller.selected.set(selected);
        Ok(())
    }

    fn read(&mut self, bytes: &mut [u8]) -> Result<(), ControllerFault> {
        let controller = self.controller;
        if controller.silent.get() || controller.held_in_reset.get() {
            return Err(ControllerFault);
        }
        let side = PANEL.diameter.to_le_bytes();
        match (controller.selected.get(), bytes.len()) {
            (REPORT_REGISTER, REPORT_BYTES) => bytes.copy_from_slice(&controller.report()),
            (RESOLUTION_REGISTER, ANSWER_BYTES) => {
                bytes.copy_from_slice(&[side[0], side[1], side[0], side[1]]);
            }
            (CHECK_CODE_REGISTER | PROJECT_REGISTER, ANSWER_BYTES) => bytes.fill(0),
            _ => return Err(ControllerFault),
        }
        Ok(())
    }
}

/// One call that the panel took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelStep {
    /// The reset line holds the panel or lets it run.
    Line(bool),
    Write(u8, Vec<u8>),
    Read(u8, usize),
    Stream,
    Present,
}

/// The panel behind its port, with the faults that the bench sets.
pub struct Panel {
    broken: Cell<bool>,
    blind: Cell<bool>,
    refused_frames: Cell<u32>,
    refused_writes: Cell<u32>,
    stall_us: Cell<u64>,
    turn_in_stall: Cell<Option<Turn>>,
}

impl Panel {
    const fn new() -> Self {
        Self {
            broken: Cell::new(false),
            blind: Cell::new(false),
            refused_frames: Cell::new(0),
            refused_writes: Cell::new(0),
            stall_us: Cell::new(0),
            turn_in_stall: Cell::new(None),
        }
    }

    /// Makes the panel take no command, or lets it take commands again.
    pub fn break_commands(&self, broken: bool) {
        self.broken.set(broken);
    }

    /// Makes the panel answer no read.
    pub fn blind(&self) {
        self.blind.set(true);
    }

    /// Makes the panel refuse the next frames.
    pub fn refuse_frames(&self, frames: u32) {
        self.refused_frames.set(frames);
    }

    /// Makes the panel refuse the next commands that carry parameters.
    pub fn refuse_writes(&self, writes: u32) {
        self.refused_writes.set(writes);
    }

    /// Makes each frame block the thread for a time, as a slow display link does.
    pub fn stall(&self, duration_us: u64) {
        self.stall_us.set(duration_us);
    }

    /// Turns the knob by one detent inside the next stalled frame.
    pub fn turn_in_the_next_stall(&self, turn: Turn) {
        self.turn_in_stall.set(Some(turn));
    }
}

pub struct FakePanel<'a> {
    panel: &'a Panel,
    clock: &'a Clock,
    steps: Sender<PanelStep>,
    frames: Sender<Vec<u8>>,
    knob: Sender<KnobSample>,
    frame: Vec<u8>,
}

impl FakePanel<'_> {
    fn took(&self, step: PanelStep) -> Result<(), PanelFault> {
        self.steps.send(step).map_err(|_| PanelFault)
    }

    fn command(&self, step: PanelStep) -> Result<(), PanelFault> {
        if self.panel.broken.get() {
            return Err(PanelFault);
        }
        self.took(step)
    }
}

impl PanelIo for FakePanel<'_> {
    fn reset(&mut self, asserted: bool) -> Result<(), PanelFault> {
        self.took(PanelStep::Line(asserted))
    }

    fn write(&mut self, opcode: u8, parameters: &[u8]) -> Result<(), PanelFault> {
        let refused = self.panel.refused_writes.get();
        if refused > 0 {
            self.panel.refused_writes.set(refused - 1);
            return Err(PanelFault);
        }
        self.command(PanelStep::Write(opcode, parameters.to_vec()))
    }

    fn read(&mut self, opcode: u8, bytes: &mut [u8]) -> Result<(), PanelFault> {
        if self.panel.blind.get() {
            return Err(PanelFault);
        }
        bytes.fill(0);
        self.command(PanelStep::Read(opcode, bytes.len()))
    }

    fn stream(&mut self) -> Result<(), PanelFault> {
        self.command(PanelStep::Stream)
    }

    fn frame(&mut self) -> &mut [u8] {
        &mut self.frame
    }

    async fn present(&mut self) -> Result<(), PanelFault> {
        let stall = self.panel.stall_us.get();
        if stall > 0 {
            if let Some(turn) = self.panel.turn_in_stall.take() {
                for sample in detent_samples(self.clock.now(), turn) {
                    self.knob.send(sample).map_err(|_| PanelFault)?;
                }
            }
            self.clock.0.set(self.clock.0.get() + stall);
        }
        let refused = self.panel.refused_frames.get();
        if refused > 0 {
            self.panel.refused_frames.set(refused - 1);
            return Err(PanelFault);
        }
        self.frames
            .send(self.frame.clone())
            .map_err(|_| PanelFault)?;
        self.command(PanelStep::Present)
    }
}

/// The settings store behind its port, with the record that the bench keeps there.
pub struct Store {
    record: Cell<Option<[u8; RECORD_BYTES]>>,
    broken: Cell<bool>,
    refuses_writes: Cell<bool>,
    writes: Cell<u32>,
}

impl Store {
    const fn new() -> Self {
        Self {
            record: Cell::new(None),
            broken: Cell::new(false),
            refuses_writes: Cell::new(false),
            writes: Cell::new(0),
        }
    }

    /// The settings of the record that the store holds, when it holds a valid one.
    pub fn settings(&self) -> Option<Settings> {
        self.record.get().and_then(|record| decode(&record).ok())
    }

    /// How many records the device wrote.
    pub fn writes(&self) -> u32 {
        self.writes.get()
    }

    /// Makes the store take no record, or lets it take records again.
    pub fn break_writes(&self, broken: bool) {
        self.refuses_writes.set(broken);
    }

    /// Stores the record of the settings.
    pub fn keep(&self, settings: &Settings) {
        let mut record = [0; RECORD_BYTES];
        self.record
            .set(encode(settings, &mut record).ok().map(|_| record));
    }

    /// Changes one byte of the stored record, so its check fails.
    pub fn damage(&self) {
        self.record.set(self.record.get().map(|mut record| {
            record[RECORD_BYTES / 2] ^= 0x01;
            record
        }));
    }

    /// Makes the store give no record.
    pub fn break_reads(&self) {
        self.broken.set(true);
    }
}

/// A store that notes each record that it takes.
pub struct FakeStore<'a> {
    store: &'a Store,
    saves: Sender<[u8; RECORD_BYTES]>,
}

impl SettingsStore for FakeStore<'_> {
    fn load(&mut self, record: &mut [u8; RECORD_BYTES]) -> Result<(), StoreFault> {
        if self.store.broken.get() {
            return Err(StoreFault);
        }
        *record = self.store.record.get().ok_or(StoreFault)?;
        Ok(())
    }

    fn save(&mut self, record: &[u8; RECORD_BYTES]) -> Result<(), StoreFault> {
        if self.store.refuses_writes.get() {
            return Err(StoreFault);
        }
        self.store.record.set(Some(*record));
        self.store.writes.set(self.store.writes.get() + 1);
        // A dropped bench needs no note.
        let _ = self.saves.send(*record);
        Ok(())
    }
}

/// The profile store behind its port, with the record of each slot that the bench keeps there.
pub struct Shelf {
    records: [Cell<Option<Vec<u8>>>; SLOTS],
    refuses_writes: Cell<bool>,
    /// The program on the host leaves the serial channel when the store takes a record.
    leaves_on_save: Cell<bool>,
}

impl Shelf {
    const fn new() -> Self {
        Self {
            records: [const { Cell::new(None) }; SLOTS],
            refuses_writes: Cell::new(false),
            leaves_on_save: Cell::new(false),
        }
    }

    /// The record that a slot holds.
    pub fn record(&self, slot: u8) -> Option<Vec<u8>> {
        let cell = self.records.get(usize::from(slot))?;
        let record = cell.take();
        cell.set(record.clone());
        record
    }

    /// Stores the record of a profile in a slot.
    pub fn put(&self, slot: u8, profile: &Profile) {
        let mut record = [0; RECORD_CAPACITY];
        if let (Some(cell), Ok(length)) = (
            self.records.get(usize::from(slot)),
            profile::encode(profile, &mut record),
        ) {
            cell.set(record.get(..length).map(<[u8]>::to_vec));
        }
    }

    /// Makes the store take no record, or lets it take records again.
    pub fn break_writes(&self, broken: bool) {
        self.refuses_writes.set(broken);
    }

    /// Makes the program on the host leave the serial channel when the store takes the next record.
    pub fn leave_on_save(&self) {
        self.leaves_on_save.set(true);
    }
}

/// A profile store that keeps its records on the shelf of the rig.
pub struct FakeProfiles<'a> {
    shelf: &'a Shelf,
    line: &'a Line,
}

impl ProfileStore for FakeProfiles<'_> {
    fn load(&mut self, slot: u8, record: &mut [u8]) -> Result<usize, StoreFault> {
        let stored = self.shelf.record(slot).ok_or(StoreFault)?;
        record
            .get_mut(..stored.len())
            .ok_or(StoreFault)?
            .copy_from_slice(&stored);
        Ok(stored.len())
    }

    fn save(&mut self, slot: u8, record: &[u8]) -> Result<(), StoreFault> {
        if self.shelf.refuses_writes.get() {
            return Err(StoreFault);
        }
        let cell = self
            .shelf
            .records
            .get(usize::from(slot))
            .ok_or(StoreFault)?;
        cell.set(Some(record.to_vec()));
        if self.shelf.leaves_on_save.take() {
            self.line.up.set(false);
        }
        Ok(())
    }
}

/// A store of one record behind its port, with the record that the bench keeps there.
pub struct Vault {
    record: Cell<Option<Vec<u8>>>,
    refuses: Cell<bool>,
}

impl Vault {
    const fn new() -> Self {
        Self {
            record: Cell::new(None),
            refuses: Cell::new(false),
        }
    }

    /// The credentials record that the store keeps.
    pub fn record(&self) -> Option<Vec<u8>> {
        let record = self.record.take();
        self.record.set(record.clone());
        record
    }

    /// Keeps a record, as an earlier run of the device left it.
    pub fn put(&self, record: &[u8]) {
        self.record.set(Some(record.to_vec()));
    }

    /// Makes the store take no record and forget nothing, or lets it do both again.
    pub fn break_writes(&self, broken: bool) {
        self.refuses.set(broken);
    }
}

/// What the credentials store took, with the lengths of a kept record in place of its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keeping {
    Kept(Lengths),
    Forgotten,
}

/// A credentials store that keeps its record in the vault of the rig and notes the lengths of each change.
///
/// It reads a record through the decoder of the core for its lengths alone, so it refuses a record that the decoder refuses.
/// A serial task that skips the decoder then hears a refusal of the store.
pub struct FakeCredentials<'a> {
    vault: &'a Vault,
    changes: Sender<Keeping>,
}

impl CredentialsStore for FakeCredentials<'_> {
    fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault> {
        let kept = self.vault.record().ok_or(StoreFault)?;
        record
            .get_mut(..kept.len())
            .ok_or(StoreFault)?
            .copy_from_slice(&kept);
        Ok(kept.len())
    }

    fn keep(&self, record: &[u8]) -> Result<(), StoreFault> {
        if self.vault.refuses.get() {
            return Err(StoreFault);
        }
        let lengths = wifi::decode(record).map_err(|_| StoreFault)?.lengths();
        self.vault.put(record);
        // A dropped bench needs no note.
        let _ = self.changes.send(Keeping::Kept(lengths));
        Ok(())
    }

    fn forget(&self) -> Result<(), StoreFault> {
        if self.vault.refuses.get() {
            return Err(StoreFault);
        }
        self.vault.record.set(None);
        // A dropped bench needs no note.
        let _ = self.changes.send(Keeping::Forgotten);
        Ok(())
    }
}

/// What the broker store took, with the lengths of a kept record in place of its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrokerKeeping {
    Kept(broker::Lengths),
    Forgotten,
}

/// A broker store that keeps its record in a vault of the rig and notes the lengths of each change.
///
/// It reads a record through the decoder of the core for its lengths alone, so it refuses a record that the decoder refuses.
pub struct FakeBrokers<'a> {
    vault: &'a Vault,
    changes: Sender<BrokerKeeping>,
}

impl BrokerStore for FakeBrokers<'_> {
    fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault> {
        let kept = self.vault.record().ok_or(StoreFault)?;
        record
            .get_mut(..kept.len())
            .ok_or(StoreFault)?
            .copy_from_slice(&kept);
        Ok(kept.len())
    }

    fn keep(&self, record: &[u8]) -> Result<(), StoreFault> {
        if self.vault.refuses.get() {
            return Err(StoreFault);
        }
        let lengths = broker::decode(record).map_err(|_| StoreFault)?.lengths();
        self.vault.put(record);
        // A dropped bench needs no note.
        let _ = self.changes.send(BrokerKeeping::Kept(lengths));
        Ok(())
    }

    fn forget(&self) -> Result<(), StoreFault> {
        if self.vault.refuses.get() {
            return Err(StoreFault);
        }
        self.vault.record.set(None);
        // A dropped bench needs no note.
        let _ = self.changes.send(BrokerKeeping::Forgotten);
        Ok(())
    }
}

/// What the Wi-Fi radio took, with the lengths of a join in place of its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiStep {
    /// The radio started to join a network with a name and a passphrase of these lengths.
    Join(Lengths),
    /// The radio left its network.
    Leave,
}

/// The network around a bench: whether its access point answers a join, and the time that its time server gives.
pub struct Network {
    /// The board holds the Wi-Fi radio that reaches the network.
    radio: Cell<bool>,
    reachable: Cell<bool>,
    /// The radio holds a joined link, which a network that goes down drops.
    joined: Cell<bool>,
    /// The change of the link that the radio owes the network task.
    owed: Cell<Option<WifiChange>>,
    /// The seconds since the Unix epoch that the time server gives at the start of the bench clock, or none without a time server.
    time: Cell<Option<u64>>,
}

impl Network {
    /// A network whose access point answers and that holds no time server, reached by a board that holds the Wi-Fi radio.
    const fn new() -> Self {
        Self {
            radio: Cell::new(true),
            reachable: Cell::new(true),
            joined: Cell::new(false),
            owed: Cell::new(None),
            time: Cell::new(None),
        }
    }

    /// Takes the Wi-Fi radio off the board, so the wireless list offers no row `Wi-Fi`.
    pub fn remove_radio(&self) {
        self.radio.set(false);
    }

    /// Gives the network a time server whose clock reads these seconds since the Unix epoch at the start of the bench clock.
    pub fn serve_time(&self, seconds: u64) {
        self.time.set(Some(seconds));
    }

    /// Whether the radio holds a joined link.
    #[must_use]
    pub fn joined(&self) -> bool {
        self.joined.get()
    }

    /// Makes the access point answer a join, or takes it away and drops the joined link.
    pub fn set_reachable(&self, up: bool) {
        self.reachable.set(up);
        if up {
            return;
        }
        // A join whose answer the task hasn't taken fails, and a joined link drops.
        if self.owed.get() == Some(WifiChange::Joined) {
            self.owed.set(Some(WifiChange::Failed));
        } else if self.joined.get() {
            self.owed.set(Some(WifiChange::Lost));
        }
        self.joined.set(false);
    }
}

/// A Wi-Fi radio that answers each join from the network of the rig.
///
/// It notes the lengths of the name and the passphrase of a join, and no byte of either leaves it.
pub struct FakeWifi<'a> {
    network: &'a Network,
    steps: Sender<WifiStep>,
}

impl WifiIo for FakeWifi<'_> {
    fn present(&self) -> bool {
        self.network.radio.get()
    }

    fn join(&mut self, ssid: &[u8], passphrase: Option<&[u8]>) {
        let reachable = self.network.reachable.get();
        self.network.joined.set(reachable);
        // A new join takes the place of the answer that an earlier join owed.
        self.network.owed.set(Some(if reachable {
            WifiChange::Joined
        } else {
            WifiChange::Failed
        }));
        let length = |bytes: &[u8]| u8::try_from(bytes.len()).unwrap_or(u8::MAX);
        let lengths = Lengths {
            ssid: length(ssid),
            passphrase: passphrase.map(length),
        };
        // A dropped bench needs no note.
        let _ = self.steps.send(WifiStep::Join(lengths));
    }

    fn leave(&mut self) {
        self.network.joined.set(false);
        self.network.owed.set(None);
        // A dropped bench needs no note.
        let _ = self.steps.send(WifiStep::Leave);
    }

    fn changed(&mut self) -> impl Future<Output = WifiChange> {
        let network = self.network;
        poll_fn(move |_| network.owed.take().map_or(Poll::Pending, Poll::Ready))
    }
}

/// A client of the time protocol that asks the time server of the network of the rig, whose clock runs with the bench clock.
///
/// A radio without a joined link reaches no time server.
pub struct FakeNetworkTime<'a> {
    network: &'a Network,
    clock: &'a Clock,
    answers: Sender<(u64, Option<u64>)>,
}

impl NetworkTime for FakeNetworkTime<'_> {
    async fn synchronize(&mut self) -> Result<u64, TimeFault> {
        let now = self.clock.now().0;
        let seconds = self
            .network
            .time
            .get()
            .filter(|_| self.network.joined.get())
            .map(|start| start + now / 1_000_000);
        // A dropped bench needs no note.
        let _ = self.answers.send((now, seconds));
        seconds.ok_or(TimeFault)
    }
}

/// A console that takes the bytes that the bench types and notes each reply.
pub struct FakeConsole {
    typed: Receiver<Vec<u8>>,
    pending: Vec<u8>,
    replies: Sender<Reply>,
}

impl ConsoleIo for FakeConsole {
    async fn read(&mut self, buffer: &mut [u8]) -> usize {
        loop {
            if !self.pending.is_empty() {
                let count = self.pending.len().min(buffer.len());
                if let (Some(into), Some(from)) =
                    (buffer.get_mut(..count), self.pending.get(..count))
                {
                    into.copy_from_slice(from);
                }
                self.pending.drain(..count);
                return count;
            }
            self.pending = oldest(&self.typed).await;
        }
    }

    fn reply(&mut self, reply: &Reply) {
        // A dropped bench needs no note.
        let _ = self.replies.send(*reply);
    }
}

/// The broker of the network of the rig, which a script raises and drops, and the Home Assistant that publishes on it.
pub struct BrokerHost {
    /// The broker answers connections.
    reachable: Cell<bool>,
    /// A client runs.
    started: Cell<bool>,
    /// The client holds a connection.
    connected: Cell<bool>,
    /// The changes that the client owes the broker task, oldest first.
    owed: Cell<Vec<BrokerChange>>,
    /// What the broker took, which the bench reads.
    steps: Cell<Vec<MqttStep>>,
    /// The fields of the last start, which a relay to a real broker connects with and no output shows.
    started_with: Cell<Option<StartedWith>>,
}

/// The fields that the last start handed the fake client, without a debug form of the host, the user, or the password.
#[derive(Clone)]
pub struct StartedWith {
    pub host: String,
    pub port: u16,
    pub user: Option<String>,
    pub password: Option<String>,
    pub client: String,
    pub will: String,
    pub status: String,
}

impl fmt::Debug for StartedWith {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StartedWith")
            .field("host", &self.host.len())
            .field("port", &self.port)
            .field("user", &self.user.as_ref().map(String::len))
            .field("password", &self.password.as_ref().map(String::len))
            .field("client", &self.client)
            .field("will", &self.will)
            .field("status", &self.status)
            .finish()
    }
}

impl BrokerHost {
    /// A broker that answers, without a client.
    const fn new() -> Self {
        Self {
            reachable: Cell::new(true),
            started: Cell::new(false),
            connected: Cell::new(false),
            owed: Cell::new(Vec::new()),
            steps: Cell::new(Vec::new()),
            started_with: Cell::new(None),
        }
    }

    /// The fields of the last start, for a relay that stands for the client of the framework before a real broker.
    pub fn started_with(&self) -> Option<StartedWith> {
        let started = self.started_with.take();
        self.started_with.set(started.clone());
        started
    }

    /// The address of the chip of the board, which names the node of the knob.
    pub const CHIP: [u8; 6] = [0x24, 0x58, 0x7C, 0x0A, 0x1B, 0x2C];

    /// Raises or drops the broker, which connects or drops a running client.
    pub fn set_reachable(&self, up: bool) {
        self.reachable.set(up);
        if up && self.started.get() && !self.connected.get() {
            self.connect();
        } else if !up && self.connected.get() {
            self.connected.set(false);
            self.owe(BrokerChange::Disconnected);
            self.note(MqttStep::Disconnected);
        }
    }

    /// Lets Home Assistant publish its status, which a connected client hears.
    pub fn publish_status(&self, status: Status) {
        if self.connected.get() {
            self.owe(BrokerChange::Assistant(status));
        }
    }

    /// Whether a client holds a connection.
    pub fn connected(&self) -> bool {
        self.connected.get()
    }

    fn connect(&self) {
        self.connected.set(true);
        self.note(MqttStep::Connected);
        self.owe(BrokerChange::Connected);
    }

    fn owe(&self, change: BrokerChange) {
        let mut owed = self.owed.take();
        owed.push(change);
        self.owed.set(owed);
    }

    fn take_owed(&self) -> Option<BrokerChange> {
        let mut owed = self.owed.take();
        let first = (!owed.is_empty()).then(|| owed.remove(0));
        self.owed.set(owed);
        first
    }

    fn note(&self, step: MqttStep) {
        let mut steps = self.steps.take();
        steps.push(step);
        self.steps.set(steps);
    }

    /// Takes the steps that the broker took since the last take.
    fn taken(&self) -> Vec<MqttStep> {
        self.steps.take()
    }
}

/// What the broker of the rig took, with the lengths of the broker fields in place of their bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MqttStep {
    /// A client started for a broker with fields of these lengths, with its identifier and the topics in `will` and `status`.
    Started {
        lengths: broker::Lengths,
        client: String,
        will: String,
        status: String,
    },
    /// The client connected and subscribed to the status topic.
    Connected,
    /// The connection of the client ended.
    Disconnected,
    /// The client ended.
    Stopped,
    /// The connected client handed over a message.
    Published {
        topic: String,
        payload: String,
        delivery: Delivery,
        retain: bool,
    },
}

/// A client of the broker of the rig.
///
/// It connects at once to a reachable broker and again whenever the broker comes back, as the client of the framework does.
pub struct FakeBroker<'a> {
    host: &'a BrokerHost,
}

impl BrokerIo for FakeBroker<'_> {
    fn chip(&self) -> [u8; 6] {
        BrokerHost::CHIP
    }

    fn start(&mut self, connection: &Connection<'_>) {
        let host = self.host;
        host.owed.set(Vec::new());
        host.started.set(true);
        host.connected.set(false);
        let length = |text: &str| u8::try_from(text.len()).unwrap_or(u8::MAX);
        let fields = &connection.broker;
        host.started_with.set(Some(StartedWith {
            host: fields.host.to_owned(),
            port: fields.port,
            user: fields.user.map(str::to_owned),
            password: fields.password.map(str::to_owned),
            client: connection.client.to_owned(),
            will: connection.will.to_owned(),
            status: connection.status.to_owned(),
        }));
        host.note(MqttStep::Started {
            lengths: broker::Lengths {
                host: length(fields.host),
                port: fields.port,
                user: fields.user.map(length),
                password: fields.password.map(length),
            },
            client: connection.client.to_owned(),
            will: connection.will.to_owned(),
            status: connection.status.to_owned(),
        });
        if host.reachable.get() {
            host.connect();
        }
    }

    fn stop(&mut self) {
        let host = self.host;
        if host.started.replace(false) {
            host.connected.set(false);
            host.owed.set(Vec::new());
            host.note(MqttStep::Stopped);
        }
    }

    fn publish(&mut self, message: &Publish<'_>) -> Result<(), BrokerFault> {
        if !self.host.connected.get() {
            return Err(BrokerFault);
        }
        self.host.note(MqttStep::Published {
            topic: message.topic.to_owned(),
            payload: String::from_utf8_lossy(message.payload).into_owned(),
            delivery: message.delivery,
            retain: message.retain,
        });
        Ok(())
    }

    fn changed(&mut self) -> impl Future<Output = BrokerChange> {
        let host = self.host;
        poll_fn(move |_| host.take_owed().map_or(Poll::Pending, Poll::Ready))
    }
}

/// What the update slot took, which a line of the replay log shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateStep {
    /// An update opened with the length of its image.
    Opened(u32),
    /// The open update took this many bytes.
    Wrote(usize),
    /// The slot took the whole image.
    Finished,
    /// The open update ended without an image.
    Abandoned,
    /// The serial task asked the board to start the image of the finished update, and the fake starts nothing.
    Boots,
}

/// The update slot behind its port, with the image that the bench keeps there.
pub struct UpdateSlot {
    /// The length that the open update named, with the bytes that it took so far.
    open: Cell<Option<(u32, Vec<u8>)>>,
    /// The image of the last finished update.
    image: Cell<Option<Vec<u8>>>,
    refuses: Cell<bool>,
    revision: Cell<Revision>,
    boots: Cell<u32>,
}

impl UpdateSlot {
    /// A slot on a chip of revision 3.1, which the fuse image of the emulator also names.
    const fn new() -> Self {
        Self {
            open: Cell::new(None),
            image: Cell::new(None),
            refuses: Cell::new(false),
            revision: Cell::new(Revision::new(301)),
            boots: Cell::new(0),
        }
    }

    /// The bytes that the open update took so far, or none without an open update.
    pub fn written(&self) -> Option<Vec<u8>> {
        let open = self.open.take();
        self.open.set(open.clone());
        open.map(|(_, taken)| taken)
    }

    /// The image of the last finished update.
    pub fn image(&self) -> Option<Vec<u8>> {
        let image = self.image.take();
        self.image.set(image.clone());
        image
    }

    /// How often the serial task asked the board to start the image of a finished update.
    pub fn boots(&self) -> u32 {
        self.boots.get()
    }

    /// Makes the slot open, write, and finish nothing, or lets it do all three again.
    pub fn break_writes(&self, broken: bool) {
        self.refuses.set(broken);
    }

    /// Gives the chip another revision, which the next check of a first chunk takes.
    pub fn set_revision(&self, revision: Revision) {
        self.revision.set(revision);
    }
}

/// An update port that keeps its image in the update slot of the rig and notes each step.
///
/// A finish of fewer bytes than the opened length fails, as the framework fails the check of a cut image.
pub struct FakeUpdates<'a> {
    slot: &'a UpdateSlot,
    steps: Sender<UpdateStep>,
}

impl FakeUpdates<'_> {
    fn note(&self, step: UpdateStep) {
        // A dropped bench needs no note.
        let _ = self.steps.send(step);
    }
}

impl UpdateIo for FakeUpdates<'_> {
    fn revision(&self) -> Revision {
        self.slot.revision.get()
    }

    fn begin(&mut self, length: u32) -> Result<(), UpdateFault> {
        if self.slot.refuses.get() {
            return Err(UpdateFault);
        }
        self.slot.open.set(Some((length, Vec::new())));
        self.note(UpdateStep::Opened(length));
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), UpdateFault> {
        let Some((length, mut taken)) = self.slot.open.take() else {
            return Err(UpdateFault);
        };
        let refused = self.slot.refuses.get();
        if !refused {
            taken.extend_from_slice(bytes);
        }
        self.slot.open.set(Some((length, taken)));
        if refused {
            return Err(UpdateFault);
        }
        self.note(UpdateStep::Wrote(bytes.len()));
        Ok(())
    }

    fn finish(&mut self) -> Result<(), UpdateFault> {
        let Some((length, taken)) = self.slot.open.take() else {
            return Err(UpdateFault);
        };
        if self.slot.refuses.get() || u32::try_from(taken.len()).ok() != Some(length) {
            self.slot.open.set(Some((length, taken)));
            return Err(UpdateFault);
        }
        self.slot.image.set(Some(taken));
        self.note(UpdateStep::Finished);
        Ok(())
    }

    fn abandon(&mut self) {
        self.slot.open.set(None);
        self.note(UpdateStep::Abandoned);
    }

    fn boot(&mut self) {
        self.slot.boots.set(self.slot.boots.get() + 1);
        self.note(UpdateStep::Boots);
    }
}

/// The serial channel to a program on the host.
pub struct Line {
    up: Cell<bool>,
}

impl Line {
    const fn new() -> Self {
        Self {
            up: Cell::new(false),
        }
    }
}

/// What the program on the host does to the serial channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Arrive,
    Leave,
    Bytes(Vec<u8>),
}

/// A serial channel that delivers the bytes of the bench and notes each write.
///
/// A read keeps the bytes that the buffer couldn't hold, so a dropped read loses none.
pub struct FakeSerial<'a> {
    line: &'a Line,
    incoming: Receiver<Incoming>,
    pending: Vec<u8>,
    written: Sender<Vec<u8>>,
}

impl ByteLink for FakeSerial<'_> {
    async fn read(&mut self, buffer: &mut [u8]) -> Result<usize, LinkLost> {
        loop {
            if !self.pending.is_empty() {
                let count = self.pending.len().min(buffer.len());
                if let (Some(into), Some(from)) =
                    (buffer.get_mut(..count), self.pending.get(..count))
                {
                    into.copy_from_slice(from);
                }
                self.pending.drain(..count);
                return Ok(count);
            }
            match oldest(&self.incoming).await {
                Incoming::Arrive => self.line.up.set(true),
                Incoming::Leave => {
                    self.line.up.set(false);
                    return Err(LinkLost);
                }
                Incoming::Bytes(bytes) => {
                    if self.line.up.get() {
                        self.pending = bytes;
                    }
                }
            }
        }
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), LinkLost> {
        if !self.line.up.get() {
            return Err(LinkLost);
        }
        // A dropped bench needs no note.
        let _ = self.written.send(bytes.to_vec());
        Ok(())
    }
}

/// Loads the profile of each slot from the store, and the first slot falls back to the given profile.
pub fn slots(store: &mut impl ProfileStore, first: Profile) -> Vec<Option<Profile>> {
    let mut record = [0; RECORD_CAPACITY];
    (0..SLOTS)
        .filter_map(|slot| u8::try_from(slot).ok())
        .map(|slot| stored(store, slot, &mut record).or((slot == 0).then_some(first)))
        .collect()
}

/// The buffers of the host link and the line of the console that a bench lends to the tasks.
pub struct Memory {
    line: LineBuffer,
    frame: Vec<u8>,
    out: Vec<u8>,
    payload: Vec<u8>,
    record: Vec<u8>,
    announce: Vec<u8>,
}

impl Memory {
    #[must_use]
    pub fn new() -> Self {
        Self {
            line: LineBuffer::new(),
            frame: vec![0; FRAME_CAPACITY],
            out: vec![0; FRAME_CAPACITY],
            payload: vec![0; PAYLOAD_CAPACITY],
            record: vec![0; RECORD_CAPACITY],
            announce: vec![0; ANNOUNCE_BYTES],
        }
    }

    /// Lends the buffers to one run.
    ///
    /// # Errors
    ///
    /// Returns an error when a buffer has another size.
    pub fn lend(&mut self) -> io::Result<LinkMemory<'_>> {
        Ok(LinkMemory {
            line: &mut self.line,
            frame: self
                .frame
                .as_mut_slice()
                .try_into()
                .map_err(io::Error::other)?,
            out: self
                .out
                .as_mut_slice()
                .try_into()
                .map_err(io::Error::other)?,
            payload: self
                .payload
                .as_mut_slice()
                .try_into()
                .map_err(io::Error::other)?,
            record: self
                .record
                .as_mut_slice()
                .try_into()
                .map_err(io::Error::other)?,
            announce: self
                .announce
                .as_mut_slice()
                .try_into()
                .map_err(io::Error::other)?,
        })
    }
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

/// The payloads of the frames in a stream that the device wrote.
#[must_use]
pub fn payloads(stream: &[u8]) -> Vec<Vec<u8>> {
    let mut buffer = vec![0; FRAME_CAPACITY];
    let mut decoder = Decoder::new(&mut buffer);
    let mut payloads = Vec::new();
    for &byte in stream {
        if let Feed::Frame(payload) = decoder.feed(byte) {
            payloads.push(payload.to_vec());
        }
    }
    payloads
}

/// The payload of one message, as a frame carries it.
#[must_use]
pub fn payload(message: &Message<'_>) -> Vec<u8> {
    let mut out = vec![0; PAYLOAD_CAPACITY];
    let length = message.encode(&mut out).unwrap_or_default();
    out.truncate(length);
    out
}

/// A motor that notes each drive with the time of the call.
/// The counters of the USB port, which a case sets.
pub struct UsbPort {
    counters: Cell<UsbCounters>,
}

impl UsbPort {
    const fn new() -> Self {
        Self {
            counters: Cell::new(UsbCounters::UNREAD),
        }
    }

    /// Gives the port these counters from now on.
    pub fn set(&self, counters: UsbCounters) {
        self.counters.set(counters);
    }
}

pub struct FakeUsbWatch<'a> {
    port: &'a UsbPort,
}

impl UsbWatch for FakeUsbWatch<'_> {
    fn counters(&mut self) -> UsbCounters {
        self.port.counters.get()
    }
}

/// The radio of a bench, which keeps three hosts and carries the reports to the one that the link task chose.
pub struct RadioHosts {
    present: Cell<bool>,
    chosen: Cell<RadioHost>,
    choices: Cell<u32>,
}

impl RadioHosts {
    const fn new() -> Self {
        Self {
            present: Cell::new(true),
            chosen: Cell::new(RadioHost::First),
            choices: Cell::new(0),
        }
    }

    /// Takes the Bluetooth radio off the board, so the wireless list offers no row `Bluetooth`.
    pub fn remove(&self) {
        self.present.set(false);
    }

    /// The host that the link task chose last.
    #[must_use]
    pub fn chosen(&self) -> RadioHost {
        self.chosen.get()
    }

    /// How often the link task chose a host.
    #[must_use]
    pub fn choices(&self) -> u32 {
        self.choices.get()
    }
}

/// A radio that drops a change of an earlier host, as the port contract asks, and answers each report when the bench says so.
pub struct FakeRadio<'a> {
    hosts: &'a RadioHosts,
    changes: Receiver<(RadioHost, bool)>,
    taken: Sender<(RadioHost, Report)>,
    answers: Receiver<Result<(), LinkLost>>,
    pairs: Sender<RadioHost>,
}

impl HidIo for FakeRadio<'_> {
    fn changed(&mut self) -> impl Future<Output = bool> {
        let changes = &self.changes;
        let hosts = self.hosts;
        poll_fn(move |_| {
            while let Ok((host, up)) = changes.try_recv() {
                if host == hosts.chosen.get() {
                    return Poll::Ready(up);
                }
            }
            Poll::Pending
        })
    }

    async fn send(&mut self, report: Report) -> Result<(), LinkLost> {
        if self.taken.send((self.hosts.chosen.get(), report)).is_err() {
            return Err(LinkLost);
        }
        oldest(&self.answers).await
    }
}

impl BluetoothIo for FakeRadio<'_> {
    fn present(&self) -> bool {
        self.hosts.present.get()
    }

    fn choose(&mut self, host: RadioHost) {
        self.hosts.chosen.set(host);
        self.hosts.choices.set(self.hosts.choices.get() + 1);
    }

    fn pair(&mut self) {
        let _bench_left = self.pairs.send(self.hosts.chosen.get());
    }
}

/// One part of the program that starts before the tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Usb,
    Guard,
    Store,
    Stream,
}

/// The start of each part and the counters that the firmware keeps, which a case or a script sets.
///
/// The reads follow the clock at the period of the sampler, as the timer callback of the firmware counts them.
pub struct ProgramFacts {
    start: Cell<ProgramStart>,
    lost: Cell<u32>,
    repairs: Cell<u32>,
    stack_free: Cell<Option<u32>>,
}

impl ProgramFacts {
    const fn new() -> Self {
        Self {
            start: Cell::new(ProgramStart::STARTED),
            lost: Cell::new(0),
            repairs: Cell::new(0),
            stack_free: Cell::new(None),
        }
    }

    /// Makes a part fail at the start.
    pub fn fail(&self, part: Part) {
        let start = self.start.get();
        self.start.set(match part {
            Part::Usb => ProgramStart {
                usb: false,
                ..start
            },
            Part::Guard => ProgramStart {
                guard: false,
                ..start
            },
            Part::Store => ProgramStart {
                store: false,
                ..start
            },
            Part::Stream => ProgramStart {
                stream: false,
                ..start
            },
        });
    }

    /// Adds samples that found the queue of the core full.
    pub fn lose(&self, samples: u32) {
        self.lost.set(self.lost.get().wrapping_add(samples));
    }

    /// Adds counters that the guard of the system timer put back.
    pub fn repair(&self, repairs: u32) {
        self.repairs.set(self.repairs.get().wrapping_add(repairs));
    }

    /// Gives the fewest free bytes of the main stack, or none for a program that can't tell.
    pub fn stack(&self, free: Option<u32>) {
        self.stack_free.set(free);
    }
}

pub struct FakeProgram<'a> {
    facts: &'a ProgramFacts,
    clock: &'a Clock,
}

impl ProgramIo for FakeProgram<'_> {
    fn start(&self) -> ProgramStart {
        self.facts.start.get()
    }

    fn counters(&mut self) -> ProgramCounters {
        let reads = self.clock.now().0 / u64::from(KNOB_SAMPLE_US);
        ProgramCounters {
            // The counter of the firmware wraps, and so does this one.
            reads: (reads % (u64::from(u32::MAX) + 1)) as u32,
            lost: self.facts.lost.get(),
            repairs: self.facts.repairs.get(),
            stack_free: self.facts.stack_free.get(),
        }
    }
}

/// The size of the card that a directory stands for in the simulator.
pub const SIMULATED_CARD_BYTES: u64 = 8_000_000_000;

/// The card slot of a bench, which counts its checks.
///
/// A case sets the answer, or the simulator names a directory that stands for a card with a file system.
pub struct CardSlot {
    held: Cell<bool>,
    pending: Cell<bool>,
    answer: Cell<CardAnswer>,
    directory: Cell<Option<PathBuf>>,
    checks: Cell<u32>,
}

impl CardSlot {
    pub fn hold(&self, held: bool) {
        self.held.set(held);
    }

    const fn new() -> Self {
        Self {
            held: Cell::new(false),
            pending: Cell::new(false),
            answer: Cell::new(CardAnswer::Silent),
            directory: Cell::new(None),
            checks: Cell::new(0),
        }
    }

    /// Gives each later check this answer.
    pub fn set(&self, answer: CardAnswer) {
        self.answer.set(answer);
    }

    /// Lets a directory stand for the card, whose free space each check measures again.
    pub fn insert(&self, directory: PathBuf) {
        self.directory.set(Some(directory));
    }

    /// How many checks the slot received.
    pub fn checks(&self) -> u32 {
        self.checks.get()
    }

    fn check(&self) -> CardAnswer {
        let directory = self.directory.take();
        let answer = directory
            .as_deref()
            .map_or(self.answer.get(), standing_card);
        self.directory.set(directory);
        answer
    }
}

/// The answer of a card that a directory stands for: a card of the simulated size with the bytes of its files taken.
///
/// A path that names no directory stands for an empty slot.
fn standing_card(directory: &Path) -> CardAnswer {
    if !directory.is_dir() {
        return CardAnswer::Silent;
    }
    CardAnswer::Ready {
        size: SIMULATED_CARD_BYTES,
        free: SIMULATED_CARD_BYTES.saturating_sub(stored_bytes(directory)),
    }
}

/// The bytes of every file under a directory, and nothing for a part that the walk can't read.
fn stored_bytes(directory: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(directory) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => stored_bytes(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |metadata| metadata.len()),
            Ok(_) | Err(_) => 0,
        })
        .fold(0, u64::saturating_add)
}

pub struct FakeCard<'a> {
    slot: &'a CardSlot,
}

impl CardIo for FakeCard<'_> {
    fn request(&mut self) {
        self.slot
            .checks
            .set(self.slot.checks.get().saturating_add(1));
        self.slot.pending.set(true);
    }
    fn answer(&mut self) -> Option<CardAnswer> {
        (!self.slot.held.get() && self.slot.pending.replace(false)).then(|| self.slot.check())
    }
}

/// The instrument interface of the USB port, with the room that its queue has for the packets of one transition and whether a USB host holds it.
pub struct Instrument {
    room: Cell<usize>,
    hosted: Cell<bool>,
}

impl Instrument {
    const fn new() -> Self {
        Self {
            room: Cell::new(Packets::MOST),
            hosted: Cell::new(false),
        }
    }

    /// Gives the queue room for this many packets of one transition.
    pub fn room(&self, packets: usize) {
        self.room.set(packets);
    }

    /// Lets a USB host hold the interface or leave it, as the USB link of the bench comes up or goes down.
    pub fn host(&self, held: bool) {
        self.hosted.set(held);
    }
}

pub struct FakeMidi<'a> {
    instrument: &'a Instrument,
    clock: &'a Clock,
    taken: Sender<(u64, [u8; 4])>,
}

impl MidiIo for FakeMidi<'_> {
    fn send(&mut self, packets: &[[u8; 4]]) -> Result<(), MidiRefused> {
        // The USB component refuses a set while no host holds the interface, as the port contract asks.
        if !self.instrument.hosted.get() || packets.len() > self.instrument.room.get() {
            return Err(MidiRefused);
        }
        let at = self.clock.now().0;
        for packet in packets {
            self.taken.send((at, *packet)).map_err(|_| MidiRefused)?;
        }
        Ok(())
    }
}

pub struct FakeMotor<'a> {
    clock: &'a Clock,
    drives: Sender<(u64, Drive)>,
}

impl MotorIo for FakeMotor<'_> {
    fn drive(&mut self, drive: Drive) {
        // A dropped bench needs no note.
        let _ = self.drives.send((self.clock.now().0, drive));
    }
}

/// The samples that the knob adapter takes during one detent that starts at the given time.
///
/// The adapter samples the closure and the release, and then takes the settle samples of the board.
fn detent_samples(start: Micros, turn: Turn) -> impl Iterator<Item = KnobSample> {
    let period = u64::from(KNOB_SAMPLE_US);
    let closed = DETENT_CLOSED_US / period;
    (0..=closed + u64::from(KNOB_SETTLE_SAMPLES)).map(move |index| KnobSample {
        at: Micros(start.0 + index * period),
        clockwise_closed: index < closed && turn == Turn::Clockwise,
        counterclockwise_closed: index < closed && turn == Turn::Counterclockwise,
    })
}

/// Everything that outlives the tasks of one bench.
pub struct Rig {
    clock: Clock,
    pub controller: Controller,
    pub calendar: Calendar,
    pub power: PowerManager,
    pub motion: MotionSensor,
    pub codec: Codec,
    pub input: InputCodec,
    pub speaker: Speaker,
    pub microphones: Microphones,
    pub panel: Panel,
    pub store: Store,
    pub profiles: Shelf,
    pub credentials: Vault,
    pub brokers: Vault,
    pub update: UpdateSlot,
    pub midi: Instrument,
    pub usb: UsbPort,
    pub card: CardSlot,
    pub program: ProgramFacts,
    pub radio: RadioHosts,
    pub network: Network,
    pub broker: BrokerHost,
    line: Line,
}

impl Rig {
    pub const fn new() -> Self {
        Self {
            clock: Clock::new(),
            controller: Controller::new(),
            calendar: Calendar::new(),
            power: PowerManager::new(),
            motion: MotionSensor::new(),
            codec: Codec::new(),
            input: InputCodec::new(),
            speaker: Speaker::new(),
            microphones: Microphones::new(),
            panel: Panel::new(),
            store: Store::new(),
            profiles: Shelf::new(),
            credentials: Vault::new(),
            brokers: Vault::new(),
            update: UpdateSlot::new(),
            midi: Instrument::new(),
            usb: UsbPort::new(),
            card: CardSlot::new(),
            program: ProgramFacts::new(),
            radio: RadioHosts::new(),
            network: Network::new(),
            broker: BrokerHost::new(),
            line: Line::new(),
        }
    }
}

impl Default for Rig {
    fn default() -> Self {
        Self::new()
    }
}

/// Borrows a frame of the right size from a buffer.
///
/// # Errors
///
/// Returns an error when the buffer has another size.
pub fn canvas(buffer: &mut [u8]) -> io::Result<&mut [u8; PIXELS]> {
    buffer.try_into().map_err(io::Error::other)
}

/// Declares a rig and a bench that runs the tasks on it under a profile.
///
/// The optional last argument prepares the rig before the tasks start.
#[macro_export]
macro_rules! bench {
    ($rig:ident, $bench:ident, $profile:expr) => {
        $crate::bench!($rig, $bench, $profile, |_| {});
    };
    ($rig:ident, $bench:ident, $profile:expr, $prepare:expr) => {
        let $rig = $crate::board::Rig::new();
        let prepare: fn(&$crate::board::Rig) = $prepare;
        prepare(&$rig);
        let (mut board, wires) = $crate::board::fakes(&$rig);
        let slots = $crate::board::slots(&mut board.profiles, $profile);
        let mut memory = $crate::board::Memory::new();
        let mut pixels = ::std::vec![0; $crate::board::PIXELS];
        let system = $crate::board::System::new();
        let root = ::std::pin::pin!($crate::board::run(
            board,
            &system,
            $crate::board::Slots::new(&slots)
                .ok_or_else(|| ::std::io::Error::other("the first slot holds no profile"))?,
            $crate::board::canvas(&mut pixels)?,
            memory.lend()?
        ));
        let mut $bench = $crate::board::Bench::new(root, &$rig, &system, wires)?;
    };
}

/// Takes the oldest entry of a queue once the bench has put one there.
///
/// The bench polls the tasks after each change, so the future registers no waker.
fn oldest<T>(queue: &Receiver<T>) -> impl Future<Output = T> + '_ {
    poll_fn(move |_| queue.try_recv().map_or(Poll::Pending, Poll::Ready))
}

pub struct FakeTime<'a>(&'a Clock);

impl Timebase for FakeTime<'_> {
    fn now(&self) -> Micros {
        self.0.now()
    }

    fn wait_until(&self, at: Micros) -> impl Future<Output = ()> {
        let clock = self.0;
        poll_fn(move |_| {
            if clock.now() >= at {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }
}

pub struct FakeKnob {
    samples: Receiver<KnobSample>,
}

impl KnobIo for FakeKnob {
    fn next(&mut self) -> impl Future<Output = KnobSample> {
        oldest(&self.samples)
    }
}

pub struct FakeKeys {
    samples: Receiver<KeySample>,
}

impl KeysIo for FakeKeys {
    fn next(&mut self) -> impl Future<Output = KeySample> {
        oldest(&self.samples)
    }
}

/// A link that takes each report at once and answers it when the bench says so.
pub struct FakeHid {
    changes: Receiver<bool>,
    taken: Sender<Report>,
    answers: Receiver<Result<(), LinkLost>>,
}

impl HidIo for FakeHid {
    fn changed(&mut self) -> impl Future<Output = bool> {
        oldest(&self.changes)
    }

    async fn send(&mut self, report: Report) -> Result<(), LinkLost> {
        if self.taken.send(report).is_err() {
            return Err(LinkLost);
        }
        oldest(&self.answers).await
    }
}

pub struct Fakes<'a>(PhantomData<&'a Rig>);

impl<'a> Ports for Fakes<'a> {
    type Time = FakeTime<'a>;
    type Knob = FakeKnob;
    type Keys = FakeKeys;
    type Bus = FakeBus<'a>;
    type Panel = FakePanel<'a>;
    type Motor = FakeMotor<'a>;
    type Audio = FakeAudio<'a>;
    type Store = FakeStore<'a>;
    type Hid = FakeHid;
    type Midi = FakeMidi<'a>;
    type Usb = FakeUsbWatch<'a>;
    type Card = FakeCard<'a>;
    type Profiles = FakeProfiles<'a>;
    type Credentials = FakeCredentials<'a>;
    type Brokers = FakeBrokers<'a>;
    type Update = FakeUpdates<'a>;
    type Serial = FakeSerial<'a>;
    type Program = FakeProgram<'a>;
    type Radio = FakeRadio<'a>;
    type Wifi = FakeWifi<'a>;
    type NetworkTime = FakeNetworkTime<'a>;
    type Console = FakeConsole;
    type Broker = FakeBroker<'a>;
}

/// The bench side of every fake.
pub struct Wires {
    knob: Sender<KnobSample>,
    keys: Sender<KeySample>,
    link: Sender<bool>,
    taken: Receiver<Report>,
    answers: Sender<Result<(), LinkLost>>,
    radio_link: Sender<(RadioHost, bool)>,
    radio_taken: Receiver<(RadioHost, Report)>,
    radio_answers: Sender<Result<(), LinkLost>>,
    radio_pairs: Receiver<RadioHost>,
    panel_steps: Receiver<PanelStep>,
    frames: Receiver<Vec<u8>>,
    drives: Receiver<(u64, Drive)>,
    saves: Receiver<[u8; RECORD_BYTES]>,
    credentials: Receiver<Keeping>,
    brokers: Receiver<BrokerKeeping>,
    updates: Receiver<UpdateStep>,
    wifi: Receiver<WifiStep>,
    times: Receiver<(u64, Option<u64>)>,
    typed: Sender<Vec<u8>>,
    replies: Receiver<Reply>,
    midi: Receiver<(u64, [u8; 4])>,
    serial: Sender<Incoming>,
    written: Receiver<Vec<u8>>,
}

/// Builds a board of fakes on the given rig with the wires that drive it.
pub fn fakes(rig: &Rig) -> (Board<Fakes<'_>>, Wires) {
    let (knob, knob_samples) = channel();
    let (keys, key_samples) = channel();
    let (link, changes) = channel();
    let (taken_reports, taken) = channel();
    let (answers, link_answers) = channel();
    let (radio_link, radio_changes) = channel();
    let (radio_taken_reports, radio_taken) = channel();
    let (radio_answers, radio_link_answers) = channel();
    let (radio_paired, radio_pairs) = channel();
    let (steps, panel_steps) = channel();
    let (shown_frames, frames) = channel();
    let (motor_drives, drives) = channel();
    let (stored, saves) = channel();
    let (credentials_changes, credentials) = channel();
    let (broker_changes, brokers) = channel();
    let (update_steps, updates) = channel();
    let (wifi_steps, wifi) = channel();
    let (time_answers, times) = channel();
    let (typed, typed_bytes) = channel();
    let (console_replies, replies) = channel();
    let (taken_packets, midi) = channel();
    let (serial, incoming) = channel();
    let (serial_writes, written) = channel();
    (
        Board {
            time: FakeTime(&rig.clock),
            knob: FakeKnob {
                samples: knob_samples,
            },
            keys: FakeKeys {
                samples: key_samples,
            },
            bus: FakeBus {
                controller: &rig.controller,
                calendar: &rig.calendar,
                power: &rig.power,
                motion: &rig.motion,
                codec: &rig.codec,
                input: &rig.input,
                microphones: &rig.microphones,
                speaker: &rig.speaker,
                clock: &rig.clock,
            },
            panel: FakePanel {
                panel: &rig.panel,
                clock: &rig.clock,
                steps,
                frames: shown_frames,
                knob: knob.clone(),
                frame: vec![0; FRAME_BYTES],
            },
            motor: FakeMotor {
                clock: &rig.clock,
                drives: motor_drives,
            },
            audio: FakeAudio {
                speaker: &rig.speaker,
                codec: &rig.codec,
                microphones: &rig.microphones,
                clock: &rig.clock,
            },
            store: FakeStore {
                store: &rig.store,
                saves: stored,
            },
            hid: FakeHid {
                changes,
                taken: taken_reports,
                answers: link_answers,
            },
            midi: FakeMidi {
                instrument: &rig.midi,
                clock: &rig.clock,
                taken: taken_packets,
            },
            usb: FakeUsbWatch { port: &rig.usb },
            card: FakeCard { slot: &rig.card },
            profiles: FakeProfiles {
                shelf: &rig.profiles,
                line: &rig.line,
            },
            credentials: FakeCredentials {
                vault: &rig.credentials,
                changes: credentials_changes,
            },
            brokers: FakeBrokers {
                vault: &rig.brokers,
                changes: broker_changes,
            },
            update: FakeUpdates {
                slot: &rig.update,
                steps: update_steps,
            },
            serial: FakeSerial {
                line: &rig.line,
                incoming,
                pending: Vec::new(),
                written: serial_writes,
            },
            program: FakeProgram {
                facts: &rig.program,
                clock: &rig.clock,
            },
            radio: FakeRadio {
                hosts: &rig.radio,
                changes: radio_changes,
                taken: radio_taken_reports,
                answers: radio_link_answers,
                pairs: radio_paired,
            },
            wifi: FakeWifi {
                network: &rig.network,
                steps: wifi_steps,
            },
            network_time: FakeNetworkTime {
                network: &rig.network,
                clock: &rig.clock,
                answers: time_answers,
            },
            console: FakeConsole {
                typed: typed_bytes,
                pending: Vec::new(),
                replies: console_replies,
            },
            broker: FakeBroker { host: &rig.broker },
        },
        Wires {
            knob,
            keys,
            link,
            taken,
            answers,
            radio_link,
            radio_taken,
            radio_answers,
            radio_pairs,
            panel_steps,
            frames,
            drives,
            saves,
            credentials,
            brokers,
            updates,
            wifi,
            times,
            typed,
            replies,
            midi,
            serial,
            written,
        },
    )
}

#[expect(
    clippy::disallowed_types,
    reason = "A waker owns its flag through shared ownership, and the bench reads the same flag."
)]
mod wake {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        task::{Wake, Waker},
    };

    struct Flag(AtomicBool);

    impl Wake for Flag {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::Release);
        }
    }

    /// Reports whether a task asked for another poll.
    pub struct Woken(Arc<Flag>);

    impl Woken {
        pub fn new() -> (Self, Waker) {
            let flag = Arc::new(Flag(AtomicBool::new(false)));
            (Self(flag.clone()), Waker::from(flag))
        }

        /// Reads and clears the request.
        pub fn take(&self) -> bool {
            self.0.0.swap(false, Ordering::AcqRel)
        }
    }
}

/// One thing that the board gave to the outside, with the time of the bench clock in microseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// The panel showed the next frame of the frame list.
    Frame { at: u64 },
    /// The motor took a drive.
    Motor { at: u64, drive: Drive },
    /// The host took a report.
    Report { at: u64, report: Report },
    /// A host on the radio took a report.
    Radio {
        at: u64,
        host: RadioHost,
        report: Report,
    },
    /// The radio forgot the bond of a host to accept a new one in its place.
    Pair { at: u64, host: RadioHost },
    /// The panel took a brightness, as the parameter byte of its command.
    Brightness { at: u64, level: u8 },
    /// The panel turned its pixels off, or on again after they were off.
    Pixels { at: u64, lit: bool },
    /// The store took a settings record.
    Store { at: u64, record: [u8; RECORD_BYTES] },
    /// The credentials store kept a record, whose lengths stand in place of its bytes.
    CredentialsKept { at: u64, lengths: Lengths },
    /// The credentials store forgot its record.
    CredentialsForgotten { at: u64 },
    /// The broker store kept a record, whose lengths and port stand in place of its bytes.
    BrokerKept { at: u64, lengths: broker::Lengths },
    /// The broker store forgot its record.
    BrokerForgotten { at: u64 },
    /// The broker of the rig took a step of a client.
    Mqtt { at: u64, step: MqttStep },
    /// The update slot took a step of an update.
    Update { at: u64, step: UpdateStep },
    /// The Wi-Fi radio took a join, whose lengths stand in place of its bytes, or a leave.
    Wifi { at: u64, step: WifiStep },
    /// The console replied to a line that the bench typed.
    Console { at: u64, reply: Reply },
    /// The time server answered an ask with the seconds since the Unix epoch, or with no time.
    Time { at: u64, seconds: Option<u64> },
    /// The instrument interface took an event packet.
    Midi { at: u64, packet: [u8; 4] },
    /// The amplifier turned on or off.
    Amplifier { at: u64, on: bool },
    /// The input path of the input codec started or stopped.
    Input { at: u64, on: bool },
    /// A sample entered the empty stream of the speaker.
    SoundStart { at: u64 },
    /// The bench found the stream empty after the last sample of a row left the speaker.
    SoundEnd { at: u64, burst: Burst },
    /// The device told the program on the host about the dial of the program.
    Dial { at: u64, told: Told },
    /// The device holds other gauges of a host, or refused the gauges of a message.
    Gauges { at: u64, step: GaugesStep },
}

/// What the device told the program on the host about its dial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// The device took the dial.
    Shown,
    /// The core refused the dial.
    Refused,
    /// A detent turned the dial to a value.
    Turned { clockwise: bool, value: i16 },
    /// A tap or the `BOOT` key pressed the dial at a value.
    Tapped { value: i16 },
    /// The `PWR` key closed the dial.
    Closed,
}

/// What became of the gauges of a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaugesStep {
    /// The device holds these gauges, which a host gave or whose host left.
    Held(HostGauges),
    /// The core refused a label of the gauges of a message.
    Refused,
}

/// One side of the knob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Clockwise,
    Counterclockwise,
}

/// One side key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Boot,
    Power,
}

fn stuck(reason: &str) -> io::Error {
    io::Error::other(reason.to_owned())
}

/// Runs the tasks on a board of fakes and plays the person and the host.
pub struct Bench<'a> {
    root: Pin<&'a mut dyn Future<Output = Restart>>,
    /// The run ended, so the bench polls it no more.
    restarted: bool,
    /// Every byte that the device wrote to the program on the host, in order.
    pub serial: Vec<u8>,
    /// The bytes of the serial channel whose messages the outputs already hold.
    heard: usize,
    rig: &'a Rig,
    /// The state that the tasks share, whose gauges the bench reads after each poll.
    system: &'a System,
    /// The gauges that the device held after the last poll.
    gauges: HostGauges,
    wires: Wires,
    woken: wake::Woken,
    waker: Waker,
    /// Every report that the link took, in order.
    pub sent: Vec<Report>,
    /// Every report that the radio link took, in order.
    pub radio_sent: Vec<Report>,
    /// Every report that the radio link took with the host that took it, in order.
    radio_took: Vec<(RadioHost, Report)>,
    /// Every host whose bond the radio forgot for a pairing, in order.
    pub pairings: Vec<RadioHost>,
    /// Every call that the panel took, in order.
    pub panel: Vec<PanelStep>,
    /// Every frame that the panel showed, in order.
    pub frames: Vec<Vec<u8>>,
    /// Every drive of the motor with the time of its call, in order.
    pub motor: Vec<(u64, Drive)>,
    /// Every event packet that the instrument interface took with its time, in order.
    pub midi: Vec<(u64, [u8; 4])>,
    /// Every row of samples that the speaker played to its end, in order.
    pub sounds: Vec<Burst>,
    /// Every switch of the amplifier with its time, in order.
    pub amplifier: Vec<(u64, bool)>,
    /// Every start and stop of the input path with its time, in order.
    pub input: Vec<(u64, bool)>,
    /// Every join and leave that the Wi-Fi radio took with its time, in order.
    pub wifi: Vec<(u64, WifiStep)>,
    /// Every answer of the time server with its time, in order.
    pub times: Vec<(u64, Option<u64>)>,
    /// Every reply of the console, in order.
    pub console: Vec<Reply>,
    /// The steps that the broker of the rig took, in order.
    pub mqtt: Vec<MqttStep>,
    /// Whether the host takes each report when the link has it.
    pub prompt: bool,
    /// Every output with its time.
    /// One poll gives the stored records, the changes of the credentials store, and the steps of the update slot first.
    /// The steps of the Wi-Fi radio and the answers of the time server follow them.
    /// The brightnesses, the switches of the pixels, the frames, the drives, and the reports follow in that order.
    pub outputs: Vec<Output>,
    /// Whether the pixels of the panel light, which a start turns on.
    lit: bool,
}

impl<'a> Bench<'a> {
    /// Starts the tasks with a host that takes each report at once.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn new(
        root: Pin<&'a mut dyn Future<Output = Restart>>,
        rig: &'a Rig,
        system: &'a System,
        wires: Wires,
    ) -> io::Result<Self> {
        let (woken, waker) = wake::Woken::new();
        let mut bench = Self {
            root,
            restarted: false,
            serial: Vec::new(),
            heard: 0,
            rig,
            system,
            gauges: HostGauges::Unset,
            wires,
            woken,
            waker,
            sent: Vec::new(),
            radio_sent: Vec::new(),
            radio_took: Vec::new(),
            pairings: Vec::new(),
            panel: Vec::new(),
            frames: Vec::new(),
            motor: Vec::new(),
            midi: Vec::new(),
            sounds: Vec::new(),
            amplifier: Vec::new(),
            input: Vec::new(),
            wifi: Vec::new(),
            times: Vec::new(),
            console: Vec::new(),
            mqtt: Vec::new(),
            prompt: true,
            outputs: Vec::new(),
            lit: true,
        };
        bench.knob(None)?;
        bench.keys(None)?;
        Ok(bench)
    }

    /// Polls the tasks until none asks for another poll and the link took no further report.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn settle(&mut self) -> io::Result<()> {
        for _ in 0..POLL_LIMIT {
            if !self.restarted {
                let mut context = Context::from_waker(&self.waker);
                if self.root.as_mut().poll(&mut context).is_ready() {
                    self.restarted = true;
                }
            }
            self.serial.extend(self.wires.written.try_iter().flatten());
            let now = self.rig.clock.now().0;
            for record in self.wires.saves.try_iter() {
                self.outputs.push(Output::Store { at: now, record });
            }
            for change in self.wires.credentials.try_iter() {
                self.outputs.push(match change {
                    Keeping::Kept(lengths) => Output::CredentialsKept { at: now, lengths },
                    Keeping::Forgotten => Output::CredentialsForgotten { at: now },
                });
            }
            for change in self.wires.brokers.try_iter() {
                self.outputs.push(match change {
                    BrokerKeeping::Kept(lengths) => Output::BrokerKept { at: now, lengths },
                    BrokerKeeping::Forgotten => Output::BrokerForgotten { at: now },
                });
            }
            for step in self.rig.broker.taken() {
                self.outputs.push(Output::Mqtt {
                    at: now,
                    step: step.clone(),
                });
                self.mqtt.push(step);
            }
            for step in self.wires.updates.try_iter() {
                self.outputs.push(Output::Update { at: now, step });
            }
            for reply in self.wires.replies.try_iter() {
                self.outputs.push(Output::Console { at: now, reply });
                self.console.push(reply);
            }
            self.hear(now);
            for step in self.wires.wifi.try_iter() {
                self.outputs.push(Output::Wifi { at: now, step });
                self.wifi.push((now, step));
            }
            for (at, seconds) in self.wires.times.try_iter() {
                self.outputs.push(Output::Time { at, seconds });
                self.times.push((at, seconds));
            }
            for step in self.wires.panel_steps.try_iter() {
                if let PanelStep::Write(opcode, parameters) = &step
                    && *opcode == Brightness::FULL.command().opcode()
                    && let Some(level) = parameters.first()
                {
                    self.outputs.push(Output::Brightness {
                        at: now,
                        level: *level,
                    });
                }
                if let PanelStep::Write(opcode, _) = &step {
                    let lit = match *opcode {
                        opcode if opcode == DISPLAY_OFF.opcode() => Some(false),
                        opcode if opcode == DISPLAY_ON.opcode() => Some(true),
                        _ => None,
                    };
                    if let Some(lit) = lit.filter(|lit| *lit != self.lit) {
                        self.lit = lit;
                        self.outputs.push(Output::Pixels { at: now, lit });
                    }
                }
                self.panel.push(step);
            }
            for frame in self.wires.frames.try_iter() {
                self.outputs.push(Output::Frame { at: now });
                self.frames.push(frame);
            }
            for (at, drive) in self.wires.drives.try_iter() {
                self.outputs.push(Output::Motor { at, drive });
                self.motor.push((at, drive));
            }
            for (at, packet) in self.wires.midi.try_iter() {
                self.outputs.push(Output::Midi { at, packet });
                self.midi.push((at, packet));
            }
            for (at, on) in self.rig.codec.switches.take() {
                self.outputs.push(Output::Amplifier { at, on });
                self.amplifier.push((at, on));
            }
            for host in self.wires.radio_pairs.try_iter() {
                self.outputs.push(Output::Pair { at: now, host });
                self.pairings.push(host);
            }
            for (at, on) in self.rig.input.switches.take() {
                self.outputs.push(Output::Input { at, on });
                self.input.push((at, on));
            }
            self.rig.speaker.settle(now, self.rig.codec.sounds());
            for at in self.rig.speaker.starts.take() {
                self.outputs.push(Output::SoundStart { at });
            }
            for burst in self.rig.speaker.sounds.take() {
                // The row keeps the exact time of its last sample, and the output takes the time of this poll like its neighbors.
                self.outputs.push(Output::SoundEnd { at: now, burst });
                self.sounds.push(burst);
            }
            let mut answered = false;
            while let Ok(report) = self.wires.taken.try_recv() {
                self.outputs.push(Output::Report { at: now, report });
                self.sent.push(report);
                if self.prompt {
                    self.wires
                        .answers
                        .send(Ok(()))
                        .map_err(|_| stuck("the link is gone"))?;
                    answered = true;
                }
            }
            while let Ok((host, report)) = self.wires.radio_taken.try_recv() {
                self.outputs.push(Output::Radio {
                    at: now,
                    host,
                    report,
                });
                self.radio_sent.push(report);
                self.radio_took.push((host, report));
                if self.prompt {
                    self.wires
                        .radio_answers
                        .send(Ok(()))
                        .map_err(|_| stuck("the radio link is gone"))?;
                    answered = true;
                }
            }
            if !self.woken.take() && !answered {
                return Ok(());
            }
        }
        Err(stuck("the tasks never went quiet"))
    }

    /// Notes each message of the dial and each refusal of gauges that the device wrote since the last poll, then each change of the gauges that it holds.
    fn hear(&mut self, now: u64) {
        if self.serial.len() > self.heard {
            let fresh = payloads(self.serial.get(self.heard..).unwrap_or_default());
            for payload in &fresh {
                let told = match message::decode(payload) {
                    Ok(Message::Shown) => Told::Shown,
                    Ok(Message::Turned { clockwise, value }) => Told::Turned { clockwise, value },
                    Ok(Message::Tapped { value }) => Told::Tapped { value },
                    Ok(Message::Closed) => Told::Closed,
                    Ok(Message::Refused {
                        kind: Kind::Dial, ..
                    }) => Told::Refused,
                    Ok(Message::Refused {
                        kind: Kind::Gauges, ..
                    }) => {
                        self.outputs.push(Output::Gauges {
                            at: now,
                            step: GaugesStep::Refused,
                        });
                        continue;
                    }
                    Ok(_) | Err(_) => continue,
                };
                self.outputs.push(Output::Dial { at: now, told });
            }
            // A frame ends with its zero, so the bytes up to the last zero hold whole frames alone.
            let ended = self
                .serial
                .iter()
                .rposition(|byte| *byte == 0)
                .map_or(self.heard, |last| last + 1);
            self.heard = ended.max(self.heard);
        }
        let held = self.system.gauges.get();
        if held != self.gauges {
            self.gauges = held;
            self.outputs.push(Output::Gauges {
                at: now,
                step: GaugesStep::Held(held),
            });
        }
    }

    /// The time of the bench clock in microseconds.
    #[must_use]
    pub fn now_us(&self) -> u64 {
        self.rig.clock.now().0
    }

    /// Lets time pass in steps of one knob sample period.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn advance_us(&mut self, duration_us: u64) -> io::Result<()> {
        let step = u64::from(KNOB_SAMPLE_US);
        let mut remaining = duration_us;
        while remaining > 0 {
            let passed = remaining.min(step);
            self.rig.clock.0.set(self.rig.clock.0.get() + passed);
            remaining -= passed;
            self.settle()?;
        }
        Ok(())
    }

    /// Moves the clock back, as a spinning motor can move the timer of the chip back.
    pub fn step_back_us(&self, duration_us: u64) {
        self.rig
            .clock
            .0
            .set(self.rig.clock.0.get().saturating_sub(duration_us));
    }

    fn queue_knob(&self, closed: Option<Turn>) -> io::Result<()> {
        self.wires
            .knob
            .send(KnobSample {
                at: self.rig.clock.now(),
                clockwise_closed: closed == Some(Turn::Clockwise),
                counterclockwise_closed: closed == Some(Turn::Counterclockwise),
            })
            .map_err(|_| stuck("the knob port is gone"))
    }

    fn knob(&mut self, closed: Option<Turn>) -> io::Result<()> {
        self.queue_knob(closed)?;
        self.settle()
    }

    fn keys(&mut self, closed: Option<Key>) -> io::Result<()> {
        self.wires
            .keys
            .send(KeySample {
                at: self.rig.clock.now(),
                boot_closed: closed == Some(Key::Boot),
                power_closed: closed == Some(Key::Power),
            })
            .map_err(|_| stuck("the key port is gone"))?;
        self.settle()
    }

    /// Turns the knob by one detent while the tasks run.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn detent(&mut self, turn: Turn) -> io::Result<()> {
        let period = u64::from(KNOB_SAMPLE_US);
        let closed = DETENT_CLOSED_US / period;
        for index in 0..=closed + u64::from(KNOB_SETTLE_SAMPLES) {
            self.knob((index < closed).then_some(turn))?;
            self.advance_us(period)?;
        }
        Ok(())
    }

    /// Turns the knob by one detent while no task runs, as during a stalled frame.
    ///
    /// The adapter keeps sampling, so every sample waits in its queue with its own time.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks dropped the knob port.
    pub fn detent_during_a_stall(&mut self, turn: Turn) -> io::Result<()> {
        for sample in detent_samples(self.rig.clock.now(), turn) {
            self.rig.clock.0.set(sample.at.0);
            self.wires
                .knob
                .send(sample)
                .map_err(|_| stuck("the knob port is gone"))?;
        }
        Ok(())
    }

    /// Presses and releases one side key while the tasks run.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn press(&mut self, key: Key) -> io::Result<()> {
        for closed in [Some(key), None] {
            for _ in 0..=KEY_SETTLE_SAMPLES {
                self.keys(closed)?;
                self.advance_us(u64::from(KEY_SAMPLE_US))?;
            }
        }
        Ok(())
    }

    /// The power manager of the rig, which the next reading of the bus task reads.
    #[must_use]
    pub const fn power(&self) -> &PowerManager {
        &self.rig.power
    }

    /// The motion sensor of the rig, which the next reading of the bus task reads.
    #[must_use]
    pub const fn motion(&self) -> &MotionSensor {
        &self.rig.motion
    }

    /// The start and the counters of the program, which the next reading of the core task reads.
    #[must_use]
    pub const fn program(&self) -> &ProgramFacts {
        &self.rig.program
    }

    /// The network around the rig, whose access point and time server the next join and the next ask meet.
    #[must_use]
    pub const fn surroundings(&self) -> &Network {
        &self.rig.network
    }

    /// Changes the link without letting a task run.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks dropped the link port.
    pub fn queue_link(&self, up: bool) -> io::Result<()> {
        self.rig.midi.host(up);
        self.wires
            .link
            .send(up)
            .map_err(|_| stuck("the link port is gone"))
    }

    /// Whether the run ended because the profile store took a profile.
    #[must_use]
    pub const fn restarted(&self) -> bool {
        self.restarted
    }

    /// Lets the program on the host open the serial channel, leave it, or send bytes, and polls the tasks.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn host(&mut self, incoming: Incoming) -> io::Result<()> {
        self.wires
            .serial
            .send(incoming)
            .map_err(|_| stuck("the serial channel is gone"))?;
        self.settle()
    }

    /// Lets the program on the host send one message in a frame.
    ///
    /// # Errors
    ///
    /// Returns an error when the message has no frame or the tasks never go quiet.
    pub fn host_sends(&mut self, message: &Message<'_>) -> io::Result<()> {
        let mut out = vec![0; FRAME_CAPACITY];
        let length = frame::encode(&payload(message), &mut out)
            .map_err(|_| stuck("the message has no frame"))?;
        out.truncate(length);
        self.host(Incoming::Bytes(out))
    }

    /// Types one line on the console with its line end.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn type_line(&mut self, text: &str) -> io::Result<()> {
        let mut bytes = text.as_bytes().to_vec();
        bytes.push(b'\n');
        self.type_bytes(&bytes)
    }

    /// Types bytes on the console as they stand, which a case needs for a line that holds a byte other than text.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn type_bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        // A dropped run needs no bytes.
        let _ = self.wires.typed.send(bytes.to_vec());
        self.settle()
    }

    /// The payloads of the frames that the device wrote to the program on the host.
    #[must_use]
    pub fn host_heard(&self) -> Vec<Vec<u8>> {
        payloads(&self.serial)
    }

    /// The link to the network and the last synchronization of the clock that the tasks share.
    #[must_use]
    pub fn wifi(&self) -> WifiReading {
        self.system.wifi.get()
    }

    /// Whether a host takes the reports of the device, which the rows of the system list follow.
    #[must_use]
    pub fn report_host(&self) -> ReportHost {
        ReportHost::carried_by(self.system.carrier.get())
    }

    /// Changes the link while the tasks run.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn link(&mut self, up: bool) -> io::Result<()> {
        self.queue_link(up)?;
        self.settle()
    }

    /// Changes the link of the chosen radio host without letting a task run.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks dropped the radio link port.
    pub fn queue_radio(&self, up: bool) -> io::Result<()> {
        self.queue_radio_host(self.rig.radio.chosen(), up)
    }

    /// Changes the link of one radio host without letting a task run.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks dropped the radio link port.
    pub fn queue_radio_host(&self, host: RadioHost, up: bool) -> io::Result<()> {
        self.wires
            .radio_link
            .send((host, up))
            .map_err(|_| stuck("the radio link port is gone"))
    }

    /// Changes the link of one radio host while the tasks run.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn radio_host(&mut self, host: RadioHost, up: bool) -> io::Result<()> {
        self.queue_radio_host(host, up)?;
        self.settle()
    }

    /// Every report that one radio host took, in order.
    #[must_use]
    pub fn radio_sent_to(&self, host: RadioHost) -> Vec<Report> {
        self.radio_took
            .iter()
            .filter(|(took, _)| *took == host)
            .map(|(_, report)| *report)
            .collect()
    }

    /// Changes the radio link while the tasks run.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn radio(&mut self, up: bool) -> io::Result<()> {
        self.queue_radio(up)?;
        self.settle()
    }

    /// Brings the access point of the network up or takes it down while the tasks run.
    ///
    /// A network that goes down drops the joined link, and each join fails until it comes up.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn network(&mut self, up: bool) -> io::Result<()> {
        self.rig.network.set_reachable(up);
        self.settle()
    }

    /// Raises the broker of the network or drops it with its connection, and lets the tasks settle.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn broker(&mut self, up: bool) -> io::Result<()> {
        self.rig.broker.set_reachable(up);
        self.settle()
    }

    /// Lets Home Assistant publish its status on the broker, and lets the tasks settle.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn assistant(&mut self, status: Status) -> io::Result<()> {
        self.rig.broker.publish_status(status);
        self.settle()
    }

    /// Answers the report that the radio link took and its host hasn't answered.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn answer_radio(&mut self, answer: Result<(), LinkLost>) -> io::Result<()> {
        self.wires
            .radio_answers
            .send(answer)
            .map_err(|_| stuck("the radio link port is gone"))?;
        self.settle()
    }

    /// Gives the microphones the sizes of the left and the right sample from now on.
    pub fn voice(&self, sizes: [i16; 2]) {
        self.rig.microphones.speak(self.rig.clock.now().0, sizes);
    }

    /// Gives the frames of a stopped input codec the sizes of the left and the right sample from now on.
    pub fn idle_frames(&self, sizes: [i16; 2]) {
        self.rig.microphones.leave(self.rig.clock.now().0, sizes);
    }

    /// Answers the report that the link took and the host hasn't answered.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn answer(&mut self, answer: Result<(), LinkLost>) -> io::Result<()> {
        self.wires
            .answers
            .send(answer)
            .map_err(|_| stuck("the link port is gone"))?;
        self.settle()
    }

    /// Puts a finger on a point of the panel, or lifts it.
    ///
    /// The controller counts both axes backward on this board, so its own position mirrors the panel point.
    pub fn finger(&self, point: Option<Point>) {
        self.rig
            .controller
            .place(point.map(|point| (LAST - point.x, LAST - point.y)));
    }

    /// Rests a finger on a point of the panel while the tasks run.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn rest(&mut self, point: Point, duration_us: u64) -> io::Result<()> {
        self.finger(Some(point));
        self.advance_us(duration_us)
    }

    /// Lifts the finger and lets the controller report the lift.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn lift(&mut self) -> io::Result<()> {
        self.finger(None);
        self.advance_us(2 * u64::from(CONTROLLER_PERIOD_US))
    }

    /// Moves a finger across the panel in a straight line while the tasks run, and lifts it.
    ///
    /// # Errors
    ///
    /// Returns an error when the tasks never go quiet.
    pub fn swipe(&mut self, from: Point, to: Point, duration_us: u64) -> io::Result<()> {
        let period = u64::from(CONTROLLER_PERIOD_US);
        let steps = i64::try_from((duration_us / period).max(1)).map_err(io::Error::other)?;
        for step in 0..=steps {
            let along = |start: u16, end: u16| {
                let travelled = (i64::from(end) - i64::from(start)) * step / steps;
                u16::try_from(i64::from(start) + travelled).unwrap_or(start)
            };
            self.rest(
                Point {
                    x: along(from.x, to.x),
                    y: along(from.y, to.y),
                },
                period,
            )?;
        }
        self.lift()
    }
}

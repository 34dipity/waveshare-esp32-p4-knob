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

const POLL_LIMIT: usize = 10_000;
const DETENT_CLOSED_US: u64 = 5_000;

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

const LAST: u16 = PANEL.diameter - 1;
const REPORT_REGISTER: [u8; 2] = [0xD0, 0x00];
const CHECK_CODE_REGISTER: [u8; 2] = [0xD1, 0xFC];
const RESOLUTION_REGISTER: [u8; 2] = [0xD1, 0xF8];
const PROJECT_REGISTER: [u8; 2] = [0xD2, 0x04];
const REPORT_BYTES: usize = 10;
const ANSWER_BYTES: usize = 4;
pub const FRAME_BYTES: usize = 2 * PIXELS;

pub struct Controller {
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

    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    pub fn garble(&self, reports: u32) {
        self.garbled.set(reports);
    }

    pub fn resets(&self) -> u32 {
        self.resets.get()
    }

    pub fn place(&self, position: Option<(u16, u16)>) {
        self.finger.set(position);
    }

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

pub struct Calendar {
    registers: Cell<[u8; Self::REGISTERS]>,
    pointer: Cell<u8>,
    silent: Cell<bool>,
    transfers: Cell<u32>,
}

impl Calendar {
    const REGISTERS: usize = 0x12;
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

    pub fn keep(&self, written: &[u8]) {
        self.store(written);
    }

    pub fn registers(&self) -> [u8; 11] {
        let mut shown = [0; 11];
        shown.copy_from_slice(&self.registers.get()[..11]);
        shown
    }

    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    pub fn transfers(&self) -> u32 {
        self.transfers.get()
    }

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

pub struct PowerManager {
    identity: Cell<u8>,
    status: Cell<[u8; 2]>,
    percent: Cell<u8>,
    silent: Cell<bool>,
    transfers: Cell<u32>,
}

impl PowerManager {
    pub const CONNECTED: u8 = 1 << 3;
    pub const CHARGING: u8 = 1 << 5;
    pub const DISCHARGING: u8 = 2 << 5;
    pub const CHARGER_DONE: u8 = 4;

    #[must_use]
    pub const fn charger(charge: Charge) -> u8 {
        match charge {
            Charge::Charging => Self::CHARGING,
            Charge::Charged => Self::CHARGER_DONE,
            Charge::Discharging => Self::DISCHARGING,
            Charge::Idle => 0,
        }
    }

    const fn new() -> Self {
        Self {
            identity: Cell::new(0x4A),
            status: Cell::new([Self::CONNECTED, Self::DISCHARGING]),
            percent: Cell::new(82),
            silent: Cell::new(false),
            transfers: Cell::new(0),
        }
    }

    pub fn set_identity(&self, identity: u8) {
        self.identity.set(identity);
    }

    pub fn state(&self, status: [u8; 2], percent: u8) {
        self.status.set(status);
        self.percent.set(percent);
    }

    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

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

pub struct MotionSensor {
    identity: Cell<u8>,
    identified: Cell<bool>,
    setup: Cell<[u8; qmi8658::SETUP.len()]>,
    sample: Cell<[i16; 3]>,
    silent: Cell<bool>,
    refusing: Cell<bool>,
    transfers: Cell<u32>,
}

impl MotionSensor {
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

    pub fn hold(&self, sample: [i16; 3]) {
        self.sample.set(sample);
    }

    pub fn tilt(&self) {
        let [x, y, z] = self.sample.get();
        self.sample.set([x, z.saturating_neg(), y]);
    }

    pub fn set_identity(&self, identity: u8) {
        self.identity.set(identity);
    }

    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    pub fn refuse_writes(&self, refusing: bool) {
        self.refusing.set(refusing);
    }

    pub fn transfers(&self) -> u32 {
        self.transfers.get()
    }

    fn running(&self) -> bool {
        self.identified.get() && self.setup.get() == qmi8658::SETUP.map(|[_, value]| value)
    }

    fn count(&self) {
        self.transfers.set(self.transfers.get().saturating_add(1));
    }
}

const OUTPUT_FORMAT_REGISTER: u8 = 0x40;
const OUTPUT_SILENT_BITS: u8 = 0x03;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecTransfer {
    Write { register: u8, value: u8 },
    Read { register: u8, value: u8 },
}

pub struct Codec {
    registers: Cell<[u8; 256]>,
    amplifier: Cell<bool>,
    silent: Cell<bool>,
    takes: Cell<Option<u32>>,
    refusals: Cell<u32>,
    clocked: Cell<bool>,
    sounding: Cell<bool>,
    transfers: Cell<Vec<CodecTransfer>>,
    switches: Cell<Vec<(u64, bool)>>,
}

impl Codec {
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

    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    pub fn refuse_after(&self, transfers: u32) {
        self.takes.set(Some(transfers));
    }

    pub fn take_all(&self) {
        self.takes.set(None);
    }

    pub fn stall_clocks(&self) {
        self.clocked.set(false);
        self.sounding.set(false);
    }

    pub fn refusals(&self) -> u32 {
        self.refusals.get()
    }

    pub fn amplifies(&self) -> bool {
        self.amplifier.get()
    }

    pub fn sounds(&self) -> bool {
        self.sounding.get()
    }

    pub fn transfers(&self) -> Vec<CodecTransfer> {
        self.transfers.take()
    }

    fn note(&self, transfer: CodecTransfer) {
        let mut transfers = self.transfers.take();
        transfers.push(transfer);
        self.transfers.set(transfers);
    }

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

pub struct InputCodec {
    registers: Cell<[u8; 256]>,
    silent: Cell<bool>,
    takes: Cell<Option<u32>>,
    refusals: Cell<u32>,
    running: Cell<bool>,
    transfers: Cell<Vec<CodecTransfer>>,
    switches: Cell<Vec<(u64, bool)>>,
}

impl InputCodec {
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

    pub fn silence(&self, silent: bool) {
        self.silent.set(silent);
    }

    pub fn refuse_after(&self, transfers: u32) {
        self.takes.set(Some(transfers));
    }

    pub fn take_all(&self) {
        self.takes.set(None);
    }

    pub fn refusals(&self) -> u32 {
        self.refusals.get()
    }

    pub fn runs(&self) -> bool {
        self.running.get()
    }

    pub fn registers(&self) -> [u8; 256] {
        self.registers.get()
    }

    pub fn transfers(&self) -> Vec<CodecTransfer> {
        self.transfers.take()
    }

    fn note(&self, transfer: CodecTransfer) {
        let mut transfers = self.transfers.take();
        transfers.push(transfer);
        self.transfers.set(transfers);
    }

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

const INPUT_SILENCE_REGISTERS: [u8; 2] = [0x15, 0x14];
const INPUT_SILENT_BITS: u8 = 0x03;

const INPUT_CAPACITY: u64 = (STREAM_BUFFERS as u64 - 1) * STREAM_BUFFER_FRAMES as u64;

pub struct Microphones {
    voices: Cell<Vec<(u64, [i16; 2])>>,
    idle: Cell<Vec<(u64, [i16; 2])>>,
    runs: Cell<Vec<(u64, bool)>>,
    given: Cell<u64>,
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

    pub fn stall(&self, stalled: bool) {
        self.stalled.set(stalled);
    }

    fn speak(&self, now_us: u64, sizes: [i16; 2]) {
        let mut voices = self.voices.take();
        voices.push((Speaker::ticks_at(now_us), sizes));
        self.voices.set(voices);
    }

    fn leave(&self, now_us: u64, sizes: [i16; 2]) {
        let mut idle = self.idle.take();
        idle.push((Speaker::ticks_at(now_us), sizes));
        self.idle.set(idle);
    }

    fn run(&self, now_us: u64, running: bool) {
        let mut runs = self.runs.take();
        runs.push((Speaker::ticks_at(now_us), running));
        self.runs.set(runs);
    }

    fn sizes_at(voices: &[(u64, [i16; 2])], tick: u64) -> [i16; 2] {
        voices
            .iter()
            .rev()
            .find(|(from, _)| *from <= tick)
            .map_or([0, 0], |(_, sizes)| *sizes)
    }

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

const STREAM_CAPACITY: u64 = STREAM_LAG_MS as u64 * SAMPLE_HZ as u64 / 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Burst {
    pub started_us: u64,
    pub ended_us: u64,
    pub samples: u64,
    pub peak: u16,
    pub lost: u64,
}

pub struct Speaker {
    waiting: Cell<u64>,
    ticks: Cell<u64>,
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

    pub fn block(&self, blocked: bool) {
        self.blocked.set(blocked);
    }

    const fn ticks_at(now_us: u64) -> u64 {
        now_us * SAMPLE_HZ as u64 / 1_000_000
    }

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
        let last_tick = ticks - (passed - left);
        playing.ended_us = (last_tick * 1_000_000).div_ceil(u64::from(SAMPLE_HZ));
        self.playing.set(None);
        let mut sounds = self.sounds.take();
        sounds.push(playing);
        self.sounds.set(sounds);
    }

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelStep {
    Line(bool),
    Write(u8, Vec<u8>),
    Read(u8, usize),
    Stream,
    Present,
}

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

    pub fn break_commands(&self, broken: bool) {
        self.broken.set(broken);
    }

    pub fn blind(&self) {
        self.blind.set(true);
    }

    pub fn refuse_frames(&self, frames: u32) {
        self.refused_frames.set(frames);
    }

    pub fn refuse_writes(&self, writes: u32) {
        self.refused_writes.set(writes);
    }

    pub fn stall(&self, duration_us: u64) {
        self.stall_us.set(duration_us);
    }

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

    pub fn settings(&self) -> Option<Settings> {
        self.record.get().and_then(|record| decode(&record).ok())
    }

    pub fn writes(&self) -> u32 {
        self.writes.get()
    }

    pub fn break_writes(&self, broken: bool) {
        self.refuses_writes.set(broken);
    }

    pub fn keep(&self, settings: &Settings) {
        let mut record = [0; RECORD_BYTES];
        self.record
            .set(encode(settings, &mut record).ok().map(|_| record));
    }

    pub fn damage(&self) {
        self.record.set(self.record.get().map(|mut record| {
            record[RECORD_BYTES / 2] ^= 0x01;
            record
        }));
    }

    pub fn break_reads(&self) {
        self.broken.set(true);
    }
}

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
        let _ = self.saves.send(*record);
        Ok(())
    }
}

pub struct Shelf {
    records: [Cell<Option<Vec<u8>>>; SLOTS],
    refuses_writes: Cell<bool>,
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

    pub fn record(&self, slot: u8) -> Option<Vec<u8>> {
        let cell = self.records.get(usize::from(slot))?;
        let record = cell.take();
        cell.set(record.clone());
        record
    }

    pub fn put(&self, slot: u8, profile: &Profile) {
        let mut record = [0; RECORD_CAPACITY];
        if let (Some(cell), Ok(length)) = (
            self.records.get(usize::from(slot)),
            profile::encode(profile, &mut record),
        ) {
            cell.set(record.get(..length).map(<[u8]>::to_vec));
        }
    }

    pub fn break_writes(&self, broken: bool) {
        self.refuses_writes.set(broken);
    }

    pub fn leave_on_save(&self) {
        self.leaves_on_save.set(true);
    }
}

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

    pub fn record(&self) -> Option<Vec<u8>> {
        let record = self.record.take();
        self.record.set(record.clone());
        record
    }

    pub fn put(&self, record: &[u8]) {
        self.record.set(Some(record.to_vec()));
    }

    pub fn break_writes(&self, broken: bool) {
        self.refuses.set(broken);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keeping {
    Kept(Lengths),
    Forgotten,
}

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
        let _ = self.changes.send(Keeping::Kept(lengths));
        Ok(())
    }

    fn forget(&self) -> Result<(), StoreFault> {
        if self.vault.refuses.get() {
            return Err(StoreFault);
        }
        self.vault.record.set(None);
        let _ = self.changes.send(Keeping::Forgotten);
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrokerKeeping {
    Kept(broker::Lengths),
    Forgotten,
}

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
        let _ = self.changes.send(BrokerKeeping::Kept(lengths));
        Ok(())
    }

    fn forget(&self) -> Result<(), StoreFault> {
        if self.vault.refuses.get() {
            return Err(StoreFault);
        }
        self.vault.record.set(None);
        let _ = self.changes.send(BrokerKeeping::Forgotten);
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiStep {
    Join(Lengths),
    Leave,
}

pub struct Network {
    radio: Cell<bool>,
    reachable: Cell<bool>,
    joined: Cell<bool>,
    owed: Cell<Option<WifiChange>>,
    time: Cell<Option<u64>>,
}

impl Network {
    const fn new() -> Self {
        Self {
            radio: Cell::new(true),
            reachable: Cell::new(true),
            joined: Cell::new(false),
            owed: Cell::new(None),
            time: Cell::new(None),
        }
    }

    pub fn remove_radio(&self) {
        self.radio.set(false);
    }

    pub fn serve_time(&self, seconds: u64) {
        self.time.set(Some(seconds));
    }

    #[must_use]
    pub fn joined(&self) -> bool {
        self.joined.get()
    }

    pub fn set_reachable(&self, up: bool) {
        self.reachable.set(up);
        if up {
            return;
        }
        if self.owed.get() == Some(WifiChange::Joined) {
            self.owed.set(Some(WifiChange::Failed));
        } else if self.joined.get() {
            self.owed.set(Some(WifiChange::Lost));
        }
        self.joined.set(false);
    }
}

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
        let _ = self.steps.send(WifiStep::Join(lengths));
    }

    fn leave(&mut self) {
        self.network.joined.set(false);
        self.network.owed.set(None);
        let _ = self.steps.send(WifiStep::Leave);
    }

    fn changed(&mut self) -> impl Future<Output = WifiChange> {
        let network = self.network;
        poll_fn(move |_| network.owed.take().map_or(Poll::Pending, Poll::Ready))
    }
}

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
        let _ = self.answers.send((now, seconds));
        seconds.ok_or(TimeFault)
    }
}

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
        let _ = self.replies.send(*reply);
    }
}

pub struct BrokerHost {
    reachable: Cell<bool>,
    started: Cell<bool>,
    connected: Cell<bool>,
    owed: Cell<Vec<BrokerChange>>,
    steps: Cell<Vec<MqttStep>>,
    started_with: Cell<Option<StartedWith>>,
}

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

    pub fn started_with(&self) -> Option<StartedWith> {
        let started = self.started_with.take();
        self.started_with.set(started.clone());
        started
    }

    pub const CHIP: [u8; 6] = [0x24, 0x58, 0x7C, 0x0A, 0x1B, 0x2C];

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

    pub fn publish_status(&self, status: Status) {
        if self.connected.get() {
            self.owe(BrokerChange::Assistant(status));
        }
    }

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

    fn taken(&self) -> Vec<MqttStep> {
        self.steps.take()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MqttStep {
    Started {
        lengths: broker::Lengths,
        client: String,
        will: String,
        status: String,
    },
    Connected,
    Disconnected,
    Stopped,
    Published {
        topic: String,
        payload: String,
        delivery: Delivery,
        retain: bool,
    },
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateStep {
    Opened(u32),
    Wrote(usize),
    Finished,
    Abandoned,
    Boots,
}

pub struct UpdateSlot {
    held: Cell<bool>,
    open: Cell<Option<(u32, Vec<u8>)>>,
    image: Cell<Option<Vec<u8>>>,
    refuses: Cell<bool>,
    revision: Cell<Revision>,
    boots: Cell<u32>,
}

impl UpdateSlot {
    pub fn hold(&self, held: bool) {
        self.held.set(held);
    }
    async fn ready(&self) {
        poll_fn(|_| {
            if self.held.get() {
                Poll::Pending
            } else {
                Poll::Ready(())
            }
        })
        .await
    }

    const fn new() -> Self {
        Self {
            held: Cell::new(false),
            open: Cell::new(None),
            image: Cell::new(None),
            refuses: Cell::new(false),
            revision: Cell::new(Revision::new(301)),
            boots: Cell::new(0),
        }
    }

    pub fn written(&self) -> Option<Vec<u8>> {
        let open = self.open.take();
        self.open.set(open.clone());
        open.map(|(_, taken)| taken)
    }

    pub fn image(&self) -> Option<Vec<u8>> {
        let image = self.image.take();
        self.image.set(image.clone());
        image
    }

    pub fn boots(&self) -> u32 {
        self.boots.get()
    }

    pub fn break_writes(&self, broken: bool) {
        self.refuses.set(broken);
    }

    pub fn set_revision(&self, revision: Revision) {
        self.revision.set(revision);
    }
}

pub struct FakeUpdates<'a> {
    slot: &'a UpdateSlot,
    steps: Sender<UpdateStep>,
}

impl FakeUpdates<'_> {
    fn note(&self, step: UpdateStep) {
        let _ = self.steps.send(step);
    }
}

impl UpdateIo for FakeUpdates<'_> {
    fn revision(&self) -> Revision {
        self.slot.revision.get()
    }

    async fn begin(&mut self, length: u32) -> Result<(), UpdateFault> {
        self.slot.ready().await;
        if self.slot.refuses.get() {
            return Err(UpdateFault);
        }
        self.slot.open.set(Some((length, Vec::new())));
        self.note(UpdateStep::Opened(length));
        Ok(())
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), UpdateFault> {
        self.slot.ready().await;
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

    async fn verify(&mut self) -> Result<(), UpdateFault> {
        self.slot.ready().await;
        let Some((length, taken)) = self.slot.open.take() else {
            return Err(UpdateFault);
        };
        if self.slot.refuses.get() || u32::try_from(taken.len()).ok() != Some(length) {
            self.slot.open.set(Some((length, taken)));
            return Err(UpdateFault);
        }
        self.slot.open.set(Some((length, taken)));
        Ok(())
    }
    async fn activate(&mut self) -> Result<(), UpdateFault> {
        let (_, taken) = self.slot.open.take().ok_or(UpdateFault)?;
        self.slot.image.set(Some(taken));
        self.note(UpdateStep::Finished);
        Ok(())
    }

    async fn abandon(&mut self) {
        self.slot.open.set(None);
        self.note(UpdateStep::Abandoned);
    }

    async fn boot(&mut self) {
        self.slot.boots.set(self.slot.boots.get() + 1);
        self.note(UpdateStep::Boots);
    }
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Arrive,
    Leave,
    Bytes(Vec<u8>),
}

pub struct FakeSerial<'a> {
    line: &'a Line,
    incoming: Receiver<Incoming>,
    pending: Vec<u8>,
    written: Sender<Vec<u8>>,
}

impl ByteLink for FakeSerial<'_> {
    fn current(&self) -> bool {
        self.line.up.get()
    }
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
        let _ = self.written.send(bytes.to_vec());
        Ok(())
    }
}

pub fn slots(store: &mut impl ProfileStore, first: Profile) -> Vec<Option<Profile>> {
    let mut record = [0; RECORD_CAPACITY];
    (0..SLOTS)
        .filter_map(|slot| u8::try_from(slot).ok())
        .map(|slot| stored(store, slot, &mut record).or((slot == 0).then_some(first)))
        .collect()
}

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

#[must_use]
pub fn payload(message: &Message<'_>) -> Vec<u8> {
    let mut out = vec![0; PAYLOAD_CAPACITY];
    let length = message.encode(&mut out).unwrap_or_default();
    out.truncate(length);
    out
}

pub struct UsbPort {
    counters: Cell<UsbCounters>,
}

impl UsbPort {
    const fn new() -> Self {
        Self {
            counters: Cell::new(UsbCounters::UNREAD),
        }
    }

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

    pub fn remove(&self) {
        self.present.set(false);
    }

    #[must_use]
    pub fn chosen(&self) -> RadioHost {
        self.chosen.get()
    }

    #[must_use]
    pub fn choices(&self) -> u32 {
        self.choices.get()
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Usb,
    Guard,
    Store,
    Stream,
}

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

    pub fn lose(&self, samples: u32) {
        self.lost.set(self.lost.get().wrapping_add(samples));
    }

    pub fn repair(&self, repairs: u32) {
        self.repairs.set(self.repairs.get().wrapping_add(repairs));
    }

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
            reads: (reads % (u64::from(u32::MAX) + 1)) as u32,
            lost: self.facts.lost.get(),
            repairs: self.facts.repairs.get(),
            stack_free: self.facts.stack_free.get(),
        }
    }
}

pub const SIMULATED_CARD_BYTES: u64 = 8_000_000_000;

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

    pub fn set(&self, answer: CardAnswer) {
        self.answer.set(answer);
    }

    pub fn insert(&self, directory: PathBuf) {
        self.directory.set(Some(directory));
    }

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

fn standing_card(directory: &Path) -> CardAnswer {
    if !directory.is_dir() {
        return CardAnswer::Silent;
    }
    CardAnswer::Ready {
        size: SIMULATED_CARD_BYTES,
        free: SIMULATED_CARD_BYTES.saturating_sub(stored_bytes(directory)),
    }
}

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

    pub fn room(&self, packets: usize) {
        self.room.set(packets);
    }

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
        let _ = self.drives.send((self.clock.now().0, drive));
    }
}

fn detent_samples(start: Micros, turn: Turn) -> impl Iterator<Item = KnobSample> {
    let period = u64::from(KNOB_SAMPLE_US);
    let closed = DETENT_CLOSED_US / period;
    (0..=closed + u64::from(KNOB_SETTLE_SAMPLES)).map(move |index| KnobSample {
        at: Micros(start.0 + index * period),
        clockwise_closed: index < closed && turn == Turn::Clockwise,
        counterclockwise_closed: index < closed && turn == Turn::Counterclockwise,
    })
}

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

pub fn canvas(buffer: &mut [u8]) -> io::Result<&mut [u8; PIXELS]> {
    buffer.try_into().map_err(io::Error::other)
}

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

    pub struct Woken(Arc<Flag>);

    impl Woken {
        pub fn new() -> (Self, Waker) {
            let flag = Arc::new(Flag(AtomicBool::new(false)));
            (Self(flag.clone()), Waker::from(flag))
        }

        pub fn take(&self) -> bool {
            self.0.0.swap(false, Ordering::AcqRel)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    Frame {
        at: u64,
    },
    Motor {
        at: u64,
        drive: Drive,
    },
    Report {
        at: u64,
        report: Report,
    },
    Radio {
        at: u64,
        host: RadioHost,
        report: Report,
    },
    Pair {
        at: u64,
        host: RadioHost,
    },
    Brightness {
        at: u64,
        level: u8,
    },
    Pixels {
        at: u64,
        lit: bool,
    },
    Store {
        at: u64,
        record: [u8; RECORD_BYTES],
    },
    CredentialsKept {
        at: u64,
        lengths: Lengths,
    },
    CredentialsForgotten {
        at: u64,
    },
    BrokerKept {
        at: u64,
        lengths: broker::Lengths,
    },
    BrokerForgotten {
        at: u64,
    },
    Mqtt {
        at: u64,
        step: MqttStep,
    },
    Update {
        at: u64,
        step: UpdateStep,
    },
    Wifi {
        at: u64,
        step: WifiStep,
    },
    Console {
        at: u64,
        reply: Reply,
    },
    Time {
        at: u64,
        seconds: Option<u64>,
    },
    Midi {
        at: u64,
        packet: [u8; 4],
    },
    Amplifier {
        at: u64,
        on: bool,
    },
    Input {
        at: u64,
        on: bool,
    },
    SoundStart {
        at: u64,
    },
    SoundEnd {
        at: u64,
        burst: Burst,
    },
    Dial {
        at: u64,
        told: Told,
    },
    Gauges {
        at: u64,
        step: GaugesStep,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    Shown,
    Refused,
    Turned { clockwise: bool, value: i16 },
    Tapped { value: i16 },
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaugesStep {
    Held(HostGauges),
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Clockwise,
    Counterclockwise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Boot,
    Power,
}

fn stuck(reason: &str) -> io::Error {
    io::Error::other(reason.to_owned())
}

pub struct Bench<'a> {
    root: Pin<&'a mut dyn Future<Output = Restart>>,
    restarted: bool,
    pub serial: Vec<u8>,
    heard: usize,
    rig: &'a Rig,
    system: &'a System,
    gauges: HostGauges,
    wires: Wires,
    woken: wake::Woken,
    waker: Waker,
    pub sent: Vec<Report>,
    pub radio_sent: Vec<Report>,
    radio_took: Vec<(RadioHost, Report)>,
    pub pairings: Vec<RadioHost>,
    pub panel: Vec<PanelStep>,
    pub frames: Vec<Vec<u8>>,
    pub frame_limit: usize,
    pub motor: Vec<(u64, Drive)>,
    pub midi: Vec<(u64, [u8; 4])>,
    pub sounds: Vec<Burst>,
    pub amplifier: Vec<(u64, bool)>,
    pub input: Vec<(u64, bool)>,
    pub wifi: Vec<(u64, WifiStep)>,
    pub times: Vec<(u64, Option<u64>)>,
    pub console: Vec<Reply>,
    pub mqtt: Vec<MqttStep>,
    pub prompt: bool,
    pub outputs: Vec<Output>,
    lit: bool,
}

impl<'a> Bench<'a> {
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
            frame_limit: usize::MAX,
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
                if self.frames.len() >= self.frame_limit {
                    return Err(stuck("the panel exceeded the pending frame limit"));
                }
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

    #[must_use]
    pub fn now_us(&self) -> u64 {
        self.rig.clock.now().0
    }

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

    pub fn detent(&mut self, turn: Turn) -> io::Result<()> {
        let period = u64::from(KNOB_SAMPLE_US);
        let closed = DETENT_CLOSED_US / period;
        for index in 0..=closed + u64::from(KNOB_SETTLE_SAMPLES) {
            self.knob((index < closed).then_some(turn))?;
            self.advance_us(period)?;
        }
        Ok(())
    }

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

    pub fn press(&mut self, key: Key) -> io::Result<()> {
        for closed in [Some(key), None] {
            for _ in 0..=KEY_SETTLE_SAMPLES {
                self.keys(closed)?;
                self.advance_us(u64::from(KEY_SAMPLE_US))?;
            }
        }
        Ok(())
    }

    #[must_use]
    pub const fn power(&self) -> &PowerManager {
        &self.rig.power
    }

    #[must_use]
    pub const fn motion(&self) -> &MotionSensor {
        &self.rig.motion
    }

    #[must_use]
    pub const fn program(&self) -> &ProgramFacts {
        &self.rig.program
    }

    #[must_use]
    pub const fn surroundings(&self) -> &Network {
        &self.rig.network
    }

    pub fn queue_link(&self, up: bool) -> io::Result<()> {
        self.rig.midi.host(up);
        self.wires
            .link
            .send(up)
            .map_err(|_| stuck("the link port is gone"))
    }

    #[must_use]
    pub const fn restarted(&self) -> bool {
        self.restarted
    }

    pub fn host(&mut self, incoming: Incoming) -> io::Result<()> {
        if matches!(incoming, Incoming::Leave) {
            self.rig.line.up.set(false);
        }
        self.wires
            .serial
            .send(incoming)
            .map_err(|_| stuck("the serial channel is gone"))?;
        self.settle()
    }

    pub fn host_sends(&mut self, message: &Message<'_>) -> io::Result<()> {
        let mut out = vec![0; FRAME_CAPACITY];
        let length = frame::encode(&payload(message), &mut out)
            .map_err(|_| stuck("the message has no frame"))?;
        out.truncate(length);
        self.host(Incoming::Bytes(out))
    }

    pub fn type_line(&mut self, text: &str) -> io::Result<()> {
        let mut bytes = text.as_bytes().to_vec();
        bytes.push(b'\n');
        self.type_bytes(&bytes)
    }

    pub fn type_bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        let _ = self.wires.typed.send(bytes.to_vec());
        self.settle()
    }

    #[must_use]
    pub fn host_heard(&self) -> Vec<Vec<u8>> {
        payloads(&self.serial)
    }

    #[must_use]
    pub fn wifi(&self) -> WifiReading {
        self.system.wifi.get()
    }

    #[must_use]
    pub fn report_host(&self) -> ReportHost {
        ReportHost::carried_by(self.system.carrier.get())
    }

    pub fn link(&mut self, up: bool) -> io::Result<()> {
        self.queue_link(up)?;
        self.settle()
    }

    pub fn queue_radio(&self, up: bool) -> io::Result<()> {
        self.queue_radio_host(self.rig.radio.chosen(), up)
    }

    pub fn queue_radio_host(&self, host: RadioHost, up: bool) -> io::Result<()> {
        self.wires
            .radio_link
            .send((host, up))
            .map_err(|_| stuck("the radio link port is gone"))
    }

    pub fn radio_host(&mut self, host: RadioHost, up: bool) -> io::Result<()> {
        self.queue_radio_host(host, up)?;
        self.settle()
    }

    #[must_use]
    pub fn radio_sent_to(&self, host: RadioHost) -> Vec<Report> {
        self.radio_took
            .iter()
            .filter(|(took, _)| *took == host)
            .map(|(_, report)| *report)
            .collect()
    }

    pub fn radio(&mut self, up: bool) -> io::Result<()> {
        self.queue_radio(up)?;
        self.settle()
    }

    pub fn network(&mut self, up: bool) -> io::Result<()> {
        self.rig.network.set_reachable(up);
        self.settle()
    }

    pub fn broker(&mut self, up: bool) -> io::Result<()> {
        self.rig.broker.set_reachable(up);
        self.settle()
    }

    pub fn assistant(&mut self, status: Status) -> io::Result<()> {
        self.rig.broker.publish_status(status);
        self.settle()
    }

    pub fn answer_radio(&mut self, answer: Result<(), LinkLost>) -> io::Result<()> {
        self.wires
            .radio_answers
            .send(answer)
            .map_err(|_| stuck("the radio link port is gone"))?;
        self.settle()
    }

    pub fn voice(&self, sizes: [i16; 2]) {
        self.rig.microphones.speak(self.rig.clock.now().0, sizes);
    }

    pub fn idle_frames(&self, sizes: [i16; 2]) {
        self.rig.microphones.leave(self.rig.clock.now().0, sizes);
    }

    pub fn answer(&mut self, answer: Result<(), LinkLost>) -> io::Result<()> {
        self.wires
            .answers
            .send(answer)
            .map_err(|_| stuck("the link port is gone"))?;
        self.settle()
    }

    pub fn finger(&self, point: Option<Point>) {
        self.rig
            .controller
            .place(point.map(|point| (LAST - point.x, LAST - point.y)));
    }

    pub fn rest(&mut self, point: Point, duration_us: u64) -> io::Result<()> {
        self.finger(Some(point));
        self.advance_us(duration_us)
    }

    pub fn lift(&mut self) -> io::Result<()> {
        self.finger(None);
        self.advance_us(2 * u64::from(CONTROLLER_PERIOD_US))
    }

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

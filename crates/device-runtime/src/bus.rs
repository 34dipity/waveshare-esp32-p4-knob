use crate::{
    capture::Input,
    pace::{RESTART_PAUSE_US, pause_ms},
    ports::{
        CaptureIo, ClockIo, ControllerFault, ControllerIo, MotionIo, PlaybackFault, PlaybackIo,
        PowerIo, Timebase,
    },
    state::{BusReport, System},
};
use core::convert::Infallible;
use cst9217::{
    ATTEMPTS, REPORT_BYTES, REPORT_EXCHANGE, RESET, Report, ResetStep, START, Step, report,
};
use device_core::{
    app::Event,
    diagnostics::{Answer, BusAnswers, ClockAnswer, CodecPath, MotionAnswer, PowerRegisters},
    input::{
        contact::{ContactSample, Point},
        motion::{Motion, MotionSample},
    },
    power::{Battery, Charge, StateOfCharge},
    time::Micros,
};
use embassy_futures::{
    select::{Either3, select3},
    yield_now,
};
use p4knob_bsp::{
    contact::point,
    timing::{CONTROLLER_PERIOD_US, MOTION, MOTION_PERIOD_US},
};
use pcf85063::{Kept, READ_BYTES, READ_START};

const SECOND_US: u64 = 1_000_000;

const POWER_PERIOD_US: u64 = 2_000_000;

const STEPS_PER_TURN: usize = 8;

async fn walk(codec: &mut impl PlaybackIo, steps: &[es8389::Step]) -> Result<(), PlaybackFault> {
    for (index, step) in steps.iter().enumerate() {
        match *step {
            es8389::Step::Write { register, value } => codec.write(register, value)?,
            es8389::Step::Update {
                register,
                mask,
                value,
            } => {
                let read = codec.read(register)?;
                codec.write(register, es8389::updated(read, mask, value))?;
            }
            es8389::Step::Amplifier { on } => codec.amplify(on),
        }
        if (index + 1) % STEPS_PER_TURN == 0 {
            yield_now().await;
        }
    }
    Ok(())
}

async fn open(codec: &mut impl PlaybackIo) -> Result<(), PlaybackFault> {
    walk(codec, &es8389::OPEN).await?;
    walk(codec, &es8389::FORMAT).await?;
    walk(codec, &es8389::START).await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Output {
    Closed,
    Stopped,
    Running,
}

impl Output {
    async fn serve(&mut self, codec: &mut impl PlaybackIo, wanted: bool) -> CodecPath {
        let walked = match (wanted, *self) {
            (true, Self::Running) | (false, Self::Stopped | Self::Closed) => Ok(()),
            (true, Self::Stopped) => walk(codec, &es8389::START).await,
            (true, Self::Closed) => open(codec).await,
            (false, Self::Running) => walk(codec, &es8389::STOP).await,
        };
        match (walked, wanted, *self) {
            (Ok(()), true, _) => {
                *self = Self::Running;
                CodecPath::Running
            }
            (Ok(()), false, Self::Running) => {
                *self = Self::Stopped;
                CodecPath::Stopped
            }
            (Ok(()), false, Self::Stopped | Self::Closed) => CodecPath::Stopped,
            (Err(PlaybackFault), _, _) => {
                codec.amplify(false);
                *self = Self::Closed;
                CodecPath::Failed
            }
        }
    }

    async fn serve_waiting(&mut self, system: &System, codec: &mut impl PlaybackIo) {
        if let Some(wanted) = system.path_asks.try_take() {
            let path = self.serve(codec, wanted).await;
            system.path_answers.signal(path);
        }
    }
}

struct Peers {
    output: Output,
    input: Input,
    next_power: Micros,
    motion: Option<Sensor>,
    report: BusReport,
    passed: Option<BusReport>,
}

impl Peers {
    async fn serve_until(
        &mut self,
        system: &System,
        time: &impl Timebase,
        bus: &mut (impl PlaybackIo + CaptureIo),
        until: Micros,
    ) {
        loop {
            match select3(
                time.wait_until(until),
                system.path_asks.wait(),
                system.input_asks.wait(),
            )
            .await
            {
                Either3::First(()) => return,
                Either3::Second(wanted) => {
                    let path = self.output.serve(bus, wanted).await;
                    system.path_answers.signal(path);
                }
                Either3::Third(wanted) => {
                    let path = self.input.serve(bus, wanted).await;
                    system.input_answers.signal(path);
                }
            }
        }
    }

    async fn poll(
        &mut self,
        system: &System,
        time: &impl Timebase,
        bus: &mut (impl PowerIo + MotionIo + PlaybackIo + CaptureIo),
    ) {
        self.output.serve_waiting(system, bus).await;
        self.input.serve_waiting(system, bus).await;
        if let Some(motion) = self.motion.as_mut() {
            motion
                .poll(system, time, bus, &mut self.report.answers.motion)
                .await;
        }
        let now = time.now();
        if now < self.next_power {
            return;
        }
        self.next_power = Micros(now.0.saturating_add(POWER_PERIOD_US));
        (self.report.battery, self.report.answers.power) = read_power(bus);
        if self.passed != Some(self.report) {
            self.passed = Some(self.report);
            system.reports.signal(self.report);
        }
    }
}

struct Sensor {
    next: Micros,
    motion: Motion,
}

impl Sensor {
    fn set_up(
        time: &impl Timebase,
        sensor: &mut impl MotionIo,
    ) -> (Option<Self>, Answer<MotionAnswer>) {
        let mut identity = [0];
        if sensor
            .read(qmi8658::IDENTITY_REGISTER, &mut identity)
            .is_err()
        {
            return (None, Answer::Silent);
        }
        let [identity] = identity;
        if identity != qmi8658::IDENTITY {
            return (None, Answer::Foreign(identity));
        }
        let set_up = qmi8658::SETUP
            .into_iter()
            .all(|write| sensor.write(write).is_ok());
        let answer = Answer::Read(MotionAnswer {
            identity,
            set_up,
            sample: None,
        });
        let sensor = set_up.then(|| Self {
            next: time.now(),
            motion: Motion::new(MOTION),
        });
        (sensor, answer)
    }

    async fn poll(
        &mut self,
        system: &System,
        time: &impl Timebase,
        sensor: &mut impl MotionIo,
        answer: &mut Answer<MotionAnswer>,
    ) {
        let now = time.now();
        if now < self.next {
            return;
        }
        let period = u64::from(MOTION_PERIOD_US);
        let due = self.next.0.saturating_add(period);
        self.next = Micros(if due > now.0 {
            due
        } else {
            now.0.saturating_add(period)
        });
        let mut bytes = [0; qmi8658::SAMPLE_BYTES];
        if sensor.read(qmi8658::SAMPLE_START, &mut bytes).is_err() {
            *answer = Answer::Silent;
            return;
        }
        let qmi8658::Sample { x, y, z } = qmi8658::sample(bytes);
        *answer = Answer::Read(MotionAnswer {
            identity: qmi8658::IDENTITY,
            set_up: true,
            sample: Some([x, y, z]),
        });
        let (motion, moved) = self.motion.sample(MotionSample { at: now, x, y, z });
        self.motion = motion;
        if moved {
            system.events.send(Event::Motion(now)).await;
        }
    }
}

fn read_power(power: &mut impl PowerIo) -> (Battery, Answer<PowerRegisters>) {
    let mut values = [0; axp2101::REGISTERS.len()];
    for (value, register) in values.iter_mut().zip(axp2101::REGISTERS) {
        let Ok(read) = power.read(register) else {
            return (Battery::Unread, Answer::Silent);
        };
        *value = read;
    }
    let [identity, status_1, status_2, percent] = values;
    let registers = Answer::Read(PowerRegisters {
        identity,
        status_1,
        status_2,
        percent,
    });
    match axp2101::read(values) {
        Ok(axp2101::Reading::Absent) => (Battery::Absent, registers),
        Ok(axp2101::Reading::Present { percent, charge }) => (
            StateOfCharge::new(percent).map_or(Battery::Unread, |level| Battery::Present {
                level,
                charge: match charge {
                    axp2101::Charge::Charging => Charge::Charging,
                    axp2101::Charge::Charged => Charge::Charged,
                    axp2101::Charge::Discharging => Charge::Discharging,
                    axp2101::Charge::Idle => Charge::Idle,
                },
            }),
            registers,
        ),
        Err(axp2101::PowerFault::Identity(identity)) => {
            (Battery::Unread, Answer::Foreign(identity))
        }
        Err(axp2101::PowerFault::Percent(_)) => (Battery::Unread, registers),
    }
}

async fn keep_time(
    system: &System,
    time: &impl Timebase,
    clock: &mut impl ClockIo,
) -> Answer<ClockAnswer> {
    let Some(registers) = read_clock(clock) else {
        return Answer::Silent;
    };
    if let Ok(kept) = pcf85063::read(&registers) {
        let at = time.now();
        system
            .events
            .send(Event::Time {
                seconds: kept.seconds,
                offset_minutes: kept.offset_minutes,
                at,
            })
            .await;
    }
    clock_answer(&registers)
}

fn read_clock(clock: &mut impl ClockIo) -> Option<[u8; READ_BYTES]> {
    let mut registers = [0; READ_BYTES];
    (clock.write(&[READ_START]).is_ok() && clock.read(&mut registers).is_ok()).then_some(registers)
}

const fn clock_answer(registers: &[u8; READ_BYTES]) -> Answer<ClockAnswer> {
    Answer::Read(ClockAnswer {
        stopped: pcf85063::oscillator_stopped(registers),
        free_byte: pcf85063::free_byte(registers),
    })
}

fn write_owed(
    system: &System,
    time: &impl Timebase,
    clock: &mut impl ClockIo,
) -> Option<Answer<ClockAnswer>> {
    let (kept, arrived) = system.clock_writes.try_take()?;
    let moved = Kept {
        seconds: kept.seconds + time.now().forward_since(arrived) / SECOND_US,
        ..kept
    };
    let bytes = pcf85063::write(moved).ok()?;
    if clock.write(&bytes).is_err() {
        return Some(Answer::Silent);
    }
    Some(read_clock(clock).map_or(Answer::Silent, |registers| clock_answer(&registers)))
}

const START_ANSWER_BYTES: usize = 12;

enum Reading {
    Rests(Point),
    Lifted,
    Unreadable,
}

async fn exchange(
    controller: &mut impl ControllerIo,
    time: &impl Timebase,
    steps: &[Step],
    answers: &mut [u8],
) -> Result<(), ControllerFault> {
    let mut filled = 0;
    for step in steps {
        match *step {
            Step::Wait { ms } => pause_ms(time, ms).await,
            Step::Write(bytes) => controller.write(&bytes)?,
            Step::Read { length } => {
                let end = filled + usize::from(length);
                controller.read(answers.get_mut(filled..end).ok_or(ControllerFault)?)?;
                filled = end;
            }
        }
    }
    Ok(())
}

async fn start(
    controller: &mut impl ControllerIo,
    time: &impl Timebase,
) -> Result<(), ControllerFault> {
    for step in RESET {
        match step {
            ResetStep::Line { asserted } => controller.reset(asserted)?,
            ResetStep::Wait { ms } => pause_ms(time, ms).await,
        }
    }
    exchange(controller, time, &START, &mut [0; START_ANSWER_BYTES]).await
}

async fn read(controller: &mut impl ControllerIo, time: &impl Timebase) -> Reading {
    let mut bytes = [0; REPORT_BYTES];
    if exchange(controller, time, &REPORT_EXCHANGE, &mut bytes)
        .await
        .is_err()
    {
        return Reading::Unreadable;
    }
    match report(&bytes) {
        Ok(Report::Contact { x, y }) => point(x, y).map_or(Reading::Unreadable, Reading::Rests),
        Ok(Report::Released) => Reading::Lifted,
        Err(_) => Reading::Unreadable,
    }
}

async fn follow(
    system: &System,
    time: &impl Timebase,
    controller: &mut (impl ControllerIo + ClockIo + PowerIo + MotionIo + PlaybackIo + CaptureIo),
    peers: &mut Peers,
) {
    let mut resting = false;
    let mut unreadable = 0_u8;
    let mut next = time.now();
    loop {
        next = Micros(next.0.saturating_add(u64::from(CONTROLLER_PERIOD_US)));
        time.wait_until(next).await;
        let reading = read(controller, time).await;
        if let Some(clock) = write_owed(system, time, controller) {
            peers.report.answers.clock = clock;
        }
        peers.poll(system, time, controller).await;
        let at = time.now();
        if at > next {
            next = at;
        }
        match reading {
            Reading::Rests(point) => {
                unreadable = 0;
                resting = true;
                let contact = Some(point);
                system
                    .events
                    .send(Event::Contact(ContactSample { at, contact }))
                    .await;
            }
            Reading::Lifted => {
                unreadable = 0;
                if resting {
                    resting = false;
                    let contact = None;
                    system
                        .events
                        .send(Event::Contact(ContactSample { at, contact }))
                        .await;
                }
            }
            Reading::Unreadable => {
                unreadable += 1;
                if unreadable >= ATTEMPTS {
                    if resting {
                        system.events.send(Event::ContactLost(at)).await;
                    }
                    return;
                }
            }
        }
    }
}

pub async fn bus_task(
    system: &System,
    time: &impl Timebase,
    mut bus: impl ControllerIo + ClockIo + PowerIo + MotionIo + PlaybackIo + CaptureIo,
) -> Infallible {
    let clock = keep_time(system, time, &mut bus).await;
    let (motion, answer) = Sensor::set_up(time, &mut bus);
    let mut peers = Peers {
        output: Output::Closed,
        input: Input::Closed,
        next_power: time.now(),
        motion,
        report: BusReport {
            battery: Battery::Unread,
            answers: BusAnswers {
                power: Answer::Unread,
                motion: answer,
                clock,
            },
        },
        passed: None,
    };
    loop {
        if start(&mut bus, time).await.is_ok() {
            follow(system, time, &mut bus, &mut peers).await;
        } else {
            let until = Micros(time.now().0.saturating_add(RESTART_PAUSE_US));
            peers.serve_until(system, time, &mut bus, until).await;
        }
        if let Some(clock) = write_owed(system, time, &mut bus) {
            peers.report.answers.clock = clock;
        }
        peers.poll(system, time, &mut bus).await;
    }
}

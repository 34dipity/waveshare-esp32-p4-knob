use crate::{
    pace::pause,
    ports::{AudioIo, Timebase},
    state::System,
};
use core::convert::Infallible;
use device_core::{
    diagnostics::{AudioCounters, CodecPath, MicrophoneReading, loudest},
    settings::Sound,
    sound::{Cue, Voice},
    time::Micros,
};
use embassy_futures::select::{Either, Either4, select, select4};
use p4knob_bsp::audio::{
    LISTEN_PERIOD_MS, RAMP_SAMPLES, SAMPLE_HZ, STREAM_BUFFER_FRAMES, STREAM_BUFFERS, STREAM_LAG_MS,
    sound,
};

const CHUNK: usize = 160;
const RETRY_US: u64 = 2_000;
const STALL_US: u64 = 1_000_000;
const SECOND_US: u64 = 1_000_000;

fn tally(system: &System, change: impl FnOnce(&mut AudioCounters)) {
    let mut counters = system.audio.get();
    change(&mut counters);
    system.audio.set(counters);
}

async fn ask(system: &System, wanted: bool) -> CodecPath {
    system.path_answers.reset();
    system.path_asks.signal(wanted);
    let path = system.path_answers.wait().await;
    tally(system, |counters| counters.path = Some(path));
    path
}

enum Outcome {
    Played,
    Refused,
    Dropped,
}

struct Player {
    running: bool,
    ends: Micros,
}

impl Player {
    async fn sound(
        &mut self,
        system: &System,
        time: &impl Timebase,
        audio: &mut impl AudioIo,
        cue: Cue,
    ) {
        let outcome = self.play(system, time, audio, cue).await;
        tally(system, |counters| {
            let count = match outcome {
                Outcome::Played => &mut counters.sounds,
                Outcome::Refused => &mut counters.refused,
                Outcome::Dropped => &mut counters.dropped,
            };
            *count = count.saturating_add(1);
        });
    }

    async fn play(
        &mut self,
        system: &System,
        time: &impl Timebase,
        audio: &mut impl AudioIo,
        cue: Cue,
    ) -> Outcome {
        if !self.running {
            self.running = ask(system, true).await == CodecPath::Running;
        }
        if !self.running {
            return Outcome::Refused;
        }
        let (tones, peak) = sound(cue);
        let mut voice = Voice::new(tones, SAMPLE_HZ, peak, RAMP_SAMPLES);
        let mut buffer = [0_i16; CHUNK];
        let mut progress = time.now();
        loop {
            let filled = voice.fill(&mut buffer);
            let mut left = buffer.get(..filled).unwrap_or_default();
            if left.is_empty() {
                return Outcome::Played;
            }
            while !left.is_empty() {
                let taken = audio.play(left).min(left.len());
                let now = time.now();
                if taken == 0 {
                    if now.forward_since(progress) >= STALL_US {
                        return Outcome::Dropped;
                    }
                    pause(time, RETRY_US).await;
                    continue;
                }
                left = left.get(taken..).unwrap_or_default();
                progress = now;
                let from = self.ends.0.max(now.0);
                self.ends =
                    Micros(from.saturating_add(taken as u64 * SECOND_US / u64::from(SAMPLE_HZ)));
            }
        }
    }

    async fn start(&mut self, system: &System) {
        if !self.running {
            self.running = ask(system, true).await == CodecPath::Running;
        }
    }

    async fn stop(&mut self, system: &System, time: &impl Timebase) {
        if self.running {
            let lag_us = u64::from(STREAM_LAG_MS) * 1_000;
            time.wait_until(Micros(self.ends.0.saturating_add(lag_us)))
                .await;
            self.running = ask(system, false).await == CodecPath::Running;
        }
    }
}

const DRAIN_FRAMES: usize = STREAM_BUFFER_FRAMES as usize;

async fn ask_input(system: &System, wanted: bool) {
    system.input_answers.reset();
    system.input_asks.signal(wanted);
    let path = system.input_answers.wait().await;
    system.microphones.set(MicrophoneReading {
        path: Some(path),
        ..system.microphones.get()
    });
}

fn drain(system: &System, audio: &mut impl AudioIo) {
    let mut frames = [[0_i16; 2]; DRAIN_FRAMES];
    for _ in 0..=STREAM_BUFFERS {
        let given = audio.listen(&mut frames).min(frames.len());
        let Some(peaks) = frames.get(..given).and_then(loudest) else {
            return;
        };
        system
            .microphones
            .set(system.microphones.get().with_peaks(peaks));
        if given < frames.len() {
            return;
        }
    }
}

fn discard(audio: &mut impl AudioIo) {
    let mut frames = [[0_i16; 2]; DRAIN_FRAMES];
    for _ in 0..=STREAM_BUFFERS {
        if audio.listen(&mut frames) < frames.len() {
            return;
        }
    }
}

struct Listener {
    wanted: bool,
    next: Micros,
}

impl Listener {
    async fn event(&self, system: &System, time: &impl Timebase) -> Option<bool> {
        if !self.wanted {
            return Some(system.listening.wait().await);
        }
        match select(system.listening.wait(), time.wait_until(self.next)).await {
            Either::First(wanted) => Some(wanted),
            Either::Second(()) => None,
        }
    }

    async fn follow(
        &mut self,
        system: &System,
        time: &impl Timebase,
        audio: &mut impl AudioIo,
        event: Option<bool>,
    ) {
        let period_us = u64::from(LISTEN_PERIOD_MS) * 1_000;
        match event {
            Some(wanted) if wanted != self.wanted => {
                self.wanted = wanted;
                ask_input(system, wanted).await;
                if wanted {
                    discard(audio);
                }
                self.next = Micros(time.now().0.saturating_add(period_us));
            }
            Some(_) => {}
            None => {
                drain(system, audio);
                self.next = Micros(self.next.0.max(time.now().0).saturating_add(period_us));
            }
        }
    }
}

pub async fn audio_task(
    system: &System,
    time: &impl Timebase,
    mut audio: impl AudioIo,
    sound: Sound,
) -> Infallible {
    let mut on = sound != Sound::Off;
    let mut player = Player {
        running: false,
        ends: time.now(),
    };
    let mut listener = Listener {
        wanted: false,
        next: time.now(),
    };
    if on {
        player.start(system).await;
    }
    loop {
        let event = select4(
            system.sound_signal.wait(),
            system.sound_tick.wait(),
            system.sounds.wait(),
            listener.event(system, time),
        )
        .await;
        let changed = match event {
            Either4::Third(sound) => Some(sound),
            Either4::First(()) | Either4::Second(_) => system.sounds.try_take(),
            Either4::Fourth(_) => None,
        };
        if let Some(sound) = changed {
            on = sound != Sound::Off;
        }
        match event {
            Either4::First(()) => {
                player.sound(system, time, &mut audio, Cue::Signal).await;
                system.sound_tick.reset();
            }
            Either4::Second(loudness) => {
                player
                    .sound(system, time, &mut audio, Cue::Tick(loudness))
                    .await;
            }
            Either4::Third(_) => {
                if on {
                    player.start(system).await;
                }
            }
            Either4::Fourth(listened) => {
                listener.follow(system, time, &mut audio, listened).await;
            }
        }
        if !on {
            player.stop(system, time).await;
        }
    }
}

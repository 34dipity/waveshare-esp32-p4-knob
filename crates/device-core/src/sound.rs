#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loudness {
    Soft,
    Medium,
    Loud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Tick(Loudness),
    Signal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tone {
    pub hz: u16,
    pub ms: u16,
}

const TURN: u64 = 1 << 32;
const CREST: i64 = 1 << 15;

fn samples_of(tone: Tone, sample_hz: u32) -> u32 {
    let samples = u64::from(tone.ms) * u64::from(sample_hz) / 1_000;
    u32::try_from(samples).unwrap_or(u32::MAX)
}

const fn step(hz: u16, sample_hz: u32) -> u32 {
    if sample_hz == 0 {
        return 0;
    }
    (hz as u64 * TURN / sample_hz as u64) as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Voice<'a> {
    tones: &'a [Tone],
    sample_hz: u32,
    peak: i16,
    ramp: u32,
    tone: usize,
    place: u32,
    phase: u32,
}

impl<'a> Voice<'a> {
    #[must_use]
    pub const fn new(tones: &'a [Tone], sample_hz: u32, peak: i16, ramp: u32) -> Self {
        Self {
            tones,
            sample_hz,
            peak,
            ramp,
            tone: 0,
            place: 0,
            phase: 0,
        }
    }

    #[must_use]
    pub fn length(tones: &[Tone], sample_hz: u32) -> u32 {
        tones.iter().fold(0, |total, tone| {
            total.saturating_add(samples_of(*tone, sample_hz))
        })
    }

    pub fn fill(&mut self, samples: &mut [i16]) -> usize {
        let mut written = 0;
        for slot in samples.iter_mut() {
            let Some(sample) = self.next() else {
                break;
            };
            *slot = sample;
            written += 1;
        }
        written
    }

    fn next(&mut self) -> Option<i16> {
        loop {
            let tone = *self.tones.get(self.tone)?;
            let total = samples_of(tone, self.sample_hz);
            if self.place < total {
                let sample = self.sample(total);
                self.place += 1;
                self.phase = self.phase.wrapping_add(step(tone.hz, self.sample_hz));
                return Some(sample);
            }
            self.tone += 1;
            self.place = 0;
            self.phase = 0;
        }
    }

    fn sample(&self, total: u32) -> i16 {
        let turn = i64::from(self.phase >> 16);
        let (wave, half) = (turn / CREST, turn % CREST);
        let height = 4 * half * (CREST - half) / CREST;
        let (rise, ramp) = if self.ramp == 0 {
            (1, 1)
        } else {
            let edge = self.place.min(total - 1 - self.place);
            (i64::from(edge.min(self.ramp)), i64::from(self.ramp))
        };
        let size = i64::from(self.peak) * height * rise / (CREST * ramp);
        let value = if wave == 0 { size } else { -size };
        value.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16
    }
}

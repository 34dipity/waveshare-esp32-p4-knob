use crate::haptics::{SIGNAL_PULSE, SIGNAL_REST_MS};
use device_core::sound::{Cue, Loudness, Tone};

pub const SAMPLE_HZ: u32 = 16_000;
pub const SAMPLE_BITS: u8 = 16;
pub const MASTER_CLOCK_MULTIPLE: u16 = 256;
pub const STREAM_LAG_MS: u16 = 100;
pub const STREAM_CHANNELS: usize = 2;
const SAMPLE_BYTES: usize = size_of::<i16>();
pub const FRAME_BYTES: usize = size_of::<[i16; STREAM_CHANNELS]>();
pub const STREAM_BUFFERS: u32 = 8;
pub const STREAM_BUFFER_FRAMES: u32 = 160;

const _: () = assert!(SAMPLE_BITS as u32 == i16::BITS);
pub const RAMP_SAMPLES: u32 = 16;

const PITCH_HZ: u16 = 2_000;
const SIGNAL_REST: Tone = Tone {
    hz: 0,
    ms: SIGNAL_PULSE.brake_ms + SIGNAL_REST_MS,
};
const SIGNAL_TONE: Tone = Tone {
    hz: PITCH_HZ,
    ms: SIGNAL_PULSE.spin_ms,
};

pub const TICK: [Tone; 1] = [Tone {
    hz: PITCH_HZ,
    ms: 6,
}];
pub const SIGNAL: [Tone; 5] = [
    SIGNAL_TONE,
    SIGNAL_REST,
    SIGNAL_TONE,
    SIGNAL_REST,
    SIGNAL_TONE,
];
pub const SIGNAL_LOUDNESS: Loudness = Loudness::Loud;

#[must_use]
pub const fn peak(loudness: Loudness) -> i16 {
    match loudness {
        Loudness::Soft => 2_000,
        Loudness::Medium => 5_000,
        Loudness::Loud => 12_000,
    }
}

pub fn frames(samples: &[i16], bytes: &mut [u8]) -> usize {
    let (whole, _) = bytes.as_chunks_mut::<FRAME_BYTES>();
    let mut packed = 0;
    for (sample, frame) in samples.iter().zip(whole) {
        let (channels, _) = frame.as_chunks_mut::<SAMPLE_BYTES>();
        for channel in channels {
            *channel = sample.to_le_bytes();
        }
        packed += 1;
    }
    packed
}

pub const LISTEN_PERIOD_MS: u32 = 40;

pub fn unpack(bytes: &[u8], frames: &mut [[i16; 2]]) -> usize {
    let (whole, _) = bytes.as_chunks::<FRAME_BYTES>();
    let mut unpacked = 0;
    for (frame, place) in whole.iter().zip(frames.iter_mut()) {
        let (channels, _) = frame.as_chunks::<SAMPLE_BYTES>();
        for (channel, sample) in channels.iter().zip(place.iter_mut()) {
            *sample = i16::from_le_bytes(*channel);
        }
        unpacked += 1;
    }
    unpacked
}

#[must_use]
pub const fn sound(cue: Cue) -> (&'static [Tone], i16) {
    match cue {
        Cue::Tick(loudness) => (&TICK, peak(loudness)),
        Cue::Signal => (&SIGNAL, peak(SIGNAL_LOUDNESS)),
    }
}

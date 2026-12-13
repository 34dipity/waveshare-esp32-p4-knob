use device_core::sound::{Tone, Voice};
use std::f64::consts::TAU;

const RATE: u32 = 16_000;
const PEAK: i16 = 5_000;
const RAMP: u32 = 16;

const MOST_FILLS: usize = 10_000;

fn samples(tones: &[Tone], rate: u32, peak: i16, ramp: u32, chunk: usize) -> Vec<i16> {
    let mut voice = Voice::new(tones, rate, peak, ramp);
    let mut all = Vec::new();
    let mut buffer = [0_i16; 256];
    let mut fills = 0;
    loop {
        let written = voice.fill(&mut buffer[..chunk]);
        if written == 0 {
            return all;
        }
        all.extend_from_slice(&buffer[..written]);
        fills += 1;
        assert!(
            fills < MOST_FILLS,
            "the voice wrote {} samples and never ended",
            all.len()
        );
    }
}

fn tone(hz: u16, ms: u16) -> Vec<i16> {
    samples(&[Tone { hz, ms }], RATE, PEAK, RAMP, 160)
}

#[test]
fn a_tone_has_as_many_samples_as_its_time_at_the_sample_rate() {
    assert_eq!(tone(2_000, 6).len(), 96);
    assert_eq!(tone(1_000, 200).len(), 3_200);
    assert_eq!(tone(2_000, 0).len(), 0);
    assert_eq!(
        samples(&[Tone { hz: 440, ms: 10 }], 48_000, PEAK, RAMP, 160).len(),
        480
    );
    assert_eq!(
        Voice::length(
            &[
                Tone { hz: 2_000, ms: 6 },
                Tone { hz: 0, ms: 4 },
                Tone { hz: 1_000, ms: 10 },
            ],
            RATE
        ),
        96 + 64 + 160
    );
}

#[test]
fn a_tone_begins_and_ends_at_zero() {
    for (hz, ms) in [(2_000, 6), (1_000, 200), (3_200, 5), (440, 37)] {
        let tone = tone(hz, ms);
        assert_eq!(tone.first(), Some(&0), "{hz} Hz for {ms} ms");
        assert_eq!(tone.last(), Some(&0), "{hz} Hz for {ms} ms");
    }
}

#[test]
fn a_tone_stays_inside_its_peak_and_reaches_it() {
    for (hz, ms) in [(2_000, 6), (1_000, 200), (500, 40), (4_000, 20)] {
        let tone = tone(hz, ms);
        let loudest = tone.iter().map(|sample| sample.unsigned_abs()).max();
        assert!(
            tone.iter()
                .all(|sample| sample.unsigned_abs() <= PEAK.unsigned_abs()),
            "{hz} Hz for {ms} ms leaves its peak"
        );
        assert_eq!(loudest, Some(PEAK.unsigned_abs()), "{hz} Hz for {ms} ms");
    }
}

#[test]
fn a_tone_follows_a_sine_of_its_pitch_between_its_ramps() {
    for hz in [500_u16, 1_000, 2_000] {
        let tone = tone(hz, 50);
        let ramp = RAMP as usize;
        for (index, sample) in tone.iter().enumerate().take(tone.len() - ramp).skip(ramp) {
            let turns = f64::from(hz) * index as f64 / f64::from(RATE);
            let sine = f64::from(PEAK) * (TAU * turns).sin();
            let apart = (f64::from(*sample) - sine).abs();
            assert!(
                apart <= 0.06 * f64::from(PEAK) + 1.0,
                "{hz} Hz at sample {index}: {sample} lies {apart} from {sine}"
            );
        }
    }
}

#[test]
fn a_tone_rises_and_falls_in_even_steps_over_its_ramp() {
    let tone = samples(&[Tone { hz: 4_000, ms: 20 }], RATE, PEAK, RAMP, 160);
    let crests: Vec<i32> = tone
        .iter()
        .skip(1)
        .step_by(4)
        .map(|&sample| i32::from(sample))
        .collect();
    for (index, crest) in crests.iter().take(4).enumerate() {
        let position = 1 + 4 * i32::try_from(index).unwrap_or(i32::MAX);
        assert_eq!(*crest, i32::from(PEAK) * position / 16, "crest {index}");
    }
    assert_eq!(crests.get(4), Some(&i32::from(PEAK)));
    let last = tone.len() - 1;
    for back in [2_usize, 4, 6, 10, 14] {
        let sample = i32::from(tone[last - back]).abs();
        let position = i32::try_from(back).unwrap_or(i32::MAX);
        assert_eq!(
            sample,
            i32::from(PEAK) * position / 16,
            "{back} before the end"
        );
    }
}

#[test]
fn a_short_tone_ramps_to_its_middle() {
    let tone = samples(&[Tone { hz: 4_000, ms: 1 }], RATE, PEAK, RAMP, 160);
    assert_eq!(tone.len(), 16);
    assert_eq!(tone.first(), Some(&0));
    assert_eq!(tone.last(), Some(&0));
    assert!(
        tone.iter()
            .all(|sample| sample.unsigned_abs() <= PEAK.unsigned_abs())
    );
    assert!(tone.iter().any(|&sample| sample != 0));
}

#[test]
fn a_rest_is_silent_and_keeps_its_time() {
    let rest = tone(0, 10);
    assert_eq!(rest.len(), 160);
    assert!(rest.iter().all(|&sample| sample == 0));
}

#[test]
fn tones_follow_each_other_and_each_starts_its_own_wave() {
    let row = [
        Tone { hz: 2_000, ms: 6 },
        Tone { hz: 0, ms: 4 },
        Tone { hz: 2_000, ms: 6 },
    ];
    let all = samples(&row, RATE, PEAK, RAMP, 160);
    assert_eq!(all.len(), 96 + 64 + 96);
    assert_eq!(all[..96], tone(2_000, 6)[..]);
    assert!(all[96..160].iter().all(|&sample| sample == 0));
    assert_eq!(all[160..], tone(2_000, 6)[..]);

    let uneven = [
        Tone { hz: 440, ms: 5 },
        Tone { hz: 0, ms: 4 },
        Tone { hz: 440, ms: 5 },
        Tone { hz: 2_000, ms: 6 },
    ];
    let all = samples(&uneven, RATE, PEAK, 0, 160);
    assert_eq!(all.len(), 80 + 64 + 80 + 96);
    let first = samples(&[Tone { hz: 440, ms: 5 }], RATE, PEAK, 0, 160);
    assert!(first.last().is_some_and(|&last| last != 0));
    assert_eq!(all[..80], first[..]);
    assert!(all[80..144].iter().all(|&sample| sample == 0));
    assert_eq!(all[144..224], first[..]);
    assert_eq!(
        all[224..],
        samples(&[Tone { hz: 2_000, ms: 6 }], RATE, PEAK, 0, 160)[..]
    );
}

#[test]
fn chunks_of_any_size_give_the_same_samples() {
    let row = [
        Tone { hz: 1_000, ms: 30 },
        Tone { hz: 0, ms: 7 },
        Tone { hz: 3_200, ms: 5 },
    ];
    let whole = samples(&row, RATE, PEAK, RAMP, 256);
    for chunk in [1, 7, 96, 160, 255] {
        assert_eq!(samples(&row, RATE, PEAK, RAMP, chunk), whole, "{chunk}");
    }
}

#[test]
fn a_voice_without_a_tone_a_peak_or_a_rate_gives_silence_or_nothing() {
    assert!(samples(&[], RATE, PEAK, RAMP, 160).is_empty());
    let quiet = samples(&[Tone { hz: 2_000, ms: 6 }], RATE, 0, RAMP, 160);
    assert_eq!(quiet.len(), 96);
    assert!(quiet.iter().all(|&sample| sample == 0));
    assert!(samples(&[Tone { hz: 2_000, ms: 6 }], 0, PEAK, RAMP, 160).is_empty());
    let mut voice = Voice::new(&[Tone { hz: 2_000, ms: 6 }], RATE, PEAK, RAMP);
    assert_eq!(voice.fill(&mut []), 0);
    assert_eq!(voice.fill(&mut [0; 200]), 96);
    assert_eq!(voice.fill(&mut [0; 200]), 0);
}

#[test]
fn a_tone_without_a_ramp_starts_at_its_wave() {
    let tone = samples(&[Tone { hz: 4_000, ms: 1 }], RATE, PEAK, 0, 160);
    assert_eq!(tone[..4], [0, PEAK, 0, -PEAK]);
}

#[test]
fn the_extreme_tones_overflow_nothing() {
    for (rate, hz) in [(48_000_u32, u16::MAX), (8_000, 1), (16_000, 8_000)] {
        let row = [Tone { hz, ms: 2_000 }];
        for peak in [i16::MAX, i16::MIN, -1] {
            let all = samples(&row, rate, peak, u32::MAX, 256);
            assert_eq!(all.len(), usize::try_from(rate).unwrap_or(0) * 2);
            assert!(
                all.iter()
                    .all(|sample| sample.unsigned_abs() <= peak.unsigned_abs())
            );
        }
    }
}

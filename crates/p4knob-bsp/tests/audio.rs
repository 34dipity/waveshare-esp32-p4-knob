use device_core::sound::{Cue, Loudness, Tone, Voice};
use p4knob_bsp::{
    audio::{
        FRAME_BYTES, LISTEN_PERIOD_MS, MASTER_CLOCK_MULTIPLE, RAMP_SAMPLES, SAMPLE_BITS, SAMPLE_HZ,
        SIGNAL, SIGNAL_LOUDNESS, STREAM_BUFFER_FRAMES, STREAM_BUFFERS, STREAM_CHANNELS,
        STREAM_LAG_MS, TICK, frames, peak, sound, unpack,
    },
    haptics::{SIGNAL_PULSE, SIGNAL_PULSES, SIGNAL_REST_MS},
    pins::{AUDIO_BIT_CLOCK, AUDIO_DATA_IN, AUDIO_DATA_OUT, AUDIO_MASTER_CLOCK, AUDIO_WORD_SELECT},
    timing::TUNING,
};

const PERIPHERALS: &str = include_str!(
    "../../../.agents/skills/waveshare-esp32-p4-knob/references/upstream/boards/boards/esp32_p4_knob_touch_amoled_1_75/board_peripherals.yaml"
);

fn stream() -> &'static str {
    PERIPHERALS
        .split("- name: i2s_audio_out")
        .nth(1)
        .and_then(|rest| rest.split("- name:").next())
        .unwrap_or_default()
}

fn number_after(text: &str, key: &str) -> Option<u32> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix(key)?.trim().parse().ok())
}

const LOUDNESSES: [Loudness; 3] = [Loudness::Soft, Loudness::Medium, Loudness::Loud];

#[test]
fn the_stream_takes_the_format_of_the_peripheral_definition() {
    assert!(!stream().is_empty(), "the definition names the stream");
    assert_eq!(number_after(stream(), "sample_rate_hz:"), Some(SAMPLE_HZ));
    assert_eq!(
        number_after(stream(), "data_bit_width:"),
        Some(u32::from(SAMPLE_BITS))
    );
    assert_eq!(
        number_after(stream(), "mclk_multiple:"),
        Some(u32::from(MASTER_CLOCK_MULTIPLE))
    );
    assert!(stream().contains("slot_mode: \"I2S_SLOT_MODE_STEREO\""));
    assert!(stream().contains("slot_mask: \"I2S_STD_SLOT_BOTH\""));
    assert_eq!(
        number_after(stream(), "ws_width:"),
        Some(u32::from(SAMPLE_BITS)),
        "the word select holds each level for one sample"
    );
    assert_eq!(STREAM_CHANNELS, 2, "a stereo stream fills both slots");
    assert_eq!(FRAME_BYTES * 8, STREAM_CHANNELS * usize::from(SAMPLE_BITS));
}

#[test]
fn the_ring_of_the_stream_plays_no_longer_than_the_stream_lag() {
    let frames = STREAM_BUFFERS * STREAM_BUFFER_FRAMES;
    assert_eq!(frames * 1_000 % SAMPLE_HZ, 0, "the ring plays whole ms");
    let ring_ms = frames * 1_000 / SAMPLE_HZ;
    assert!(ring_ms <= u32::from(STREAM_LAG_MS), "{ring_ms} ms");
    assert!(ring_ms > 0);
}

#[test]
fn a_frame_holds_its_sample_on_both_channels_with_the_low_byte_first() {
    let mut bytes = [0xAA_u8; 8];
    assert_eq!(frames(&[0x1234, -2], &mut bytes), 2);
    assert_eq!(bytes, [0x34, 0x12, 0x34, 0x12, 0xFE, 0xFF, 0xFE, 0xFF]);
}

#[test]
fn a_drain_of_the_input_channel_comes_before_its_queue_fills() {
    let queued_ms = (STREAM_BUFFERS - 1) * STREAM_BUFFER_FRAMES * 1_000 / SAMPLE_HZ;
    assert_eq!(queued_ms, 70);
    assert!(
        LISTEN_PERIOD_MS * 3 / 2 <= queued_ms,
        "a drain {LISTEN_PERIOD_MS} ms after the last one leaves half a period of the queue free"
    );
    assert_ne!(LISTEN_PERIOD_MS, 0, "a drain waits between two runs");
}

#[test]
fn an_unpacked_frame_gives_the_left_and_the_right_sample_with_the_low_byte_first() {
    let mut out = [[7_i16; 2]; 3];
    assert_eq!(
        unpack(&[0x34, 0x12, 0xFE, 0xFF, 0x00, 0x80, 0xFF, 0x7F], &mut out),
        2
    );
    assert_eq!(out, [[0x1234, -2], [i16::MIN, i16::MAX], [7, 7]]);
}

#[test]
fn the_unpacking_ends_at_the_last_whole_frame_or_at_the_last_place() {
    let mut one = [[0_i16; 2]; 1];
    assert_eq!(unpack(&[1, 0, 2, 0, 3, 0, 4, 0], &mut one), 1, "one place");
    assert_eq!(one, [[1, 2]]);
    let mut many = [[9_i16; 2]; 4];
    assert_eq!(
        unpack(&[1, 0, 2, 0, 3, 0], &mut many),
        1,
        "a part of a frame"
    );
    assert_eq!(many, [[1, 2], [9, 9], [9, 9], [9, 9]]);
    assert_eq!(unpack(&[], &mut many), 0);
}

#[test]
fn the_packing_ends_at_the_last_sample_or_at_the_last_whole_frame() {
    let mut short = [0xAA_u8; 10];
    assert_eq!(frames(&[1, 2, 3], &mut short), 2);
    assert_eq!(short, [1, 0, 1, 0, 2, 0, 2, 0, 0xAA, 0xAA]);
    let mut long = [0xAA_u8; 12];
    assert_eq!(frames(&[-1], &mut long), 1);
    assert_eq!(long[..4], [0xFF; 4]);
    assert_eq!(long[4..], [0xAA; 8], "the bytes behind the frame stay");
    assert_eq!(frames(&[], &mut long), 0);
    assert_eq!(long[..4], [0xFF; 4], "no sample changes no byte");
    assert_eq!(frames(&[7], &mut [0_u8; 3]), 0);
}

#[test]
fn the_stream_wires_are_the_pins_of_the_peripheral_definition() {
    for (key, wire) in [
        ("mclk:", AUDIO_MASTER_CLOCK),
        ("bclk:", AUDIO_BIT_CLOCK),
        ("ws:", AUDIO_WORD_SELECT),
        ("dout:", AUDIO_DATA_OUT),
        ("din:", AUDIO_DATA_IN),
    ] {
        assert_eq!(
            number_after(stream(), key),
            Some(u32::from(wire.pin.number())),
            "{}",
            wire.name
        );
    }
}

#[test]
fn each_louder_value_has_a_higher_peak_and_the_loudest_keeps_half_the_scale_free() {
    let peaks = LOUDNESSES.map(peak);
    assert!(peaks[0] > 0);
    assert!(peaks.windows(2).all(|pair| pair[0] < pair[1]), "{peaks:?}");
    assert!(peaks[2] <= i16::MAX / 2, "{peaks:?}");
}

#[test]
fn the_tick_is_one_tone_that_ends_before_the_next_detent_can_step() {
    let [tone] = TICK;
    assert!(tone.hz > 0);
    let spacing_ms = TUNING.knob.spacing_us / 1_000;
    assert!(u32::from(tone.ms) < spacing_ms, "{} ms", tone.ms);
    assert!(Voice::length(&TICK, SAMPLE_HZ) > 2 * RAMP_SAMPLES);
}

#[test]
fn the_signal_starts_one_tone_with_each_pulse_of_the_motor_signal() {
    let tones: Vec<Tone> = SIGNAL.iter().copied().filter(|tone| tone.hz > 0).collect();
    assert_eq!(tones.len(), usize::from(SIGNAL_PULSES));
    let period_ms = SIGNAL_PULSE.spin_ms + SIGNAL_PULSE.brake_ms + SIGNAL_REST_MS;
    for pair in SIGNAL.chunks(2) {
        let tone = pair[0];
        assert!(tone.hz > 0, "a tone leads each pair");
        assert_eq!(
            tone.ms, SIGNAL_PULSE.spin_ms,
            "a tone lasts as long as a spin"
        );
        if let Some(rest) = pair.get(1) {
            assert_eq!(rest.hz, 0, "a rest follows each tone but the last");
            assert_eq!(tone.ms + rest.ms, period_ms);
        }
    }
    assert_eq!(SIGNAL.last().map(|tone| tone.hz > 0), Some(true));
}

#[test]
fn every_pitch_lies_below_half_the_sample_rate_and_every_tone_holds_both_ramps() {
    for tone in TICK.iter().chain(&SIGNAL).filter(|tone| tone.hz > 0) {
        assert!(u32::from(tone.hz) * 2 < SAMPLE_HZ, "{tone:?}");
        assert!(
            Voice::length(&[*tone], SAMPLE_HZ) > 2 * RAMP_SAMPLES,
            "{tone:?}"
        );
    }
    assert_eq!(RAMP_SAMPLES * 1_000 / SAMPLE_HZ, 1, "a ramp lasts 1 ms");
}

#[test]
fn a_tick_takes_its_loudness_and_the_signal_takes_the_loud_one() {
    for loudness in LOUDNESSES {
        assert_eq!(sound(Cue::Tick(loudness)), (&TICK[..], peak(loudness)));
    }
    assert_eq!(SIGNAL_LOUDNESS, Loudness::Loud);
    assert_eq!(sound(Cue::Signal), (&SIGNAL[..], peak(SIGNAL_LOUDNESS)));
}

#[test]
fn playback_and_capture_agree_at_every_partial_stereo_frame() {
    let samples = [i16::MIN, -2, i16::MAX];
    for capacity in 0..=15 {
        let mut bytes = [0x55; 15];
        let count = capacity / 4;
        assert_eq!(frames(&samples, &mut bytes[..capacity]), count);
        assert!(bytes[4 * count..].iter().all(|&byte| byte == 0x55));

        let mut heard = [[7; 2]; 4];
        assert_eq!(unpack(&bytes[..capacity], &mut heard), count);
        for (index, pair) in heard.iter().enumerate() {
            let sample = if index < count { samples[index] } else { 7 };
            assert_eq!(*pair, [sample; 2], "capacity={capacity} index={index}");
        }
    }
}

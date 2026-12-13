use device_core::diagnostics::{CodecPath, MicrophoneReading, PeakLevel, loudest};

fn decibels_below(size: u16) -> u8 {
    let below = 20.0 * (32_768.0 / f64::from(size)).log10();
    u8::try_from(below.floor() as i64).unwrap_or(u8::MAX)
}

#[test]
fn every_sample_size_takes_the_whole_decibels_below_full_scale_of_the_formula() {
    for sample in i16::MIN..=i16::MAX {
        let size = sample.unsigned_abs();
        let expected = if size == 0 {
            PeakLevel::Silent
        } else {
            PeakLevel::Below(decibels_below(size))
        };
        assert_eq!(PeakLevel::of(Some(size)), expected, "{sample}");
    }
    assert_eq!(
        PeakLevel::of(Some(32_768)),
        PeakLevel::Below(0),
        "the full scale"
    );
    assert_eq!(
        PeakLevel::of(Some(1)),
        PeakLevel::Below(90),
        "the smallest size"
    );
    assert_eq!(
        PeakLevel::of(None),
        PeakLevel::Unread,
        "a stretch without frames"
    );
}

#[test]
fn the_loudest_sample_of_each_channel_takes_the_size_of_its_extreme() {
    assert_eq!(loudest(&[]), None, "no frame");
    assert_eq!(loudest(&[[0, 0]; 4]), Some([0, 0]), "silent frames");
    assert_eq!(
        loudest(&[[1, -2], [-300, 4], [7, i16::MIN]]),
        Some([300, 32_768])
    );
    assert_eq!(loudest(&[[i16::MAX, 0]]), Some([32_767, 0]));
}

#[test]
fn a_reading_keeps_the_loudest_peak_of_each_stretch_until_the_peaks_leave() {
    assert_eq!(MicrophoneReading::START.path, None);
    assert_eq!(MicrophoneReading::START.peaks, [None, None]);
    let running = MicrophoneReading {
        path: Some(CodecPath::Running),
        ..MicrophoneReading::START
    };
    let reading = running.with_peaks([10, 0]).with_peaks([5, 7]);
    assert_eq!(reading.peaks, [Some(10), Some(7)]);
    assert_eq!(reading.path, Some(CodecPath::Running));
    let next = reading.without_peaks();
    assert_eq!(next.peaks, [None, None], "the next stretch starts unread");
    assert_eq!(next.path, Some(CodecPath::Running), "the path stays");
    assert_eq!(next.with_peaks([0, 0]).peaks, [Some(0), Some(0)]);
}

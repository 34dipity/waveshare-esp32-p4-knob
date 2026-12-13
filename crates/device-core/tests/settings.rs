use device_core::{
    input::contact::{Panel, Point},
    record::{RecordFault, crc32},
    settings::{
        FORMAT, Haptics, Home, KeyboardLayout, MAGIC, Percent, RECORD_BYTES, RadioHost, Rotation,
        Setting, Settings, Sound, decode, encode,
    },
    sound::Loudness,
    tools::{Alarm, MinuteOfDay},
};

const HEADER: usize = 7;
const CHECKSUM: usize = 4;
const BRIGHTNESS: usize = 7;
const DIM: usize = 8;
const SLEEP: usize = 10;
const HAPTICS: usize = 12;
const LAYOUT: usize = 13;
const ROTATION: usize = 14;
const ALARM: usize = 15;
const ARMED: usize = 17;
const SOUND: usize = 18;
const RADIO_HOST: usize = 19;

fn minute(hour: u8, minute: u8) -> MinuteOfDay {
    MinuteOfDay::at(hour, minute).unwrap_or_else(|| unreachable!("test minutes are valid"))
}

fn percent(value: u8) -> Percent {
    Percent::new(value).unwrap_or_else(|| unreachable!("test percentages are valid"))
}

fn settings(dim_after_s: u16, sleep_after_s: u16) -> Option<Settings> {
    Settings::new(
        percent(40),
        dim_after_s,
        sleep_after_s,
        Haptics::Strong,
        KeyboardLayout::Jis,
        Rotation::Half,
    )
}

fn encoded(settings: &Settings) -> Vec<u8> {
    let mut out = [0_u8; 64];
    let length = encode(settings, &mut out)
        .unwrap_or_else(|fault| unreachable!("settings fit 64 bytes: {fault:?}"));
    out[..length].to_vec()
}

fn sealed(mut record: Vec<u8>) -> Vec<u8> {
    let end = record.len() - CHECKSUM;
    let checksum = crc32(&record[MAGIC.len()..end]);
    record[end..].copy_from_slice(&checksum.to_le_bytes());
    record
}

fn rejected(changes: &[(usize, u8)]) -> Option<RecordFault> {
    let mut record = encoded(&Settings::DEFAULT);
    for (offset, value) in changes {
        record[*offset] = *value;
    }
    decode(&sealed(record)).err()
}

const ROTATIONS: [Rotation; 4] = [
    Rotation::Upright,
    Rotation::Quarter,
    Rotation::Half,
    Rotation::ThreeQuarter,
];
const ROUND: Panel = Panel { diameter: 466 };

const fn point(x: u16, y: u16) -> Point {
    Point { x, y }
}

#[test]
fn a_quarter_turn_shows_the_content_pixel_at_300_100_at_the_panel_pixel_365_300() {
    assert_eq!(
        Rotation::Quarter.to_panel(point(300, 100), ROUND),
        point(365, 300)
    );
    assert_eq!(
        Rotation::Quarter.to_content(point(365, 300), ROUND),
        point(300, 100)
    );
}

#[test]
fn each_rotation_turns_the_top_of_the_content_to_its_own_side_of_the_panel() {
    let top = point(233, 0);
    assert_eq!(
        ROTATIONS.map(|rotation| rotation.to_panel(top, ROUND)),
        [
            point(233, 0),
            point(465, 233),
            point(232, 465),
            point(0, 232)
        ]
    );
}

fn walked() -> impl Iterator<Item = u16> {
    (0..ROUND.diameter).filter(|coordinate| {
        cfg!(not(miri)) || coordinate % 7 == 0 || *coordinate == ROUND.diameter - 1
    })
}

#[test]
fn a_rotation_and_its_reverse_return_every_pixel_and_quarter_turns_add_up() {
    let quarter = |pixel| Rotation::Quarter.to_panel(pixel, ROUND);
    for y in walked() {
        for x in walked() {
            let pixel = point(x, y);
            for rotation in ROTATIONS {
                let shown = rotation.to_panel(pixel, ROUND);
                assert_eq!(rotation.to_content(shown, ROUND), pixel, "{rotation:?}");
                assert_eq!(
                    ROUND.contains(shown),
                    ROUND.contains(pixel),
                    "{rotation:?} at {pixel:?}"
                );
            }
            let twice = quarter(quarter(pixel));
            assert_eq!(twice, Rotation::Half.to_panel(pixel, ROUND));
            assert_eq!(
                quarter(twice),
                Rotation::ThreeQuarter.to_panel(pixel, ROUND)
            );
            assert_eq!(quarter(quarter(twice)), pixel);
            assert_eq!(Rotation::Upright.to_panel(pixel, ROUND), pixel);
        }
    }
}

#[test]
fn a_point_off_the_square_of_the_panel_stays_where_it_is() {
    for off in [
        point(466, 233),
        point(233, 466),
        point(600, 600),
        point(u16::MAX, 0),
        point(0, u16::MAX),
    ] {
        for rotation in ROTATIONS {
            assert_eq!(rotation.to_content(off, ROUND), off, "{rotation:?}");
            assert_eq!(rotation.to_panel(off, ROUND), off, "{rotation:?}");
            assert!(!ROUND.contains(rotation.to_content(off, ROUND)));
        }
    }
}

#[test]
fn every_setting_keeps_its_name_and_the_display_list_holds_four_of_them() {
    assert_eq!(
        Setting::ALL,
        [
            Setting::Brightness,
            Setting::DimAfter,
            Setting::SleepAfter,
            Setting::Haptics,
            Setting::Sound,
            Setting::Rotation,
            Setting::RadioHost
        ]
    );
    assert_eq!(
        Setting::ALL.map(Setting::name),
        [
            "brightness",
            "dim_after",
            "sleep_after",
            "haptics",
            "sound",
            "rotation",
            "radio_host"
        ]
    );
    assert_eq!(
        Setting::ALL.map(Setting::home),
        [
            Home::Display,
            Home::Display,
            Home::Display,
            Home::Settings,
            Home::Settings,
            Home::Display,
            Home::Bluetooth
        ]
    );
    assert_eq!(Setting::BLUETOOTH, [Setting::RadioHost]);
    assert_eq!(
        Setting::DISPLAY,
        [
            Setting::Brightness,
            Setting::DimAfter,
            Setting::SleepAfter,
            Setting::Rotation
        ]
    );
}

#[test]
fn each_setting_offers_five_values_or_fewer() {
    assert_eq!(Setting::ALL.map(Setting::choices), [5, 5, 5, 4, 4, 4, 3]);
    assert_eq!(Setting::MOST_CHOICES, 5);
}

#[test]
fn the_quiet_times_offer_never_and_rising_times_and_every_pair_stays_valid() {
    let choices = [0, 1, 2, 3, 4];
    let dims = choices.map(|choice| Setting::DimAfter.with(Settings::DEFAULT, choice));
    assert_eq!(dims.map(Settings::dim_after_s), [0, 10, 20, 30, 45]);
    let sleeps = choices.map(|choice| Setting::SleepAfter.with(Settings::DEFAULT, choice));
    assert_eq!(sleeps.map(Settings::sleep_after_s), [0, 60, 120, 300, 600]);
    for dim in 0..Setting::DimAfter.choices() {
        for sleep in 0..Setting::SleepAfter.choices() {
            let pair =
                Setting::DimAfter.with(Setting::SleepAfter.with(Settings::DEFAULT, sleep), dim);
            assert!(
                settings(pair.dim_after_s(), pair.sleep_after_s()).is_some(),
                "{dim} {sleep}"
            );
            assert!(
                settings(
                    Setting::DimAfter.quiet_s(dim),
                    Setting::SleepAfter.quiet_s(sleep)
                )
                .is_some(),
                "{dim} {sleep} as offered"
            );
        }
    }
}

#[test]
fn a_quiet_time_between_two_values_names_the_nearer_one_and_the_longer_one_at_a_tie() {
    for (dim, choice) in [
        (0, 0),
        (5, 1),
        (10, 1),
        (14, 1),
        (15, 2),
        (25, 3),
        (37, 3),
        (38, 4),
        (45, 4),
        (90, 4),
    ] {
        let kept = settings(dim, 120).unwrap_or(Settings::DEFAULT);
        assert_eq!(Setting::DimAfter.chosen(kept), choice, "{dim}");
    }
    for (sleep, choice) in [
        (0, 0),
        (30, 1),
        (60, 1),
        (89, 1),
        (90, 2),
        (209, 2),
        (210, 3),
        (449, 3),
        (450, 4),
        (3_600, 4),
    ] {
        let kept = settings(0, sleep).unwrap_or(Settings::DEFAULT);
        assert_eq!(Setting::SleepAfter.chosen(kept), choice, "{sleep}");
    }
}

#[test]
fn each_choice_changes_its_own_field_and_reads_back() {
    let other = settings(40, 90);
    assert!(other.is_some());
    for base in [Settings::DEFAULT, other.unwrap_or(Settings::DEFAULT)] {
        for setting in Setting::ALL {
            for choice in 0..setting.choices() {
                let changed = setting.with(base, choice);
                assert_eq!(setting.chosen(changed), choice, "{setting:?}");
                for other in Setting::ALL {
                    if other != setting {
                        assert_eq!(other.chosen(changed), other.chosen(base), "{setting:?}");
                    }
                }
                if setting != Setting::DimAfter {
                    assert_eq!(changed.dim_after_s(), base.dim_after_s(), "{setting:?}");
                }
                if setting != Setting::SleepAfter {
                    assert_eq!(changed.sleep_after_s(), base.sleep_after_s(), "{setting:?}");
                }
                assert_eq!(changed.layout(), base.layout());
            }
        }
    }
}

#[test]
fn the_brightness_values_rise_in_even_steps_to_the_full_one() {
    let values = [0, 1, 2, 3, 4].map(|choice| Setting::Brightness.with(Settings::DEFAULT, choice));
    assert_eq!(
        values.map(|settings| settings.brightness().value()),
        [20, 40, 60, 80, 100]
    );
}

#[test]
fn the_strengths_and_the_rotations_keep_the_order_of_their_types() {
    let strengths = [0, 1, 2, 3].map(|choice| Setting::Haptics.with(Settings::DEFAULT, choice));
    assert_eq!(
        strengths.map(Settings::haptics),
        [
            Haptics::Off,
            Haptics::Light,
            Haptics::Medium,
            Haptics::Strong
        ]
    );
    let rotations = [0, 1, 2, 3].map(|choice| Setting::Rotation.with(Settings::DEFAULT, choice));
    assert_eq!(
        rotations.map(Settings::rotation),
        [
            Rotation::Upright,
            Rotation::Quarter,
            Rotation::Half,
            Rotation::ThreeQuarter
        ]
    );
}

#[test]
fn a_brightness_between_two_values_names_the_nearer_one_and_the_brighter_one_at_a_tie() {
    for (value, choice) in [
        (1, 0),
        (10, 0),
        (20, 0),
        (29, 0),
        (30, 1),
        (31, 1),
        (49, 1),
        (50, 2),
        (60, 2),
        (89, 3),
        (90, 4),
        (100, 4),
    ] {
        let kept = Settings::new(
            percent(value),
            30,
            120,
            Haptics::Medium,
            KeyboardLayout::Us,
            Rotation::Upright,
        )
        .unwrap_or(Settings::DEFAULT);
        assert_eq!(Setting::Brightness.chosen(kept), choice, "{value}");
    }
}

#[test]
fn a_choice_past_the_last_value_counts_as_the_last_value() {
    for setting in Setting::ALL {
        assert_eq!(
            setting.with(Settings::DEFAULT, 200),
            setting.with(Settings::DEFAULT, setting.choices() - 1),
            "{setting:?}"
        );
        assert_ne!(
            setting.with(Settings::DEFAULT, 200),
            setting.with(Settings::DEFAULT, 0),
            "{setting:?}"
        );
    }
}

#[test]
fn a_brightness_a_strength_and_a_loudness_preview_and_the_other_settings_wait_for_the_key() {
    assert_eq!(
        Setting::ALL.map(Setting::previews),
        [true, false, false, true, true, false, false]
    );
}

#[test]
fn the_radio_hosts_keep_their_order_and_the_first_one_is_the_default() {
    assert_eq!(
        RadioHost::ALL,
        [RadioHost::First, RadioHost::Second, RadioHost::Third]
    );
    assert_eq!(RadioHost::ALL.map(RadioHost::number), [1, 2, 3]);
    assert_eq!(Settings::DEFAULT.radio_host(), RadioHost::First);
    for (choice, host) in (0..).zip(RadioHost::ALL) {
        let kept = Setting::RadioHost.with(Settings::DEFAULT, choice);
        assert_eq!(kept.radio_host(), host);
        assert_eq!(Setting::RadioHost.chosen(kept), choice);
    }
}

#[test]
fn a_percentage_lies_between_one_and_one_hundred() {
    assert_eq!(Percent::new(0), None);
    assert_eq!(Percent::new(101), None);
    assert_eq!(Percent::new(255), None);
    for value in [1, 50, 100] {
        assert_eq!(Percent::new(value).map(Percent::value), Some(value));
    }
}

#[test]
fn the_default_settings_are_valid_settings() {
    let default = Settings::DEFAULT;
    assert_eq!(
        Settings::new(
            default.brightness(),
            default.dim_after_s(),
            default.sleep_after_s(),
            default.haptics(),
            default.layout(),
            default.rotation()
        ),
        Some(default)
    );
    assert_eq!(default.brightness().value(), 60);
    assert_eq!((default.dim_after_s(), default.sleep_after_s()), (10, 60));
    assert_eq!(default.haptics(), Haptics::Off);
    assert_eq!(default.layout(), KeyboardLayout::Us);
    assert_eq!(default.rotation(), Rotation::Upright);
    assert_eq!(default.sound(), Sound::Off);
}

#[test]
fn the_panel_stays_lit_for_five_seconds_and_turns_off_later_than_it_dims() {
    for (dim, sleep, valid) in [
        (0, 0, true),
        (5, 0, true),
        (4, 0, false),
        (1, 0, false),
        (0, 1, false),
        (0, 4, false),
        (0, 5, true),
        (30, 31, true),
        (30, 30, false),
        (30, 10, false),
        (u16::MAX - 1, u16::MAX, true),
        (u16::MAX, u16::MAX, false),
    ] {
        assert_eq!(
            settings(dim, sleep).is_some(),
            valid,
            "dim {dim} sleep {sleep}"
        );
    }
    let kept = settings(45, 600);
    assert_eq!(kept.map(Settings::dim_after_s), Some(45));
    assert_eq!(kept.map(Settings::sleep_after_s), Some(600));
    assert_eq!(kept.map(Settings::haptics), Some(Haptics::Strong));
    assert_eq!(kept.map(Settings::layout), Some(KeyboardLayout::Jis));
    assert_eq!(kept.map(Settings::rotation), Some(Rotation::Half));
    assert_eq!(kept.map(|kept| kept.brightness().value()), Some(40));
}

#[test]
fn settings_survive_their_record() {
    let mut all = Vec::from([Settings::DEFAULT]);
    all.extend(settings(0, 0));
    all.extend(settings(300, 3600));
    for haptics in [
        Haptics::Off,
        Haptics::Light,
        Haptics::Medium,
        Haptics::Strong,
    ] {
        for layout in [KeyboardLayout::Us, KeyboardLayout::Jis] {
            for rotation in [
                Rotation::Upright,
                Rotation::Quarter,
                Rotation::Half,
                Rotation::ThreeQuarter,
            ] {
                all.extend(Settings::new(percent(1), 5, 6, haptics, layout, rotation));
            }
        }
    }
    for (hour, minute_of_hour, armed) in [(0, 0, false), (23, 59, true), (7, 0, true)] {
        let alarm = Alarm {
            at: minute(hour, minute_of_hour),
            armed,
        };
        let kept = Settings::DEFAULT.with_alarm(alarm);
        assert_eq!(kept.alarm(), alarm);
        all.push(kept);
    }
    for sound in [Sound::Off, Sound::Soft, Sound::Medium, Sound::Loud] {
        let kept = Settings::DEFAULT.with_sound(sound);
        assert_eq!(kept.sound(), sound);
        all.push(kept);
    }
    for host in RadioHost::ALL {
        let kept = Settings::DEFAULT.with_radio_host(host);
        assert_eq!(kept.radio_host(), host);
        all.push(kept);
    }
    assert_eq!(all.len(), 45);
    for settings in all {
        let record = encoded(&settings);
        assert_eq!(record.len(), RECORD_BYTES);
        assert_eq!(decode(&record), Ok(settings));
    }
}

#[test]
fn the_record_has_the_documented_layout() {
    let alarm = Alarm {
        at: minute(6, 45),
        armed: true,
    };
    let record = encoded(
        &settings(300, 3600)
            .unwrap_or(Settings::DEFAULT)
            .with_alarm(alarm)
            .with_sound(Sound::Loud)
            .with_radio_host(RadioHost::Third),
    );
    let mut expected = Vec::from(*b"P4KS");
    expected.extend([FORMAT, 13, 0]);
    expected.extend([40, 0x2C, 0x01, 0x10, 0x0E, 3, 1, 2, 0x95, 0x01, 1, 3, 2]);
    let checksum = crc32(&expected[4..]);
    expected.extend(checksum.to_le_bytes());
    assert_eq!(record, expected);
    assert_eq!((FORMAT, RECORD_BYTES), (4, 24));
    assert_eq!(MAGIC, *b"P4KS");
    assert_eq!(HEADER + 13 + CHECKSUM, RECORD_BYTES);
}

#[test]
fn a_record_of_an_earlier_format_reads_as_no_record() {
    let mut first = Vec::from(*b"P4KS");
    first.extend([1, 8, 0, 40, 0x2C, 0x01, 0x10, 0x0E, 3, 1, 2, 0, 0, 0, 0]);
    assert_eq!(decode(&sealed(first)), Err(RecordFault::Format(1)));
    let mut second = Vec::from(*b"P4KS");
    second.extend([2, 11, 0, 40, 0x2C, 0x01, 0x10, 0x0E, 3, 1, 2, 0x95, 0x01, 1]);
    second.extend([0, 0, 0, 0]);
    assert_eq!(decode(&sealed(second)), Err(RecordFault::Format(2)));
    let mut third = Vec::from(*b"P4KS");
    third.extend([
        3, 12, 0, 40, 0x2C, 0x01, 0x10, 0x0E, 3, 1, 2, 0x95, 0x01, 1, 3,
    ]);
    third.extend([0, 0, 0, 0]);
    assert_eq!(decode(&sealed(third)), Err(RecordFault::Format(3)));
}

#[test]
fn the_loudness_values_keep_the_order_of_their_type_and_off_has_no_loudness() {
    let sounds = [0, 1, 2, 3].map(|choice| Setting::Sound.with(Settings::DEFAULT, choice));
    assert_eq!(
        sounds.map(Settings::sound),
        [Sound::Off, Sound::Soft, Sound::Medium, Sound::Loud]
    );
    assert_eq!(
        sounds.map(|settings| settings.sound().loudness()),
        [
            None,
            Some(Loudness::Soft),
            Some(Loudness::Medium),
            Some(Loudness::Loud)
        ]
    );
}

#[test]
fn the_sound_and_the_alarm_keep_each_other() {
    let alarm = Alarm {
        at: minute(6, 45),
        armed: true,
    };
    let kept = Settings::DEFAULT
        .with_sound(Sound::Medium)
        .with_alarm(alarm);
    assert_eq!((kept.sound(), kept.alarm()), (Sound::Medium, alarm));
    let kept = Settings::DEFAULT.with_alarm(alarm).with_sound(Sound::Soft);
    assert_eq!((kept.sound(), kept.alarm()), (Sound::Soft, alarm));
    assert_eq!(decode(&encoded(&kept)), Ok(kept));
}

#[test]
fn encoding_needs_room_for_the_whole_record() {
    let mut out = [0_u8; 64];
    assert_eq!(
        encode(&Settings::DEFAULT, &mut out[..RECORD_BYTES]),
        Ok(RECORD_BYTES)
    );
    assert_eq!(
        encode(&Settings::DEFAULT, &mut out[..RECORD_BYTES - 1]),
        Err(RecordFault::Room)
    );
}

#[test]
fn each_field_outside_its_range_is_rejected() {
    for brightness in [0, 101, 255] {
        assert_eq!(
            rejected(&[(BRIGHTNESS, brightness)]),
            Some(RecordFault::Usage),
            "{brightness}"
        );
    }
    assert_eq!(
        rejected(&[(DIM, 4), (DIM + 1, 0)]),
        Some(RecordFault::Usage)
    );
    assert_eq!(
        rejected(&[(SLEEP, 10), (SLEEP + 1, 0)]),
        Some(RecordFault::Usage)
    );
    assert_eq!(
        rejected(&[(DIM, 0), (DIM + 1, 0), (SLEEP, 4), (SLEEP + 1, 0)]),
        Some(RecordFault::Usage)
    );
    for minute in [MinuteOfDay::DAY, u16::MAX] {
        let [low, high] = minute.to_le_bytes();
        assert_eq!(
            rejected(&[(ALARM, low), (ALARM + 1, high)]),
            Some(RecordFault::Usage),
            "{minute}"
        );
    }
    for (offset, tag) in [
        (HAPTICS, 4),
        (LAYOUT, 2),
        (ROTATION, 4),
        (HAPTICS, 255),
        (ARMED, 2),
        (SOUND, 4),
        (SOUND, 255),
        (RADIO_HOST, 3),
        (RADIO_HOST, 255),
    ] {
        assert_eq!(
            rejected(&[(offset, tag)]),
            Some(RecordFault::Tag(tag)),
            "offset {offset}"
        );
    }
}

#[test]
fn the_envelope_of_a_settings_record_is_checked() {
    let record = encoded(&Settings::DEFAULT);
    for length in 0..record.len() {
        assert_eq!(decode(&record[..length]), Err(RecordFault::Truncated));
    }
    let mut trailing = record.clone();
    trailing.push(0);
    assert_eq!(decode(&trailing), Err(RecordFault::Trailing));
    let mut flipped = record.clone();
    flipped[BRIGHTNESS] ^= 1;
    assert_eq!(decode(&flipped), Err(RecordFault::Checksum));
    assert_eq!(rejected(&[(4, 5)]), Some(RecordFault::Format(5)));
    let mut profile = record.clone();
    profile[3] = b'P';
    assert_eq!(decode(&profile), Err(RecordFault::Magic));
}

#[test]
fn a_longer_or_shorter_body_is_rejected() {
    let mut longer = encoded(&Settings::DEFAULT);
    let end = longer.len() - CHECKSUM;
    longer.insert(end, 0);
    longer[5] += 1;
    assert_eq!(decode(&sealed(longer)), Err(RecordFault::Leftover));

    let mut shorter = encoded(&Settings::DEFAULT);
    let end = shorter.len() - CHECKSUM;
    shorter.remove(end - 1);
    shorter[5] -= 1;
    assert_eq!(decode(&sealed(shorter)), Err(RecordFault::Truncated));
}

#[test]
fn every_choice_of_every_setting_keeps_the_set_time_and_the_armed_flag() {
    let alarm = Alarm {
        at: minute(6, 45),
        armed: true,
    };
    let armed = Settings::DEFAULT.with_alarm(alarm);
    for setting in Setting::ALL {
        for choice in 0..setting.choices() {
            assert_eq!(
                setting.with(armed, choice).alarm(),
                alarm,
                "{setting:?} {choice}"
            );
        }
    }
}

#[test]
fn the_default_quiet_times_are_the_shortest_choices_of_their_lists() {
    let settings = Settings::DEFAULT;
    assert_eq!(
        (settings.dim_after_s(), settings.sleep_after_s()),
        (Setting::DimAfter.quiet_s(1), Setting::SleepAfter.quiet_s(1))
    );
    assert_eq!(
        (
            Setting::DimAfter.with(settings, 1),
            Setting::SleepAfter.with(settings, 1)
        ),
        (settings, settings),
        "the lists open on the defaults"
    );
}

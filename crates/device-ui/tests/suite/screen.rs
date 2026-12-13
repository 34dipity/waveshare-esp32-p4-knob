use device_core::{
    binding::Name,
    diagnostics::{
        Answer, AudioCounters, BusAnswers, CardAnswer, ClockAnswer, CodecPath, LinkCounters,
        MicrophoneReading, MotionAnswer, PowerRegisters, ProgramReading, ProgramStart, Sheet,
        TimeSync, UsbCounters, WifiReading,
    },
    host::{Dial, Gauge, Gauges, HostGauges},
    input::{contact::Point, target::Target},
    layout::{GRID_CELLS, LIST, RING_CENTER, RING_SLOTS, hit, list, page, ring},
    mqtt::ClientPhase,
    power::{Battery, Charge, StateOfCharge},
    settings::{Haptics, KeyboardLayout, Percent, RadioHost, Rotation, Setting, Settings, Sound},
    system::{BluetoothRow, DeviceRow, Holdings, SettingsRow, SystemRow, ToolRow, WirelessRow},
    tools::{MinuteOfDay, Phase, Readout, TimeOfDay, Tool},
    wifi::Station,
};
use device_ui::{
    canvas::Canvas,
    icon::Icon,
    screen::{
        AudioSheet, BatteryView, BluetoothList, BusSheet, CardSheet, DeviceList, DiagnosticsList,
        DialView, DisplayList, Entry, GaugesSheet, KeyGrid, LayerView, Level, LinkSheet, ListView,
        MicrophonesSheet, ProfilesSheet, ProgramSheet, RingMenu, Row, SettingsList, Shelf,
        SystemList, TimersList, ToolList, ToolView, UsbSheet, ValueList, WifiSheet, WirelessList,
    },
};

use crate::support::{Frame, at, every_pixel};

const WIDEST_NAME: &str = "WWWWWWWWWWWW";

const ENTRIES: [Entry<'static>; 8] = [
    entry(Icon::VolumeUp, "Volume"),
    entry(Icon::SwapVert, "Scroll"),
    entry(Icon::PlayPause, "Media"),
    entry(Icon::Settings, "Settings"),
    entry(Icon::Info, "Diagnostics"),
    entry(Icon::Undo, WIDEST_NAME),
    entry(Icon::Lock, "Lock"),
    entry(Icon::Timer, "Timer"),
];

const fn entry(icon: Icon, label: &'static str) -> Entry<'static> {
    Entry { icon, label }
}

fn drawn(draw: impl FnOnce(&mut Canvas<'_>)) -> Vec<u8> {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    draw(&mut canvas);
    canvas.pixels().to_vec()
}

fn lit(frame: &[u8], point: Point) -> u8 {
    frame[usize::from(point.y) * 466 + usize::from(point.x)]
}

fn ink(frame: &[u8], targets: &[Option<Target>]) -> (Vec<u32>, u32) {
    let mut inside = vec![0; targets.len()];
    let mut outside = 0;
    for (x, y, _) in every_pixel() {
        if lit(frame, Point { x, y }) > 128 {
            match hit(targets, Point { x, y }) {
                Some(index) => inside[index] += 1,
                None => outside += 1,
            }
        }
    }
    (inside, outside)
}

#[test]
fn a_level_holds_at_one_hundred_percent() {
    assert_eq!(Level::percent(0).value(), 0);
    assert_eq!(Level::percent(42).value(), 42);
    assert_eq!(Level::percent(100), Level::FULL);
    assert_eq!(Level::percent(101), Level::FULL);
    assert_eq!(Level::percent(255), Level::FULL);
}

#[test]
fn the_ring_menu_draws_each_choice_inside_its_target() {
    for count in 1..=RING_SLOTS {
        for chosen in [0, count - 1] {
            let menu = RingMenu {
                entries: &ENTRIES[..count],
                chosen,
            };
            let frame = drawn(|canvas| menu.draw(canvas));
            let mut targets = ring(count).to_vec();
            targets.push(Some(RING_CENTER));
            let (inside, outside) = ink(&frame, &targets);
            assert_eq!(outside, 0, "{count} choices, chosen {chosen}");
            for (index, pixels) in inside.iter().enumerate().take(count) {
                assert!(*pixels > 600, "choice {index} of {count} has {pixels}");
                assert_eq!(
                    *pixels > 4_000,
                    index == chosen,
                    "choice {index} of {count} has {pixels}"
                );
            }
            assert!(
                inside[RING_SLOTS] > 800,
                "the middle has {}",
                inside[RING_SLOTS]
            );
        }
    }
}

#[test]
fn the_ring_menu_names_the_chosen_entry_in_the_middle() {
    let middle = |chosen: usize| {
        let menu = RingMenu {
            entries: &ENTRIES,
            chosen,
        };
        let frame = drawn(|canvas| menu.draw(canvas));
        let center = [Some(RING_CENTER)];
        every_pixel()
            .filter(|(x, y, _)| hit(&center, Point { x: *x, y: *y }).is_some())
            .map(|(x, y, _)| lit(&frame, Point { x, y }))
            .collect::<Vec<u8>>()
    };
    assert_ne!(middle(0), middle(1));
    assert_ne!(middle(4), middle(5));
    assert_eq!(middle(2), middle(2));
}

#[test]
fn a_ring_menu_shows_at_most_eight_entries_and_a_valid_choice() {
    let nine: Vec<Entry<'_>> = ENTRIES.iter().chain(&ENTRIES[..1]).copied().collect();
    let eight = RingMenu {
        entries: &ENTRIES,
        chosen: 7,
    };
    let over = RingMenu {
        entries: &nine,
        chosen: 7,
    };
    assert!(drawn(|canvas| over.draw(canvas)) == drawn(|canvas| eight.draw(canvas)));
    let beyond = RingMenu {
        entries: &ENTRIES[..3],
        chosen: 9,
    };
    let frame = drawn(|canvas| beyond.draw(canvas));
    let (inside, outside) = ink(&frame, &ring(3));
    assert!(inside.iter().take(3).all(|pixels| *pixels < 4_000));
    assert!(inside.iter().take(3).all(|pixels| *pixels > 600));
    assert!(outside < 800, "{outside}");
    let none = RingMenu {
        entries: &[],
        chosen: 0,
    };
    assert!(
        drawn(|canvas| none.draw(canvas))
            .iter()
            .all(|pixel| *pixel == 0)
    );
}

fn page_targets(keys: usize, more: bool) -> Vec<Option<Target>> {
    let mut targets = page(keys, more).to_vec();
    targets.extend(list_targets().pop());
    targets
}

#[test]
fn the_key_grid_draws_each_key_and_the_page_change_inside_their_cells() {
    for count in 1..GRID_CELLS {
        for more in [false, true] {
            for chosen in 0..GRID_CELLS {
                let keys = KeyGrid {
                    title: "Edit",
                    keys: &ENTRIES[..count],
                    more,
                    chosen,
                };
                let frame = drawn(|canvas| keys.draw(canvas));
                let (inside, outside) = ink(&frame, &page_targets(count, more));
                let context = format!("{count} keys, more {more}, chosen {chosen}");
                assert_eq!(outside, 0, "{context}");
                for (index, pixels) in inside.iter().enumerate().take(GRID_CELLS) {
                    let shown = index < count || (more && index == GRID_CELLS - 1);
                    assert_eq!(
                        *pixels > 1_000,
                        shown,
                        "{context}: cell {index} has {pixels}"
                    );
                    assert_eq!(
                        *pixels > 9_000,
                        shown && index == chosen,
                        "{context}: cell {index} has {pixels}"
                    );
                }
                assert!(inside[GRID_CELLS] > 300, "{context}: the name has no ink");
            }
        }
    }
}

#[test]
fn the_key_grid_shows_five_keys_at_most_and_names_its_page() {
    let frame_of = |title: &str, keys: &[Entry<'_>], more: bool| {
        let keys = KeyGrid {
            title,
            keys,
            more,
            chosen: 0,
        };
        drawn(|canvas| keys.draw(canvas))
    };
    assert!(frame_of("Edit", &ENTRIES[..6], false) == frame_of("Edit", &ENTRIES[..5], false));
    assert!(frame_of("Edit", &ENTRIES[..3], false) != frame_of("Keys", &ENTRIES[..3], false));
    let alone = frame_of("Edit", &ENTRIES[..3], false);
    let with_more = frame_of("Edit", &ENTRIES[..3], true);
    let last = page(3, true)[GRID_CELLS - 1];
    for (x, y, _) in every_pixel() {
        let point = Point { x, y };
        let in_the_last_cell = last.is_some_and(|cell| cell.contains(point));
        if !in_the_last_cell {
            assert_eq!(lit(&alone, point), lit(&with_more, point), "{x}, {y}");
        }
    }
    assert!(alone != with_more);
}

fn rows() -> Vec<Row<'static>> {
    [
        (Icon::LightMode, "Brightness", "60%"),
        (Icon::Timer, "Dim after", "10 s"),
        (Icon::Bedtime, "Screen off", "1 min"),
        (Icon::Vibration, "Vibration", "Medium"),
        (Icon::Keyboard, WIDEST_NAME, WIDEST_NAME),
    ]
    .map(|(icon, label, value)| Row {
        entry: Entry { icon, label },
        value,
    })
    .to_vec()
}

fn list_targets() -> Vec<Option<Target>> {
    let mut targets: Vec<Option<Target>> = LIST.iter().copied().map(Some).collect();
    targets.push(Some(Target::Box {
        left: 113,
        top: 28,
        width: 240,
        height: 40,
    }));
    targets
}

#[test]
fn the_list_draws_the_chosen_row_between_its_neighbors() {
    let rows = rows();
    for chosen in 0..rows.len() {
        let list = ListView {
            title: "Settings",
            rows: &rows,
            chosen,
        };
        let frame = drawn(|canvas| list.draw(canvas));
        let (inside, outside) = ink(&frame, &list_targets());
        assert_eq!(outside, 0, "chosen {chosen}");
        assert_eq!(
            inside[0] > 600,
            chosen > 0,
            "chosen {chosen}: {}",
            inside[0]
        );
        assert!(inside[1] > 20_000, "chosen {chosen}: {}", inside[1]);
        assert_eq!(
            inside[2] > 600,
            chosen + 1 < rows.len(),
            "chosen {chosen}: {}",
            inside[2]
        );
        assert!(inside[0] < 9_000 && inside[2] < 9_000);
        assert!(inside[3] > 300, "the title has {}", inside[3]);
    }
}

#[test]
fn the_list_draws_each_row_in_the_place_that_the_hit_test_reads() {
    let rows = rows();
    for count in 0..=rows.len() {
        for chosen in 0..count.max(1) {
            let view = ListView {
                title: "Settings",
                rows: &rows[..count],
                chosen,
            };
            let frame = drawn(|canvas| view.draw(canvas));
            let places = list(count, chosen);
            let mut targets = places.to_vec();
            targets.extend(list_targets().pop());
            let (inside, outside) = ink(&frame, &targets);
            assert_eq!(outside, 0, "{count} rows, chosen {chosen}");
            for (index, place) in places.iter().enumerate() {
                assert_eq!(
                    inside[index] > 600,
                    place.is_some(),
                    "{count} rows, chosen {chosen}, place {index}"
                );
            }
        }
    }
}

fn listed(title: &str, rows: &[(Icon, &str, &str)], chosen: usize) -> Vec<u8> {
    let rows: Vec<Row<'_>> = rows
        .iter()
        .map(|(icon, label, value)| Row {
            entry: Entry { icon: *icon, label },
            value,
        })
        .collect();
    let view = ListView {
        title,
        rows: &rows,
        chosen,
    };
    drawn(|canvas| view.draw(canvas))
}

fn settings(brightness: u8, haptics: Haptics, rotation: Rotation) -> Settings {
    Percent::new(brightness)
        .and_then(|brightness| {
            Settings::new(brightness, 30, 120, haptics, KeyboardLayout::Us, rotation)
        })
        .unwrap_or_else(|| unreachable!("the test settings are valid"))
}

#[test]
fn the_settings_list_names_the_display_group_the_vibration_and_the_sound_with_their_values() {
    for (settings, vibration, sound) in [
        (Settings::DEFAULT, "Off", "Off"),
        (
            settings(30, Haptics::Strong, Rotation::Quarter).with_sound(Sound::Soft),
            "Strong",
            "Soft",
        ),
        (
            settings(1, Haptics::Off, Rotation::Half).with_sound(Sound::Medium),
            "Off",
            "Medium",
        ),
        (
            settings(100, Haptics::Light, Rotation::ThreeQuarter).with_sound(Sound::Loud),
            "Light",
            "Loud",
        ),
    ] {
        let rows = [
            (Icon::DisplaySettings, "Display", ""),
            (Icon::Vibration, "Vibration", vibration),
            (Icon::VolumeUp, "Sound", sound),
        ];
        for (index, chosen) in SettingsRow::ALL.into_iter().enumerate() {
            let list = SettingsList { chosen, settings };
            assert!(
                drawn(|canvas| list.draw(canvas)) == listed("Settings", &rows, index),
                "{chosen:?} with {vibration} and {sound}"
            );
        }
    }
}

#[test]
fn the_system_list_names_each_group_with_its_icon_and_no_value() {
    let system_rows = [
        SystemRow::Keys,
        SystemRow::Settings,
        SystemRow::Tools,
        SystemRow::Device,
    ];
    let rows = [
        (Icon::Apps, "Keys", ""),
        (Icon::Settings, "Settings", ""),
        (Icon::Build, "Tools", ""),
        (Icon::Info, "Device", ""),
    ];
    for (index, chosen) in system_rows.into_iter().enumerate() {
        let list = SystemList {
            rows: &system_rows,
            chosen,
        };
        assert!(
            drawn(|canvas| list.draw(canvas)) == listed("System", &rows, index),
            "{chosen:?}"
        );
    }
}

#[test]
fn a_system_list_with_a_radio_ends_with_the_wireless_row() {
    let system_rows = [
        SystemRow::Keys,
        SystemRow::Settings,
        SystemRow::Tools,
        SystemRow::Device,
        SystemRow::Wireless,
    ];
    let rows = [
        (Icon::Apps, "Keys", ""),
        (Icon::Settings, "Settings", ""),
        (Icon::Build, "Tools", ""),
        (Icon::Info, "Device", ""),
        (Icon::Wifi, "Wireless", ""),
    ];
    let list = SystemList {
        rows: &system_rows,
        chosen: SystemRow::Wireless,
    };
    assert!(drawn(|canvas| list.draw(canvas)) == listed("System", &rows, 4));
}

#[test]
fn the_wireless_list_holds_the_bluetooth_and_wifi_rows_and_the_bluetooth_list_holds_the_host() {
    let wireless = [
        (Icon::Bluetooth, "Bluetooth", ""),
        (Icon::Wifi, "Wi-Fi", ""),
    ];
    for (index, chosen) in WirelessRow::ALL.into_iter().enumerate() {
        let list = WirelessList {
            rows: &WirelessRow::ALL,
            chosen,
        };
        assert!(
            drawn(|canvas| list.draw(canvas)) == listed("Wireless", &wireless, index),
            "{chosen:?}"
        );
    }
    for host in RadioHost::ALL {
        let value = format!("Host {}", host.number());
        let rows = [
            (Icon::Bluetooth, "Host", value.as_str()),
            (Icon::Lock, "Pair", ""),
        ];
        for (index, chosen) in BluetoothRow::ALL.into_iter().enumerate() {
            let list = BluetoothList {
                chosen,
                settings: Settings::DEFAULT.with_radio_host(host),
            };
            assert!(
                drawn(|canvas| list.draw(canvas)) == listed("Bluetooth", &rows, index),
                "{host:?} {chosen:?}"
            );
        }
    }
}

#[test]
fn a_wireless_list_of_one_part_shows_the_row_of_that_part_alone() {
    for (row, entry) in [
        (WirelessRow::Bluetooth, (Icon::Bluetooth, "Bluetooth", "")),
        (WirelessRow::Wifi, (Icon::Wifi, "Wi-Fi", "")),
    ] {
        let list = WirelessList {
            rows: &[row],
            chosen: row,
        };
        assert!(
            drawn(|canvas| list.draw(canvas)) == listed("Wireless", &[entry], 0),
            "{row:?}"
        );
    }
}

#[test]
fn the_values_of_a_setting_show_in_their_order_under_its_name() {
    let brightness = ["20%", "40%", "60%", "80%", "100%"];
    let strengths = ["Off", "Light", "Medium", "Strong"];
    let loudnesses = ["Off", "Soft", "Medium", "Loud"];
    let rotations = ["0 deg", "90 deg", "180 deg", "270 deg"];
    let dims = ["Never", "10 s", "20 s", "30 s", "45 s"];
    let sleeps = ["Never", "1 min", "2 min", "5 min", "10 min"];
    let hosts = ["Host 1", "Host 2", "Host 3"];
    for (setting, icon, title, labels) in [
        (
            Setting::Brightness,
            Icon::LightMode,
            "Brightness",
            &brightness[..],
        ),
        (Setting::DimAfter, Icon::Timer, "Dim after", &dims[..]),
        (
            Setting::SleepAfter,
            Icon::Bedtime,
            "Screen off",
            &sleeps[..],
        ),
        (
            Setting::Haptics,
            Icon::Vibration,
            "Vibration",
            &strengths[..],
        ),
        (Setting::Sound, Icon::VolumeUp, "Sound", &loudnesses[..]),
        (
            Setting::Rotation,
            Icon::ScreenRotation,
            "Rotation",
            &rotations[..],
        ),
        (Setting::RadioHost, Icon::Bluetooth, "Host", &hosts[..]),
    ] {
        let rows: Vec<(Icon, &str, &str)> = labels.iter().map(|label| (icon, *label, "")).collect();
        for (index, chosen) in (0..setting.choices()).enumerate() {
            let list = ValueList { setting, chosen };
            assert!(
                drawn(|canvas| list.draw(canvas)) == listed(title, &rows, index),
                "{setting:?} at {chosen}"
            );
        }
    }
}

#[test]
fn the_list_shows_the_value_of_the_chosen_row_alone() {
    let mut rows = rows();
    let frame_with = |rows: &[Row<'_>], chosen: usize| {
        let list = ListView {
            title: "Settings",
            rows,
            chosen,
        };
        drawn(|canvas| list.draw(canvas))
    };
    let before = frame_with(&rows, 1);
    rows[1].value = "45 s";
    let chosen_changed = frame_with(&rows, 1);
    assert!(before != chosen_changed);
    rows[0].value = "100%";
    rows[2].value = "never";
    assert!(frame_with(&rows, 1) == chosen_changed);
}

#[test]
fn the_chosen_row_shows_a_value_of_seven_characters_whole() {
    let with_value = |value: &str| {
        let rows = [Row {
            entry: entry(Icon::Usb, "USB"),
            value,
        }];
        let list = ListView {
            title: "Diagnostics",
            rows: &rows,
            chosen: 0,
        };
        drawn(|canvas| list.draw(canvas))
    };
    for value in ["Mounted", "Medium", "Joined"] {
        let cut = format!("{}...", &value[..value.len() - 2]);
        assert!(with_value(value) != with_value(&cut), "{value}");
    }
    let widest = with_value(WIDEST_NAME);
    let (inside, outside) = ink(&widest, &list_targets());
    assert_eq!(outside, 0);
    assert!(inside[1] > 20_000);
}

#[test]
fn a_list_keeps_a_valid_choice_and_shows_nothing_without_rows() {
    let rows = rows();
    let last = ListView {
        title: "Settings",
        rows: &rows,
        chosen: rows.len() - 1,
    };
    let beyond = ListView {
        title: "Settings",
        rows: &rows,
        chosen: rows.len() + 7,
    };
    assert!(drawn(|canvas| beyond.draw(canvas)) == drawn(|canvas| last.draw(canvas)));
    let empty = ListView {
        title: "Settings",
        rows: &[],
        chosen: 0,
    };
    let frame = drawn(|canvas| empty.draw(canvas));
    let (inside, outside) = ink(&frame, &list_targets());
    assert_eq!((inside[0], inside[1], inside[2], outside), (0, 0, 0, 0));
    assert!(inside[3] > 300);
}

fn layer(level: Option<Level>, index: u8, count: u8) -> Vec<u8> {
    let view = LayerView {
        layer: ENTRIES[0],
        index,
        count,
        level,
    };
    drawn(|canvas| view.draw(canvas))
}

fn rim(frame: &[u8]) -> u32 {
    let mut lit_pixels = 0;
    for (x, y, inside) in every_pixel() {
        let away = (f64::from(x) - 232.5).hypot(f64::from(y) - 232.5);
        if inside && away > 205.0 && lit(frame, Point { x, y }) > 127 {
            lit_pixels += 1;
        }
    }
    lit_pixels
}

#[test]
fn the_layer_view_shows_a_level_as_an_arc_along_the_rim() {
    let none = rim(&layer(None, 0, 3));
    let empty = rim(&layer(Some(Level::percent(0)), 0, 3));
    let half = rim(&layer(Some(Level::percent(50)), 0, 3));
    let full = rim(&layer(Some(Level::FULL), 0, 3));
    assert_eq!(none, 0);
    assert!(empty > 1_000, "{empty}");
    assert!(half > empty + 5_000, "{half}");
    assert!(full > half + 5_000, "{full}");
    let middle = (half - empty) as f64 / (full - empty) as f64;
    assert!((0.47..0.53).contains(&middle), "{middle:.3}");
}

#[test]
fn the_layer_view_states_a_level_in_digits_under_the_name() {
    let digits = |level: Option<Level>| -> Vec<u8> {
        let frame = layer(level, 0, 3);
        every_pixel()
            .filter(|(x, y, _)| (314..=358).contains(y) && (133..333).contains(x))
            .map(|(x, y, _)| lit(&frame, Point { x, y }))
            .collect()
    };
    let none = digits(None);
    assert!(none.iter().all(|pixel| *pixel == 0));
    let sixty = digits(Some(Level::percent(60)));
    assert!(sixty.iter().filter(|pixel| **pixel > 128).count() > 400);
    assert_ne!(sixty, digits(Some(Level::percent(61))));
    assert_ne!(digits(Some(Level::percent(0))), digits(Some(Level::FULL)));
    assert_ne!(
        digits(Some(Level::percent(1))),
        digits(Some(Level::percent(10)))
    );
    let widest = digits(Some(Level::FULL));
    assert!(
        widest.iter().filter(|pixel| **pixel > 128).count()
            > sixty.iter().filter(|pixel| **pixel > 128).count()
    );
}

#[test]
fn the_layer_view_marks_the_place_of_the_layer_among_the_layers() {
    let dots = |index: u8, count: u8| -> Vec<u8> {
        let frame = layer(None, index, count);
        every_pixel()
            .filter(|(_, y, _)| (372..=396).contains(y))
            .map(|(x, y, _)| lit(&frame, Point { x, y }))
            .collect()
    };
    let lit_in = |band: &[u8]| band.iter().filter(|pixel| **pixel > 127).count();
    assert_eq!(lit_in(&dots(0, 1)), 0);
    assert_eq!(lit_in(&dots(0, 0)), 0);
    let three = lit_in(&dots(1, 3));
    let eight = lit_in(&dots(1, 8));
    assert!(three > 150, "{three}");
    assert!(eight > three + 150, "{eight}");
    assert_ne!(dots(0, 3), dots(1, 3));
    assert_ne!(dots(1, 3), dots(2, 3));
    assert_eq!(lit_in(&dots(0, 3)), lit_in(&dots(2, 3)));
    assert_eq!(dots(7, 3), dots(2, 3));
}

#[test]
fn the_layer_view_names_the_layer_under_its_icon() {
    let named = |entry: Entry<'_>| {
        let view = LayerView {
            layer: entry,
            index: 0,
            count: 3,
            level: None,
        };
        drawn(|canvas| view.draw(canvas))
    };
    let volume = named(ENTRIES[0]);
    assert!(volume != named(entry(Icon::VolumeUp, "Media")));
    assert!(volume != named(entry(Icon::PlayPause, "Volume")));
    let widest = named(entry(Icon::Undo, WIDEST_NAME));
    for (x, y, inside) in every_pixel() {
        assert!(at_frame(&widest, x, y) == 0 || inside, "{x}, {y}");
    }
    let icon_rows = every_pixel()
        .filter(|(x, y, _)| (120..=220).contains(y) && lit(&volume, Point { x: *x, y: *y }) > 127)
        .count();
    let name_rows = every_pixel()
        .filter(|(x, y, _)| (250..=320).contains(y) && lit(&volume, Point { x: *x, y: *y }) > 127)
        .count();
    assert!(icon_rows > 2_000, "{icon_rows}");
    assert!(name_rows > 1_500, "{name_rows}");
}

fn at_frame(frame: &[u8], x: u16, y: u16) -> u8 {
    lit(frame, Point { x, y })
}

#[test]
fn every_screen_stays_on_the_round_panel() {
    let rows = rows();
    let frames = [
        layer(Some(Level::FULL), 2, 8),
        drawn(|canvas| {
            RingMenu {
                entries: &ENTRIES,
                chosen: 5,
            }
            .draw(canvas);
        }),
        drawn(|canvas| {
            KeyGrid {
                title: WIDEST_NAME,
                keys: &ENTRIES[..5],
                more: true,
                chosen: 5,
            }
            .draw(canvas);
        }),
        drawn(|canvas| {
            ListView {
                title: WIDEST_NAME,
                rows: &rows,
                chosen: 4,
            }
            .draw(canvas);
        }),
        tool(Readout::Stopwatch {
            elapsed_s: u32::MAX,
            running: true,
        }),
        tool(Readout::Focus {
            phase: Phase::LongRest,
            left_s: 900,
            works: 4,
            running: false,
            done: false,
        }),
        tool(Readout::Clock(None)),
        drawn(|canvas| {
            DialView {
                dial: dial(&[b'W'; 12], i16::MIN, i16::MAX, i16::MAX),
            }
            .draw(canvas);
        }),
        drawn(|canvas| {
            GaugesSheet {
                gauges: HostGauges::Left(gauges(&[gauge(&[b'W'; 8], 100); 4])),
            }
            .draw(canvas);
        }),
    ];
    for (index, frame) in frames.iter().enumerate() {
        let mut frame_copy = Frame::new();
        let canvas = frame_copy.canvas();
        assert_eq!(frame.len(), canvas.pixels().len());
        for (x, y, inside) in every_pixel() {
            assert!(
                at_frame(frame, x, y) == 0 || inside,
                "screen {index}: {x}, {y}"
            );
        }
        assert!(frame.contains(&255), "screen {index}");
        let _ = at(&canvas, 0, 0);
    }
}

fn tool(readout: Readout) -> Vec<u8> {
    drawn(|canvas| ToolView { readout }.draw(canvas))
}

const fn countdown(left_s: u32, set_s: u32, running: bool, done: bool) -> Readout {
    Readout::Countdown {
        left_s,
        set_s,
        running,
        done,
    }
}

const fn focus(phase: Phase, left_s: u32, running: bool, done: bool) -> Readout {
    Readout::Focus {
        phase,
        left_s,
        works: 1,
        running,
        done,
    }
}

fn alarm(hour: u8, minute: u8, armed: bool, clock_set: bool, done: bool) -> Readout {
    Readout::Alarm {
        at: MinuteOfDay::at(hour, minute).unwrap_or_else(|| unreachable!("test minutes are valid")),
        armed,
        clock_set,
        done,
    }
}

#[test]
fn the_tool_list_names_the_clock_the_timers_the_alarm_and_the_gauges_with_their_icons() {
    let rows = [
        (Icon::Schedule, "Clock", ""),
        (Icon::Timer, "Timers", ""),
        (Icon::Alarm, "Alarm", ""),
        (Icon::Speed, "Gauges", ""),
    ];
    let held = Holdings {
        gauges: true,
        credentials: true,
    };
    for (index, chosen) in ToolRow::ALL.into_iter().enumerate() {
        assert!(
            drawn(|canvas| ToolList {
                chosen,
                holdings: held
            }
            .draw(canvas))
                == listed("Tools", &rows, index),
            "{chosen:?}"
        );
    }
    let ungiven = Holdings {
        gauges: false,
        credentials: true,
    };
    assert!(
        drawn(|canvas| ToolList {
            chosen: ToolRow::Timers,
            holdings: ungiven
        }
        .draw(canvas))
            == listed("Tools", &rows[..3], 1),
        "the list leaves out the gauges until a host gives them"
    );
}

#[test]
fn the_timers_list_names_the_timer_the_stopwatch_and_the_focus_cycle_with_their_icons() {
    let rows = [
        (Icon::HourglassTop, "Timer", ""),
        (Icon::Timer, "Stopwatch", ""),
        (Icon::Target, "Focus", ""),
    ];
    for (index, chosen) in Tool::TIMERS.into_iter().enumerate() {
        assert!(
            drawn(|canvas| TimersList { chosen }.draw(canvas)) == listed("Timers", &rows, index),
            "{chosen:?}"
        );
    }
}

fn dial(label: &[u8], lowest: i16, highest: i16, value: i16) -> Dial {
    Dial::new(label, lowest, highest, value)
        .unwrap_or_else(|fault| unreachable!("the test dial is valid: {fault:?}"))
}

#[test]
fn the_dial_states_its_value_with_its_sign_and_its_bounds_in_digits() {
    let words = |shown: Dial| {
        let view = DialView { dial: shown };
        (
            view.digits().as_str().to_owned(),
            view.bounds().as_str().to_owned(),
        )
    };
    assert_eq!(
        words(dial(b"Lamp", 0, 100, 30)),
        ("30".to_owned(), "0 to 100".to_owned())
    );
    assert_eq!(
        words(dial(b"Room", -20, 40, -7)),
        ("-7".to_owned(), "-20 to 40".to_owned())
    );
    assert_eq!(
        words(dial(b"Wide", i16::MIN, i16::MAX, i16::MIN)),
        ("-32768".to_owned(), "-32768 to 32767".to_owned())
    );
}

#[test]
fn the_dial_names_its_label_and_draws_its_share_along_the_rim() {
    let frame = |shown: Dial| drawn(|canvas| DialView { dial: shown }.draw(canvas));
    let empty = rim(&frame(dial(b"Lamp", 0, 100, 0)));
    let half = rim(&frame(dial(b"Lamp", 0, 100, 50)));
    let full = rim(&frame(dial(b"Lamp", 0, 100, 100)));
    assert!(
        empty > 1_000,
        "the track shows at the lowest bound: {empty}"
    );
    assert!(half > empty + 5_000, "{half}");
    assert!(full > half + 5_000, "{full}");
    let middle = f64::from(half - empty) / f64::from(full - empty);
    assert!((0.47..0.53).contains(&middle), "{middle:.3}");
    assert!(
        frame(dial(b"Lamp", 0, 100, 50)) != frame(dial(b"Fan", 0, 100, 50)),
        "the label shows"
    );
}

fn gauge(label: &[u8], percent: u8) -> Gauge {
    Gauge::new(label, percent).unwrap_or_else(|| unreachable!("the test gauge is valid"))
}

fn gauges(list: &[Gauge]) -> Gauges {
    Gauges::new(list).unwrap_or_else(|| unreachable!("the test gauges are valid"))
}

#[test]
fn the_gauges_sheet_states_each_gauge_and_the_departure_of_its_host() {
    let lines = |gauges: HostGauges| {
        GaugesSheet { gauges }
            .lines()
            .map(|line| line.as_str().to_owned())
    };
    assert_eq!(
        lines(HostGauges::Unset),
        ["No gauges", "A host sends them", "", "", ""]
    );
    let two = gauges(&[gauge(b"CPU", 7), gauge(b"Memory", 100)]);
    assert_eq!(
        lines(HostGauges::Live(two)),
        ["", "CPU 7%", "Memory 100%", "", ""]
    );
    assert_eq!(
        lines(HostGauges::Left(two)),
        ["Host left", "CPU 7%", "Memory 100%", "", ""]
    );
    let four = gauges(&[
        gauge(b"A", 0),
        gauge(b"B", 1),
        gauge(b"C", 99),
        gauge(b"D", 100),
    ]);
    assert_eq!(
        lines(HostGauges::Live(four)),
        ["", "A 0%", "B 1%", "C 99%", "D 100%"]
    );
}

fn first_bar(frame: &[u8]) -> u32 {
    let mut lit_pixels = 0;
    for (x, y, inside) in every_pixel() {
        if inside && (205..=219).contains(&y) && lit(frame, Point { x, y }) > 127 {
            lit_pixels += 1;
        }
    }
    lit_pixels
}

#[test]
fn the_gauges_sheet_draws_the_bar_of_each_gauge_by_its_percentage() {
    let sheet = |percent| {
        drawn(|canvas| {
            GaugesSheet {
                gauges: HostGauges::Live(gauges(&[gauge(b"CPU", percent)])),
            }
            .draw(canvas);
        })
    };
    let empty = first_bar(&sheet(0));
    let half = first_bar(&sheet(50));
    let full = first_bar(&sheet(100));
    assert!(empty > 500, "the track shows at zero: {empty}");
    assert!(half > empty + 500, "{half}");
    assert!(full > half + 500, "{full}");
    let middle = f64::from(half - empty) / f64::from(full - empty);
    assert!((0.45..0.55).contains(&middle), "{middle:.3}");
    assert_eq!(
        first_bar(&drawn(|canvas| {
            GaugesSheet {
                gauges: HostGauges::Unset,
            }
            .draw(canvas);
        })),
        0,
        "no host gave a gauge to draw"
    );
}

#[test]
fn a_tool_states_its_time_in_minutes_and_seconds_and_hours_only_past_an_hour() {
    let clock = |hour, minute| {
        Readout::Clock(Some(TimeOfDay {
            hour,
            minute,
            second: 59,
        }))
    };
    let stopwatch = |elapsed_s| Readout::Stopwatch {
        elapsed_s,
        running: true,
    };
    for (readout, shown) in [
        (clock(21, 34), "21:34"),
        (clock(5, 7), "05:07"),
        (Readout::Clock(None), "--:--"),
        (countdown(300, 300, false, false), "05:00"),
        (countdown(59, 300, true, false), "00:59"),
        (countdown(5_940, 5_940, false, false), "99:00"),
        (countdown(0, 60, false, true), "00:00"),
        (stopwatch(0), "00:00"),
        (stopwatch(3_599), "59:59"),
        (stopwatch(3_600), "1:00:00"),
        (stopwatch(359_999), "99:59:59"),
        (stopwatch(u32::MAX), "99:59:59"),
        (focus(Phase::Work, 1_500, false, false), "25:00"),
        (alarm(7, 0, false, false, false), "07:00"),
        (alarm(23, 59, true, true, false), "23:59"),
        (alarm(0, 5, true, true, true), "00:05"),
    ] {
        assert_eq!(ToolView { readout }.digits().as_str(), shown, "{readout:?}");
    }
}

fn lit_along(frame: &[u8], degrees: f64, distance: f64) -> u8 {
    let (across, down) = (degrees.to_radians().sin(), -degrees.to_radians().cos());
    let mut brightest = 0;
    for dx in -2..=2 {
        for dy in -2..=2 {
            let x = (233.0 + across * distance).round() as i32 + dx;
            let y = (233.0 + down * distance).round() as i32 + dy;
            let point = Point {
                x: u16::try_from(x).unwrap_or(0),
                y: u16::try_from(y).unwrap_or(0),
            };
            brightest = brightest.max(lit(frame, point));
        }
    }
    brightest
}

const fn clock_at(hour: u8, minute: u8, second: u8) -> Readout {
    Readout::Clock(Some(TimeOfDay {
        hour,
        minute,
        second,
    }))
}

#[test]
fn the_clock_points_each_hand_at_the_time_of_day() {
    let frame = tool(clock_at(22, 10, 30));
    for (degrees, distance, hand) in [
        (305.25, 90.0, "hour"),
        (63.0, 140.0, "minute"),
        (180.0, 160.0, "second"),
    ] {
        assert!(
            lit_along(&frame, degrees, distance) > 200,
            "the {hand} hand reaches {distance} px at {degrees} degrees"
        );
    }
    for degrees in [100.0, 240.0] {
        assert!(
            lit_along(&frame, degrees, 120.0) < 40,
            "no hand points at {degrees} degrees"
        );
    }
}

#[test]
fn the_hour_hand_of_the_clock_moves_with_the_minutes() {
    let half_past = tool(clock_at(3, 30, 0));
    assert!(
        lit_along(&half_past, 105.0, 90.0) > 200,
        "at 3:30 the hour hand stands halfway to 4"
    );
    assert!(
        lit_along(&half_past, 90.0, 95.0) < 128,
        "at 3:30 the hour hand left 3"
    );
}

#[test]
fn a_clock_without_a_time_draws_its_marks_and_no_hand() {
    let frame = tool(Readout::Clock(None));
    for degrees in [0.0, 45.0, 90.0, 135.0, 225.0, 270.0, 315.0] {
        assert!(
            lit_along(&frame, degrees, 120.0) < 40,
            "no hand points at {degrees} degrees"
        );
    }
    for hour in 0..12 {
        assert!(
            lit_along(&frame, f64::from(hour) * 30.0, 190.0) > 200,
            "a mark stands at hour {hour}"
        );
    }
}

#[test]
fn a_tool_states_whether_it_runs_and_names_the_end_that_shows() {
    let stopwatch = |elapsed_s, running| Readout::Stopwatch { elapsed_s, running };
    for (readout, state) in [
        (Readout::Clock(None), "Not set"),
        (
            Readout::Clock(Some(TimeOfDay {
                hour: 0,
                minute: 0,
                second: 0,
            })),
            "",
        ),
        (countdown(300, 300, false, false), "Ready"),
        (countdown(200, 300, true, false), "Running"),
        (countdown(200, 300, false, false), "Paused"),
        (countdown(0, 300, false, true), "Done"),
        (countdown(0, 300, false, false), "Paused"),
        (stopwatch(0, false), "Ready"),
        (stopwatch(5, true), "Running"),
        (stopwatch(5, false), "Paused"),
        (focus(Phase::Work, 1_500, false, false), "Work ready"),
        (focus(Phase::Work, 900, true, false), "Work"),
        (focus(Phase::Work, 900, false, false), "Work paused"),
        (focus(Phase::Rest, 300, false, true), "Work done"),
        (focus(Phase::LongRest, 900, false, true), "Work done"),
        (focus(Phase::Work, 1_500, false, true), "Rest done"),
        (focus(Phase::Rest, 300, false, false), "Rest ready"),
        (focus(Phase::LongRest, 600, true, false), "Long rest"),
        (
            focus(Phase::LongRest, 600, false, false),
            "Long rest paused",
        ),
        (alarm(7, 0, false, false, false), "Off"),
        (alarm(7, 0, false, true, false), "Off"),
        (alarm(7, 0, true, false, false), "Clock not set"),
        (alarm(7, 0, true, true, false), "On"),
        (alarm(7, 0, true, true, true), "Ringing"),
    ] {
        assert_eq!(ToolView { readout }.state(), state, "{readout:?}");
    }
}

#[test]
fn the_digits_of_a_tool_keep_their_cells_when_one_digit_changes() {
    let ten = tool(countdown(600, 600, false, false));
    let eleven = tool(countdown(660, 660, false, false));
    let right = |frame: &[u8]| -> Vec<u8> {
        frame
            .chunks(466)
            .flat_map(|row| row[233..].iter().copied())
            .collect()
    };
    assert!(ten != eleven, "the minutes differ");
    assert!(
        right(&ten) == right(&eleven),
        "the colon and the seconds keep their columns"
    );
}

#[test]
fn a_tool_draws_its_share_of_the_time_along_the_rim() {
    let ended = rim(&tool(countdown(0, 600, false, true)));
    let half = rim(&tool(countdown(300, 600, true, false)));
    let full = rim(&tool(countdown(600, 600, false, false)));
    assert!(ended > 1_000, "the track shows without a share: {ended}");
    assert!(half > ended + 5_000, "{half}");
    assert!(full > half + 5_000, "{full}");
    let middle = f64::from(half - ended) / f64::from(full - ended);
    assert!((0.47..0.53).contains(&middle), "{middle:.3}");
    assert_eq!(
        rim(&tool(Readout::Clock(None))),
        0,
        "a clock without a time has no share to draw"
    );
    assert_eq!(
        rim(&tool(alarm(7, 0, true, true, false))),
        0,
        "an alarm has no share to draw"
    );
}

#[test]
fn the_display_list_names_each_display_setting_with_its_present_value() {
    let rows = [
        (Icon::LightMode, "Brightness", "60%"),
        (Icon::Timer, "Dim after", "10 s"),
        (Icon::Bedtime, "Screen off", "1 min"),
        (Icon::ScreenRotation, "Rotation", "0 deg"),
    ];
    for (index, chosen) in Setting::DISPLAY.into_iter().enumerate() {
        let list = DisplayList {
            chosen,
            settings: Settings::DEFAULT,
        };
        assert!(
            drawn(|canvas| list.draw(canvas)) == listed("Display", &rows, index),
            "{chosen:?}"
        );
    }
}

#[test]
fn the_device_list_shows_the_battery_percentage_or_dashes_without_one() {
    for (battery, value) in [
        (present(82, Charge::Discharging), "82%"),
        (present(100, Charge::Charged), "100%"),
        (Battery::Absent, "--%"),
        (Battery::Unread, "--%"),
    ] {
        let rows = [
            (Icon::BatteryFull, "Battery", value),
            (Icon::Check, "Diagnostics", ""),
            (Icon::VolumeUp, "Audio", ""),
            (Icon::Mic, "Microphones", ""),
            (Icon::Info, "Program", ""),
        ];
        for (index, chosen) in DeviceRow::ALL.into_iter().enumerate() {
            let list = DeviceList { chosen, battery };
            assert!(
                drawn(|canvas| list.draw(canvas)) == listed("Device", &rows, index),
                "{battery:?} {chosen:?}"
            );
        }
    }
}

const fn present(percent: u8, charge: Charge) -> Battery {
    match StateOfCharge::new(percent) {
        Some(level) => Battery::Present { level, charge },
        None => unreachable!(),
    }
}

#[test]
fn the_battery_view_states_its_charge_and_what_its_charger_does() {
    for (battery, digits, state) in [
        (present(82, Charge::Charging), "82%", "Charging"),
        (present(100, Charge::Charged), "100%", "Charged"),
        (present(7, Charge::Discharging), "7%", "On battery"),
        (present(0, Charge::Idle), "0%", "Not charging"),
        (Battery::Absent, "--%", "No battery"),
        (Battery::Unread, "--%", "Not read"),
    ] {
        let view = BatteryView { battery };
        assert_eq!(view.digits().as_str(), digits, "{battery:?}");
        assert_eq!(view.state(), state, "{battery:?}");
    }
}

#[test]
fn the_battery_view_draws_its_charge_along_the_rim() {
    let battery = |battery| rim(&drawn(|canvas| BatteryView { battery }.draw(canvas)));
    let empty = battery(present(0, Charge::Discharging));
    let half = battery(present(50, Charge::Discharging));
    let full = battery(present(100, Charge::Discharging));
    assert!(empty > 1_000, "the track shows without a charge: {empty}");
    assert!(half > empty + 5_000, "{half}");
    assert!(full > half + 5_000, "{full}");
    let middle = f64::from(half - empty) / f64::from(full - empty);
    assert!((0.47..0.53).contains(&middle), "{middle:.3}");
    for unknown in [Battery::Absent, Battery::Unread] {
        assert_eq!(battery(unknown), 0, "{unknown:?} has no charge to draw");
    }
}

#[test]
fn the_diagnostics_list_names_each_sheet() {
    let rows = [
        (Icon::SwapVert, "Bus", ""),
        (Icon::Usb, "USB", ""),
        (Icon::SdCard, "Card", ""),
        (Icon::SwapHoriz, "Host link", ""),
        (Icon::Apps, "Profiles", ""),
    ];
    for (index, chosen) in Sheet::LISTED.into_iter().enumerate() {
        let list = DiagnosticsList { chosen };
        assert!(
            drawn(|canvas| list.draw(canvas)) == listed("Diagnostics", &rows, index),
            "{chosen:?}"
        );
    }
}

#[test]
fn the_card_sheet_states_the_answer_with_the_size_and_the_free_space() {
    let lines = |answer| {
        CardSheet { answer }
            .lines()
            .map(|line| line.as_str().to_owned())
    };
    let hint = "BOOT checks again";
    assert_eq!(lines(None), ["Not checked", "Size -", "Free -", hint]);
    assert_eq!(
        lines(Some(CardAnswer::Silent)),
        ["No card", "Size -", "Free -", hint]
    );
    assert_eq!(
        lines(Some(CardAnswer::Unformatted)),
        ["No file system", "Size -", "Free -", hint]
    );
    assert_eq!(
        lines(Some(CardAnswer::Ready {
            size: 31_914_983_424,
            free: 1_000_000_000,
        })),
        ["Card ready", "Size 31.9 GB", "Free 1.0 GB", hint]
    );
    assert_eq!(
        lines(Some(CardAnswer::Ready {
            size: 999_999_999,
            free: 999_999,
        })),
        ["Card ready", "Size 999 MB", "Free 999 kB", hint],
        "each unit takes the whole count of its own size and drops the rest"
    );
    assert_eq!(
        lines(Some(CardAnswer::Ready {
            size: u64::MAX,
            free: 0,
        })),
        ["Card ready", "Size 18446744073.7 GB", "Free 0 kB", hint]
    );
}

#[test]
fn the_link_sheet_states_each_counter_up_to_five_digits() {
    let lines = |counters| {
        LinkSheet { counters }
            .lines()
            .map(|line| line.as_str().to_owned())
    };
    assert_eq!(
        lines(LinkCounters::START),
        ["Frames 0", "Refused 0", "Departures 0"]
    );
    assert_eq!(
        lines(LinkCounters {
            frames: 99_999,
            refused: 100_000,
            departures: u32::MAX,
        }),
        ["Frames 99999", "Refused 99999+", "Departures 99999+"]
    );
}

#[test]
fn the_wifi_sheet_states_the_link_the_failed_joins_the_network_time_and_the_broker() {
    let lines = |station, time| {
        WifiSheet {
            reading: WifiReading { station, time },
            broker: ClientPhase::Unset,
        }
        .lines()
        .map(|line| line.as_str().to_owned())
    };
    assert_eq!(
        WifiSheet {
            reading: WifiReading::START,
            broker: ClientPhase::Unset,
        }
        .lines()
        .map(|line| line.as_str().to_owned()),
        [
            "No network",
            "Failed joins 0",
            "Time not synced",
            "No broker"
        ]
    );
    for (broker, words) in [
        (ClientPhase::Unset, "No broker"),
        (ClientPhase::Parked, "Broker waits for Wi-Fi"),
        (ClientPhase::Connecting, "Connecting to broker"),
        (ClientPhase::Connected, "Broker connected"),
    ] {
        let shown = WifiSheet {
            reading: WifiReading::START,
            broker,
        }
        .lines()
        .map(|line| line.as_str().to_owned());
        assert_eq!(shown[3], words, "{broker:?}");
    }
    for (station, words, failures) in [
        (
            Station::Joining { failures: 0 },
            "Joining",
            "Failed joins 0",
        ),
        (
            Station::Joining { failures: 2 },
            "Joining",
            "Failed joins 2",
        ),
        (
            Station::Waiting { failures: 3 },
            "Waiting to join",
            "Failed joins 3",
        ),
        (
            Station::Waiting { failures: u16::MAX },
            "Waiting to join",
            "Failed joins 65535",
        ),
        (Station::Up { failures: 0 }, "Joined", "Failed joins 0"),
        (Station::Up { failures: 4 }, "Joined", "Failed joins 0"),
    ] {
        assert_eq!(
            lines(station, TimeSync::Unsynced),
            [words, failures, "Time not synced", "No broker"],
            "{station:?}"
        );
    }
    assert_eq!(
        lines(Station::Up { failures: 0 }, TimeSync::Synced)[2],
        "Time synced",
        "a synchronized clock"
    );
    assert_eq!(
        lines(Station::Up { failures: 1 }, TimeSync::Failed)[2],
        "Time sync failed",
        "a network that gave no time"
    );
}

#[test]
fn the_audio_sheet_states_the_path_and_each_counter_up_to_five_digits() {
    let lines = |counters| {
        AudioSheet { counters }
            .lines()
            .map(|line| line.as_str().to_owned())
    };
    assert_eq!(
        lines(AudioCounters::START),
        ["Path closed", "Sounds 0", "Refused 0", "Dropped 0"]
    );
    for (path, words) in [
        (CodecPath::Running, "Path running"),
        (CodecPath::Stopped, "Path stopped"),
        (CodecPath::Failed, "Path failed"),
    ] {
        assert_eq!(
            lines(AudioCounters {
                path: Some(path),
                sounds: 99_999,
                refused: 100_000,
                dropped: u32::MAX,
            }),
            [words, "Sounds 99999", "Refused 99999+", "Dropped 99999+"]
        );
    }
}

#[test]
fn the_microphones_sheet_states_the_input_path_and_the_level_of_each_microphone() {
    let lines = |reading| {
        MicrophonesSheet { reading }
            .lines()
            .map(|line| line.as_str().to_owned())
    };
    assert_eq!(
        lines(MicrophoneReading::START),
        ["Input closed", "Left --", "Right --"]
    );
    for (path, words) in [
        (CodecPath::Running, "Input running"),
        (CodecPath::Stopped, "Input stopped"),
        (CodecPath::Failed, "Input failed"),
    ] {
        assert_eq!(
            lines(MicrophoneReading {
                path: Some(path),
                peaks: [Some(32_768), Some(0)],
            }),
            [words, "Left 0 dB", "Right silent"]
        );
    }
    assert_eq!(
        lines(MicrophoneReading {
            path: Some(CodecPath::Running),
            peaks: [Some(1), Some(259)],
        }),
        ["Input running", "Left -90 dB", "Right -42 dB"]
    );
}

fn program_lines(reading: ProgramReading) -> [String; 5] {
    ProgramSheet { reading }
        .lines()
        .map(|line| line.as_str().to_owned())
}

#[test]
fn the_program_sheet_states_the_start_and_the_counters_of_the_program() {
    assert_eq!(
        program_lines(ProgramReading::UNREAD),
        [
            "Not read",
            "Reads --/s, lost 0",
            "Guard repairs 0",
            "Panel starts 0",
            "Stack free --"
        ]
    );
    assert_eq!(
        program_lines(ProgramReading {
            start: Some(ProgramStart::STARTED),
            read_rate: Some(2_000),
            lost: 3,
            repairs: 1,
            panel_starts: 2,
            stack_free: Some(49_112),
        }),
        [
            "All parts started",
            "Reads 2000/s, lost 3",
            "Guard repairs 1",
            "Panel starts 2",
            "Stack free 49112 B"
        ]
    );
}

#[test]
fn the_program_sheet_names_each_part_that_failed_to_start_in_the_order_of_the_start() {
    let started = ProgramStart::STARTED;
    for (start, words) in [
        (
            ProgramStart {
                usb: false,
                ..started
            },
            "USB failed",
        ),
        (
            ProgramStart {
                guard: false,
                ..started
            },
            "Guard failed",
        ),
        (
            ProgramStart {
                store: false,
                ..started
            },
            "Store failed",
        ),
        (
            ProgramStart {
                stream: false,
                ..started
            },
            "Stream failed",
        ),
        (
            ProgramStart {
                guard: false,
                stream: false,
                ..started
            },
            "Guard, stream failed",
        ),
        (
            ProgramStart {
                usb: false,
                guard: false,
                store: false,
                stream: false,
            },
            "No part started",
        ),
    ] {
        let [first, ..] = program_lines(ProgramReading {
            start: Some(start),
            ..ProgramReading::UNREAD
        });
        assert_eq!(first, words, "{start:?}");
    }
}

#[test]
fn the_program_sheet_shows_each_counter_up_to_five_digits_and_the_whole_free_stack() {
    let [_, reads, repairs, starts, stack] = program_lines(ProgramReading {
        start: Some(ProgramStart::STARTED),
        read_rate: Some(u32::MAX),
        lost: u32::MAX,
        repairs: u32::MAX,
        panel_starts: u32::MAX,
        stack_free: Some(u32::MAX),
    });
    assert_eq!(
        [reads, repairs, starts, stack],
        [
            "Reads 99999+/s, lost 99999+",
            "Guard repairs 99999+",
            "Panel starts 99999+",
            "Stack free 4294967295 B"
        ]
    );
}

#[test]
fn the_profiles_sheet_states_the_slot_in_use_and_names_each_slot_or_states_it_empty() {
    let lines = |shelf| {
        ProfilesSheet { shelf }
            .lines()
            .map(|line| line.as_str().to_owned())
    };
    let names = [Name::new("Desk"), None, Name::new("Mixer"), None];
    assert_eq!(
        lines(Shelf { names, in_use: 2 }),
        ["Slot 3 in use", "1 Desk", "2 Empty", "3 Mixer", "4 Empty"]
    );
    assert_eq!(
        lines(Shelf { names, in_use: 0 }),
        ["Slot 1 in use", "1 Desk", "2 Empty", "3 Mixer", "4 Empty"]
    );
}

#[test]
fn the_usb_sheet_states_the_host_and_each_counter_up_to_five_digits() {
    let lines = |counters| {
        UsbSheet { counters }
            .lines()
            .map(|line| line.as_str().to_owned())
    };
    assert_eq!(
        lines(UsbCounters::UNREAD),
        [
            "No host",
            "Taken 0",
            "Failed 0",
            "Downs 0",
            "MIDI dropped 0"
        ]
    );
    assert_eq!(
        lines(UsbCounters {
            ready: true,
            taken: 99_999,
            failed: 100_000,
            downs: 12,
            midi_dropped: u32::MAX,
        }),
        [
            "Host ready",
            "Taken 99999",
            "Failed 99999+",
            "Downs 12",
            "MIDI dropped 99999+"
        ]
    );
}

const POWER: PowerRegisters = PowerRegisters {
    identity: 0x4A,
    status_1: 0x08,
    status_2: 0x40,
    percent: 0x52,
};

#[test]
fn the_bus_sheet_states_each_answer_of_each_chip() {
    let read = BusAnswers {
        power: Answer::Read(POWER),
        motion: Answer::Read(MotionAnswer {
            identity: 0x05,
            set_up: true,
            sample: Some([i16::MIN, 0, 4096]),
        }),
        clock: Answer::Read(ClockAnswer {
            stopped: true,
            free_byte: 0xA4,
        }),
    };
    assert_eq!(
        BusSheet { answers: read }
            .lines()
            .map(|line| line.as_str().to_owned()),
        [
            "Power 4A 08 40 52",
            "Motion 05 set up",
            "Sample -32768 0 4096",
            "Clock stopped A4",
        ]
        .map(str::to_owned)
    );
    let other = BusAnswers {
        power: Answer::Silent,
        motion: Answer::Foreign(0x6A),
        clock: Answer::Read(ClockAnswer {
            stopped: false,
            free_byte: 0x00,
        }),
    };
    assert_eq!(
        BusSheet { answers: other }
            .lines()
            .map(|line| line.as_str().to_owned()),
        [
            "Power no answer",
            "Motion chip 6A",
            "Sample none",
            "Clock running 00",
        ]
        .map(str::to_owned)
    );
    let unset = BusAnswers {
        motion: Answer::Read(MotionAnswer {
            identity: 0x05,
            set_up: false,
            sample: None,
        }),
        ..BusAnswers::UNREAD
    };
    assert_eq!(
        BusSheet { answers: unset }
            .lines()
            .map(|line| line.as_str().to_owned()),
        [
            "Power not read",
            "Motion 05 no setup",
            "Sample none",
            "Clock not read",
        ]
        .map(str::to_owned)
    );
}

const TOP_ROWS: usize = 110;

#[test]
fn the_layer_view_names_no_transport_at_the_top() {
    let view = LayerView {
        layer: ENTRIES[0],
        index: 0,
        count: 3,
        level: None,
    };
    let frame = drawn(|canvas| view.draw(canvas));
    assert!(
        frame[..TOP_ROWS * 466].iter().all(|pixel| *pixel == 0),
        "the layer view shows only while a host takes reports, so it names none"
    );
}

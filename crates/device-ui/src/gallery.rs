use crate::{
    canvas::{Canvas, Ink},
    geometry::{Angle, Length, Position, Rectangle, Sweep},
    icon::{Icon, IconSize},
    screen::{
        AudioSheet, BatteryView, BluetoothList, BusSheet, CardSheet, DeviceList, DiagnosticsList,
        DialView, DisplayList, Entry, GaugesSheet, KeyGrid, LayerView, Level, LinkSheet, ListView,
        MicrophonesSheet, ProfilesSheet, ProgramSheet, RingMenu, Row, Shelf, SystemList,
        TimersList, ToolList, ToolView, UsbSheet, WifiSheet, WirelessList,
    },
    text::{Align, TextStyle},
};
use device_core::{
    binding::Name,
    diagnostics::{
        Answer, AudioCounters, BusAnswers, CardAnswer, ClockAnswer, CodecPath, LinkCounters,
        MicrophoneReading, MotionAnswer, PowerRegisters, ProgramReading, ProgramStart, Sheet,
        TimeSync, UsbCounters, WifiReading,
    },
    host::{Dial, Gauge, Gauges, HostGauges},
    mqtt::ClientPhase,
    power::{Battery, Charge, StateOfCharge},
    settings::{RadioHost, Setting, Settings},
    system::{BluetoothRow, DeviceRow, Holdings, SystemRow, ToolRow, WirelessRow},
    tools::{MinuteOfDay, Phase, Readout, TimeOfDay, Tool},
    wifi::Station,
};

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub name: &'static str,
    pub draw: fn(&mut Canvas<'_>),
}

pub const SAMPLES: [Sample; 36] = [
    Sample {
        name: "shapes",
        draw: shapes,
    },
    Sample {
        name: "text",
        draw: text,
    },
    Sample {
        name: "icons",
        draw: icons,
    },
    Sample {
        name: "layer-with-level",
        draw: layer_with_level,
    },
    Sample {
        name: "layer-without-level",
        draw: layer_without_level,
    },
    Sample {
        name: "ring-menu",
        draw: ring_menu,
    },
    Sample {
        name: "key-grid",
        draw: key_grid,
    },
    Sample {
        name: "settings-list",
        draw: settings_list,
    },
    Sample {
        name: "diagnostics-list",
        draw: diagnostics_list,
    },
    Sample {
        name: "system-list",
        draw: |canvas| {
            SystemList {
                rows: &[
                    SystemRow::Keys,
                    SystemRow::Settings,
                    SystemRow::Tools,
                    SystemRow::Device,
                ],
                chosen: SystemRow::Settings,
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "device-list",
        draw: |canvas| {
            DeviceList {
                chosen: DeviceRow::Battery,
                battery: StateOfCharge::new(82).map_or(Battery::Unread, |level| Battery::Present {
                    level,
                    charge: Charge::Discharging,
                }),
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "wireless-list",
        draw: |canvas| {
            WirelessList {
                rows: &WirelessRow::ALL,
                chosen: WirelessRow::Bluetooth,
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "bluetooth-list",
        draw: |canvas| {
            BluetoothList {
                chosen: BluetoothRow::Setting(Setting::RadioHost),
                settings: Settings::DEFAULT.with_radio_host(RadioHost::Second),
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "bus-sheet",
        draw: |canvas| {
            BusSheet {
                answers: BusAnswers {
                    power: Answer::Read(PowerRegisters {
                        identity: 0x4A,
                        status_1: 0x08,
                        status_2: 0x40,
                        percent: 0x52,
                    }),
                    motion: Answer::Read(MotionAnswer {
                        identity: 0x05,
                        set_up: true,
                        sample: Some([-12, 37, 4091]),
                    }),
                    clock: Answer::Read(ClockAnswer {
                        stopped: false,
                        free_byte: 0xA4,
                    }),
                },
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "usb-sheet",
        draw: |canvas| {
            UsbSheet {
                counters: UsbCounters {
                    ready: true,
                    taken: 1_284,
                    failed: 0,
                    downs: 2,
                    midi_dropped: 5,
                },
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "link-sheet",
        draw: |canvas| {
            LinkSheet {
                counters: LinkCounters {
                    frames: 482,
                    refused: 3,
                    departures: 1,
                },
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "profiles-sheet",
        draw: |canvas| {
            ProfilesSheet {
                shelf: Shelf {
                    names: [Name::new("Desk"), None, Name::new("Mixer"), None],
                    in_use: 2,
                },
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "audio-sheet",
        draw: |canvas| {
            AudioSheet {
                counters: AudioCounters {
                    path: Some(CodecPath::Running),
                    sounds: 128,
                    refused: 2,
                    dropped: 1,
                },
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "microphones-sheet",
        draw: |canvas| {
            MicrophonesSheet {
                reading: MicrophoneReading {
                    path: Some(CodecPath::Running),
                    peaks: [Some(518), Some(259)],
                },
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "program-sheet",
        draw: |canvas| {
            ProgramSheet {
                reading: ProgramReading {
                    start: Some(ProgramStart {
                        stream: false,
                        ..ProgramStart::STARTED
                    }),
                    read_rate: Some(2_000),
                    lost: 0,
                    repairs: 3,
                    panel_starts: 1,
                    stack_free: Some(49_112),
                },
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "wifi-sheet",
        draw: |canvas| {
            WifiSheet {
                reading: WifiReading {
                    station: Station::Waiting { failures: 3 },
                    time: TimeSync::Synced,
                },
                broker: ClientPhase::Connecting,
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "card-sheet",
        draw: |canvas| {
            CardSheet {
                answer: Some(CardAnswer::Ready {
                    size: 31_914_983_424,
                    free: 27_442_315_264,
                }),
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "display-list",
        draw: |canvas| {
            DisplayList {
                chosen: Setting::DimAfter,
                settings: Settings::DEFAULT,
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "battery-charging",
        draw: |canvas| {
            BatteryView {
                battery: StateOfCharge::new(64).map_or(Battery::Unread, |level| Battery::Present {
                    level,
                    charge: Charge::Charging,
                }),
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "tool-list",
        draw: |canvas| {
            ToolList {
                chosen: ToolRow::Timers,
                holdings: Holdings {
                    gauges: true,
                    credentials: true,
                },
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "clock",
        draw: |canvas| {
            tool(
                canvas,
                Readout::Clock(Some(TimeOfDay {
                    hour: 21,
                    minute: 34,
                    second: 15,
                })),
            );
        },
    },
    Sample {
        name: "timer-running",
        draw: |canvas| {
            tool(
                canvas,
                Readout::Countdown {
                    left_s: 192,
                    set_s: 300,
                    running: true,
                    done: false,
                },
            );
        },
    },
    Sample {
        name: "timer-done",
        draw: |canvas| {
            tool(
                canvas,
                Readout::Countdown {
                    left_s: 0,
                    set_s: 300,
                    running: false,
                    done: true,
                },
            );
        },
    },
    Sample {
        name: "stopwatch-past-an-hour",
        draw: |canvas| {
            tool(
                canvas,
                Readout::Stopwatch {
                    elapsed_s: 4_517,
                    running: true,
                },
            );
        },
    },
    Sample {
        name: "focus-rest-ready",
        draw: |canvas| {
            tool(
                canvas,
                Readout::Focus {
                    phase: Phase::Rest,
                    left_s: 300,
                    works: 2,
                    running: false,
                    done: false,
                },
            );
        },
    },
    Sample {
        name: "alarm-on",
        draw: |canvas| {
            if let Some(at) = MinuteOfDay::at(6, 30) {
                tool(
                    canvas,
                    Readout::Alarm {
                        at,
                        armed: true,
                        clock_set: true,
                        done: false,
                    },
                );
            }
        },
    },
    Sample {
        name: "timers-list",
        draw: |canvas| {
            TimersList {
                chosen: Tool::Stopwatch,
            }
            .draw(canvas);
        },
    },
    Sample {
        name: "host-dial",
        draw: |canvas| {
            if let Ok(dial) = Dial::new(b"Room temp", -20, 40, 21) {
                DialView { dial }.draw(canvas);
            }
        },
    },
    Sample {
        name: "gauges-sheet",
        draw: |canvas| {
            gauges(canvas, false);
        },
    },
    Sample {
        name: "gauges-host-left",
        draw: |canvas| {
            gauges(canvas, true);
        },
    },
    Sample {
        name: "gauges-empty",
        draw: |canvas| {
            GaugesSheet {
                gauges: HostGauges::Unset,
            }
            .draw(canvas);
        },
    },
];

fn gauges(canvas: &mut Canvas<'_>, left: bool) {
    let (Some(cpu), Some(memory), Some(swap), Some(disk)) = (
        Gauge::new(b"CPU", 37),
        Gauge::new(b"Memory", 70),
        Gauge::new(b"Swap", 5),
        Gauge::new(b"Disk", 100),
    ) else {
        return;
    };
    if let Some(gauges) = Gauges::new(&[cpu, memory, swap, disk]) {
        GaugesSheet {
            gauges: if left {
                HostGauges::Left(gauges)
            } else {
                HostGauges::Live(gauges)
            },
        }
        .draw(canvas);
    }
}

fn tool(canvas: &mut Canvas<'_>, readout: Readout) {
    ToolView { readout }.draw(canvas);
}

const fn entry(icon: Icon, label: &'static str) -> Entry<'static> {
    Entry { icon, label }
}

const fn row(icon: Icon, label: &'static str, value: &'static str) -> Row<'static> {
    Row {
        entry: entry(icon, label),
        value,
    }
}

const LAYERS: [Entry<'static>; 5] = [
    entry(Icon::VolumeUp, "Volume"),
    entry(Icon::SwapVert, "Scroll"),
    entry(Icon::PlayPause, "Media"),
    entry(Icon::Settings, "Settings"),
    entry(Icon::Info, "Diagnostics"),
];

fn layer_with_level(canvas: &mut Canvas<'_>) {
    LayerView {
        layer: LAYERS[0],
        index: 0,
        count: 3,
        level: Some(Level::percent(60)),
    }
    .draw(canvas);
}

fn layer_without_level(canvas: &mut Canvas<'_>) {
    LayerView {
        layer: LAYERS[1],
        index: 1,
        count: 3,
        level: None,
    }
    .draw(canvas);
}

fn ring_menu(canvas: &mut Canvas<'_>) {
    RingMenu {
        entries: &LAYERS,
        chosen: 1,
    }
    .draw(canvas);
}

fn key_grid(canvas: &mut Canvas<'_>) {
    KeyGrid {
        title: "Edit",
        keys: &[
            entry(Icon::Undo, "Undo"),
            entry(Icon::Redo, "Redo"),
            entry(Icon::ContentCut, "Cut"),
            entry(Icon::ContentCopy, "Copy"),
            entry(Icon::ContentPaste, "Paste"),
        ],
        more: true,
        chosen: 2,
    }
    .draw(canvas);
}

fn settings_list(canvas: &mut Canvas<'_>) {
    ListView {
        title: "Settings",
        rows: &[
            row(Icon::LightMode, "Brightness", "60%"),
            row(Icon::Timer, "Dim after", "30 s"),
            row(Icon::Bedtime, "Screen off", "2 min"),
            row(Icon::Vibration, "Vibration", "Medium"),
            row(Icon::Keyboard, "Keyboard", "US"),
            row(Icon::ScreenRotation, "Rotation", "0"),
        ],
        chosen: 1,
    }
    .draw(canvas);
}

fn diagnostics_list(canvas: &mut Canvas<'_>) {
    DiagnosticsList { chosen: Sheet::Usb }.draw(canvas);
}

fn shapes(canvas: &mut Canvas<'_>) {
    canvas.ring(Position::CENTER, Length::px(230), Length::px(6), Ink::White);
    canvas.arc(
        Position::CENTER,
        Length::px(214),
        Length::px(20),
        Angle::degrees(225),
        Sweep::degrees(180),
        Ink::White,
    );
    canvas.disc(Position::px(150, 170), Length::px(48), Ink::White);
    canvas.disc(Position::px(150, 170), Length::px(30), Ink::Black);
    canvas.rounded_rectangle(
        Rectangle {
            left: Length::px(220),
            top: Length::px(122),
            width: Length::px(150),
            height: Length::px(96),
        },
        Length::px(24),
        Ink::White,
    );
    canvas.capsule(
        Position::px(110, 300),
        Position::px(356, 300),
        Length::px(28),
        Ink::White,
    );
    canvas.capsule(
        Position::px(150, 350),
        Position::px(316, 390),
        Length::px(6),
        Ink::White,
    );
}

fn text(canvas: &mut Canvas<'_>) {
    let lines = [
        (TextStyle::Caption, 96, "Caption 28: 0123456789"),
        (TextStyle::Body, 146, "Body 36: Scroll"),
        (TextStyle::Title, 210, "Title 48: Media"),
        (TextStyle::Value, 330, "12:45"),
        (TextStyle::Caption, 390, "Volume ~ {quick} #7"),
    ];
    for (style, baseline, line) in lines {
        canvas.text(
            style,
            line,
            Position::px(233, baseline),
            Align::Middle,
            Ink::White,
        );
    }
}

const MIDDLE: i32 = 233;
const SHEET_ROWS: [usize; 6] = [6, 7, 7, 7, 7, 6];

const _: () = {
    let mut places = 0;
    let mut row = 0;
    while row < SHEET_ROWS.len() {
        places += SHEET_ROWS[row];
        row += 1;
    }
    assert!(places >= Icon::ALL.len(), "the icon sheet holds every icon");
};

fn icons(canvas: &mut Canvas<'_>) {
    const COLUMN_PITCH: i32 = 58;
    const ROW_PITCH: i32 = 56;
    let rows = i32::try_from(SHEET_ROWS.len()).unwrap_or(0);
    let mut icons = Icon::ALL.iter();
    for (row, count) in (0_i32..).zip(SHEET_ROWS) {
        let count = i32::try_from(count).unwrap_or(0);
        let y = MIDDLE + (2 * row - (rows - 1)) * ROW_PITCH / 2;
        for column in 0..count {
            let Some(icon) = icons.next() else {
                return;
            };
            let x = MIDDLE + (2 * column - (count - 1)) * COLUMN_PITCH / 2;
            canvas.icon(*icon, IconSize::Small, Position::px(x, y), Ink::White);
        }
    }
}

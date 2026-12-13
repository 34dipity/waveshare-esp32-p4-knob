use device_core::{
    app::View,
    binding::{Action, Layer, Name, Page, Profile, ProfileFault, SoftKey},
    diagnostics::{
        Answer, AudioCounters, BusAnswers, CardAnswer, ClockAnswer, CodecPath, LinkCounters,
        MicrophoneReading, MotionAnswer, PowerRegisters, ProgramReading, ProgramStart, Sheet,
        TimeSync, UsbCounters, WifiReading,
    },
    host::{Dial, Gauge, GaugeLabel, Gauges, HostGauges},
    icon::Icon,
    layout::GRID_CELLS,
    mqtt::ClientPhase,
    power::{Battery, Charge, StateOfCharge},
    profile::SLOTS,
    registry::DESK,
    settings::{Setting, Settings},
    system::{BluetoothRow, Radios, ReportHost, SystemRows, ToolRow, WirelessRow},
    tools::{MinuteOfDay, Phase, Readout, Tool},
    wifi::Station,
};
use device_ui::{
    scene::{self, Status},
    screen::{Entry, LayerView, Level, ListView, Row, Shelf},
};

use crate::support::Frame;

fn pixels(profile: &Profile, view: View, volume: Option<u8>) -> Vec<u16> {
    pixels_on(profile, view, volume, Radios::BOTH)
}

fn pixels_on(profile: &Profile, view: View, volume: Option<u8>, radios: Radios) -> Vec<u16> {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    scene::draw(
        &mut canvas,
        profile,
        view,
        Settings::DEFAULT,
        Status {
            volume,
            battery: Battery::Unread,
            bus: BusAnswers::UNREAD,
            usb: UsbCounters::UNREAD,
            card: None,
            link: LinkCounters::START,
            shelf: Shelf {
                names: [None; SLOTS],
                in_use: 0,
            },
            audio: AudioCounters::START,
            microphones: MicrophoneReading::START,
            program: ProgramReading::UNREAD,
            wifi: WifiReading {
                station: Station::Joining { failures: 0 },
                ..WifiReading::START
            },
            broker: ClientPhase::Unset,
            gauges: HostGauges::Unset,
            radios,
            carrier: None,
        },
    );
    canvas.panel_pixels().collect()
}

#[test]
fn the_wireless_list_shows_the_rows_of_the_radio_parts_that_the_board_holds() {
    let wifi_alone = Radios {
        bluetooth: false,
        wifi: true,
    };
    let view = View::Wireless {
        chosen: WirelessRow::Wifi,
    };
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    ListView {
        title: "Wireless",
        rows: &[Row {
            entry: Entry {
                icon: Icon::Wifi,
                label: "Wi-Fi",
            },
            value: "",
        }],
        chosen: 0,
    }
    .draw(&mut canvas);
    let one_row: Vec<u16> = canvas.panel_pixels().collect();
    assert!(
        pixels_on(&DESK, view, None, wifi_alone) == one_row,
        "a board with Wi-Fi alone shows the row Wi-Fi alone"
    );
    assert!(
        pixels_on(&DESK, view, None, Radios::BOTH) != one_row,
        "a board with both parts shows the row Bluetooth above it"
    );
}

fn layer_view(profile: &Profile, layer: u8, level: Option<Level>) -> Vec<u16> {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    if let Some(shown) = profile.layer(layer) {
        let name = shown.name();
        LayerView {
            layer: Entry {
                icon: shown.icon(),
                label: name.as_str(),
            },
            index: layer,
            count: profile.layer_count(),
            level,
        }
        .draw(&mut canvas);
    }
    canvas.panel_pixels().collect()
}

#[test]
fn a_host_volume_shows_on_a_layer_that_turns_the_volume_alone() {
    let shown = pixels(&DESK, View::Layer(0), Some(40));
    assert!(
        shown == layer_view(&DESK, 0, Some(Level::percent(40))),
        "the volume layer"
    );
    assert!(
        shown != pixels(&DESK, View::Layer(0), None),
        "a volume changes the frame"
    );
    assert!(
        pixels(&DESK, View::Layer(1), Some(40)) == pixels(&DESK, View::Layer(1), None),
        "the scroll layer shows no volume"
    );
}

fn views(profile: &Profile) -> Vec<(View, Settings)> {
    let mut views = Vec::new();
    for layer in 0..profile.layer_count() {
        views.push((View::Layer(layer), Settings::DEFAULT));
        views.push((View::Menu { chosen: layer }, Settings::DEFAULT));
    }
    for setting in Setting::ALL {
        for chosen in 0..setting.choices() {
            let settings = setting.with(Settings::DEFAULT, chosen);
            for row in SystemRows::of(profile, Radios::BOTH, ReportHost::Present).as_slice() {
                views.push((View::System { chosen: *row }, settings));
            }
            for chosen in Setting::DISPLAY {
                views.push((View::Display { chosen }, settings));
            }
            for chosen in BluetoothRow::ALL {
                views.push((View::Bluetooth { chosen }, settings));
            }
            views.push((View::Values { setting, chosen }, Settings::DEFAULT));
        }
    }
    for page in 0..profile.page_count() {
        for chosen in (0..GRID_CELLS).filter_map(|cell| u8::try_from(cell).ok()) {
            views.push((View::Keys { page, chosen }, Settings::DEFAULT));
        }
    }
    for chosen in ToolRow::ALL {
        views.push((View::Tools { chosen }, Settings::DEFAULT));
    }
    for chosen in Tool::TIMERS {
        views.push((View::Timers { chosen }, Settings::DEFAULT));
    }
    for readout in WIDEST_READOUTS {
        views.push((View::Tool(readout), Settings::DEFAULT));
    }
    views.push((View::Battery, Settings::DEFAULT));
    for chosen in WirelessRow::ALL {
        views.push((View::Wireless { chosen }, Settings::DEFAULT));
    }
    for chosen in Sheet::LISTED {
        views.push((View::Diagnostics { chosen }, Settings::DEFAULT));
    }
    for sheet in Sheet::ALL {
        views.push((View::Sheet(sheet), Settings::DEFAULT));
    }
    views
}

const WIDEST_READOUTS: [Readout; 6] = [
    Readout::Clock(None),
    Readout::Countdown {
        left_s: 5_940,
        set_s: 5_940,
        running: false,
        done: false,
    },
    Readout::Stopwatch {
        elapsed_s: u32::MAX,
        running: false,
    },
    Readout::Focus {
        phase: Phase::LongRest,
        left_s: 899,
        works: 4,
        running: false,
        done: false,
    },
    Readout::Focus {
        phase: Phase::Work,
        left_s: 1_500,
        works: 4,
        running: false,
        done: true,
    },
    Readout::Alarm {
        at: match MinuteOfDay::new(0) {
            Some(at) => at,
            None => unreachable!(),
        },
        armed: true,
        clock_set: false,
        done: false,
    },
];

const WIDEST_BUS: BusAnswers = BusAnswers {
    power: Answer::Read(PowerRegisters {
        identity: 0xDB,
        status_1: 0xDB,
        status_2: 0xDB,
        percent: 0xDB,
    }),
    motion: Answer::Read(MotionAnswer {
        identity: 0xDB,
        set_up: false,
        sample: Some([i16::MIN; 3]),
    }),
    clock: Answer::Read(ClockAnswer {
        stopped: true,
        free_byte: 0xDB,
    }),
};

const WIDEST_USB: UsbCounters = UsbCounters {
    ready: true,
    taken: u32::MAX,
    failed: u32::MAX,
    downs: u32::MAX,
    midi_dropped: u32::MAX,
};

const WIDEST_LINK: LinkCounters = LinkCounters {
    frames: u32::MAX,
    refused: u32::MAX,
    departures: u32::MAX,
};

const WIDEST_AUDIO: AudioCounters = AudioCounters {
    path: Some(CodecPath::Running),
    sounds: u32::MAX,
    refused: u32::MAX,
    dropped: u32::MAX,
};

const WIDEST_MICROPHONES: MicrophoneReading = MicrophoneReading {
    path: Some(CodecPath::Running),
    peaks: [Some(1), Some(1)],
};

const WIDEST_PROGRAM: ProgramReading = ProgramReading {
    start: Some(ProgramStart {
        usb: true,
        guard: false,
        store: false,
        stream: false,
    }),
    read_rate: Some(u32::MAX),
    lost: u32::MAX,
    repairs: u32::MAX,
    panel_starts: u32::MAX,
    stack_free: Some(u32::MAX),
};

const WIDEST_WIFI: WifiReading = WifiReading {
    station: Station::Waiting { failures: u16::MAX },
    time: TimeSync::Failed,
};

const WIDEST_BROKER: ClientPhase = ClientPhase::Parked;

const WIDEST_SHELF: Shelf = Shelf {
    names: [Name::new("MMMMMMMMMMMM"); SLOTS],
    in_use: 0,
};

const WIDEST_CARD: Option<CardAnswer> = Some(CardAnswer::Ready {
    size: u64::MAX,
    free: u64::MAX,
});

const FULL_AND_IDLE: Battery = match StateOfCharge::new(100) {
    Some(level) => Battery::Present {
        level,
        charge: Charge::Idle,
    },
    None => unreachable!(),
};

fn cuts(profile: &Profile, view: View, settings: Settings) -> bool {
    cuts_with(profile, view, settings, WIDEST_PROGRAM)
}

fn cuts_with(profile: &Profile, view: View, settings: Settings, program: ProgramReading) -> bool {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    scene::draw(
        &mut canvas,
        profile,
        view,
        settings,
        Status {
            volume: None,
            battery: FULL_AND_IDLE,
            bus: WIDEST_BUS,
            usb: WIDEST_USB,
            card: WIDEST_CARD,
            link: WIDEST_LINK,
            shelf: WIDEST_SHELF,
            audio: WIDEST_AUDIO,
            microphones: WIDEST_MICROPHONES,
            program,
            wifi: WIDEST_WIFI,
            broker: WIDEST_BROKER,
            gauges: HostGauges::Unset,
            radios: Radios::BOTH,
            carrier: None,
        },
    );
    canvas.cut()
}

fn cuts_by_host(view: View, gauges: HostGauges) -> bool {
    let mut frame = Frame::new();
    let mut canvas = frame.canvas();
    scene::draw(
        &mut canvas,
        &DESK,
        view,
        Settings::DEFAULT,
        Status {
            volume: None,
            battery: FULL_AND_IDLE,
            bus: WIDEST_BUS,
            usb: WIDEST_USB,
            card: WIDEST_CARD,
            link: WIDEST_LINK,
            shelf: WIDEST_SHELF,
            audio: WIDEST_AUDIO,
            microphones: WIDEST_MICROPHONES,
            program: WIDEST_PROGRAM,
            wifi: WIDEST_WIFI,
            broker: WIDEST_BROKER,
            gauges,
            radios: Radios::BOTH,
            carrier: None,
        },
    );
    canvas.cut()
}

#[test]
fn no_label_of_a_host_cuts_a_text_of_the_dial_or_of_the_gauges_sheet() {
    for character in b' '..=b'~' {
        let label = [character; Name::CAPACITY];
        let Ok(dial) = Dial::new(&label, i16::MIN, i16::MAX, i16::MIN) else {
            unreachable!("a label of printable characters is valid");
        };
        assert!(
            !cuts_by_host(View::Dial(dial), HostGauges::Unset),
            "a dial labeled {:?}",
            char::from(character)
        );
        let widest = Gauge::new(&[character; GaugeLabel::CAPACITY], 100);
        let list = widest.and_then(|gauge| Gauges::new(&[gauge; Gauges::MOST]));
        let Some(list) = list else {
            unreachable!("a gauge of printable characters is valid");
        };
        for gauges in [HostGauges::Live(list), HostGauges::Left(list)] {
            assert!(
                !cuts_by_host(View::Sheet(Sheet::Gauges), gauges),
                "gauges labeled {:?}",
                char::from(character)
            );
        }
    }
    assert!(!cuts_by_host(View::Sheet(Sheet::Gauges), HostGauges::Unset));
}

#[test]
fn no_start_of_the_program_cuts_a_line_of_its_page() {
    for failed in 0_u8..16 {
        let start = ProgramStart {
            usb: failed & 1 == 0,
            guard: failed & 2 == 0,
            store: failed & 4 == 0,
            stream: failed & 8 == 0,
        };
        let reading = ProgramReading {
            start: Some(start),
            ..WIDEST_PROGRAM
        };
        assert!(
            !cuts_with(
                &DESK,
                View::Sheet(Sheet::Program),
                Settings::DEFAULT,
                reading
            ),
            "{start:?}"
        );
    }
}

#[test]
fn no_view_of_the_built_in_profile_cuts_a_text() {
    let views = views(&DESK);
    assert!(views.len() > 80, "{}", views.len());
    for (view, settings) in views {
        assert!(!cuts(&DESK, view, settings), "{view:?} under {settings:?}");
    }
}

#[test]
fn a_view_with_a_name_too_wide_for_its_place_reports_the_cut() -> Result<(), ProfileFault> {
    let wide = Name::new("WWWWWWWWWWWW");
    assert!(wide.is_some());
    let Some(wide) = wide else { return Ok(()) };
    let page = Page::new(wide, &[SoftKey::new(wide, Icon::Info, Action::None)]);
    assert!(page.is_some());
    let Some(page) = page else { return Ok(()) };
    let profile = Profile::new(wide, &[Layer::new(wide)], &[], 0)?.with_pages(&[page])?;
    let grid = View::Keys { page: 0, chosen: 0 };
    assert!(cuts(&profile, grid, Settings::DEFAULT));
    assert!(
        !cuts(&DESK, grid, Settings::DEFAULT),
        "the first page of the built-in profile"
    );
    let lost = View::Keys { page: 3, chosen: 0 };
    assert!(!cuts(&profile, lost, Settings::DEFAULT));
    Ok(())
}

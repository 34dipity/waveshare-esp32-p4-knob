use co5300::{
    Brightness, DISPLAY_OFF, DISPLAY_ON, RESET, ResetStep, SLEEP_IN, SLEEP_OUT, Step, start,
};
use core::num::NonZeroU16;
use device_core::{
    app::Light,
    binding::{
        Action, Hold, Layer, LayerChange, Name, Page, Profile, ProfileChange, SoftKey, Trigger,
    },
    broker::{self, Broker, Host, Secret},
    console::{CommandFault, LINE_CAPACITY, LineFault, Reply},
    diagnostics::{
        Answer, AudioCounters, BusAnswers, CardAnswer, ClockAnswer, CodecPath, LinkCounters,
        MicrophoneReading, MotionAnswer, PowerRegisters, ProgramReading, ProgramStart, TimeSync,
        UsbCounters, WifiReading,
    },
    hid::{
        Axis, ConsumerReport, ConsumerUsage, KeyCode, KeyboardReport, Modifiers, PointerReport,
        Report, ReportId,
    },
    host::{Dial, Gauge, Gauges, HostGauges},
    input::{contact::Point, target::Target},
    layout,
    midi::{Channel, Controller, Data, Encoding, MidiAction, Velocity},
    mqtt::{ClientPhase, Device, EventType, NodeName, Status},
    power::{Battery, Charge, StateOfCharge},
    record::{RecordFault, crc32},
    registry::DESK,
    settings::{
        Haptics, Home, KeyboardLayout, Percent, RadioHost, Rotation, Setting, Settings, Sound,
    },
    shift::Shift,
    sound::{Loudness, Voice},
    system::{
        Holdings, Radios, ReportHost, SettingsRow, SystemRow, SystemRows, ToolRow, WirelessRow,
        WirelessRows,
    },
    tools::{Alarm, MinuteOfDay, Readout, TimeOfDay, Tool},
    update::{self, Revision},
    wifi::{
        self, Credentials, FIRST_WAIT_US, Lengths, Passphrase, PassphraseFault,
        SYNCHRONIZED_WAIT_US, Ssid, Station,
    },
};
use device_preview::{
    bench,
    board::{
        Bench, BrokerHost, Burst, CodecTransfer, Incoming, Key, MqttStep, PanelStep, Part,
        PowerManager, Rig, Turn, WifiStep, canvas, payload,
    },
};
use device_runtime::ports::{Delivery, Drive, LinkLost};
use device_ui::{
    canvas::{Canvas, PIXELS},
    icon::Icon,
    screen::{
        AudioSheet, BatteryView, BusSheet, CardSheet, DialView, DisplayList, Entry, GaugesSheet,
        KeyGrid, LayerView, Level, LinkSheet, MicrophonesSheet, ProfilesSheet, ProgramSheet,
        RingMenu, SettingsList, Shelf, SystemList, ToolList, ToolView, UsbSheet, ValueList,
        WifiSheet, WirelessList,
    },
};
use host_link::{
    FRAME_CAPACITY, frame,
    message::{
        BrokerRecord, CHUNK_LIMIT, CredentialsRecord, DialLabel, Gauge as HostGauge, GaugeList,
        ImageChunk, Kind, Level as HostLevel, Message, Offset, Refusal, Slot,
    },
};
use p4knob_bsp::{
    audio::{SAMPLE_HZ, SIGNAL, SIGNAL_LOUDNESS, STREAM_LAG_MS, TICK, peak},
    haptics::pulse,
    timing::{CONTROLLER_PERIOD_US, KNOB_SAMPLE_US, TUNING},
};
use pcf85063::{Kept, write};
use std::io;

/// The frame of one layer as the panel takes it while a host takes reports, with the icon that the test expects.
fn layer_frame(profile: &Profile, layer: u8, icon: Icon) -> io::Result<Vec<u8>> {
    layer_frame_at(profile, layer, icon, Shift::MIDDLE)
}

/// The frame of the clock without a time, which the layer view shows while no host takes reports.
fn hostless_frame() -> io::Result<Vec<u8>> {
    tool_frame(Readout::Clock(None))
}

#[test]
fn the_layer_view_shows_the_clock_until_a_host_takes_reports() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let home = layer_frame(&DESK, 0, Icon::VolumeUp)?;
    assert!(
        bench.frames.last() == Some(&hostless_frame()?),
        "the clock before a link"
    );
    bench.radio(true)?;
    assert!(bench.frames.last() == Some(&home), "a radio host");
    bench.link(true)?;
    assert!(
        bench.frames.last() == Some(&home),
        "the USB host comes first"
    );
    bench.link(false)?;
    assert!(
        bench.frames.last() == Some(&home),
        "the radio host after the USB host left"
    );
    bench.radio(false)?;
    assert!(
        bench.frames.last() == Some(&hostless_frame()?),
        "the clock again"
    );
    Ok(())
}

/// The frame of one layer as the panel takes it at an offset.
fn layer_frame_at(profile: &Profile, layer: u8, icon: Icon, shift: Shift) -> io::Result<Vec<u8>> {
    let shown = profile
        .layer(layer)
        .ok_or_else(|| io::Error::other("the profile lacks the layer"))?;
    let name = shown.name();
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    LayerView {
        layer: Entry {
            icon,
            label: name.as_str(),
        },
        index: layer,
        count: profile.layer_count(),
        level: None,
    }
    .draw(&mut canvas);
    Ok(canvas
        .turned_pixels(Rotation::Upright, shift)
        .flat_map(u16::to_le_bytes)
        .collect())
}

/// The frame of the ring menu of a profile as the panel takes it, with one layer highlighted.
fn menu_frame(profile: &Profile, chosen: u8) -> io::Result<Vec<u8>> {
    let layers: Vec<(Icon, Name)> = (0..profile.layer_count())
        .filter_map(|index| profile.layer(index))
        .map(|layer| (layer.icon(), layer.name()))
        .collect();
    let entries: Vec<Entry<'_>> = layers
        .iter()
        .map(|(icon, name)| Entry {
            icon: *icon,
            label: name.as_str(),
        })
        .collect();
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    RingMenu {
        entries: &entries,
        chosen: usize::from(chosen),
    }
    .draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// The frame of the system list of the built-in profile as the panel takes it, with one row highlighted.
fn system_frame(chosen: SystemRow) -> io::Result<Vec<u8>> {
    system_frame_of(&DESK, chosen)
}

/// The frame of the settings list as the panel takes it, with one row highlighted.
fn settings_frame(chosen: SettingsRow, settings: Settings) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    SettingsList { chosen, settings }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// A battery at a percentage with its charger.
const fn present(percent: u8, charge: Charge) -> Battery {
    match StateOfCharge::new(percent) {
        Some(level) => Battery::Present { level, charge },
        None => unreachable!(),
    }
}

/// The battery that the bench reads unless a case sets another.
const BENCH_BATTERY: Battery = present(82, Charge::Discharging);

/// The frame of the system list of a profile while a host takes reports, with one row highlighted.
fn system_frame_of(profile: &Profile, chosen: SystemRow) -> io::Result<Vec<u8>> {
    system_frame_with(profile, Radios::BOTH, ReportHost::Present, chosen)
}

/// The frame of the system list of a profile on a board with these radio parts without a host, with one row highlighted.
fn system_frame_on(profile: &Profile, radios: Radios, chosen: SystemRow) -> io::Result<Vec<u8>> {
    system_frame_with(profile, radios, ReportHost::Absent, chosen)
}

/// The frame of the system list of a profile on a board with these radio parts under a host state.
fn system_frame_with(
    profile: &Profile,
    radios: Radios,
    host: ReportHost,
    chosen: SystemRow,
) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    SystemList {
        rows: SystemRows::of(profile, radios, host).as_slice(),
        chosen,
    }
    .draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// A device that holds the gauges of a host and kept credentials, so every row that waits for a holding shows.
const HELD: Holdings = Holdings {
    gauges: true,
    credentials: true,
};

/// The frame of the wireless list of a board with these radio parts as the panel takes it, with one row highlighted.
fn wireless_frame(radios: Radios, chosen: WirelessRow) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    WirelessList {
        rows: WirelessRows::of(radios, HELD).as_slice(),
        chosen,
    }
    .draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// The frame of one page of soft keys as the panel takes it, with one cell highlighted.
fn keys_frame(profile: &Profile, page: u8, chosen: u8) -> io::Result<Vec<u8>> {
    let held = profile
        .page(page)
        .ok_or_else(|| io::Error::other("the profile lacks the page"))?;
    let keys: Vec<(Icon, Name)> = (0..held.key_count())
        .filter_map(|index| held.key(index))
        .map(|key| (key.icon(), key.name()))
        .collect();
    let entries: Vec<Entry<'_>> = keys
        .iter()
        .map(|(icon, name)| Entry {
            icon: *icon,
            label: name.as_str(),
        })
        .collect();
    let title = held.name();
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    KeyGrid {
        title: title.as_str(),
        keys: &entries,
        more: profile.page_count() > 1,
        chosen: usize::from(chosen),
    }
    .draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// The built-in layers with a page of two soft keys and a page of one.
fn paged() -> io::Result<Profile> {
    let no_page = || io::Error::other("the test page is no page");
    let edit = Page::new(
        name("Edit"),
        &[
            SoftKey::new(
                name("Play"),
                Icon::PlayPause,
                Action::Consumer(ConsumerUsage::PLAY_PAUSE),
            ),
            SoftKey::new(
                name("Mute"),
                Icon::MicOff,
                Action::Consumer(ConsumerUsage::MUTE),
            ),
        ],
    )
    .ok_or_else(no_page)?;
    let spare = Page::new(
        name("Spare"),
        &[SoftKey::new(
            name("Next"),
            Icon::Redo,
            Action::Consumer(ConsumerUsage::SCAN_NEXT_TRACK),
        )],
    )
    .ok_or_else(no_page)?;
    DESK.with_pages(&[edit, spare])
        .map_err(|fault| io::Error::other(format!("{fault:?}")))
}

/// The middle of one cell of the key grid.
fn cell(index: usize) -> io::Result<Point> {
    match layout::grid(layout::GRID_CELLS)
        .get(index)
        .copied()
        .flatten()
    {
        Some(Target::Box {
            left,
            top,
            width,
            height,
        }) => Ok(Point {
            x: left + width / 2,
            y: top + height / 2,
        }),
        Some(Target::Disc { .. }) | None => Err(io::Error::other("no cell of the key grid")),
    }
}

/// The row of the settings list that leads to a setting, which is the display row for a setting of the display list.
const fn row(setting: Setting) -> SettingsRow {
    if matches!(setting.home(), Home::Display) {
        SettingsRow::Display
    } else {
        SettingsRow::Setting(setting)
    }
}

/// The place of a row on the settings list.
fn settings_place(row: SettingsRow) -> io::Result<usize> {
    SettingsRow::ALL
        .iter()
        .position(|listed| *listed == row)
        .ok_or_else(|| io::Error::other("the settings list lacks the row"))
}

/// The place of a setting on the display list.
fn display_place(setting: Setting) -> io::Result<usize> {
    Setting::DISPLAY
        .iter()
        .position(|listed| *listed == setting)
        .ok_or_else(|| io::Error::other("the display list lacks the setting"))
}

/// The frame of the display list as the panel takes it, with one setting highlighted.
fn display_frame(chosen: Setting, settings: Settings) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    DisplayList { chosen, settings }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// The frame of the list that holds a setting, with the setting highlighted.
fn list_frame(setting: Setting, settings: Settings) -> io::Result<Vec<u8>> {
    if setting.home() == Home::Display {
        display_frame(setting, settings)
    } else {
        settings_frame(SettingsRow::Setting(setting), settings)
    }
}

/// Opens the system list of the built-in profile and moves its highlight to a row.
///
/// Each step rests until its tick has ended, so the ticks of two steps stay apart.
fn open_row(bench: &mut Bench<'_>, row: SystemRow) -> io::Result<()> {
    open_row_in(bench, &DESK, row)
}

/// Opens the system list and highlights a row of the list of a profile.
fn open_row_in(bench: &mut Bench<'_>, profile: &Profile, row: SystemRow) -> io::Result<()> {
    let place = SystemRows::of(profile, Radios::BOTH, bench.report_host())
        .position(row)
        .ok_or_else(|| io::Error::other("the profile lacks the row"))?;
    bench.press(Key::Power)?;
    for _ in 0..place {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    Ok(())
}

/// The frames of the system list that the way to a row of the built-in profile shows.
fn way_to(row: SystemRow) -> io::Result<Vec<Vec<u8>>> {
    let rows = SystemRows::of(&DESK, Radios::BOTH, ReportHost::Present);
    let place = rows
        .position(row)
        .ok_or_else(|| io::Error::other("the profile lacks the row"))?;
    rows.as_slice()
        .iter()
        .take(place + 1)
        .map(|passed| system_frame(*passed))
        .collect()
}

/// Opens the settings list of the built-in profile and moves its highlight to a row.
fn open_settings_row(bench: &mut Bench<'_>, row: SettingsRow) -> io::Result<()> {
    open_row(bench, SystemRow::Settings)?;
    bench.press(Key::Boot)?;
    for _ in 0..settings_place(row)? {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    Ok(())
}

/// Opens the values of a setting from the layer view, through the display list for a setting of that list.
fn open_values(bench: &mut Bench<'_>, setting: Setting) -> io::Result<()> {
    open_settings_row(bench, row(setting))?;
    if setting.home() == Home::Display {
        bench.press(Key::Boot)?;
        for _ in 0..display_place(setting)? {
            bench.detent(Turn::Clockwise)?;
            bench.advance_us(200_000)?;
        }
    }
    bench.press(Key::Boot)
}

/// The frames that the way to the values of a setting shows, through the display list for a setting of that list.
fn way_to_values(setting: Setting, settings: Settings) -> io::Result<Vec<Vec<u8>>> {
    let mut frames = way_to(SystemRow::Settings)?;
    for passed in SettingsRow::ALL
        .iter()
        .take(settings_place(row(setting))? + 1)
    {
        frames.push(settings_frame(*passed, settings)?);
    }
    if setting.home() == Home::Display {
        for passed in Setting::DISPLAY.iter().take(display_place(setting)? + 1) {
            frames.push(display_frame(*passed, settings)?);
        }
    }
    Ok(frames)
}

/// The frame of the values of one setting as the panel takes it, with one value highlighted.
fn values_frame(setting: Setting, chosen: u8) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    ValueList { setting, chosen }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// Moves a finger to the left across the panel, which the profiles of the cases bind to the next layer.
fn next_layer(bench: &mut Bench<'_>) -> io::Result<()> {
    bench.swipe(Point { x: 366, y: 233 }, Point { x: 100, y: 233 }, 150_000)
}

/// The brightness that the default settings give the panel.
fn default_brightness() -> Brightness {
    Brightness::percent(Settings::DEFAULT.brightness().value()).unwrap_or(Brightness::FULL)
}

/// The calls of one panel start, without its waits.
fn panel_start() -> Vec<PanelStep> {
    let lines = RESET.iter().filter_map(|step| match step {
        ResetStep::Line { asserted } => Some(PanelStep::Line(*asserted)),
        ResetStep::Wait { .. } => None,
    });
    let commands = start(default_brightness())
        .into_iter()
        .filter_map(|step| match step {
            Step::Wait { .. } => None,
            Step::Read { opcode, length } => Some(PanelStep::Read(opcode, usize::from(length))),
            Step::Write(command) => Some(PanelStep::Write(
                command.opcode(),
                command.parameters().to_vec(),
            )),
            Step::Stream => Some(PanelStep::Stream),
        });
    lines.chain(commands).collect()
}

/// The time that the waits of one panel start take.
fn panel_start_us() -> u64 {
    let reset: u64 = RESET
        .iter()
        .map(|step| match step {
            ResetStep::Wait { ms } => u64::from(*ms),
            ResetStep::Line { .. } => 0,
        })
        .sum();
    let commands: u64 = start(default_brightness())
        .iter()
        .map(|step| match step {
            Step::Wait { ms } => u64::from(*ms),
            Step::Read { .. } | Step::Write(_) | Step::Stream => 0,
        })
        .sum();
    (reset + commands) * 1_000
}

const fn name(text: &str) -> Name {
    match Name::new(text) {
        Some(name) => name,
        None => unreachable!(),
    }
}

/// A home layer and a temporary layer that a finger path to the left enters.
const BRIEF: Profile = match Profile::new(
    name("Brief"),
    &[
        Layer::new(name("Home"))
            .bind(
                Trigger::Clockwise,
                Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
            )
            .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next)),
        Layer::new(name("Brief")).temporary().bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::SCAN_NEXT_TRACK),
        ),
    ],
    &[],
    0,
) {
    Ok(profile) => profile,
    Err(_) => unreachable!(),
};

/// A layer whose gestures each send their own usage, and a second layer that a path gesture enters.
const GESTURES: Profile = match Profile::new(
    name("Gestures"),
    &[
        Layer::new(name("Home"))
            .bind(
                Trigger::Clockwise,
                Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
            )
            .bind(
                Trigger::HeldClockwise,
                Action::Consumer(ConsumerUsage::SCAN_NEXT_TRACK),
            )
            .bind(Trigger::Tap, Action::Consumer(ConsumerUsage::MUTE))
            .bind(Trigger::SwipeLeft, Action::Layer(LayerChange::Next)),
        Layer::new(name("Other"))
            .bind(
                Trigger::Clockwise,
                Action::Consumer(ConsumerUsage::SCAN_PREVIOUS_TRACK),
            )
            .bind(Trigger::SwipeRight, Action::Layer(LayerChange::Previous)),
    ],
    &[],
    0,
) {
    Ok(profile) => profile,
    Err(_) => unreachable!(),
};

const CENTER: Point = Point { x: 233, y: 233 };
/// How long the bench waits for the controller to start before a finger arrives.
const CONTROLLER_START_US: u64 = 200_000;

/// The reports that a new link sends before any stroke.
const RELEASES: [Report; 3] = [
    Report::released(ReportId::Keyboard),
    Report::released(ReportId::Consumer),
    Report::released(ReportId::Pointer),
];

const fn pressed(usage: ConsumerUsage) -> Report {
    Report::Consumer(ConsumerReport::pressed(usage))
}

fn stroke(usage: ConsumerUsage) -> [Report; 2] {
    [pressed(usage), Report::released(ReportId::Consumer)]
}

fn all(parts: &[&[Report]]) -> Vec<Report> {
    parts.concat()
}

#[test]
fn a_detent_reaches_the_host_as_one_stroke() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    assert_eq!(bench.sent, RELEASES);

    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    bench.detent(Turn::Counterclockwise)?;
    bench.detent(Turn::Counterclockwise)?;
    assert_eq!(
        bench.sent,
        all(&[
            &RELEASES,
            &stroke(ConsumerUsage::VOLUME_INCREMENT),
            &stroke(ConsumerUsage::VOLUME_DECREMENT),
            &stroke(ConsumerUsage::VOLUME_DECREMENT),
        ])
    );
    Ok(())
}

#[test]
fn a_detent_queued_during_a_stall_steps_once() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;

    bench.detent_during_a_stall(Turn::Clockwise)?;
    assert_eq!(bench.sent, RELEASES, "no task ran during the stall");
    bench.settle()?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.sent.len(), RELEASES.len() + 2);
    Ok(())
}

#[test]
fn a_detent_without_a_link_sends_nothing() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.sent, []);

    bench.link(true)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.sent, RELEASES,
        "a stroke from before the link arrived"
    );
    Ok(())
}

#[test]
fn a_report_waits_for_the_acknowledgement_of_the_one_before() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.prompt = false;
    bench.link(true)?;
    for answered in 0..RELEASES.len() {
        bench.advance_us(50_000)?;
        assert_eq!(bench.sent, RELEASES[..=answered]);
        bench.answer(Ok(()))?;
    }
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(50_000)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &[pressed(ConsumerUsage::VOLUME_INCREMENT)]]),
        "the release left before the host took the press"
    );
    bench.answer(Ok(()))?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    Ok(())
}

#[test]
fn a_link_lost_with_a_report_in_flight_releases_first_on_the_next_link() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.prompt = false;
    bench.detent(Turn::Clockwise)?;
    let before_the_loss = all(&[&RELEASES, &[pressed(ConsumerUsage::VOLUME_INCREMENT)]]);
    assert_eq!(bench.sent, before_the_loss);

    bench.answer(Err(LinkLost))?;
    bench.link(false)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.sent, before_the_loss, "a report left without a link");

    bench.prompt = true;
    bench.link(true)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.sent,
        all(&[&before_the_loss, &RELEASES]),
        "the next link has to start with the releases and nothing else"
    );
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[
            &before_the_loss,
            &RELEASES,
            &stroke(ConsumerUsage::VOLUME_INCREMENT)
        ])
    );
    Ok(())
}

#[test]
fn a_report_from_before_a_link_loss_never_reaches_the_next_link() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;

    bench.detent_during_a_stall(Turn::Clockwise)?;
    bench.queue_link(false)?;
    bench.queue_link(true)?;
    bench.settle()?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &RELEASES]),
        "the press from before the loss reached the next link"
    );
    Ok(())
}

#[test]
fn a_detent_without_either_link_sends_nothing() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.sent, []);
    assert_eq!(bench.radio_sent, []);

    bench.radio(true)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.radio_sent, RELEASES,
        "a stroke from before the radio link arrived"
    );
    assert_eq!(bench.sent, [], "the USB link never came up");
    Ok(())
}

#[test]
fn a_detent_over_the_radio_reaches_the_host_as_one_stroke() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.radio(true)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.radio_sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    assert_eq!(bench.sent, [], "the USB link never came up");
    Ok(())
}

#[test]
fn the_usb_link_takes_the_reports_from_the_radio_and_starts_with_the_releases() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.radio(true)?;
    bench.detent(Turn::Clockwise)?;
    let on_the_radio = all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)]);
    assert_eq!(bench.radio_sent, on_the_radio);

    bench.link(true)?;
    bench.advance_us(100_000)?;
    bench.detent(Turn::Counterclockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_DECREMENT)]),
        "the USB link starts with the releases"
    );
    let handed_over = all(&[&on_the_radio, &RELEASES]);
    assert_eq!(
        bench.radio_sent, handed_over,
        "the radio host ends with the releases and takes nothing more once the USB link came up"
    );

    bench.link(false)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.radio_sent,
        all(&[&handed_over, &RELEASES]),
        "the radio link takes the reports back with the releases"
    );
    Ok(())
}

#[test]
fn a_hold_on_the_radio_ends_with_the_releases_when_the_usb_link_takes_over() -> io::Result<()> {
    bench!(_rig, bench, SWITCHER);
    bench.radio(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    bench.rest(CENTER, 60_000)?;
    bench.detent(Turn::Clockwise)?;
    let held = bench.radio_sent.clone();
    assert!(
        held.last().is_some_and(|report| !report.is_released()),
        "the modifier is down on the radio host: {held:?}"
    );

    bench.link(true)?;
    assert_eq!(
        bench.radio_sent,
        all(&[&held, &RELEASES]),
        "the radio host ends with every key up"
    );
    assert!(
        bench.sent.starts_with(&RELEASES),
        "the USB link starts with the releases: {:?}",
        bench.sent
    );
    Ok(())
}

#[test]
fn a_release_owed_on_the_radio_reaches_it_when_the_usb_link_takes_over() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.radio(true)?;
    bench.prompt = false;
    bench.detent(Turn::Clockwise)?;
    let pressed_on_the_radio = all(&[&RELEASES, &[pressed(ConsumerUsage::VOLUME_INCREMENT)]]);
    assert_eq!(bench.radio_sent, pressed_on_the_radio);

    // The host takes the press after the USB link came up, so the release of the stroke is still owed.
    bench.queue_link(true)?;
    bench.prompt = true;
    bench.answer_radio(Ok(()))?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.radio_sent,
        all(&[&pressed_on_the_radio, &RELEASES]),
        "the releases of the handover end the press on the radio host"
    );
    assert_eq!(bench.sent, RELEASES);
    Ok(())
}

#[test]
fn a_change_of_the_radio_under_the_usb_link_reaches_no_host() -> io::Result<()> {
    bench!(_rig, bench, SWITCHER);
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    let command = |keys: &[KeyCode]| {
        Report::Keyboard(
            KeyboardReport::chord(Modifiers::LEFT_GUI, keys).unwrap_or(KeyboardReport::RELEASED),
        )
    };
    bench.rest(CENTER, 60_000)?;
    bench.detent(Turn::Clockwise)?;
    let held = bench.sent.clone();

    bench.radio(true)?;
    bench.radio(false)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.radio_sent,
        [],
        "the radio carried nothing under the USB link"
    );
    assert_eq!(
        bench.sent,
        all(&[&held, &[command(&[KeyCode::TAB]), command(&[])]]),
        "the USB host keeps the hold without a second round of releases"
    );
    Ok(())
}

#[test]
fn a_radio_that_refuses_reports_while_its_host_stays_starts_each_return_with_the_releases()
-> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.radio(true)?;
    bench.prompt = false;
    bench.detent(Turn::Clockwise)?;
    let mut expected = all(&[&RELEASES, &[pressed(ConsumerUsage::VOLUME_INCREMENT)]]);
    assert_eq!(bench.radio_sent, expected);
    for _ in 0..4 {
        // The radio port counts a refused report as lost and shows a down and an up while its host stays.
        bench.answer_radio(Err(LinkLost))?;
        bench.queue_radio(false)?;
        bench.queue_radio(true)?;
        bench.settle()?;
        bench.advance_us(100_000)?;
        expected = all(&[&expected, &RELEASES[..1]]);
        assert_eq!(
            bench.radio_sent, expected,
            "each return of the link starts with the first release and waits for its answer"
        );
    }
    bench.prompt = true;
    bench.answer_radio(Ok(()))?;
    bench.advance_us(100_000)?;
    expected = all(&[&expected, &RELEASES[1..]]);
    assert_eq!(
        bench.radio_sent, expected,
        "the releases went on once the host took one"
    );
    bench.detent(Turn::Clockwise)?;
    expected = all(&[&expected, &stroke(ConsumerUsage::VOLUME_INCREMENT)]);
    assert_eq!(
        bench.radio_sent, expected,
        "the next detent reached the host as one stroke"
    );

    bench.link(true)?;
    bench.advance_us(100_000)?;
    bench.detent(Turn::Counterclockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_DECREMENT)]),
        "the USB link took the reports after the refusals"
    );
    assert_eq!(rig.radio.choices(), 1, "the refusals chose no host");
    Ok(())
}

/// Keeps a radio host from the values of the Bluetooth list, from the layer view of a profile, and returns to the layer view.
fn keep_radio_host(
    bench: &mut Bench<'_>,
    profile: &Profile,
    from: RadioHost,
    to: RadioHost,
) -> io::Result<()> {
    let place = SystemRows::of(profile, Radios::BOTH, bench.report_host())
        .position(SystemRow::Wireless)
        .ok_or_else(|| io::Error::other("a board with a radio offers the wireless row"))?;
    bench.press(Key::Power)?;
    for _ in 0..place {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    for _ in 0..3 {
        bench.press(Key::Boot)?;
    }
    let (turn, steps) = if to.number() >= from.number() {
        (Turn::Clockwise, to.number() - from.number())
    } else {
        (Turn::Counterclockwise, from.number() - to.number())
    };
    for _ in 0..steps {
        bench.detent(turn)?;
        bench.advance_us(200_000)?;
    }
    bench.press(Key::Boot)?;
    for _ in 0..3 {
        bench.press(Key::Power)?;
    }
    Ok(())
}

#[test]
fn a_stored_radio_host_reaches_the_radio_before_the_first_link_change() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig
        .store
        .keep(&Settings::DEFAULT.with_radio_host(RadioHost::Second)));
    assert_eq!(rig.radio.chosen(), RadioHost::Second);
    assert_eq!(
        rig.radio.choices(),
        1,
        "the start chose the stored host once"
    );
    bench.radio(true)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.radio_sent_to(RadioHost::Second),
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    Ok(())
}

#[test]
fn a_kept_radio_host_moves_the_radio_after_the_releases_of_the_previous_host() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.radio(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    keep_radio_host(&mut bench, &DESK, RadioHost::First, RadioHost::Second)?;
    bench.advance_us(200_000)?;
    assert_eq!(rig.radio.chosen(), RadioHost::Second);
    assert_eq!(
        bench.radio_sent_to(RadioHost::First),
        all(&[&RELEASES, &RELEASES]),
        "the previous host ends with the releases"
    );
    assert_eq!(
        bench.radio_sent_to(RadioHost::Second),
        [],
        "the next host takes nothing before it comes up"
    );

    bench.radio(true)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.radio_sent_to(RadioHost::Second),
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    Ok(())
}

#[test]
fn a_previous_radio_host_that_never_takes_the_releases_moves_the_radio_after_their_loss()
-> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.radio(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.prompt = false;
    keep_radio_host(&mut bench, &DESK, RadioHost::First, RadioHost::Second)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        rig.radio.chosen(),
        RadioHost::First,
        "the move waits for the answer of the first release"
    );
    // The radio port answers a send without an answer of its thread as a loss at its limit.
    bench.answer_radio(Err(LinkLost))?;
    bench.settle()?;
    bench.advance_us(200_000)?;
    assert_eq!(
        rig.radio.chosen(),
        RadioHost::Second,
        "a loss of the releases still moves the radio"
    );
    Ok(())
}

#[test]
fn a_hold_on_one_radio_host_ends_with_the_releases_when_another_is_chosen() -> io::Result<()> {
    bench!(_rig, bench, SWITCHER);
    bench.radio(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    bench.rest(CENTER, 60_000)?;
    bench.detent(Turn::Clockwise)?;
    let held = bench.radio_sent_to(RadioHost::First);
    assert!(
        held.last().is_some_and(|report| !report.is_released()),
        "the modifier is down on the first host: {held:?}"
    );

    keep_radio_host(&mut bench, &SWITCHER, RadioHost::First, RadioHost::Second)?;
    let first = bench.radio_sent_to(RadioHost::First);
    assert!(
        first.ends_with(&RELEASES),
        "the first host ends with every key up: {first:?}"
    );
    Ok(())
}

#[test]
fn a_change_from_the_previous_radio_host_never_counts_for_the_next() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.radio(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    keep_radio_host(&mut bench, &DESK, RadioHost::First, RadioHost::Second)?;
    let first = bench.radio_sent_to(RadioHost::First);

    bench.radio_host(RadioHost::First, false)?;
    bench.radio_host(RadioHost::First, true)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(rig.radio.chosen(), RadioHost::Second);
    assert_eq!(
        bench.radio_sent_to(RadioHost::Second),
        [],
        "a change from the first host raised no link"
    );
    assert_eq!(bench.radio_sent_to(RadioHost::First), first);
    Ok(())
}

#[test]
fn choosing_the_chosen_radio_host_again_changes_nothing() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.radio(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let choices = rig.radio.choices();
    keep_radio_host(&mut bench, &DESK, RadioHost::First, RadioHost::First)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        rig.radio.choices(),
        choices,
        "the radio stays with its host"
    );
    assert_eq!(
        bench.radio_sent_to(RadioHost::First),
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)]),
        "the host takes no second round of releases"
    );
    Ok(())
}

#[test]
fn a_radio_host_chosen_under_the_usb_link_reaches_no_host() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    keep_radio_host(&mut bench, &DESK, RadioHost::First, RadioHost::Third)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(rig.radio.chosen(), RadioHost::Third);
    assert_eq!(bench.radio_sent, [], "the radio carried nothing");
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)]),
        "the USB host takes no second round of releases"
    );
    Ok(())
}

#[test]
fn a_moving_highlight_over_the_radio_hosts_moves_no_radio() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let place = SystemRows::of(&DESK, Radios::BOTH, bench.report_host())
        .position(SystemRow::Wireless)
        .ok_or_else(|| io::Error::other("a board with a radio offers the wireless row"))?;
    bench.press(Key::Power)?;
    for _ in 0..place {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    for _ in 0..3 {
        bench.press(Key::Boot)?;
    }
    for _ in 0..2 {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    bench.press(Key::Power)?;
    bench.advance_us(200_000)?;
    assert_eq!(
        rig.radio.choices(),
        1,
        "the start chose the first host alone"
    );
    assert_eq!(rig.radio.chosen(), RadioHost::First);
    Ok(())
}

/// Asks the radio to pair from the Bluetooth list, from the layer view of a profile, and returns to the layer view.
fn pair_radio_host(bench: &mut Bench<'_>, profile: &Profile) -> io::Result<()> {
    let place = SystemRows::of(profile, Radios::BOTH, bench.report_host())
        .position(SystemRow::Wireless)
        .ok_or_else(|| io::Error::other("a board with a radio offers the wireless row"))?;
    bench.press(Key::Power)?;
    for _ in 0..place {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    for _ in 0..2 {
        bench.press(Key::Boot)?;
    }
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    bench.press(Key::Boot)?;
    for _ in 0..3 {
        bench.press(Key::Power)?;
    }
    Ok(())
}

#[test]
fn a_pairing_frees_the_chosen_host_after_its_releases() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.radio(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    pair_radio_host(&mut bench, &DESK)?;
    let released = all(&[&RELEASES, &RELEASES]);
    assert_eq!(
        bench.radio_sent_to(RadioHost::First),
        released,
        "the host ends with the releases before the radio forgets its bond"
    );
    assert_eq!(bench.pairings, [RadioHost::First]);

    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.radio_sent_to(RadioHost::First),
        released,
        "the radio counts as lost until a host comes up"
    );
    bench.radio(true)?;
    assert_eq!(
        bench.radio_sent_to(RadioHost::First),
        all(&[&released, &RELEASES]),
        "the new host starts with the releases"
    );
    Ok(())
}

#[test]
fn a_pairing_under_the_usb_link_reaches_no_host() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    pair_radio_host(&mut bench, &DESK)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(bench.pairings, [RadioHost::First]);
    assert_eq!(bench.radio_sent, [], "the radio carried nothing");
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)]),
        "the USB host takes no second round of releases"
    );
    Ok(())
}

#[test]
fn a_report_in_flight_when_the_usb_link_drops_releases_first_on_the_radio() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.radio(true)?;
    bench.link(true)?;
    let radio_before = bench.radio_sent.clone();
    bench.prompt = false;
    bench.detent(Turn::Clockwise)?;
    let before_the_loss = all(&[&RELEASES, &[pressed(ConsumerUsage::VOLUME_INCREMENT)]]);
    assert_eq!(bench.sent, before_the_loss);

    bench.answer(Err(LinkLost))?;
    bench.prompt = true;
    bench.link(false)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.sent, before_the_loss,
        "a report left without the USB link"
    );
    assert_eq!(
        bench.radio_sent,
        all(&[&radio_before, &RELEASES]),
        "the radio link has to start with the releases and nothing else"
    );
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.radio_sent,
        all(&[
            &radio_before,
            &RELEASES,
            &stroke(ConsumerUsage::VOLUME_INCREMENT)
        ])
    );
    Ok(())
}

#[test]
fn a_report_from_before_a_change_of_link_never_reaches_the_radio() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.radio(true)?;
    bench.link(true)?;
    let radio_before = bench.radio_sent.clone();

    bench.detent_during_a_stall(Turn::Clockwise)?;
    bench.queue_link(false)?;
    bench.settle()?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.radio_sent,
        all(&[&radio_before, &RELEASES]),
        "the press from before the change reached the radio"
    );
    assert_eq!(
        bench.sent, RELEASES,
        "the USB link took nothing after its loss"
    );
    Ok(())
}

#[test]
fn the_side_keys_open_the_ring_menu_choose_a_layer_and_go_back() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(bench.sent, RELEASES, "a step in the menu sent a report");
    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    let scroll = Report::Pointer(PointerReport {
        wheel: Axis::clamped(-1),
        ..PointerReport::RELEASED
    });
    let scrolled = all(&[&RELEASES, &[scroll, Report::released(ReportId::Pointer)]]);
    assert_eq!(bench.sent, scrolled);

    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    bench.press(Key::Power)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&scrolled, &[scroll, Report::released(ReportId::Pointer)]]),
        "the power key has to keep the layer"
    );
    let frames = [
        layer_frame(&DESK, 0, Icon::VolumeUp)?,
        menu_frame(&DESK, 0)?,
        menu_frame(&DESK, 1)?,
        layer_frame(&DESK, 1, Icon::SwapVert)?,
        menu_frame(&DESK, 1)?,
        menu_frame(&DESK, 2)?,
        layer_frame(&DESK, 1, Icon::SwapVert)?,
    ];
    assert_eq!(bench.frames.len(), frames.len());
    for (index, (shown, expected)) in bench.frames.iter().zip(&frames).enumerate() {
        assert!(shown == expected, "frame {index} differs");
    }
    Ok(())
}

#[test]
fn each_step_in_the_ring_menu_presents_the_ring_with_the_next_highlight() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.press(Key::Boot)?;
    let count = DESK.layer_count();
    for step in 0..=count {
        let shown = bench
            .frames
            .last()
            .ok_or_else(|| io::Error::other("the panel showed no frame"))?;
        let chosen = step % count;
        assert!(
            *shown == menu_frame(&DESK, chosen)?,
            "the ring has to highlight layer {chosen}"
        );
        bench.detent(Turn::Clockwise)?;
    }
    assert_eq!(bench.frames.len(), usize::from(count) + 3);
    assert_eq!(bench.sent, RELEASES, "a step in the menu sent a report");
    Ok(())
}

#[test]
fn the_power_key_opens_the_system_list_and_the_knob_moves_its_highlight() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let rows = SystemRows::of(&DESK, Radios::BOTH, bench.report_host());
    let [first, second, ..] = rows.as_slice() else {
        return Err(io::Error::other(
            "the system list holds fewer than two rows",
        ));
    };
    bench.press(Key::Power)?;
    bench.detent(Turn::Clockwise)?;
    bench.detent(Turn::Counterclockwise)?;
    bench.detent(Turn::Counterclockwise)?;
    bench.press(Key::Power)?;
    let frames = [
        layer_frame(&DESK, 0, Icon::VolumeUp)?,
        system_frame(*first)?,
        system_frame(*second)?,
        system_frame(*first)?,
        layer_frame(&DESK, 0, Icon::VolumeUp)?,
    ];
    assert_eq!(bench.frames.len(), frames.len());
    for (index, (shown, expected)) in bench.frames.iter().zip(&frames).enumerate() {
        assert!(shown == expected, "frame {index} differs");
    }
    assert_eq!(
        bench.sent, RELEASES,
        "a step on the system list sent a report"
    );
    Ok(())
}

#[test]
fn the_key_row_opens_the_grid_and_a_press_of_a_key_reaches_the_host() -> io::Result<()> {
    let profile = paged()?;
    bench!(_rig, bench, profile);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.press(Key::Power)?;
    bench.press(Key::Boot)?;
    bench.rest(cell(1)?, 60_000)?;
    bench.lift()?;
    let muted = all(&[&RELEASES, &stroke(ConsumerUsage::MUTE)]);
    assert_eq!(bench.sent, muted, "a tap on a key has to run its action");
    bench.detent(Turn::Clockwise)?;
    assert_eq!(bench.sent, muted, "a step on the grid sent a report");
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)?;
    assert_eq!(
        bench.sent,
        all(&[&muted, &stroke(ConsumerUsage::SCAN_NEXT_TRACK)]),
        "the boot key has to run the highlighted key of the next page"
    );
    let frames = [
        layer_frame(&profile, 0, Icon::VolumeUp)?,
        system_frame_of(&profile, SystemRow::Keys)?,
        keys_frame(&profile, 0, 0)?,
        keys_frame(&profile, 0, 1)?,
        keys_frame(&profile, 0, 5)?,
        keys_frame(&profile, 1, 0)?,
    ];
    assert_eq!(bench.frames.len(), frames.len());
    for (index, (shown, expected)) in bench.frames.iter().zip(&frames).enumerate() {
        assert!(shown == expected, "frame {index} differs");
    }
    Ok(())
}

#[test]
fn the_values_of_a_setting_show_and_the_kept_one_returns_to_its_list() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Brightness)?;
    bench.detent(Turn::Clockwise)?;
    bench.press(Key::Boot)?;
    let brighter = Setting::Brightness.with(Settings::DEFAULT, 3);
    let mut frames = Vec::from([layer_frame(&DESK, 0, Icon::VolumeUp)?]);
    frames.extend(way_to_values(Setting::Brightness, Settings::DEFAULT)?);
    frames.extend([
        values_frame(Setting::Brightness, 2)?,
        values_frame(Setting::Brightness, 3)?,
        list_frame(Setting::Brightness, brighter)?,
    ]);
    assert_eq!(bench.frames.len(), frames.len());
    for (index, (shown, expected)) in bench.frames.iter().zip(&frames).enumerate() {
        assert!(shown == expected, "frame {index} differs");
    }
    assert_eq!(bench.sent, RELEASES);
    Ok(())
}

#[test]
fn a_long_rest_opens_the_ring_menu_and_a_tap_on_an_entry_chooses_it() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.rest(CENTER, 600_000)?;
    bench.lift()?;
    bench.advance_us(400_000)?;
    assert_eq!(
        bench.frames.len(),
        2,
        "the lift of the opening finger chose a layer"
    );
    let media = match layout::ring(usize::from(DESK.layer_count()))
        .get(2)
        .copied()
        .flatten()
    {
        Some(Target::Disc { center, .. }) => center,
        Some(Target::Box { .. }) | None => return Err(io::Error::other("no ring place")),
    };
    bench.rest(media, 60_000)?;
    bench.lift()?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::SCAN_NEXT_TRACK)])
    );
    let frames = [
        layer_frame(&DESK, 0, Icon::VolumeUp)?,
        menu_frame(&DESK, 0)?,
        layer_frame(&DESK, 2, Icon::PlayPause)?,
    ];
    assert_eq!(bench.frames.len(), frames.len());
    for (index, (shown, expected)) in bench.frames.iter().zip(&frames).enumerate() {
        assert!(shown == expected, "frame {index} differs");
    }
    Ok(())
}

#[test]
fn a_temporary_layer_returns_home_on_ticks_alone() -> io::Result<()> {
    bench!(rig, bench, BRIEF);
    bench.link(true)?;
    next_layer(&mut bench)?;
    bench.detent(Turn::Clockwise)?;
    let brief = all(&[&RELEASES, &stroke(ConsumerUsage::SCAN_NEXT_TRACK)]);
    assert_eq!(bench.sent, brief);

    let quiet = u64::from(TUNING.layer_return_us);
    bench.advance_us(quiet - 1_000_000)?;
    bench.detent(Turn::Clockwise)?;
    let still_brief = all(&[&brief, &stroke(ConsumerUsage::SCAN_NEXT_TRACK)]);
    assert_eq!(bench.sent, still_brief, "the layer returned too early");

    bench.advance_us(quiet + 100_000)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&still_brief, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    Ok(())
}

#[test]
fn a_tap_on_the_panel_reaches_the_host_as_its_binding() -> io::Result<()> {
    bench!(rig, bench, GESTURES);
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    assert_eq!(rig.controller.resets(), 1);

    bench.rest(CENTER, 60_000)?;
    assert_eq!(
        bench.sent, RELEASES,
        "a tap completed before the finger lifted"
    );
    bench.lift()?;
    let tapped = all(&[&RELEASES, &stroke(ConsumerUsage::MUTE)]);
    assert_eq!(bench.sent, tapped);
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.sent, tapped);

    bench.rest(Point { x: 120, y: 330 }, 700_000)?;
    bench.lift()?;
    assert_eq!(bench.sent, tapped, "a long rest has to send no tap");
    assert_eq!(rig.controller.resets(), 1);
    Ok(())
}

/// A stroke of the app switcher under Command, which stays down while a finger holds the knob.
const fn switcher(moves: KeyCode) -> Action {
    match Hold::new(Modifiers::LEFT_GUI, KeyCode::TAB, moves) {
        Some(hold) => Action::Hold(hold),
        None => unreachable!(),
    }
}

/// A layer that turns the volume and that moves through the app switcher under a resting finger.
const SWITCHER: Profile = match Profile::new(
    name("Switcher"),
    &[Layer::new(name("Switch"))
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        )
        .bind(Trigger::HeldClockwise, switcher(KeyCode::TAB))
        .bind(Trigger::HeldCounterclockwise, switcher(KeyCode::LEFT_ARROW))],
    &[],
    0,
) {
    Ok(profile) => profile,
    Err(_) => unreachable!(),
};

#[test]
fn a_resting_finger_holds_a_modifier_while_the_knob_moves_through_the_app_switcher()
-> io::Result<()> {
    bench!(_rig, bench, SWITCHER);
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    let command = |keys: &[KeyCode]| {
        Report::Keyboard(
            KeyboardReport::chord(Modifiers::LEFT_GUI, keys).unwrap_or(KeyboardReport::RELEASED),
        )
    };

    bench.rest(CENTER, 60_000)?;
    bench.detent(Turn::Clockwise)?;
    bench.detent(Turn::Clockwise)?;
    bench.detent(Turn::Counterclockwise)?;
    let held = all(&[
        &RELEASES,
        &[
            command(&[]),
            command(&[KeyCode::TAB]),
            command(&[]),
            command(&[KeyCode::TAB]),
            command(&[]),
            command(&[KeyCode::LEFT_ARROW]),
            command(&[]),
        ],
    ]);
    assert_eq!(
        bench.sent, held,
        "the modifier has to stay down under the finger"
    );
    bench.lift()?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.sent,
        all(&[&held, &[Report::released(ReportId::Keyboard)]]),
        "the lift has to release the modifier once"
    );

    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent.len(),
        held.len() + 3,
        "a step without a finger has to run the plain binding"
    );
    Ok(())
}

#[test]
fn a_resting_finger_selects_the_held_knob_binding() -> io::Result<()> {
    bench!(rig, bench, GESTURES);
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;

    bench.rest(CENTER, 60_000)?;
    bench.detent(Turn::Clockwise)?;
    let held = all(&[&RELEASES, &stroke(ConsumerUsage::SCAN_NEXT_TRACK)]);
    assert_eq!(bench.sent, held);
    bench.lift()?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.sent, held,
        "a finger that held a step completed a gesture"
    );

    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&held, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    Ok(())
}

#[test]
fn a_swipe_toward_the_left_edge_enters_the_next_layer() -> io::Result<()> {
    bench!(rig, bench, GESTURES);
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    let (right, left) = (Point { x: 333, y: 233 }, Point { x: 133, y: 233 });

    bench.swipe(right, left, 100_000)?;
    bench.detent(Turn::Clockwise)?;
    let other = all(&[&RELEASES, &stroke(ConsumerUsage::SCAN_PREVIOUS_TRACK)]);
    assert_eq!(bench.sent, other, "the layer follows the mirrored axis");

    bench.swipe(left, right, 100_000)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&other, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    Ok(())
}

#[test]
fn a_faulted_report_at_the_lift_still_lifts_the_finger() -> io::Result<()> {
    bench!(rig, bench, GESTURES);
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;

    bench.rest(CENTER, 60_000)?;
    rig.controller.garble(1);
    bench.lift()?;
    bench.advance_us(50_000)?;
    let tapped = all(&[&RELEASES, &stroke(ConsumerUsage::MUTE)]);
    assert_eq!(
        bench.sent, tapped,
        "one unreadable report kept the finger down"
    );
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.sent, tapped);
    Ok(())
}

#[test]
fn a_controller_fault_never_lifts_the_finger() -> io::Result<()> {
    bench!(rig, bench, GESTURES);
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;

    bench.rest(CENTER, 60_000)?;
    rig.controller.garble(3);
    bench.advance_us(60_000)?;
    assert_eq!(bench.sent, RELEASES, "an unreadable report completed a tap");
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::SCAN_NEXT_TRACK)]),
        "an unreadable report dropped the resting finger"
    );
    assert_eq!(
        rig.controller.resets(),
        1,
        "three unreadable reports restarted the controller"
    );
    Ok(())
}

#[test]
fn a_silent_controller_cancels_the_contact_and_starts_again() -> io::Result<()> {
    bench!(rig, bench, GESTURES);
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;

    bench.rest(CENTER, 100_000)?;
    rig.controller.silence(true);
    bench.advance_us(200_000)?;
    bench.finger(None);
    bench.detent(Turn::Clockwise)?;
    let plain = all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)]);
    assert_eq!(
        bench.sent, plain,
        "a contact that the controller lost still held the knob"
    );
    bench.advance_us(2_000_000)?;
    assert_eq!(bench.sent, plain, "a lost contact completed a gesture");

    rig.controller.silence(false);
    bench.advance_us(2_000_000)?;
    assert!(rig.controller.resets() >= 2, "{}", rig.controller.resets());
    bench.rest(CENTER, 60_000)?;
    bench.lift()?;
    assert_eq!(bench.sent, all(&[&plain, &stroke(ConsumerUsage::MUTE)]));
    Ok(())
}

#[test]
fn a_position_past_the_panel_reaches_no_binding() -> io::Result<()> {
    bench!(rig, bench, GESTURES);
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;

    rig.controller.place(Some((466, 233)));
    bench.advance_us(700_000)?;
    rig.controller.place(None);
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.sent, RELEASES);

    rig.controller.place(Some((4095, 4095)));
    bench.advance_us(100_000)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)]),
        "a position past the panel held the knob"
    );
    Ok(())
}

#[test]
fn the_knob_reaches_the_host_without_a_controller() -> io::Result<()> {
    bench!(rig, bench, GESTURES, |rig| rig.controller.silence(true));
    bench.link(true)?;
    bench.advance_us(3_000_000)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    assert!(
        rig.controller.resets() >= 2,
        "the task gave up on a silent controller"
    );
    Ok(())
}

/// How long the bench waits past the start of the panel for its first frame.
const FIRST_FRAME_US: u64 = 10_000;
/// How long a start that took no command waits before the next one, with a margin.
const RESTART_US: u64 = 1_100_000;

#[test]
fn the_panel_starts_with_the_traced_sequence_and_shows_the_home_layer() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(panel_start_us() - 1_000)?;
    assert!(
        !bench.panel.contains(&PanelStep::Stream),
        "the pixel stream started before the last wait of the start ended"
    );
    assert_eq!(bench.frames.len(), 0);

    bench.advance_us(FIRST_FRAME_US)?;
    let mut expected = panel_start();
    expected.push(PanelStep::Present);
    assert_eq!(bench.panel, expected);
    assert_eq!(bench.frames.len(), 1);
    assert!(
        bench.frames[0] == hostless_frame()?,
        "the first frame without a host shows the clock"
    );

    bench.advance_us(2_000_000)?;
    assert_eq!(bench.frames.len(), 1, "an unchanged layer drew a frame");
    assert_eq!(bench.panel, expected);
    Ok(())
}

#[test]
fn a_layer_change_presents_the_frame_of_the_new_layer() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    for (shown, (layer, icon)) in [(1, Icon::SwapVert), (2, Icon::PlayPause), (3, Icon::ZoomIn)]
        .into_iter()
        .enumerate()
    {
        next_layer(&mut bench)?;
        assert_eq!(bench.frames.len(), shown + 2);
        assert!(
            bench.frames[shown + 1] == layer_frame(&DESK, layer, icon)?,
            "the frame has to show layer {layer}"
        );
    }
    assert_eq!(
        bench
            .panel
            .iter()
            .filter(|step| **step == PanelStep::Stream)
            .count(),
        1,
        "a layer change started the panel again"
    );
    Ok(())
}

#[test]
fn a_detent_inside_a_stalled_frame_steps_once() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    rig.panel.stall(30_000);
    rig.panel.turn_in_the_next_stall(Turn::Clockwise);
    next_layer(&mut bench)?;
    bench.advance_us(100_000)?;
    assert_eq!(bench.frames.len(), 2);
    let scroll = Report::Pointer(PointerReport {
        wheel: Axis::clamped(-1),
        ..PointerReport::RELEASED
    });
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &[scroll, Report::released(ReportId::Pointer)]]),
        "the detent inside the stalled frame has to step once in the new layer"
    );
    Ok(())
}

#[test]
fn a_failed_identity_read_still_starts_the_panel() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.panel.blind());
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let mut expected: Vec<PanelStep> = panel_start()
        .into_iter()
        .filter(|step| !matches!(step, PanelStep::Read(..)))
        .collect();
    expected.push(PanelStep::Present);
    assert_eq!(bench.panel, expected);
    assert_eq!(bench.frames.len(), 1);
    Ok(())
}

#[test]
fn a_panel_that_takes_no_start_starts_again_after_a_pause() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.panel.break_commands(true));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(bench.frames.len(), 0);
    let lines = |bench: &[PanelStep]| {
        bench
            .iter()
            .filter(|step| matches!(step, PanelStep::Line(_)))
            .count()
    };
    assert_eq!(lines(&bench.panel), 3);
    assert_eq!(bench.panel.len(), 3, "a broken panel took a command");

    rig.panel.break_commands(false);
    bench.advance_us(RESTART_US + panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(lines(&bench.panel), 6);
    assert_eq!(bench.frames.len(), 1);
    assert!(bench.frames[0] == hostless_frame()?);
    Ok(())
}

#[test]
fn a_frame_that_the_panel_refuses_starts_the_panel_again() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.panel.refuse_frames(1));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(bench.frames.len(), 0);
    assert_eq!(bench.panel, panel_start());

    next_layer(&mut bench)?;
    bench.advance_us(RESTART_US + panel_start_us() + FIRST_FRAME_US)?;
    let mut expected = [panel_start(), panel_start()].concat();
    expected.push(PanelStep::Present);
    assert_eq!(bench.panel, expected);
    assert_eq!(bench.frames.len(), 1);
    assert!(
        bench.frames[0] == layer_frame(&DESK, 1, Icon::SwapVert)?,
        "the frame after the second start has to show the layer of that time"
    );
    Ok(())
}

#[test]
fn the_knob_reaches_the_host_without_a_panel() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.panel.break_commands(true));
    bench.link(true)?;
    bench.advance_us(3_000_000)?;
    for _ in 0..DESK.layer_count() {
        next_layer(&mut bench)?;
    }
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_INCREMENT)])
    );
    assert_eq!(bench.frames.len(), 0);
    Ok(())
}

#[test]
fn a_clock_that_steps_back_holds_up_no_detent() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(5_000_000)?;
    bench.detent(Turn::Clockwise)?;
    bench.step_back_us(3_000_000);
    bench.detent(Turn::Counterclockwise)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent,
        all(&[
            &RELEASES,
            &stroke(ConsumerUsage::VOLUME_INCREMENT),
            &stroke(ConsumerUsage::VOLUME_DECREMENT),
            &stroke(ConsumerUsage::VOLUME_INCREMENT),
        ])
    );
    Ok(())
}

#[test]
fn a_layer_shows_the_icon_that_it_holds() -> io::Result<()> {
    let next = Action::Layer(LayerChange::Next);
    let layers = [
        Layer::new(name("Timer"))
            .with_icon(Icon::Timer)
            .bind(
                Trigger::Clockwise,
                Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
            )
            .bind(Trigger::SwipeLeft, next),
        Layer::new(name("Lock"))
            .with_icon(Icon::Lock)
            .bind(Trigger::SwipeLeft, next),
        Layer::new(name("Bare")).bind(Trigger::SwipeLeft, next),
    ];
    let profile = Profile::new(name("Icons"), &layers, &[], 0)
        .map_err(|fault| io::Error::other(format!("{fault:?}")))?;
    bench!(_rig, bench, profile);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    for (layer, icon) in [(0, Icon::Timer), (1, Icon::Lock), (2, Icon::Info)] {
        let shown = usize::from(layer);
        assert_eq!(bench.frames.len(), shown + 1);
        assert!(
            bench.frames[shown] == layer_frame(&profile, layer, icon)?,
            "layer {layer} has to show its icon"
        );
        next_layer(&mut bench)?;
    }
    Ok(())
}

const fn settings(brightness: u8, haptics: Haptics) -> Settings {
    let Some(brightness) = Percent::new(brightness) else {
        unreachable!()
    };
    match Settings::new(
        brightness,
        30,
        120,
        haptics,
        KeyboardLayout::Us,
        Rotation::Upright,
    ) {
        Some(settings) => settings,
        None => unreachable!(),
    }
}

/// Settings that differ from the defaults in the brightness and turn the motor off.
const DIM_AND_STILL: Settings = settings(30, Haptics::Off);
const STRONG: Settings = settings(60, Haptics::Strong);
/// Settings that tick the motor at medium strength, dim after 30 s, and turn off after 120 s, which the cases of ticks and of quiet times keep.
const TICKING: Settings = settings(60, Haptics::Medium);
/// The brightness command of the panel.
const BRIGHTNESS: u8 = 0x51;

/// The brightness levels that the panel took.
fn brightness_levels(steps: &[PanelStep]) -> Vec<Vec<u8>> {
    steps
        .iter()
        .filter_map(|step| match step {
            PanelStep::Write(BRIGHTNESS, level) => Some(level.clone()),
            PanelStep::Line(_)
            | PanelStep::Write(..)
            | PanelStep::Read(..)
            | PanelStep::Stream
            | PanelStep::Present => None,
        })
        .collect()
}

/// The default settings with one clockwise quarter turn.
fn quarter() -> Settings {
    Setting::Rotation.with(Settings::DEFAULT, 1)
}

/// A frame as the panel takes it when the content turns by a rotation.
fn turned(frame: &[u8], rotation: Rotation) -> Vec<u8> {
    let side = layout::PANEL.diameter;
    (0..side)
        .flat_map(|y| (0..side).map(move |x| Point { x, y }))
        .flat_map(|pixel| {
            let content = rotation.to_content(pixel, layout::PANEL);
            let at = 2 * (usize::from(content.y) * usize::from(side) + usize::from(content.x));
            [frame[at], frame[at + 1]]
        })
        .collect()
}

#[test]
fn a_stored_rotation_turns_each_frame_and_each_tap_together() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&quarter()));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.press(Key::Boot)?;
    let media = match layout::ring(usize::from(DESK.layer_count()))
        .get(2)
        .copied()
        .flatten()
    {
        Some(Target::Disc { center, .. }) => center,
        Some(Target::Box { .. }) | None => return Err(io::Error::other("no ring place")),
    };
    bench.rest(Rotation::Quarter.to_panel(media, layout::PANEL), 60_000)?;
    bench.lift()?;
    let frames = [
        layer_frame(&DESK, 0, Icon::VolumeUp)?,
        menu_frame(&DESK, 0)?,
        layer_frame(&DESK, 2, Icon::PlayPause)?,
    ];
    assert_eq!(bench.frames.len(), frames.len());
    for (index, (shown, upright)) in bench.frames.iter().zip(&frames).enumerate() {
        assert!(
            *shown == turned(upright, Rotation::Quarter),
            "frame {index} differs"
        );
    }
    Ok(())
}

#[test]
fn a_path_on_a_turned_panel_enters_the_layer_that_it_points_to() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&quarter()));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.swipe(Point { x: 233, y: 366 }, Point { x: 233, y: 100 }, 150_000)?;
    let shown = bench
        .frames
        .last()
        .ok_or_else(|| io::Error::other("the panel showed no frame"))?;
    assert!(
        *shown == turned(&layer_frame(&DESK, 1, Icon::SwapVert)?, Rotation::Quarter),
        "a path up the panel shows a move to the left of the content"
    );
    next_layer(&mut bench)?;
    assert_eq!(
        bench.frames.len(),
        2,
        "a path down the content changed the layer"
    );
    Ok(())
}

#[test]
fn a_rotation_turns_the_frames_once_a_key_keeps_it() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Rotation)?;
    bench.detent(Turn::Clockwise)?;
    let before = bench.frames.len();
    assert!(
        bench.frames.last() == Some(&values_frame(Setting::Rotation, 1)?),
        "a rotation showed before a key kept it"
    );
    bench.press(Key::Boot)?;
    assert_eq!(bench.frames.len(), before + 1);
    let shown = bench
        .frames
        .last()
        .ok_or_else(|| io::Error::other("the panel showed no frame"))?;
    assert!(
        *shown
            == turned(
                &list_frame(Setting::Rotation, quarter())?,
                Rotation::Quarter
            ),
        "the kept rotation has to turn the next frame"
    );
    assert_eq!(rig.store.settings(), Some(quarter()));
    Ok(())
}

/// The parameter bytes of the brightness command for a percentage.
fn level(percent: u8) -> Vec<u8> {
    Brightness::percent(percent).map_or_else(Vec::new, |brightness| {
        brightness.command().parameters().to_vec()
    })
}

/// The spin and brake times of the pulse of a strength.
fn pulse_us(strength: Haptics) -> io::Result<(u64, u64)> {
    let pulse = pulse(strength).ok_or_else(|| io::Error::other("the strength has no pulse"))?;
    Ok((
        u64::from(pulse.spin_ms) * 1_000,
        u64::from(pulse.brake_ms) * 1_000,
    ))
}

/// How many times the panel started its pixel stream.
fn streams(steps: &[PanelStep]) -> usize {
    steps
        .iter()
        .filter(|step| **step == PanelStep::Stream)
        .count()
}

#[test]
fn the_highlighted_brightness_reaches_the_panel_and_the_power_key_restores_it() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Brightness)?;
    assert_eq!(
        brightness_levels(&bench.panel),
        [level(60)],
        "the values changed the panel as they opened"
    );
    for _ in 0..3 {
        bench.detent(Turn::Clockwise)?;
    }
    assert_eq!(
        brightness_levels(&bench.panel),
        [level(60), level(80), level(100)]
    );
    bench.press(Key::Power)?;
    assert_eq!(
        brightness_levels(&bench.panel),
        [level(60), level(80), level(100), level(60)]
    );
    Ok(())
}

#[test]
fn a_kept_brightness_stays_on_the_panel_without_another_command() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Brightness)?;
    bench.detent(Turn::Clockwise)?;
    bench.press(Key::Boot)?;
    bench.press(Key::Power)?;
    assert_eq!(brightness_levels(&bench.panel), [level(60), level(80)]);
    Ok(())
}

#[test]
fn a_stored_brightness_between_two_values_stays_until_the_highlight_moves() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&DIM_AND_STILL));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Brightness)?;
    assert_eq!(brightness_levels(&bench.panel), [level(30)]);
    bench.detent(Turn::Counterclockwise)?;
    bench.press(Key::Power)?;
    assert_eq!(
        brightness_levels(&bench.panel),
        [level(30), level(20), level(30)]
    );
    Ok(())
}

#[test]
fn a_panel_that_starts_again_takes_the_brightness_of_that_time() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Brightness)?;
    bench.detent(Turn::Clockwise)?;
    rig.panel.refuse_frames(1);
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(RESTART_US + panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(streams(&bench.panel), 2);
    assert_eq!(
        brightness_levels(&bench.panel),
        [level(60), level(80), level(100), level(100)],
        "the second start has to take the brightness of that time"
    );
    let shown = bench
        .frames
        .last()
        .ok_or_else(|| io::Error::other("the panel showed no frame"))?;
    assert!(*shown == values_frame(Setting::Brightness, 4)?);
    Ok(())
}

#[test]
fn a_panel_that_starts_again_after_another_change_takes_the_latest_brightness() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Brightness)?;
    bench.detent(Turn::Clockwise)?;
    rig.panel.refuse_frames(1);
    bench.detent(Turn::Clockwise)?;
    bench.detent(Turn::Counterclockwise)?;
    bench.advance_us(RESTART_US + panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(streams(&bench.panel), 2);
    assert_eq!(
        brightness_levels(&bench.panel),
        [level(60), level(80), level(100), level(80)],
        "the second start has to take the brightness of its own time"
    );
    let shown = bench
        .frames
        .last()
        .ok_or_else(|| io::Error::other("the panel showed no frame"))?;
    assert!(*shown == values_frame(Setting::Brightness, 3)?);
    Ok(())
}

#[test]
fn a_brightness_that_the_panel_refuses_starts_the_panel_again() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Brightness)?;
    rig.panel.refuse_writes(1);
    bench.detent(Turn::Clockwise)?;
    assert_eq!(brightness_levels(&bench.panel), [level(60)]);
    bench.advance_us(RESTART_US + panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(
        streams(&bench.panel),
        2,
        "a refused brightness has to start the panel again"
    );
    assert_eq!(brightness_levels(&bench.panel), [level(60), level(80)]);
    let shown = bench
        .frames
        .last()
        .ok_or_else(|| io::Error::other("the panel showed no frame"))?;
    assert!(*shown == values_frame(Setting::Brightness, 3)?);
    Ok(())
}

#[test]
fn the_highlighted_strength_shapes_the_tick_of_the_vibration_values() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&TICKING));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Haptics)?;
    for turn in [
        Turn::Clockwise,
        Turn::Counterclockwise,
        Turn::Counterclockwise,
        Turn::Counterclockwise,
    ] {
        bench.detent(turn)?;
        bench.advance_us(200_000)?;
    }
    let steps_to_the_row = SystemRows::of(&DESK, Radios::BOTH, bench.report_host())
        .position(SystemRow::Settings)
        .ok_or_else(|| io::Error::other("the profile lacks the row"))?
        + settings_place(row(Setting::Haptics))?;
    let mut expected = vec![pulse_us(Haptics::Medium)?; steps_to_the_row];
    expected.extend([
        pulse_us(Haptics::Strong)?,
        pulse_us(Haptics::Medium)?,
        pulse_us(Haptics::Light)?,
    ]);
    assert_eq!(
        pulses(&bench.motor)?,
        expected,
        "the highlight of no vibration has to stay still"
    );
    bench.press(Key::Power)?;
    bench.detent(Turn::Counterclockwise)?;
    bench.advance_us(200_000)?;
    assert_eq!(
        pulses(&bench.motor)?.last(),
        Some(&pulse_us(Haptics::Medium)?),
        "the power key has to restore the kept strength"
    );
    Ok(())
}

#[test]
fn a_kept_value_reaches_the_store_once() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Brightness)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(rig.store.writes(), 0, "a preview reached the store");
    bench.press(Key::Boot)?;
    let brighter = Setting::Brightness.with(Settings::DEFAULT, 3);
    assert_eq!(rig.store.settings(), Some(brighter));
    assert_eq!(rig.store.writes(), 1);

    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    bench.press(Key::Power)?;
    bench.press(Key::Power)?;
    assert_eq!(rig.store.settings(), Some(brighter));
    assert_eq!(rig.store.writes(), 1, "a restored value reached the store");
    Ok(())
}

#[test]
fn a_kept_value_that_the_store_holds_writes_nothing() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.store.keep(&STRONG));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Brightness)?;
    bench.press(Key::Boot)?;
    assert_eq!(rig.store.writes(), 0);
    Ok(())
}

#[test]
fn a_keep_writes_the_first_record_of_an_empty_store() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Brightness)?;
    bench.press(Key::Boot)?;
    assert_eq!(rig.store.settings(), Some(Settings::DEFAULT));
    assert_eq!(rig.store.writes(), 1);
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)?;
    assert_eq!(rig.store.writes(), 1);
    Ok(())
}

#[test]
fn a_store_that_takes_no_write_keeps_the_value_and_the_next_keep_writes_again() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    rig.store.break_writes(true);
    open_values(&mut bench, Setting::Brightness)?;
    bench.detent(Turn::Clockwise)?;
    bench.press(Key::Boot)?;
    let brighter = Setting::Brightness.with(Settings::DEFAULT, 3);
    assert_eq!(rig.store.settings(), None);
    assert_eq!(brightness_levels(&bench.panel).last(), Some(&level(80)));
    let shown = bench
        .frames
        .last()
        .ok_or_else(|| io::Error::other("the panel showed no frame"))?;
    assert!(
        *shown == list_frame(Setting::Brightness, brighter)?,
        "a failed write dropped the kept value"
    );

    rig.store.break_writes(false);
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)?;
    assert_eq!(rig.store.settings(), Some(brighter));
    Ok(())
}

/// The spin and brake times of each pulse in a motor log that starts and ends at rest.
fn pulses(motor: &[(u64, Drive)]) -> io::Result<Vec<(u64, u64)>> {
    let Some(((_, Drive::Coast), drives)) = motor.split_first() else {
        return Err(io::Error::other("the motor has to start at rest"));
    };
    drives
        .chunks(3)
        .map(|pulse| match pulse {
            [
                (spun, Drive::Spin),
                (braked, Drive::Brake),
                (rested, Drive::Coast),
            ] => Ok((braked - spun, rested - braked)),
            _ => Err(io::Error::other(format!("no whole pulse: {pulse:?}"))),
        })
        .collect()
}

#[test]
fn a_detent_leaves_the_motor_still_under_the_default_settings() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    assert_eq!(bench.motor, [(0, Drive::Coast)]);
    assert_eq!(
        bench.sent.len(),
        RELEASES.len() + 2,
        "the detent reaches the host"
    );
    Ok(())
}

#[test]
fn a_detent_ticks_the_motor_once_with_a_kept_medium_strength() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&TICKING));
    bench.link(true)?;
    assert_eq!(bench.motor, [(0, Drive::Coast)]);
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    assert_eq!(pulses(&bench.motor)?, [(35_000, 15_000)]);
    bench.advance_us(2_000_000)?;
    assert_eq!(bench.motor.len(), 4, "the motor moved without a tick");
    Ok(())
}

#[test]
fn ticks_inside_one_pulse_join_into_the_next_pulse() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&TICKING));
    bench.link(true)?;
    for _ in 0..3 {
        bench.detent(Turn::Clockwise)?;
    }
    bench.advance_us(500_000)?;
    assert_eq!(
        pulses(&bench.motor)?,
        [(35_000, 15_000), (35_000, 15_000)],
        "three ticks within one pulse have to end in two whole pulses"
    );
    assert_eq!(
        bench.sent.len(),
        RELEASES.len() + 6,
        "every detent still reaches the host"
    );
    Ok(())
}

#[test]
fn haptics_that_the_settings_turn_off_drive_nothing() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&DIM_AND_STILL));
    bench.link(true)?;
    bench.detent(Turn::Clockwise)?;
    bench.detent(Turn::Counterclockwise)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.motor, [(0, Drive::Coast)]);
    assert_eq!(bench.sent.len(), RELEASES.len() + 4);
    Ok(())
}

#[test]
fn a_stored_brightness_reaches_the_panel_start() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&DIM_AND_STILL));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(brightness_levels(&bench.panel), [[76]]);
    assert_eq!(bench.frames.len(), 1);
    Ok(())
}

#[test]
fn a_stored_strength_shapes_the_motor_pulse() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&STRONG));
    bench.link(true)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    assert_eq!(pulses(&bench.motor)?, [(50_000, 18_000)]);
    Ok(())
}

/// Checks what follows a detent under the default settings: a still motor, and a dim panel 10 s later, where the kept settings of these cases dim after 30 s.
fn shows_the_defaults_after_a_detent(bench: &mut Bench<'_>) -> io::Result<()> {
    assert_eq!(
        bench.motor,
        [(0, Drive::Coast)],
        "the defaults leave the motor off"
    );
    let lit = brightness_levels(&bench.panel).len();
    bench.advance_us(10_000_000)?;
    assert_eq!(
        brightness_levels(&bench.panel)
            .get(lit..)
            .unwrap_or_default(),
        [[38]],
        "the defaults dim the panel 10 s after the detent"
    );
    Ok(())
}

#[test]
fn a_damaged_settings_record_yields_the_defaults() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| {
        rig.store.keep(&DIM_AND_STILL);
        rig.store.damage();
    });
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(brightness_levels(&bench.panel), [[153]]);
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    shows_the_defaults_after_a_detent(&mut bench)
}

#[test]
fn a_store_that_fails_yields_the_defaults() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| {
        rig.store.keep(&DIM_AND_STILL);
        rig.store.break_reads();
    });
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(brightness_levels(&bench.panel), [[153]]);
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    shows_the_defaults_after_a_detent(&mut bench)
}

/// The name that the device gives in its welcome.
const FIRMWARE: &[u8] = concat!("knob ", env!("CARGO_PKG_VERSION")).as_bytes();
const SECOND_ICON: Icon = Icon::Bedtime;
const NOTHING: [Vec<u8>; 0] = [];

fn label(text: &str) -> Name {
    Name::new(text).unwrap_or_else(|| unreachable!("the test names are valid"))
}

fn slot(index: u8) -> Slot {
    Slot::new(index).unwrap_or(Slot::FIRST)
}

/// A profile of one layer, whose home index equals the one of the built-in profile.
fn second() -> Profile {
    let layer = Layer::new(label("Second"))
        .with_icon(SECOND_ICON)
        .bind(Trigger::Clockwise, Action::Consumer(ConsumerUsage::MUTE));
    Profile::new(label("Second"), &[layer], &[], DESK.home())
        .unwrap_or_else(|fault| unreachable!("the second profile is valid: {fault:?}"))
}

/// A profile whose tap selects the next filled slot.
fn switching() -> Profile {
    let layer = Layer::new(label("Switch"))
        .bind(Trigger::Tap, Action::Profile(ProfileChange::Next))
        .bind(
            Trigger::Clockwise,
            Action::Consumer(ConsumerUsage::VOLUME_INCREMENT),
        );
    Profile::new(label("Switching"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the switching profile is valid: {fault:?}"))
}

#[test]
fn a_profile_action_selects_the_next_filled_slot_and_takes_its_home() -> io::Result<()> {
    bench!(rig, bench, switching(), |rig| rig
        .profiles
        .put(2, &second()));
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    let before = bench.sent.len();
    bench.rest(CENTER, 60_000)?;
    bench.lift()?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.sent[before..],
        RELEASES,
        "the selection lets go of every key"
    );
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent[before..],
        all(&[&RELEASES, &stroke(ConsumerUsage::MUTE)]),
        "the step runs the binding of the selected profile"
    );
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Hello)?;
    assert_eq!(bench.host_heard(), [welcome(2, [true, false, true, false])]);
    Ok(())
}

/// A profile whose clockwise step selects the next filled slot.
fn stepping() -> Profile {
    let layer =
        Layer::new(label("Step")).bind(Trigger::Clockwise, Action::Profile(ProfileChange::Next));
    Profile::new(label("Stepping"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the stepping profile is valid: {fault:?}"))
}

#[test]
fn two_queued_profile_steps_select_two_slots_in_turn() -> io::Result<()> {
    bench!(rig, bench, stepping(), |rig| {
        rig.profiles.put(1, &stepping());
        rig.profiles.put(2, &second());
    });
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    bench.detent_during_a_stall(Turn::Clockwise)?;
    bench.detent_during_a_stall(Turn::Clockwise)?;
    bench.settle()?;
    bench.advance_us(200_000)?;
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Hello)?;
    assert_eq!(
        bench.host_heard(),
        [welcome(2, [true, true, true, false])],
        "the second step ran under the profile that the first one selected"
    );
    Ok(())
}

/// A profile whose tap and clockwise step ask the host to run a command, and whose other step turns the volume down.
fn hosting() -> Profile {
    let layer = Layer::new(label("Host"))
        .bind(Trigger::Tap, Action::Host(7))
        .bind(Trigger::Clockwise, Action::Host(1))
        .bind(
            Trigger::Counterclockwise,
            Action::Consumer(ConsumerUsage::VOLUME_DECREMENT),
        );
    Profile::new(label("Hosting"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the hosting profile is valid: {fault:?}"))
}

fn record_of(profile: &Profile) -> Vec<u8> {
    let mut record = vec![0; device_core::profile::RECORD_CAPACITY];
    let length = device_core::profile::encode(profile, &mut record).unwrap_or_default();
    record.truncate(length);
    record
}

fn framed(message: &Message<'_>) -> Vec<u8> {
    let mut out = vec![0; FRAME_CAPACITY];
    let length = frame::encode(&payload(message), &mut out).unwrap_or_default();
    out.truncate(length);
    out
}

fn welcome(active: u8, filled: [bool; 4]) -> Vec<u8> {
    payload(&Message::Welcome {
        active: slot(active),
        filled,
        firmware: FIRMWARE,
    })
}

fn refused(kind: Kind, reason: Refusal) -> Vec<u8> {
    payload(&Message::Refused { kind, reason })
}

#[test]
fn a_greeting_gets_the_active_slot_the_filled_slots_and_the_firmware() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.profiles.put(2, &second()));
    bench.host_sends(&Message::Hello)?;
    assert_eq!(bench.host_heard(), NOTHING, "no program holds the channel");
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Hello)?;
    assert_eq!(bench.host_heard(), [welcome(0, [true, false, true, false])]);
    Ok(())
}

#[test]
fn a_profile_in_the_first_slot_replaces_the_built_in_one() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.profiles.put(0, &second()));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let shown = layer_frame(&second(), DESK.home(), SECOND_ICON)?;
    assert!(
        bench.frames.last() == Some(&shown),
        "the panel shows another frame"
    );
    Ok(())
}

#[test]
fn a_selection_of_a_filled_slot_takes_its_home_and_releases_every_key() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.profiles.put(1, &second()));
    bench.link(true)?;
    bench.detent(Turn::Clockwise)?;
    let before = bench.sent.len();
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Select { slot: slot(1) })?;
    assert_eq!(bench.sent[before..], RELEASES);
    assert_eq!(bench.host_heard(), NOTHING, "a selection has no reply");
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        bench.sent[before..],
        all(&[&RELEASES, &stroke(ConsumerUsage::MUTE)]),
        "the step runs the binding of the selected profile"
    );
    bench.host_sends(&Message::Hello)?;
    assert_eq!(bench.host_heard(), [welcome(1, [true, true, false, false])]);
    Ok(())
}

#[test]
fn a_selection_of_a_profile_with_the_shown_home_draws_the_new_profile() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.profiles.put(1, &second()));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Select { slot: slot(1) })?;
    let shown = layer_frame(&second(), DESK.home(), SECOND_ICON)?;
    assert!(
        bench.frames.last() == Some(&shown),
        "the panel shows another frame"
    );
    Ok(())
}

#[test]
fn a_selection_of_an_empty_slot_changes_nothing() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    let (sent, frames) = (bench.sent.len(), bench.frames.len());
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Select { slot: slot(3) })?;
    assert_eq!(bench.host_heard(), [refused(Kind::Select, Refusal::Slot)]);
    assert_eq!((bench.sent.len(), bench.frames.len()), (sent, frames));
    Ok(())
}

#[test]
fn a_written_profile_reaches_the_store_and_ends_the_run() -> io::Result<()> {
    bench!(rig, bench, DESK);
    let record = record_of(&second());
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Read { slot: slot(0) })?;
    let desk = record_of(&DESK);
    let read = payload(&Message::Record {
        slot: slot(0),
        record: &desk,
    });
    assert_eq!(bench.host_heard(), [read]);
    bench.host_sends(&Message::Write {
        slot: slot(1),
        record: &record,
    })?;
    let written = payload(&Message::Written { slot: slot(1) });
    assert_eq!(bench.host_heard().last(), Some(&written));
    assert_eq!(rig.profiles.record(1), Some(record));
    assert!(bench.restarted());
    Ok(())
}

#[test]
fn a_written_profile_ends_the_run_when_its_confirmation_finds_no_host() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.profiles.leave_on_save());
    let record = record_of(&second());
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Write {
        slot: slot(2),
        record: &record,
    })?;
    assert_eq!(bench.host_heard(), NOTHING);
    assert_eq!(rig.profiles.record(2), Some(record));
    assert!(bench.restarted());
    Ok(())
}

#[test]
fn a_profile_that_fails_its_decoder_or_the_store_never_ends_the_run() -> io::Result<()> {
    bench!(rig, bench, DESK);
    let mut damaged = record_of(&second());
    if let Some(byte) = damaged.get_mut(10) {
        *byte ^= 0xFF;
    }
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Write {
        slot: slot(1),
        record: &damaged,
    })?;
    rig.profiles.break_writes(true);
    let record = record_of(&second());
    bench.host_sends(&Message::Write {
        slot: slot(1),
        record: &record,
    })?;
    assert_eq!(
        bench.host_heard(),
        [
            refused(Kind::Write, Refusal::Record),
            refused(Kind::Write, Refusal::Store)
        ]
    );
    assert_eq!(rig.profiles.record(1), None);
    assert!(!bench.restarted());
    Ok(())
}

/// A network name that exists in these tests alone.
const NETWORK: &[u8] = b"synthetic-net";
/// A passphrase that exists in these tests alone.
const PASSPHRASE: &[u8] = b"synthetic horse 9!";

fn network() -> Ssid {
    Ssid::new(NETWORK).unwrap_or_else(|fault| unreachable!("the test name is valid: {fault:?}"))
}

fn credentials_record(credentials: &Credentials) -> Vec<u8> {
    let mut record = vec![0; wifi::RECORD_CAPACITY];
    let length = wifi::encode(credentials, &mut record).unwrap_or_default();
    record.truncate(length);
    record
}

fn protected_record() -> Vec<u8> {
    let passphrase = Passphrase::new(PASSPHRASE)
        .unwrap_or_else(|fault| unreachable!("the test passphrase is valid: {fault:?}"));
    credentials_record(&Credentials::protected(network(), passphrase))
}

fn open_record() -> Vec<u8> {
    credentials_record(&Credentials::open(network()))
}

/// Wraps the parts of a body into a credentials record with a valid envelope.
fn sealed_credentials(parts: &[&[u8]]) -> Vec<u8> {
    let body = parts.concat();
    let mut record = Vec::from(wifi::MAGIC);
    record.push(wifi::FORMAT);
    record.extend(u16::try_from(body.len()).unwrap_or(u16::MAX).to_le_bytes());
    record.extend(body);
    let check = crc32(record.get(wifi::MAGIC.len()..).unwrap_or_default());
    record.extend(check.to_le_bytes());
    record
}

fn credentials_message(record: &[u8]) -> Message<'_> {
    Message::Credentials {
        record: CredentialsRecord::new(record)
            .unwrap_or_else(|| unreachable!("test records fit the limit")),
    }
}

#[test]
fn credentials_from_the_host_reach_the_store_and_the_host_hears_that_they_are_kept()
-> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let protected = protected_record();
    bench.host_sends(&credentials_message(&protected))?;
    assert_eq!(bench.host_heard(), [payload(&Message::Kept)]);
    assert_eq!(rig.credentials.record(), Some(protected));
    let open = open_record();
    bench.host_sends(&credentials_message(&open))?;
    assert_eq!(
        rig.credentials.record(),
        Some(open),
        "a later record takes the place of the one before"
    );
    bench.host_sends(&Message::Hello)?;
    assert_eq!(
        bench.host_heard(),
        [
            payload(&Message::Kept),
            payload(&Message::Kept),
            welcome(0, [true, false, false, false])
        ]
    );
    assert!(!bench.restarted(), "the run goes on after a keep");
    Ok(())
}

#[test]
fn a_credentials_record_that_the_core_refuses_comes_back_refused_and_keeps_nothing()
-> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let kept = open_record();
    rig.credentials.put(&kept);
    let mut damaged = protected_record();
    if let Some(byte) = damaged.get_mut(10) {
        *byte ^= 0x01;
    }
    let short = sealed_credentials(&[&[13], NETWORK, &[1, 7], b"seven!!"]);
    assert_eq!(
        wifi::decode(&short).err(),
        Some(RecordFault::Capacity),
        "the envelope holds, so the field rules refuse the record"
    );
    let mut settings = [0; device_core::settings::RECORD_BYTES];
    let length = device_core::settings::encode(&Settings::DEFAULT, &mut settings).unwrap_or(0);
    let records: [&[u8]; 4] = [
        &[],
        &damaged,
        &short,
        settings.get(..length).unwrap_or_default(),
    ];
    for record in records {
        bench.host_sends(&credentials_message(record))?;
    }
    assert_eq!(
        bench.host_heard(),
        vec![refused(Kind::Credentials, Refusal::Record); records.len()]
    );
    assert_eq!(
        rig.credentials.record(),
        Some(kept),
        "a refused record leaves the kept one"
    );
    Ok(())
}

#[test]
fn a_store_that_refuses_answers_the_keep_and_the_forget_with_a_refusal_of_the_store()
-> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let kept = open_record();
    rig.credentials.put(&kept);
    rig.credentials.break_writes(true);
    bench.host_sends(&credentials_message(&protected_record()))?;
    bench.host_sends(&Message::Forget)?;
    assert_eq!(
        bench.host_heard(),
        [
            refused(Kind::Credentials, Refusal::Store),
            refused(Kind::Forget, Refusal::Store)
        ]
    );
    assert_eq!(rig.credentials.record(), Some(kept));
    assert!(!bench.restarted());
    Ok(())
}

#[test]
fn a_forget_drops_the_kept_credentials_and_the_host_hears_that_they_are_forgotten() -> io::Result<()>
{
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    rig.credentials.put(&protected_record());
    bench.host_sends(&Message::Forget)?;
    assert_eq!(bench.host_heard(), [payload(&Message::Forgotten)]);
    assert_eq!(rig.credentials.record(), None);
    bench.host_sends(&Message::Forget)?;
    assert_eq!(
        bench.host_heard(),
        [payload(&Message::Forgotten), payload(&Message::Forgotten)],
        "a store without credentials forgets nothing and answers alike"
    );
    assert!(!bench.restarted());
    Ok(())
}

/// The password of the test broker, which exists in these cases alone.
const BROKER_PASSWORD: &str = "synthetic-pass";

/// The record of the test broker as the core writes it, with the user and the password, or without a user.
fn broker_record(user: Option<&str>) -> Vec<u8> {
    let host =
        Host::new(b"broker.home").unwrap_or_else(|_| unreachable!("the test host passes the core"));
    let port = NonZeroU16::new(1884).unwrap_or(NonZeroU16::MIN);
    let secret = |text: &str| {
        Secret::new(text.as_bytes()).unwrap_or_else(|_| unreachable!("the test secrets pass"))
    };
    let kept = match user {
        Some(user) => Broker::with_login(host, port, secret(user), secret(BROKER_PASSWORD)),
        None => Broker::anonymous(host, port),
    };
    let mut out = [0; broker::RECORD_CAPACITY];
    let length = broker::encode(&kept, &mut out).unwrap_or(0);
    out.get(..length).unwrap_or_default().to_vec()
}

fn broker_message(record: &[u8]) -> Message<'_> {
    Message::Broker {
        record: BrokerRecord::new(record)
            .unwrap_or_else(|| unreachable!("test records fit the limit")),
    }
}

#[test]
fn a_broker_from_the_host_reaches_the_store_and_the_host_hears_that_it_is_kept() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let login = broker_record(Some("knob"));
    bench.host_sends(&broker_message(&login))?;
    assert_eq!(bench.host_heard(), [payload(&Message::Kept)]);
    assert_eq!(rig.brokers.record(), Some(login));
    let anonymous = broker_record(None);
    bench.host_sends(&broker_message(&anonymous))?;
    assert_eq!(
        rig.brokers.record(),
        Some(anonymous),
        "a later record takes the place of the one before"
    );
    assert_eq!(
        rig.credentials.record(),
        None,
        "a broker leaves the credentials store alone"
    );
    assert!(!bench.restarted(), "the run goes on after a keep");
    Ok(())
}

#[test]
fn a_broker_record_that_the_core_refuses_comes_back_refused_and_keeps_nothing() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let kept = broker_record(None);
    rig.brokers.put(&kept);
    let mut damaged = broker_record(Some("knob"));
    if let Some(byte) = damaged.get_mut(9) {
        *byte ^= 0x01;
    }
    let mut underscore = broker_record(None);
    if let Some(byte) = underscore.get_mut(8 + 6) {
        // The seventh byte of the host turns into an underscore, and the envelope takes a new checksum.
        *byte = b'_';
    }
    let resealed = reseal(&underscore);
    assert_eq!(
        broker::decode(&resealed).err(),
        Some(RecordFault::Text),
        "the envelope holds, so the host rule refuses the record"
    );
    let records: [&[u8]; 4] = [&[], &damaged, &resealed, &protected_record()];
    for record in records {
        bench.host_sends(&broker_message(record))?;
    }
    assert_eq!(
        bench.host_heard(),
        vec![refused(Kind::Broker, Refusal::Record); records.len()]
    );
    assert_eq!(
        rig.brokers.record(),
        Some(kept),
        "a refused record leaves the kept one"
    );
    Ok(())
}

/// Writes the checksum of a record again over its changed body.
fn reseal(record: &[u8]) -> Vec<u8> {
    let body_end = record.len().saturating_sub(4);
    let mut resealed = record.get(..body_end).unwrap_or_default().to_vec();
    let check = crc32(resealed.get(broker::MAGIC.len()..).unwrap_or_default());
    resealed.extend(check.to_le_bytes());
    resealed
}

#[test]
fn a_broker_store_that_refuses_answers_the_keep_and_the_forget_with_a_refusal_of_the_store()
-> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let kept = broker_record(None);
    rig.brokers.put(&kept);
    rig.brokers.break_writes(true);
    bench.host_sends(&broker_message(&broker_record(Some("knob"))))?;
    bench.host_sends(&Message::ForgetBroker)?;
    assert_eq!(
        bench.host_heard(),
        [
            refused(Kind::Broker, Refusal::Store),
            refused(Kind::ForgetBroker, Refusal::Store)
        ]
    );
    assert_eq!(rig.brokers.record(), Some(kept));
    assert!(!bench.restarted());
    Ok(())
}

#[test]
fn a_broker_forget_drops_the_kept_broker_and_the_host_hears_that_it_is_forgotten() -> io::Result<()>
{
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    rig.brokers.put(&broker_record(Some("knob")));
    rig.credentials.put(&protected_record());
    bench.host_sends(&Message::ForgetBroker)?;
    assert_eq!(bench.host_heard(), [payload(&Message::Forgotten)]);
    assert_eq!(rig.brokers.record(), None);
    assert!(
        rig.credentials.record().is_some(),
        "a forgotten broker leaves the credentials"
    );
    bench.host_sends(&Message::ForgetBroker)?;
    assert_eq!(
        bench.host_heard(),
        [payload(&Message::Forgotten), payload(&Message::Forgotten)],
        "a store without a broker forgets nothing and answers alike"
    );
    Ok(())
}

/// The node of the knob of the bench and its topics.
const NODE: &str = "p4knob-0a1b2c";
const AVAILABILITY: &str = "p4knob/p4knob-0a1b2c/availability";
const STATE: &str = "p4knob/p4knob-0a1b2c/dial";
const DISCOVERY: &str = "homeassistant/device/p4knob-0a1b2c/config";

/// A layer whose detents and tap publish their event types of the dial to Home Assistant.
const ASSISTED: Profile = match Profile::new(
    name("Assisted"),
    &[Layer::new(name("Lights"))
        .bind(Trigger::Clockwise, Action::Assistant(EventType::Clockwise))
        .bind(
            Trigger::Counterclockwise,
            Action::Assistant(EventType::Counterclockwise),
        )
        .bind(Trigger::Tap, Action::Assistant(EventType::Tap))],
    &[],
    0,
) {
    Ok(profile) => profile,
    Err(_) => unreachable!(),
};

/// The discovery payload of the knob of the bench as the writer of the core gives it.
fn discovery_payload() -> String {
    let named = NodeName::of(BrokerHost::CHIP);
    let device = Device {
        node: named.id(),
        name: named.device(),
        firmware: env!("CARGO_PKG_VERSION"),
    };
    let mut out = [0; 1024];
    let length = device.discovery_payload(&mut out).unwrap_or(0);
    String::from_utf8_lossy(out.get(..length).unwrap_or_default()).into_owned()
}

/// The start of a client for the test broker, with the user and the password or without a user.
fn started(user: bool) -> MqttStep {
    MqttStep::Started {
        lengths: broker::Lengths {
            host: 11,
            port: 1884,
            user: user.then_some(4),
            password: user.then_some(14),
        },
        client: NODE.to_owned(),
        will: AVAILABILITY.to_owned(),
        status: "homeassistant/status".to_owned(),
    }
}

fn published(topic: &str, payload: &str, delivery: Delivery, retain: bool) -> MqttStep {
    MqttStep::Published {
        topic: topic.to_owned(),
        payload: payload.to_owned(),
        delivery,
        retain,
    }
}

/// The discovery payload and then the availability, each at least once, and the availability retained.
fn announcement() -> [MqttStep; 2] {
    [
        published(
            DISCOVERY,
            &discovery_payload(),
            Delivery::AtLeastOnce,
            false,
        ),
        published(AVAILABILITY, "online", Delivery::AtLeastOnce, true),
    ]
}

/// The word that the knob leaves, retained, which a forget or a new broker publishes before the client stops.
fn farewell() -> MqttStep {
    published(AVAILABILITY, "offline", Delivery::AtLeastOnce, true)
}

/// One event of the dial, at most once and never retained.
fn event(event_type: &str) -> MqttStep {
    published(
        STATE,
        &format!("{{\"event_type\":\"{event_type}\"}}"),
        Delivery::AtMostOnce,
        false,
    )
}

/// The steps of a client of the test broker with a user that connected at the start.
fn connected_from_start() -> Vec<MqttStep> {
    [
        Vec::from([started(true), MqttStep::Connected]),
        announcement().to_vec(),
    ]
    .concat()
}

#[test]
fn a_kept_broker_connects_once_the_link_is_up_and_announces_the_dial() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.credentials.put(&open_record());
        rig.brokers.put(&broker_record(Some("knob")));
    });
    assert_eq!(
        bench.mqtt,
        connected_from_start(),
        "the discovery payload precedes the availability"
    );
    assert!(rig.broker.connected());
    bench.advance_us(60_000_000)?;
    assert_eq!(
        bench.mqtt,
        connected_from_start(),
        "a connection that stays announces nothing more"
    );
    Ok(())
}

#[test]
fn a_kept_broker_waits_for_the_link_and_a_store_without_a_broker_starts_no_client() -> io::Result<()>
{
    bench!(rig, bench, DESK, |rig| {
        rig.credentials.put(&open_record());
        rig.brokers.put(&broker_record(None));
        rig.network.set_reachable(false);
    });
    bench.advance_us(10_000_000)?;
    assert_eq!(bench.mqtt, [], "no client starts before the link");
    bench.network(true)?;
    bench.advance_us(20_000_000)?;
    assert_eq!(
        bench.mqtt,
        [
            Vec::from([started(false), MqttStep::Connected]),
            announcement().to_vec()
        ]
        .concat(),
        "the first join after the network came back starts the client"
    );
    bench!(_alone, unbrokered, DESK, |rig| rig
        .credentials
        .put(&open_record()));
    unbrokered.advance_us(10_000_000)?;
    assert_eq!(
        unbrokered.mqtt,
        [],
        "a store without a broker starts no client"
    );
    Ok(())
}

#[test]
fn a_lost_broker_publishes_nothing_until_the_client_connects_again_and_announces() -> io::Result<()>
{
    bench!(rig, bench, ASSISTED, |rig| {
        rig.credentials.put(&open_record());
        rig.brokers.put(&broker_record(Some("knob")));
    });
    bench.broker(false)?;
    bench.detent(Turn::Clockwise)?;
    bench.detent(Turn::Counterclockwise)?;
    assert_eq!(
        bench.mqtt,
        [connected_from_start(), Vec::from([MqttStep::Disconnected])].concat(),
        "a lost connection drops the events"
    );
    bench.broker(true)?;
    bench.detent(Turn::Counterclockwise)?;
    assert_eq!(
        bench.mqtt,
        [
            connected_from_start(),
            Vec::from([MqttStep::Disconnected, MqttStep::Connected]),
            announcement().to_vec(),
            Vec::from([event("counterclockwise")])
        ]
        .concat(),
        "the client connects again on its own, and the task starts no second client"
    );
    Ok(())
}

#[test]
fn home_assistant_coming_online_asks_for_the_announcement_again() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.credentials.put(&open_record());
        rig.brokers.put(&broker_record(Some("knob")));
    });
    bench.assistant(Status::Offline)?;
    assert_eq!(
        bench.mqtt,
        connected_from_start(),
        "a stop of Home Assistant asks nothing"
    );
    bench.assistant(Status::Online)?;
    assert_eq!(
        bench.mqtt,
        [connected_from_start(), announcement().to_vec()].concat()
    );
    Ok(())
}

#[test]
fn each_detent_and_tap_of_an_assistant_binding_publishes_its_event_once() -> io::Result<()> {
    bench!(rig, bench, ASSISTED, |rig| {
        rig.credentials.put(&open_record());
        rig.brokers.put(&broker_record(Some("knob")));
    });
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    bench.detent(Turn::Clockwise)?;
    bench.detent(Turn::Clockwise)?;
    bench.detent(Turn::Counterclockwise)?;
    // A step that a resting finger meets counts as a held step, so the tap waits for the last step.
    bench.advance_us(200_000)?;
    bench.rest(CENTER, 60_000)?;
    bench.lift()?;
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.mqtt,
        [
            connected_from_start(),
            Vec::from([
                event("clockwise"),
                event("clockwise"),
                event("counterclockwise"),
                event("tap")
            ])
        ]
        .concat()
    );
    assert_eq!(
        bench.sent, RELEASES,
        "the link takes its releases and no report for the dial"
    );
    Ok(())
}

#[test]
fn a_new_broker_restarts_the_client_and_a_forget_says_offline_and_stops_it() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.credentials.put(&open_record());
        rig.brokers.put(&broker_record(Some("knob")));
    });
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&broker_message(&broker_record(None)))?;
    bench.host_sends(&Message::ForgetBroker)?;
    bench.advance_us(10_000_000)?;
    assert_eq!(
        bench.mqtt,
        [
            connected_from_start(),
            Vec::from([
                farewell(),
                MqttStep::Stopped,
                started(false),
                MqttStep::Connected
            ]),
            announcement().to_vec(),
            Vec::from([farewell(), MqttStep::Stopped])
        ]
        .concat()
    );
    bench.broker(false)?;
    bench.broker(true)?;
    assert_eq!(
        bench.mqtt.last(),
        Some(&MqttStep::Stopped),
        "a stopped client never connects again"
    );
    Ok(())
}

#[test]
fn the_wifi_page_names_where_the_broker_client_stands() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.credentials.put(&open_record());
        rig.brokers.put(&broker_record(Some("knob")));
    });
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_wifi_page(&mut bench)?;
    bench.advance_us(1_100_000)?;
    let up = WifiReading {
        station: Station::Up { failures: 0 },
        time: TimeSync::Failed,
    };
    assert!(
        bench.frames.last() == Some(&wifi_broker_frame(up, ClientPhase::Connected)?),
        "the page names the connected client"
    );
    bench.broker(false)?;
    bench.advance_us(1_100_000)?;
    assert!(
        bench.frames.last() == Some(&wifi_broker_frame(up, ClientPhase::Connecting)?),
        "the page names a client that connects again"
    );
    Ok(())
}

#[test]
fn the_console_reports_where_the_broker_client_stands() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.credentials.put(&open_record()));
    bench.type_line("broker status")?;
    bench.type_line(&typed_broker())?;
    bench.type_line("broker status")?;
    bench.broker(false)?;
    bench.type_line("broker status")?;
    assert_eq!(
        bench.console,
        [
            Reply::BrokerStatus(ClientPhase::Unset),
            Reply::BrokerKept(broker::Lengths {
                host: 11,
                port: 1884,
                user: Some(4),
                password: Some(14),
            }),
            Reply::BrokerStatus(ClientPhase::Connected),
            Reply::BrokerStatus(ClientPhase::Connecting),
        ],
        "a keep on the console starts the client at once on an up link"
    );
    Ok(())
}

/// The lengths of the protected test credentials: the octets of the name and the characters of the passphrase.
const PROTECTED_LENGTHS: Lengths = Lengths {
    ssid: 13,
    passphrase: Some(18),
};

/// The steps that the Wi-Fi radio took, without their times.
fn wifi_steps(bench: &Bench<'_>) -> Vec<WifiStep> {
    bench.wifi.iter().map(|(_, step)| *step).collect()
}

/// The times of the joins that the Wi-Fi radio took, in microseconds after the first one.
fn join_times(bench: &Bench<'_>) -> Vec<u64> {
    let joins: Vec<u64> = bench
        .wifi
        .iter()
        .filter(|(_, step)| matches!(step, WifiStep::Join(_)))
        .map(|(at, _)| *at)
        .collect();
    let first = joins.first().copied().unwrap_or_default();
    joins.iter().map(|at| at - first).collect()
}

/// Opens the Wi-Fi page from the layer view of the built-in profile through the wireless list.
fn open_wifi_page(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Wireless)?;
    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    bench.press(Key::Boot)
}

/// The frame of the Wi-Fi sheet without a broker as the panel takes it.
fn wifi_frame(reading: WifiReading) -> io::Result<Vec<u8>> {
    wifi_broker_frame(reading, ClientPhase::Unset)
}

/// The frame of the Wi-Fi sheet with the phase of the broker client as the panel takes it.
fn wifi_broker_frame(reading: WifiReading, broker: ClientPhase) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    WifiSheet { reading, broker }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

#[test]
fn kept_credentials_join_their_network_at_the_start_and_the_wifi_page_shows_the_link()
-> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig
        .credentials
        .put(&protected_record()));
    assert_eq!(wifi_steps(&bench), [WifiStep::Join(PROTECTED_LENGTHS)]);
    assert!(rig.network.joined(), "the radio holds the link");
    assert_eq!(
        bench.times.len(),
        1,
        "a joined link asks the network for the time at once"
    );
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_wifi_page(&mut bench)?;
    bench.advance_us(1_100_000)?;
    assert!(
        bench.frames.last()
            == Some(&wifi_frame(WifiReading {
                station: Station::Up { failures: 0 },
                time: TimeSync::Failed,
            })?),
        "the page shows the joined link and a network without a time server"
    );
    assert_eq!(
        wifi_steps(&bench),
        [WifiStep::Join(PROTECTED_LENGTHS)],
        "a joined link joins no more"
    );
    Ok(())
}

#[test]
fn a_board_with_wifi_alone_shows_the_wireless_row_and_opens_wifi_from_a_list_of_one_row()
-> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.radio.remove());
    let wifi_alone = Radios {
        bluetooth: false,
        wifi: true,
    };
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    // The row Wi-Fi waits for kept credentials.
    bench.host(Incoming::Arrive)?;
    let protected = protected_record();
    bench.host_sends(&credentials_message(&protected))?;
    bench.host(Incoming::Leave)?;
    open_row(&mut bench, SystemRow::Wireless)?;
    assert!(
        bench.frames.last() == Some(&system_frame_on(&DESK, wifi_alone, SystemRow::Wireless)?),
        "a board with Wi-Fi alone shows the wireless row"
    );
    bench.press(Key::Boot)?;
    let listed = wireless_frame(wifi_alone, WirelessRow::Wifi)?;
    assert!(
        bench.frames.last() == Some(&listed),
        "the wireless list holds the row Wi-Fi alone and highlights it"
    );
    assert!(listed != wireless_frame(Radios::BOTH, WirelessRow::Wifi)?);
    bench.detent(Turn::Counterclockwise)?;
    bench.advance_us(200_000)?;
    assert!(
        bench.frames.last() == Some(&listed),
        "a step finds no row above it"
    );
    bench.press(Key::Boot)?;
    assert!(
        bench.frames.last() == Some(&wifi_frame(bench.wifi())?),
        "the row opens the sheet Wi-Fi"
    );
    bench.press(Key::Power)?;
    assert!(
        bench.frames.last() == Some(&listed),
        "the PWR key returns to the row Wi-Fi"
    );
    Ok(())
}

#[test]
fn a_board_with_neither_radio_part_hides_the_wireless_row() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| {
        rig.radio.remove();
        rig.network.remove_radio();
    });
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let rows = SystemRows::of(&DESK, Radios::NONE, bench.report_host());
    bench.press(Key::Power)?;
    for _ in 0..rows.as_slice().len() {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    assert!(
        bench.frames.last() == Some(&system_frame_on(&DESK, Radios::NONE, SystemRow::Device)?),
        "the system list ends at the device row"
    );
    assert_eq!(rows.position(SystemRow::Wireless), None);
    Ok(())
}

#[test]
fn a_store_without_credentials_joins_no_network() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(600_000_000)?;
    assert_eq!(wifi_steps(&bench), []);
    assert!(bench.times.is_empty(), "no link asks for the time");
    assert!(!rig.network.joined());
    Ok(())
}

/// The line that the console cases type to join a network, and the lengths of its name and passphrase.
const TYPED_JOIN: &str = "wifi join console-net\tcorrect horse battery";
const TYPED_LENGTHS: Lengths = Lengths {
    ssid: 11,
    passphrase: Some(21),
};

#[test]
fn a_console_join_keeps_the_credentials_and_the_network_task_joins_them() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.type_line(TYPED_JOIN)?;
    assert_eq!(bench.console, [Reply::Kept(TYPED_LENGTHS)]);
    assert!(
        rig.credentials.record().is_some(),
        "the store keeps the typed record"
    );
    assert_eq!(
        wifi_steps(&bench),
        [WifiStep::Join(TYPED_LENGTHS)],
        "the network task joins the typed network"
    );
    Ok(())
}

#[test]
fn a_console_forget_leaves_the_network_and_empties_the_store() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig
        .credentials
        .put(&protected_record()));
    bench.type_line("wifi forget")?;
    assert_eq!(bench.console, [Reply::Forgotten]);
    assert_eq!(rig.credentials.record(), None);
    assert_eq!(
        wifi_steps(&bench),
        [WifiStep::Join(PROTECTED_LENGTHS), WifiStep::Leave]
    );
    Ok(())
}

#[test]
fn the_console_reports_the_link_and_the_counters_of_the_host_link() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig
        .credentials
        .put(&protected_record()));
    bench.type_line("wifi status")?;
    bench.type_line("info")?;
    let reading = WifiReading {
        station: Station::Up { failures: 1 },
        time: TimeSync::Failed,
    };
    assert_eq!(
        bench.console,
        [
            Reply::Status(reading),
            Reply::Info {
                version: env!("CARGO_PKG_VERSION"),
                slot: 0,
                link: LinkCounters::START,
                wifi: reading,
            },
        ],
        "a joined link of a network without a time server failed its first synchronization"
    );
    Ok(())
}

#[test]
fn the_console_refuses_a_line_that_no_command_takes_and_replies_to_no_empty_line() -> io::Result<()>
{
    bench!(rig, bench, DESK);
    bench.type_line("wifi join console-net\tshort")?;
    bench.type_line("reboot")?;
    bench.type_line(&"x".repeat(LINE_CAPACITY + 1))?;
    bench.type_bytes(b"wifi status\x07\n")?;
    bench.type_line("")?;
    assert_eq!(
        bench.console,
        [
            Reply::Refused(CommandFault::Passphrase(PassphraseFault::Short)),
            Reply::Refused(CommandFault::Unknown),
            Reply::Dropped(LineFault::TooLong),
            Reply::Dropped(LineFault::Control),
        ]
    );
    assert_eq!(rig.credentials.record(), None);
    assert_eq!(wifi_steps(&bench), [], "a refused line joins nothing");
    Ok(())
}

#[test]
fn a_store_that_refuses_a_console_keep_or_forget_replies_with_its_refusal() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.credentials.break_writes(true));
    bench.type_line(TYPED_JOIN)?;
    bench.type_line("wifi forget")?;
    assert_eq!(bench.console, [Reply::StoreRefused, Reply::StoreRefused]);
    assert_eq!(wifi_steps(&bench), [], "a refused keep joins nothing");
    Ok(())
}

/// The line that the console cases type to keep the test broker with its user and password.
fn typed_broker() -> String {
    format!("broker broker.home:1884\tknob\t{BROKER_PASSWORD}")
}

#[test]
fn a_console_broker_keeps_the_broker_and_replies_with_its_lengths() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.type_line(&typed_broker())?;
    assert_eq!(
        bench.console,
        [Reply::BrokerKept(broker::Lengths {
            host: 11,
            port: 1884,
            user: Some(4),
            password: Some(14),
        })]
    );
    assert_eq!(
        rig.brokers.record(),
        Some(broker_record(Some("knob"))),
        "the store keeps the record of the typed broker"
    );
    assert_eq!(rig.credentials.record(), None);
    Ok(())
}

#[test]
fn a_console_broker_forget_empties_the_broker_store() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig
        .brokers
        .put(&broker_record(Some("knob"))));
    bench.type_line("broker forget")?;
    assert_eq!(bench.console, [Reply::BrokerForgotten]);
    assert_eq!(rig.brokers.record(), None);
    Ok(())
}

#[test]
fn a_broker_store_that_refuses_a_console_keep_or_forget_replies_with_its_refusal() -> io::Result<()>
{
    bench!(rig, bench, DESK, |rig| rig.brokers.break_writes(true));
    bench.type_line(&typed_broker())?;
    bench.type_line("broker forget")?;
    assert_eq!(
        bench.console,
        [Reply::BrokerStoreRefused, Reply::BrokerStoreRefused]
    );
    assert_eq!(rig.brokers.record(), None);
    Ok(())
}

#[test]
fn a_failed_join_joins_again_after_a_wait_that_doubles_with_each_failure() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.credentials.put(&open_record());
        rig.network.set_reachable(false);
    });
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_wifi_page(&mut bench)?;
    bench.advance_us(2_000_000)?;
    assert_eq!(join_times(&bench), [0, 2_000_000]);
    assert!(
        bench.frames.last()
            == Some(&wifi_frame(WifiReading {
                station: Station::Waiting { failures: 2 },
                time: TimeSync::Unsynced,
            })?),
        "the page counts the failed joins in a row"
    );
    bench.advance_us(10_000_000)?;
    assert_eq!(
        join_times(&bench),
        [0, 2_000_000, 6_000_000],
        "the third join waits four seconds"
    );
    bench.network(true)?;
    bench.advance_us(8_000_000)?;
    assert_eq!(join_times(&bench), [0, 2_000_000, 6_000_000, 14_000_000]);
    assert!(rig.network.joined(), "the fourth join finds the network");
    assert_eq!(
        wifi_steps(&bench).last(),
        Some(&WifiStep::Join(Lengths {
            ssid: 13,
            passphrase: None
        }))
    );
    bench.advance_us(600_000_000)?;
    assert_eq!(join_times(&bench).len(), 4, "a joined link joins no more");
    Ok(())
}

#[test]
fn a_lost_link_joins_again_at_once_and_waits_after_a_failure() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig
        .credentials
        .put(&protected_record()));
    bench.advance_us(1_000_000)?;
    let lost_at = bench.now_us();
    bench.network(false)?;
    assert!(!rig.network.joined());
    let joins: Vec<u64> = bench.wifi.iter().map(|(at, _)| *at).collect();
    assert_eq!(
        joins.last(),
        Some(&lost_at),
        "the loss joins again in the same poll"
    );
    assert_eq!(joins.len(), 2);
    bench.network(true)?;
    bench.advance_us(1_900_000)?;
    assert_eq!(bench.wifi.len(), 2, "the failed join waits two seconds");
    bench.advance_us(100_000)?;
    assert_eq!(bench.wifi.len(), 3);
    assert!(rig.network.joined());
    assert_eq!(
        bench.times.len(),
        2,
        "each joined link asks for the time at once"
    );
    Ok(())
}

#[test]
fn a_forget_leaves_the_network_and_joins_no_other() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig
        .credentials
        .put(&protected_record()));
    assert!(rig.network.joined());
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Forget)?;
    assert_eq!(bench.host_heard(), [payload(&Message::Forgotten)]);
    assert_eq!(
        wifi_steps(&bench),
        [WifiStep::Join(PROTECTED_LENGTHS), WifiStep::Leave]
    );
    assert!(!rig.network.joined());
    bench.advance_us(600_000_000)?;
    assert_eq!(
        wifi_steps(&bench).len(),
        2,
        "no credentials join no network"
    );
    bench.host_sends(&credentials_message(&open_record()))?;
    assert_eq!(
        wifi_steps(&bench).last(),
        Some(&WifiStep::Join(Lengths {
            ssid: 13,
            passphrase: None
        })),
        "credentials that a host keeps join their network at once"
    );
    assert!(rig.network.joined());
    Ok(())
}

#[test]
fn a_joined_link_hands_the_network_time_to_the_clock_with_the_kept_offset() -> io::Result<()> {
    assert_eq!(write(KEPT), Ok(KEPT_BYTES));
    bench!(rig, bench, DESK, |rig| {
        rig.calendar.keep(&KEPT_BYTES);
        rig.credentials.put(&protected_record());
        rig.network.serve_time(KEPT.seconds + 3_600);
    });
    assert_eq!(
        bench
            .times
            .iter()
            .map(|(_, seconds)| *seconds)
            .collect::<Vec<_>>(),
        [Some(KEPT.seconds + 3_600)]
    );
    bench.advance_us(100_000)?;
    let kept = pcf85063::read(&rig.calendar.registers())
        .map_err(|fault| io::Error::other(format!("{fault:?}")))?;
    assert_eq!(
        (kept.seconds, kept.offset_minutes),
        (KEPT.seconds + 3_600, KEPT.offset_minutes),
        "the real-time clock keeps the network time with the offset that it held"
    );
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_clock(&mut bench)?;
    let mut shown = false;
    for second in 0..60 {
        let at = tool_frame(Readout::Clock(Some(TimeOfDay {
            hour: 22,
            minute: 34,
            second,
        })))?;
        shown |= bench.frames.last() == Some(&at);
    }
    assert!(
        shown,
        "the clock shows the network time an hour after the kept one"
    );
    Ok(())
}

/// The seconds since the Unix epoch that the time server of the synchronization cases gives at the start of the bench clock.
const SERVED: u64 = 1_794_832_496;

/// Each ask for the clock in microseconds after the first one, with the seconds that its answer gave.
fn asks(bench: &Bench<'_>) -> Vec<(u64, Option<u64>)> {
    let first = bench.times.first().map_or(0, |(at, _)| *at);
    bench
        .times
        .iter()
        .map(|(at, seconds)| (at - first, *seconds))
        .collect()
}

#[test]
fn a_failed_synchronization_asks_for_the_clock_again_after_two_seconds() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig
        .credentials
        .put(&protected_record()));
    assert_eq!(
        asks(&bench),
        [(0, None)],
        "the network holds no time server, so the ask of the join fails"
    );
    bench.advance_us(FIRST_WAIT_US - 500)?;
    assert_eq!(bench.times.len(), 1, "the failed ask waits two seconds");
    bench.advance_us(500)?;
    assert_eq!(
        asks(&bench),
        [(0, None), (FIRST_WAIT_US, None)],
        "the end of the wait asks again"
    );
    rig.network.serve_time(SERVED);
    bench.advance_us(2 * FIRST_WAIT_US)?;
    assert_eq!(
        asks(&bench),
        [
            (0, None),
            (FIRST_WAIT_US, None),
            (3 * FIRST_WAIT_US, Some(SERVED + 6))
        ],
        "the second failure waits four seconds, and the next ask finds the time server"
    );
    assert_eq!(
        wifi_steps(&bench),
        [WifiStep::Join(PROTECTED_LENGTHS)],
        "no failed ask moved the link"
    );
    open_wifi_page(&mut bench)?;
    bench.advance_us(1_100_000)?;
    assert!(
        bench.frames.last()
            == Some(&wifi_frame(WifiReading {
                station: Station::Up { failures: 0 },
                time: TimeSync::Synced,
            })?),
        "the page states the answer of the last ask"
    );
    Ok(())
}

#[test]
fn a_link_that_stays_up_synchronizes_the_clock_again_after_an_hour() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.credentials.put(&protected_record());
        rig.network.serve_time(SERVED);
    });
    assert_eq!(asks(&bench), [(0, Some(SERVED))]);
    bench.advance_us(SYNCHRONIZED_WAIT_US - 500)?;
    assert_eq!(bench.times.len(), 1, "a synchronized clock waits an hour");
    bench.advance_us(500)?;
    assert_eq!(
        asks(&bench),
        [
            (0, Some(SERVED)),
            (SYNCHRONIZED_WAIT_US, Some(SERVED + 3_600))
        ],
        "the link asks again after an hour"
    );
    assert_eq!(
        wifi_steps(&bench),
        [WifiStep::Join(PROTECTED_LENGTHS)],
        "the link stayed up for the hour"
    );
    bench.advance_us(100_000)?;
    let kept = pcf85063::read(&rig.calendar.registers())
        .map_err(|fault| io::Error::other(format!("{fault:?}")))?;
    assert_eq!(
        kept.seconds,
        SERVED + 3_600,
        "the real-time clock keeps the time of the second answer"
    );
    Ok(())
}

/// The offset of `min_chip_rev_full` in the image header of `esp_app_format.h`.
const LOWEST_AT: usize = 15;
/// The offset of `max_chip_rev_full` in the same header.
const HIGHEST_AT: usize = 17;

/// An app image of `length` bytes whose first bytes pass the update check for the chip revisions from 300 to 399.
///
/// The texts of its descriptor are empty, and the bytes after the checked ones count up, so a cut or a shifted image differs.
fn app_image(length: usize) -> Vec<u8> {
    let mut image: Vec<u8> = (0..length).map(|index| index.to_le_bytes()[0]).collect();
    image[..update::PREFIX_BYTES].fill(0);
    image[0] = update::IMAGE_MAGIC;
    image[update::SEGMENT_COUNT_AT] = 1;
    image[update::CHIP_AT..update::CHIP_AT + 2].copy_from_slice(&update::ESP32P4.to_le_bytes());
    image[LOWEST_AT..LOWEST_AT + 2].copy_from_slice(&300_u16.to_le_bytes());
    image[HIGHEST_AT..HIGHEST_AT + 2].copy_from_slice(&399_u16.to_le_bytes());
    let length_at = update::HEADER_BYTES + update::SEGMENT_LENGTH_AT;
    let descriptor = u32::try_from(update::DESCRIPTOR_BYTES).unwrap_or(u32::MAX);
    image[length_at..length_at + 4].copy_from_slice(&descriptor.to_le_bytes());
    let magic_at = update::HEADER_BYTES + update::SEGMENT_HEADER_BYTES;
    image[magic_at..magic_at + 4].copy_from_slice(&update::DESCRIPTOR_MAGIC.to_le_bytes());
    image
}

/// The chunk message that carries the bytes from an offset.
fn chunk_at(offset: usize, bytes: &[u8]) -> Message<'_> {
    Message::Chunk {
        offset: u32::try_from(offset).unwrap_or(u32::MAX),
        bytes: ImageChunk::new(bytes)
            .unwrap_or_else(|| unreachable!("test chunks fit one message")),
    }
}

/// Sends the image from an offset on in chunks of the longest length.
fn send_from(bench: &mut Bench<'_>, image: &[u8], from: usize) -> io::Result<()> {
    for (index, bytes) in image[from..].chunks(CHUNK_LIMIT).enumerate() {
        bench.host_sends(&chunk_at(from + index * CHUNK_LIMIT, bytes))?;
    }
    Ok(())
}

fn taken(end: usize) -> Vec<u8> {
    payload(&Message::Taken {
        end: u32::try_from(end).unwrap_or(u32::MAX),
    })
}

fn opened() -> Vec<u8> {
    payload(&Message::Opened)
}

fn updated() -> Vec<u8> {
    payload(&Message::Updated)
}

/// The length of the bytes of the update slot, which a failed assertion prints in place of the bytes.
fn length_of(bytes: Option<Vec<u8>>) -> Option<usize> {
    bytes.map(|bytes| bytes.len())
}

#[test]
fn an_image_from_the_host_reaches_the_update_slot_and_the_device_starts_it() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let image = app_image(5000);
    bench.host_sends(&Message::Update { length: 5000 })?;
    assert_eq!(
        length_of(rig.update.written()),
        Some(0),
        "the slot opens before the first chunk"
    );
    send_from(&mut bench, &image, 0)?;
    bench.host_sends(&Message::Finish)?;
    assert_eq!(
        bench.host_heard(),
        [opened(), taken(2045), taken(4090), taken(5000), updated()]
    );
    assert!(rig.update.image() == Some(image), "another image");
    assert_eq!(
        length_of(rig.update.written()),
        None,
        "the finished update closed"
    );
    assert_eq!(rig.update.boots(), 1);
    assert!(
        !bench.restarted(),
        "the fake starts no image, so the run goes on"
    );
    Ok(())
}

#[test]
fn a_header_that_the_update_check_refuses_for_the_chip_revision_writes_nothing() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig
        .update
        .set_revision(Revision::new(400)));
    bench.host(Incoming::Arrive)?;
    let image = app_image(600);
    bench.host_sends(&Message::Update { length: 600 })?;
    bench.host_sends(&chunk_at(0, &image))?;
    rig.update.set_revision(Revision::new(399));
    let mut foreign = image.clone();
    foreign[update::CHIP_AT] = 0x05;
    bench.host_sends(&chunk_at(0, &foreign))?;
    bench.host_sends(&chunk_at(0, &image[..update::PREFIX_BYTES - 1]))?;
    assert_eq!(
        bench.host_heard(),
        [
            opened(),
            refused(Kind::Chunk, Refusal::Image),
            refused(Kind::Chunk, Refusal::Image),
            refused(Kind::Chunk, Refusal::Image),
        ]
    );
    assert_eq!(
        length_of(rig.update.written()),
        Some(0),
        "a refused header writes nothing and leaves the update open"
    );
    bench.host_sends(&chunk_at(0, &image))?;
    bench.host_sends(&Message::Finish)?;
    assert_eq!(
        bench.host_heard().get(4..),
        Some(&[taken(600), updated()][..])
    );
    assert!(rig.update.image() == Some(image), "another image");
    Ok(())
}

#[test]
fn a_chunk_out_of_order_is_refused_and_changes_nothing() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let image = app_image(5000);
    bench.host_sends(&Message::Update { length: 5000 })?;
    bench.host_sends(&chunk_at(0, &image[..CHUNK_LIMIT]))?;
    let misplaced = [0, CHUNK_LIMIT - 1, CHUNK_LIMIT + 1, 2 * CHUNK_LIMIT];
    for offset in misplaced {
        bench.host_sends(&chunk_at(offset, &image[offset..offset + 100]))?;
    }
    assert!(
        rig.update.written().as_deref() == Some(&image[..CHUNK_LIMIT]),
        "a refused chunk changed the written bytes"
    );
    send_from(&mut bench, &image, CHUNK_LIMIT)?;
    bench.host_sends(&Message::Finish)?;
    let order = refused(Kind::Chunk, Refusal::Order);
    assert_eq!(
        bench.host_heard(),
        [
            opened(),
            taken(2045),
            order.clone(),
            order.clone(),
            order.clone(),
            order,
            taken(4090),
            taken(5000),
            updated()
        ]
    );
    assert!(rig.update.image() == Some(image), "another image");
    Ok(())
}

#[test]
fn a_chunk_past_the_opened_length_is_refused_and_changes_nothing() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let longer = app_image(2 * CHUNK_LIMIT);
    let image = app_image(3000);
    bench.host_sends(&Message::Update { length: 3000 })?;
    bench.host_sends(&chunk_at(0, &longer[..CHUNK_LIMIT]))?;
    bench.host_sends(&chunk_at(CHUNK_LIMIT, &longer[CHUNK_LIMIT..]))?;
    bench.host_sends(&chunk_at(CHUNK_LIMIT, &longer[CHUNK_LIMIT..3001]))?;
    assert!(
        rig.update.written().as_deref() == Some(&image[..CHUNK_LIMIT]),
        "a refused chunk changed the written bytes"
    );
    send_from(&mut bench, &image, CHUNK_LIMIT)?;
    bench.host_sends(&Message::Finish)?;
    let length = refused(Kind::Chunk, Refusal::Length);
    assert_eq!(
        bench.host_heard(),
        [
            opened(),
            taken(2045),
            length.clone(),
            length,
            taken(3000),
            updated()
        ]
    );
    assert!(rig.update.image() == Some(image), "another image");
    Ok(())
}

#[test]
fn a_short_image_at_finish_is_refused_and_the_update_stays_open() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let image = app_image(3000);
    bench.host_sends(&Message::Update { length: 3000 })?;
    bench.host_sends(&Message::Finish)?;
    bench.host_sends(&chunk_at(0, &image[..CHUNK_LIMIT]))?;
    bench.host_sends(&Message::Finish)?;
    assert_eq!(
        (length_of(rig.update.image()), rig.update.boots()),
        (None, 0)
    );
    send_from(&mut bench, &image, CHUNK_LIMIT)?;
    bench.host_sends(&Message::Finish)?;
    let short = refused(Kind::Finish, Refusal::Length);
    assert_eq!(
        bench.host_heard(),
        [
            opened(),
            short.clone(),
            taken(2045),
            short,
            taken(3000),
            updated()
        ]
    );
    assert!(rig.update.image() == Some(image), "another image");
    assert_eq!(rig.update.boots(), 1);
    Ok(())
}

#[test]
fn a_departure_abandons_the_open_update_and_a_later_chunk_finds_none() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let image = app_image(3000);
    bench.host_sends(&Message::Update { length: 3000 })?;
    bench.host_sends(&chunk_at(0, &image[..CHUNK_LIMIT]))?;
    bench.host(Incoming::Leave)?;
    assert_eq!(
        length_of(rig.update.written()),
        None,
        "the departure abandoned the update"
    );
    bench.host(Incoming::Arrive)?;
    send_from(&mut bench, &image, CHUNK_LIMIT)?;
    bench.host_sends(&Message::Finish)?;
    assert_eq!(
        bench.host_heard(),
        [
            opened(),
            taken(2045),
            refused(Kind::Chunk, Refusal::Closed),
            refused(Kind::Finish, Refusal::Closed)
        ]
    );
    assert_eq!(
        (length_of(rig.update.image()), rig.update.boots()),
        (None, 0)
    );
    Ok(())
}

#[test]
fn a_new_update_abandons_the_open_one_and_starts_again_at_offset_zero() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let first = app_image(3000);
    let second = app_image(600);
    bench.host_sends(&Message::Update { length: 3000 })?;
    bench.host_sends(&chunk_at(0, &first[..CHUNK_LIMIT]))?;
    bench.host_sends(&Message::Update { length: 600 })?;
    assert_eq!(
        length_of(rig.update.written()),
        Some(0),
        "the new update starts empty"
    );
    bench.host_sends(&chunk_at(CHUNK_LIMIT, &first[CHUNK_LIMIT..]))?;
    bench.host_sends(&chunk_at(0, &second))?;
    bench.host_sends(&Message::Finish)?;
    assert_eq!(
        bench.host_heard(),
        [
            opened(),
            taken(2045),
            opened(),
            refused(Kind::Chunk, Refusal::Order),
            taken(600),
            updated()
        ]
    );
    assert!(rig.update.image() == Some(second), "another image");
    Ok(())
}

#[test]
fn a_length_without_the_checked_bytes_or_a_failing_slot_is_refused() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.host(Incoming::Arrive)?;
    let image = app_image(600);
    let checked = u32::try_from(update::PREFIX_BYTES).unwrap_or(u32::MAX);
    bench.host_sends(&Message::Update {
        length: checked - 1,
    })?;
    rig.update.break_writes(true);
    bench.host_sends(&Message::Update { length: 600 })?;
    rig.update.break_writes(false);
    bench.host_sends(&Message::Update { length: 600 })?;
    rig.update.break_writes(true);
    bench.host_sends(&chunk_at(0, &image))?;
    rig.update.break_writes(false);
    bench.host_sends(&chunk_at(0, &image))?;
    bench.host_sends(&Message::Update { length: 600 })?;
    bench.host_sends(&chunk_at(0, &image))?;
    rig.update.break_writes(true);
    bench.host_sends(&Message::Finish)?;
    rig.update.break_writes(false);
    bench.host_sends(&Message::Finish)?;
    assert_eq!(
        bench.host_heard(),
        [
            refused(Kind::Update, Refusal::Length),
            refused(Kind::Update, Refusal::Store),
            opened(),
            refused(Kind::Chunk, Refusal::Store),
            refused(Kind::Chunk, Refusal::Closed),
            opened(),
            taken(600),
            refused(Kind::Finish, Refusal::Store),
            refused(Kind::Finish, Refusal::Closed)
        ]
    );
    assert_eq!(
        (
            length_of(rig.update.image()),
            length_of(rig.update.written()),
            rig.update.boots()
        ),
        (None, None, 0),
        "each refusal of the slot abandoned its update"
    );
    Ok(())
}

#[test]
fn a_host_action_reaches_the_host_and_never_a_later_one() -> io::Result<()> {
    bench!(rig, bench, hosting());
    bench.link(true)?;
    bench.advance_us(CONTROLLER_START_US)?;
    bench.host(Incoming::Arrive)?;
    bench.rest(CENTER, 60_000)?;
    bench.lift()?;
    let asked = payload(&Message::Action { id: 7 });
    assert_eq!(bench.host_heard(), std::slice::from_ref(&asked));
    bench.host(Incoming::Leave)?;
    bench.rest(CENTER, 60_000)?;
    bench.lift()?;
    bench.detent(Turn::Clockwise)?;
    bench.host(Incoming::Arrive)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.host_heard(), [asked]);
    Ok(())
}

#[test]
fn a_burst_of_host_actions_without_a_host_holds_no_report() -> io::Result<()> {
    bench!(rig, bench, hosting());
    bench.link(true)?;
    for _ in 0..12 {
        bench.detent(Turn::Clockwise)?;
    }
    bench.detent(Turn::Counterclockwise)?;
    assert_eq!(
        bench.sent,
        all(&[&RELEASES, &stroke(ConsumerUsage::VOLUME_DECREMENT)])
    );
    Ok(())
}

#[test]
fn a_frame_cut_by_a_departure_leaves_no_trace_in_the_next_frame() -> io::Result<()> {
    bench!(rig, bench, DESK);
    let hello = framed(&Message::Hello);
    bench.host(Incoming::Arrive)?;
    bench.host(Incoming::Bytes(hello.get(..2).unwrap_or_default().to_vec()))?;
    bench.host(Incoming::Leave)?;
    bench.host(Incoming::Arrive)?;
    bench.host(Incoming::Bytes(hello))?;
    assert_eq!(
        bench.host_heard(),
        [welcome(0, [true, false, false, false])]
    );
    Ok(())
}

/// The frame of one layer with the level that it shows.
fn level_frame(profile: &Profile, layer: u8, level: Option<Level>) -> io::Result<Vec<u8>> {
    let shown = profile
        .layer(layer)
        .ok_or_else(|| io::Error::other("the profile lacks the layer"))?;
    let name = shown.name();
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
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
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

fn volume(percent: u8, muted: bool) -> Message<'static> {
    Message::Volume {
        level: HostLevel::new(percent).unwrap_or(HostLevel::SILENT),
        muted,
    }
}

#[test]
fn a_host_volume_shows_on_the_volume_layer_and_a_silenced_output_shows_zero() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&volume(40, false))?;
    let forty = level_frame(&DESK, DESK.home(), Some(Level::percent(40)))?;
    assert!(
        bench.frames.last() == Some(&forty),
        "the volume of the host"
    );
    bench.host_sends(&volume(40, true))?;
    let silent = level_frame(&DESK, DESK.home(), Some(Level::percent(0)))?;
    assert!(bench.frames.last() == Some(&silent), "a silenced output");
    assert_eq!(bench.host_heard(), NOTHING, "a volume has no reply");
    Ok(())
}

#[test]
fn a_host_volume_shows_no_level_on_another_layer() -> io::Result<()> {
    bench!(rig, bench, second());
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&volume(40, false))?;
    let plain = level_frame(&second(), 0, None)?;
    assert!(
        bench.frames.last() == Some(&plain),
        "the layer shows no level"
    );
    Ok(())
}

#[test]
fn a_greeting_in_the_read_of_a_selection_names_the_selected_slot() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.profiles.put(1, &second()));
    bench.host(Incoming::Arrive)?;
    let both = [
        framed(&Message::Select { slot: slot(1) }),
        framed(&Message::Hello),
    ]
    .concat();
    bench.host(Incoming::Bytes(both))?;
    assert_eq!(bench.host_heard(), [welcome(1, [true, true, false, false])]);
    Ok(())
}

/// The frame of one tool as the panel takes it.
fn tool_frame(readout: Readout) -> io::Result<Vec<u8>> {
    tool_frame_at(readout, Shift::MIDDLE)
}

/// The frame of the view of one tool as the panel takes it at an offset.
fn tool_frame_at(readout: Readout, shift: Shift) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    ToolView { readout }.draw(&mut canvas);
    Ok(canvas
        .turned_pixels(Rotation::Upright, shift)
        .flat_map(u16::to_le_bytes)
        .collect())
}

#[test]
fn a_countdown_that_ends_plays_the_signal_whatever_the_vibration_setting() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&DIM_AND_STILL));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_row(&mut bench, SystemRow::Tools)?;
    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    // The timers row opens the timers list with the countdown highlighted.
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)?;
    for _ in 0..4 {
        bench.detent(Turn::Counterclockwise)?;
    }
    bench.press(Key::Boot)?;
    for _ in 0..4 {
        bench.press(Key::Power)?;
    }
    assert_eq!(
        bench.motor,
        [(0, Drive::Coast)],
        "the setting turns the ticks off"
    );
    bench.advance_us(61_000_000)?;
    assert_eq!(pulses(&bench.motor)?, [(200_000, 30_000); 3]);
    let starts: Vec<u64> = bench
        .motor
        .iter()
        .filter(|(_, drive)| *drive == Drive::Spin)
        .map(|(at, _)| *at)
        .collect();
    let apart: Vec<u64> = starts.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert_eq!(
        apart,
        [400_000, 400_000],
        "each pulse rests before the next"
    );
    let ended = tool_frame_at(
        Readout::Countdown {
            left_s: 0,
            set_s: 60,
            running: false,
            done: true,
        },
        Shift::PATH[1],
    )?;
    assert!(
        bench.frames.last() == Some(&ended),
        "the end takes the view at the offset of its minute"
    );
    Ok(())
}

#[test]
fn a_host_time_sets_the_clock_that_the_panel_shows() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_row(&mut bench, SystemRow::Tools)?;
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)?;
    assert!(
        bench.frames.last() == Some(&tool_frame(Readout::Clock(None))?),
        "the clock waits for a time"
    );
    bench.host(Incoming::Arrive)?;
    let offset = Offset::new(540).ok_or_else(|| io::Error::other("the offset is in range"))?;
    bench.host_sends(&Message::Time {
        seconds: 1_794_832_496,
        offset,
    })?;
    let shown = tool_frame(Readout::Clock(Some(TimeOfDay {
        hour: 21,
        minute: 34,
        second: 56,
    })))?;
    assert!(bench.frames.last() == Some(&shown), "the time of the host");
    assert_eq!(bench.host_heard(), NOTHING, "a time has no reply");
    Ok(())
}

/// The commands of the brightness, of the pixel switch, and of the sleep among the steps of the panel.
fn light_steps(steps: &[PanelStep]) -> Vec<PanelStep> {
    let light = [
        BRIGHTNESS,
        DISPLAY_ON.opcode(),
        DISPLAY_OFF.opcode(),
        SLEEP_IN.opcode(),
        SLEEP_OUT.opcode(),
    ];
    steps
        .iter()
        .filter(|step| matches!(step, PanelStep::Write(opcode, _) if light.contains(opcode)))
        .cloned()
        .collect()
}

/// The brightness command of a light under the default settings.
fn light_level(light: Light) -> io::Result<PanelStep> {
    let level = light
        .brightness(Settings::DEFAULT)
        .and_then(|percent| Brightness::percent(percent.value()))
        .ok_or_else(|| io::Error::other("the light has no brightness"))?;
    Ok(PanelStep::Write(BRIGHTNESS, Vec::from([level.level()])))
}

#[test]
fn a_quiet_panel_dims_turns_off_and_a_detent_wakes_it_without_a_report() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let started = bench.panel.len();
    let sent = bench.sent.len();
    bench.advance_us(120_000_000)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    let after = bench.panel.get(started..).unwrap_or_default();
    assert_eq!(light_steps(after), dark_and_lit()?);
    assert_eq!(bench.sent.len(), sent, "the waking detent sends no report");
    assert_eq!(
        bench.motor,
        [(0, Drive::Coast)],
        "the waking detent ticks nothing"
    );
    Ok(())
}

/// 2026-11-16 12:34:56 in universal time with the offset of Japan, which the clock tool shows as 21:34.
const KEPT: Kept = Kept {
    seconds: 1_794_832_496,
    offset_minutes: 540,
};

/// Opens the clock tool from the layer view of the built-in profile.
fn open_clock(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Tools)?;
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)
}

/// Whether a frame shows the clock tool at 21:34 with any second.
fn shows_twenty_one_thirty_four(frame: Option<&Vec<u8>>) -> io::Result<bool> {
    for second in 0..60 {
        let at = tool_frame(Readout::Clock(Some(TimeOfDay {
            hour: 21,
            minute: 34,
            second,
        })))?;
        if frame == Some(&at) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The write of the kept time: the first register, the RAM byte of the offset, and the time of a Monday.
const KEPT_BYTES: [u8; 9] = [0x03, 0xA4, 0x56, 0x34, 0x12, 0x16, 0x01, 0x11, 0x26];

#[test]
fn a_kept_time_sets_the_clock_at_the_start() -> io::Result<()> {
    assert_eq!(write(KEPT), Ok(KEPT_BYTES));
    bench!(_rig, bench, DESK, |rig| rig.calendar.keep(&KEPT_BYTES));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_clock(&mut bench)?;
    assert!(
        shows_twenty_one_thirty_four(bench.frames.last())?,
        "the clock shows the kept time before any host time"
    );
    Ok(())
}

#[test]
fn a_host_time_reaches_the_real_time_clock() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.host(Incoming::Arrive)?;
    let offset = Offset::new(KEPT.offset_minutes)
        .ok_or_else(|| io::Error::other("the offset is in range"))?;
    bench.host_sends(&Message::Time {
        seconds: KEPT.seconds,
        offset,
    })?;
    bench.advance_us(100_000)?;
    assert_eq!(
        rig.calendar.registers()[3..],
        KEPT_BYTES[1..],
        "the RAM byte of the offset and the time of 2026-11-16 12:34:56"
    );
    Ok(())
}

/// The kept time with the flag of a stopped oscillator in the seconds register.
const LOST_BYTES: [u8; 9] = [0x03, 0xA4, 0xD6, 0x34, 0x12, 0x16, 0x01, 0x11, 0x26];

#[test]
fn a_stopped_oscillator_leaves_the_clock_unset() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.calendar.keep(&LOST_BYTES));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_clock(&mut bench)?;
    assert!(
        bench.frames.last() == Some(&tool_frame(Readout::Clock(None))?),
        "a time that the oscillator lost names no time"
    );
    Ok(())
}

#[test]
fn a_dead_real_time_clock_costs_one_read_in_each_run_and_drops_a_write() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.calendar.silence(true);
        rig.controller.silence(true);
    });
    bench.link(true)?;
    bench.advance_us(5_000_000)?;
    assert_eq!(
        rig.calendar.transfers(),
        1,
        "the restarts of a silent controller read the clock again"
    );
    bench.host(Incoming::Arrive)?;
    let offset = Offset::new(KEPT.offset_minutes)
        .ok_or_else(|| io::Error::other("the offset is in range"))?;
    bench.host_sends(&Message::Time {
        seconds: KEPT.seconds,
        offset,
    })?;
    bench.advance_us(3_000_000)?;
    assert_eq!(
        rig.calendar.transfers(),
        2,
        "a refused write of the clock has to leave without a retry"
    );
    Ok(())
}

/// The frame of the battery view as the panel takes it.
fn battery_frame(battery: Battery) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    BatteryView { battery }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// Opens the battery view from the layer view of the built-in profile.
fn open_battery(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Device)?;
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)
}

#[test]
fn a_charging_battery_reaches_the_battery_view() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig
        .power
        .state([PowerManager::CONNECTED, PowerManager::CHARGING], 64));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_battery(&mut bench)?;
    assert!(
        bench.frames.last() == Some(&battery_frame(present(64, Charge::Charging))?),
        "the battery view shows the charging battery at 64 percent"
    );
    Ok(())
}

#[test]
fn a_power_manager_that_falls_silent_shows_that_the_device_read_no_battery() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_battery(&mut bench)?;
    assert!(
        bench.frames.last() == Some(&battery_frame(BENCH_BATTERY)?),
        "the bench starts with a battery at 82 percent that runs the device"
    );
    rig.power.silence(true);
    bench.advance_us(2_100_000)?;
    assert!(
        bench.frames.last() == Some(&battery_frame(Battery::Unread)?),
        "a refused transfer shows that the device read no battery"
    );
    Ok(())
}

#[test]
fn each_kind_of_power_reading_reaches_the_battery_view() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_battery(&mut bench)?;
    let connected = PowerManager::CONNECTED;
    for (identity, status, percent, battery) in [
        (0x00, [connected, 0], 50, Battery::Unread),
        (
            0x47,
            [connected, PowerManager::CHARGER_DONE],
            50,
            present(50, Charge::Charged),
        ),
        (0x47, [connected, 0], 50, present(50, Charge::Idle)),
        (0x47, [connected, 0], 101, Battery::Unread),
        (0x4A, [0, 0], 101, Battery::Absent),
        (
            0x4A,
            [connected, PowerManager::CHARGING],
            100,
            present(100, Charge::Charging),
        ),
    ] {
        rig.power.set_identity(identity);
        rig.power.state(status, percent);
        bench.advance_us(2_100_000)?;
        assert!(
            bench.frames.last() == Some(&battery_frame(battery)?),
            "{identity:#04x} {status:?} {percent} has to show {battery:?}"
        );
    }
    Ok(())
}

/// The transfers of one reading of the power manager, one for each register.
const READING_TRANSFERS: u32 = 4;

#[test]
fn the_bus_task_reads_the_four_registers_every_two_seconds() -> io::Result<()> {
    {
        bench!(rig, bench, DESK);
        bench.advance_us(10_000_000)?;
        assert_eq!(
            rig.power.transfers(),
            5 * READING_TRANSFERS,
            "the readings after the controller start, at 2, 4, 6, and 8 seconds"
        );
    }
    bench!(rig, bench, DESK, |rig| rig.controller.silence(true));
    bench.advance_us(10_000_000)?;
    assert_eq!(
        rig.power.transfers(),
        5 * READING_TRANSFERS,
        "the restarts of a silent controller read the power manager every two seconds"
    );
    Ok(())
}

/// The light commands that a quiet panel takes until it goes dark, and those of its wake.
fn dark_and_lit() -> io::Result<[PanelStep; 6]> {
    Ok([
        light_level(Light::Dim)?,
        PanelStep::Write(DISPLAY_OFF.opcode(), Vec::new()),
        PanelStep::Write(SLEEP_IN.opcode(), Vec::new()),
        PanelStep::Write(SLEEP_OUT.opcode(), Vec::new()),
        light_level(Light::Full)?,
        PanelStep::Write(DISPLAY_ON.opcode(), Vec::new()),
    ])
}

/// Whether the steps of the panel after a mark hold a write of the command.
fn wrote(bench: &Bench<'_>, from: usize, opcode: u8) -> bool {
    bench
        .panel
        .get(from..)
        .unwrap_or_default()
        .iter()
        .any(|step| matches!(step, PanelStep::Write(written, _) if *written == opcode))
}

#[test]
fn a_wake_right_after_the_sleep_waits_out_both_settle_times_of_the_panel() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&TICKING));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let started = bench.panel.len();
    bench.advance_us(119_000_000)?;
    let mut waited_ms = 0;
    while !wrote(&bench, started, SLEEP_IN.opcode()) {
        assert!(waited_ms < 2_000, "the quiet panel goes to sleep");
        bench.advance_us(10_000)?;
        waited_ms += 10;
    }
    let slept = bench.panel.len();
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(60_000)?;
    assert!(
        !wrote(&bench, slept, SLEEP_OUT.opcode()),
        "sleep-out waits 120 ms after sleep-in"
    );
    bench.advance_us(110_000)?;
    assert!(
        wrote(&bench, slept, SLEEP_OUT.opcode()),
        "sleep-out follows the wait"
    );
    assert!(
        !wrote(&bench, slept, DISPLAY_ON.opcode()),
        "the pixels wait 120 ms after sleep-out"
    );
    bench.advance_us(200_000)?;
    assert!(
        wrote(&bench, slept, DISPLAY_ON.opcode()),
        "the pixels turn on after the wait"
    );
    Ok(())
}

#[test]
fn a_tilted_device_wakes_a_dark_panel_without_a_report() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let started = bench.panel.len();
    let sent = bench.sent.len();
    bench.advance_us(120_000_000)?;
    rig.motion.tilt();
    bench.advance_us(200_000)?;
    let after = bench.panel.get(started..).unwrap_or_default();
    assert_eq!(light_steps(after), dark_and_lit()?);
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    assert_eq!(
        bench.sent.len(),
        sent,
        "the motion and the next detent send no report"
    );
    assert_eq!(bench.motor, [(0, Drive::Coast)], "they tick nothing");
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    assert!(
        bench.sent.len() > sent,
        "the second detent turns the volume"
    );
    Ok(())
}

/// Leaves a bench quiet until its panel goes dark, tilts its sensor, and gives the light commands after the start.
fn tilted_in_the_dark(bench: &mut Bench<'_>, rig: &Rig) -> io::Result<Vec<PanelStep>> {
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    let started = bench.panel.len();
    bench.advance_us(120_000_000)?;
    rig.motion.tilt();
    bench.advance_us(200_000)?;
    Ok(light_steps(bench.panel.get(started..).unwrap_or_default()))
}

#[test]
fn a_motion_sensor_without_its_setup_wakes_nothing() -> io::Result<()> {
    let dark = dark_and_lit()?;
    let dark = dark.get(..3).unwrap_or_default();
    {
        bench!(rig, bench, DESK, |rig| rig.motion.silence(true));
        assert_eq!(
            tilted_in_the_dark(&mut bench, &rig)?,
            dark,
            "a silent sensor"
        );
    }
    {
        bench!(rig, bench, DESK, |rig| rig.motion.set_identity(0x00));
        assert_eq!(tilted_in_the_dark(&mut bench, &rig)?, dark, "another chip");
        assert_eq!(rig.motion.transfers(), 1, "another chip takes no setup");
    }
    bench!(rig, bench, DESK, |rig| rig.motion.refuse_writes(true));
    assert_eq!(
        tilted_in_the_dark(&mut bench, &rig)?,
        dark,
        "a refused setup"
    );
    assert_eq!(
        rig.motion.transfers(),
        2,
        "a refused setup write ends the setup without a reading"
    );
    Ok(())
}

#[test]
fn the_bus_task_sets_up_the_motion_sensor_once_and_reads_it_every_tenth_of_a_second()
-> io::Result<()> {
    {
        bench!(rig, bench, DESK);
        bench.advance_us(2_000_000)?;
        let started = rig.motion.transfers();
        bench.advance_us(10_000_000)?;
        assert_eq!(
            rig.motion.transfers() - started,
            100,
            "a reading every 100 ms after the start, and no second setup"
        );
    }
    bench!(rig, bench, DESK, |rig| rig.controller.silence(true));
    bench.advance_us(10_000_000)?;
    assert!(
        rig.motion.transfers() > 4,
        "the restarts of a silent controller read the sensor too"
    );
    Ok(())
}

#[test]
fn a_still_view_takes_its_frame_at_the_next_offset_once_a_minute() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&TICKING));
    bench.link(true)?;
    bench.advance_us(50_000_000)?;
    let started = bench.panel.len();
    let frames = bench.frames.len();
    bench.advance_us(20_000_000)?;
    assert_eq!(
        bench.panel.get(started..).unwrap_or_default(),
        [PanelStep::Present],
        "a dim panel takes the frame of the step without a light command"
    );
    assert_eq!(bench.frames.len(), frames + 1);
    assert!(
        bench.frames.last() == Some(&layer_frame_at(&DESK, 0, Icon::VolumeUp, Shift::PATH[1])?),
        "the frame of the minute shows the home layer at the second offset"
    );
    Ok(())
}

#[test]
fn a_dark_panel_takes_nothing_while_the_offset_steps() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(130_000_000)?;
    let dark = bench.panel.len();
    bench.advance_us(180_000_000)?;
    assert_eq!(
        bench.panel.get(dark..).unwrap_or_default(),
        [],
        "three dark minutes take no command and no frame"
    );
    Ok(())
}

/// Opens the bus sheet from the layer view of the built-in profile.
fn open_bus_sheet(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Device)?;
    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)
}

/// The frame of the bus sheet as the panel takes it.
fn bus_frame(answers: BusAnswers) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    BusSheet { answers }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// The answers of the chips of the bench, whose clock still holds its reset registers.
const BENCH_ANSWERS: BusAnswers = BusAnswers {
    power: Answer::Read(PowerRegisters {
        identity: 0x4A,
        status_1: PowerManager::CONNECTED,
        status_2: PowerManager::DISCHARGING,
        percent: 82,
    }),
    motion: Answer::Read(MotionAnswer {
        identity: 0x05,
        set_up: true,
        sample: Some([0, 0, 4096]),
    }),
    clock: Answer::Read(ClockAnswer {
        stopped: true,
        free_byte: 0x00,
    }),
};

#[test]
fn the_bus_page_shows_the_answers_of_each_bus_chip() -> io::Result<()> {
    {
        bench!(_rig, bench, DESK);
        bench.link(true)?;
        bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
        open_bus_sheet(&mut bench)?;
        assert!(
            bench.frames.last() == Some(&bus_frame(BENCH_ANSWERS)?),
            "the sheet shows the registers of each chip"
        );
    }
    bench!(_rig, bench, DESK, |rig| {
        rig.power.silence(true);
        rig.motion.set_identity(0x6A);
        rig.calendar.silence(true);
    });
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_bus_sheet(&mut bench)?;
    assert!(
        bench.frames.last()
            == Some(&bus_frame(BusAnswers {
                power: Answer::Silent,
                motion: Answer::Foreign(0x6A),
                clock: Answer::Silent,
            })?),
        "the sheet shows a chip without an answer and a chip of another identity"
    );
    {
        bench!(_rig, bench, DESK, |rig| {
            rig.power.set_identity(0x00);
            rig.motion.silence(true);
        });
        bench.link(true)?;
        bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
        open_bus_sheet(&mut bench)?;
        assert!(
            bench.frames.last()
                == Some(&bus_frame(BusAnswers {
                    power: Answer::Foreign(0x00),
                    motion: Answer::Silent,
                    ..BENCH_ANSWERS
                })?),
            "the sheet shows a power manager of another identity and a silent sensor"
        );
    }
    Ok(())
}

#[test]
fn the_bus_page_shows_the_clock_reading_after_a_written_host_time() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_bus_sheet(&mut bench)?;
    bench.host(Incoming::Arrive)?;
    let offset = Offset::new(KEPT.offset_minutes)
        .ok_or_else(|| io::Error::other("the offset is in range"))?;
    bench.host_sends(&Message::Time {
        seconds: KEPT.seconds,
        offset,
    })?;
    bench.advance_us(2_100_000)?;
    assert!(
        bench.frames.last()
            == Some(&bus_frame(BusAnswers {
                clock: Answer::Read(ClockAnswer {
                    stopped: false,
                    free_byte: 0xA4,
                }),
                ..BENCH_ANSWERS
            })?),
        "a written time clears the oscillator flag and fills the free byte"
    );
    Ok(())
}

/// Moves the reading of the sensor every tenth of a second for ten seconds, so each reading differs from the one before.
fn shake(bench: &mut Bench<'_>, rig: &Rig) -> io::Result<()> {
    for step in 0..100_i16 {
        rig.motion.hold([step, -step, 4096]);
        bench.advance_us(100_000)?;
    }
    Ok(())
}

#[test]
fn readings_under_the_layer_view_draw_no_frame() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.store.keep(&TICKING));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US + 1_000_000)?;
    let frames = bench.frames.len();
    shake(&mut bench, &rig)?;
    assert_eq!(
        bench.frames.len(),
        frames,
        "readings that change under the layer view draw nothing"
    );
    Ok(())
}

#[test]
fn readings_under_the_bus_page_draw_one_frame_in_each_power_period() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.store.keep(&TICKING));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_bus_sheet(&mut bench)?;
    bench.advance_us(1_000_000)?;
    let frames = bench.frames.len();
    shake(&mut bench, &rig)?;
    assert_eq!(
        bench.frames.len() - frames,
        5,
        "ten seconds of changing readings draw one frame in each period of two seconds"
    );
    Ok(())
}

/// A minute of the day for a test.
fn minute_of_day(hour: u8, minute: u8) -> io::Result<MinuteOfDay> {
    MinuteOfDay::at(hour, minute).ok_or_else(|| io::Error::other("the minute is valid"))
}

/// The default settings with the tool `Alarm` armed at a minute of the day.
const fn armed_at(minute: u16) -> Settings {
    match MinuteOfDay::new(minute) {
        Some(at) => Settings::DEFAULT.with_alarm(Alarm { at, armed: true }),
        None => unreachable!(),
    }
}

/// The tool `Alarm` armed one minute after the kept time of the clock, 21:34:56.
const ARMED_AT_21_35: Settings = armed_at(21 * 60 + 35);
/// The tool `Alarm` armed at 06:55, one step before its default time.
const ARMED_AT_06_55: Settings = armed_at(6 * 60 + 55);

/// Opens the tool `Alarm` from the layer view of the built-in profile.
fn open_alarm(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Tools)?;
    bench.press(Key::Boot)?;
    let place = ToolRow::ALL
        .iter()
        .position(|row| *row == ToolRow::Tool(Tool::Alarm))
        .ok_or_else(|| io::Error::other("the tool list holds the alarm"))?;
    for _ in 0..place {
        bench.detent(Turn::Clockwise)?;
    }
    bench.press(Key::Boot)
}

#[test]
fn an_armed_alarm_plays_the_signal_at_its_minute_and_takes_the_view() -> io::Result<()> {
    let alarm = ARMED_AT_21_35.alarm();
    bench!(_rig, bench, DESK, |rig| {
        rig.store.keep(&ARMED_AT_21_35);
        rig.calendar.keep(&KEPT_BYTES);
    });
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(bench.motor, [(0, Drive::Coast)], "21:34:56 signals nothing");
    bench.advance_us(5_000_000)?;
    assert_eq!(
        pulses(&bench.motor)?,
        [(200_000, 30_000); 3],
        "21:35:00 plays the signal of an end"
    );
    let ringing = tool_frame(Readout::Alarm {
        at: alarm.at,
        armed: true,
        clock_set: true,
        done: true,
    })?;
    assert!(
        bench.frames.last() == Some(&ringing),
        "the firing takes the view"
    );
    bench.advance_us(30_000_000)?;
    assert_eq!(pulses(&bench.motor)?.len(), 3, "the minute signals once");
    Ok(())
}

#[test]
fn an_alarm_armed_on_the_device_reaches_the_store_and_a_restart_keeps_it() -> io::Result<()> {
    {
        bench!(rig, bench, DESK);
        bench.link(true)?;
        bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
        open_alarm(&mut bench)?;
        bench.detent(Turn::Counterclockwise)?;
        assert_eq!(rig.store.writes(), 0, "a step writes nothing");
        bench.press(Key::Boot)?;
        assert_eq!(
            rig.store.settings(),
            Some(ARMED_AT_06_55),
            "arming writes the set time"
        );
        assert_eq!(rig.store.writes(), 1);
    }
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&ARMED_AT_06_55));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_alarm(&mut bench)?;
    let restored = tool_frame(Readout::Alarm {
        at: minute_of_day(6, 55)?,
        armed: true,
        clock_set: false,
        done: false,
    })?;
    assert!(
        bench.frames.last() == Some(&restored),
        "the next run shows the armed alarm and the clock that it waits for"
    );
    Ok(())
}

/// A profile on channel 10 whose clockwise step turns controller 16 in binary offset and whose tap plays note 36.
fn mixer() -> Profile {
    let channel = Channel::new(10).unwrap_or_else(|| unreachable!("10 is a channel"));
    let controller = Controller::new(16).unwrap_or_else(|| unreachable!("16 is a controller"));
    let note = Data::new(36).unwrap_or_else(|| unreachable!("36 is a note"));
    let velocity = Velocity::new(100).unwrap_or_else(|| unreachable!("100 is a velocity"));
    let layer = Layer::new(label("Mixer"))
        .with_channel(channel)
        .bind(
            Trigger::Clockwise,
            Action::Midi(MidiAction::Relative {
                controller,
                encoding: Encoding::BinaryOffset,
            }),
        )
        .bind(
            Trigger::Tap,
            Action::Midi(MidiAction::Note { note, velocity }),
        );
    Profile::new(label("Mixer"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the mixer profile is valid: {fault:?}"))
}

/// The packets that the instrument interface took, without their times.
fn packets(bench: &Bench<'_>) -> Vec<[u8; 4]> {
    bench.midi.iter().map(|(_, packet)| *packet).collect()
}

/// The note-on and the note-off of the tap of the mixer.
const KICK: [[u8; 4]; 2] = [[0x09, 0x99, 36, 100], [0x08, 0x89, 36, 64]];

#[test]
fn a_set_without_a_usb_host_never_reaches_the_instrument_interface() -> io::Result<()> {
    bench!(_rig, bench, mixer());
    bench.advance_us(CONTROLLER_START_US)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        packets(&bench),
        Vec::<[u8; 4]>::new(),
        "a step without a USB host"
    );
    bench.link(true)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        packets(&bench),
        [[0x0B, 0xB9, 16, 65]],
        "the step after the USB link came up"
    );
    Ok(())
}

#[test]
fn a_relative_step_reaches_the_instrument_interface_as_one_packet() -> io::Result<()> {
    bench!(_rig, bench, mixer());
    bench.advance_us(CONTROLLER_START_US)?;
    bench.link(true)?;
    bench.detent(Turn::Clockwise)?;
    assert_eq!(packets(&bench), [[0x0B, 0xB9, 16, 65]]);
    assert_eq!(
        bench.sent, RELEASES,
        "a MIDI step sends no report after the releases of the link"
    );
    Ok(())
}

#[test]
fn a_note_reaches_the_instrument_interface_as_a_pair() -> io::Result<()> {
    bench!(_rig, bench, mixer());
    bench.advance_us(CONTROLLER_START_US)?;
    bench.link(true)?;
    bench.rest(CENTER, 60_000)?;
    bench.lift()?;
    assert_eq!(packets(&bench), KICK);
    assert!(
        bench.midi.first().map(|(at, _)| at) == bench.midi.last().map(|(at, _)| at),
        "both packets of the pair leave at one instant"
    );
    Ok(())
}

#[test]
fn a_pair_without_room_for_both_packets_drops_whole() -> io::Result<()> {
    bench!(rig, bench, mixer());
    bench.advance_us(CONTROLLER_START_US)?;
    bench.link(true)?;
    rig.midi.room(1);
    bench.rest(CENTER, 60_000)?;
    bench.lift()?;
    assert_eq!(packets(&bench), Vec::<[u8; 4]>::new(), "no half of a note");
    bench.detent(Turn::Clockwise)?;
    assert_eq!(
        packets(&bench),
        [[0x0B, 0xB9, 16, 65]],
        "a single packet still fits"
    );
    rig.midi.room(2);
    bench.rest(CENTER, 60_000)?;
    bench.lift()?;
    assert_eq!(packets(&bench).get(1..), Some(&KICK[..]));
    Ok(())
}

/// Opens the USB sheet, the second page of the diagnostics list, from the layer view of the built-in profile.
fn open_usb_sheet(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Device)?;
    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    bench.press(Key::Boot)
}

/// The frame of the USB sheet as the panel takes it.
fn usb_frame(counters: UsbCounters) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    UsbSheet { counters }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// The counters with a taken count that a step of the bench sets.
const fn counted(taken: u32) -> UsbCounters {
    UsbCounters {
        ready: true,
        taken,
        failed: 2,
        downs: 1,
        midi_dropped: 3,
    }
}

/// Moves the taken count of the port every tenth of a second for five seconds.
fn count_up(bench: &mut Bench<'_>, rig: &Rig) -> io::Result<()> {
    for taken in 0..50 {
        rig.usb.set(counted(taken));
        bench.advance_us(100_000)?;
    }
    Ok(())
}

#[test]
fn the_usb_page_shows_the_counters_of_the_port() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    rig.usb.set(counted(1_234));
    open_usb_sheet(&mut bench)?;
    bench.advance_us(1_100_000)?;
    assert!(
        bench.frames.last() == Some(&usb_frame(counted(1_234))?),
        "the sheet shows the counters of the port"
    );
    Ok(())
}

#[test]
fn counters_under_the_layer_view_draw_no_frame() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US + 1_000_000)?;
    let frames = bench.frames.len();
    count_up(&mut bench, &rig)?;
    assert_eq!(
        bench.frames.len(),
        frames,
        "counters that change under the layer view draw nothing"
    );
    Ok(())
}

/// Opens the card sheet, the third page of the diagnostics list, from the layer view of the built-in profile.
fn open_card_sheet(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Device)?;
    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    bench.press(Key::Boot)?;
    for _ in 0..2 {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    bench.press(Key::Boot)
}

/// The frame of the card sheet as the panel takes it.
fn card_frame(answer: Option<CardAnswer>) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    CardSheet { answer }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// A ready card with a size and a free space that the sheet shows in tenths of a gigabyte.
const READY_CARD: CardAnswer = CardAnswer::Ready {
    size: 31_914_983_424,
    free: 27_442_315_264,
};

#[test]
fn the_card_page_checks_the_slot_once_when_it_opens_and_shows_the_answer() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    rig.card.set(READY_CARD);
    open_card_sheet(&mut bench)?;
    bench.advance_us(200_000)?;
    assert_eq!(rig.card.checks(), 1, "opening the page checks once");
    assert!(
        bench.frames.last() == Some(&card_frame(Some(READY_CARD))?),
        "the sheet shows the answer of the check"
    );
    Ok(())
}

#[test]
fn the_boot_key_on_the_card_page_checks_again_and_shows_the_new_answer() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_card_sheet(&mut bench)?;
    bench.advance_us(200_000)?;
    assert!(
        bench.frames.last() == Some(&card_frame(Some(CardAnswer::Silent))?),
        "an empty slot shows no card"
    );
    rig.card.set(READY_CARD);
    bench.press(Key::Boot)?;
    bench.advance_us(200_000)?;
    assert_eq!(rig.card.checks(), 2, "the key checks again");
    assert!(
        bench.frames.last() == Some(&card_frame(Some(READY_CARD))?),
        "the new answer draws a frame"
    );
    Ok(())
}

#[test]
fn no_check_runs_while_the_card_page_stays_closed() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_usb_sheet(&mut bench)?;
    bench.advance_us(2_000_000)?;
    bench.press(Key::Power)?;
    bench.advance_us(200_000)?;
    assert_eq!(
        rig.card.checks(),
        0,
        "the other pages and the lists check no card"
    );
    Ok(())
}

/// Opens the page that lies the given steps past the bus page on the diagnostics list, from the layer view of the built-in profile.
fn open_sheet(bench: &mut Bench<'_>, steps: usize) -> io::Result<()> {
    open_sheet_in(bench, &DESK, steps)
}

/// Opens a page of the diagnostics list under a profile, from its layer view.
fn open_sheet_in(bench: &mut Bench<'_>, profile: &Profile, steps: usize) -> io::Result<()> {
    open_row_in(bench, profile, SystemRow::Device)?;
    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    bench.press(Key::Boot)?;
    for _ in 0..steps {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    bench.press(Key::Boot)
}

/// The host link page lies three steps past the bus page, and the profiles page four.
const LINK_STEPS: usize = 3;
const PROFILES_STEPS: usize = 4;

/// The frame of the host link sheet as the panel takes it.
fn link_frame(counters: LinkCounters) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    LinkSheet { counters }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// The frame of the profiles sheet as the panel takes it.
fn profiles_frame(shelf: Shelf) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    ProfilesSheet { shelf }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// The frame of a payload, as a program on the host writes it.
fn frame_of(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0; FRAME_CAPACITY];
    let length = frame::encode(payload, &mut out).unwrap_or_default();
    out.truncate(length);
    out
}

/// A greeting whose kind byte names no message, so the frame arrives whole and its message fails.
fn unknown_message() -> Vec<u8> {
    let mut unknown = payload(&Message::Hello);
    if let Some(kind) = unknown.get_mut(1) {
        *kind = 0xFF;
    }
    frame_of(&unknown)
}

/// A greeting with one bit turned in its first byte past the code byte, so its check fails.
fn corrupt_frame() -> Vec<u8> {
    let mut corrupt = framed(&Message::Hello);
    if let Some(byte) = corrupt.get_mut(1) {
        *byte ^= 0x40;
    }
    corrupt
}

#[test]
fn the_host_link_page_counts_the_frames_the_refused_frames_and_the_departures() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_sheet(&mut bench, LINK_STEPS)?;
    bench.advance_us(1_100_000)?;
    assert!(
        bench.frames.last() == Some(&link_frame(LinkCounters::START)?),
        "the page starts with every counter at zero"
    );
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Hello)?;
    bench.host(Incoming::Bytes(unknown_message()))?;
    bench.host(Incoming::Bytes(corrupt_frame()))?;
    bench.host(Incoming::Leave)?;
    bench.advance_us(1_100_000)?;
    assert!(
        bench.frames.last()
            == Some(&link_frame(LinkCounters {
                frames: 2,
                refused: 2,
                departures: 1,
            })?),
        "two frames arrived whole, one message and one check failed, and the program left once"
    );
    Ok(())
}

#[test]
fn link_counters_under_the_layer_view_draw_no_frame() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US + 1_000_000)?;
    let frames = bench.frames.len();
    bench.host(Incoming::Arrive)?;
    for _ in 0..5 {
        bench.host_sends(&Message::Hello)?;
        bench.advance_us(1_000_000)?;
    }
    assert_eq!(
        bench.frames.len(),
        frames,
        "counters that change under the layer view draw nothing"
    );
    Ok(())
}

#[test]
fn the_profiles_page_states_the_slot_in_use_and_names_each_slot() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.profiles.put(2, &second()));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Select { slot: slot(2) })?;
    open_sheet_in(&mut bench, &second(), PROFILES_STEPS)?;
    bench.advance_us(200_000)?;
    let names = [Some(DESK.name()), None, Some(second().name()), None];
    assert!(
        bench.frames.last() == Some(&profiles_frame(Shelf { names, in_use: 2 })?),
        "the page names the profile of each slot and the selected slot"
    );
    Ok(())
}

#[test]
fn counters_under_the_usb_page_draw_at_most_one_frame_a_second() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_usb_sheet(&mut bench)?;
    bench.advance_us(1_000_000)?;
    let frames = bench.frames.len();
    count_up(&mut bench, &rig)?;
    assert_eq!(
        bench.frames.len() - frames,
        5,
        "five seconds of changing counters draw one frame in each second"
    );
    Ok(())
}

const SOFT: Settings = Settings::DEFAULT.with_sound(Sound::Soft);
const MEDIUM: Settings = Settings::DEFAULT.with_sound(Sound::Medium);
const LOUD: Settings = Settings::DEFAULT.with_sound(Sound::Loud);
/// How long the bus task takes at most to serve an ask of the audio task: the start of the controller and two of its periods.
const PATH_US: u64 = 200_000;
/// The longest time between an ask for the output path and its answer while the controller answers.
const ASK_US: u64 = 2 * CONTROLLER_PERIOD_US as u64;
const LAG_US: u64 = STREAM_LAG_MS as u64 * 1_000;

/// The transfers that a row of codec steps makes over the registers that the codec holds.
fn transfers(registers: &mut [u8; 256], steps: &[es8389::Step]) -> Vec<CodecTransfer> {
    let mut expected = Vec::new();
    for step in steps {
        match *step {
            es8389::Step::Write { register, value } => {
                registers[usize::from(register)] = value;
                expected.push(CodecTransfer::Write { register, value });
            }
            es8389::Step::Update {
                register,
                mask,
                value,
            } => {
                let read = registers[usize::from(register)];
                let written = es8389::updated(read, mask, value);
                registers[usize::from(register)] = written;
                expected.push(CodecTransfer::Read {
                    register,
                    value: read,
                });
                expected.push(CodecTransfer::Write {
                    register,
                    value: written,
                });
            }
            es8389::Step::Amplifier { .. } => {}
        }
    }
    expected
}

/// The transfers of a path that opens over a codec whose registers read as zeros.
fn opening(registers: &mut [u8; 256]) -> Vec<CodecTransfer> {
    let mut expected = transfers(registers, &es8389::OPEN);
    expected.extend(transfers(registers, &es8389::FORMAT));
    expected.extend(transfers(registers, &es8389::START));
    expected
}

/// The samples of the tick and of the signal at the sample rate of the board.
fn tick_samples() -> u64 {
    u64::from(Voice::length(&TICK, SAMPLE_HZ))
}

fn signal_samples() -> u64 {
    u64::from(Voice::length(&SIGNAL, SAMPLE_HZ))
}

/// The sizes of the played rows: the samples, the largest sample, and the samples that reached no ear.
fn sizes(sounds: &[Burst]) -> Vec<(u64, u16, u64)> {
    sounds
        .iter()
        .map(|burst| (burst.samples, burst.peak, burst.lost))
        .collect()
}

fn tick_of(loudness: Loudness) -> (u64, u16, u64) {
    (tick_samples(), peak(loudness).unsigned_abs(), 0)
}

#[test]
fn a_detent_makes_no_sound_and_leaves_the_codec_alone_under_the_default_sound() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.store.keep(&TICKING));
    bench.link(true)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.sounds, []);
    assert_eq!(bench.amplifier, []);
    assert_eq!(rig.codec.transfers(), []);
    assert_eq!(pulses(&bench.motor)?.len(), 1, "the motor still ticks");
    Ok(())
}

#[test]
fn a_stored_sound_opens_and_starts_the_output_path_with_the_traced_sequences() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.store.keep(&SOFT));
    bench.link(true)?;
    bench.advance_us(PATH_US)?;
    assert_eq!(rig.codec.transfers(), opening(&mut [0; 256]));
    assert_eq!(bench.amplifier.len(), 1);
    assert!(rig.codec.amplifies() && rig.codec.sounds());
    assert_eq!(bench.sounds, [], "the start itself makes no sound");
    bench.advance_us(5_000_000)?;
    assert_eq!(
        rig.codec.transfers(),
        [],
        "a running path moves no register"
    );
    Ok(())
}

/// Stores a sound, ticks twice, and expects two ticks of the loudness on a path that started once.
fn ticks_at(prepare: fn(&Rig), loudness: Loudness) -> io::Result<()> {
    bench!(rig, bench, DESK, prepare);
    bench.link(true)?;
    bench.advance_us(PATH_US)?;
    assert!(!rig.codec.transfers().is_empty());
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    assert_eq!(sizes(&bench.sounds), [tick_of(loudness)], "{loudness:?}");
    let [tick] = bench.sounds[..] else {
        return Err(io::Error::other("the detent played another count of rows"));
    };
    let lasted = tick.ended_us - tick.started_us;
    let length_us = tick_samples() * 1_000_000 / u64::from(SAMPLE_HZ);
    assert!(
        (length_us..=length_us + 63).contains(&lasted),
        "the tick lasted {lasted} us"
    );
    bench.detent(Turn::Counterclockwise)?;
    bench.advance_us(2_000_000)?;
    assert_eq!(sizes(&bench.sounds), [tick_of(loudness); 2], "{loudness:?}");
    assert_eq!(
        rig.codec.transfers(),
        [],
        "a tick on a running path moves no register"
    );
    assert_eq!(bench.amplifier.len(), 1, "the amplifier stays on");
    Ok(())
}

#[test]
fn a_detent_ticks_the_speaker_once_at_the_stored_loudness() -> io::Result<()> {
    ticks_at(|rig| rig.store.keep(&SOFT), Loudness::Soft)?;
    ticks_at(|rig| rig.store.keep(&MEDIUM), Loudness::Medium)?;
    ticks_at(|rig| rig.store.keep(&LOUD), Loudness::Loud)
}

/// Returns from the countdown tool through the timers list, the tool list, and the system list to the layer view.
fn leave_the_countdown(bench: &mut Bench<'_>) -> io::Result<()> {
    for _ in 0..4 {
        bench.press(Key::Power)?;
    }
    Ok(())
}

/// Opens the countdown tool from the layer view through the timers list, sets it to one minute, and starts it.
fn start_a_minute(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Tools)?;
    bench.press(Key::Boot)?;
    bench.detent(Turn::Clockwise)?;
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)?;
    for _ in 0..4 {
        bench.detent(Turn::Counterclockwise)?;
    }
    bench.press(Key::Boot)
}

/// The time of the first spin of the motor after a count of drives.
fn spin_after(motor: &[(u64, Drive)], drives: usize) -> io::Result<u64> {
    motor
        .iter()
        .skip(drives)
        .find(|(_, drive)| *drive == Drive::Spin)
        .map(|(at, _)| *at)
        .ok_or_else(|| io::Error::other("the motor never spun"))
}

#[test]
fn a_countdown_that_ends_plays_three_tones_whatever_the_sound_setting() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    start_a_minute(&mut bench)?;
    leave_the_countdown(&mut bench)?;
    bench.advance_us(1_000_000)?;
    assert_eq!(bench.sounds, [], "the sound is off, so no step ticked");
    assert_eq!(bench.amplifier, []);
    let drives = bench.motor.len();
    bench.advance_us(62_000_000)?;
    let loud = peak(SIGNAL_LOUDNESS).unsigned_abs();
    assert_eq!(sizes(&bench.sounds), [(signal_samples(), loud, 0)]);
    let [signal] = bench.sounds[..] else {
        return Err(io::Error::other("the end played another count of rows"));
    };
    let spun = spin_after(&bench.motor, drives)?;
    assert!(
        (spun..=spun + ASK_US).contains(&signal.started_us),
        "the first tone started {} us after the first pulse",
        signal.started_us.abs_diff(spun)
    );
    let mut registers = [0; 256];
    let mut expected = opening(&mut registers);
    expected.extend(transfers(&mut registers, &es8389::STOP));
    assert_eq!(rig.codec.transfers(), expected);
    let [(on_at, true), (off_at, false)] = bench.amplifier[..] else {
        return Err(io::Error::other("the amplifier switched another way"));
    };
    assert!(on_at <= signal.started_us);
    assert!(
        (signal.ended_us + LAG_US..=signal.ended_us + LAG_US + ASK_US).contains(&off_at),
        "the amplifier turned off {} us from the last sample",
        off_at.abs_diff(signal.ended_us)
    );
    assert!(!rig.codec.amplifies());
    Ok(())
}

#[test]
fn a_silent_codec_plays_no_signal_and_the_next_signal_opens_the_codec_again() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.codec.silence(true));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    start_a_minute(&mut bench)?;
    bench.advance_us(63_000_000)?;
    assert_eq!(bench.sounds, []);
    assert_eq!(bench.amplifier, []);
    assert_eq!(rig.codec.transfers(), []);
    assert!(pulses(&bench.motor)?.len() >= 3, "the motor still signals");

    rig.codec.silence(false);
    // The first press ends the showing of the end, and the second one starts the countdown again.
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)?;
    bench.advance_us(63_000_000)?;
    let loud = peak(SIGNAL_LOUDNESS).unsigned_abs();
    assert_eq!(sizes(&bench.sounds), [(signal_samples(), loud, 0)]);
    let mut registers = [0; 256];
    let mut expected = opening(&mut registers);
    expected.extend(transfers(&mut registers, &es8389::STOP));
    assert_eq!(rig.codec.transfers(), expected);
    Ok(())
}

#[test]
fn a_second_signal_starts_the_stopped_path_without_opening_the_codec_again() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    start_a_minute(&mut bench)?;
    bench.advance_us(63_000_000)?;
    let mut registers = [0; 256];
    let mut first = opening(&mut registers);
    first.extend(transfers(&mut registers, &es8389::STOP));
    assert_eq!(rig.codec.transfers(), first);

    // The first press ends the showing of the end, and the second one starts the countdown again.
    bench.press(Key::Boot)?;
    bench.press(Key::Boot)?;
    bench.advance_us(63_000_000)?;
    let mut second = transfers(&mut registers, &es8389::START);
    second.extend(transfers(&mut registers, &es8389::STOP));
    assert_eq!(
        rig.codec.transfers(),
        second,
        "the second signal walks the start and the stop sequence alone"
    );
    let loud = peak(SIGNAL_LOUDNESS).unsigned_abs();
    assert_eq!(
        sizes(&bench.sounds),
        [(signal_samples(), loud, 0); 2],
        "each signal plays whole"
    );
    assert_eq!(bench.amplifier.len(), 4);
    Ok(())
}

/// The transfers of an opening path before the last update of its start sequence, which ends the silence.
fn transfers_before_the_sound() -> u32 {
    u32::try_from(opening(&mut [0; 256]).len() - 2).unwrap_or(u32::MAX)
}

#[test]
fn a_step_that_the_codec_refuses_turns_the_amplifier_off_and_the_next_tick_opens_it_again()
-> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.store.keep(&SOFT);
        rig.codec.refuse_after(transfers_before_the_sound());
    });
    bench.link(true)?;
    bench.advance_us(PATH_US)?;
    let [(on_at, true), (off_at, false)] = bench.amplifier[..] else {
        return Err(io::Error::other("the amplifier switched another way"));
    };
    assert_eq!(on_at, off_at, "the refused step turns the amplifier off");
    assert!(!rig.codec.amplifies() && !rig.codec.sounds());
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(500_000)?;
    assert_eq!(bench.sounds, [], "a codec that refuses plays no tick");
    assert_eq!(bench.amplifier.len(), 2);

    rig.codec.take_all();
    let _refused = rig.codec.transfers();
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(500_000)?;
    assert_eq!(sizes(&bench.sounds), [tick_of(Loudness::Soft)]);
    assert_eq!(
        rig.codec.transfers().len(),
        opening(&mut [0; 256]).len(),
        "the tick after a failure walks the open sequence again"
    );
    assert!(rig.codec.amplifies());
    Ok(())
}

#[test]
fn each_sound_asks_a_codec_that_refuses_for_the_path_once() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.store.keep(&SOFT);
        rig.codec.silence(true);
    });
    bench.link(true)?;
    bench.advance_us(PATH_US)?;
    assert_eq!(
        rig.codec.refusals(),
        1,
        "the stored sound asks once at the start"
    );
    bench.advance_us(3_000_000)?;
    assert_eq!(rig.codec.refusals(), 1, "no ask follows without a sound");
    for asks in [2, 3] {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(500_000)?;
        assert_eq!(rig.codec.refusals(), asks, "one tick asks once");
    }
    assert_eq!(bench.sounds, []);
    assert_eq!(bench.amplifier, []);
    Ok(())
}

#[test]
fn the_highlighted_loudness_shapes_the_tick_of_the_sound_values_and_off_stops_the_path()
-> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Sound)?;
    assert_eq!(bench.sounds, [], "the way to the values made a sound");
    assert_eq!(bench.amplifier, []);
    for turn in [
        Turn::Clockwise,
        Turn::Clockwise,
        Turn::Clockwise,
        Turn::Counterclockwise,
        Turn::Counterclockwise,
    ] {
        bench.detent(turn)?;
        bench.advance_us(300_000)?;
    }
    assert_eq!(
        sizes(&bench.sounds),
        [
            tick_of(Loudness::Soft),
            tick_of(Loudness::Medium),
            tick_of(Loudness::Loud),
            tick_of(Loudness::Medium),
            tick_of(Loudness::Soft),
        ]
    );
    assert_eq!(
        bench.amplifier.len(),
        1,
        "the first value starts the path once"
    );
    bench.detent(Turn::Counterclockwise)?;
    bench.advance_us(500_000)?;
    assert_eq!(
        bench.sounds.len(),
        5,
        "the highlight of no sound has to stay silent"
    );
    let [(_, true), (off_at, false)] = bench.amplifier[..] else {
        return Err(io::Error::other("the amplifier switched another way"));
    };
    let last = bench.sounds[4].ended_us;
    assert!(
        off_at >= last + LAG_US,
        "the path stopped {} us after the last tick",
        off_at.saturating_sub(last)
    );
    assert!(!rig.codec.amplifies());
    Ok(())
}

#[test]
fn a_restored_sound_starts_the_path_again_ahead_of_its_first_tick() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.store.keep(&SOFT));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_values(&mut bench, Setting::Sound)?;
    bench.detent(Turn::Counterclockwise)?;
    bench.advance_us(500_000)?;
    assert!(
        !rig.codec.amplifies(),
        "the highlight of no sound stops the path"
    );
    let switches = bench.amplifier.len();
    bench.press(Key::Power)?;
    bench.advance_us(PATH_US)?;
    assert!(
        rig.codec.amplifies() && rig.codec.sounds(),
        "the power key restores the kept sound, and the path starts without a tick"
    );
    assert_eq!(bench.amplifier.len(), switches + 1);
    let sounds = bench.sounds.len();
    bench.detent(Turn::Counterclockwise)?;
    bench.advance_us(200_000)?;
    assert_eq!(
        sizes(&bench.sounds[sounds..]),
        [tick_of(Loudness::Soft)],
        "the step on the settings list ticks on the running path"
    );
    assert_eq!(bench.amplifier.len(), switches + 1);
    Ok(())
}

#[test]
fn a_stream_that_takes_no_sample_drops_the_tick_and_a_later_tick_plays() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.store.keep(&SOFT);
        rig.speaker.block(true);
    });
    bench.link(true)?;
    bench.advance_us(PATH_US)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(1_200_000)?;
    assert_eq!(bench.sounds, []);
    rig.speaker.block(false);
    bench.advance_us(1_000_000)?;
    assert_eq!(
        bench.sounds,
        [],
        "the dropped tick played after the stream took samples again"
    );
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    assert_eq!(sizes(&bench.sounds), [tick_of(Loudness::Soft)]);
    Ok(())
}

#[test]
fn a_start_over_stream_clocks_that_stand_still_reaches_no_ear() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.store.keep(&SOFT);
        rig.codec.stall_clocks();
    });
    bench.link(true)?;
    bench.advance_us(PATH_US)?;
    assert!(rig.codec.amplifies() && !rig.codec.sounds());
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    let soft = peak(Loudness::Soft).unsigned_abs();
    assert_eq!(
        sizes(&bench.sounds),
        [(tick_samples(), soft, tick_samples())],
        "the fake starts its clocks with the board, as each adapter has to"
    );
    Ok(())
}

#[test]
fn a_silent_controller_leaves_the_output_path_to_the_sounds() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.store.keep(&SOFT);
        rig.controller.silence(true);
    });
    bench.link(true)?;
    bench.advance_us(PATH_US)?;
    assert_eq!(
        bench.amplifier.len(),
        1,
        "the path waited for the restart pause of the controller"
    );
    bench.advance_us(300_000)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    assert_eq!(sizes(&bench.sounds), [tick_of(Loudness::Soft)]);
    assert!(rig.controller.resets() >= 1);
    Ok(())
}

#[test]
fn a_tick_during_the_signal_makes_no_sound_and_a_tick_after_it_plays() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&SOFT));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    start_a_minute(&mut bench)?;
    leave_the_countdown(&mut bench)?;
    bench.advance_us(1_000_000)?;
    let ticks = bench.sounds.len();
    let drives = bench.motor.len();
    // The countdown started less than three seconds ago, so its end lies within the next minute.
    for _ in 0..6_000 {
        if bench.motor.len() > drives {
            break;
        }
        bench.advance_us(10_000)?;
    }
    assert!(bench.motor.len() > drives, "the countdown never ended");
    // The first detent ends the showing of the end, and the second one steps on the layer.
    bench.detent(Turn::Clockwise)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(3_000_000)?;
    let loud = peak(SIGNAL_LOUDNESS).unsigned_abs();
    assert_eq!(
        sizes(&bench.sounds[ticks..]),
        [(signal_samples(), loud, 0)],
        "a tick joined the signal or followed it"
    );
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(200_000)?;
    assert_eq!(sizes(&bench.sounds[ticks + 1..]), [tick_of(Loudness::Soft)]);
    Ok(())
}

/// Opens the audio page, which the third row of the device list holds, from the layer view of the built-in profile.
fn open_the_audio_page(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Device)?;
    bench.press(Key::Boot)?;
    for _ in 0..2 {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    bench.press(Key::Boot)
}

/// The frame of the audio sheet as the panel takes it in the first minute.
fn audio_frame(counters: AudioCounters) -> io::Result<Vec<u8>> {
    audio_frame_at(counters, Shift::MIDDLE)
}

/// The frame of the audio sheet as the panel takes it in the second minute, at the second offset.
fn late_audio_frame(counters: AudioCounters) -> io::Result<Vec<u8>> {
    audio_frame_at(counters, Shift::PATH[1])
}

/// The frame of the audio sheet as the panel takes it at an offset.
fn audio_frame_at(counters: AudioCounters, shift: Shift) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    AudioSheet { counters }.draw(&mut canvas);
    Ok(canvas
        .turned_pixels(Rotation::Upright, shift)
        .flat_map(u16::to_le_bytes)
        .collect())
}

/// Starts a countdown of one minute, returns to the layer view, and opens the audio page.
fn open_the_audio_page_over_a_countdown(bench: &mut Bench<'_>) -> io::Result<()> {
    start_a_minute(bench)?;
    leave_the_countdown(bench)?;
    open_the_audio_page(bench)
}

/// Runs until the amplifier turns on for the signal of an end, which lies within the next minute.
fn wait_for_the_signal(bench: &mut Bench<'_>) -> io::Result<()> {
    for _ in 0..6_500 {
        if !bench.amplifier.is_empty() {
            return Ok(());
        }
        bench.advance_us(10_000)?;
    }
    Err(io::Error::other("the end never started the output path"))
}

#[test]
fn the_audio_page_counts_one_signal_and_states_a_stopped_path() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_audio_page_over_a_countdown(&mut bench)?;
    bench.advance_us(1_100_000)?;
    assert!(
        bench.frames.last() == Some(&audio_frame(AudioCounters::START)?),
        "the page starts with a closed path and every counter at zero"
    );
    wait_for_the_signal(&mut bench)?;
    bench.advance_us(3_000_000)?;
    assert_eq!(sizes(&bench.sounds).len(), 1, "the end played its signal");
    // The first input ends the showing of the end and does nothing else, so the page shows again.
    bench.press(Key::Power)?;
    bench.advance_us(1_100_000)?;
    assert!(
        bench.frames.last()
            == Some(&late_audio_frame(AudioCounters {
                path: Some(CodecPath::Stopped),
                sounds: 1,
                refused: 0,
                dropped: 0,
            })?),
        "the signal counts as one sound, and the path stopped behind it"
    );
    Ok(())
}

#[test]
fn a_silent_codec_refuses_each_sound_once_on_the_audio_page() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.store.keep(&SOFT);
        rig.codec.silence(true);
    });
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US + PATH_US)?;
    assert_eq!(
        rig.codec.refusals(),
        1,
        "the stored sound asks once at the start"
    );
    open_the_audio_page(&mut bench)?;
    bench.advance_us(1_100_000)?;
    let ticks = rig.codec.refusals() - 1;
    assert!(ticks > 0, "the way to the page ticked");
    assert!(
        bench.frames.last()
            == Some(&audio_frame(AudioCounters {
                path: Some(CodecPath::Failed),
                sounds: 0,
                refused: ticks,
                dropped: 0,
            })?),
        "each of {ticks} ticks counts one refusal, and the ask of the stored sound counts none"
    );
    assert_eq!(bench.sounds, []);
    Ok(())
}

#[test]
fn a_stream_that_stalls_drops_a_partly_taken_signal_on_the_audio_page() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_audio_page_over_a_countdown(&mut bench)?;
    wait_for_the_signal(&mut bench)?;
    bench.advance_us(300_000)?;
    rig.speaker.block(true);
    bench.advance_us(1_500_000)?;
    rig.speaker.block(false);
    bench.advance_us(2_000_000)?;
    let [(taken, _, _)] = sizes(&bench.sounds)[..] else {
        return Err(io::Error::other("the end played another count of rows"));
    };
    assert!(
        (1..signal_samples()).contains(&taken),
        "the stream took {taken} samples of the signal"
    );
    bench.press(Key::Power)?;
    bench.advance_us(1_100_000)?;
    assert!(
        bench.frames.last()
            == Some(&late_audio_frame(AudioCounters {
                path: Some(CodecPath::Stopped),
                sounds: 0,
                refused: 0,
                dropped: 1,
            })?),
        "a signal that lost samples counts as dropped and not as a sound"
    );
    Ok(())
}

#[test]
fn the_audio_page_counts_the_ticks_that_played_and_no_tick_that_a_signal_discards() -> io::Result<()>
{
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&SOFT));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    start_a_minute(&mut bench)?;
    leave_the_countdown(&mut bench)?;
    bench.advance_us(1_000_000)?;
    let drives = bench.motor.len();
    // The countdown started less than three seconds ago, so its end lies within the next minute.
    for _ in 0..6_000 {
        if bench.motor.len() > drives {
            break;
        }
        bench.advance_us(10_000)?;
    }
    assert!(bench.motor.len() > drives, "the countdown never ended");
    // The first detent ends the showing of the end, and the signal discards the tick of the second one.
    bench.detent(Turn::Clockwise)?;
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(3_000_000)?;
    open_the_audio_page(&mut bench)?;
    bench.advance_us(1_100_000)?;
    let samples: u64 = bench.sounds.iter().map(|burst| burst.samples).sum();
    let ticks = samples.saturating_sub(signal_samples()) / tick_samples();
    assert_eq!(
        samples,
        signal_samples() + ticks * tick_samples(),
        "the speaker played whole sounds"
    );
    assert!(ticks > 0, "the way to the page ticked");
    assert!(
        bench.frames.last()
            == Some(&late_audio_frame(AudioCounters {
                path: Some(CodecPath::Running),
                sounds: u32::try_from(1 + ticks).map_err(io::Error::other)?,
                refused: 0,
                dropped: 0,
            })?),
        "the page counts the signal and each of the {ticks} ticks that the speaker played"
    );
    Ok(())
}

#[test]
fn audio_counters_under_the_layer_view_draw_no_frame() -> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.store.keep(&SOFT));
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US + 1_000_000)?;
    let frames = bench.frames.len();
    for _ in 0..5 {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(1_000_000)?;
    }
    assert_eq!(bench.sounds.len(), 5, "each detent ticked");
    assert_eq!(
        bench.frames.len(),
        frames,
        "counters that change under the layer view draw nothing"
    );
    Ok(())
}

/// Opens the microphones page, which the fourth row of the device list holds, from the layer view of the built-in profile.
fn open_the_microphones_page(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Device)?;
    bench.press(Key::Boot)?;
    for _ in 0..3 {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    bench.press(Key::Boot)
}

/// The frame of the microphones sheet as the panel takes it in the first minute.
fn microphones_frame(reading: MicrophoneReading) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    MicrophonesSheet { reading }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// The transfers of the input codec that the steps make over its registers, with the value that the last keep read.
fn input_transfers(
    registers: &mut [u8; 256],
    steps: &[es7210::Step],
    kept: &mut Option<u8>,
) -> io::Result<Vec<CodecTransfer>> {
    let mut expected = Vec::new();
    for step in steps {
        match *step {
            es7210::Step::Write { register, value } => {
                registers[usize::from(register)] = value;
                expected.push(CodecTransfer::Write { register, value });
            }
            es7210::Step::Update {
                register,
                mask,
                value,
            } => {
                let read = registers[usize::from(register)];
                let written = es7210::updated(read, mask, value);
                registers[usize::from(register)] = written;
                expected.push(CodecTransfer::Read {
                    register,
                    value: read,
                });
                expected.push(CodecTransfer::Write {
                    register,
                    value: written,
                });
            }
            es7210::Step::Keep { register } => {
                let read = registers[usize::from(register)];
                *kept = Some(read);
                expected.push(CodecTransfer::Read {
                    register,
                    value: read,
                });
            }
            es7210::Step::Restore { register } => {
                let value = kept.ok_or_else(|| io::Error::other("a restore before a keep"))?;
                registers[usize::from(register)] = value;
                expected.push(CodecTransfer::Write { register, value });
            }
        }
    }
    Ok(expected)
}

/// The transfers of an open of the input codec over its registers: open, format, and start.
fn input_opening(
    registers: &mut [u8; 256],
    kept: &mut Option<u8>,
) -> io::Result<Vec<CodecTransfer>> {
    let mut expected = input_transfers(registers, &es7210::OPEN, kept)?;
    expected.extend(input_transfers(registers, &es7210::FORMAT, kept)?);
    expected.extend(input_transfers(registers, &es7210::START, kept)?);
    Ok(expected)
}

/// The clock gates that the selection of both microphones leaves: the open writes `0x3F`, and each selection clears `0x0B`.
const KEPT_GATES: u8 = 0x34;

#[test]
fn the_microphones_page_opens_the_input_path_with_the_traced_steps_and_restores_the_kept_gates()
-> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    assert_eq!(
        rig.input.transfers(),
        [],
        "the input codec rests at the start"
    );
    open_the_microphones_page(&mut bench)?;
    bench.advance_us(300_000)?;
    let mut registers = [0; 256];
    let mut kept = None;
    let expected = input_opening(&mut registers, &mut kept)?;
    assert_eq!(kept, Some(KEPT_GATES), "the selection left these gates");
    assert_eq!(rig.input.transfers(), expected);
    let restore = CodecTransfer::Write {
        register: 0x01,
        value: KEPT_GATES,
    };
    assert!(expected.contains(&restore), "the start restores the gates");
    assert!(rig.input.runs());
    assert_eq!(bench.input.len(), 1, "the input path started once");
    Ok(())
}

#[test]
fn a_voice_shows_its_level_on_each_side_of_the_microphones_page() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_microphones_page(&mut bench)?;
    bench.voice([16_384, 259]);
    bench.advance_us(2_100_000)?;
    assert!(
        bench.frames.last()
            == Some(&microphones_frame(MicrophoneReading {
                path: Some(CodecPath::Running),
                peaks: [Some(16_384), Some(259)],
            })?),
        "the page shows the loudest sample of each microphone over a second"
    );
    Ok(())
}

#[test]
fn frames_from_before_the_input_path_ran_never_reach_the_microphones_page() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_row(&mut bench, SystemRow::Device)?;
    bench.press(Key::Boot)?;
    for _ in 0..3 {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    // A stopped codec leaves these frames on the wire until the input path runs, and the microphones stay quiet.
    bench.idle_frames([12_000, 12_000]);
    bench.advance_us(100_000)?;
    bench.press(Key::Boot)?;
    bench.advance_us(2_100_000)?;
    let early = microphones_frame(MicrophoneReading {
        path: Some(CodecPath::Running),
        peaks: [Some(12_000), Some(12_000)],
    })?;
    assert!(
        !bench.frames.contains(&early),
        "the queue held frames from before the open of the page"
    );
    assert!(
        bench.frames.last()
            == Some(&microphones_frame(MicrophoneReading {
                path: Some(CodecPath::Running),
                peaks: [Some(0), Some(0)],
            })?),
        "the microphones fell silent as the page opened"
    );
    Ok(())
}

#[test]
fn a_burst_shorter_than_a_drain_period_reaches_the_microphones_page() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_microphones_page(&mut bench)?;
    bench.advance_us(1_500_000)?;
    bench.voice([20_000, 0]);
    bench.advance_us(20_000)?;
    bench.voice([0, 0]);
    bench.advance_us(2_000_000)?;
    let burst = microphones_frame(MicrophoneReading {
        path: Some(CodecPath::Running),
        peaks: [Some(20_000), Some(0)],
    })?;
    assert!(
        bench.frames.contains(&burst),
        "a burst of 20 ms shows within its second"
    );
    assert!(
        bench.frames.last()
            == Some(&microphones_frame(MicrophoneReading {
                path: Some(CodecPath::Running),
                peaks: [Some(0), Some(0)],
            })?),
        "the next second is silent"
    );
    Ok(())
}

#[test]
fn leaving_the_microphones_page_stops_the_input_path_and_a_second_open_restores_the_same_gates()
-> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_microphones_page(&mut bench)?;
    bench.advance_us(300_000)?;
    let mut registers = [0; 256];
    let mut kept = None;
    let _opening = input_opening(&mut registers, &mut kept)?;
    let _taken = rig.input.transfers();
    bench.press(Key::Power)?;
    bench.advance_us(300_000)?;
    assert_eq!(
        rig.input.transfers(),
        input_transfers(&mut registers, &es7210::STOP, &mut kept)?
    );
    assert!(!rig.input.runs());
    bench.press(Key::Boot)?;
    bench.advance_us(300_000)?;
    let start = input_transfers(&mut registers, &es7210::START, &mut kept)?;
    assert_eq!(
        start.first(),
        Some(&CodecTransfer::Write {
            register: 0x01,
            value: KEPT_GATES
        }),
        "the start restores the gates that the open kept"
    );
    assert_eq!(rig.input.transfers(), start, "no second open");
    assert_eq!(
        bench.input.iter().map(|(_, on)| *on).collect::<Vec<_>>(),
        [true, false, true]
    );
    Ok(())
}

#[test]
fn a_refused_step_drops_the_kept_gates_and_the_next_open_keeps_them_again() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_microphones_page(&mut bench)?;
    bench.advance_us(300_000)?;
    bench.press(Key::Power)?;
    bench.advance_us(300_000)?;
    assert!(!rig.input.runs(), "the codec stands open and stopped");
    rig.input.refuse_after(3);
    bench.press(Key::Boot)?;
    bench.advance_us(1_300_000)?;
    assert_eq!(
        rig.input.refusals(),
        1,
        "the start stopped at its refused step"
    );
    assert!(
        bench.frames.last()
            == Some(&microphones_frame(MicrophoneReading {
                path: Some(CodecPath::Failed),
                peaks: [Some(0), Some(0)],
            })?),
        "the page shows a failed path over silent frames"
    );
    bench.press(Key::Power)?;
    bench.advance_us(300_000)?;
    rig.input.take_all();
    let _taken = rig.input.transfers();
    bench.press(Key::Boot)?;
    bench.advance_us(300_000)?;
    let mut registers = rig.input.registers();
    let mut kept = None;
    let expected = input_opening(&mut registers, &mut kept)?;
    assert_eq!(rig.input.transfers().len(), expected.len(), "a whole open");
    assert_eq!(kept, Some(KEPT_GATES));
    assert!(rig.input.runs());
    Ok(())
}

#[test]
fn a_silent_input_codec_shows_a_failed_path_over_the_frames_that_a_stopped_codec_leaves()
-> io::Result<()> {
    bench!(_rig, bench, DESK, |rig| rig.input.silence(true));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_microphones_page(&mut bench)?;
    bench.idle_frames([1, 32_767]);
    bench.voice([500, 500]);
    bench.advance_us(2_100_000)?;
    assert!(
        bench.frames.last()
            == Some(&microphones_frame(MicrophoneReading {
                path: Some(CodecPath::Failed),
                peaks: [Some(1), Some(32_767)],
            })?),
        "the stream gives the frames of a stopped codec, and the microphones reach no frame"
    );
    assert!(bench.input.is_empty());
    Ok(())
}

#[test]
fn a_dark_panel_stops_the_input_path_and_its_wake_starts_the_path_again() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_microphones_page(&mut bench)?;
    bench.advance_us(300_000)?;
    assert!(rig.input.runs());
    bench.advance_us(120_000_000)?;
    assert!(!rig.input.runs(), "a dark panel stops the input path");
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(300_000)?;
    assert!(
        rig.input.runs(),
        "the wake shows the page and starts the path"
    );
    Ok(())
}

#[test]
fn an_end_over_the_microphones_page_stops_the_input_path_until_the_page_shows_again()
-> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    start_a_minute(&mut bench)?;
    leave_the_countdown(&mut bench)?;
    open_the_microphones_page(&mut bench)?;
    bench.advance_us(300_000)?;
    assert!(rig.input.runs());
    let drives = bench.motor.len();
    // The countdown started less than four seconds ago, so its end lies within the next minute.
    for _ in 0..6_000 {
        if bench.motor.len() > drives {
            break;
        }
        bench.advance_us(10_000)?;
    }
    assert!(bench.motor.len() > drives, "the countdown never ended");
    bench.advance_us(3_000_000)?;
    assert!(!rig.input.runs(), "the end shows over the page");
    bench.press(Key::Power)?;
    bench.advance_us(300_000)?;
    assert!(rig.input.runs(), "the dismissed end shows the page again");
    Ok(())
}

#[test]
fn an_input_channel_without_frames_shows_dashes_under_a_running_path() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.microphones.stall(true));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_microphones_page(&mut bench)?;
    bench.voice([8_000, 8_000]);
    bench.advance_us(2_100_000)?;
    assert!(rig.input.runs());
    assert!(
        bench.frames.last()
            == Some(&microphones_frame(MicrophoneReading {
                path: Some(CodecPath::Running),
                peaks: [None, None],
            })?),
        "a second without frames shows dashes, apart from a silent second"
    );
    Ok(())
}

#[test]
fn microphone_readings_under_another_view_draw_no_frame() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_microphones_page(&mut bench)?;
    bench.advance_us(1_300_000)?;
    bench.press(Key::Power)?;
    bench.advance_us(1_300_000)?;
    let frames = bench.frames.len();
    bench.voice([12_000, 12_000]);
    bench.advance_us(5_000_000)?;
    assert_eq!(
        bench.frames.len(),
        frames,
        "a closed page reads nothing and draws nothing"
    );
    Ok(())
}

#[test]
fn a_silent_controller_leaves_the_input_path_to_the_microphones_page() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.controller.silence(true));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_microphones_page(&mut bench)?;
    bench.advance_us(300_000)?;
    assert!(
        rig.input.runs(),
        "the restart pause of the controller serves the ask"
    );
    Ok(())
}

/// The reads of the sampler in a second, one every period.
const SAMPLER_RATE: u32 = 1_000_000 / KNOB_SAMPLE_US;
/// The fewest free bytes of the main stack that the cases give the program.
const STACK_FREE: u32 = 49_112;

/// Opens the program page, the last row of the device list, from the layer view of the built-in profile.
fn open_the_program_page(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Device)?;
    bench.press(Key::Boot)?;
    for _ in 0..4 {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    bench.press(Key::Boot)
}

/// The frame of the program sheet as the panel takes it in the first minute.
fn program_frame(reading: ProgramReading) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    ProgramSheet { reading }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

/// The reading of a program whose every part started, at the rate of the sampler, after one start of the panel.
const fn steady(lost: u32, repairs: u32) -> ProgramReading {
    ProgramReading {
        start: Some(ProgramStart::STARTED),
        read_rate: Some(SAMPLER_RATE),
        lost,
        repairs,
        panel_starts: 1,
        stack_free: Some(STACK_FREE),
    }
}

#[test]
fn the_program_page_shows_the_start_and_the_counters_of_the_program() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.program.stack(Some(STACK_FREE)));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    rig.program.lose(3);
    rig.program.repair(1);
    open_the_program_page(&mut bench)?;
    bench.advance_us(2_100_000)?;
    assert!(
        bench.frames.last() == Some(&program_frame(steady(3, 1))?),
        "the sheet shows the start, the rate of the sampler, and the counters"
    );
    Ok(())
}

#[test]
fn the_program_page_names_each_part_that_failed_to_start() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| {
        rig.program.fail(Part::Guard);
        rig.program.fail(Part::Stream);
        rig.program.stack(Some(STACK_FREE));
    });
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_program_page(&mut bench)?;
    bench.advance_us(2_100_000)?;
    let failed = ProgramReading {
        start: Some(ProgramStart {
            guard: false,
            stream: false,
            ..ProgramStart::STARTED
        }),
        ..steady(0, 0)
    };
    assert!(bench.frames.last() == Some(&program_frame(failed)?));
    Ok(())
}

#[test]
fn a_stall_keeps_the_read_rate_of_the_program_page() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.program.stack(Some(STACK_FREE)));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_program_page(&mut bench)?;
    bench.advance_us(2_100_000)?;
    assert!(bench.frames.last() == Some(&program_frame(steady(0, 0))?));
    // The frame of the next reading holds the thread past the second after that reading, so the reading after it comes late.
    rig.panel.stall(1_250_000);
    rig.program.lose(3);
    bench.advance_us(4_000_000)?;
    assert!(
        bench.frames.last() == Some(&program_frame(steady(3, 0))?),
        "a late reading divides the reads by the whole time since the reading before"
    );
    Ok(())
}

#[test]
fn a_panel_that_starts_again_counts_one_more_start_on_the_program_page() -> io::Result<()> {
    bench!(rig, bench, DESK, |rig| rig.program.stack(Some(STACK_FREE)));
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    open_the_program_page(&mut bench)?;
    bench.advance_us(2_100_000)?;
    rig.panel.refuse_frames(1);
    rig.program.lose(1);
    bench.advance_us(1_000_000 + RESTART_US + panel_start_us() + FIRST_FRAME_US + 1_000_000)?;
    assert!(
        bench.frames.last()
            == Some(&program_frame(ProgramReading {
                panel_starts: 2,
                ..steady(1, 0)
            })?),
        "the refused frame started the panel a second time"
    );
    Ok(())
}

#[test]
fn program_readings_under_another_view_draw_no_frame() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US + 1_000_000)?;
    let frames = bench.frames.len();
    for _ in 0..5 {
        rig.program.lose(1);
        rig.program.repair(1);
        bench.advance_us(1_000_000)?;
    }
    assert_eq!(
        bench.frames.len(),
        frames,
        "readings that change under the layer view draw nothing"
    );
    Ok(())
}

/// The frame of a drawing as the panel takes it upright at the middle offset.
fn drawn_frame(draw: impl FnOnce(&mut Canvas<'_>)) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    draw(&mut canvas);
    Ok(canvas
        .turned_pixels(Rotation::Upright, Shift::MIDDLE)
        .flat_map(u16::to_le_bytes)
        .collect())
}

/// The dial of the host in the cases, from 0 to 100 at a value.
fn lamp(value: i16) -> io::Result<Dial> {
    Dial::new(b"Lamp", 0, 100, value).map_err(|fault| io::Error::other(format!("{fault:?}")))
}

fn dial_frame(value: i16) -> io::Result<Vec<u8>> {
    let dial = lamp(value)?;
    drawn_frame(|canvas| DialView { dial }.draw(canvas))
}

/// The message of a host that shows a dial between two bounds at a value.
fn dial_message(label: &[u8], lowest: i16, highest: i16, value: i16) -> io::Result<Message<'_>> {
    Ok(Message::Dial {
        lowest,
        highest,
        value,
        label: DialLabel::new(label).ok_or_else(|| io::Error::other("the label fits the link"))?,
    })
}

/// Shows the dial of the cases at a value on the volume layer of a linked bench.
fn show_lamp(bench: &mut Bench<'_>, value: i16) -> io::Result<()> {
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&dial_message(b"Lamp", 0, 100, value)?)
}

fn home_frame() -> io::Result<Vec<u8>> {
    layer_frame(&DESK, DESK.home(), Icon::VolumeUp)
}

#[test]
fn a_host_dial_replaces_the_layer_view_and_each_detent_and_tap_reaches_the_host() -> io::Result<()>
{
    bench!(_rig, bench, DESK);
    show_lamp(&mut bench, 30)?;
    assert_eq!(bench.host_heard(), [payload(&Message::Shown)]);
    assert!(
        bench.frames.last() == Some(&dial_frame(30)?),
        "the dial replaces the layer view"
    );
    let sent = bench.sent.len();
    bench.detent(Turn::Clockwise)?;
    bench.advance_us(100_000)?;
    assert!(bench.frames.last() == Some(&dial_frame(31)?));
    bench.rest(CENTER, 60_000)?;
    bench.lift()?;
    bench.advance_us(100_000)?;
    assert_eq!(
        bench.host_heard(),
        [
            payload(&Message::Shown),
            payload(&Message::Turned {
                clockwise: true,
                value: 31
            }),
            payload(&Message::Tapped { value: 31 }),
        ]
    );
    assert_eq!(
        bench.sent.len(),
        sent,
        "the bindings of the volume layer send nothing"
    );
    Ok(())
}

#[test]
fn the_power_key_closes_the_host_dial_and_the_host_hears_it() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    show_lamp(&mut bench, 30)?;
    bench.press(Key::Power)?;
    assert_eq!(
        bench.host_heard(),
        [payload(&Message::Shown), payload(&Message::Closed)]
    );
    assert!(bench.frames.last() == Some(&home_frame()?));
    Ok(())
}

#[test]
fn a_departure_of_the_program_closes_the_host_dial() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    show_lamp(&mut bench, 30)?;
    bench.host(Incoming::Leave)?;
    assert!(
        bench.frames.last() == Some(&home_frame()?),
        "the layer view returns"
    );
    bench.host(Incoming::Arrive)?;
    bench.advance_us(100_000)?;
    assert_eq!(
        bench.host_heard(),
        [payload(&Message::Shown)],
        "no program hears of the close"
    );
    Ok(())
}

#[test]
fn a_dial_that_the_core_refuses_comes_back_refused_and_changes_no_view() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.host(Incoming::Arrive)?;
    let frames = bench.frames.len();
    bench.host_sends(&dial_message(b"Lamp", 10, 5, 7)?)?;
    bench.host_sends(&dial_message(&[b'L', 0x7F], 0, 100, 7)?)?;
    bench.host_sends(&dial_message(b"Lamp", 0, 100, 101)?)?;
    let refusal = refused(Kind::Dial, Refusal::Dial);
    assert_eq!(
        bench.host_heard(),
        [refusal.clone(), refusal.clone(), refusal]
    );
    assert_eq!(bench.frames.len(), frames, "no dial shows");
    Ok(())
}

#[test]
fn a_host_value_and_a_host_close_change_the_dial_without_a_reply() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    show_lamp(&mut bench, 30)?;
    bench.host_sends(&Message::Set { value: 55 })?;
    assert!(bench.frames.last() == Some(&dial_frame(55)?));
    bench.host_sends(&Message::Set { value: 500 })?;
    assert!(
        bench.frames.last() == Some(&dial_frame(100)?),
        "a value past the bounds takes the nearer bound"
    );
    bench.host_sends(&Message::Close)?;
    assert!(bench.frames.last() == Some(&home_frame()?));
    assert_eq!(bench.host_heard(), [payload(&Message::Shown)]);
    Ok(())
}

/// The frame of a gauges message of a host of labels and percentages.
fn gauges_message(gauges: &[(&[u8], u8)], out: &mut [u8]) -> io::Result<Vec<u8>> {
    let list: Vec<HostGauge<'_>> = gauges
        .iter()
        .map(|(label, percent)| HostGauge {
            label,
            percent: HostLevel::new(*percent).unwrap_or(HostLevel::FULL),
        })
        .collect();
    let gauges =
        GaugeList::write(&list, out).ok_or_else(|| io::Error::other("the gauges fit the link"))?;
    Ok(framed(&Message::Gauges { gauges }))
}

/// The gauges of the core for labels and percentages.
fn core_gauges(gauges: &[(&[u8], u8)]) -> io::Result<Gauges> {
    let list: Option<Vec<Gauge>> = gauges
        .iter()
        .map(|(label, percent)| Gauge::new(label, *percent))
        .collect();
    list.and_then(|list| Gauges::new(&list))
        .ok_or_else(|| io::Error::other("the gauges are valid"))
}

fn gauges_frame(gauges: HostGauges) -> io::Result<Vec<u8>> {
    drawn_frame(|canvas| GaugesSheet { gauges }.draw(canvas))
}

/// Opens the gauges sheet from the layer view through the last row of the tool list.
fn open_gauges(bench: &mut Bench<'_>) -> io::Result<()> {
    open_row(bench, SystemRow::Tools)?;
    bench.press(Key::Boot)?;
    for _ in 1..ToolRow::ALL.len() {
        bench.detent(Turn::Clockwise)?;
    }
    bench.press(Key::Boot)
}

const LOAD: [(&[u8], u8); 2] = [(b"CPU", 37), (b"Memory", 70)];

#[test]
fn host_gauges_show_on_the_gauges_sheet_and_a_departure_marks_them() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    // The row Gauges waits for the first gauges of a host.
    bench.host(Incoming::Arrive)?;
    let mut out = [0; 64];
    bench.host(Incoming::Bytes(gauges_message(&LOAD, &mut out)?))?;
    bench.advance_us(1_100_000)?;
    open_gauges(&mut bench)?;
    let given = core_gauges(&LOAD)?;
    assert!(
        bench.frames.last() == Some(&gauges_frame(HostGauges::Live(given))?),
        "the sheet shows the gauges of the host"
    );
    bench.host(Incoming::Leave)?;
    bench.advance_us(1_100_000)?;
    assert!(
        bench.frames.last() == Some(&gauges_frame(HostGauges::Left(given))?),
        "the sheet marks the gauges of a host that left"
    );
    assert_eq!(bench.host_heard(), NOTHING, "gauges take no reply");
    Ok(())
}

#[test]
fn host_gauges_under_the_layer_view_draw_no_frame() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US + 1_000_000)?;
    bench.host(Incoming::Arrive)?;
    let frames = bench.frames.len();
    for percent in [10, 20, 30] {
        let mut out = [0; 64];
        bench.host(Incoming::Bytes(gauges_message(
            &[(b"CPU", percent)],
            &mut out,
        )?))?;
        bench.advance_us(1_000_000)?;
    }
    assert_eq!(
        bench.frames.len(),
        frames,
        "gauges that change under the layer view draw nothing"
    );
    Ok(())
}

#[test]
fn a_gauge_label_that_the_core_refuses_comes_back_refused_and_keeps_no_gauge() -> io::Result<()> {
    bench!(_rig, bench, DESK);
    bench.link(true)?;
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    bench.host(Incoming::Arrive)?;
    let mut out = [0; 64];
    bench.host(Incoming::Bytes(gauges_message(
        &[(b"CPU", 37), (&[b'M', 0x7F], 70)],
        &mut out,
    )?))?;
    bench.advance_us(1_100_000)?;
    assert_eq!(bench.host_heard(), [refused(Kind::Gauges, Refusal::Gauge)]);
    open_row(&mut bench, SystemRow::Tools)?;
    bench.press(Key::Boot)?;
    for _ in 0..ToolRow::ALL.len() {
        bench.detent(Turn::Clockwise)?;
        bench.advance_us(200_000)?;
    }
    assert!(
        bench.frames.last() == Some(&tool_list_frame(ToolRow::Tool(Tool::Alarm), false)?),
        "the tool list keeps no row for the gauges of the refused message"
    );
    Ok(())
}

/// The frame of the tool list with one row highlighted, with the row `Gauges` when a host gave gauges.
fn tool_list_frame(chosen: ToolRow, gauges: bool) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    ToolList {
        chosen,
        holdings: Holdings {
            gauges,
            credentials: false,
        },
    }
    .draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

#[test]
fn a_slow_card_leaves_keys_and_the_host_responsive() -> io::Result<()> {
    bench!(rig, bench, DESK);
    bench.advance_us(panel_start_us() + FIRST_FRAME_US)?;
    rig.card.hold(true);
    rig.card.set(READY_CARD);
    open_card_sheet(&mut bench)?;
    bench.advance_us(200_000)?;
    assert!(bench.frames.last() == Some(&card_frame(None)?));
    bench.host(Incoming::Arrive)?;
    bench.host_sends(&Message::Hello)?;
    assert_eq!(
        bench.host_heard(),
        [welcome(0, [true, false, false, false])]
    );
    bench.press(Key::Boot)?;
    assert_eq!(rig.card.checks(), 2);
    rig.card.hold(false);
    bench.advance_us(200_000)?;
    assert!(bench.frames.last() == Some(&card_frame(Some(READY_CARD))?));
    Ok(())
}

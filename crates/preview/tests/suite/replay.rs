use device_core::{
    binding::{Action, Layer, Name, Profile, Trigger},
    diagnostics::{ProgramReading, ProgramStart},
    midi::{Channel, Controller, Encoding, MidiAction},
    power::{Battery, Charge, StateOfCharge},
    registry::DESK,
    settings::{Home, RECORD_BYTES, Setting, Settings, encode},
    system::{DeviceRow, Radios, ReportHost, SettingsRow, SystemRow, SystemRows},
    update,
    wifi::{self, Credentials, Passphrase, Ssid},
};
use device_preview::{
    board::{Bench, FRAME_BYTES, Incoming, canvas},
    replay::{NoFrame, OUTPUTS, Recording, digest, play, replay, session, take},
    script::parse,
};
use device_ui::{
    canvas::{Canvas, PIXELS},
    screen::{BatteryView, ProgramSheet},
};
use host_link::message::{CHUNK_LIMIT, CredentialsRecord, ImageChunk, Message};
use p4knob_bsp::timing::KNOB_SAMPLE_US;
use std::io;

fn record(script: &str) -> io::Result<Recording> {
    let steps = parse(script).map_err(io::Error::other)?;
    replay(&DESK, &steps)
}

fn record_of(script: &str) -> io::Result<String> {
    Ok(record(script)?.log())
}

fn lines<'a>(log: &'a str, kind: &str) -> Vec<&'a str> {
    log.lines()
        .filter(|line| line.split(' ').nth(1) == Some(kind))
        .collect()
}

#[test]
fn the_log_holds_each_report_with_its_time_and_the_bytes_that_the_host_took() -> io::Result<()> {
    let recording = record("link up\nwait 600\nturn cw\n")?;
    assert_eq!(
        lines(&recording.log(), "report"),
        [
            "0 report 1 0000000000000000",
            "0 report 2 0000",
            "0 report 3 0000000000",
            "602000 report 2 e900",
            "602000 report 2 0000",
        ]
    );
    Ok(())
}

#[test]
fn the_log_holds_each_report_that_the_radio_took_and_none_for_the_absent_usb_link() -> io::Result<()>
{
    let log = record("radio up\nwait 600\nturn cw\n")?.log();
    assert_eq!(
        lines(&log, "radio"),
        [
            "0 radio 1 1 0000000000000000",
            "0 radio 1 2 0000",
            "0 radio 1 3 0000000000",
            "602000 radio 1 2 e900",
            "602000 radio 1 2 0000",
        ]
    );
    assert_eq!(lines(&log, "report"), Vec::<&str>::new());
    Ok(())
}

#[test]
fn the_log_holds_each_drive_of_the_motor_with_its_time() -> io::Result<()> {
    let opened = open_values(Setting::Haptics)?;
    let recording = record(&format!(
        "link up\nwait 600\n{opened}turn cw 2\npress boot\npress power\npress power\nwait 600\nturn cw\nwait 100\n"
    ))?;
    let log = recording.log();
    let motor = lines(&log, "motor");
    assert_eq!(motor.first(), Some(&"0 motor coast"));
    let last: Vec<(u64, &str)> = motor
        .get(motor.len().saturating_sub(3)..)
        .unwrap_or_default()
        .iter()
        .filter_map(|line| {
            let mut parts = line.split(' ');
            Some((parts.next()?.parse().ok()?, parts.nth(1)?))
        })
        .collect();
    let spun = last.first().map_or(0, |(at, _)| *at);
    assert_eq!(
        last,
        [
            (spun, "spin"),
            (spun + 35_000, "brake"),
            (spun + 50_000, "coast")
        ],
        "the detent on the layer drives one medium pulse: {motor:?}"
    );
    Ok(())
}

fn open_values(setting: Setting) -> io::Result<String> {
    let turns = |place: usize| {
        if place == 0 {
            String::new()
        } else {
            format!("turn cw {place}\n")
        }
    };
    let row = if setting.home() == Home::Display {
        SettingsRow::Display
    } else {
        SettingsRow::Setting(setting)
    };
    let place = SystemRows::of(&DESK, Radios::BOTH, ReportHost::Present)
        .position(SystemRow::Settings)
        .ok_or_else(|| io::Error::other("the profile lacks the settings row"))?;
    let listed = SettingsRow::ALL
        .iter()
        .position(|listed| *listed == row)
        .ok_or_else(|| io::Error::other("the settings list lacks the row"))?;
    let mut script = format!(
        "press power\n{}press boot\n{}press boot\n",
        turns(place),
        turns(listed)
    );
    if setting.home() == Home::Display {
        let listed = Setting::DISPLAY
            .iter()
            .position(|listed| *listed == setting)
            .ok_or_else(|| io::Error::other("the display list lacks the setting"))?;
        script.push_str(&format!("{}press boot\n", turns(listed)));
    }
    Ok(script)
}

fn untimed<'a>(log: &'a str, kind: &str) -> Vec<&'a str> {
    lines(log, kind)
        .into_iter()
        .filter_map(|line| line.split_once(' ').map(|(_, rest)| rest))
        .collect()
}

#[test]
fn the_log_holds_each_brightness_that_the_panel_takes_from_its_start_on() -> io::Result<()> {
    let opened = open_values(Setting::Brightness)?;
    let recording = record(&format!(
        "link up\nwait 600\n{opened}turn cw\npress power\n"
    ))?;
    let log = recording.log();
    assert_eq!(
        untimed(&log, "brightness"),
        ["brightness 153", "brightness 204", "brightness 153"]
    );
    let first_frame = lines(&log, "frame")
        .first()
        .and_then(|line| line.split(' ').next())
        .ok_or_else(|| io::Error::other("the log holds no frame"))?;
    let start = lines(&log, "brightness")
        .first()
        .and_then(|line| line.split(' ').next())
        .ok_or_else(|| io::Error::other("the log holds no brightness"))?;
    assert!(
        start.parse::<u64>().ok() < first_frame.parse::<u64>().ok(),
        "the panel has to take its first brightness before its first frame"
    );
    Ok(())
}

#[test]
fn the_log_holds_each_record_that_the_store_takes() -> io::Result<()> {
    let opened = open_values(Setting::Brightness)?;
    let recording = record(&format!("link up\nwait 600\n{opened}turn cw\npress boot\n"))?;
    let mut bytes = [0; RECORD_BYTES];
    encode(&Setting::Brightness.with(Settings::DEFAULT, 3), &mut bytes)
        .map_err(|fault| io::Error::other(format!("{fault:?}")))?;
    let record: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(
        untimed(&recording.log(), "store"),
        [format!("store {record}")]
    );

    let unkept = record_of(&format!(
        "link up\nwait 600\n{opened}turn cw\npress power\n"
    ))?;
    assert_eq!(untimed(&unkept, "store"), [""; 0]);
    Ok(())
}

#[test]
fn the_log_names_each_frame_by_its_digest() -> io::Result<()> {
    let recording = record("link up\nwait 600\npress boot\n")?;
    let log = recording.log();
    let frames = lines(&log, "frame");
    assert_eq!(frames.len(), 2);
    let last = frames
        .last()
        .and_then(|line| line.rsplit(' ').next())
        .ok_or_else(|| io::Error::other("the log holds no frame"))?;
    assert_eq!(last, digest(recording.frame().map_err(io::Error::other)?));
    assert_eq!(last.len(), 64);
    assert!(frames[0] != frames[1], "two layers have to show two frames");
    Ok(())
}

#[test]
fn every_line_of_a_log_starts_with_a_time_and_a_listed_output() -> io::Result<()> {
    let dimmed = record(&format!(
        "link up\nwait 600\nturn cw\ntap 233 233\n{}turn cw\npress boot\nwait 121000\nturn cw\nwait 100\n",
        open_values(Setting::Brightness)?
    ))?
    .log();
    let sounded = record(&format!(
        "link up\nwait 600\n{}turn cw\nwait 300\nturn ccw\nwait 500\n",
        open_values(Setting::Sound)?
    ))?
    .log();
    let listened = record(
        "link up\nwait 600\npress power\nturn cw 3\nwait 200\npress boot\nturn cw 3\nwait 200\npress boot\nvoice 1000 2000\nwait 300\npress power\nwait 300\n",
    )?
    .log();
    assert_eq!(
        lines(&listened, "input")
            .iter()
            .filter_map(|line| line.rsplit(' ').next())
            .collect::<Vec<_>>(),
        ["on", "off"]
    );
    let wireless = SystemRows::of(&DESK, Radios::BOTH, ReportHost::Present)
        .position(SystemRow::Wireless)
        .ok_or_else(|| io::Error::other("the built-in profile lists the wireless row"))?;
    let radioed = record(&format!(
        "radio up\nwait 600\nturn cw\npress power\nturn cw {wireless}\nwait 200\npress boot\npress boot\nturn cw\nwait 200\npress boot\nwait 200\nconsole wifi status\nconsole broker broker.home\nconsole broker forget\n"
    ))?
    .log();
    assert_eq!(untimed(&radioed, "pair"), ["pair 1"]);
    let hosted = record(
        "host up\nwait 600\ndial show 0 100 30 Lamp\nturn cw\npress power\ngauges CPU 37\nwait 1100\nhost down\nwait 100\n",
    )?
    .log();
    let mut kinds: Vec<&str> = Vec::new();
    for log in [&dimmed, &sounded, &listened, &radioed, &hosted] {
        assert!(log.ends_with('\n'));
        let mut previous = 0;
        for line in log.lines() {
            let mut words = line.split(' ');
            let at: u64 = words
                .next()
                .and_then(|word| word.parse().ok())
                .ok_or_else(|| io::Error::other(format!("no time in {line:?}")))?;
            assert!(at >= previous, "{line:?} moves back in time");
            previous = at;
            let kind = words.next().unwrap_or_default();
            assert!(OUTPUTS.contains(&kind), "{line:?}");
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
    }
    assert_eq!(
        lines(&sounded, "amplifier")
            .iter()
            .filter_map(|line| line.rsplit(' ').next())
            .collect::<Vec<_>>(),
        ["on", "off"]
    );
    let sounds = lines(&sounded, "sound");
    assert_eq!(sounds.len(), 2, "{sounded}");
    assert!(sounds[0].ends_with(" sound starts"), "{sounds:?}");
    assert!(sounds[1].ends_with(" sound ends 96 2000"), "{sounds:?}");
    kinds.sort_unstable();
    let built_in: Vec<&str> = OUTPUTS
        .iter()
        .copied()
        .filter(|kind| !["midi", "credentials", "update", "wifi", "time", "mqtt"].contains(kind))
        .collect();
    assert_eq!(
        kinds, built_in,
        "the built-in profile binds no MIDI action, and no script carries credentials, their joins, a client of a broker, or images over the serial channel"
    );
    let steps = parse("link up\nwait 600\nturn cw\n").map_err(io::Error::other)?;
    let mixed = replay(&mixer(), &steps)?.log();
    let packets = lines(&mixed, "midi");
    assert_eq!(packets.len(), 1, "{mixed}");
    assert!(
        packets.iter().all(|line| line.ends_with(" midi 0bb91041")),
        "{packets:?}"
    );
    Ok(())
}

#[test]
fn a_dial_line_shows_each_message_of_the_dial_that_the_device_sends_to_the_program()
-> io::Result<()> {
    let log = record_of(
        "host up\nwait 600\ndial show 0 100 30 Lamp\nturn cw\ntap 233 233\npress power\nwait 100\n",
    )?;
    assert_eq!(
        untimed(&log, "dial"),
        [
            "dial shown",
            "dial turned cw 31",
            "dial tapped 31",
            "dial closed"
        ]
    );
    let refused = record_of("host up\nwait 600\ndial show 5 5 5 Lamp\nwait 100\n")?;
    assert_eq!(untimed(&refused, "dial"), ["dial refused"]);
    let unheard = record_of("wait 600\ndial show 0 100 30 Lamp\nturn ccw\nwait 100\n")?;
    assert_eq!(
        untimed(&unheard, "dial"),
        Vec::<&str>::new(),
        "a dial before a program arrives goes nowhere"
    );
    Ok(())
}

#[test]
fn a_gauges_line_shows_the_gauges_that_the_device_holds_and_marks_a_host_that_left()
-> io::Result<()> {
    let log =
        record_of("host up\nwait 600\ngauges CPU 37 Memory 70\nwait 100\nhost down\nwait 100\n")?;
    assert_eq!(
        untimed(&log, "gauges"),
        [
            "gauges live CPU 37 Memory 70",
            "gauges left CPU 37 Memory 70"
        ]
    );
    let refused = record_of("host up\nwait 600\ngauges Café 10\nwait 100\n")?;
    assert_eq!(untimed(&refused, "gauges"), ["gauges refused"]);
    Ok(())
}

fn mixer() -> Profile {
    let label = |text| Name::new(text).unwrap_or_else(|| unreachable!("test names are valid"));
    let layer = Layer::new(label("Mixer"))
        .with_channel(Channel::new(10).unwrap_or_else(|| unreachable!("10 is a channel")))
        .bind(
            Trigger::Clockwise,
            Action::Midi(MidiAction::Relative {
                controller: Controller::new(16)
                    .unwrap_or_else(|| unreachable!("16 is a controller")),
                encoding: Encoding::BinaryOffset,
            }),
        );
    Profile::new(label("Mixer"), &[layer], &[], 0)
        .unwrap_or_else(|fault| unreachable!("the mixer profile is valid: {fault:?}"))
}

#[test]
fn two_replays_of_one_script_give_the_same_log_and_the_same_frame() -> io::Result<()> {
    let script = "link up\nwait 600\nturn cw 2\ntap 233 233\npress boot\nswipe 366 233 100 233 150\nwait 400\n";
    let first = record(script)?;
    let second = record(script)?;
    assert!(lines(&first.log(), "report").len() > 3);
    assert_eq!(first.log(), second.log());
    assert!(first.frame() == second.frame());
    assert!(first == second);
    Ok(())
}

#[test]
fn outputs_taken_from_a_session_come_once_and_leave_the_bench_empty() -> io::Result<()> {
    let steps = |script| parse(script).map_err(io::Error::other);
    session(&DESK, |bench| {
        assert_eq!(bench.now_us(), 0);
        play(bench, &steps("link up\nwait 600\n")?)?;
        assert_eq!(bench.now_us(), 600_000);
        let first = take(bench)?;
        assert_eq!(lines(&first.lines.join("\n"), "report").len(), 3);
        assert_eq!(lines(&first.lines.join("\n"), "frame").len(), 1);
        assert_eq!(first.frame.as_ref().map(Vec::len), Some(FRAME_BYTES));
        assert!(bench.frames.is_empty() && bench.outputs.is_empty());
        let second = take(bench)?;
        assert!(second.lines.is_empty() && second.frame.is_none());
        play(bench, &steps("turn cw\npress boot\n")?)?;
        let third = take(bench)?;
        assert_eq!(
            lines(&third.lines.join("\n"), "report"),
            ["602000 report 2 e900", "602000 report 2 0000"]
        );
        let shown = lines(&third.lines.join("\n"), "frame").len();
        assert_eq!((shown, third.frame.is_some()), (1, true));
        assert!(third.frame != first.frame);
        Ok(())
    })
}

#[test]
fn a_replay_that_ends_before_the_first_frame_holds_no_image() -> io::Result<()> {
    assert_eq!(record("wait 100\n")?.frame(), Err(NoFrame));
    assert_eq!(record("")?.frame(), Err(NoFrame));
    assert_eq!(
        record("link up\nwait 600\n")?.frame().map(<[u8]>::len),
        Ok(FRAME_BYTES)
    );
    Ok(())
}

#[test]
fn the_digest_of_a_frame_follows_its_bytes() {
    assert_eq!(
        digest(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(digest(&[0; 4]) != digest(&[0; 5]));
}

#[test]
fn a_missing_frame_names_its_cause_for_a_person() {
    assert_eq!(
        NoFrame.to_string(),
        "the replay ended before the panel showed a frame"
    );
}

const fn present(percent: u8, charge: Charge) -> Battery {
    match StateOfCharge::new(percent) {
        Some(level) => Battery::Present { level, charge },
        None => unreachable!(),
    }
}

fn battery_frame(battery: Battery) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    BatteryView { battery }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

#[test]
fn a_battery_line_sets_what_the_battery_view_shows() -> io::Result<()> {
    let steps = SystemRows::of(&DESK, Radios::BOTH, ReportHost::Present)
        .position(SystemRow::Device)
        .ok_or_else(|| io::Error::other("the built-in profile lists the device row"))?;
    let open = format!(
        "link up\nwait 600\npress power\nturn cw {steps}\nwait 200\npress boot\npress boot\n"
    );
    for (lines, battery) in [
        ("battery 64 charging", present(64, Charge::Charging)),
        ("battery 100 charged", present(100, Charge::Charged)),
        ("battery 30 discharging", present(30, Charge::Discharging)),
        ("battery 0 idle", present(0, Charge::Idle)),
        ("battery absent", Battery::Absent),
        (
            "battery absent\nwait 2100\nbattery 64 charging",
            present(64, Charge::Charging),
        ),
    ] {
        let recording = record(&format!("{open}{lines}\nwait 2100\n"))?;
        assert!(
            recording.frame().map_err(io::Error::other)? == battery_frame(battery)?,
            "{lines:?} has to show {battery:?}"
        );
    }
    Ok(())
}

fn program_frame(reading: ProgramReading) -> io::Result<Vec<u8>> {
    let mut pixels = vec![0; PIXELS];
    let mut canvas = Canvas::new(canvas(&mut pixels)?);
    ProgramSheet { reading }.draw(&mut canvas);
    Ok(canvas.panel_pixels().flat_map(u16::to_le_bytes).collect())
}

#[test]
fn fail_and_lose_lines_set_what_the_program_page_shows() -> io::Result<()> {
    let steps = SystemRows::of(&DESK, Radios::BOTH, ReportHost::Present)
        .position(SystemRow::Device)
        .ok_or_else(|| io::Error::other("the built-in profile lists the device row"))?;
    let rows = DeviceRow::ALL
        .iter()
        .position(|row| *row == DeviceRow::Program)
        .ok_or_else(|| io::Error::other("the device list holds the program row"))?;
    let recording = record(&format!(
        "fail stream\nlose 7\nlink up\nwait 600\npress power\nturn cw {steps}\nwait 200\npress boot\nturn cw {rows}\nwait 200\npress boot\nwait 2100\n"
    ))?;
    assert!(
        recording.frame().map_err(io::Error::other)?
            == program_frame(ProgramReading {
                start: Some(ProgramStart {
                    stream: false,
                    ..ProgramStart::STARTED
                }),
                read_rate: Some(1_000_000 / KNOB_SAMPLE_US),
                lost: 7,
                repairs: 0,
                panel_starts: 1,
                stack_free: None,
            })?,
        "the simulator reads at the period of the sampler and holds no stack to measure"
    );
    Ok(())
}

const NETWORK: &[u8] = b"synthetic-net";
const PASSPHRASE: &[u8] = b"synthetic horse 9!";

fn faulted(fault: impl std::fmt::Debug) -> io::Error {
    io::Error::other(format!("{fault:?}"))
}

fn credentials_record(credentials: &Credentials) -> io::Result<Vec<u8>> {
    let mut record = vec![0; wifi::RECORD_CAPACITY];
    let length = wifi::encode(credentials, &mut record).map_err(faulted)?;
    record.truncate(length);
    Ok(record)
}

fn decimal(bytes: &[u8]) -> String {
    let numbers: Vec<String> = bytes.iter().map(u8::to_string).collect();
    numbers.join(", ")
}

fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn a_credentials_line_shows_the_lengths_of_what_the_store_kept_and_never_its_bytes()
-> io::Result<()> {
    let ssid = || Ssid::new(NETWORK).map_err(faulted);
    let passphrase = Passphrase::new(PASSPHRASE).map_err(faulted)?;
    let protected = credentials_record(&Credentials::protected(ssid()?, passphrase))?;
    let open = credentials_record(&Credentials::open(ssid()?))?;
    session(&DESK, |bench| {
        bench.host(Incoming::Arrive)?;
        for record in [&protected, &open] {
            let record = CredentialsRecord::new(record)
                .ok_or_else(|| io::Error::other("the record outgrows a message"))?;
            bench.host_sends(&Message::Credentials { record })?;
        }
        bench.host_sends(&Message::Forget)?;
        let log = take(bench)?.lines.join("\n");
        for secret in [NETWORK, PASSPHRASE] {
            let text = String::from_utf8_lossy(secret).into_owned();
            for shown in [text, hexadecimal(secret), decimal(secret)] {
                assert!(!log.contains(&shown), "{log}");
            }
        }
        assert_eq!(
            untimed(&log, "credentials"),
            [
                "credentials kept 13 18",
                "credentials kept 13 open",
                "credentials forgotten"
            ]
        );
        Ok(())
    })
}

#[test]
fn a_console_line_shows_each_reply_and_never_a_byte_of_the_typed_credentials() -> io::Result<()> {
    let script = format!(
        "console wifi join {}\\t{}\nconsole wifi status\nconsole wifi forget\nconsole\n",
        String::from_utf8_lossy(NETWORK),
        String::from_utf8_lossy(PASSPHRASE)
    );
    session(&DESK, |bench| {
        play(bench, &parse(&script).map_err(io::Error::other)?)?;
        let log = take(bench)?.lines.join("\n");
        for secret in [NETWORK, PASSPHRASE] {
            let text = String::from_utf8_lossy(secret).into_owned();
            for shown in [text, hexadecimal(secret), decimal(secret)] {
                assert!(!log.contains(&shown), "{log}");
            }
        }
        assert_eq!(
            untimed(&log, "console"),
            [
                "console wifi kept name=13 passphrase=18",
                "console wifi state=up failures=0 time=failed",
                "console wifi forgot"
            ],
            "an empty line gets no reply"
        );
        Ok(())
    })
}

#[test]
fn an_mqtt_line_shows_each_step_of_the_client_and_never_the_broker_fields() -> io::Result<()> {
    let script = format!(
        "console wifi join {}\\t{}\nconsole broker secret-host.example:1884\\thidden-user\\thidden-pass\nbroker down\nbroker up\nassistant online\nconsole broker forget\n",
        String::from_utf8_lossy(NETWORK),
        String::from_utf8_lossy(PASSPHRASE)
    );
    session(&DESK, |bench| {
        play(bench, &parse(&script).map_err(io::Error::other)?)?;
        let log = take(bench)?.lines.join("\n");
        for secret in [
            &b"secret-host"[..],
            b"hidden-user",
            b"hidden-pass",
            NETWORK,
            PASSPHRASE,
        ] {
            let text = String::from_utf8_lossy(secret).into_owned();
            for shown in [text, hexadecimal(secret), decimal(secret)] {
                assert!(!log.contains(&shown), "{log}");
            }
        }
        let steps = untimed(&log, "mqtt");
        let announcement = [
            "mqtt published homeassistant/device/p4knob-0a1b2c/config at-least-once plain {",
            "mqtt published p4knob/p4knob-0a1b2c/availability at-least-once retained online",
        ];
        let expected: [&str; 12] = [
            "mqtt started host=19 port=1884 user=11 password=11 client=p4knob-0a1b2c will=p4knob/p4knob-0a1b2c/availability status=homeassistant/status",
            "mqtt connected",
            announcement[0],
            announcement[1],
            "mqtt disconnected",
            "mqtt connected",
            announcement[0],
            announcement[1],
            announcement[0],
            announcement[1],
            "mqtt published p4knob/p4knob-0a1b2c/availability at-least-once retained offline",
            "mqtt stopped",
        ];
        assert_eq!(steps.len(), expected.len(), "{steps:#?}");
        for (step, start) in steps.iter().zip(expected) {
            assert!(step.starts_with(start), "{step} starts with {start}");
        }
        Ok(())
    })
}

#[test]
fn a_broker_line_shows_the_lengths_of_a_kept_broker_and_never_its_address_or_password()
-> io::Result<()> {
    let script = "console broker secret-host.example:1884\\thidden-user\\thidden-pass\nconsole broker other-host\nconsole broker forget\n";
    session(&DESK, |bench| {
        play(bench, &parse(script).map_err(io::Error::other)?)?;
        let log = take(bench)?.lines.join("\n");
        for secret in [
            &b"secret-host"[..],
            b"hidden-user",
            b"hidden-pass",
            b"other-host",
        ] {
            let text = String::from_utf8_lossy(secret).into_owned();
            for shown in [text, hexadecimal(secret), decimal(secret)] {
                assert!(!log.contains(&shown), "{log}");
            }
        }
        assert_eq!(
            untimed(&log, "broker"),
            [
                "broker kept host=19 port=1884 user=11 password=11",
                "broker kept host=10 port=1883 user=none password=none",
                "broker forgotten"
            ]
        );
        assert_eq!(
            untimed(&log, "console"),
            [
                "console broker kept host=19 port=1884 user=11 password=11",
                "console broker kept host=10 port=1883 user=none password=none",
                "console broker forgot"
            ]
        );
        Ok(())
    })
}

#[test]
fn a_wifi_line_shows_the_lengths_of_each_join_and_never_its_bytes() -> io::Result<()> {
    let passphrase = Passphrase::new(PASSPHRASE).map_err(faulted)?;
    let protected = credentials_record(&Credentials::protected(
        Ssid::new(NETWORK).map_err(faulted)?,
        passphrase,
    ))?;
    session(&DESK, |bench| {
        bench.surroundings().serve_time(1_794_832_496);
        bench.host(Incoming::Arrive)?;
        let record = CredentialsRecord::new(&protected)
            .ok_or_else(|| io::Error::other("the record outgrows a message"))?;
        bench.host_sends(&Message::Credentials { record })?;
        play(
            bench,
            &parse("network down\nwait 2000\nnetwork up\nwait 4000\n").map_err(io::Error::other)?,
        )?;
        bench.host_sends(&Message::Forget)?;
        let log = take(bench)?.lines.join("\n");
        for secret in [NETWORK, PASSPHRASE] {
            let text = String::from_utf8_lossy(secret).into_owned();
            for shown in [text, hexadecimal(secret), decimal(secret)] {
                assert!(!log.contains(&shown), "{log}");
            }
        }
        assert_eq!(
            untimed(&log, "wifi"),
            [
                "wifi join 13 18",
                "wifi join 13 18",
                "wifi join 13 18",
                "wifi join 13 18",
                "wifi leave"
            ],
            "the loss joins again at once, a failure waits, and the forget leaves"
        );
        let times = untimed(&log, "time");
        assert_eq!(times.len(), 2, "each joined link asks for the time at once");
        assert!(
            times.iter().all(|line| line.starts_with("time 179483")),
            "{times:?}"
        );
        Ok(())
    })
}

fn app_image(length: usize) -> Vec<u8> {
    let mut image = vec![0; length];
    image[0] = update::IMAGE_MAGIC;
    image[update::SEGMENT_COUNT_AT] = 1;
    image[update::CHIP_AT..update::CHIP_AT + 2].copy_from_slice(&update::ESP32P4.to_le_bytes());
    let length_at = update::HEADER_BYTES + update::SEGMENT_LENGTH_AT;
    let descriptor = u32::try_from(update::DESCRIPTOR_BYTES).unwrap_or(u32::MAX);
    image[length_at..length_at + 4].copy_from_slice(&descriptor.to_le_bytes());
    let magic_at = update::HEADER_BYTES + update::SEGMENT_HEADER_BYTES;
    image[magic_at..magic_at + 4].copy_from_slice(&update::DESCRIPTOR_MAGIC.to_le_bytes());
    image
}

fn send_image(bench: &mut Bench<'_>, image: &[u8]) -> io::Result<()> {
    for (index, bytes) in image.chunks(CHUNK_LIMIT).enumerate() {
        let bytes = ImageChunk::new(bytes)
            .ok_or_else(|| io::Error::other("the chunk outgrows a message"))?;
        let offset = u32::try_from(index * CHUNK_LIMIT).map_err(io::Error::other)?;
        bench.host_sends(&Message::Chunk { offset, bytes })?;
    }
    Ok(())
}

#[test]
fn an_update_line_shows_the_opened_length_each_write_and_the_outcome() -> io::Result<()> {
    session(&DESK, |bench| {
        bench.host(Incoming::Arrive)?;
        bench.host_sends(&Message::Update { length: 2400 })?;
        send_image(bench, &app_image(2400))?;
        bench.host_sends(&Message::Finish)?;
        bench.host_sends(&Message::Update { length: 600 })?;
        send_image(bench, &app_image(600))?;
        bench.host(Incoming::Leave)?;
        let log = take(bench)?.lines.join("\n");
        assert_eq!(
            untimed(&log, "update"),
            [
                "update opened 2400",
                "update wrote 2045",
                "update wrote 355",
                "update finished",
                "update boots",
                "update opened 600",
                "update wrote 600",
                "update abandoned"
            ]
        );
        Ok(())
    })
}

#[test]
fn a_tilt_of_a_still_device_lights_the_dark_panel() -> io::Result<()> {
    let dark = "link up\nwait 600\nwait 121000\n";
    assert_eq!(untimed(&record_of(dark)?, "pixels"), ["pixels off"]);
    assert_eq!(
        untimed(&record_of(&format!("{dark}tilt\nwait 200\n"))?, "pixels"),
        ["pixels off", "pixels on"]
    );
    Ok(())
}

#[test]
fn a_frame_limit_rejects_overflow_without_discarding_an_earlier_frame() -> io::Result<()> {
    session(&DESK, |bench| {
        bench.frame_limit = 1;
        bench.advance_us(600_000)?;
        assert_eq!(bench.frames.len(), 1);
        assert!(bench.link(true).is_err());
        let taken = take(bench)?;
        assert!(taken.frame.is_some());
        assert_eq!(
            taken
                .lines
                .iter()
                .filter(|line| line.contains(" frame "))
                .count(),
            1
        );
        bench.link(false)?;
        assert!(take(bench)?.frame.is_some());
        Ok(())
    })
}

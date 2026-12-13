use host_link::message::Offset;
use knobctl::{
    client::Welcome,
    daemon::{
        ConfigFault, Daemon, Deed, Load, Look, config, free_memory, front_app, front_asn,
        load_average, memory_pressure, processor_load, processors, utc_offset, volume_settings,
    },
};
use std::{num::NonZeroU32, time::Duration};

fn welcome(active: u8, filled: [bool; 4]) -> Welcome {
    Welcome {
        active,
        filled,
        firmware: "knob".to_owned(),
    }
}

#[test]
fn an_app_whose_slot_the_device_holds_empty_or_refuses_takes_the_default_slot() {
    let mut empty = daemon();
    empty.connected(&welcome(2, [true, false, true, false]));
    assert_eq!(
        empty.look(&look(Some("com.apple.Safari"), None)),
        [Deed::Select(0)],
        "an empty slot"
    );
    let mut refusing = daemon();
    refusing.connected(&welcome(0, [true, true, true, false]));
    assert_eq!(
        refusing.look(&look(Some("com.apple.Safari"), None)),
        [Deed::Select(1)]
    );
    refusing.refused(1);
    assert_eq!(
        refusing.look(&look(Some("com.apple.Safari"), None)),
        [Deed::Select(0)],
        "a refused slot"
    );
}

#[test]
fn a_reconnected_daemon_selects_nothing_that_the_welcome_names_as_active() {
    let mut reconnected = daemon();
    reconnected.connected(&welcome(1, [true, true, true, false]));
    assert_eq!(reconnected.look(&look(Some("com.apple.Safari"), None)), []);
}

const CONFIG: &str = r#"
default_slot = 0

[apps]
"com.apple.Safari" = 1
"com.microsoft.VSCode" = 2

[actions]
7 = ["shortcuts", "run", "Focus on"]
"#;

fn look(app: Option<&str>, volume: Option<(u8, bool)>) -> Look {
    Look {
        app: app.map(str::to_owned),
        volume,
        time: None,
        load: None,
        at: Duration::ZERO,
    }
}

fn timed(seconds: u64, minutes: i16) -> Look {
    Look {
        app: None,
        volume: None,
        time: Offset::new(minutes).map(|offset| (seconds, offset)),
        load: None,
        at: Duration::ZERO,
    }
}

fn loaded(at_ms: u64, load: Option<Load>) -> Look {
    Look {
        app: None,
        volume: None,
        time: None,
        load,
        at: Duration::from_millis(at_ms),
    }
}

fn gauges(deeds: &[Deed]) -> Vec<Load> {
    deeds
        .iter()
        .filter_map(|deed| {
            if let Deed::Gauges(load) = deed {
                Some(*load)
            } else {
                None
            }
        })
        .collect()
}

const LOAD: Load = Load {
    processor: 37,
    memory: 70,
};

#[test]
fn the_daemon_reads_the_load_after_a_greeting_and_then_once_for_each_interval_of_its_configuration()
{
    let Ok(read) = config("gauge_interval_s = 5\n") else {
        unreachable!("the configuration is valid");
    };
    let mut daemon = Daemon::new(read);
    daemon.connected(&welcome(0, [true; 4]));
    assert!(daemon.wants_load(Duration::ZERO), "after a greeting");
    assert_eq!(
        gauges(&daemon.look(&loaded(0, None))),
        [],
        "a look without a load sends no gauges"
    );
    assert!(
        daemon.wants_load(Duration::from_millis(500)),
        "a load that the daemon couldn't read leaves the gauges owed"
    );
    assert_eq!(gauges(&daemon.look(&loaded(500, Some(LOAD)))), [LOAD]);
    assert!(!daemon.wants_load(Duration::from_millis(5_499)));
    assert_eq!(
        gauges(&daemon.look(&loaded(1_000, Some(LOAD)))),
        [],
        "the interval decides, and a load within it sends nothing"
    );
    assert!(daemon.wants_load(Duration::from_millis(5_500)));
    assert_eq!(gauges(&daemon.look(&loaded(5_500, Some(LOAD)))), [LOAD]);
    daemon.forget();
    daemon.connected(&welcome(0, [true; 4]));
    assert!(
        daemon.wants_load(Duration::from_millis(6_000)),
        "a device that greets again takes the load at once"
    );
}

#[test]
fn a_configuration_takes_a_gauge_interval_from_a_second_to_an_hour_and_two_seconds_without_one() {
    assert_eq!(config("").map(|read| read.gauge_interval_s), Ok(2));
    assert_eq!(
        config("gauge_interval_s = 3600\n").map(|read| read.gauge_interval_s),
        Ok(3600)
    );
    assert_eq!(
        config("gauge_interval_s = 0\n"),
        Err(ConfigFault::Interval(0))
    );
    assert_eq!(
        config("gauge_interval_s = 3601\n"),
        Err(ConfigFault::Interval(3601))
    );
}

#[test]
fn the_readers_take_the_load_and_the_memory_that_this_mac_printed() {
    assert_eq!(load_average("{ 21.29 34.92 61.28 }\n"), Some(2129));
    let eighteen = processors("18\n");
    assert_eq!(eighteen.map(NonZeroU32::get), Some(18));
    let Some(eighteen) = eighteen else {
        unreachable!("the printed output holds its reading");
    };
    assert_eq!(
        processor_load(2129, eighteen),
        100,
        "a load past the processors holds at 100"
    );
    assert_eq!(free_memory("47\n"), Some(47));
    assert_eq!(memory_pressure(47), 53, "the memory that isn't free");
}

#[test]
fn the_readers_refuse_a_printed_form_without_its_reading() {
    assert_eq!(load_average("{ 0.5 0.40 0.30 }"), Some(50));
    assert_eq!(load_average("{ 3 2 1 }"), Some(300));
    for printed in [
        "",
        "{ }",
        "0.50 0.40 0.30",
        "{ x 0.40 0.30 }",
        "{ -1.00 0 0 }",
    ] {
        assert_eq!(load_average(printed), None, "{printed:?}");
    }
    assert_eq!(processors("0\n"), None);
    assert_eq!(processors("eighteen"), None);
    let one = NonZeroU32::MIN;
    assert_eq!(processor_load(50, one.saturating_add(1)), 25);
    assert_eq!(processor_load(0, one), 0);
    assert_eq!(free_memory("0"), Some(0));
    assert_eq!(free_memory("100\n"), Some(100));
    for printed in ["", "x", "-1", "101", "47%", "4 7", "256"] {
        assert_eq!(free_memory(printed), None, "{printed:?}");
    }
    assert_eq!(memory_pressure(0), 100, "no free memory");
    assert_eq!(memory_pressure(100), 0, "all memory free");
}

fn times(deeds: &[Deed]) -> Vec<(u64, i16)> {
    deeds
        .iter()
        .filter_map(|deed| {
            if let Deed::Time { seconds, offset } = deed {
                Some((*seconds, offset.minutes()))
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn the_offset_reader_takes_a_sign_with_hours_and_minutes_and_refuses_anything_else() {
    assert_eq!(utc_offset("+0900\n").map(Offset::minutes), Some(540));
    assert_eq!(utc_offset("-0330").map(Offset::minutes), Some(-210));
    assert_eq!(utc_offset("+0000").map(Offset::minutes), Some(0));
    for printed in [
        "0900", "+09:00", "+900", "+0960", "+1500", "-1300", "", "+09001", "++900", "+0a00",
    ] {
        assert_eq!(utc_offset(printed), None, "{printed:?}");
    }
}

#[test]
fn the_daemon_sends_the_time_after_a_greeting_an_hour_and_a_change_of_the_offset() {
    let mut daemon = daemon();
    daemon.connected(&welcome(0, [true; 4]));
    assert_eq!(
        times(&daemon.look(&timed(1_000, 540))),
        [(1_000, 540)],
        "after a greeting"
    );
    assert_eq!(
        times(&daemon.look(&timed(4_599, 540))),
        [],
        "within an hour"
    );
    assert_eq!(
        times(&daemon.look(&timed(4_600, 540))),
        [(4_600, 540)],
        "after an hour"
    );
    assert_eq!(
        times(&daemon.look(&timed(4_601, 600))),
        [(4_601, 600)],
        "after a change of the offset"
    );
    assert_eq!(
        times(&daemon.look(&timed(4_000, 600))),
        [(4_000, 600)],
        "after the Mac set its clock back"
    );
    daemon.forget();
    daemon.connected(&welcome(0, [true; 4]));
    assert_eq!(
        times(&daemon.look(&timed(4_001, 600))),
        [(4_001, 600)],
        "after a restart of the device"
    );
    assert_eq!(times(&daemon.look(&look(None, None))), [], "without a time");
}

fn daemon() -> Daemon {
    Daemon::new(config(CONFIG).unwrap_or_default())
}

#[test]
fn the_daemon_selects_once_for_each_change_of_the_frontmost_app() {
    let mut daemon = daemon();
    assert_eq!(
        daemon.look(&look(Some("com.apple.Safari"), None)),
        [Deed::Select(1)]
    );
    assert_eq!(daemon.look(&look(Some("com.apple.Safari"), None)), []);
    assert_eq!(
        daemon.look(&look(Some("com.microsoft.VSCode"), None)),
        [Deed::Select(2)]
    );
    assert_eq!(
        daemon.look(&look(Some("com.apple.Terminal"), None)),
        [Deed::Select(0)],
        "an app without a slot takes the default slot"
    );
    assert_eq!(daemon.look(&look(Some("com.apple.Finder"), None)), []);
    assert_eq!(
        daemon.look(&look(Some("com.apple.Safari"), None)),
        [Deed::Select(1)]
    );
    assert_eq!(
        daemon.look(&look(None, None)),
        [Deed::Select(0)],
        "an unknown frontmost app takes the default slot"
    );
}

#[test]
fn the_daemon_sends_each_change_of_the_volume_once_and_again_after_a_restart() {
    let mut daemon = daemon();
    assert_eq!(
        daemon.look(&look(None, Some((40, false)))),
        [
            Deed::Select(0),
            Deed::Volume {
                percent: 40,
                muted: false
            }
        ]
    );
    assert_eq!(daemon.look(&look(None, Some((40, false)))), []);
    assert_eq!(
        daemon.look(&look(None, Some((40, true)))),
        [Deed::Volume {
            percent: 40,
            muted: true
        }]
    );
    assert_eq!(
        daemon.look(&look(None, None)),
        [],
        "an unknown volume sends nothing"
    );
    daemon.forget();
    assert_eq!(
        daemon.look(&look(None, Some((40, true)))),
        [
            Deed::Select(0),
            Deed::Volume {
                percent: 40,
                muted: true
            }
        ],
        "a device that started again knows neither the slot nor the volume"
    );
}

#[test]
fn a_host_action_runs_the_command_of_its_number_alone() {
    let daemon = daemon();
    assert_eq!(
        daemon.action(7),
        Some(Deed::Run(Vec::from([
            "shortcuts".to_owned(),
            "run".to_owned(),
            "Focus on".to_owned()
        ])))
    );
    assert_eq!(daemon.action(8), None);
}

#[test]
fn a_configuration_with_a_slot_outside_the_device_or_a_faulty_command_is_refused() {
    assert_eq!(
        config("[apps]\n\"com.apple.Safari\" = 4\n"),
        Err(ConfigFault::Slot(4))
    );
    assert_eq!(config("default_slot = 9\n"), Err(ConfigFault::Slot(9)));
    assert_eq!(
        config("[actions]\n7 = []\n"),
        Err(ConfigFault::Command("7".to_owned()))
    );
    assert_eq!(
        config("[actions]\nfocus = [\"open\"]\n"),
        Err(ConfigFault::Action("focus".to_owned()))
    );
    assert!(matches!(config("slots = 3\n"), Err(ConfigFault::Syntax(_))));
}

#[test]
fn the_readers_take_the_outputs_of_the_macos_tools() {
    assert_eq!(front_asn("ASN:0x0-0x1d01d:\n"), Some("ASN:0x0-0x1d01d:"));
    assert_eq!(front_asn("\n"), None);
    assert_eq!(
        front_app("[ NULL ]  ASN:0x0-0x3b10b0d: (in front) \n    bundleID=\"com.apple.Safari\"\n"),
        Some("com.apple.Safari".to_owned())
    );
    assert_eq!(
        front_app("[ NULL ]  ASN:0x0-0x3b10b0d: (in front) \n"),
        None
    );
    assert_eq!(front_app("    bundleID=[ NULL ]\n"), None);
    assert_eq!(
        volume_settings(
            "output volume:44, input volume:50, alert volume:100, output muted:false\n"
        ),
        Some((44, false))
    );
    assert_eq!(
        volume_settings("output volume:100, input volume:50, alert volume:100, output muted:true"),
        Some((100, true))
    );
    assert_eq!(
        volume_settings(
            "output volume:missing value, input volume:missing value, alert volume:100, output muted:missing value"
        ),
        None
    );
}

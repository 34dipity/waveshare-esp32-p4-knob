use xtask::probe::{
    CONSOLE_PASSPHRASE, CONSOLE_REPLIES, DEVICE_STATUSES, DeviceFault, DeviceObservation,
    RadioStart, console_typing_due, device_settled, device_verdict,
};

const FUTURE_BOUND: u32 = 4096;

const COMPLETE: &str = "\
ESP-ROM:esp32p4-eco5-20250219
I (391) main_task: Calling app_main()
knob started boot_key_high=true power_key_high=false usb=false guard=true store=true stream=true
knob future bytes=2104 shared=1400
knob status reads=2950 waits=2 lost=0 main_stack_free=31200
knob status reads=4950 waits=3 lost=0 main_stack_free=30800
knob status reads=6950 waits=4 lost=0 main_stack_free=30776
knob image state=factory confirmed=no
console wifi kept name=12 passphrase=21
console wifi state=waiting failures=1 time=unsynced
console wifi forgot
console info version=0.1.0 slot=0
console line dropped: too long
console broker state=unset
knob radio failed: ESP_ERR_TIMEOUT
knob later reads=60950 waits=40 lost=0 main_stack_free=30700
";

fn replacing(line: &str, replacement: &str) -> String {
    assert!(COMPLETE.contains(line), "{line}");
    COMPLETE.replace(line, replacement)
}

fn without(line: &str) -> String {
    replacing(&format!("{line}\n"), "")
}

#[test]
fn a_complete_transcript_yields_the_observation() {
    assert_eq!(DEVICE_STATUSES, 3);
    assert_eq!(
        device_verdict(COMPLETE, FUTURE_BOUND),
        Ok(DeviceObservation {
            future_bytes: 2104,
            shared_bytes: 1400,
            reads: 6950,
            waits: 4,
            main_stack_free: 30776,
            boot_key_high: true,
            power_key_high: false,
            usb_started: false,
            guard_started: true,
            store_opened: true,
            radio: RadioStart::Failed("ESP_ERR_TIMEOUT".to_owned()),
            image: "factory".to_owned(),
        })
    );
}

#[test]
fn the_program_states_the_slot_state_of_its_image_after_the_statuses() {
    assert_eq!(
        device_verdict(
            &without("knob image state=factory confirmed=no"),
            FUTURE_BOUND
        ),
        Err(DeviceFault::NoImageState)
    );
    assert_eq!(
        device_verdict(&replacing(" confirmed=no", ""), FUTURE_BOUND),
        Err(DeviceFault::NoImageState),
        "the statement has to state whether the program confirmed the image"
    );
    assert_eq!(
        device_verdict(
            &replacing(
                "state=factory confirmed=no",
                "state=unverified confirmed=yes"
            ),
            FUTURE_BOUND
        )
        .map(|observation| observation.image),
        Ok("unverified".to_owned())
    );
}

#[test]
fn a_transcript_settles_with_its_last_status_or_a_crash() {
    assert!(device_settled(COMPLETE));
    assert!(!device_settled(&without(
        "knob status reads=6950 waits=4 lost=0 main_stack_free=30776"
    )));
    assert!(
        !device_settled(&without("console wifi forgot")),
        "the run waits for the last reply of the console"
    );
    assert!(!device_settled(""));
    assert!(device_settled(
        "knob started boot_key_high=true power_key_high=false usb=false guard=true store=true stream=true\nGuru Meditation Error: Core 0 panic'ed\n"
    ));
}

#[test]
fn a_crash_fails_before_any_other_fault() {
    let crashed = format!("{COMPLETE}abort() was called at PC 0x4ff00000 on core 0\n");
    assert_eq!(
        device_verdict(&crashed, FUTURE_BOUND),
        Err(DeviceFault::Crashed(
            "abort() was called at PC 0x4ff00000 on core 0".to_owned()
        ))
    );
}

#[test]
fn a_program_that_never_started_fails() {
    assert_eq!(
        device_verdict(
            &without(
                "knob started boot_key_high=true power_key_high=false usb=false guard=true store=true stream=true"
            ),
            FUTURE_BOUND
        ),
        Err(DeviceFault::NeverStarted)
    );
    assert_eq!(
        device_verdict(
            &replacing("boot_key_high=true", "boot_key_high=7"),
            FUTURE_BOUND
        ),
        Err(DeviceFault::NeverStarted)
    );
    assert_eq!(
        device_verdict(&replacing(" usb=false", ""), FUTURE_BOUND),
        Err(DeviceFault::NeverStarted),
        "the start has to state whether the USB port started"
    );
    assert_eq!(
        device_verdict(&replacing(" guard=true", ""), FUTURE_BOUND),
        Err(DeviceFault::NeverStarted),
        "the start has to state whether the guard of the system timer started"
    );
    assert_eq!(
        device_verdict(&replacing(" store=true", ""), FUTURE_BOUND),
        Err(DeviceFault::NeverStarted),
        "the start has to state whether the settings store opened"
    );
    assert_eq!(
        device_verdict(&replacing(" stream=true", ""), FUTURE_BOUND),
        Err(DeviceFault::NeverStarted),
        "the start has to state whether the stream of the speaker started"
    );
    assert_eq!(
        device_verdict(&replacing("usb=false", "usb=true"), FUTURE_BOUND)
            .map(|observation| observation.usb_started),
        Ok(true)
    );
}

#[test]
fn a_stream_that_never_started_fails() {
    assert_eq!(
        device_verdict(&replacing("stream=true", "stream=false"), FUTURE_BOUND),
        Err(DeviceFault::NoStream)
    );
    assert_eq!(
        device_verdict(
            &replacing("stream=true", "stream=false").replace("bytes=2104", "bytes=4097"),
            FUTURE_BOUND
        ),
        Err(DeviceFault::NoStream),
        "a stream that stands still fails before the size of the future"
    );
}

#[test]
fn the_future_and_its_shared_state_must_fit_together() {
    assert_eq!(
        device_verdict(&without("knob future bytes=2104 shared=1400"), FUTURE_BOUND),
        Err(DeviceFault::NoFuture)
    );
    assert_eq!(
        device_verdict(&replacing("bytes=2104", "bytes=2697"), FUTURE_BOUND),
        Err(DeviceFault::Future {
            bytes: 4097,
            bound: FUTURE_BOUND
        })
    );
    assert!(device_verdict(&replacing("bytes=2104", "bytes=2696"), FUTURE_BOUND).is_ok());
    for invalid in [
        "bytes=2104",
        "shared=1400",
        "bytes=2104 shared=none",
        "bytes=0 shared=1400",
        "bytes=2104 shared=0",
    ] {
        assert_eq!(
            device_verdict(&replacing("bytes=2104 shared=1400", invalid), FUTURE_BOUND),
            Err(DeviceFault::NoFuture),
            "{invalid}"
        );
    }
}

#[test]
fn a_second_boot_cannot_hide_a_missing_or_excessive_task_size() {
    for bad in [
        "knob future bytes=1 shared=4096",
        "knob future bytes=4294967295 shared=10",
        "knob future bytes=2104",
    ] {
        for log in [format!("{COMPLETE}{bad}\n"), format!("{bad}\n{COMPLETE}")] {
            assert!(device_verdict(&log, FUTURE_BOUND).is_err(), "{bad}");
        }
    }
}

#[test]
fn each_started_program_reports_one_pair_of_task_sizes() {
    let pair = "knob future bytes=2104 shared=1400";
    let missing = without(pair);
    assert!(device_verdict(&format!("{COMPLETE}{COMPLETE}"), FUTURE_BOUND).is_ok());
    for log in [
        format!("{COMPLETE}{missing}"),
        format!("{missing}{COMPLETE}"),
        format!("{COMPLETE}{pair}\n"),
        format!("{pair}\n{COMPLETE}"),
    ] {
        assert_eq!(
            device_verdict(&log, FUTURE_BOUND),
            Err(DeviceFault::NoFuture),
            "{log}"
        );
    }
}

#[test]
fn too_few_status_statements_fail() {
    assert_eq!(
        device_verdict(
            &without("knob status reads=6950 waits=4 lost=0 main_stack_free=30776"),
            FUTURE_BOUND
        ),
        Err(DeviceFault::FewStatuses { seen: 2 })
    );
    assert_eq!(
        device_verdict(
            &replacing("reads=4950 waits=3", "reads=x waits=3"),
            FUTURE_BOUND
        ),
        Err(DeviceFault::FewStatuses { seen: 2 })
    );
    assert_eq!(
        device_verdict(&replacing(" main_stack_free=30800", ""), FUTURE_BOUND),
        Err(DeviceFault::FewStatuses { seen: 2 })
    );
}

#[test]
fn a_read_count_that_stands_still_fails() {
    assert_eq!(
        device_verdict(&replacing("reads=6950", "reads=4950"), FUTURE_BOUND),
        Err(DeviceFault::ReadsStandStill {
            earlier: 4950,
            later: 4950
        })
    );
    assert_eq!(
        device_verdict(&replacing("reads=4950", "reads=2949"), FUTURE_BOUND),
        Err(DeviceFault::ReadsStandStill {
            earlier: 2950,
            later: 2949
        })
    );
}

#[test]
fn each_reply_of_the_console_has_to_appear() {
    for (line, reply) in [
        (
            "console wifi kept name=12 passphrase=21",
            CONSOLE_REPLIES[0],
        ),
        (
            "console wifi state=waiting failures=1 time=unsynced",
            CONSOLE_REPLIES[1],
        ),
        ("console wifi forgot", CONSOLE_REPLIES[2]),
    ] {
        assert_eq!(
            device_verdict(&without(line), FUTURE_BOUND),
            Err(DeviceFault::NoConsoleReply(reply)),
            "{line}"
        );
    }
}

#[test]
fn a_transcript_that_shows_the_typed_passphrase_fails() {
    let echoed = format!("{COMPLETE}wifi join emulated-net\t{CONSOLE_PASSPHRASE}\n");
    assert_eq!(
        device_verdict(&echoed, FUTURE_BOUND),
        Err(DeviceFault::ConsoleEcho)
    );
}

#[test]
fn the_console_typing_follows_the_statement_before_each_line() {
    let started = "knob started boot_key_high=true power_key_high=false usb=false guard=true store=true stream=true\n";
    assert_eq!(
        console_typing_due(started, 0),
        None,
        "the console waits for a status"
    );
    let status = format!("{started}knob status reads=2950 waits=2 lost=0 main_stack_free=31200\n");
    let join = console_typing_due(&status, 0);
    assert!(
        join.is_some_and(
            |line| line.starts_with("wifi join ") && line.ends_with(CONSOLE_PASSPHRASE)
        ),
        "{join:?}"
    );
    assert_eq!(
        console_typing_due(&status, 1),
        None,
        "the status line waits for the kept reply"
    );
    let kept = format!("{status}console wifi kept name=12 passphrase=21\n");
    assert_eq!(console_typing_due(&kept, 1), Some("wifi status"));
    let state = format!("{kept}console wifi state=joining failures=0 time=unsynced\n");
    assert_eq!(console_typing_due(&state, 2), Some("wifi forget"));
    assert_eq!(
        console_typing_due(COMPLETE, 6),
        None,
        "the plan ends after its last line"
    );
}

#[test]
fn the_start_of_the_radio_has_to_state_its_outcome() {
    assert_eq!(
        device_verdict(&without("knob radio failed: ESP_ERR_TIMEOUT"), FUTURE_BOUND),
        Err(DeviceFault::NoRadioOutcome)
    );
    assert_eq!(
        device_verdict(
            &replacing("knob radio failed: ESP_ERR_TIMEOUT", "knob radio started"),
            FUTURE_BOUND
        )
        .map(|observation| observation.radio),
        Ok(RadioStart::Started)
    );
}

#[test]
fn a_program_that_stops_after_the_outcome_of_its_radio_fails() {
    let last = "knob later reads=60950 waits=40 lost=0 main_stack_free=30700";
    assert_eq!(
        device_verdict(&without(last), FUTURE_BOUND),
        Err(DeviceFault::NoStatusAfterRadio)
    );
    assert_eq!(
        device_verdict(
            &replacing(
                last,
                "knob later reads=60950 waits=4 lost=0 main_stack_free=30700"
            ),
            FUTURE_BOUND
        ),
        Err(DeviceFault::NoStatusAfterRadio),
        "a status whose waits stand still shows tasks that stopped"
    );
    assert!(
        !device_settled(&without(last)),
        "the run waits for a status after the outcome of the radio"
    );
}

#[test]
fn a_wait_count_that_stands_still_fails() {
    let still = replacing("waits=3", "waits=2").replace("waits=4", "waits=2");
    assert_eq!(
        device_verdict(&still, FUTURE_BOUND),
        Err(DeviceFault::WaitsStandStill { first: 2, last: 2 })
    );
    assert!(
        device_verdict(&replacing("waits=3", "waits=2"), FUTURE_BOUND).is_ok(),
        "one status between two waits of the tasks shows no stand still"
    );
}

#[test]
fn a_task_watchdog_report_stops_the_probe_even_if_other_tasks_run() {
    let line = "E (5364) task_wdt: Task watchdog got triggered. The following tasks/users did not reset the watchdog in time:";
    let transcript = format!("{line}\n{COMPLETE}");
    assert_eq!(
        device_verdict(&transcript, FUTURE_BOUND),
        Err(DeviceFault::Crashed(line.to_owned()))
    );
    assert!(device_settled(line));
}

#[test]
fn a_restart_cannot_hide_a_radio_allocation_failure() {
    let failure = "knob radio failed: ESP_ERR_NO_MEM";
    for transcript in [
        replacing("knob radio failed: ESP_ERR_TIMEOUT", failure),
        format!("{failure}\n{COMPLETE}"),
        format!("{COMPLETE}{failure}\n"),
    ] {
        assert!(device_verdict(&transcript, FUTURE_BOUND).is_err());
    }
}

#[test]
fn the_console_accepts_a_full_line_rejects_an_extra_byte_and_reads_again() {
    for (index, width) in [(3, 224), (4, 225)] {
        let line = console_typing_due(COMPLETE, index);
        assert_eq!(line.map(str::len), Some(width));
        assert_eq!(line.map(str::trim_end), Some("info"));
    }
    assert_eq!(console_typing_due(COMPLETE, 5), Some("broker status"));
    for (index, line) in [
        (3, "console wifi forgot"),
        (4, "console info version=0.1.0 slot=0"),
        (5, "console line dropped: too long"),
    ] {
        let transcript = without(line);
        assert_eq!(console_typing_due(&transcript, index), None);
        assert!(!device_settled(&transcript));
        assert!(device_verdict(&transcript, FUTURE_BOUND).is_err());
    }
    let late = replacing(
        "console info version=0.1.0 slot=0\nconsole line dropped: too long",
        "console line dropped: too long\nconsole info version=0.1.0 slot=0",
    );
    assert!(device_verdict(&late, FUTURE_BOUND).is_err());
    let incomplete = without("console broker state=unset");
    assert!(!device_settled(&incomplete));
    assert!(device_verdict(&incomplete, FUTURE_BOUND).is_err());
}

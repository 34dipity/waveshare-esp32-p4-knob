use xtask::probe::{
    CardCheck, Direction, Observation, ProbeFault, RadioStart, Report, TIMER_SLACK_MILLISECONDS,
    console_emulator_arguments, emulated_fuses, emulator_arguments, emulator_ending,
    required_reports, settled, verdict,
};

const LOWEST_REVISION: u16 = 300;

const COMPLETE: &str = "\
ESP-ROM:esp32p4-eco5-20250219
I (23) boot: ESP-IDF v5.5.6 2nd stage bootloader
I (391) main_task: Calling app_main()
probe started
probe chip cores=2 revision=301
probe timer requested_ms=100 elapsed_ms=103
probe sdio minimum_us=1007
probe display clock accepted
probe report id=1 type=1 protocol=0 bytes=8
probe report id=1 type=1 protocol=1 bytes=8
probe report id=1 type=2 protocol=1 bytes=1
probe report id=2 type=1 protocol=1 bytes=2
probe report id=3 type=1 protocol=1 bytes=5
probe report id=3 type=3 protocol=1 bytes=1
probe radio failed: ESP_ERR_TIMEOUT (error code 263)
probe card answered silent
probe radio again failed: ESP_ERR_TIMEOUT (error code 263)
probe card again answered silent
probe sockets ready
I (56203) wifi:config NVS flash: disabled
probe wifi initialized
probe finished
I (512) main_task: Returned from app_main()
";

const RADIO: &str = "probe radio failed: ESP_ERR_TIMEOUT (error code 263)";
const RADIO_AGAIN: &str = "probe radio again failed: ESP_ERR_TIMEOUT (error code 263)";
const CARD: &str = "probe card answered silent";
const CARD_AGAIN: &str = "probe card again answered silent";
const WIFI_STORAGE: &str = "I (56203) wifi:config NVS flash: disabled";

fn without(line: &str) -> String {
    COMPLETE
        .lines()
        .filter(|candidate| *candidate != line)
        .map(|kept| format!("{kept}\n"))
        .collect()
}

fn replacing(line: &str, replacement: &str) -> String {
    assert!(COMPLETE.contains(line), "{line}");
    COMPLETE.replace(line, replacement)
}

#[test]
fn a_complete_transcript_yields_the_observation() {
    assert_eq!(
        verdict(COMPLETE, LOWEST_REVISION),
        Ok(Observation {
            cores: 2,
            revision: 301,
            elapsed_ms: 103,
            reports: Vec::from(required_reports()),
            radio: RadioStart::Failed("ESP_ERR_TIMEOUT (error code 263)".to_owned()),
            radio_again: RadioStart::Failed("ESP_ERR_TIMEOUT (error code 263)".to_owned()),
            card: CardCheck::Silent,
            card_again: CardCheck::Silent,
        })
    );
}

#[test]
fn each_outcome_of_the_radio_start_reaches_the_observation() {
    for (line, radio) in [
        ("probe radio started", RadioStart::Started),
        ("probe radio waiting", RadioStart::Waiting),
        (
            "probe radio failed: ESP_FAIL (error code -1)",
            RadioStart::Failed("ESP_FAIL (error code -1)".to_owned()),
        ),
    ] {
        let again = line.replacen("probe radio ", "probe radio again ", 1);
        let transcript = replacing(RADIO, line).replace(RADIO_AGAIN, &again);
        assert_eq!(
            verdict(&transcript, LOWEST_REVISION).map(|observation| observation.radio),
            Ok(radio),
            "{line}"
        );
    }
}

#[test]
fn a_radio_start_that_stops_the_program_fails_the_probe() {
    let stopped = replacing(
        &format!(
            "{RADIO}\n{CARD}\n{RADIO_AGAIN}\n{CARD_AGAIN}\nprobe sockets ready\n{WIFI_STORAGE}\nprobe wifi initialized\nprobe finished"
        ),
        "abort() was called at PC 0x4ff0a2b6 on core 0",
    );
    assert!(matches!(
        verdict(&stopped, LOWEST_REVISION),
        Err(ProbeFault::Crashed(_))
    ));
    assert_eq!(
        verdict(
            &without("probe radio failed: ESP_ERR_TIMEOUT (error code 263)"),
            LOWEST_REVISION
        ),
        Err(ProbeFault::NoRadioOutcome)
    );
}

#[test]
fn a_retry_of_the_radio_meets_the_outcome_of_the_failed_start_before_it() {
    let leaked = replacing(
        "probe radio again failed: ESP_ERR_TIMEOUT (error code 263)",
        "probe radio again failed: ESP_FAIL (error code -1)",
    );
    assert_eq!(
        verdict(&leaked, LOWEST_REVISION),
        Err(ProbeFault::Retry {
            first: RadioStart::Failed("ESP_ERR_TIMEOUT (error code 263)".to_owned()),
            again: RadioStart::Failed("ESP_FAIL (error code -1)".to_owned()),
        })
    );
}

#[test]
fn a_second_radio_start_after_a_failed_one_has_to_return_and_leave_the_program_running() {
    let stopped = replacing(
        &format!(
            "{RADIO_AGAIN}\n{CARD_AGAIN}\nprobe sockets ready\n{WIFI_STORAGE}\nprobe wifi initialized\nprobe finished"
        ),
        "abort() was called at PC 0x4ff0a2b6 on core 0",
    );
    assert!(matches!(
        verdict(&stopped, LOWEST_REVISION),
        Err(ProbeFault::Crashed(_))
    ));
    assert_eq!(
        verdict(
            &without("probe radio again failed: ESP_ERR_TIMEOUT (error code 263)"),
            LOWEST_REVISION
        ),
        Err(ProbeFault::NoSecondRadioOutcome)
    );
}

#[test]
fn each_answer_of_the_card_checks_reaches_the_observation() {
    for (word, card) in [
        ("ready", CardCheck::Ready),
        ("unformatted", CardCheck::Unformatted),
        ("silent", CardCheck::Silent),
    ] {
        let transcript = replacing(CARD, &format!("probe card answered {word}"))
            .replace(CARD_AGAIN, &format!("probe card again answered {word}"));
        assert_eq!(
            verdict(&transcript, LOWEST_REVISION)
                .map(|observation| (observation.card, observation.card_again)),
            Ok((card, card)),
            "{word}"
        );
    }
}

#[test]
fn a_missing_card_check_is_named() {
    assert_eq!(
        verdict(&without(CARD), LOWEST_REVISION),
        Err(ProbeFault::NoCardOutcome)
    );
    assert_eq!(
        verdict(&without(CARD_AGAIN), LOWEST_REVISION),
        Err(ProbeFault::NoSecondCardOutcome)
    );
}

#[test]
fn a_retry_of_the_radio_after_a_card_check_meets_the_outcome_of_the_start_before_the_check() {
    let held = replacing(
        RADIO_AGAIN,
        "probe radio again failed: ESP_ERR_INVALID_STATE (error code 259)",
    );
    assert_eq!(
        verdict(&held, LOWEST_REVISION),
        Err(ProbeFault::Retry {
            first: RadioStart::Failed("ESP_ERR_TIMEOUT (error code 263)".to_owned()),
            again: RadioStart::Failed("ESP_ERR_INVALID_STATE (error code 259)".to_owned()),
        })
    );
}

#[test]
fn a_card_check_after_a_failed_radio_start_meets_the_answer_of_the_check_before_it() {
    let changed = replacing(CARD_AGAIN, "probe card again answered unformatted");
    assert_eq!(
        verdict(&changed, LOWEST_REVISION),
        Err(ProbeFault::CardRetry {
            first: CardCheck::Silent,
            again: CardCheck::Unformatted,
        })
    );
}

#[test]
fn the_required_reports_match_the_shared_descriptor() {
    assert_eq!(
        required_reports(),
        [
            Report {
                identifier: 1,
                direction: Direction::Input,
                bytes: 8
            },
            Report {
                identifier: 1,
                direction: Direction::Output,
                bytes: 1
            },
            Report {
                identifier: 2,
                direction: Direction::Input,
                bytes: 2
            },
            Report {
                identifier: 3,
                direction: Direction::Input,
                bytes: 5
            },
        ]
    );
}

#[test]
fn a_crash_is_reported_with_its_line() {
    let crash =
        "Guru Meditation Error: Core  0 panic'ed (Load access fault). Exception was unhandled.";
    let transcript = replacing("probe finished", crash);
    assert_eq!(
        verdict(&transcript, LOWEST_REVISION),
        Err(ProbeFault::Crashed(crash.to_owned()))
    );
    for line in [
        "abort() was called at PC 0x4ff00000 on core 0",
        "thread 'main' panicked at src/bin/probe.rs:9:5:",
        "assert failed: __esp_system_init_fn_init_flash startup_funcs.c:118 (flash_ret == ESP_OK)",
        "E (301) boot: Factory app partition is not bootable",
    ] {
        let transcript = format!("{line}\n{COMPLETE}");
        assert_eq!(
            verdict(&transcript, LOWEST_REVISION),
            Err(ProbeFault::Crashed(line.to_owned()))
        );
    }
}

#[test]
fn each_missing_observation_is_named() {
    assert_eq!(
        verdict(&without("probe started"), LOWEST_REVISION),
        Err(ProbeFault::NeverStarted)
    );
    assert_eq!(
        verdict(&without("probe display clock accepted"), LOWEST_REVISION),
        Err(ProbeFault::NoDisplayClock)
    );
    assert_eq!(
        verdict(&without("probe chip cores=2 revision=301"), LOWEST_REVISION),
        Err(ProbeFault::NoChip)
    );
    assert_eq!(
        verdict(
            &without("probe timer requested_ms=100 elapsed_ms=103"),
            LOWEST_REVISION
        ),
        Err(ProbeFault::NoTimer)
    );
    assert_eq!(
        verdict(&without("probe finished"), LOWEST_REVISION),
        Err(ProbeFault::Unfinished)
    );
    assert_eq!(verdict("", LOWEST_REVISION), Err(ProbeFault::NeverStarted));
}

#[test]
fn a_malformed_observation_counts_as_missing() {
    assert_eq!(
        verdict(
            &replacing("probe chip cores=2 revision=301", "probe chip cores=two"),
            LOWEST_REVISION
        ),
        Err(ProbeFault::NoChip)
    );
    assert_eq!(
        verdict(
            &replacing(
                "probe timer requested_ms=100 elapsed_ms=103",
                "probe timer requested_ms=100"
            ),
            LOWEST_REVISION
        ),
        Err(ProbeFault::NoTimer)
    );
}

#[test]
fn a_chip_older_than_the_lowest_revision_is_rejected() {
    let transcript = replacing("revision=301", "revision=100");
    assert_eq!(
        verdict(&transcript, LOWEST_REVISION),
        Err(ProbeFault::Revision {
            found: 100,
            lowest: 300
        })
    );
    assert!(verdict(&replacing("revision=301", "revision=300"), LOWEST_REVISION).is_ok());
}

#[test]
fn a_timer_outside_its_window_is_rejected() {
    let latest = 100 + TIMER_SLACK_MILLISECONDS;
    for (elapsed, accepted) in [
        (99, false),
        (100, true),
        (latest, true),
        (latest + 1, false),
    ] {
        let transcript = replacing("elapsed_ms=103", &format!("elapsed_ms={elapsed}"));
        let outcome = verdict(&transcript, LOWEST_REVISION);
        if accepted {
            assert_eq!(outcome.map(|seen| seen.elapsed_ms), Ok(elapsed));
        } else {
            assert_eq!(
                outcome,
                Err(ProbeFault::Timer {
                    requested_ms: 100,
                    elapsed_ms: elapsed
                })
            );
        }
    }
}

#[test]
fn a_rejected_report_map_is_reported() {
    let transcript = replacing(
        "probe report id=1 type=1 protocol=1 bytes=8",
        "probe report map rejected",
    );
    assert_eq!(
        verdict(&transcript, LOWEST_REVISION),
        Err(ProbeFault::ReportMapRejected)
    );
}

#[test]
fn each_required_report_must_appear_in_report_protocol() {
    let consumer = required_reports()[2];
    assert_eq!(
        verdict(
            &without("probe report id=2 type=1 protocol=1 bytes=2"),
            LOWEST_REVISION
        ),
        Err(ProbeFault::MissingReport(consumer))
    );
    assert_eq!(
        verdict(
            &replacing(
                "probe report id=2 type=1 protocol=1 bytes=2",
                "probe report id=2 type=1 protocol=1 bytes=3"
            ),
            LOWEST_REVISION
        ),
        Err(ProbeFault::MissingReport(consumer))
    );
    assert_eq!(
        verdict(
            &replacing(
                "probe report id=2 type=1 protocol=1 bytes=2",
                "probe report id=2 type=1 protocol=0 bytes=2"
            ),
            LOWEST_REVISION
        ),
        Err(ProbeFault::MissingReport(consumer))
    );
    assert_eq!(
        verdict(
            &without("probe report id=1 type=2 protocol=1 bytes=1"),
            LOWEST_REVISION
        ),
        Err(ProbeFault::MissingReport(required_reports()[1]))
    );
}

#[test]
fn a_transcript_settles_on_the_finish_marker_or_a_crash() {
    assert!(settled(COMPLETE));
    assert!(!settled(&without("probe finished")));
    assert!(settled("abort() was called at PC 0x4ff00000 on core 0\n"));
    assert!(!settled(""));
    assert!(!settled("probe finishe"));
}

#[test]
fn the_emulated_fuses_describe_a_calibrated_chip_of_revision_3_1() {
    const WORD: usize = 32;
    let fuses = emulated_fuses();
    assert_eq!(fuses.len(), 1024);
    let word = u32::from_le_bytes([
        fuses[WORD],
        fuses[WORD + 1],
        fuses[WORD + 2],
        fuses[WORD + 3],
    ]);
    let wafer_minor = word & 0xF;
    let wafer_major = ((word >> 4) & 0x3) | (((word >> 23) & 0x1) << 2);
    let block_minor = (word >> 8) & 0x7;
    let block_major = (word >> 11) & 0x3;
    assert_eq!((wafer_major, wafer_minor), (3, 1));
    assert_eq!((block_major, block_minor), (0, 1));
    assert_eq!(word, 0x0000_0131);
    for (offset, byte) in fuses.iter().enumerate() {
        if !(WORD..WORD + 4).contains(&offset) {
            assert_eq!(*byte, 0, "byte {offset}");
        }
    }
}

#[test]
fn the_emulator_runs_headless_with_the_image_as_flash() {
    let arguments = emulator_arguments(
        "target/firmware/probe.bin",
        "target/firmware/probe-fuses.bin",
        "target/firmware/probe.log",
    );
    let joined = arguments.join(" ");
    assert!(joined.contains("-machine esp32p4"), "{joined}");
    assert!(
        joined.contains("-drive file=target/firmware/probe.bin,if=mtd,format=raw"),
        "{joined}"
    );
    assert!(
        joined.contains("-drive file=target/firmware/probe-fuses.bin,if=none,format=raw,id=efuse"),
        "{joined}"
    );
    assert!(
        joined.contains("-global driver=nvram.esp32p4.efuse,property=drive,value=efuse"),
        "{joined}"
    );
    assert!(
        joined.contains("-serial file:target/firmware/probe.log"),
        "{joined}"
    );
    assert!(joined.contains("-display none"), "{joined}");
    assert!(joined.contains("-monitor none"), "{joined}");
}

#[test]
fn the_console_run_carries_the_serial_port_over_the_standard_streams() {
    let file = emulator_arguments("probe.bin", "fuses.bin", "probe.log");
    let console = console_emulator_arguments("probe.bin", "fuses.bin");
    let joined = console.join(" ");
    assert!(joined.contains("-serial stdio"), "{joined}");
    assert!(!joined.contains("file:"), "{joined}");
    let expected: Vec<String> = file
        .iter()
        .map(|argument| {
            if argument == "file:probe.log" {
                "stdio".to_owned()
            } else {
                argument.clone()
            }
        })
        .collect();
    assert_eq!(console, expected, "only the serial port changes");
}

#[test]
fn the_ending_of_the_emulator_names_its_status_and_the_last_lines_of_its_error_stream() {
    assert_eq!(
        emulator_ending(Some("exit status: 1"), "a\nb\nc\nd\ne\nf\n"),
        "the emulator ended with exit status: 1, and its error stream ended with: b | c | d | e | f"
    );
    assert_eq!(
        emulator_ending(None, ""),
        "the emulator ran until the probe stopped it, and its error stream stayed empty"
    );
    assert_eq!(
        emulator_ending(Some("signal: 11 (SIGSEGV)"), "  \n\n"),
        "the emulator ended with signal: 11 (SIGSEGV), and its error stream stayed empty"
    );
    assert_eq!(
        emulator_ending(
            None,
            "qemu-system-riscv32: Could not find ROM image 'esp32p4-rom.bin'\n"
        ),
        "the emulator ran until the probe stopped it, and its error stream ended with: qemu-system-riscv32: Could not find ROM image 'esp32p4-rom.bin'"
    );
}

#[test]
fn a_task_watchdog_report_stops_the_probe_even_if_other_tasks_run() {
    let line = "E (5364) task_wdt: Task watchdog got triggered. The following tasks/users did not reset the watchdog in time:";
    let transcript = format!("{line}\n{COMPLETE}");
    assert_eq!(
        verdict(&transcript, LOWEST_REVISION),
        Err(ProbeFault::Crashed(line.to_owned()))
    );
    assert!(settled(line));
}

#[test]
fn two_allocation_failures_do_not_exercise_the_radio() {
    let transcript = COMPLETE.replace(
        "ESP_ERR_TIMEOUT (error code 263)",
        "ESP_ERR_NO_MEM (error code 257)",
    );
    assert!(verdict(&transcript, LOWEST_REVISION).is_err());
    assert!(
        verdict(
            &replacing(RADIO, "probe radio started")
                .replace(RADIO_AGAIN, "probe radio again failed: ESP_ERR_NO_MEM"),
            LOWEST_REVISION
        )
        .is_err()
    );
}

#[test]
fn the_radio_adapter_never_shortens_a_one_millisecond_wait() {
    let line = "probe sdio minimum_us=1007";
    for invalid in [
        "",
        "probe sdio minimum_us=",
        "probe sdio minimum_us=0",
        "probe sdio minimum_us=999",
        "probe sdio minimum_us=1007\nprobe sdio minimum_us=0",
    ] {
        assert!(
            verdict(&replacing(line, invalid), LOWEST_REVISION).is_err(),
            "{invalid:?}"
        );
    }
    for valid in ["probe sdio minimum_us=1000", "probe sdio minimum_us=1001"] {
        assert!(verdict(&replacing(line, valid), LOWEST_REVISION).is_ok());
    }
}

#[test]
fn the_wifi_driver_must_initialize_once() {
    let marker = "probe wifi initialized";
    for incomplete in [
        without(marker),
        replacing(marker, "probe wifi failed: ESP_ERR_NO_MEM"),
        replacing(
            marker,
            "probe wifi initialized\nprobe wifi failed: ESP_ERR_NO_MEM",
        ),
        replacing(marker, "probe wifi initialized\nprobe wifi initialized"),
    ] {
        assert!(verdict(&incomplete, LOWEST_REVISION).is_err());
    }
}

#[test]
fn the_wifi_driver_must_report_flash_storage_disabled_during_initialization() {
    let enabled = "I (56203) wifi:config NVS flash: enabled";
    for setting in [
        enabled.to_owned(),
        String::new(),
        format!("{WIFI_STORAGE}\n{WIFI_STORAGE}"),
        format!("{enabled}\n{WIFI_STORAGE}"),
        format!("{WIFI_STORAGE}\n{enabled}"),
        format!("{WIFI_STORAGE} later"),
        format!("echo {WIFI_STORAGE}"),
    ] {
        let log = replacing(WIFI_STORAGE, &setting);
        assert!(verdict(&log, LOWEST_REVISION).is_err(), "{setting:?}");
    }
    let missing = without(WIFI_STORAGE);
    for log in [
        format!("{WIFI_STORAGE}\n{missing}"),
        format!("{missing}{WIFI_STORAGE}\n"),
    ] {
        assert!(verdict(&log, LOWEST_REVISION).is_err());
    }
    let actual = replacing(WIFI_STORAGE, "I (9) wifi:config NVS flash: disabled\r");
    assert!(verdict(&actual, LOWEST_REVISION).is_ok());
}

#[test]
fn wifi_must_skip_the_missing_on_chip_addresses() {
    for kind in [0, 1] {
        let error = format!("E (55877) system_api: {kind} mac type is incorrect (not found)");
        for transcript in [
            replacing(
                "probe wifi initialized",
                &format!("{error}\nprobe wifi initialized"),
            ),
            replacing(
                "probe wifi initialized",
                &format!("probe wifi initialized\n{error}"),
            ),
        ] {
            assert!(verdict(&transcript, LOWEST_REVISION).is_err());
        }
    }
    let other = replacing(
        "probe wifi initialized",
        "E (55877) system_api: 10 mac type is incorrect (not found)\nprobe wifi initialized",
    );
    assert!(verdict(&other, LOWEST_REVISION).is_ok());
}

#[test]
fn both_sockets_must_open_once_before_the_wifi_driver() {
    let ready = "probe sockets ready";
    let failed = "probe sockets failed";
    let wifi = "probe wifi initialized";
    for outcome in [
        String::new(),
        failed.to_owned(),
        format!("{ready}\n{ready}"),
        format!("{failed}\n{ready}"),
        format!("{ready}\n{failed}"),
    ] {
        assert!(verdict(&replacing(ready, &outcome), LOWEST_REVISION).is_err());
    }
    let late = replacing(
        &format!("{ready}\n{WIFI_STORAGE}\n{wifi}"),
        &format!("{wifi}\n{WIFI_STORAGE}\n{ready}"),
    );
    assert!(verdict(&late, LOWEST_REVISION).is_err());
}

#[test]
fn the_card_probe_rejects_pin_conflicts_on_either_attempt() {
    let conflict = "W (475650) gpio: conflict found for GPIO[42]";
    for marker in [CARD, CARD_AGAIN] {
        for reply in ["ready", "silent", "unformatted"] {
            let valid = replacing(CARD, &CARD.replace("silent", reply))
                .replace(CARD_AGAIN, &CARD_AGAIN.replace("silent", reply));
            let statement = marker.replace("silent", reply);
            assert!(verdict(&valid, LOWEST_REVISION).is_ok());
            let repeated = valid.replace(&statement, &format!("{conflict}\n{statement}"));
            assert!(verdict(&repeated, LOWEST_REVISION).is_err());
        }
    }
}

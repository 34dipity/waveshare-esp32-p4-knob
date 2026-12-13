use std::path::Path;
use xtask::assurance::{
    Inventory, InventoryFault, Sources, Suite, build_arguments, commands, harnesses, inventory,
    output_directories,
};

const INVENTORY: &str = r#"
version = 1
nightly = "nightly-2026-08-21"
kani = "0.68.0"
cargo_mutants = "27.1.0"
cargo_fuzz = "0.13.2"
fuzz_runs = 10000
fuzz_seed = 104
core_harnesses = ["first_proof", "second_proof"]
mutation_files = ["crates/device-core/src/midi.rs"]
mutation_shards = 2
mutation_base = "176c6a3bb503d3de7e4059316ea3478437e65475"
fuzz_targets = ["settings_record", "host_frames"]
miri_tests = ["midi", "record"]
"#;

const BASE: &str = "176c6a3bb503d3de7e4059316ea3478437e65475";

fn parsed() -> Inventory {
    inventory(INVENTORY)
        .unwrap_or_else(|fault| unreachable!("the test inventory is valid: {fault:?}"))
}

fn words(command: &[String]) -> Vec<&str> {
    command.iter().map(String::as_str).collect()
}

#[test]
fn an_inventory_names_its_toolchain_its_bounds_and_its_selections() {
    let parsed = parsed();
    assert_eq!(parsed.nightly, "nightly-2026-08-21");
    assert_eq!(
        [&parsed.kani, &parsed.cargo_mutants, &parsed.cargo_fuzz],
        ["0.68.0", "27.1.0", "0.13.2"]
    );
    assert_eq!((parsed.fuzz_runs, parsed.fuzz_seed), (10_000, 104));
    assert_eq!(parsed.core_harnesses, ["first_proof", "second_proof"]);
    assert_eq!(parsed.mutation_files, ["crates/device-core/src/midi.rs"]);
    assert_eq!(parsed.mutation_shards, 2);
    assert_eq!(parsed.mutation_base, BASE);
    assert_eq!(parsed.fuzz_targets, ["settings_record", "host_frames"]);
    assert_eq!(parsed.miri_tests, ["midi", "record"]);
}

#[test]
fn an_inventory_without_a_field_with_an_empty_selection_or_of_another_version_is_refused() {
    for field in [
        "nightly",
        "kani",
        "cargo_mutants",
        "cargo_fuzz",
        "fuzz_runs",
        "fuzz_seed",
        "core_harnesses",
        "mutation_files",
        "mutation_shards",
        "mutation_base",
        "fuzz_targets",
        "miri_tests",
    ] {
        let without: String = INVENTORY
            .lines()
            .filter(|line| !line.starts_with(field))
            .map(|line| format!("{line}\n"))
            .collect();
        assert_eq!(
            inventory(&without).err(),
            Some(InventoryFault::Missing(field)),
            "{field}"
        );
    }
    let empty = INVENTORY.replace(r#"["midi", "record"]"#, "[]");
    assert_eq!(
        inventory(&empty).err(),
        Some(InventoryFault::Empty("miri_tests"))
    );
    let unnamed = INVENTORY.replace(r#"kani = "0.68.0""#, r#"kani = """#);
    assert_eq!(
        inventory(&unnamed).err(),
        Some(InventoryFault::Value("kani"))
    );
    let unsharded = INVENTORY.replace("mutation_shards = 2", "mutation_shards = 0");
    assert_eq!(
        inventory(&unsharded).err(),
        Some(InventoryFault::Value("mutation_shards"))
    );
    for base in ["176c6a3", &BASE.to_uppercase(), &BASE.replace('a', "g")] {
        let unnamed = INVENTORY.replace(BASE, base);
        assert_eq!(
            inventory(&unnamed).err(),
            Some(InventoryFault::Value("mutation_base")),
            "a base commit takes 40 lowercase hexadecimal digits: {base}"
        );
    }
    let later = INVENTORY.replace("version = 1", "version = 2");
    assert_eq!(inventory(&later).err(), Some(InventoryFault::Version(2)));
    assert!(matches!(
        inventory("version = ").err(),
        Some(InventoryFault::Syntax(_))
    ));
}

#[test]
fn the_image_build_takes_the_nightly_and_each_tool_version_of_the_inventory() {
    assert_eq!(
        words(&build_arguments(&parsed())),
        [
            "--build-arg",
            "NIGHTLY=nightly-2026-08-21",
            "--build-arg",
            "KANI_VERSION=0.68.0",
            "--build-arg",
            "CARGO_MUTANTS_VERSION=27.1.0",
            "--build-arg",
            "CARGO_FUZZ_VERSION=0.13.2",
        ]
    );
}

#[test]
fn each_suite_runs_its_tool_over_each_selection_with_the_pinned_bounds() {
    let parsed = parsed();
    let proofs = commands(Suite::Proofs, &parsed);
    assert_eq!(
        proofs
            .iter()
            .map(|command| words(command))
            .collect::<Vec<_>>(),
        [
            [
                "cargo",
                "kani",
                "--package",
                "device-core",
                "--harness",
                "proofs::first_proof",
                "--exact"
            ],
            [
                "cargo",
                "kani",
                "--package",
                "device-core",
                "--harness",
                "proofs::second_proof",
                "--exact"
            ],
        ]
    );
    let mutations = commands(Suite::Mutations, &parsed);
    assert_eq!(
        mutations
            .iter()
            .map(|command| words(command))
            .collect::<Vec<_>>(),
        [[
            "cargo",
            "mutants",
            "--package",
            "device-core",
            "--no-shuffle",
            "--gitignore",
            "true",
            "--in-diff",
            "target/mutants/base.diff",
            "--minimum-test-timeout",
            "60",
            "--output",
            "target/mutants/diff",
            "--file",
            "crates/device-core/src/midi.rs",
        ]],
        "one container tests the mutants of the diff from the base commit"
    );
    let campaign = commands(Suite::Campaign, &parsed);
    assert_eq!(
        campaign
            .iter()
            .map(|command| words(command))
            .collect::<Vec<_>>(),
        [
            [
                "cargo",
                "mutants",
                "--package",
                "device-core",
                "--no-shuffle",
                "--gitignore",
                "true",
                "--shard",
                "0/2",
                "--sharding",
                "round-robin",
                "--minimum-test-timeout",
                "60",
                "--output",
                "target/mutants/shard-0",
                "--file",
                "crates/device-core/src/midi.rs",
            ],
            [
                "cargo",
                "mutants",
                "--package",
                "device-core",
                "--no-shuffle",
                "--gitignore",
                "true",
                "--shard",
                "1/2",
                "--sharding",
                "round-robin",
                "--minimum-test-timeout",
                "60",
                "--output",
                "target/mutants/shard-1",
                "--file",
                "crates/device-core/src/midi.rs",
            ]
        ]
    );
    let fuzz = commands(Suite::Fuzz, &parsed);
    assert_eq!(
        fuzz.first().map(|command| words(command)),
        Some(Vec::from([
            "cargo",
            "+nightly-2026-08-21",
            "fuzz",
            "run",
            "--fuzz-dir",
            "fuzz",
            "settings_record",
            "/tmp/p4knob-corpus/settings_record",
            "--",
            "-runs=10000",
            "-seed=104",
            "-create_missing_dirs=1",
        ]))
    );
    assert_eq!(fuzz.len(), 2);
    let miri = commands(Suite::Miri, &parsed);
    assert_eq!(
        miri.iter()
            .map(|command| words(command))
            .collect::<Vec<_>>(),
        [
            [
                "cargo",
                "+nightly-2026-08-21",
                "miri",
                "test",
                "--package",
                "device-core",
                "--test",
                "midi"
            ],
            [
                "cargo",
                "+nightly-2026-08-21",
                "miri",
                "test",
                "--package",
                "device-core",
                "--test",
                "record"
            ],
        ]
    );
    for name in ["proofs", "mutations", "fuzz", "miri", "campaign"] {
        assert_eq!(Suite::parse(name).map(Suite::name), Some(name));
    }
    assert_eq!(Suite::parse("lint"), None);
    assert!(
        !Suite::ALL.contains(&Suite::Campaign),
        "the gate checks the campaign against its own commit"
    );
}

#[test]
fn the_runner_makes_the_parent_of_each_output_path_of_a_suite() {
    let parsed = parsed();
    let mut outputs = 0;
    for suite in Suite::RUNNABLE {
        let directories = output_directories(suite);
        for command in commands(suite, &parsed) {
            let words = words(&command);
            for pair in words.windows(2) {
                if let [flag, path] = pair
                    && *flag == "--output"
                {
                    outputs += 1;
                    let parent = Path::new(path).parent().and_then(Path::to_str);
                    assert!(
                        parent.is_some_and(|parent| directories.contains(&parent)),
                        "{} writes {path}, and the runner makes {directories:?}",
                        suite.name()
                    );
                }
            }
        }
    }
    assert_eq!(
        outputs, 3,
        "the diff run and each shard of the campaign write their outcomes"
    );
}

#[test]
fn the_inventory_and_the_sources_name_the_same_harnesses_targets_files_and_tests() {
    let parsed = parsed();
    let sources = Sources {
        harnesses: &["first_proof", "second_proof"],
        targets: &["settings_record", "host_frames"],
        files: &["crates/device-core/src/midi.rs"],
        tests: &["midi", "record", "tools"],
    };
    assert_eq!(sources.check(&parsed), Ok(()));
    let unproved = Sources {
        harnesses: &["first_proof"],
        ..sources
    };
    assert_eq!(
        unproved.check(&parsed),
        Err(InventoryFault::Unknown {
            kind: "harness",
            name: "second_proof".to_owned()
        })
    );
    let unlisted = Sources {
        harnesses: &["first_proof", "second_proof", "third_proof"],
        ..sources
    };
    assert_eq!(
        unlisted.check(&parsed),
        Err(InventoryFault::Unlisted {
            kind: "harness",
            name: "third_proof".to_owned()
        })
    );
    let untargeted = Sources {
        targets: &["settings_record"],
        ..sources
    };
    assert_eq!(
        untargeted.check(&parsed),
        Err(InventoryFault::Unknown {
            kind: "fuzz target",
            name: "host_frames".to_owned()
        })
    );
    let missing_file = Sources {
        files: &[],
        ..sources
    };
    assert_eq!(
        missing_file.check(&parsed),
        Err(InventoryFault::Unknown {
            kind: "mutation file",
            name: "crates/device-core/src/midi.rs".to_owned()
        })
    );
    let unmutated = Sources {
        files: &[
            "crates/device-core/src/midi.rs",
            "crates/device-core/src/app.rs",
        ],
        ..sources
    };
    assert_eq!(
        unmutated.check(&parsed),
        Err(InventoryFault::Unlisted {
            kind: "mutation file",
            name: "crates/device-core/src/app.rs".to_owned()
        }),
        "a source file of the core outside the mutation files"
    );
    let missing_test = Sources {
        tests: &["midi"],
        ..sources
    };
    assert_eq!(
        missing_test.check(&parsed),
        Err(InventoryFault::Unknown {
            kind: "core test",
            name: "record".to_owned()
        })
    );
}

#[test]
fn each_proof_requires_a_positive_unwind_bound_and_a_cover_in_its_body() {
    let harness = "#[kani::proof]\n#[kani::unwind(24)]\nfn first_proof() { kani::cover!(ok); }\n";
    let other =
        "#[kani::proof]\n#[kani::unwind(2)]\nfn second_proof() { if ok { kani::cover!(true); } }\n";
    assert_eq!(
        harnesses(&format!("{harness}{other}")),
        ["first_proof", "second_proof"]
    );
    assert_eq!(harnesses(""), Vec::<String>::new());
    for bad in [
        harness.replace("#[kani::unwind(24)]\n", ""),
        harness.replace("(24)", "(0)"),
        harness.replace("kani::cover!(ok);", ""),
        harness.replace("kani::cover!(ok);", r#"let _ = "kani::cover!(ok);";"#),
    ] {
        assert!(harnesses(&format!("{bad}{other}")).is_empty(), "{bad}");
    }
}

#[test]
fn a_qualified_target_selects_its_package_and_local_name() {
    let mut list = parsed();
    list.core_harnesses = Vec::from(["p4knob-bsp::last_release".to_owned()]);
    list.miri_tests = Vec::from(["device-sockets::broker_wire".to_owned()]);
    for (suite, package, kind, target) in [
        (
            Suite::Proofs,
            "p4knob-bsp",
            "--harness",
            "proofs::last_release",
        ),
        (Suite::Miri, "device-sockets", "--test", "broker_wire"),
    ] {
        let tasks = commands(suite, &list);
        assert_eq!(tasks.len(), 1);
        let arguments = words(&tasks[0]);
        assert!(
            arguments
                .windows(2)
                .any(|pair| pair == ["--package", package])
        );
        assert!(arguments.windows(2).any(|pair| pair == [kind, target]));
    }
}

#[test]
fn core_proofs_cover_rollback_during_a_held_detent() {
    let targets = harnesses(include_str!("../../crates/device-core/src/proofs.rs"));
    assert!(
        targets
            .iter()
            .any(|name| name == "one_closure_survives_clock_rollback_without_a_duplicate")
    );
}

#[test]
fn the_inventory_includes_reconnections_reject_queued_reports() {
    let list = inventory(include_str!("../../verification/inventory.toml"))
        .unwrap_or_else(|_| unreachable!());
    assert!(
        list.core_harnesses
            .iter()
            .any(|name| name == "reconnections_reject_queued_reports")
    );
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crates/device-core/src/proofs.rs"
    ))
    .unwrap_or_default();
    assert!(
        harnesses(&source)
            .iter()
            .any(|name| name == "reconnections_reject_queued_reports")
    );
}

#[test]
fn the_inventory_includes_power_stays_on_until_the_last_close() {
    let list = inventory(include_str!("../../verification/inventory.toml"))
        .unwrap_or_else(|_| unreachable!());
    assert!(
        list.core_harnesses
            .iter()
            .any(|name| name == "p4knob-bsp::power_stays_on_until_the_last_close")
    );
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crates/p4knob-bsp/src/proofs.rs"
    ))
    .unwrap_or_default();
    assert!(
        harnesses(&source)
            .iter()
            .any(|name| name == "power_stays_on_until_the_last_close")
    );
}

#[test]
fn the_inventory_includes_activation_requires_a_verified_current_image() {
    let list = inventory(include_str!("../../verification/inventory.toml"))
        .unwrap_or_else(|_| unreachable!());
    assert!(
        list.core_harnesses
            .iter()
            .any(|name| name == "activation_requires_a_verified_current_image")
    );
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crates/device-core/src/proofs.rs"
    ))
    .unwrap_or_default();
    assert!(
        harnesses(&source)
            .iter()
            .any(|name| name == "activation_requires_a_verified_current_image")
    );
}

#[test]
fn the_inventory_includes_stale_input_cannot_cross_a_reconnect() {
    let list = inventory(include_str!("../../verification/inventory.toml"))
        .unwrap_or_else(|_| unreachable!());
    assert!(
        list.core_harnesses
            .iter()
            .any(|name| name == "p4knob-bsp::stale_input_cannot_cross_a_reconnect")
    );
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crates/p4knob-bsp/src/proofs.rs"
    ))
    .unwrap_or_default();
    assert!(
        harnesses(&source)
            .iter()
            .any(|name| name == "stale_input_cannot_cross_a_reconnect")
    );
}

#[test]
fn changed_lines_are_sharded_within_every_package() {
    let packages = INVENTORY.replace("midi.rs\"]", "midi.rs\", \"crates/p4knob-bsp/src/usb.rs\"]");
    for invalid in [
        "",
        "device-core = 1",
        "device-core = 2\np4knob-bsp = 0",
        "device-core = 1\np4knob-bsp = 1\ngone = 2",
    ] {
        assert!(
            inventory(&format!("{packages}\n[mutation_batches]\n{invalid}")).is_err(),
            "{invalid}"
        );
    }
    let list = inventory(&format!(
        "{packages}\n[mutation_batches]\ndevice-core = 1\np4knob-bsp = 2"
    ))
    .unwrap_or_else(|_| unreachable!());
    let tasks = commands(Suite::Mutations, &list);
    assert_eq!(tasks.len(), 3);
    let mut outputs = std::collections::BTreeSet::new();
    for (task, (package, source, shard)) in tasks.iter().zip([
        ("device-core", "midi.rs", "0/1"),
        ("p4knob-bsp", "usb.rs", "0/2"),
        ("p4knob-bsp", "usb.rs", "1/2"),
    ]) {
        let args = words(task);
        let value = |flag| {
            args.windows(2)
                .find(|pair| pair[0] == flag)
                .map(|pair| pair[1])
        };
        assert_eq!(value("--package"), Some(package));
        assert_eq!(value("--shard"), Some(shard));
        assert_eq!(value("--sharding"), Some("round-robin"));
        assert_eq!(value("--in-diff"), Some("target/mutants/base.diff"));
        assert!(outputs.insert(value("--output").unwrap_or_default()));
        assert_eq!(args.iter().filter(|word| **word == "--file").count(), 1);
        assert_eq!(
            value("--file"),
            Some(format!("crates/{package}/src/{source}").as_str())
        );
    }
    for task in commands(Suite::Campaign, &list) {
        let args = words(&task);
        for package in ["device-core", "p4knob-bsp"] {
            assert!(args.windows(2).any(|pair| pair == ["--package", package]));
        }
        assert!(!args.contains(&"--in-diff"));
    }
}

#[test]
fn an_unreachable_cover_prevents_a_proof_receipt() {
    let pass = "SUMMARY:\n ** 0 of 270 failed (1 unreachable)\n ** 4 of 4 cover properties satisfied\n\nVERIFICATION:- SUCCESSFUL\n";
    assert!(xtask::assurance::proved(pass));
    for bad in [
        pass.replace("4 of 4", "3 of 4"),
        pass.replace("4 of 4", "0 of 0"),
        pass.replace("4 of 4", "4 of 3"),
        pass.replace("SUCCESSFUL", "FAILED"),
        pass.replace("cover properties", "checks"),
        format!("{pass}{pass}"),
    ] {
        assert!(!xtask::assurance::proved(&bad), "{bad}");
    }
}

#[test]
fn runtime_mutants_run_the_whole_suite_with_optimized_rendering() {
    let mut list = parsed();
    list.mutation_files = Vec::from(["crates/device-runtime/src/tasks.rs".to_owned()]);
    list.mutation_batches.insert("device-runtime".to_owned(), 1);
    for suite in [Suite::Mutations, Suite::Campaign] {
        for command in commands(suite, &list) {
            let args = words(&command);
            assert!(
                args.windows(2)
                    .any(|pair| pair == ["--profile", "mutation"])
            );
            assert!(!args.contains(&"--exclude"));
            assert!(!args.contains(&"--skip"));
        }
    }
}

#[test]
fn the_inventory_covers_board_runtime_and_communication_code() {
    let list = inventory(include_str!("../../verification/inventory.toml"))
        .unwrap_or_else(|_| unreachable!());
    for path in [
        "device-core/src/input/knob.rs",
        "device-core/src/link.rs",
        "device-core/src/update.rs",
        "device-runtime/src/tasks.rs",
        "device-runtime/src/serial.rs",
        "device-runtime/src/usb.rs",
        "host-link/src/message.rs",
        "device-sockets/src/sntp.rs",
        "device-sockets/src/broker_wire.rs",
        "p4knob-bsp/src/usb.rs",
        "p4knob-bsp/src/sdio.rs",
        "p4knob-bsp/src/card.rs",
    ] {
        assert!(
            list.mutation_files.contains(&format!("crates/{path}")),
            "{path}"
        );
    }
    for test in [
        "p4knob-bsp::guard",
        "p4knob-bsp::usb",
        "device-sockets::broker_wire",
        "host-link::frame",
    ] {
        assert!(list.miri_tests.iter().any(|name| name == test), "{test}");
    }
}

#[test]
fn every_transition_has_a_complete_diff_even_when_the_source_did_not_change() {
    let list = inventory(include_str!("../../verification/inventory.toml"))
        .unwrap_or_else(|_| unreachable!());
    let (whole, delta) = list.mutation_scope();
    for unit in [
        "device-core/src/input/knob.rs",
        "device-core/src/input/switch.rs",
        "device-runtime/src/tasks.rs",
        "device-runtime/src/serial.rs",
        "p4knob-bsp/src/usb.rs",
        "device-core/src/update.rs",
        "host-link/src/frame.rs",
        "device-sockets/src/broker.rs",
    ] {
        assert!(whole.contains(&format!("crates/{unit}").as_str()), "{unit}");
    }
    assert_eq!(whole.len() + delta.len(), list.mutation_files.len());
    assert!(delta.contains(&"crates/p4knob-bsp/src/display.rs"));
    let patch = xtask::assurance::whole_diff(
        "crates/device-core/src/link.rs",
        "pub mod link;\n\nfn change() {}\n",
    );
    assert_eq!(
        patch,
        "--- /dev/null\n+++ b/crates/device-core/src/link.rs\n@@ -0,0 +1,3 @@\n+pub mod link;\n+\n+fn change() {}\n"
    );
}

#[test]
fn the_serial_queue_proof_runs_in_its_own_container() {
    let list = inventory(include_str!("../../verification/inventory.toml"))
        .unwrap_or_else(|_| unreachable!());
    let serial = "serial_bytes_cannot_cross_a_reconnect";
    let command = [
        "cargo",
        "kani",
        "--package",
        "p4knob-bsp",
        "--harness",
        "proofs::serial_bytes_cannot_cross_a_reconnect",
        "--exact",
    ];
    assert_eq!(
        commands(Suite::Proofs, &list)
            .iter()
            .filter(|args| words(args) == command)
            .count(),
        1
    );
    let found = harnesses(include_str!("../../crates/p4knob-bsp/src/proofs.rs"));
    assert!(found.iter().any(|name| name == serial));
}

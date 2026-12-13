use sha2::{Digest, Sha256};
use std::{
    env, fmt, fs,
    path::{Path, PathBuf},
    process::{self, Command},
};
use xtask::{
    assurance::{Suite, inventory},
    receipts::{
        History, Image, Outcome, Receipt, ReceiptFault, Refusal, RunFault, Tools, ViewFault, check,
        check_campaign, compare, covered, digest, parse, receipt_path, run,
    },
};

const IMAGE: &str = "sha256:259eba47e888047bbe2e7d822fb5d6e1ce32b9a5b0158d50f865b4c0a15a5fb1";
const INVENTORY_PATH: &str = "verification/inventory.toml";
const INVENTORY: &str = r#"version = 1
nightly = "nightly-2026-08-21"
kani = "0.68.0"
cargo_mutants = "27.1.0"
cargo_fuzz = "0.13.2"
fuzz_runs = 1000
fuzz_seed = 104
core_harnesses = ["first_proof", "second_proof"]
mutation_files = ["crates/device-core/src/midi.rs"]
mutation_shards = 2
mutation_base = "0000000000000000000000000000000000000000"
fuzz_targets = ["settings_record", "host_frames"]
miri_tests = ["midi"]
"#;
const UNSET_BASE: &str = "0000000000000000000000000000000000000000";
const CAMPAIGN: &str = "1111111111111111111111111111111111111111";

const FILES: &[(&str, &str)] = &[
    (INVENTORY_PATH, INVENTORY),
    ("verification/Dockerfile", "FROM scratch\n"),
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/device-core\", \"crates/host-link\", \"crates/device-ui\"]\n",
    ),
    ("Cargo.lock", "version = 4\n"),
    ("README.md", "# Knob\n"),
    (
        "crates/device-core/Cargo.toml",
        "[package]\nname = \"device-core\"\n",
    ),
    (
        "crates/device-core/src/lib.rs",
        "pub mod input;\npub mod midi;\n",
    ),
    ("crates/device-core/src/input.rs", "pub mod knob;\n"),
    ("crates/device-core/src/input/knob.rs", "pub fn step() {}\n"),
    ("crates/device-core/src/midi.rs", "pub fn value() {}\n"),
    (
        "crates/device-core/src/proofs.rs",
        "#[kani::proof]\nfn first_proof() {}\n",
    ),
    ("crates/device-core/src/notes.txt", "Not a source.\n"),
    ("crates/device-core/tests/app.rs", "#[test]\nfn runs() {}\n"),
    (
        "crates/device-core/tests/midi.rs",
        "#[test]\nfn reads() {}\n",
    ),
    (
        "crates/host-link/Cargo.toml",
        "[package]\nname = \"host-link\"\n",
    ),
    ("crates/host-link/src/lib.rs", "pub fn frame() {}\n"),
    (
        "crates/device-ui/Cargo.toml",
        "[package]\nname = \"device-ui\"\n\n[dependencies]\ndevice-core = { path = \"../device-core\", version = \"=0.1.0\" }\n",
    ),
    ("crates/device-ui/src/lib.rs", "pub fn draw() {}\n"),
    (
        "fuzz/Cargo.toml",
        "[package]\nname = \"p4knob-fuzz\"\n\n[dependencies]\ndevice-core = { path = \"../crates/device-core\", version = \"=0.1.0\" }\nhost-link = { path = \"../crates/host-link\", version = \"=0.1.0\" }\nlibfuzzer-sys = \"=0.4.13\"\n\n[workspace]\n",
    ),
    ("fuzz/Cargo.lock", "version = 4\n"),
    ("fuzz/fuzz_targets/host_frames.rs", "fn main() {}\n"),
    ("fuzz/fuzz_targets/settings_record.rs", "fn main() {}\n"),
    ("fuzz/fuzz_targets/profile_record.rs", "fn main() {}\n"),
    ("fuzz/artifacts/settings_record/crash-1", "\u{1}"),
    ("target/debug/build/out.rs", "pub fn generated() {}\n"),
];

const CORE_FILES: [&str; 7] = [
    "Cargo.toml",
    "crates/device-core/Cargo.toml",
    "crates/device-core/src/input.rs",
    "crates/device-core/src/input/knob.rs",
    "crates/device-core/src/lib.rs",
    "crates/device-core/src/midi.rs",
    "crates/device-core/src/proofs.rs",
];

type Checked = Result<(), String>;

fn text(error: impl fmt::Display) -> String {
    error.to_string()
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn framed(files: &[(&str, &[u8])]) -> String {
    let mut hasher = Sha256::new();
    for (path, bytes) in files {
        hasher.update((path.len() as u64).to_le_bytes());
        hasher.update(path.as_bytes());
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    format!("{:x}", hasher.finalize())
}

fn isolated(mut command: Command) -> Command {
    for (name, _) in env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    command
}

fn image() -> Result<Image, String> {
    Image::parse(IMAGE).ok_or_else(|| format!("{IMAGE} names no image"))
}

fn tools() -> Tools {
    Tools {
        nightly: "nightly-2026-08-21".to_owned(),
        kani: "0.68.0".to_owned(),
        cargo_mutants: "27.1.0".to_owned(),
        cargo_fuzz: "0.13.2".to_owned(),
    }
}

fn owned(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

struct Checkout(PathBuf);

impl Checkout {
    fn new(name: &str) -> Result<Self, String> {
        let root = env::temp_dir().join(format!("p4knob-receipts-{}-{name}", process::id()));
        if root.exists() {
            fs::remove_dir_all(&root).map_err(text)?;
        }
        let checkout = Self(root);
        for (path, contents) in FILES {
            checkout.write(path, contents)?;
        }
        Ok(checkout)
    }

    fn root(&self) -> &Path {
        &self.0
    }

    fn write(&self, path: &str, contents: &str) -> Result<(), String> {
        let path = self.0.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(text)?;
        }
        fs::write(&path, contents).map_err(text)
    }

    fn remove(&self, path: &str) -> Result<(), String> {
        fs::remove_file(self.0.join(path)).map_err(text)
    }

    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.0.join(path)).ok()
    }

    fn passed(&self) -> Checked {
        let image = image()?;
        for suite in Suite::ALL {
            run(
                self.root(),
                suite,
                &image,
                None,
                |_, _| Ok::<(), String>(()),
            )
            .map_err(text)?;
        }
        Ok(())
    }

    fn campaigned(&self, commit: &str) -> Result<(Receipt, Recorded), String> {
        let receipt = run(
            self.root(),
            Suite::Campaign,
            &image()?,
            Some(commit.to_owned()),
            |_, _| Ok::<(), String>(()),
        )
        .map_err(text)?;
        let inventory = self.read(INVENTORY_PATH).ok_or("no inventory")?;
        self.write(INVENTORY_PATH, &inventory.replace(UNSET_BASE, commit))?;
        let history = Recorded {
            commits: Vec::from([(commit.to_owned(), inventory.into_bytes())]),
            broken: false,
        };
        Ok((receipt, history))
    }
}

struct Recorded {
    commits: Vec<(String, Vec<u8>)>,
    broken: bool,
}

impl History for Recorded {
    fn contains(&self, commit: &str) -> Result<bool, String> {
        if self.broken {
            return Err("git: not found".to_owned());
        }
        Ok(self.commits.iter().any(|(held, _)| held == commit))
    }

    fn inventory_at(&self, commit: &str) -> Result<Vec<u8>, String> {
        if self.broken {
            return Err("git: not found".to_owned());
        }
        self.commits
            .iter()
            .find(|(held, _)| held == commit)
            .map(|(_, inventory)| inventory.clone())
            .ok_or_else(|| format!("{commit} holds no inventory"))
    }
}

impl Drop for Checkout {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn each_suite_covers_the_packages_that_it_builds_with_the_tests_and_targets_that_it_runs() -> Checked
{
    let checkout = Checkout::new("covered")?;
    let inventory = inventory(INVENTORY).map_err(|fault| format!("{fault:?}"))?;
    let covered_by = |suite| covered(checkout.root(), suite, &inventory).map_err(text);
    assert_eq!(covered_by(Suite::Proofs)?, CORE_FILES);
    assert_eq!(
        covered_by(Suite::Mutations)?,
        [
            &CORE_FILES[..],
            &[
                "crates/device-core/tests/app.rs",
                "crates/device-core/tests/midi.rs",
            ],
        ]
        .concat()
    );
    assert_eq!(
        covered_by(Suite::Campaign)?,
        covered_by(Suite::Mutations)?,
        "the campaign builds and tests what the diff run builds and tests"
    );
    assert_eq!(
        covered_by(Suite::Miri)?,
        [&CORE_FILES[..], &["crates/device-core/tests/midi.rs"]].concat()
    );
    assert_eq!(
        covered_by(Suite::Fuzz)?,
        [
            &CORE_FILES[..],
            &[
                "crates/host-link/Cargo.toml",
                "crates/host-link/src/lib.rs",
                "fuzz/Cargo.lock",
                "fuzz/Cargo.toml",
                "fuzz/fuzz_targets/host_frames.rs",
                "fuzz/fuzz_targets/settings_record.rs",
            ],
        ]
        .concat()
    );
    Ok(())
}

#[test]
fn a_package_brings_its_build_script_its_path_dependencies_and_the_lockfile_of_a_registry_dependency()
-> Checked {
    let checkout = Checkout::new("packages")?;
    checkout.write(
        "crates/device-core/Cargo.toml",
        "[package]\nname = \"device-core\"\n\n[dev-dependencies]\nproptest = \"=1.7.0\"\n\n[target.'cfg(unix)'.dependencies]\nunits = { path = \"../units\" }\n",
    )?;
    checkout.write("crates/device-core/build.rs", "fn main() {}\n")?;
    checkout.write("crates/units/Cargo.toml", "[package]\nname = \"units\"\n")?;
    checkout.write("crates/units/src/lib.rs", "pub struct Hertz;\n")?;
    let inventory = inventory(INVENTORY).map_err(|fault| format!("{fault:?}"))?;
    assert_eq!(
        covered(checkout.root(), Suite::Proofs, &inventory).map_err(text)?,
        [
            "Cargo.lock",
            "Cargo.toml",
            "crates/device-core/Cargo.toml",
            "crates/device-core/build.rs",
            "crates/device-core/src/input.rs",
            "crates/device-core/src/input/knob.rs",
            "crates/device-core/src/lib.rs",
            "crates/device-core/src/midi.rs",
            "crates/device-core/src/proofs.rs",
            "crates/units/Cargo.toml",
            "crates/units/src/lib.rs",
        ]
    );
    for dependency in [
        "shared = { path = \"../../../outside\" }",
        "shared = { path = \"/opt/shared\" }",
        "shared = { workspace = true }",
    ] {
        checkout.write(
            "crates/units/Cargo.toml",
            &format!("[package]\nname = \"units\"\n\n[dependencies]\n{dependency}\n"),
        )?;
        let refused = covered(checkout.root(), Suite::Proofs, &inventory)
            .err()
            .map(|fault| fault.path);
        assert_eq!(
            refused.as_deref(),
            Some("crates/units/Cargo.toml"),
            "{dependency}"
        );
    }
    Ok(())
}

#[test]
fn the_digest_frames_each_path_in_byte_order_with_the_length_and_the_bytes_of_its_file() -> Checked
{
    let checkout = Checkout::new("digest")?;
    let digest_of = |paths: &[&str]| digest(checkout.root(), &owned(paths)).map_err(text);
    let given = [
        "crates/device-core/src/input/knob.rs",
        "crates/device-core/src/input.rs",
    ];
    let expected = framed(&[
        (
            "crates/device-core/src/input.rs",
            "pub mod knob;\n".as_bytes(),
        ),
        (
            "crates/device-core/src/input/knob.rs",
            "pub fn step() {}\n".as_bytes(),
        ),
    ]);
    assert_eq!(digest_of(&given)?, expected);

    checkout.write("crates/device-core/src/input.rs", "pub mod knob;")?;
    checkout.write(
        "crates/device-core/src/input/knob.rs",
        "\npub fn step() {}\n",
    )?;
    let moved = digest_of(&given)?;
    assert_ne!(moved, expected, "a byte moved to the next file");
    assert_eq!(
        moved,
        framed(&[
            (
                "crates/device-core/src/input.rs",
                "pub mod knob;".as_bytes()
            ),
            (
                "crates/device-core/src/input/knob.rs",
                "\npub fn step() {}\n".as_bytes(),
            ),
        ])
    );

    checkout.write("crates/device-core/src/input.rs", "pub mod knob;\n")?;
    checkout.write("crates/device-core/src/input/knob.rs", "pub fn step() {}\n")?;
    checkout.write("crates/device-core/src/input/dial.rs", "pub fn step() {}\n")?;
    assert_eq!(digest_of(&given)?, expected);
    let renamed = digest_of(&[
        "crates/device-core/src/input.rs",
        "crates/device-core/src/input/dial.rs",
    ])?;
    assert_ne!(renamed, expected, "a file under another name");
    let added = digest_of(&[
        "crates/device-core/src/input.rs",
        "crates/device-core/src/input/dial.rs",
        "crates/device-core/src/input/knob.rs",
    ])?;
    assert_ne!(added, expected, "an added file");

    let missing = digest(checkout.root(), &owned(&["crates/device-core/src/gone.rs"]));
    assert_eq!(
        missing.err().map(|fault| fault.path).as_deref(),
        Some("crates/device-core/src/gone.rs")
    );
    Ok(())
}

#[test]
fn a_passed_run_writes_the_receipt_of_what_its_suite_ran_over() -> Checked {
    let checkout = Checkout::new("pass")?;
    let image = image()?;
    let mut started = Vec::new();
    let written = run(
        checkout.root(),
        Suite::Proofs,
        &image,
        None,
        |index, sources| {
            started.push((index, sources.to_owned()));
            Ok::<(), String>(())
        },
    )
    .ok();
    let sources = CORE_FILES
        .iter()
        .map(|path| checkout.read(path).map(|contents| (*path, contents)))
        .collect::<Option<Vec<_>>>()
        .ok_or("a file of the core is missing")?;
    let expected = Receipt {
        suite: Suite::Proofs,
        outcome: Outcome::Pass,
        image,
        inventory_sha256: sha256(INVENTORY.as_bytes()),
        sources_sha256: framed(
            &sources
                .iter()
                .map(|(path, contents)| (*path, contents.as_bytes()))
                .collect::<Vec<_>>(),
        ),
        containers: 2,
        tools: tools(),
        commit: None,
    };
    assert_eq!(
        started,
        [
            (0, expected.sources_sha256.clone()),
            (1, expected.sources_sha256.clone())
        ],
        "each container receives the digest that its receipt records"
    );
    assert_eq!(written, Some(expected.clone()));
    assert_eq!(
        checkout
            .read(&receipt_path(Suite::Proofs))
            .map(|contents| parse(&contents)),
        Some(Ok(expected))
    );
    Ok(())
}

#[test]
fn a_container_refuses_covered_files_that_differ_from_the_host() -> Checked {
    let checkout = Checkout::new("view")?;
    let inventory = inventory(INVENTORY).map_err(|fault| format!("{fault:?}"))?;
    let files = covered(checkout.root(), Suite::Proofs, &inventory).map_err(text)?;
    let host = digest(checkout.root(), &files).map_err(text)?;
    assert_eq!(compare(checkout.root(), Suite::Proofs, &host), Ok(()));
    let other = "0".repeat(64);
    assert_eq!(
        compare(checkout.root(), Suite::Proofs, &other),
        Err(ViewFault::Covered {
            host: other.clone(),
            container: host.clone()
        })
    );
    checkout.write("crates/device-core/src/lib.rs", "pub mod changed;\n")?;
    assert!(
        matches!(
            compare(checkout.root(), Suite::Proofs, &host),
            Err(ViewFault::Covered { .. })
        ),
        "a changed covered file has to differ from the digest of the host"
    );
    Ok(())
}

#[test]
fn a_failed_container_records_a_failure_in_place_of_an_earlier_pass() -> Checked {
    let checkout = Checkout::new("failure")?;
    checkout.passed()?;
    let failed = run(checkout.root(), Suite::Fuzz, &image()?, None, |index, _| {
        if index == 1 {
            Err("crash".to_owned())
        } else {
            Ok(())
        }
    });
    assert!(
        matches!(&failed, Err(RunFault::Command { index: 1, error, unwritten: None }) if error == "crash"),
        "{failed:?}"
    );
    let recorded = checkout
        .read(&receipt_path(Suite::Fuzz))
        .map(|contents| parse(&contents));
    assert!(
        matches!(
            recorded,
            Some(Ok(Receipt {
                outcome: Outcome::Fail,
                containers: 2,
                ..
            }))
        ),
        "{recorded:?}"
    );
    let refusal = check(checkout.root(), Suite::Fuzz).err();
    assert_eq!(
        refusal,
        Some(Refusal {
            suite: Suite::Fuzz,
            fault: ReceiptFault::Failed
        })
    );
    let message = refusal
        .map(|refusal| refusal.to_string())
        .unwrap_or_default();
    assert!(
        message.contains("suite fuzz") && message.contains("failed"),
        "{message}"
    );
    Ok(())
}

#[test]
fn a_run_whose_inventory_or_covered_files_change_writes_no_receipt() -> Checked {
    let checkout = Checkout::new("change")?;
    let image = image()?;
    let changed = run(checkout.root(), Suite::Miri, &image, None, |_, _| {
        checkout.write(
            "crates/device-core/src/midi.rs",
            "pub fn value() -> u8 { 1 }\n",
        )
    });
    assert!(matches!(changed, Err(RunFault::Changed)), "{changed:?}");
    assert_eq!(checkout.read(&receipt_path(Suite::Miri)), None);

    checkout.passed()?;
    let passed = checkout.read(&receipt_path(Suite::Proofs));
    let changed = run(checkout.root(), Suite::Proofs, &image, None, |_, _| {
        checkout.write(
            INVENTORY_PATH,
            &INVENTORY.replace("fuzz_runs = 1000", "fuzz_runs = 2000"),
        )
    });
    assert!(matches!(changed, Err(RunFault::Changed)), "{changed:?}");
    assert_eq!(checkout.read(&receipt_path(Suite::Proofs)), passed);
    Ok(())
}

#[test]
fn the_gate_accepts_the_receipt_that_each_suite_wrote_for_its_checkout() -> Checked {
    let checkout = Checkout::new("accept")?;
    let image = image()?;
    for suite in Suite::ALL {
        let written = run(checkout.root(), suite, &image, None, |_, _| {
            Ok::<(), String>(())
        })
        .map_err(text)?;
        assert_eq!(check(checkout.root(), suite), Ok(written));
    }
    Ok(())
}

#[test]
fn the_gate_refuses_a_suite_without_a_receipt_and_names_the_suite_and_the_cause() -> Checked {
    let checkout = Checkout::new("missing")?;
    for suite in Suite::ALL {
        let refusal = check(checkout.root(), suite).err();
        assert_eq!(
            refusal,
            Some(Refusal {
                suite,
                fault: ReceiptFault::Missing
            })
        );
        let name = suite.name();
        let message = refusal
            .map(|refusal| refusal.to_string())
            .unwrap_or_default();
        assert!(
            message.contains(&format!("suite {name} has no receipt"))
                && message.contains(&format!("mise x -- just {name}")),
            "{message}"
        );
    }
    Ok(())
}

#[test]
fn the_gate_refuses_a_receipt_without_a_pass() -> Checked {
    let checkout = Checkout::new("no-pass")?;
    checkout.passed()?;
    let path = receipt_path(Suite::Proofs);
    let passed = checkout.read(&path).ok_or("no receipt of the proofs")?;
    assert!(passed.contains("result = \"pass\""), "{passed}");
    for (result, fault) in [
        ("result = \"fail\"", ReceiptFault::Failed),
        ("result = \"skipped\"", ReceiptFault::Field("result")),
        ("", ReceiptFault::Field("result")),
    ] {
        checkout.write(&path, &passed.replace("result = \"pass\"", result))?;
        assert_eq!(
            check(checkout.root(), Suite::Proofs).err(),
            Some(Refusal {
                suite: Suite::Proofs,
                fault
            }),
            "{result}"
        );
    }
    Ok(())
}

#[test]
fn the_gate_refuses_every_receipt_after_the_inventory_changes() -> Checked {
    let checkout = Checkout::new("inventory")?;
    checkout.passed()?;
    let changed = INVENTORY.replace("fuzz_runs = 1000", "fuzz_runs = 2000");
    checkout.write(INVENTORY_PATH, &changed)?;
    for suite in Suite::ALL {
        let refusal = check(checkout.root(), suite).err();
        assert_eq!(
            refusal,
            Some(Refusal {
                suite,
                fault: ReceiptFault::Inventory {
                    recorded: sha256(INVENTORY.as_bytes()),
                    current: sha256(changed.as_bytes()),
                }
            })
        );
        let message = refusal
            .map(|refusal| refusal.to_string())
            .unwrap_or_default();
        assert!(
            message.contains(&format!("suite {}", suite.name())) && message.contains("inventory"),
            "{message}"
        );
    }
    Ok(())
}

#[test]
fn the_gate_refuses_a_receipt_whose_covered_files_changed_and_keeps_the_others() -> Checked {
    const EVERY: &[Suite] = &Suite::ALL;
    let cases: [(&str, Option<&str>, &[Suite]); 17] = [
        (
            "crates/device-core/src/input/knob.rs",
            Some("pub fn step() -> i8 { 1 }\n"),
            EVERY,
        ),
        (
            "crates/device-core/src/extra.rs",
            Some("pub fn extra() {}\n"),
            EVERY,
        ),
        ("crates/device-core/src/proofs.rs", None, EVERY),
        (
            "crates/device-core/Cargo.toml",
            Some("[package]\nname = \"device-core\"\nedition = \"2024\"\n"),
            EVERY,
        ),
        (
            "crates/device-core/tests/app.rs",
            Some("#[test]\nfn stops() {}\n"),
            &[Suite::Mutations],
        ),
        (
            "crates/device-core/tests/midi.rs",
            Some("#[test]\nfn clamps() {}\n"),
            &[Suite::Mutations, Suite::Miri],
        ),
        (
            "crates/host-link/src/lib.rs",
            Some("pub fn stuff() {}\n"),
            &[Suite::Fuzz],
        ),
        (
            "fuzz/fuzz_targets/host_frames.rs",
            Some("fn main() { let _ = 1; }\n"),
            &[Suite::Fuzz],
        ),
        ("fuzz/Cargo.lock", Some("version = 3\n"), &[Suite::Fuzz]),
        (
            "fuzz/fuzz_targets/profile_record.rs",
            Some("fn main() { let _ = 2; }\n"),
            &[],
        ),
        (
            "crates/device-core/src/notes.txt",
            Some("Still not a source.\n"),
            &[],
        ),
        (
            "crates/device-ui/src/lib.rs",
            Some("pub fn paint() {}\n"),
            &[],
        ),
        ("verification/Dockerfile", Some("FROM busybox\n"), &[]),
        ("Cargo.toml", Some("[workspace]\nmembers = []\n"), EVERY),
        ("Cargo.lock", Some("version = 3\n"), &[]),
        ("fuzz/artifacts/settings_record/crash-2", Some("\u{2}"), &[]),
        (
            "target/debug/build/out.rs",
            Some("pub fn regenerated() {}\n"),
            &[],
        ),
    ];
    for (index, (path, contents, stale)) in cases.into_iter().enumerate() {
        let checkout = Checkout::new(&format!("sources-{index}"))?;
        checkout.passed()?;
        match contents {
            Some(contents) => checkout.write(path, contents)?,
            None => checkout.remove(path)?,
        }
        for suite in Suite::ALL {
            let fault = check(checkout.root(), suite)
                .err()
                .map(|refusal| refusal.fault);
            if stale.contains(&suite) {
                assert!(
                    matches!(fault, Some(ReceiptFault::Sources { .. })),
                    "{path} {suite:?} {fault:?}"
                );
            } else {
                assert_eq!(fault, None, "{path} {suite:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn the_gate_refuses_a_receipt_of_another_suite_of_other_tools_or_of_another_container_count()
-> Checked {
    let checkout = Checkout::new("fields")?;
    checkout.passed()?;
    let path = receipt_path(Suite::Proofs);
    let passed = checkout.read(&path).ok_or("no receipt of the proofs")?;
    for (from, to, fault) in [
        (
            "suite = \"proofs\"",
            "suite = \"miri\"",
            ReceiptFault::Suite(Suite::Miri),
        ),
        (
            "kani = \"0.68.0\"",
            "kani = \"0.69.0\"",
            ReceiptFault::Tools,
        ),
        (
            "containers = 2",
            "containers = 1",
            ReceiptFault::Containers {
                recorded: 1,
                current: 2,
            },
        ),
    ] {
        assert!(passed.contains(from), "{passed}");
        checkout.write(&path, &passed.replace(from, to))?;
        assert_eq!(
            check(checkout.root(), Suite::Proofs).err(),
            Some(Refusal {
                suite: Suite::Proofs,
                fault
            }),
            "{to}"
        );
    }
    Ok(())
}

#[test]
fn the_gate_accepts_a_campaign_of_the_base_commit_after_later_edits_of_the_core() -> Checked {
    let checkout = Checkout::new("campaign")?;
    let (receipt, history) = checkout.campaigned(CAMPAIGN)?;
    assert_eq!(receipt.commit.as_deref(), Some(CAMPAIGN));
    assert_eq!(receipt.containers, 2, "the campaign runs every shard");
    checkout.write(
        "crates/device-core/src/midi.rs",
        "pub fn value() -> u8 { 1 }\n",
    )?;
    assert_eq!(check_campaign(checkout.root(), &history), Ok(receipt));
    Ok(())
}

#[test]
fn the_gate_refuses_a_campaign_of_another_commit_outside_the_history_or_over_another_inventory()
-> Checked {
    let refusal = |checkout: &Checkout, history: &Recorded| {
        check_campaign(checkout.root(), history)
            .err()
            .map(|refusal| refusal.fault)
    };
    let checkout = Checkout::new("campaign-missing")?;
    let (_, history) = checkout.campaigned(CAMPAIGN)?;
    checkout.remove(&receipt_path(Suite::Campaign))?;
    assert_eq!(refusal(&checkout, &history), Some(ReceiptFault::Missing));

    let checkout = Checkout::new("campaign-base")?;
    let (_, history) = checkout.campaigned(CAMPAIGN)?;
    let later = "2222222222222222222222222222222222222222";
    let inventory = checkout.read(INVENTORY_PATH).ok_or("no inventory")?;
    checkout.write(INVENTORY_PATH, &inventory.replace(CAMPAIGN, later))?;
    assert_eq!(
        refusal(&checkout, &history),
        Some(ReceiptFault::Base {
            recorded: CAMPAIGN.to_owned(),
            current: later.to_owned()
        }),
        "the inventory names a later base than the campaign"
    );

    let checkout = Checkout::new("campaign-history")?;
    let (_, mut history) = checkout.campaigned(CAMPAIGN)?;
    history.commits.clear();
    assert_eq!(
        refusal(&checkout, &history),
        Some(ReceiptFault::Unreachable(CAMPAIGN.to_owned()))
    );
    history.broken = true;
    assert!(matches!(
        refusal(&checkout, &history),
        Some(ReceiptFault::History(_))
    ));

    let checkout = Checkout::new("campaign-inventory")?;
    let (_, mut history) = checkout.campaigned(CAMPAIGN)?;
    let other = b"version = 1\n".to_vec();
    history.commits = Vec::from([(CAMPAIGN.to_owned(), other.clone())]);
    assert_eq!(
        refusal(&checkout, &history),
        Some(ReceiptFault::Inventory {
            recorded: sha256(INVENTORY.as_bytes()),
            current: sha256(&other)
        }),
        "the commit holds another inventory than the campaign ran over"
    );

    let checkout = Checkout::new("campaign-tools")?;
    let (_, history) = checkout.campaigned(CAMPAIGN)?;
    let inventory = checkout.read(INVENTORY_PATH).ok_or("no inventory")?;
    checkout.write(
        INVENTORY_PATH,
        &inventory.replace("kani = \"0.68.0\"", "kani = \"0.69.0\""),
    )?;
    assert_eq!(refusal(&checkout, &history), Some(ReceiptFault::Tools));

    let checkout = Checkout::new("campaign-failed")?;
    let (_, history) = checkout.campaigned(CAMPAIGN)?;
    let path = receipt_path(Suite::Campaign);
    let passed = checkout.read(&path).ok_or("no campaign receipt")?;
    checkout.write(
        &path,
        &passed.replace("result = \"pass\"", "result = \"fail\""),
    )?;
    let refused = check_campaign(checkout.root(), &history).err();
    assert_eq!(
        refused.as_ref().map(|refusal| &refusal.fault),
        Some(&ReceiptFault::Failed)
    );
    let message = refused
        .map(|refusal| refusal.to_string())
        .unwrap_or_default();
    assert!(
        message.contains("suite campaign") && message.contains("mise x -- just campaign"),
        "{message}"
    );
    let proofs = passed
        .replace("suite = \"campaign\"", "suite = \"proofs\"")
        .replace(&format!("commit = \"{CAMPAIGN}\"\n"), "");
    checkout.write(&path, &proofs)?;
    assert_eq!(
        refusal(&checkout, &history),
        Some(ReceiptFault::Suite(Suite::Proofs))
    );
    Ok(())
}

#[test]
fn a_receipt_reads_back_as_written_and_refuses_each_malformed_field() -> Checked {
    let receipt = Receipt {
        suite: Suite::Mutations,
        outcome: Outcome::Pass,
        image: image()?,
        inventory_sha256: sha256(b"inventory"),
        sources_sha256: sha256(b"sources"),
        containers: 4,
        tools: tools(),
        commit: None,
    };
    let written = receipt.text();
    assert!(written.starts_with("version = "));
    assert_eq!(parse(&written), Ok(receipt.clone()));
    let failed = Receipt {
        outcome: Outcome::Fail,
        ..receipt.clone()
    };
    assert_eq!(parse(&failed.text()), Ok(failed));
    let campaign = Receipt {
        suite: Suite::Campaign,
        commit: Some(CAMPAIGN.to_owned()),
        ..receipt.clone()
    };
    let campaign_text = campaign.text();
    assert_eq!(parse(&campaign_text), Ok(campaign));
    let commit_line = format!("commit = \"{CAMPAIGN}\"\n");
    assert!(campaign_text.contains(&commit_line), "{campaign_text}");
    for (text, case) in [
        (
            campaign_text.replace(&commit_line, ""),
            "a campaign without its commit",
        ),
        (
            campaign_text.replace(CAMPAIGN, "1111111"),
            "a shortened commit",
        ),
        (
            written.replace(
                "containers = 4\n",
                &format!("containers = 4\n{commit_line}"),
            ),
            "a commit in the receipt of another suite",
        ),
    ] {
        assert_eq!(parse(&text), Err(ReceiptFault::Field("commit")), "{case}");
    }

    let inventory_digest = sha256(b"inventory");
    let sources_digest = sha256(b"sources");
    let shouted = sources_digest.to_uppercase();
    let foreign = IMAGE.replace("sha256:", "sha512:");
    for (from, to, fault) in [
        ("version = 1", "version = 2", ReceiptFault::Version(2)),
        (
            "version = 1",
            "version = \"1\"",
            ReceiptFault::Field("version"),
        ),
        ("version = 1", "", ReceiptFault::Field("version")),
        (
            "suite = \"mutations\"",
            "suite = \"lint\"",
            ReceiptFault::Field("suite"),
        ),
        (IMAGE, "sha256:259e", ReceiptFault::Field("image")),
        (IMAGE, foreign.as_str(), ReceiptFault::Field("image")),
        (
            inventory_digest.as_str(),
            "xyz",
            ReceiptFault::Field("inventory_sha256"),
        ),
        (
            sources_digest.as_str(),
            shouted.as_str(),
            ReceiptFault::Field("sources_sha256"),
        ),
        (
            "containers = 4",
            "containers = 0",
            ReceiptFault::Field("containers"),
        ),
        (
            "cargo_fuzz = \"0.13.2\"",
            "",
            ReceiptFault::Field("tools.cargo_fuzz"),
        ),
    ] {
        assert!(written.contains(from), "{written}");
        assert_eq!(parse(&written.replace(from, to)), Err(fault), "{to}");
    }
    assert!(matches!(parse("suite = "), Err(ReceiptFault::Syntax(_))));
    Ok(())
}

#[test]
fn the_assurance_command_names_each_suite_without_a_receipt_and_passes_receipts_that_hold()
-> Checked {
    let checkout = Checkout::new("command")?;
    let git = |arguments: &[&str]| -> Result<String, String> {
        let output = isolated(Command::new("git"))
            .args([
                "-c",
                "user.name=bench",
                "-c",
                "user.email=bench@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(arguments)
            .current_dir(checkout.root())
            .output()
            .map_err(text)?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).into_owned())
        }
    };
    git(&["init", "-q", "-b", "main"])?;
    git(&["add", "-A"])?;
    git(&["commit", "-q", "-m", "base"])?;
    let head = git(&["rev-parse", "HEAD"])?;
    let gate = || {
        isolated(Command::new(env!("CARGO_BIN_EXE_xtask")))
            .arg("check-assurance")
            .current_dir(checkout.root())
            .output()
            .map_err(text)
    };
    let refused = gate()?;
    let diagnostic = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success(), "{diagnostic}");
    for name in Suite::ALL.map(Suite::name).iter().chain(&["campaign"]) {
        assert!(
            diagnostic.contains(&format!("suite {name} has no receipt")),
            "{diagnostic}"
        );
    }
    checkout.campaigned(&head)?;
    checkout.passed()?;
    let accepted = gate()?;
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    Ok(())
}

#[test]
fn every_selected_package_contributes_its_sources_and_tests_to_the_digest() -> Checked {
    let checkout = Checkout::new("peripheral-sources")?;
    let mut inventory = inventory(INVENTORY).map_err(|fault| format!("{fault:?}"))?;
    for package in [
        "p4knob-bsp",
        "device-runtime",
        "device-sockets",
        "host-link",
    ] {
        let root = format!("crates/{package}");
        checkout.write(
            &format!("{root}/Cargo.toml"),
            &format!("[package]\nname = \"{package}\"\n"),
        )?;
        checkout.write(&format!("{root}/src/lib.rs"), "pub fn send() {}\n")?;
        checkout.write(
            &format!("{root}/tests/link.rs"),
            "#[test]\nfn closes() {}\n",
        )?;
        checkout.write(
            &format!("{root}/tests/suite/epoch.rs"),
            "fn disconnect() {}\n",
        )?;
        inventory.mutation_files.push(format!("{root}/src/lib.rs"));
        inventory.miri_tests.push(format!("{package}::link"));
        inventory.core_harnesses.push(format!("{package}::proof"));
        for suite in [
            Suite::Proofs,
            Suite::Mutations,
            Suite::Campaign,
            Suite::Miri,
        ] {
            let paths = covered(checkout.root(), suite, &inventory).map_err(text)?;
            assert!(
                paths.contains(&format!("{root}/src/lib.rs")),
                "{package} {suite:?}"
            );
            assert_eq!(
                paths.contains(&format!("{root}/tests/link.rs")),
                suite != Suite::Proofs
            );
            if matches!(suite, Suite::Mutations | Suite::Campaign) {
                assert!(paths.contains(&format!("{root}/tests/suite/epoch.rs")));
            }
        }
    }
    Ok(())
}

#[test]
fn embedded_bytes_and_test_modules_are_assurance_inputs() -> Checked {
    let checkout = Checkout::new("embedded")?;
    let manifest = INVENTORY.replace("miri_tests = [\"midi\"]", "miri_tests = [\"suite\"]");
    checkout.write(INVENTORY_PATH, &manifest)?;
    checkout.write(".cargo/config.toml", "[build]\njobs = 2\n")?;
    checkout.write(
        "crates/device-core/src/tables.rs",
        r#"const TABLE: &[u8] = include_bytes!("../assets/icon.bin");"#,
    )?;
    checkout.write("crates/device-core/assets/icon.bin", "bitmap")?;
    checkout.write("crates/device-core/tests/suite/main.rs", "mod trace;")?;
    checkout.write(
        "crates/device-core/tests/suite/trace.rs",
        r#"fn load() { let _ = include_str!(
    "../../../../verification/report.trace"
); }"#,
    )?;
    checkout.write("verification/report.trace", "open")?;
    checkout.passed()?;
    for (path, stale) in [
        (
            "verification/report.trace",
            Vec::from([Suite::Mutations, Suite::Miri]),
        ),
        ("crates/device-core/assets/icon.bin", Suite::ALL.to_vec()),
        (".cargo/config.toml", Suite::ALL.to_vec()),
    ] {
        let previous = checkout.read(path).ok_or("missing source")?;
        checkout.write(path, &format!("{previous}\n"))?;
        for suite in Suite::ALL {
            assert_eq!(
                check(checkout.root(), suite).is_err(),
                stale.contains(&suite),
                "{path} {suite:?}"
            );
        }
        checkout.write(path, &previous)?;
    }
    Ok(())
}

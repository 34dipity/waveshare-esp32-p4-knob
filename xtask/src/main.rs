use device_core::{diagnostics::Sheet, registry::DESK, settings::Setting};
use device_preview::{
    image, plan,
    replay::{OUTPUTS, replay},
    script,
};
use device_ui::{canvas::SIDE, gallery::SAMPLES};
use p4knob_bsp::{bus::DEVICES, pins::RESERVED};
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::OsStr,
    fmt, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
use vendor_trace::{CODEC_SECTIONS, CONTROLLER_SECTIONS, PANEL_SECTIONS, Trace, compare};
use xtask::{
    assets::{self, FIRST_CHARACTER, ICON_SIZES, LAST_CHARACTER, STYLES},
    assurance::Suite,
    components, decisions, emulator,
    firmware::{
        FlashFault, Selection, swapped_buses, swapped_streams, unbound_pins, unhelped_outputs,
    },
    foreign, lint_inheritance, page_style,
    private_copies::PrivateCopies,
    registry::{self, Board, Simulator, Sources},
    retrieval, screens,
    sources::{Inventory, ObservedFile, PRESERVED_DIRECTORY},
    vendor::{Content, Entry, RECORD_FILE, Record, check_tree},
};

mod assistant;
mod dependencies;
mod device;
mod verify;

const COMMANDS: &str = "check, docs, dependencies, sources fetch, assets [check], traces [check], peripherals, screens, sim [arguments], sim-arguments, firmware [all|radio-a|radio-b|idf61], firmware-clippy [all|radio-a|radio-b|idf61], firmware-probe, emulator, assistant-session, flash <port> [radio-a|radio-b|idf61], verification-image, proofs, mutations, fuzz, miri, campaign, check-assurance, fresh-check [revision], verify-container <proofs|mutations|fuzz|miri|campaign> <index>";
const REFERENCES: &str = ".agents/skills/waveshare-esp32-p4-knob/references";
/// The manifest of the copies that one machine keeps because their terms keep the bytes out of the repository.
const PRIVATE_COPIES: &str = "private-copies.toml";
const ASSETS: &str = "crates/device-ui/assets";
const FONT: &str = "upstream/roboto/Roboto.ttf";
const ICONS: &str = "upstream/material-symbols";
const GENERATED: &str = "generated";
const SCREENS: &str = "target/screens";
/// Each directory that holds a `sources.toml` beside its preserved files.
const INVENTORIES: [(&str, Records); 2] =
    [(REFERENCES, Records::Hardware), (ASSETS, Records::Assets)];

#[derive(Debug, Clone, Copy)]
enum Records {
    Hardware,
    Assets,
}

const FIRMWARE_SOURCES: &str = "firmware/src";
/// The manifest of the firmware workspace, whose sources the fast gate formats with the host toolchain.
const FIRMWARE_MANIFEST: &str = "firmware/Cargo.toml";
/// The firmware module that builds every output pin with the first level of its wire.
const OUTPUT_HELPER: &str = "firmware/src/output.rs";
/// The record of the foreign modules of the firmware with the functions that each one calls.
const FOREIGN_RECORD: &str = "verification/unsafe.toml";
/// The lint configuration of the root workspace, whose rules the firmware configuration keeps.
const ROOT_LINTS: &str = "clippy.toml";
/// The lint configuration that the firmware workspace reads instead of the root one.
const FIRMWARE_LINTS: &str = "firmware/clippy.toml";
/// The firmware module whose types stand for the adapters that later work adds.
const PLACEHOLDERS: &str = "firmware/src/absent.rs";
const PERIPHERALS: &str = "verification/peripherals.toml";
const PORTS: &str = "crates/device-runtime/src/ports.rs";
const FAKES: &str = "crates/preview/src/board.rs";
const CASES: &str = "crates/device-runtime/tests/suite/e2e.rs";
/// The directory of the files that the simulator argument check writes, whose name holds a space.
const SIMULATOR_SCRATCH: &str = "target/sim arguments";
/// A script that raises the link, shows two layers, and turns the knob.
const SIMULATOR_SCRIPT: &str = "link up\nwait 600\nturn cw\npress boot\nwait 100\n";
/// The case programs and stubs that run the C components of the firmware on the host.
/// The sheet, the markup, and the script of the simulator page, which the black and white gate reads.
const PAGE_SHEET: &str = "crates/preview/web/page.css";
const PAGE_MARKUP: &str = "crates/preview/web/index.html";
const PAGE_SCRIPT: &str = "crates/preview/web/page.js";
const COMPONENT_CASES: &str = "verification/component-cases";
const COMPONENT_PROGRAMS: &str = "target/component-cases";
/// Each C component with a case program, which includes the source of the component.
const CASED_COMPONENTS: [CasedComponent; 2] = [
    CasedComponent {
        name: "knob_card",
        directory: "firmware/components/knob_card",
        includes: &[".", "include"],
    },
    CasedComponent {
        name: "extconn",
        directory: "vendor/esp-extconn",
        includes: &[
            "src",
            "include",
            "priv_include",
            "priv_include/target/esp32",
        ],
    },
];

/// A C component with a case program named after it.
struct CasedComponent {
    name: &'static str,
    directory: &'static str,
    /// The directories below the component that hold its sources and headers, which follow the stubs.
    includes: &'static [&'static str],
}
const TRACES: &str = "verification/vendor-trace";
const TRACE_PROGRAMS: &str = "target/vendor-trace";
/// The directory that receives the sources that the catalog names by digest and never saves.
const UNSAVED: &str = "target/unsaved-sources";
const COMPILER: &str = "cc";
/// The three promoted warnings stop a stub that no longer fits a preserved source.
///
/// The sanitizers stop a run whose output would depend on undefined behavior.
const COMPILER_OPTIONS: [&str; 7] = [
    "-std=gnu11",
    "-O0",
    "-Werror=implicit-function-declaration",
    "-Werror=incompatible-pointer-types",
    "-Werror=int-conversion",
    "-fsanitize=undefined,address",
    "-fno-sanitize-recover=all",
];
/// The directories of the preserved framework headers, below the references.
const FRAMEWORK_INCLUDES: [&str; 3] = [
    "upstream/esp-idf/components/esp_lcd/include",
    "upstream/esp-idf/components/esp_lcd/interface",
    "upstream/esp-idf/components/esp_common/include",
];

/// One driver with the files that its trace program needs.
///
/// The preserved files lie below the references, and the unsaved ones lie below the directory of unsaved sources.
struct Harness {
    name: &'static str,
    sections: &'static [&'static str],
    includes: &'static [&'static str],
    sources: &'static [&'static str],
    unsaved_includes: &'static [&'static str],
    unsaved_sources: &'static [&'static str],
    /// The compiler options that stand in for the build of the driver's component.
    options: &'static [&'static str],
    /// The libraries that the driver links, which follow the sources on the command line.
    libraries: &'static [&'static str],
}

const HARNESSES: [Harness; 4] = [
    Harness {
        name: "co5300",
        sections: &PANEL_SECTIONS,
        includes: &[
            "upstream/esp_lcd_co5300/include",
            "upstream/esp_lcd_co5300/priv_include",
        ],
        sources: &[
            "upstream/esp_lcd_co5300/esp_lcd_co5300.c",
            "upstream/esp_lcd_co5300/esp_lcd_co5300_mipi.c",
            "upstream/esp_lcd_co5300/esp_lcd_co5300_spi.c",
            "upstream/esp-idf/components/esp_lcd/src/esp_lcd_panel_io.c",
        ],
        unsaved_includes: &[],
        unsaved_sources: &[],
        options: &[],
        libraries: &[],
    },
    Harness {
        name: "cst9217",
        sections: &CONTROLLER_SECTIONS,
        includes: &[
            "upstream/esp_lcd_touch/include",
            "upstream/esp_lcd_touch_cst9217/include",
        ],
        sources: &[
            "upstream/esp_lcd_touch_cst9217/esp_lcd_touch_cst9217.c",
            "upstream/esp_lcd_touch/esp_lcd_touch.c",
            "upstream/esp-idf/components/esp_lcd/src/esp_lcd_panel_io.c",
            "upstream/esp-idf/components/esp_lcd/i2c/esp_lcd_panel_io_i2c_v2.c",
        ],
        unsaved_includes: &[],
        unsaved_sources: &[],
        options: &[],
        libraries: &[],
    },
    Harness {
        name: "es8389",
        sections: &CODEC_SECTIONS,
        includes: &[],
        sources: &[],
        unsaved_includes: &[
            "esp_codec_dev/include",
            "esp_codec_dev/include/codec",
            "esp_codec_dev/interface",
            "esp_codec_dev/device/include",
            "esp_codec_dev/device/private_inc",
        ],
        unsaved_sources: &[
            "esp_codec_dev/device/es8389/es8389.c",
            "esp_codec_dev/src/esp_codec_dev_vol.c",
        ],
        options: &["-DESP_CODEC_DEV_VERSION=\"2.0.0-beta5\""],
        libraries: &["-lm"],
    },
    Harness {
        name: "es7210",
        sections: &CODEC_SECTIONS,
        includes: &[],
        sources: &[],
        unsaved_includes: &[
            "esp_codec_dev/include",
            "esp_codec_dev/include/codec",
            "esp_codec_dev/include/hw_proc",
            "esp_codec_dev/interface",
            "esp_codec_dev/private_inc",
            "esp_codec_dev/device/include",
            "esp_codec_dev/device/private_inc",
            "esp_codec_dev/device/es7210",
        ],
        unsaved_sources: &[
            "esp_codec_dev/device/es7210/es7210.c",
            "esp_codec_dev/src/codec_dev_map.c",
        ],
        options: &["-DESP_CODEC_DEV_VERSION=\"2.0.0-beta5\""],
        libraries: &[],
    },
];
const DECISIONS: &str = "docs/adr";
const VENDORED: &str = "vendor";
const REQUIRED_DOCUMENTS: [&str; 11] = [
    "AGENTS.md",
    "NOTICE",
    ".agents/skills/waveshare-esp32-p4-knob/SKILL.md",
    ".agents/skills/waveshare-esp32-p4-knob/references/hardware.md",
    ".agents/skills/waveshare-esp32-p4-knob/references/parts.md",
    ".agents/skills/waveshare-esp32-p4-knob/references/interaction.md",
    ".agents/skills/waveshare-esp32-p4-knob/references/development.md",
    ".agents/skills/waveshare-esp32-p4-knob/references/verification.md",
    ".agents/skills/waveshare-esp32-p4-knob/references/source-catalog.md",
    "docs/acceptance/device-measurements.toml",
    "docs/usage/first-flash.md",
];

#[derive(Debug)]
struct TaskError(String);

impl fmt::Display for TaskError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for TaskError {}

fn at(path: &Path, error: impl fmt::Display) -> TaskError {
    TaskError(format!("{}: {error}", path.display()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Task {
    Check,
    Docs,
    Dependencies,
    FetchSources,
    Assets(Generated),
    Traces(Generated),
    Peripherals,
    Screens,
    /// Runs the simulator with the arguments that follow the command.
    Simulate(Vec<String>),
    SimulatorArguments,
    Firmware(Selection),
    FirmwareClippy(Selection),
    FirmwareProbe,
    /// Downloads and unpacks the pinned emulator for this host.
    Emulator,
    AssistantSession,
    VerificationImage,
    Bounded(Suite),
    /// Compares the receipt of each bounded suite with the checkout.
    CheckAssurance,
    /// Runs the fast gate in a new detached worktree of a revision.
    FreshCheck(String),
    VerifyContainer(Suite, usize),
    /// Writes the device image of a variant to the device on a serial port.
    Flash {
        port: String,
        variant: String,
    },
}

/// What to do with newly generated coverage tables and driver traces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Generated {
    Write,
    Compare,
}

fn parse(arguments: &[String]) -> Result<Task, TaskError> {
    let mut arguments = arguments.iter().map(String::as_str);
    let task = match arguments.next() {
        None => {
            return Err(TaskError(format!(
                "missing command; expected one of: {COMMANDS}"
            )));
        }
        Some("check") => Task::Check,
        Some("docs") => Task::Docs,
        Some("dependencies") => Task::Dependencies,
        Some(command @ ("firmware" | "firmware-clippy")) => {
            let selection = match arguments.next() {
                None => Selection::All,
                Some(name) => Selection::parse(name).ok_or_else(|| {
                    TaskError(format!(
                        "unknown firmware variant: {name}; expected one of: {COMMANDS}"
                    ))
                })?,
            };
            if command == "firmware" {
                Task::Firmware(selection)
            } else {
                Task::FirmwareClippy(selection)
            }
        }
        Some("firmware-probe") => Task::FirmwareProbe,
        Some("emulator") => Task::Emulator,
        Some("assistant-session") => Task::AssistantSession,
        Some("verification-image") => Task::VerificationImage,
        Some("check-assurance") => Task::CheckAssurance,
        Some("fresh-check") => Task::FreshCheck(arguments.next().unwrap_or("HEAD").to_owned()),
        Some("verify-container") => {
            let name = arguments.next().unwrap_or_default();
            let suite = Suite::parse(name).ok_or_else(|| {
                TaskError(format!(
                    "unknown suite: {name}; expected one of: {COMMANDS}"
                ))
            })?;
            let index = arguments
                .next()
                .and_then(|index| index.parse().ok())
                .ok_or_else(|| {
                    TaskError(format!(
                        "missing command index; expected one of: {COMMANDS}"
                    ))
                })?;
            Task::VerifyContainer(suite, index)
        }
        Some(name @ ("proofs" | "mutations" | "fuzz" | "miri" | "campaign")) => {
            Task::Bounded(Suite::parse(name).ok_or_else(|| {
                TaskError(format!(
                    "unknown suite: {name}; expected one of: {COMMANDS}"
                ))
            })?)
        }
        Some("flash") => {
            let port = arguments.next().unwrap_or_default().to_owned();
            let variant = arguments.next().unwrap_or("radio-a").to_owned();
            Task::Flash { port, variant }
        }
        Some("peripherals") => Task::Peripherals,
        Some("screens") => Task::Screens,
        Some("sim") => return Ok(Task::Simulate(arguments.map(str::to_owned).collect())),
        Some("sim-arguments") => Task::SimulatorArguments,
        Some(command @ ("assets" | "traces")) => {
            let mode = match arguments.next() {
                None => Generated::Write,
                Some("check") => Generated::Compare,
                Some(other) => {
                    return Err(TaskError(format!(
                        "unknown command: {command} {other}; expected one of: {COMMANDS}"
                    )));
                }
            };
            if command == "assets" {
                Task::Assets(mode)
            } else {
                Task::Traces(mode)
            }
        }
        Some("sources") => match arguments.next() {
            Some("fetch") => Task::FetchSources,
            Some(other) => {
                return Err(TaskError(format!(
                    "unknown command: sources {other}; expected one of: {COMMANDS}"
                )));
            }
            None => {
                return Err(TaskError(format!(
                    "missing command after sources; expected one of: {COMMANDS}"
                )));
            }
        },
        Some(other) => {
            return Err(TaskError(format!(
                "unknown command: {other}; expected one of: {COMMANDS}"
            )));
        }
    };
    match arguments.next() {
        Some(surplus) => Err(TaskError(format!("unexpected argument: {surplus}"))),
        None => Ok(task),
    }
}

fn run(program: &str, arguments: &[&str]) -> Result<(), TaskError> {
    println!("phase=command program={program} args={arguments:?}");
    let status = Command::new(program)
        .args(arguments)
        .status()
        .map_err(|error| TaskError(format!("{program}: {error}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(TaskError(format!(
            "{program} {} failed: {status}",
            arguments.join(" ")
        )))
    }
}

fn digest(path: &Path) -> Result<String, TaskError> {
    let bytes = fs::read(path).map_err(|error| at(path, error))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

fn observe(
    directory: &Path,
    relative: &str,
    files: &mut Vec<ObservedFile>,
) -> Result<(), TaskError> {
    let mut entries = fs::read_dir(directory)
        .map_err(|error| at(directory, error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| at(directory, error))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| at(&path, "file name is not UTF-8"))?;
        let local_file = if relative.is_empty() {
            name.to_owned()
        } else {
            format!("{relative}/{name}")
        };
        let kind = entry.file_type().map_err(|error| at(&path, error))?;
        if kind.is_dir() {
            observe(&path, &local_file, files)?;
        } else if kind.is_file() {
            files.push(ObservedFile {
                local_file,
                sha256: digest(&path)?,
            });
        } else {
            return Err(at(&path, "preserved sources hold regular files only"));
        }
    }
    Ok(())
}

fn preserved(references: &Path) -> Result<Vec<ObservedFile>, TaskError> {
    let directory = references.join(PRESERVED_DIRECTORY);
    let mut files = Vec::new();
    if directory.is_dir() {
        observe(&directory, PRESERVED_DIRECTORY, &mut files)?;
    }
    Ok(files)
}

fn inventory(directory: &Path, records: Records) -> Result<Inventory, TaskError> {
    let path = directory.join("sources.toml");
    let text = fs::read_to_string(&path).map_err(|error| at(&path, error))?;
    match records {
        Records::Hardware => Inventory::parse(&text),
        Records::Assets => Inventory::parse_assets(&text),
    }
    .map_err(|fault| at(&path, fault))
}

fn docs() -> Result<(), TaskError> {
    for document in REQUIRED_DOCUMENTS {
        let path = Path::new(document);
        let length = fs::metadata(path).map_err(|error| at(path, error))?.len();
        if length == 0 {
            return Err(at(path, "development reference is empty"));
        }
    }
    let mut sources = 0;
    for (directory, records) in INVENTORIES {
        let directory = Path::new(directory);
        let inventory = inventory(directory, records)?;
        inventory
            .check_preserved(&preserved(directory)?)
            .map_err(|fault| at(directory, fault))?;
        sources += inventory.sources().len();
    }
    let copies = private_copies()?;
    let directory = Path::new(DECISIONS);
    let mut records: Vec<PathBuf> = fs::read_dir(directory)
        .map_err(|error| at(directory, error))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()
        .map_err(|error| at(directory, error))?;
    records.retain(|path| path.extension().is_some_and(|extension| extension == "md"));
    records.sort();
    if records.is_empty() {
        return Err(at(directory, "no decision record"));
    }
    for record in &records {
        let text = fs::read_to_string(record).map_err(|error| at(record, error))?;
        decisions::check(&text).map_err(|fault| at(record, fault))?;
    }
    let vendored = vendored()?;
    println!(
        "Development references, {sources} sources, {copies} private copies, {} decision records, and {vendored} vendored trees passed",
        records.len()
    );
    Ok(())
}

/// Reads the manifest of private copies, requires that the hardware inventory describes none of its sources, and returns the count of copies.
///
/// The gate reads no copy, because a checkout on another machine holds none.
fn private_copies() -> Result<usize, TaskError> {
    let references = Path::new(REFERENCES);
    let path = references.join(PRIVATE_COPIES);
    let text = fs::read_to_string(&path).map_err(|error| at(&path, error))?;
    let copies = PrivateCopies::parse(&text).map_err(|fault| at(&path, fault))?;
    copies
        .check_apart(&inventory(references, Records::Hardware)?)
        .map_err(|shared| at(&path, shared))?;
    Ok(copies.copies().len())
}

fn archive_entries(path: &Path) -> Result<Vec<Entry>, TaskError> {
    let file = fs::File::open(path).map_err(|error| at(path, error))?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let mut entries = Vec::new();
    for entry in archive.entries().map_err(|error| at(path, error))? {
        let mut entry = entry.map_err(|error| at(path, error))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let relative: PathBuf = entry
            .path()
            .map_err(|error| at(path, error))?
            .components()
            .skip(1)
            .collect();
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| at(path, error))?;
        entries.push(Entry {
            path: relative
                .to_str()
                .ok_or_else(|| at(path, "archive path is not UTF-8"))?
                .to_owned(),
            sha256: format!("{:x}", Sha256::digest(bytes)),
        });
    }
    Ok(entries)
}

fn vendored() -> Result<usize, TaskError> {
    let root = Path::new(VENDORED);
    let mut trees: Vec<PathBuf> = fs::read_dir(root)
        .map_err(|error| at(root, error))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()
        .map_err(|error| at(root, error))?;
    trees.retain(|path| path.is_dir());
    trees.sort();
    for tree in &trees {
        let record_path = tree.join(RECORD_FILE);
        let text = fs::read_to_string(&record_path).map_err(|error| at(&record_path, error))?;
        let record = Record::parse(&text).map_err(|fault| at(&record_path, fault))?;
        let (upstream, archive) = match record.content() {
            Content::Archive { file, sha256 } => {
                let archive = tree.join(file);
                if digest(&archive)? != *sha256 {
                    return Err(at(&archive, "archive differs from its recorded sha256"));
                }
                (archive_entries(&archive)?, Some(file.as_str()))
            }
            Content::Files(files) => (files.clone(), None),
        };
        let mut observed = Vec::new();
        observe(tree, ".", &mut observed)?;
        let files: Vec<Entry> = observed
            .into_iter()
            .filter_map(|file| {
                let path = file.local_file.strip_prefix("./")?;
                (path != RECORD_FILE && Some(path) != archive).then(|| Entry {
                    path: path.to_owned(),
                    sha256: file.sha256,
                })
            })
            .collect();
        check_tree(record.modified_files(), &upstream, &files).map_err(|fault| at(tree, fault))?;
    }
    Ok(trees.len())
}

fn fetch_sources() -> Result<(), TaskError> {
    let mut retrieved = 0_usize;
    for (directory, records) in INVENTORIES {
        retrieved += fetch_into(Path::new(directory), records)?;
    }
    println!("Retrieved {retrieved} preserved sources");
    let unsaved = require_unsaved(&inventory(Path::new(REFERENCES), Records::Hardware)?)?;
    println!("Retrieved {unsaved} unsaved sources into {UNSAVED}");
    Ok(())
}

/// Retrieves the absent and altered files of one inventory and returns their count.
fn fetch_into(directory: &Path, records: Records) -> Result<usize, TaskError> {
    let inventory = inventory(directory, records)?;
    let observed = preserved(directory)?;
    let mut retrieved = 0_usize;
    for source in inventory.retrievals(&observed) {
        let Some(file) = source.preserved() else {
            continue;
        };
        retrieve(
            source.url(),
            &directory.join(file.local_file()),
            file.sha256(),
        )?;
        retrieved += 1;
    }
    Ok(retrieved)
}

/// Retrieves one file beside its destination and moves it there when its digest equals the recorded one.
fn retrieve(url: &str, destination: &Path, sha256: &str) -> Result<(), TaskError> {
    let parent = destination
        .parent()
        .ok_or_else(|| at(destination, "retrieved path has no directory"))?;
    fs::create_dir_all(parent).map_err(|error| at(parent, error))?;
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| at(destination, "retrieved path has no UTF-8 file name"))?;
    let partial = destination.with_file_name(format!("{name}.partial"));
    let target = partial
        .to_str()
        .ok_or_else(|| at(&partial, "path is not UTF-8"))?;
    run(
        "curl",
        &[
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--output",
            target,
            url,
        ],
    )?;
    retrieval::settle(&partial, destination, sha256).map_err(|fault| at(destination, fault))
}

/// The files of the directory that receives unsaved sources.
fn unsaved() -> Result<Vec<ObservedFile>, TaskError> {
    let directory = Path::new(UNSAVED);
    let mut files = Vec::new();
    if directory.is_dir() {
        observe(directory, "", &mut files)?;
    }
    Ok(files)
}

/// Retrieves the absent and altered unsaved files, then requires that the directory holds the recorded bytes and nothing else.
///
/// The directory lies below the build directory, which any build may change, so every caller hashes every file again.
fn require_unsaved(inventory: &Inventory) -> Result<usize, TaskError> {
    let directory = Path::new(UNSAVED);
    let observed = unsaved()?;
    let mut retrieved = 0_usize;
    for source in inventory.unsaved_retrievals(&observed) {
        let Some(file) = source.unsaved() else {
            continue;
        };
        retrieve(source.url(), &directory.join(file.file()), file.sha256())?;
        retrieved += 1;
    }
    inventory
        .check_unsaved(&unsaved()?)
        .map_err(|fault| at(directory, fault))?;
    Ok(retrieved)
}

/// Renders the coverage tables from the pinned files, then writes them or compares them with the committed ones.
fn tables(mode: Generated) -> Result<(), TaskError> {
    let directory = Path::new(ASSETS);
    inventory(directory, Records::Assets)?
        .check_preserved(&preserved(directory)?)
        .map_err(|fault| at(directory, fault))?;
    let font_path = directory.join(FONT);
    let font = fs::read(&font_path).map_err(|error| at(&font_path, error))?;
    let faces = STYLES
        .iter()
        .map(|style| assets::face(&font, *style, FIRST_CHARACTER..=LAST_CHARACTER))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|fault| at(&font_path, fault))?;

    let icon_directory = directory.join(ICONS);
    let mut outlines: Vec<PathBuf> = fs::read_dir(&icon_directory)
        .map_err(|error| at(&icon_directory, error))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()
        .map_err(|error| at(&icon_directory, error))?;
    outlines.retain(|path| path.extension().is_some_and(|extension| extension == "svg"));
    outlines.sort();
    let mut icons = Vec::with_capacity(outlines.len());
    for path in &outlines {
        let name = path
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or_else(|| at(path, "icon file name is not UTF-8"))?;
        let outline = fs::read_to_string(path).map_err(|error| at(path, error))?;
        let coverages = ICON_SIZES
            .iter()
            .map(|size| assets::icon(name, &outline, *size))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|fault| at(path, fault))?;
        icons.push((
            assets::variant(name).map_err(|fault| at(path, fault))?,
            coverages,
        ));
    }

    let generated = directory.join(GENERATED);
    let files = [
        (
            "text.bin",
            assets::text_table(&faces).map_err(|fault| at(&font_path, fault))?,
        ),
        (
            "icons.bin",
            assets::icon_table(&ICON_SIZES, &icons).map_err(|fault| at(&icon_directory, fault))?,
        ),
    ];
    for (file, bytes) in &files {
        let path = generated.join(file);
        match mode {
            Generated::Write => {
                fs::create_dir_all(&generated).map_err(|error| at(&generated, error))?;
                fs::write(&path, bytes).map_err(|error| at(&path, error))?;
            }
            Generated::Compare => {
                let committed = fs::read(&path).ok();
                assets::drift(&path.display().to_string(), bytes, committed.as_deref())
                    .map_err(|fault| TaskError(fault.to_string()))?;
            }
        }
    }
    println!(
        "Coverage tables for {} text styles and {} icons {}",
        faces.len(),
        icons.len(),
        match mode {
            Generated::Write => "written",
            Generated::Compare => "match the pinned files",
        }
    );
    Ok(())
}

/// Runs a program and returns what it wrote to its standard output.
fn capture(program: &str, arguments: &[&str]) -> Result<Vec<u8>, TaskError> {
    println!("phase=command program={program} args={arguments:?}");
    let output = Command::new(program)
        .args(arguments)
        .output()
        .map_err(|error| TaskError(format!("{program}: {error}")))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(TaskError(format!(
            "{program} failed: {}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )))
    }
}

/// Compiles each case program with the stubs and the source of its component, runs it, and counts the passed cases.
fn component_cases() -> Result<(), TaskError> {
    let directory = Path::new(COMPONENT_CASES);
    let programs = Path::new(COMPONENT_PROGRAMS);
    fs::create_dir_all(programs).map_err(|error| at(programs, error))?;
    let text = |path: PathBuf| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| at(&path, "path is not UTF-8"))
    };
    let mut passed = 0;
    for cased in &CASED_COMPONENTS {
        let component = Path::new(cased.directory);
        let program = text(programs.join(cased.name))?;
        let mut arguments: Vec<String> = COMPILER_OPTIONS
            .iter()
            .map(|&flag| flag.to_owned())
            .collect();
        arguments.extend(["-I".to_owned(), text(directory.join("stubs"))?]);
        for include in cased.includes {
            arguments.extend(["-I".to_owned(), text(component.join(include))?]);
        }
        arguments.extend([
            "-o".to_owned(),
            program.clone(),
            text(directory.join(format!("harness/{}_cases.c", cased.name)))?,
        ]);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        capture(COMPILER, &arguments)?;
        let printed = String::from_utf8(capture(&program, &[])?)
            .map_err(|error| TaskError(format!("{program}: {error}")))?;
        passed += components::passed_cases(&printed).map_err(|fault| at(component, fault))?;
    }
    println!(
        "C components pass {passed} host cases in {} case programs",
        CASED_COMPONENTS.len()
    );
    Ok(())
}

/// Compiles the drivers with the recording stubs, runs them, and writes or compares their traces.
///
/// The preserved drivers have to equal their records.
/// The task retrieves each absent unsaved file and hashes every unsaved file before any compiler runs.
fn traces(mode: Generated) -> Result<(), TaskError> {
    let references = Path::new(REFERENCES);
    let inventory = inventory(references, Records::Hardware)?;
    inventory
        .check_preserved(&preserved(references)?)
        .map_err(|fault| at(references, fault))?;
    require_unsaved(&inventory)?;
    let unsaved = Path::new(UNSAVED);
    let directory = Path::new(TRACES);
    let programs = Path::new(TRACE_PROGRAMS);
    fs::create_dir_all(programs).map_err(|error| at(programs, error))?;
    let text = |path: PathBuf| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| at(&path, "path is not UTF-8"))
    };
    let stubs = text(directory.join("stubs"))?;
    let forced = text(directory.join("stubs/host.h"))?;
    let recorder = text(directory.join("stubs/recorder.c"))?;
    for harness in &HARNESSES {
        let program = text(programs.join(harness.name))?;
        let main = text(directory.join(format!("harness/{}.c", harness.name)))?;
        let mut arguments: Vec<String> = COMPILER_OPTIONS
            .iter()
            .map(|&flag| flag.to_owned())
            .collect();
        arguments.extend(harness.options.iter().map(|&option| option.to_owned()));
        arguments.extend(["-include".to_owned(), forced.clone()]);
        arguments.extend(["-I".to_owned(), stubs.clone()]);
        for include in FRAMEWORK_INCLUDES.iter().chain(harness.includes) {
            arguments.extend(["-I".to_owned(), text(references.join(include))?]);
        }
        for include in harness.unsaved_includes {
            arguments.extend(["-I".to_owned(), text(unsaved.join(include))?]);
        }
        arguments.extend(["-o".to_owned(), program.clone(), main, recorder.clone()]);
        for source in harness.sources {
            arguments.push(text(references.join(source))?);
        }
        for source in harness.unsaved_sources {
            arguments.push(text(unsaved.join(source))?);
        }
        arguments.extend(harness.libraries.iter().map(|&library| library.to_owned()));
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        capture(COMPILER, &arguments)?;
        let generated = String::from_utf8(capture(&program, &[])?)
            .map_err(|error| TaskError(format!("{program}: {error}")))?;
        let path = directory.join(format!("traces/{}.trace", harness.name));
        Trace::parse(&generated)
            .and_then(|trace| trace.require(harness.sections))
            .map_err(|fault| at(&path, fault))?;
        match mode {
            Generated::Write => {
                let parent = directory.join("traces");
                fs::create_dir_all(&parent).map_err(|error| at(&parent, error))?;
                fs::write(&path, &generated).map_err(|error| at(&path, error))?;
            }
            Generated::Compare => {
                let committed = fs::read_to_string(&path).ok();
                compare(
                    &path.display().to_string(),
                    &generated,
                    committed.as_deref(),
                )
                .map_err(|fault| TaskError(fault.to_string()))?;
            }
        }
    }
    println!(
        "Driver traces of {} harnesses {}",
        HARNESSES.len(),
        match mode {
            Generated::Write => "written",
            Generated::Compare => "match their sources",
        }
    );
    Ok(())
}

/// Collects the Rust source files below a directory in a stable order.
fn rust_sources(directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), TaskError> {
    let mut entries = fs::read_dir(directory)
        .map_err(|error| at(directory, error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| at(directory, error))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            rust_sources(&path, files)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    Ok(())
}

/// Compares the peripheral registry with the runtime ports, the fakes, the end-to-end cases, and the board crate.
fn peripherals() -> Result<(), TaskError> {
    let read = |path: &str| {
        let path = Path::new(path);
        fs::read_to_string(path).map_err(|error| at(path, error))
    };
    let (ports, fakes, cases) = (read(PORTS)?, read(FAKES)?, read(CASES)?);
    let mut firmware = Vec::new();
    rust_sources(Path::new(FIRMWARE_SOURCES), &mut firmware)?;
    let (mut adapters, mut placeholders) = (String::new(), String::new());
    for file in &firmware {
        let source = fs::read_to_string(file).map_err(|error| at(file, error))?;
        if file == Path::new(PLACEHOLDERS) {
            placeholders.push_str(&source);
        } else {
            adapters.push_str(&source);
        }
    }
    let bus_devices = DEVICES.map(|device| device.name);
    let wires = RESERVED.map(|wire| wire.name);
    let coverage = registry::check(
        &read(PERIPHERALS)?,
        &Sources {
            ports: &ports,
            fakes: &fakes,
            cases: &cases,
            simulator: Simulator {
                commands: &script::COMMANDS,
                outputs: &OUTPUTS,
                options: &plan::OPTIONS,
            },
            settings: &Setting::ALL.map(Setting::name),
            pages: &Sheet::ALL.map(Sheet::name),
            adapters: &adapters,
            placeholders: &placeholders,
        },
        &Board {
            bus_devices: &bus_devices,
            wires: &wires,
        },
    )
    .map_err(|fault| at(Path::new(PERIPHERALS), fault))?;
    println!(
        "Peripheral registry covers {} ports, {} end-to-end cases, {} simulator names, and {} settings, with {} records without a port and {} deferred records",
        coverage.implemented,
        coverage.cases,
        coverage.simulated,
        coverage.settings,
        coverage.portless,
        coverage.deferred
    );
    println!(
        "Firmware adapters fill {} ports, and placeholders fill {} ports until later work",
        coverage.firmware, coverage.placeholders
    );
    Ok(())
}

/// Rejects `unsafe` outside the foreign directory and a foreign call that the record of its module lacks.
fn foreign_calls() -> Result<(), TaskError> {
    let mut files = Vec::new();
    rust_sources(Path::new(FIRMWARE_SOURCES), &mut files)?;
    let mut sources = Vec::new();
    for file in &files {
        let source = fs::read_to_string(file).map_err(|error| at(file, error))?;
        sources.push((text_path(file)?.to_owned(), source));
    }
    let borrowed: Vec<(&str, &str)> = sources
        .iter()
        .map(|(path, source)| (path.as_str(), source.as_str()))
        .collect();
    let record = Path::new(FOREIGN_RECORD);
    let coverage = foreign::check(
        &borrowed,
        &fs::read_to_string(record).map_err(|error| at(record, error))?,
    )
    .map_err(|fault| at(record, fault))?;
    println!(
        "Foreign calls stay in {} recorded modules, which call {} functions",
        coverage.modules, coverage.functions
    );
    Ok(())
}

/// Refuses a firmware lint configuration that lacks a rule of the root configuration.
fn lint_rules() -> Result<(), TaskError> {
    let root = Path::new(ROOT_LINTS);
    let firmware = Path::new(FIRMWARE_LINTS);
    let absent = lint_inheritance::missing(
        &fs::read_to_string(root).map_err(|error| at(root, error))?,
        &fs::read_to_string(firmware).map_err(|error| at(firmware, error))?,
    )
    .map_err(|fault| at(firmware, fault))?;
    if !absent.is_empty() {
        return Err(at(
            firmware,
            format!(
                "the configuration lacks these rules of the root configuration: {}",
                absent.join(", ")
            ),
        ));
    }
    println!("The firmware lint configuration keeps every rule of the root configuration");
    Ok(())
}

/// Refuses a style of the simulator page other than black and white, in its sheet, its markup, or its script.
fn page_style() -> Result<(), TaskError> {
    let read = |path: &str| fs::read_to_string(path).map_err(|error| at(Path::new(path), error));
    let refused: Vec<String> = [
        page_style::refused_sheet(&read(PAGE_SHEET)?),
        page_style::refused_markup(&read(PAGE_MARKUP)?),
        page_style::refused_script(&read(PAGE_SCRIPT)?),
    ]
    .concat();
    if !refused.is_empty() {
        return Err(TaskError(format!(
            "the simulator page breaks its black and white rule: {}",
            refused.join("; ")
        )));
    }
    println!("The simulator page keeps black and white in its sheet, its markup, and its script");
    Ok(())
}

/// The path as text, which the gates compare with recorded paths.
fn text_path(path: &Path) -> Result<&str, TaskError> {
    path.to_str()
        .ok_or_else(|| at(path, "the path isn't UTF-8 text"))
}

/// Rejects firmware source that takes a pin without binding it to a wire of the board crate.
fn bindings() -> Result<(), TaskError> {
    let mut files = Vec::new();
    rust_sources(Path::new(FIRMWARE_SOURCES), &mut files)?;
    if files.is_empty() {
        return Err(at(Path::new(FIRMWARE_SOURCES), "no firmware source"));
    }
    let mut unbound = Vec::new();
    let mut unhelped = Vec::new();
    let mut swapped = Vec::new();
    let mut streams = Vec::new();
    for file in &files {
        let source = fs::read_to_string(file).map_err(|error| at(file, error))?;
        unbound.extend(
            unbound_pins(&source)
                .into_iter()
                .map(|line| format!("{}:{line}", file.display())),
        );
        swapped.extend(
            swapped_buses(&source)
                .into_iter()
                .map(|line| format!("{}:{line}", file.display())),
        );
        streams.extend(
            swapped_streams(&source)
                .into_iter()
                .map(|line| format!("{}:{line}", file.display())),
        );
        if file != Path::new(OUTPUT_HELPER) {
            unhelped.extend(
                unhelped_outputs(&source)
                    .into_iter()
                    .map(|line| format!("{}:{line}", file.display())),
            );
        }
    }
    if !unbound.is_empty() {
        return Err(TaskError(format!(
            "firmware takes a pin outside the board crate's wire macro at {}",
            unbound.join(", ")
        )));
    }
    if !swapped.is_empty() {
        return Err(TaskError(format!(
            "firmware builds a bus driver without the data wire first and the clock wire second at {}",
            swapped.join(", ")
        )));
    }
    if !streams.is_empty() {
        return Err(TaskError(format!(
            "firmware builds a stream driver without the wires of its builder in their order at {}",
            streams.join(", ")
        )));
    }
    if !unhelped.is_empty() {
        return Err(TaskError(format!(
            "firmware builds an output pin outside {OUTPUT_HELPER}, which gives each output its first level, at {}",
            unhelped.join(", ")
        )));
    }
    println!(
        "Pin fields in {} firmware sources are bound to board wires, and every output takes its first level",
        files.len()
    );
    Ok(())
}

/// Writes one image per sample frame and prints the digest that the frame tests record.
fn export_screens() -> Result<(), TaskError> {
    let directory = Path::new(SCREENS);
    fs::create_dir_all(directory).map_err(|error| at(directory, error))?;
    for sample in SAMPLES {
        let frame = screens::render(&sample);
        let path = directory.join(format!("{}.png", sample.name));
        let image = screens::encode(u32::from(SIDE), &frame).map_err(|fault| at(&path, fault))?;
        fs::write(&path, image).map_err(|error| at(&path, error))?;
        println!(
            "screen={} sha256={:x} image={}",
            sample.name,
            Sha256::digest(&frame),
            path.display()
        );
    }
    Ok(())
}

/// Runs the simulator program with the arguments of the caller.
fn simulate(arguments: &[String]) -> Result<(), TaskError> {
    let status = Command::new("cargo")
        .args(["run", "--locked", "--quiet", "-p", "native-preview", "--"])
        .args(arguments)
        .status()
        .map_err(|error| TaskError(format!("cargo: {error}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(TaskError(format!("the simulator failed: {status}")))
    }
}

/// Runs the simulator through the command runner, as a person does.
///
/// A run that fails gives what it wrote to its error stream.
fn through_the_runner(arguments: &[&OsStr]) -> Result<Result<(), String>, TaskError> {
    let output = Command::new("just")
        .arg("sim")
        .args(arguments)
        .output()
        .map_err(|error| TaskError(format!("just: {error}")))?;
    Ok(if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    })
}

/// Runs the fast gate in a new detached worktree of a revision, which holds the tracked files of that revision and no ignored file of this checkout.
///
/// A pass removes the worktree, and a failed gate leaves it in place and names its path.
/// Removal without force refuses a worktree that the gate changed, so such a change fails the check too.
/// Downloads the pinned emulator for this host, checks its digest, and unpacks it under the target directory.
///
/// An installed copy of the pinned release stays, and an archive whose digest differs stays out of the target directory.
fn install_emulator() -> Result<(), TaskError> {
    let root = Path::new(emulator::ROOT);
    let program = emulator::installed(root);
    if program.is_file() {
        println!(
            "Emulator {} stays installed at {}",
            emulator::RELEASE,
            program.display()
        );
        return Ok(());
    }
    let chosen = emulator::asset(env::consts::OS, env::consts::ARCH).ok_or_else(|| {
        TaskError(format!(
            "release {} holds no emulator for {} on {}",
            emulator::RELEASE,
            env::consts::OS,
            env::consts::ARCH
        ))
    })?;
    let archive = root.join("downloads").join(chosen.name);
    retrieve(&emulator::url(chosen), &archive, chosen.sha256)?;
    let unpacked = root.join(emulator::RELEASE);
    fs::create_dir_all(&unpacked).map_err(|error| at(&unpacked, error))?;
    let text = |path: &Path| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| at(path, "path is not UTF-8"))
    };
    run("tar", &["-xJf", &text(&archive)?, "-C", &text(&unpacked)?])?;
    if !program.is_file() {
        return Err(at(&program, "the unpacked archive holds no emulator here"));
    }
    println!(
        "Emulator {} installed at {}",
        emulator::RELEASE,
        program.display()
    );
    Ok(())
}

fn fresh_check(revision: &str) -> Result<(), TaskError> {
    run(
        "git",
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{revision}^{{commit}}"),
        ],
    )?;
    let worktree = env::temp_dir().join("p4knob-fresh-check");
    if worktree.exists() {
        return Err(at(
            &worktree,
            "an earlier fresh check left its worktree; remove it with `git worktree remove`",
        ));
    }
    let path = worktree
        .to_str()
        .ok_or_else(|| at(&worktree, "the path isn't UTF-8"))?;
    run("git", &["worktree", "add", "--detach", path, revision])?;
    println!(
        "phase=command program=mise args=[\"x\", \"--\", \"just\", \"check\"] directory={path}"
    );
    let status = Command::new("mise")
        .args(["x", "--", "just", "check"])
        .current_dir(&worktree)
        .env("MISE_TRUSTED_CONFIG_PATHS", &worktree)
        .status()
        .map_err(|error| TaskError(format!("mise: {error}")))?;
    if !status.success() {
        return Err(TaskError(format!(
            "the fast gate failed at {revision}: {status}; the worktree stays at {path}"
        )));
    }
    run("git", &["worktree", "remove", path])?;
    println!("The fast gate passed in a fresh worktree of {revision}");
    Ok(())
}

/// Checks that the flash recipe hands an empty port to the task runner, which refuses it before the flasher starts.
///
/// A recipe that dropped the empty argument would hand the variant over as the port and start the flasher.
fn flash_recipe_arguments() -> Result<(), TaskError> {
    let output = Command::new("just")
        .args(["flash", ""])
        .output()
        .map_err(|error| TaskError(format!("just: {error}")))?;
    let printed = String::from_utf8_lossy(&output.stderr);
    let refusal = format!("error: {}", FlashFault::NoPort);
    if output.status.success()
        || printed.contains("espflash")
        || !printed.lines().any(|line| line == refusal)
    {
        return Err(TaskError(format!(
            "flash recipe argument check: the recipe dropped an empty port, or the flasher started: {printed}"
        )));
    }
    println!(
        "The flash recipe hands an empty port over, and the task runner refuses it before the flasher starts"
    );
    Ok(())
}

/// Checks that the simulator refuses a list of arguments and names the reason.
fn refused(arguments: &[&OsStr], reason: &str) -> Result<(), TaskError> {
    match through_the_runner(arguments)? {
        Ok(()) => Err(TaskError(format!("the simulator accepted {arguments:?}"))),
        Err(diagnostic) if diagnostic.contains(reason) => Ok(()),
        Err(diagnostic) => Err(TaskError(format!(
            "the simulator refused {arguments:?} without the reason {reason:?}: {diagnostic}"
        ))),
    }
}

/// Checks that the arguments of `just sim` reach the simulator whole and that it refuses a faulty run.
///
/// Every path holds a space, so a recipe that splits its arguments fails the check.
fn simulator_arguments() -> Result<(), TaskError> {
    let fault = |fault: &dyn fmt::Display| TaskError(format!("simulator argument check: {fault}"));
    let scratch = Path::new(SIMULATOR_SCRATCH);
    fs::create_dir_all(scratch).map_err(|error| at(scratch, error))?;
    let [script, faulty, png, raw, log, refused_log] = [
        "desk steps.events",
        "faulty steps.events",
        "last frame.png",
        "last frame.raw",
        "outputs log.txt",
        "refused log.txt",
    ]
    .map(|name| scratch.join(name));
    for stale in [&png, &raw, &log, &refused_log] {
        if stale.exists() {
            fs::remove_file(stale).map_err(|error| at(stale, error))?;
        }
    }
    fs::write(&script, SIMULATOR_SCRIPT).map_err(|error| at(&script, error))?;
    fs::write(&faulty, "link up\nspin cw\n").map_err(|error| at(&faulty, error))?;
    through_the_runner(&[
        OsStr::new("--png"),
        png.as_os_str(),
        OsStr::new("--log"),
        log.as_os_str(),
        OsStr::new("--replay"),
        script.as_os_str(),
        OsStr::new("--raw"),
        raw.as_os_str(),
    ])?
    .map_err(|diagnostic| {
        fault(&format!(
            "the simulator refused its arguments: {diagnostic}"
        ))
    })?;
    let steps = script::parse(SIMULATOR_SCRIPT).map_err(|error| fault(&error))?;
    let recording = replay(&DESK, &steps).map_err(|error| fault(&error))?;
    let frame = recording.frame().map_err(|error| fault(&error))?;
    let image = image::png(frame).map_err(|error| fault(&error))?;
    let outputs = recording.log();
    for (path, expected) in [
        (&png, image.as_slice()),
        (&raw, frame),
        (&log, outputs.as_bytes()),
    ] {
        let found = fs::read(path).map_err(|error| at(path, error))?;
        if found != expected {
            return Err(fault(&format!(
                "{} differs from the replay in this process",
                path.display()
            )));
        }
    }
    let log_to = [OsStr::new("--log"), refused_log.as_os_str()];
    fn replay_of(script: &Path) -> [&OsStr; 2] {
        [OsStr::new("--replay"), script.as_os_str()]
    }
    for (arguments, reason) in [
        (
            [&[OsStr::new("--unknown")][..], &log_to, &replay_of(&script)].concat(),
            "unknown option: --unknown",
        ),
        (
            [&log_to[..], &replay_of(&faulty)].concat(),
            "script line 2 names no command",
        ),
    ] {
        refused(&arguments, reason)?;
        if refused_log.exists() {
            return Err(fault(&"a refused run wrote a log"));
        }
    }
    println!(
        "Simulator arguments with spaces reach the program whole, and it refuses an unknown option and a faulty script"
    );
    Ok(())
}

fn check() -> Result<(), TaskError> {
    run("cargo", &["fmt", "--all", "--check"])?;
    run(
        "cargo",
        &["fmt", "--manifest-path", FIRMWARE_MANIFEST, "--check"],
    )?;
    run(
        "cargo",
        &[
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run(
        "cargo",
        &["test", "--locked", "--workspace", "--all-features"],
    )?;
    docs()?;
    tables(Generated::Compare)?;
    traces(Generated::Compare)?;
    component_cases()?;
    bindings()?;
    foreign_calls()?;
    lint_rules()?;
    page_style()?;
    peripherals()?;
    verify::check()?;
    simulator_arguments()?;
    flash_recipe_arguments()?;
    run("actionlint", &[])?;
    run(
        "zizmor",
        &[
            "--offline",
            "--persona",
            "pedantic",
            "--strict-collection",
            "--no-config",
            ".github/workflows",
        ],
    )
}

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let outcome = parse(&arguments).and_then(|task| match task {
        Task::Check => check(),
        Task::Docs => docs(),
        Task::Dependencies => dependencies::check(),
        Task::FetchSources => fetch_sources(),
        Task::Assets(mode) => tables(mode),
        Task::Traces(mode) => traces(mode),
        Task::Screens => export_screens(),
        Task::Simulate(arguments) => simulate(&arguments),
        Task::SimulatorArguments => simulator_arguments(),
        Task::Firmware(selection) => device::build(selection),
        Task::FirmwareClippy(selection) => device::lint(selection),
        Task::FirmwareProbe => device::probe(),
        Task::Flash { port, variant } => device::flash(&port, &variant),
        Task::Peripherals => peripherals(),
        Task::VerificationImage => verify::image(),
        Task::Bounded(suite) => verify::bounded(suite),
        Task::CheckAssurance => verify::check_assurance(),
        Task::FreshCheck(revision) => fresh_check(&revision),
        Task::Emulator => install_emulator(),
        Task::AssistantSession => {
            assistant::session().map_err(|error| TaskError(format!("assistant session: {error}")))
        }
        Task::VerifyContainer(suite, index) => verify::inside(suite, index),
    });
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

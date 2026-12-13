use crate::{TaskError, at, run};
use object::{Object, ObjectSymbol};
use p4knob_bsp::stack::{MAIN_STACK_BYTES, TASKS_FUTURE_BYTES};
use std::{
    env, fmt, fs,
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use xtask::{
    emulator,
    firmware::{
        ComponentInputs, Selection, Variant, components_manifest, flash_arguments,
        forbidden_symbol, framework_output, manifest_file_name, missing_symbols, pin_settings,
        unmet_setting,
    },
    image::{self, Expectation},
    probe::{
        CardCheck, RadioStart, console_emulator_arguments, console_typing_due, device_settled,
        device_verdict, emulated_fuses, emulator_arguments, emulator_ending, settled, verdict,
    },
};

/// One flash part that a merged image has to fill.
struct Flash {
    size: &'static str,
    bytes: usize,
    partition_table: &'static str,
}

const WORKSPACE: &str = "firmware";
const TARGET: &str = "riscv32imafc-esp-espidf";
const BINARY: &str = "bringup";
/// The program that runs the device tasks.
const PROGRAM: &str = "knob";
/// The variable that hands each firmware build the mark of its source.
const SOURCE_VARIABLE: &str = "KNOB_SOURCE_MARK";
/// The setting of the generated configuration that has to carry the main stack of the board crate.
const MAIN_STACK_SETTING: &str = "CONFIG_ESP_MAIN_TASK_STACK_SIZE";
const IMAGES: &str = "target/firmware";
const VENDORED_RADIO: &str = "vendor/esp-extconn";
const COMPONENTS: &str = "components";
const BINDINGS_HEADER: &str = "bindings.h";
const MANIFEST_INPUT: &str = "manifest";
const PROBE_BINARY: &str = "probe";
const EMULATOR: &str = "qemu-system-riscv32";
const EMULATOR_VARIABLE: &str = "P4KNOB_EMULATOR";
const EMULATED_MACHINE: &str = "esp32p4";
const EMULATION_LIMIT: Duration = Duration::from_secs(120);
const EMULATION_POLL: Duration = Duration::from_millis(200);
const DEVICE_FLASH: Flash = Flash {
    size: "32mb",
    bytes: image::FLASH_BYTES,
    partition_table: "firmware/partitions.csv",
};
const EMULATED_FLASH: Flash = Flash {
    size: "8mb",
    bytes: 8 * 1024 * 1024,
    partition_table: "firmware/partitions-emulator.csv",
};
const PARTITION_TABLE_OFFSET: usize = 0x8000;
const LOWEST_REVISION: u16 = 300;
const FORBIDDEN_SYMBOLS: [&str; 2] = ["i2c_acquire_bus_handle", "esp_bt_controller_init"];
const REQUIRED_SYMBOLS: [&str; 20] = [
    "esp_extconn_init",
    "esp_wifi_init",
    "esp_wifi_scan_start",
    "esp_wifi_connect",
    "esp_bluedroid_init",
    "esp_ble_gap_start_scanning",
    "esp_ble_gap_start_advertising",
    "esp_ble_gap_security_rsp",
    "esp_hidd_gatts_event_handler",
    "esp_ble_hidd_dev_init",
    "esp_bt_hidd_dev_init",
    "esp_bt_gap_set_scan_mode",
    "usb_new_phy",
    "esp_ldo_acquire_channel",
    "esp_lcd_new_dsi_bus",
    "esp_lcd_new_panel_dpi",
    "ff_diskio_register_sdmmc",
    "i2s_channel_init_std_mode",
    "esp_ota_get_running_partition",
    "esp_mqtt_client_init",
];
/// The link wraps that let the card slot and the coprocessor link share one claim of their supply and refuse a second start of the coprocessor.
///
/// Each program that starts the coprocessor or checks the card slot has to link all four.
const WRAPPED_SYMBOLS: [&str; 4] = [
    "__wrap_sd_pwr_ctrl_new_on_chip_ldo",
    "__wrap_sd_pwr_ctrl_del_on_chip_ldo",
    "__wrap_esp_extconn_boot",
    "__wrap_esp_extconn_fw_init",
];
/// The entry points that the `knob` program has to link beside the wrapped ones.
///
/// The init of the pixel panel starts the transfer, the video mode, and the pixel output of the display link, which the publisher driver runs after its commands.
const PROGRAM_SYMBOLS: [&str; 1] = ["esp_lcd_panel_init"];
/// The settings that the generated configuration has to carry, beside the pins that the board crate owns.
const REQUIRED_SETTINGS: [(&str, &str); 24] = [
    // The program runs from PSRAM, so a write of the flash keeps the cache that the pixel stream reads through.
    ("CONFIG_SPIRAM_XIP_FROM_PSRAM", "y"),
    // The board defaults ask the C code for speed over the level that the bindings derive from the release profile.
    ("CONFIG_COMPILER_OPTIMIZATION_PERF", "y"),
    // The status statements read the run time of the idle task of each core in microseconds of the timer.
    ("CONFIG_FREERTOS_GENERATE_RUN_TIME_STATS", "y"),
    ("CONFIG_FREERTOS_RUN_TIME_COUNTER_TYPE_U64", "y"),
    // The descriptor names the program alone, and the mark of each program names its source.
    ("CONFIG_APP_PROJECT_VER_FROM_CONFIG", "y"),
    ("CONFIG_APP_PROJECT_VER", "\"knob\""),
    ("CONFIG_BT_BLE_SMP_ENABLE", "y"),
    ("CONFIG_BT_CLASSIC_ENABLED", "y"),
    ("CONFIG_BT_HID_DEVICE_ENABLED", "y"),
    ("CONFIG_IDF_TARGET", "\"esp32p4\""),
    ("CONFIG_ESP32P4_REV_MIN_FULL", "300"),
    ("CONFIG_ESPTOOLPY_FLASHSIZE", "\"32MB\""),
    ("CONFIG_SPIRAM_MODE_HEX", "y"),
    ("CONFIG_ESP_HOST_WIFI_ENABLED", "y"),
    ("CONFIG_ESP_WIFI_CONTROLLER_TARGET", "\"esp32\""),
    ("CONFIG_BT_BLUEDROID_ENABLED", "y"),
    ("CONFIG_BT_CONTROLLER_DISABLED", "y"),
    ("CONFIG_BT_GATTS_ENABLE", "y"),
    ("CONFIG_ESP_EXT_CONN_ENABLE", "y"),
    ("CONFIG_ESP_EXT_CONN_WIFI_ENABLE", "y"),
    ("CONFIG_ESP_EXT_CONN_BT_ENABLE", "y"),
    ("CONFIG_ESP_EXT_CONN_VIA_SDIO", "y"),
    ("CONFIG_ESP_EXT_CONN_SDIO_SLOT", "1"),
    ("CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE", "y"),
];

fn toolchain() -> Result<String, TaskError> {
    let path = Path::new(WORKSPACE).join("rust-toolchain.toml");
    let text = fs::read_to_string(&path).map_err(|error| at(&path, error))?;
    text.parse::<toml::Table>()
        .map_err(|error| at(&path, error))?
        .get("toolchain")
        .and_then(|toolchain| toolchain.get("channel"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| at(&path, "toolchain.channel is absent"))
}

fn files(directory: &Path, found: &mut Vec<PathBuf>) -> Result<(), TaskError> {
    for entry in fs::read_dir(directory).map_err(|error| at(directory, error))? {
        let entry = entry.map_err(|error| at(directory, error))?;
        let path = entry.path();
        let kind = entry.file_type().map_err(|error| at(&path, error))?;
        if kind.is_dir() {
            files(&path, found)?;
        } else if kind.is_file() {
            found.push(path);
        }
    }
    Ok(())
}

fn text(path: &Path) -> Result<&str, TaskError> {
    path.to_str().ok_or_else(|| at(path, "path is not UTF-8"))
}

/// The bootloader that the present build of the framework made in its output directory.
fn bootloader(framework: &Path) -> Result<PathBuf, TaskError> {
    let path = framework
        .join("build")
        .join("bootloader")
        .join("bootloader.bin");
    if path.is_file() {
        Ok(path)
    } else {
        Err(at(&path, "the framework built no bootloader"))
    }
}

/// The settings that the present build of the framework generated in its output directory.
fn generated_settings(framework: &Path) -> Result<String, TaskError> {
    let path = framework.join("sdkconfig");
    fs::read_to_string(&path).map_err(|error| at(&path, error))
}

/// What one firmware build of Cargo leaves: its target directory and the output directory of the framework build that it used.
struct Built {
    target_directory: PathBuf,
    /// The output directory of the build script of the Rust bindings, which Cargo names in its messages.
    framework: PathBuf,
}

fn cargo(variant: Variant, toolchain: &str, operation: &[&str]) -> Result<Built, TaskError> {
    let workspace = fs::canonicalize(WORKSPACE).map_err(|error| at(Path::new(WORKSPACE), error))?;
    let target_directory = workspace.join("target").join(variant.name());
    println!(
        "phase=firmware variant={} framework={} operation={operation:?}",
        variant.name(),
        variant.framework()
    );
    let repository = workspace
        .parent()
        .ok_or_else(|| at(&workspace, "firmware workspace has no parent"))?;
    let vendored_radio = repository.join(VENDORED_RADIO);
    let components = workspace.join(COMPONENTS);
    let description = components_manifest(
        variant.radio(),
        variant.registry_components(),
        &ComponentInputs {
            vendored_radio: text(&vendored_radio)?,
            local: text(&components)?,
            bindings: text(&components.join(BINDINGS_HEADER))?,
        },
    );
    let mut sources = Vec::new();
    files(&vendored_radio, &mut sources)?;
    files(&components, &mut sources)?;
    let mut inputs = Vec::from([(
        String::from(MANIFEST_INPUT),
        description.clone().into_bytes(),
    )]);
    for path in sources {
        let content = fs::read(&path).map_err(|error| at(&path, error))?;
        let name = path.strip_prefix(repository).unwrap_or(&path);
        inputs.push((text(name)?.to_owned(), content));
    }
    let borrowed: Vec<(&str, &[u8])> = inputs
        .iter()
        .map(|(name, content)| (name.as_str(), content.as_slice()))
        .collect();
    let manifest = target_directory.join(manifest_file_name(&borrowed));
    fs::create_dir_all(&target_directory).map_err(|error| at(&target_directory, error))?;
    fs::write(&manifest, description).map_err(|error| at(&manifest, error))?;
    let (subcommand, rest) = operation
        .split_first()
        .ok_or_else(|| TaskError("firmware operation names no Cargo subcommand".to_owned()))?;
    // The messages go to the pipe, and Cargo still renders each diagnostic on the error stream.
    let mut child = Command::new("cargo")
        .arg(format!("+{toolchain}"))
        .arg(subcommand)
        .args([
            "--locked",
            "--release",
            "--message-format=json-render-diagnostics",
        ])
        .arg("--target-dir")
        .arg(&target_directory)
        .args(rest)
        .current_dir(&workspace)
        .env("P4KNOB_VARIANT", variant.name())
        .env(SOURCE_VARIABLE, image::source_mark(&source()?))
        .env("RUSTUP_TOOLCHAIN", toolchain)
        .env("ESP_IDF_VERSION", variant.framework())
        .env(
            "ESP_IDF_SDKCONFIG_DEFAULTS",
            variant.sdkconfig_defaults().join(";"),
        )
        .env("ESP_IDF_SYS_EXTRA_COMPONENTS_FILE", &manifest)
        .env("CARGO_WORKSPACE_DIR", &workspace)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| TaskError(format!("cargo: {error}")))?;
    let mut framework = None;
    if let Some(messages) = child.stdout.take() {
        for line in io::BufReader::new(messages).lines() {
            let line = line.map_err(|error| TaskError(format!("cargo messages: {error}")))?;
            if let Some(out_dir) = framework_output(&line) {
                framework = Some(PathBuf::from(out_dir));
            }
        }
    }
    let status = child
        .wait()
        .map_err(|error| TaskError(format!("cargo: {error}")))?;
    if !status.success() {
        return Err(TaskError(format!(
            "firmware variant {} failed {subcommand}: {status}",
            variant.name()
        )));
    }
    let framework = framework.ok_or_else(|| {
        TaskError(format!(
            "firmware variant {} named no build of the framework",
            variant.name()
        ))
    })?;
    Ok(Built {
        target_directory,
        framework,
    })
}

/// The source of a build: the commit of the checkout, with `-dirty` while a file outside the ignore rules differs from it or stands untracked.
///
/// The framework names a source in the app descriptor only from its first configuration, so each program carries this mark instead.
fn source() -> Result<String, TaskError> {
    let commit = git(&["rev-parse", "--short=12", "HEAD"])?;
    let changed = git(&["status", "--porcelain"])?;
    Ok(if changed.is_empty() {
        commit
    } else {
        format!("{commit}-dirty")
    })
}

/// The trimmed output of one `git` command in the checkout.
fn git(arguments: &[&str]) -> Result<String, TaskError> {
    let output = Command::new("git")
        .args(arguments)
        .output()
        .map_err(|error| TaskError(format!("git: {error}")))?;
    if !output.status.success() {
        return Err(TaskError(format!(
            "git {} failed: {}",
            arguments.join(" "),
            output.status
        )));
    }
    String::from_utf8(output.stdout)
        .map(|text| text.trim().to_owned())
        .map_err(|error| TaskError(format!("git output: {error}")))
}

/// What the images of a variant on a flash part have to show, with the source that each mark has to name.
fn expectation<'a>(variant: Variant, flash: &Flash, source: Option<&'a str>) -> Expectation<'a> {
    Expectation {
        flash_bytes: flash.bytes,
        partition_table_offset: PARTITION_TABLE_OFFSET,
        lowest_revision: LOWEST_REVISION,
        framework: variant.framework(),
        source,
    }
}

/// Writes the image of a program with the header fields of a flash part, merged with the bootloader and the partition table or as the app alone.
fn save_image(
    release: &Path,
    binary: &str,
    flash: &Flash,
    framework: Option<&Path>,
    output: &Path,
) -> Result<(), TaskError> {
    fs::create_dir_all(IMAGES).map_err(|error| at(Path::new(IMAGES), error))?;
    let revision = format!("{}.{}", LOWEST_REVISION / 100, LOWEST_REVISION % 100);
    let loader = if let Some(framework) = framework {
        Some(bootloader(framework)?)
    } else {
        None
    };
    let program = release.join(binary);
    let mut arguments = Vec::from([
        "save-image",
        "--chip",
        "esp32p4",
        "--flash-size",
        flash.size,
        "--flash-mode",
        "dio",
        "--flash-freq",
        "80mhz",
        "--min-chip-rev",
        &revision,
        "--skip-update-check",
    ]);
    if let Some(loader) = &loader {
        arguments.extend([
            "--merge",
            "--bootloader",
            text(loader)?,
            "--partition-table",
            flash.partition_table,
        ]);
    }
    arguments.extend([text(&program)?, text(output)?]);
    run("espflash", &arguments)
}

/// Merges one program into a flash image for the given flash part and checks the result.
fn merged(
    variant: Variant,
    built: &Built,
    binary: &str,
    flash: &Flash,
    output: &Path,
) -> Result<(), TaskError> {
    let release = built.target_directory.join(TARGET).join("release");
    save_image(&release, binary, flash, Some(&built.framework), output)?;
    let bytes = fs::read(output).map_err(|error| at(output, error))?;
    let source = source()?;
    image::check(&bytes, &expectation(variant, flash, Some(&source)))
        .map_err(|fault| at(output, fault))
}

/// Writes the app image of the device program that `knobctl update` sends and compares it with the merged image.
fn update_image(
    variant: Variant,
    release: &Path,
    merged_image: &Path,
) -> Result<PathBuf, TaskError> {
    let output = Path::new(IMAGES).join(format!("{PROGRAM}-{}-update.bin", variant.name()));
    save_image(release, PROGRAM, &DEVICE_FLASH, None, &output)?;
    let app = fs::read(&output).map_err(|error| at(&output, error))?;
    let merged = fs::read(merged_image).map_err(|error| at(merged_image, error))?;
    let source = source()?;
    image::check_update(
        &app,
        &merged,
        &expectation(variant, &DEVICE_FLASH, Some(&source)),
    )
    .map_err(|fault| at(&output, fault))?;
    Ok(output)
}

fn one(variant: Variant, toolchain: &str) -> Result<(), TaskError> {
    let built = cargo(variant, toolchain, &["build", "--bin", BINARY])?;
    let release = built.target_directory.join(TARGET).join("release");
    let executable = release.join(BINARY);
    let output = Path::new(IMAGES).join(format!("{}.bin", variant.name()));
    merged(variant, &built, BINARY, &DEVICE_FLASH, &output)?;
    let pins = pin_settings().map(|(key, pin)| (key, pin.to_string()));
    let stack = MAIN_STACK_BYTES.to_string();
    let required: Vec<(&str, &str)> = REQUIRED_SETTINGS
        .iter()
        .copied()
        .chain(pins.iter().map(|(key, pin)| (*key, pin.as_str())))
        .chain([(MAIN_STACK_SETTING, stack.as_str())])
        .collect();
    if let Some((key, value)) = unmet_setting(&generated_settings(&built.framework)?, &required) {
        return Err(at(
            &built.framework,
            format!("generated sdkconfig lacks {key}={value}"),
        ));
    }
    let program = fs::read(&executable).map_err(|error| at(&executable, error))?;
    let object = object::File::parse(program.as_slice()).map_err(|error| at(&executable, error))?;
    xtask::firmware::check_radio_image(variant, &fs::read(&output).map_err(|e| at(&output, e))?)
        .map_err(|e| at(&output, e))?;
    let symbols: Vec<&str> = object
        .symbols()
        .filter_map(|symbol| symbol.name().ok())
        .collect();
    let mut missing = missing_symbols(&symbols, &REQUIRED_SYMBOLS);
    missing.extend(missing_symbols(&symbols, &WRAPPED_SYMBOLS));
    if !missing.is_empty() {
        return Err(at(
            &executable,
            format!(
                "program doesn't link the required symbols {}",
                missing.join(", ")
            ),
        ));
    }
    if let Some(symbol) = forbidden_symbol(symbols.iter().copied(), &FORBIDDEN_SYMBOLS) {
        return Err(at(
            &executable,
            format!("program links the forbidden symbol {symbol}"),
        ));
    }
    println!(
        "phase=firmware variant={} image={} verdict=passed",
        variant.name(),
        output.display()
    );
    device_program(variant, toolchain)
}

/// Builds the device program of one variant into its image and rejects a forbidden symbol.
fn device_program(variant: Variant, toolchain: &str) -> Result<(), TaskError> {
    let built = cargo(variant, toolchain, &["build", "--bin", PROGRAM])?;
    let release = built.target_directory.join(TARGET).join("release");
    let executable = release.join(PROGRAM);
    let output = Path::new(IMAGES).join(format!("{PROGRAM}-{}.bin", variant.name()));
    merged(variant, &built, PROGRAM, &DEVICE_FLASH, &output)?;
    let update = update_image(variant, &release, &output)?;
    let linked = fs::read(&executable).map_err(|error| at(&executable, error))?;
    let object = object::File::parse(linked.as_slice()).map_err(|error| at(&executable, error))?;
    xtask::firmware::check_radio_image(variant, &fs::read(&output).map_err(|e| at(&output, e))?)
        .map_err(|e| at(&output, e))?;
    let symbols: Vec<&str> = object
        .symbols()
        .filter_map(|symbol| symbol.name().ok())
        .collect();
    let mut missing = missing_symbols(&symbols, &WRAPPED_SYMBOLS);
    missing.extend(missing_symbols(&symbols, &PROGRAM_SYMBOLS));
    if !missing.is_empty() {
        return Err(at(
            &executable,
            format!(
                "program doesn't link the required symbols {}",
                missing.join(", ")
            ),
        ));
    }
    if let Some(symbol) = forbidden_symbol(symbols.iter().copied(), &FORBIDDEN_SYMBOLS) {
        return Err(at(
            &executable,
            format!("program links the forbidden symbol {symbol}"),
        ));
    }
    println!(
        "phase=firmware variant={} program={PROGRAM} image={} update={} verdict=passed",
        variant.name(),
        output.display(),
        update.display()
    );
    Ok(())
}

pub fn build(selection: Selection) -> Result<(), TaskError> {
    let toolchain = toolchain()?;
    for variant in selection.variants() {
        one(*variant, &toolchain)?;
    }
    Ok(())
}

fn emulator() -> Result<PathBuf, TaskError> {
    let copy = emulator::installed(Path::new(emulator::ROOT));
    let copy_exists = copy.is_file();
    let path = emulator::chosen(env::var_os(EMULATOR_VARIABLE), &copy, copy_exists);
    let refusal = |reason: String| {
        TaskError(format!(
            "emulator {} {reason}; run mise x -- just emulator, or set {EMULATOR_VARIABLE} to the Espressif {EMULATOR}",
            path.display()
        ))
    };
    let machines = Command::new(&path)
        .args(["-machine", "help"])
        .output()
        .map_err(|error| refusal(format!("failed to start: {error}")))?;
    if String::from_utf8_lossy(&machines.stdout)
        .lines()
        .any(|line| line.split_whitespace().next() == Some(EMULATED_MACHINE))
    {
        Ok(path)
    } else {
        Err(refusal(format!("lacks the {EMULATED_MACHINE} machine")))
    }
}

/// What an emulator run printed on its serial port, and how the emulator ended.
struct Run {
    transcript: String,
    /// The words of [`emulator_ending`], which a failed verdict names.
    ending: String,
}

impl Run {
    /// Names the fault of a verdict with the ending of the emulator.
    fn fault(&self, transcript: &Path, fault: impl fmt::Display) -> TaskError {
        at(transcript, format!("{fault}; {}", self.ending))
    }
}

/// Reads the error stream of the emulator on a thread of its own, so a full pipe never stops the emulator.
fn collected(mut stream: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        // A read fault ends the stream with the bytes so far, which the ending shows.
        let _ = stream.read_to_end(&mut bytes);
        bytes
    })
}

/// Stops an emulator that still runs, and names how it ended with the end of its error stream.
fn ended(
    emulator: &Path,
    child: &mut Child,
    exit: Option<String>,
    errors: thread::JoinHandle<Vec<u8>>,
) -> Result<String, TaskError> {
    match child.kill() {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {}
        Err(error) => return Err(at(emulator, error)),
    }
    child.wait().map_err(|error| at(emulator, error))?;
    let errors = errors
        .join()
        .map_err(|_| at(emulator, "the reader of the error stream stopped"))?;
    Ok(emulator_ending(
        exit.as_deref(),
        &String::from_utf8_lossy(&errors),
    ))
}

fn emulate(
    emulator: &Path,
    image: &Path,
    fuses: &Path,
    transcript: &Path,
    settled: fn(&str) -> bool,
) -> Result<Run, TaskError> {
    fs::write(fuses, emulated_fuses()).map_err(|error| at(fuses, error))?;
    match fs::remove_file(transcript) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(at(transcript, error)),
    }
    let mut child = Command::new(emulator)
        .args(emulator_arguments(
            text(image)?,
            text(fuses)?,
            text(transcript)?,
        ))
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| at(emulator, error))?;
    let errors = collected(
        child
            .stderr
            .take()
            .ok_or_else(|| at(emulator, "the emulator gave no error stream"))?,
    );
    let started = Instant::now();
    let mut seen = String::new();
    let mut exit = None;
    while started.elapsed() < EMULATION_LIMIT && !settled(&seen) {
        thread::sleep(EMULATION_POLL);
        seen = match fs::read(transcript) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(at(transcript, error)),
        };
        if let Some(status) = child.try_wait().map_err(|error| at(emulator, error))? {
            exit = Some(status.to_string());
            break;
        }
    }
    let ending = ended(emulator, &mut child, exit, errors)?;
    Ok(Run {
        transcript: seen,
        ending,
    })
}

/// Runs an image whose serial port the run reads and types into, and writes what the port printed to the transcript.
///
/// The run types each line of the console plan once the transcript holds the statement before it.
fn emulate_console(
    emulator: &Path,
    image: &Path,
    fuses: &Path,
    transcript: &Path,
    settled: fn(&str) -> bool,
) -> Result<Run, TaskError> {
    fs::write(fuses, emulated_fuses()).map_err(|error| at(fuses, error))?;
    let mut child = Command::new(emulator)
        .args(console_emulator_arguments(text(image)?, text(fuses)?))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| at(emulator, error))?;
    let (Some(mut input), Some(mut output), Some(error_stream)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err(at(emulator, "the emulator gave no standard streams"));
    };
    let errors = collected(error_stream);
    let (printed, chunks) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut chunk = [0; 4_096];
        while let Ok(count @ 1..) = output.read(&mut chunk) {
            if printed
                .send(chunk.get(..count).map(<[u8]>::to_vec))
                .is_err()
            {
                break;
            }
        }
    });
    let started = Instant::now();
    let mut bytes = Vec::new();
    let mut seen = String::new();
    let mut typed = 0;
    let mut exit = None;
    while started.elapsed() < EMULATION_LIMIT && !settled(&seen) {
        thread::sleep(EMULATION_POLL);
        bytes.extend(chunks.try_iter().flatten().flatten());
        seen = String::from_utf8_lossy(&bytes).into_owned();
        if let Some(line) = console_typing_due(&seen, typed) {
            input
                .write_all(format!("{line}\n").as_bytes())
                .and_then(|()| input.flush())
                .map_err(|error| at(emulator, error))?;
            typed += 1;
        }
        if let Some(status) = child.try_wait().map_err(|error| at(emulator, error))? {
            exit = Some(status.to_string());
            break;
        }
    }
    let ending = ended(emulator, &mut child, exit, errors)?;
    drop(input);
    reader
        .join()
        .map_err(|_| at(emulator, "the reader of the serial port stopped"))?;
    bytes.extend(chunks.try_iter().flatten().flatten());
    fs::write(transcript, &bytes).map_err(|error| at(transcript, error))?;
    Ok(Run {
        transcript: String::from_utf8_lossy(&bytes).into_owned(),
        ending,
    })
}

/// Runs the probe program on the emulated chip and judges what it printed.
pub fn probe() -> Result<(), TaskError> {
    let emulator = emulator()?;
    let toolchain = toolchain()?;
    let variant = Variant::Emulator;
    let built = cargo(variant, &toolchain, &["build", "--bin", PROBE_BINARY])?;
    let image = Path::new(IMAGES).join("probe.bin");
    let transcript = Path::new(IMAGES).join("probe.log");
    merged(variant, &built, PROBE_BINARY, &EMULATED_FLASH, &image)?;
    let fuses = Path::new(IMAGES).join("probe-fuses.bin");
    let run = emulate(&emulator, &image, &fuses, &transcript, settled)?;
    let observation =
        verdict(&run.transcript, LOWEST_REVISION).map_err(|fault| run.fault(&transcript, fault))?;
    let word = |start: &RadioStart| match start {
        RadioStart::Started => "started",
        RadioStart::Failed(_) => "failed",
        RadioStart::Waiting => "waiting",
    };
    let answer = |check: CardCheck| match check {
        CardCheck::Ready => "ready",
        CardCheck::Unformatted => "unformatted",
        CardCheck::Silent => "silent",
    };
    println!(
        "phase=probe cores={} revision={} timer_ms={} reports={} radio={} card={} radio_again={} card_again={} transcript={} verdict=passed",
        observation.cores,
        observation.revision,
        observation.elapsed_ms,
        observation.reports.len(),
        word(&observation.radio),
        answer(observation.card),
        word(&observation.radio_again),
        answer(observation.card_again),
        transcript.display()
    );
    if let RadioStart::Failed(error) = &observation.radio {
        println!("phase=probe radio_error=\"{error}\"");
    }
    if let RadioStart::Failed(error) = &observation.radio_again {
        println!("phase=probe radio_again_error=\"{error}\"");
    }
    let built = cargo(variant, &toolchain, &["build", "--bin", PROGRAM])?;
    let image = Path::new(IMAGES).join(format!("{PROGRAM}-probe.bin"));
    let transcript = Path::new(IMAGES).join(format!("{PROGRAM}-probe.log"));
    merged(variant, &built, PROGRAM, &EMULATED_FLASH, &image)?;
    let run = emulate_console(&emulator, &image, &fuses, &transcript, device_settled)?;
    let device = device_verdict(&run.transcript, TASKS_FUTURE_BYTES)
        .map_err(|fault| run.fault(&transcript, fault))?;
    println!(
        "phase=probe program={PROGRAM} future_bytes={} main_stack_free={} reads={} waits={} boot_key_high={} power_key_high={} usb_started={} guard_started={} store_opened={} transcript={} verdict=passed",
        device.future_bytes,
        device.main_stack_free,
        device.reads,
        device.waits,
        device.boot_key_high,
        device.power_key_high,
        device.usb_started,
        device.guard_started,
        device.store_opened,
        transcript.display()
    );
    match &device.radio {
        RadioStart::Started => println!("phase=probe program={PROGRAM} radio=started"),
        RadioStart::Failed(error) => {
            println!("phase=probe program={PROGRAM} radio=failed radio_error=\"{error}\"");
        }
        RadioStart::Waiting => println!("phase=probe program={PROGRAM} radio=waiting"),
    }
    println!("phase=probe program={PROGRAM} image={}", device.image);
    Ok(())
}

/// Writes the merged image of the knob program of a variant to the device on a serial port.
///
/// The image passes the header and size checks of the firmware gate again before the flasher starts.
pub fn flash(port: &str, variant: &str) -> Result<(), TaskError> {
    let arguments = flash_arguments(port, variant).map_err(|fault| TaskError(fault.to_string()))?;
    let variant = Variant::parse(variant)
        .ok_or_else(|| TaskError(format!("variant {variant:?} names no device image")))?;
    let image = Path::new(IMAGES).join(format!("{PROGRAM}-{}.bin", variant.name()));
    let bytes = fs::read(&image).map_err(|error| {
        at(
            &image,
            format!("{error}; run mise x -- just firmware {}", variant.name()),
        )
    })?;
    image::check(&bytes, &expectation(variant, &DEVICE_FLASH, None))
        .map_err(|fault| at(&image, fault))?;
    println!(
        "phase=flash image={} source={}",
        image.display(),
        image::source(&bytes).unwrap_or_default()
    );
    let borrowed: Vec<&str> = arguments.iter().map(String::as_str).collect();
    run("espflash", &borrowed)
}

pub fn lint(selection: Selection) -> Result<(), TaskError> {
    let toolchain = toolchain()?;
    for variant in selection.variants() {
        cargo(
            *variant,
            &toolchain,
            &["clippy", "--lib", "--bins", "--", "-D", "warnings"],
        )?;
    }
    Ok(())
}

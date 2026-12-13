use p4knob_bsp::pins::{RADIO_BOOT_STRAP, RADIO_CLOCK, RADIO_COMMAND, RADIO_DATA, RADIO_ENABLE};
use sha2::{Digest, Sha256};

const DIGEST_CHARACTERS: usize = 16;
const BOARD_DEFAULTS: &str = "sdkconfig.defaults";
const NEWLIB_DEFAULTS: &str = "sdkconfig.defaults.newlib";
const EMULATOR_DEFAULTS: &str = "sdkconfig.defaults.emulator";
const REGISTRY_COMPONENT: &str = "espressif/esp-extconn";
const REGISTRY_RELEASE: &str = "0.4.0";
const MESSAGE_CLIENT: RegistryComponent = RegistryComponent {
    name: "espressif/mqtt",
    version: "1.1.0",
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioComponent {
    Vendored,
    Registry { version: &'static str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegistryComponent {
    pub name: &'static str,
    pub version: &'static str,
}

impl RegistryComponent {
    fn entry(self) -> String {
        format!(
            "[[extra_components]]\nremote_component = {{ name = {:?}, version = {:?} }}\n\n",
            self.name, self.version
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ComponentInputs<'a> {
    pub vendored_radio: &'a str,
    pub local: &'a str,
    pub bindings: &'a str,
}

pub fn components_manifest(
    radio: RadioComponent,
    registry: &[RegistryComponent],
    inputs: &ComponentInputs<'_>,
) -> String {
    let radio = match radio {
        RadioComponent::Vendored => format!(
            "[[extra_components]]\ncomponent_dirs = [{:?}]\n\n",
            inputs.vendored_radio
        ),
        RadioComponent::Registry { version } => RegistryComponent {
            name: REGISTRY_COMPONENT,
            version,
        }
        .entry(),
    };
    let registry: String = registry.iter().map(|component| component.entry()).collect();
    format!(
        "{radio}{registry}[[extra_components]]\ncomponent_dirs = [{:?}]\nbindings_header = {:?}\n",
        inputs.local, inputs.bindings
    )
}

pub fn manifest_file_name(inputs: &[(&str, &[u8])]) -> String {
    let mut ordered = inputs.to_vec();
    ordered.sort_unstable();
    let mut digest = Sha256::new();
    for (path, content) in ordered {
        for field in [path.as_bytes(), content] {
            digest.update(u64::try_from(field.len()).unwrap_or(u64::MAX).to_le_bytes());
            digest.update(field);
        }
    }
    let digest = format!("{:x}", digest.finalize());
    let short = digest.get(..DIGEST_CHARACTERS).unwrap_or(&digest);
    format!("components-{short}.toml")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    RadioA,
    RadioB,
    Idf61,
    Emulator,
}

impl Variant {
    pub const ALL: [Self; 3] = [Self::RadioA, Self::RadioB, Self::Idf61];

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|variant| variant.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::RadioA => "radio-a",
            Self::RadioB => "radio-b",
            Self::Idf61 => "idf61",
            Self::Emulator => "emulator",
        }
    }

    pub fn framework(self) -> &'static str {
        match self {
            Self::RadioA | Self::RadioB | Self::Emulator => "v5.5.6",
            Self::Idf61 => "v6.1",
        }
    }

    pub fn radio(self) -> RadioComponent {
        match self {
            Self::RadioA | Self::Idf61 | Self::Emulator => RadioComponent::Vendored,
            Self::RadioB => RadioComponent::Registry {
                version: REGISTRY_RELEASE,
            },
        }
    }

    pub fn registry_components(self) -> &'static [RegistryComponent] {
        match self {
            Self::RadioA | Self::RadioB | Self::Emulator => &[],
            Self::Idf61 => &[MESSAGE_CLIENT],
        }
    }

    pub fn sdkconfig_defaults(self) -> &'static [&'static str] {
        match self {
            Self::RadioA | Self::RadioB => &[BOARD_DEFAULTS],
            Self::Idf61 => &[BOARD_DEFAULTS, NEWLIB_DEFAULTS],
            Self::Emulator => &[BOARD_DEFAULTS, EMULATOR_DEFAULTS],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    All,
    One(Variant),
}

impl Selection {
    pub fn parse(name: &str) -> Option<Self> {
        if name == "all" {
            Some(Self::All)
        } else {
            Variant::parse(name).map(Self::One)
        }
    }

    pub fn variants(&self) -> &[Variant] {
        match self {
            Self::All => &Variant::ALL,
            Self::One(variant) => std::slice::from_ref(variant),
        }
    }
}

#[must_use]
pub fn pin_settings() -> [(&'static str, u8); 8] {
    let [data0, data1, data2, data3] = RADIO_DATA;
    [
        ("CONFIG_ESP_EXT_CONN_SDIO_CLK_PIN", RADIO_CLOCK),
        ("CONFIG_ESP_EXT_CONN_SDIO_CMD_PIN", RADIO_COMMAND),
        ("CONFIG_ESP_EXT_CONN_SDIO_D0_PIN", data0),
        ("CONFIG_ESP_EXT_CONN_SDIO_D1_PIN", data1),
        ("CONFIG_ESP_EXT_CONN_SDIO_D2_PIN", data2),
        ("CONFIG_ESP_EXT_CONN_SDIO_D3_PIN", data3),
        ("CONFIG_ESP_EXT_CONN_SLAVE_ENABLE_PIN", RADIO_ENABLE),
        ("CONFIG_ESP_EXT_CONN_SLAVE_BOOT_PIN", RADIO_BOOT_STRAP),
    ]
    .map(|(setting, wire)| (setting, wire.pin.number()))
}

#[must_use]
pub fn unbound_pins(source: &str) -> Vec<usize> {
    const FIELD: &str = "gpio";
    let mut lines = Vec::new();
    let mut searched = 0;
    while let Some(found) = source[searched..].find(FIELD) {
        let start = searched + found;
        searched = start + FIELD.len();
        let numbered = source[searched..].starts_with(|next: char| next.is_ascii_digit());
        let before = &source[..start];
        if !numbered || before.ends_with(is_name) {
            continue;
        }
        let bound = before.trim_end().strip_suffix('.').is_some_and(opens_wire);
        if !bound {
            lines.push(1 + before.matches('\n').count());
        }
    }
    lines
}

fn is_name(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn opens_wire(text: &str) -> bool {
    const MACRO: &str = "wire!";
    text.trim_end_matches(|character: char| {
        is_name(character) || character == '.' || character.is_whitespace()
    })
    .strip_suffix('(')
    .map(str::trim_end)
    .and_then(|before| before.strip_suffix(MACRO))
    .is_some_and(|before| !before.ends_with(is_name))
}

#[must_use]
pub fn unhelped_outputs(source: &str) -> Vec<usize> {
    const BUILDERS: [&str; 3] = [
        "PinDriver::output(",
        "PinDriver::output_od(",
        "PinDriver::input_output",
    ];
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| {
            let code = line.find("//").map_or(*line, |comment| &line[..comment]);
            BUILDERS.iter().any(|builder| code.contains(builder))
        })
        .map(|(index, _)| index + 1)
        .collect()
}

#[must_use]
pub fn swapped_buses(source: &str) -> Vec<usize> {
    const CALL: &str = "I2cDriver::new(";
    let code = uncommented(source);
    let mut lines = Vec::new();
    let mut searched = 0;
    while let Some(found) = code[searched..].find(CALL) {
        let start = searched + found;
        searched = start + CALL.len();
        let arguments = enclosed(&code[searched..]);
        let pins = top_level_arguments(arguments);
        let ordered = pins.get(1).copied().and_then(bound_wire) == Some("BUS_DATA")
            && pins.get(2).copied().and_then(bound_wire) == Some("BUS_CLOCK");
        if !ordered {
            lines.push(1 + code[..start].matches('\n').count());
        }
    }
    lines
}

#[derive(Debug, Clone, Copy)]
enum StreamWire {
    Bare(&'static str),
    Optional(&'static str),
}

impl StreamWire {
    fn binds(self, argument: &str) -> bool {
        match self {
            Self::Bare(wire) => bound_wire(argument) == Some(wire),
            Self::Optional(wire) => {
                argument
                    .strip_prefix("Some(")
                    .map(enclosed)
                    .and_then(bound_wire)
                    == Some(wire)
            }
        }
    }
}

const STREAM_BUILDERS: [(&str, &[StreamWire]); 2] = [
    (
        "_std_tx(",
        &[
            StreamWire::Bare("AUDIO_BIT_CLOCK"),
            StreamWire::Bare("AUDIO_DATA_OUT"),
            StreamWire::Optional("AUDIO_MASTER_CLOCK"),
            StreamWire::Bare("AUDIO_WORD_SELECT"),
        ],
    ),
    (
        "_std_bidir(",
        &[
            StreamWire::Bare("AUDIO_BIT_CLOCK"),
            StreamWire::Bare("AUDIO_DATA_IN"),
            StreamWire::Bare("AUDIO_DATA_OUT"),
            StreamWire::Optional("AUDIO_MASTER_CLOCK"),
            StreamWire::Bare("AUDIO_WORD_SELECT"),
        ],
    ),
];

#[must_use]
pub fn swapped_streams(source: &str) -> Vec<usize> {
    const BUILDER: &str = "I2sDriver::new";
    const LEADING: usize = 2;
    let code = uncommented(source);
    let mut lines = Vec::new();
    let mut searched = 0;
    while let Some(found) = code[searched..].find(BUILDER) {
        let start = searched + found;
        searched = start + BUILDER.len();
        let ordered = STREAM_BUILDERS.iter().any(|(suffix, wires)| {
            code[searched..].strip_prefix(suffix).is_some_and(|rest| {
                let mut arguments = top_level_arguments(enclosed(rest));
                if arguments.last() == Some(&"") {
                    arguments.pop();
                }
                arguments.len() == LEADING + wires.len()
                    && wires
                        .iter()
                        .zip(arguments.iter().skip(LEADING))
                        .all(|(wire, argument)| wire.binds(argument))
            })
        });
        if !ordered {
            lines.push(1 + code[..start].matches('\n').count());
        }
    }
    lines
}

fn uncommented(source: &str) -> String {
    source
        .lines()
        .map(|line| line.find("//").map_or(line, |comment| &line[..comment]))
        .collect::<Vec<_>>()
        .join("\n")
}

fn bound_wire(argument: &str) -> Option<&str> {
    let inner = enclosed(argument.strip_prefix("wire!(")?);
    inner.rsplit_once(',').map(|(_, wire)| wire.trim())
}

fn enclosed(text: &str) -> &str {
    let mut depth = 1_usize;
    for (at, character) in text.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return &text[..at];
                }
            }
            _ => {}
        }
    }
    text
}

fn top_level_arguments(arguments: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0_usize;
    let mut start = 0;
    for (at, character) in arguments.char_indices() {
        match character {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(arguments[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(arguments[start..].trim());
    parts
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlashFault {
    NoPort,
    VariantAsPort(String),
    UnknownVariant(String),
}

impl std::fmt::Display for FlashFault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPort => formatter.write_str("name the serial port of the device"),
            Self::VariantAsPort(port) => write!(
                formatter,
                "port {port:?} names a variant; name the serial port first"
            ),
            Self::UnknownVariant(variant) => write!(
                formatter,
                "variant {variant:?} names no device image; use radio-a, radio-b, or idf61"
            ),
        }
    }
}

impl std::error::Error for FlashFault {}

pub fn flash_arguments(port: &str, variant: &str) -> Result<Vec<String>, FlashFault> {
    let port = port.trim();
    if port.is_empty() || port.starts_with('-') {
        return Err(FlashFault::NoPort);
    }
    if Variant::parse(port).is_some() || [Variant::Emulator.name(), "all"].contains(&port) {
        return Err(FlashFault::VariantAsPort(port.to_owned()));
    }
    let variant =
        Variant::parse(variant).ok_or_else(|| FlashFault::UnknownVariant(variant.to_owned()))?;
    Ok([
        "write-bin",
        "--chip",
        "esp32p4",
        "--port",
        port,
        "--baud",
        "921600",
        "--skip-update-check",
        "--non-interactive",
        "0x0",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain([format!("target/firmware/knob-{}.bin", variant.name())])
    .collect())
}

pub fn unmet_setting<'a>(
    sdkconfig: &str,
    required: &[(&'a str, &'a str)],
) -> Option<(&'a str, &'a str)> {
    required.iter().copied().find(|(key, value)| {
        !sdkconfig
            .lines()
            .filter_map(|line| line.split_once('='))
            .any(|(name, setting)| name == *key && setting == *value)
    })
}

const FRAMEWORK_PACKAGE: &str = "#esp-idf-sys@";

#[must_use]
pub fn framework_output(line: &str) -> Option<String> {
    let field = |name: &str| {
        let opening = format!("\"{name}\":\"");
        let start = line.find(&opening)? + opening.len();
        let rest = line.get(start..)?;
        let end = rest.find('"')?;
        rest.get(..end).map(|value| value.replace("\\\\", "\\"))
    };
    if field("reason")? != "build-script-executed"
        || !field("package_id")?.contains(FRAMEWORK_PACKAGE)
    {
        return None;
    }
    field("out_dir")
}

pub fn missing_symbols<'a>(symbols: &[&str], required: &[&'a str]) -> Vec<&'a str> {
    required
        .iter()
        .copied()
        .filter(|name| !symbols.contains(name))
        .collect()
}

pub fn forbidden_symbol<'a>(
    symbols: impl IntoIterator<Item = &'a str>,
    forbidden: &[&str],
) -> Option<&'a str> {
    const RETIRED: &[&str] = &[
        "tusb_",
        "tud_",
        "cdcd_",
        "midid_",
        "hidd_open",
        "hidd_init",
        "hidd_deinit",
        "hidd_reset",
        "hidd_control_xfer_cb",
        "hidd_xfer_cb",
        "knob_usb_",
        "dcd_",
        "knob_card_",
        "ff_diskio_",
        "esp_vfs_fat_",
        "f_mkfs",
        "f_mount",
        "esp_extconn_",
        "esp_sip_write_mem",
        "__wrap_esp_extconn_",
        "__wrap_sd_pwr_ctrl_",
    ];
    symbols.into_iter().find(|symbol| {
        forbidden.contains(symbol) || RETIRED.iter().any(|prefix| symbol.starts_with(prefix))
    })
}

pub fn check_radio_image(variant: Variant, program: &[u8]) -> Result<(), &'static str> {
    use crate::radio_image::Blob;
    let image = Blob::firmware(variant.name()).ok_or("Unknown radio image")?;
    for blob in [Blob::Board, Blob::Registry, Blob::Calibration] {
        let bytes = blob.decode(blob.source())?;
        let wanted = usize::from(blob == image || blob == Blob::Calibration);
        let copies = program
            .windows(bytes.len())
            .filter(|window| *window == bytes)
            .count();
        if copies != wanted {
            return Err("Linked radio firmware or calibration differs from the selected variant");
        }
    }
    Ok(())
}

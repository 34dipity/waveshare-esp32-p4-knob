use std::fmt;

pub const FACETS: [&str; 3] = ["simulator", "diagnostics", "settings"];

#[derive(Debug, Clone, Copy)]
pub struct Board<'a> {
    pub bus_devices: &'a [&'a str],
    pub wires: &'a [&'a str],
}

#[derive(Debug, Clone, Copy)]
pub struct Sources<'a> {
    pub ports: &'a str,
    pub fakes: &'a str,
    pub cases: &'a str,
    pub simulator: Simulator<'a>,
    pub settings: &'a [&'a str],
    pub pages: &'a [&'a str],
    pub adapters: &'a str,
    pub placeholders: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct Simulator<'a> {
    pub commands: &'a [&'a str],
    pub outputs: &'a [&'a str],
    pub options: &'a [&'a str],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryFault {
    Syntax(String),
    NoPeripheral,
    MissingField {
        peripheral: String,
        field: &'static str,
    },
    RepeatedPeripheral(String),
    UnknownDeferral {
        peripheral: String,
        deferral: String,
    },
    UnusedDeferral(String),
    Facet {
        peripheral: String,
        facet: &'static str,
    },
    UnknownPort {
        peripheral: String,
        port: String,
    },
    UnknownFake {
        peripheral: String,
        fake: String,
    },
    FakeWithoutPort {
        fake: String,
        port: String,
    },
    NoCase(String),
    UnknownCase {
        peripheral: String,
        case: String,
    },
    UnlistedPort(String),
    UnlistedFake(String),
    UnlistedCase(String),
    UnknownCommand {
        peripheral: String,
        command: String,
    },
    UnknownOutput {
        peripheral: String,
        output: String,
    },
    UnknownOption {
        peripheral: String,
        option: String,
    },
    UnlistedCommand(String),
    UnlistedOutput(String),
    UnknownSetting {
        peripheral: String,
        setting: String,
    },
    UnlistedSetting(String),
    UnknownPage {
        peripheral: String,
        page: String,
    },
    UnlistedPage(String),
    UnknownBusDevice {
        peripheral: String,
        device: String,
    },
    UnlistedBusDevice(String),
    UnknownWire {
        peripheral: String,
        wire: String,
    },
    RepeatedWire(String),
    UnlistedWire(String),
    UnknownAdapter {
        peripheral: String,
        adapter: String,
    },
    UnlistedAdapter(String),
}

impl fmt::Display for RegistryFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(detail) => write!(formatter, "the registry isn't valid: {detail}"),
            Self::NoPeripheral => formatter.write_str("the registry holds no peripheral"),
            Self::MissingField { peripheral, field } => {
                write!(formatter, "peripheral {peripheral} lacks {field}")
            }
            Self::RepeatedPeripheral(name) => write!(formatter, "peripheral {name} appears twice"),
            Self::UnknownDeferral {
                peripheral,
                deferral,
            } => write!(
                formatter,
                "peripheral {peripheral} defers to {deferral}, which the registry doesn't list"
            ),
            Self::UnusedDeferral(name) => {
                write!(
                    formatter,
                    "no record defers to {name}, so the entry is stale"
                )
            }
            Self::Facet { peripheral, facet } => write!(
                formatter,
                "peripheral {peripheral} states neither deferred work nor a reason for its {facet}"
            ),
            Self::UnknownPort { peripheral, port } => {
                write!(
                    formatter,
                    "peripheral {peripheral} names the port {port}, which doesn't exist"
                )
            }
            Self::UnknownFake { peripheral, fake } => {
                write!(
                    formatter,
                    "peripheral {peripheral} names the fake {fake}, which doesn't exist"
                )
            }
            Self::FakeWithoutPort { fake, port } => {
                write!(
                    formatter,
                    "the fake {fake} doesn't implement the port {port}"
                )
            }
            Self::NoCase(peripheral) => {
                write!(
                    formatter,
                    "peripheral {peripheral} names no end-to-end case"
                )
            }
            Self::UnknownCase { peripheral, case } => {
                write!(
                    formatter,
                    "peripheral {peripheral} names the case {case}, which doesn't exist"
                )
            }
            Self::UnlistedPort(port) => write!(formatter, "no record names the port {port}"),
            Self::UnlistedFake(fake) => write!(formatter, "no record names the fake {fake}"),
            Self::UnlistedCase(case) => write!(formatter, "no record names the case {case}"),
            Self::UnknownCommand {
                peripheral,
                command,
            } => write!(
                formatter,
                "peripheral {peripheral} names the script command {command}, which the simulator lacks"
            ),
            Self::UnknownOutput { peripheral, output } => write!(
                formatter,
                "peripheral {peripheral} names the log output {output}, which the simulator lacks"
            ),
            Self::UnknownOption { peripheral, option } => write!(
                formatter,
                "peripheral {peripheral} names the option {option}, which the simulator lacks"
            ),
            Self::UnlistedCommand(command) => {
                write!(formatter, "no record names the script command {command}")
            }
            Self::UnlistedOutput(output) => {
                write!(formatter, "no record names the log output {output}")
            }
            Self::UnknownSetting {
                peripheral,
                setting,
            } => write!(
                formatter,
                "peripheral {peripheral} names the setting {setting}, which the core lacks"
            ),
            Self::UnlistedSetting(setting) => {
                write!(formatter, "no record names the setting {setting}")
            }
            Self::UnknownPage { peripheral, page } => write!(
                formatter,
                "peripheral {peripheral} names the diagnostics page {page}, which the core lacks"
            ),
            Self::UnlistedPage(page) => {
                write!(formatter, "no record names the diagnostics page {page}")
            }
            Self::UnknownBusDevice { peripheral, device } => write!(
                formatter,
                "peripheral {peripheral} names the bus device {device}, which the board lacks"
            ),
            Self::UnlistedBusDevice(device) => {
                write!(formatter, "no record names the bus device {device}")
            }
            Self::UnknownWire { peripheral, wire } => write!(
                formatter,
                "peripheral {peripheral} names the wire {wire}, which the board lacks"
            ),
            Self::RepeatedWire(wire) => write!(formatter, "two records name the wire {wire}"),
            Self::UnlistedWire(wire) => write!(formatter, "no record names the wire {wire}"),
            Self::UnknownAdapter {
                peripheral,
                adapter,
            } => write!(
                formatter,
                "peripheral {peripheral} names the firmware type {adapter}, which fills no port of the record in its place"
            ),
            Self::UnlistedAdapter(adapter) => write!(
                formatter,
                "the firmware type {adapter} fills a port without a record"
            ),
        }
    }
}

impl std::error::Error for RegistryFault {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coverage {
    pub implemented: usize,
    pub deferred: usize,
    pub portless: usize,
    pub cases: usize,
    pub simulated: usize,
    pub settings: usize,
    pub firmware: usize,
    pub placeholders: usize,
}

pub fn check(
    registry: &str,
    sources: &Sources<'_>,
    board: &Board<'_>,
) -> Result<Coverage, RegistryFault> {
    let bus_devices = board.bus_devices;
    let table = registry
        .parse::<toml::Table>()
        .map_err(|error| RegistryFault::Syntax(error.to_string()))?;
    let deferrals = deferrals(&table)?;
    let records = table
        .get("peripheral")
        .and_then(toml::Value::as_array)
        .filter(|records| !records.is_empty())
        .ok_or(RegistryFault::NoPeripheral)?;
    let ports = declared(sources.ports, "pub trait ");
    let fakes = declared(sources.fakes, "pub struct ");
    let implementations = implementations(sources.fakes);
    let cases = cases(sources.cases);

    let mut names: Vec<&str> = Vec::new();
    let mut deferred_to: Vec<&str> = Vec::new();
    let mut named_ports: Vec<&str> = Vec::new();
    let mut named_fakes: Vec<&str> = Vec::new();
    let mut named_cases: Vec<&str> = Vec::new();
    let simulator = sources.simulator;
    let mut named_commands: Vec<&str> = Vec::new();
    let mut named_outputs: Vec<&str> = Vec::new();
    let mut named_options: Vec<&str> = Vec::new();
    let mut named_settings: Vec<&str> = Vec::new();
    let mut named_pages: Vec<&str> = Vec::new();
    let mut named_devices: Vec<&str> = Vec::new();
    let mut named_wires: Vec<&str> = Vec::new();
    let mut named_adapters: Vec<&str> = Vec::new();
    let mut coverage = Coverage {
        implemented: 0,
        deferred: 0,
        portless: 0,
        cases: 0,
        simulated: 0,
        settings: 0,
        firmware: 0,
        placeholders: 0,
    };
    for (index, record) in records.iter().enumerate() {
        let name = text(record, "name").ok_or_else(|| RegistryFault::MissingField {
            peripheral: format!("record {}", index + 1),
            field: "name",
        })?;
        if names.contains(&name) {
            return Err(RegistryFault::RepeatedPeripheral(name.to_owned()));
        }
        names.push(name);
        let missing = |field| RegistryFault::MissingField {
            peripheral: name.to_owned(),
            field,
        };
        let mut defer =
            |deferral: &'_ str| match deferrals.iter().find(|listed| **listed == deferral) {
                Some(listed) => {
                    deferred_to.push(listed);
                    Ok(())
                }
                None => Err(RegistryFault::UnknownDeferral {
                    peripheral: name.to_owned(),
                    deferral: deferral.to_owned(),
                }),
            };
        if let Some(device) = text(record, "bus_device") {
            if !bus_devices.contains(&device) {
                return Err(RegistryFault::UnknownBusDevice {
                    peripheral: name.to_owned(),
                    device: device.to_owned(),
                });
            }
            named_devices.push(device);
        }
        for wire in record
            .get("wires")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
        {
            let wire = wire.as_str().unwrap_or_default();
            if !board.wires.contains(&wire) {
                return Err(RegistryFault::UnknownWire {
                    peripheral: name.to_owned(),
                    wire: wire.to_owned(),
                });
            }
            if named_wires.contains(&wire) {
                return Err(RegistryFault::RepeatedWire(wire.to_owned()));
            }
            named_wires.push(wire);
        }
        if let Some(deferral) = text(record, "deferred") {
            defer(deferral)?;
            coverage.deferred += 1;
            continue;
        }
        if text(record, "portless").is_some() {
            coverage.portless += 1;
            continue;
        }

        let port = text(record, "port").ok_or_else(|| missing("port"))?;
        let fake = text(record, "fake").ok_or_else(|| missing("fake"))?;
        let record_cases = record
            .get("cases")
            .and_then(toml::Value::as_array)
            .ok_or_else(|| missing("cases"))?;
        for facet in FACETS {
            let value = record.get(facet).ok_or_else(|| missing(facet))?;
            let faulty = || RegistryFault::Facet {
                peripheral: name.to_owned(),
                facet,
            };
            let keys: &[&str] = match facet {
                "simulator" => &["commands", "outputs", "options"],
                "settings" => &["items"],
                "diagnostics" => &["pages"],
                _ => &[],
            };
            let names = value.as_table().filter(|table| {
                !table.is_empty() && table.keys().all(|key| keys.contains(&key.as_str()))
            });
            if let Some(names) = names {
                let mut named = 0;
                for (key, known, listed) in [
                    ("commands", simulator.commands, &mut named_commands),
                    ("outputs", simulator.outputs, &mut named_outputs),
                    ("options", simulator.options, &mut named_options),
                    ("items", sources.settings, &mut named_settings),
                    ("pages", sources.pages, &mut named_pages),
                ] {
                    let items = names
                        .get(key)
                        .map(|items| items.as_array().ok_or_else(faulty));
                    for item in items.transpose()?.into_iter().flatten() {
                        let item = item
                            .as_str()
                            .filter(|item| !item.is_empty())
                            .ok_or_else(faulty)?;
                        let Some(known) = known.iter().find(|known| **known == item) else {
                            let (peripheral, item) = (name.to_owned(), item.to_owned());
                            return Err(match key {
                                "commands" => RegistryFault::UnknownCommand {
                                    peripheral,
                                    command: item,
                                },
                                "outputs" => RegistryFault::UnknownOutput {
                                    peripheral,
                                    output: item,
                                },
                                "options" => RegistryFault::UnknownOption {
                                    peripheral,
                                    option: item,
                                },
                                "pages" => RegistryFault::UnknownPage {
                                    peripheral,
                                    page: item,
                                },
                                _ => RegistryFault::UnknownSetting {
                                    peripheral,
                                    setting: item,
                                },
                            });
                        };
                        if !listed.contains(known) {
                            listed.push(known);
                        }
                        named += 1;
                    }
                }
                if named == 0 {
                    return Err(faulty());
                }
                continue;
            }
            let entry = value
                .as_table()
                .filter(|entry| entry.len() == 1)
                .and_then(|entry| entry.iter().next())
                .and_then(|(key, value)| Some((key.as_str(), value.as_str()?)))
                .filter(|(_, value)| !value.is_empty());
            match entry {
                Some(("deferred", deferral)) => defer(deferral)?,
                Some(("none", _)) => {}
                Some(_) | None => {
                    return Err(RegistryFault::Facet {
                        peripheral: name.to_owned(),
                        facet,
                    });
                }
            }
        }
        let firmware = record.get("firmware").ok_or_else(|| missing("firmware"))?;
        let faulty = || RegistryFault::Facet {
            peripheral: name.to_owned(),
            facet: "firmware",
        };
        let entries = firmware.as_table().ok_or_else(faulty)?;
        let entry = |key: &str| {
            entries
                .get(key)
                .and_then(toml::Value::as_str)
                .filter(|value| !value.is_empty())
        };
        let (adapter, home) = match (
            entry("adapter"),
            entry("placeholder"),
            entry("deferred"),
            entries.len(),
        ) {
            (Some(adapter), None, None, 1) => {
                coverage.firmware += 1;
                (adapter, sources.adapters)
            }
            (None, Some(placeholder), Some(deferral), 2) => {
                defer(deferral)?;
                coverage.placeholders += 1;
                (placeholder, sources.placeholders)
            }
            _ => return Err(faulty()),
        };
        if !ports.contains(&port) {
            return Err(RegistryFault::UnknownPort {
                peripheral: name.to_owned(),
                port: port.to_owned(),
            });
        }
        if !fakes.contains(&fake) {
            return Err(RegistryFault::UnknownFake {
                peripheral: name.to_owned(),
                fake: fake.to_owned(),
            });
        }
        if !implementations.contains(&(port, fake)) {
            return Err(RegistryFault::FakeWithoutPort {
                fake: fake.to_owned(),
                port: port.to_owned(),
            });
        }
        if !self::implementations(home).contains(&(port, adapter)) {
            return Err(RegistryFault::UnknownAdapter {
                peripheral: name.to_owned(),
                adapter: adapter.to_owned(),
            });
        }
        named_adapters.push(adapter);
        if record_cases.is_empty() {
            return Err(RegistryFault::NoCase(name.to_owned()));
        }
        for case in record_cases {
            let case = case.as_str().unwrap_or_default();
            if !cases.contains(&case) {
                return Err(RegistryFault::UnknownCase {
                    peripheral: name.to_owned(),
                    case: case.to_owned(),
                });
            }
            if !named_cases.contains(&case) {
                named_cases.push(case);
            }
        }
        named_ports.push(port);
        named_fakes.push(fake);
        coverage.implemented += 1;
    }

    if let Some(port) = ports.iter().find(|port| !named_ports.contains(port)) {
        return Err(RegistryFault::UnlistedPort((*port).to_owned()));
    }
    if let Some((_, fake)) = implementations
        .iter()
        .find(|(port, fake)| ports.contains(port) && !named_fakes.contains(fake))
    {
        return Err(RegistryFault::UnlistedFake((*fake).to_owned()));
    }
    let filling = [sources.adapters, sources.placeholders].map(self::implementations);
    if let Some((_, adapter)) = filling
        .iter()
        .flatten()
        .find(|(port, adapter)| ports.contains(port) && !named_adapters.contains(adapter))
    {
        return Err(RegistryFault::UnlistedAdapter((*adapter).to_owned()));
    }
    if let Some(case) = cases.iter().find(|case| !named_cases.contains(case)) {
        return Err(RegistryFault::UnlistedCase((*case).to_owned()));
    }
    if let Some(command) = simulator
        .commands
        .iter()
        .find(|command| !named_commands.contains(command))
    {
        return Err(RegistryFault::UnlistedCommand((*command).to_owned()));
    }
    if let Some(output) = simulator
        .outputs
        .iter()
        .find(|output| !named_outputs.contains(output))
    {
        return Err(RegistryFault::UnlistedOutput((*output).to_owned()));
    }
    if let Some(setting) = sources
        .settings
        .iter()
        .find(|setting| !named_settings.contains(setting))
    {
        return Err(RegistryFault::UnlistedSetting((*setting).to_owned()));
    }
    if let Some(page) = sources
        .pages
        .iter()
        .find(|page| !named_pages.contains(page))
    {
        return Err(RegistryFault::UnlistedPage((*page).to_owned()));
    }
    if let Some(device) = bus_devices
        .iter()
        .find(|device| !named_devices.contains(device))
    {
        return Err(RegistryFault::UnlistedBusDevice((*device).to_owned()));
    }
    if let Some(wire) = board.wires.iter().find(|wire| !named_wires.contains(wire)) {
        return Err(RegistryFault::UnlistedWire((*wire).to_owned()));
    }
    if let Some(unused) = deferrals
        .iter()
        .find(|deferral| !deferred_to.contains(deferral))
    {
        return Err(RegistryFault::UnusedDeferral((*unused).to_owned()));
    }
    coverage.cases = named_cases.len();
    coverage.simulated = named_commands.len() + named_outputs.len();
    coverage.settings = named_settings.len();
    Ok(coverage)
}

fn text<'a>(record: &'a toml::Value, field: &str) -> Option<&'a str> {
    record
        .get(field)
        .and_then(toml::Value::as_str)
        .filter(|text| !text.is_empty())
}

fn deferrals(table: &toml::Table) -> Result<Vec<&str>, RegistryFault> {
    let Some(entries) = table.get("deferral").and_then(toml::Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut names = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let name = text(entry, "name").ok_or_else(|| RegistryFault::MissingField {
            peripheral: format!("deferral {}", index + 1),
            field: "name",
        })?;
        if text(entry, "reason").is_none() {
            return Err(RegistryFault::MissingField {
                peripheral: name.to_owned(),
                field: "reason",
            });
        }
        names.push(name);
    }
    Ok(names)
}

fn is_name(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn leading_name(text: &str) -> &str {
    let end = text
        .find(|character| !is_name(character))
        .unwrap_or(text.len());
    &text[..end]
}

fn declared<'a>(source: &'a str, start: &str) -> Vec<&'a str> {
    source
        .lines()
        .filter_map(|line| line.strip_prefix(start))
        .map(leading_name)
        .filter(|name| !name.is_empty())
        .collect()
}

fn implementations(source: &str) -> Vec<(&str, &str)> {
    source
        .lines()
        .filter_map(|line| line.strip_prefix("impl"))
        .filter_map(|rest| {
            let rest = match rest.strip_prefix('<') {
                Some(generics) => {
                    let mut depth = 1_usize;
                    let end = generics.find(|character| {
                        match character {
                            '<' => depth += 1,
                            '>' => depth -= 1,
                            _ => {}
                        }
                        depth == 0
                    })?;
                    &generics[end + 1..]
                }
                None => rest,
            };
            let (port, fake) = rest.trim_start().split_once(" for ")?;
            Some((leading_name(port), leading_name(fake)))
        })
        .collect()
}

fn cases(source: &str) -> Vec<&str> {
    let mut cases = Vec::new();
    let mut marked = false;
    for line in source.lines().map(str::trim) {
        if line == "#[test]" {
            marked = true;
        } else if marked && !line.starts_with("#[") {
            if let Some(function) = line.strip_prefix("fn ") {
                cases.push(leading_name(function));
            }
            marked = false;
        }
    }
    cases
}

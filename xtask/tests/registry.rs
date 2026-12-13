use xtask::registry::{Board, Coverage, RegistryFault, Simulator, Sources, check};

const PORTS: &str = "\
/// Delivers knob samples.
pub trait KnobIo {
    fn next(&mut self) -> impl Future<Output = KnobSample>;
}

pub trait HidIo {
    fn changed(&mut self) -> impl Future<Output = bool>;
}

trait Private {}
";

const FAKES: &str = "\
pub struct FakeKnob {
    samples: Receiver<KnobSample>,
}

impl KnobIo for FakeKnob {
    fn next(&mut self) -> impl Future<Output = KnobSample> {}
}

pub struct FakeHid<'a> {
    sent: &'a Sender<Report>,
}

impl<'a> HidIo for FakeHid<'a> {
    fn changed(&mut self) -> impl Future<Output = bool> {}
}

pub struct Orphan;

impl Default for FakeKnob {
    fn default() -> Self {}
}
";

const ADAPTERS: &str = "\
pub struct Knob;

impl KnobIo for Knob {
    fn next(&mut self) -> impl Future<Output = KnobSample> {}
}

impl Default for Knob {
    fn default() -> Self {}
}
";

const PLACEHOLDERS: &str = "\
pub struct NoLink;

impl HidIo for NoLink {
    fn changed(&mut self) -> impl Future<Output = bool> {}
}
";

const CASES: &str = "\
#[test]
fn a_detent_sends_one_stroke() {}

#[test]
fn a_lost_link_sends_nothing() -> io::Result<()> {
    Ok(())
}

fn helper() {}
";

const SOURCES: Sources<'static> = Sources {
    ports: PORTS,
    fakes: FAKES,
    cases: CASES,
    simulator: Simulator {
        commands: &[],
        outputs: &[],
        options: &[],
    },
    settings: &[],
    pages: &[],
    adapters: ADAPTERS,
    placeholders: PLACEHOLDERS,
};

const SIMULATOR: Simulator<'static> = Simulator {
    commands: &["turn", "link"],
    outputs: &["report"],
    options: &["--serial"],
};

const SIMULATED: Sources<'static> = Sources {
    simulator: SIMULATOR,
    ..SOURCES
};

fn simulated() -> String {
    let deferred = "simulator = { deferred = \"simulator\" }";
    let deferral = "[[deferral]]\nname = \"simulator\"\nreason = \"The simulator issue adds the host input of each peripheral.\"\n";
    assert!(REGISTRY.contains(deferral));
    REGISTRY
        .replacen(deferred, "simulator = { commands = [\"turn\"] }", 1)
        .replacen(
            deferred,
            "simulator = { commands = [\"link\"], outputs = [\"report\"] }",
            1,
        )
        .replacen(deferral, "", 1)
}

const BOARD: Board<'static> = Board {
    bus_devices: &["power", "clock"],
    wires: &[
        "knob clockwise",
        "knob counterclockwise",
        "clock interrupt",
        "bus data",
    ],
};

const REGISTRY: &str = r#"
[[deferral]]
name = "simulator"
reason = "The simulator issue adds the host input of each peripheral."

[[deferral]]
name = "desk tools"
reason = "The desk tools issue adds the remaining bus devices and the diagnostics pages."

[[deferral]]
name = "link adapter"
reason = "The link issue adds the adapter of the host link."

[[peripheral]]
name = "knob"
wires = ["knob clockwise", "knob counterclockwise"]
port = "KnobIo"
fake = "FakeKnob"
cases = ["a_detent_sends_one_stroke"]
simulator = { deferred = "simulator" }
diagnostics = { deferred = "desk tools" }
settings = { none = "The layer of a profile holds the knob's feel." }
firmware = { adapter = "Knob" }

[[peripheral]]
name = "host link"
port = "HidIo"
fake = "FakeHid"
cases = ["a_detent_sends_one_stroke", "a_lost_link_sends_nothing"]
simulator = { deferred = "simulator" }
diagnostics = { deferred = "desk tools" }
settings = { none = "The link has no setting." }
firmware = { placeholder = "NoLink", deferred = "link adapter" }

[[peripheral]]
name = "power"
bus_device = "power"
deferred = "desk tools"

[[peripheral]]
name = "clock"
bus_device = "clock"
deferred = "desk tools"
wires = ["clock interrupt"]

[[peripheral]]
name = "shared bus"
wires = ["bus data"]
portless = "Each bus device port shares the bus inside the firmware adapters."
"#;

fn with(from: &str, to: &str) -> String {
    assert!(REGISTRY.contains(from), "{from}");
    REGISTRY.replacen(from, to, 1)
}

fn checked(registry: &str) -> Result<Coverage, RegistryFault> {
    check(registry, &SOURCES, &BOARD)
}

fn text(value: &str) -> String {
    value.to_owned()
}

#[test]
fn a_registry_that_matches_its_sources_passes() {
    assert_eq!(
        checked(REGISTRY),
        Ok(Coverage {
            implemented: 2,
            deferred: 2,
            portless: 1,
            cases: 2,
            simulated: 0,
            settings: 0,
            firmware: 1,
            placeholders: 1,
        })
    );
}

#[test]
fn a_firmware_facet_names_the_adapter_of_its_port_or_a_placeholder_with_its_deferral() {
    let knob = "firmware = { adapter = \"Knob\" }";
    let link = "firmware = { placeholder = \"NoLink\", deferred = \"link adapter\" }";
    assert_eq!(
        checked(&with(&format!("{knob}\n"), "")),
        Err(RegistryFault::MissingField {
            peripheral: text("knob"),
            field: "firmware"
        })
    );
    for (faulty, adapter) in [
        ("firmware = { adapter = \"Sampler\" }", "Sampler"),
        ("firmware = { adapter = \"NoLink\" }", "NoLink"),
        ("firmware = { adapter = \"FakeKnob\" }", "FakeKnob"),
    ] {
        assert_eq!(
            checked(&with(knob, faulty)),
            Err(RegistryFault::UnknownAdapter {
                peripheral: text("knob"),
                adapter: text(adapter)
            }),
            "{faulty}"
        );
    }
    assert_eq!(
        checked(&with(
            link,
            "firmware = { placeholder = \"Knob\", deferred = \"link adapter\" }"
        )),
        Err(RegistryFault::UnknownAdapter {
            peripheral: text("host link"),
            adapter: text("Knob")
        }),
        "a placeholder has to live in the placeholder module and fill the port of its record"
    );
    for faulty in [
        "firmware = { placeholder = \"NoLink\" }",
        "firmware = { adapter = \"Knob\", deferred = \"link adapter\" }",
        "firmware = { adapter = \"Knob\", placeholder = \"NoLink\", deferred = \"link adapter\" }",
        "firmware = { none = \"The link has no adapter.\" }",
        "firmware = \"NoLink\"",
    ] {
        assert_eq!(
            checked(&with(link, faulty)),
            Err(RegistryFault::Facet {
                peripheral: text("host link"),
                facet: "firmware"
            }),
            "{faulty}"
        );
    }
    assert_eq!(
        checked(&with(
            link,
            "firmware = { placeholder = \"NoLink\", deferred = \"later\" }"
        )),
        Err(RegistryFault::UnknownDeferral {
            peripheral: text("host link"),
            deferral: text("later")
        })
    );
}

#[test]
fn a_placeholder_keeps_its_deferral_on_the_list() {
    let deferral = "[[deferral]]\nname = \"link adapter\"\nreason = \"The link issue adds the adapter of the host link.\"\n";
    let adapted = Sources {
        adapters: "impl KnobIo for Knob {}\nimpl HidIo for Link {}\n",
        placeholders: "",
        ..SOURCES
    };
    let registry = with(
        "firmware = { placeholder = \"NoLink\", deferred = \"link adapter\" }",
        "firmware = { adapter = \"Link\" }",
    );
    assert_eq!(
        check(&registry, &adapted, &BOARD),
        Err(RegistryFault::UnusedDeferral(text("link adapter"))),
        "the deferral of a finished adapter has to leave the list"
    );
    assert_eq!(
        check(&registry.replacen(deferral, "", 1), &adapted, &BOARD)
            .map(|coverage| { (coverage.firmware, coverage.placeholders) }),
        Ok((2, 0))
    );
}

#[test]
fn every_firmware_type_that_fills_a_port_has_a_record() {
    let more = Sources {
        adapters: "impl KnobIo for Knob {}\nimpl KnobIo for Spare {}\n",
        ..SOURCES
    };
    assert_eq!(
        check(REGISTRY, &more, &BOARD),
        Err(RegistryFault::UnlistedAdapter(text("Spare")))
    );
    let more = Sources {
        placeholders: "impl HidIo for NoLink {}\nimpl KnobIo for NoKnob {}\n",
        ..SOURCES
    };
    assert_eq!(
        check(REGISTRY, &more, &BOARD),
        Err(RegistryFault::UnlistedAdapter(text("NoKnob")))
    );
    let private = Sources {
        adapters: "impl KnobIo for Knob {}\nimpl Private for Knob {}\nimpl Default for Spare {}\n",
        ..SOURCES
    };
    assert!(check(REGISTRY, &private, &BOARD).is_ok());
}

#[test]
fn a_simulator_facet_names_script_commands_and_log_outputs() {
    assert_eq!(
        check(&simulated(), &SIMULATED, &BOARD),
        Ok(Coverage {
            implemented: 2,
            deferred: 2,
            portless: 1,
            cases: 2,
            simulated: 3,
            settings: 0,
            firmware: 1,
            placeholders: 1,
        })
    );
}

#[test]
fn a_simulator_facet_names_commands_and_outputs_that_exist() {
    let registry = simulated().replacen("commands = [\"turn\"]", "commands = [\"spin\"]", 1);
    assert_eq!(
        check(&registry, &SIMULATED, &BOARD),
        Err(RegistryFault::UnknownCommand {
            peripheral: text("knob"),
            command: text("spin")
        })
    );
    let registry = simulated().replacen("outputs = [\"report\"]", "outputs = [\"sound\"]", 1);
    assert_eq!(
        check(&registry, &SIMULATED, &BOARD),
        Err(RegistryFault::UnknownOutput {
            peripheral: text("host link"),
            output: text("sound")
        })
    );
}

#[test]
fn a_simulator_facet_names_options_that_exist_and_may_name_options_alone() {
    let optional = simulated()
        .replacen(
            "simulator = { commands = [\"turn\"] }",
            "simulator = { commands = [\"turn\", \"link\"], outputs = [\"report\"] }",
            1,
        )
        .replacen(
            "simulator = { commands = [\"link\"], outputs = [\"report\"] }",
            "simulator = { options = [\"--serial\"] }",
            1,
        );
    assert!(check(&optional, &SIMULATED, &BOARD).is_ok());
    let registry = optional.replacen("options = [\"--serial\"]", "options = [\"--socket\"]", 1);
    assert_eq!(
        check(&registry, &SIMULATED, &BOARD),
        Err(RegistryFault::UnknownOption {
            peripheral: text("host link"),
            option: text("--socket")
        })
    );
}

#[test]
fn every_script_command_and_every_log_output_has_a_record() {
    let more_commands = Sources {
        simulator: Simulator {
            commands: &["turn", "link", "press"],
            ..SIMULATOR
        },
        ..SOURCES
    };
    assert_eq!(
        check(&simulated(), &more_commands, &BOARD),
        Err(RegistryFault::UnlistedCommand(text("press")))
    );
    let more_outputs = Sources {
        simulator: Simulator {
            outputs: &["report", "frame"],
            ..SIMULATOR
        },
        ..SOURCES
    };
    assert_eq!(
        check(&simulated(), &more_outputs, &BOARD),
        Err(RegistryFault::UnlistedOutput(text("frame")))
    );
    assert_eq!(
        check(REGISTRY, &SIMULATED, &BOARD),
        Err(RegistryFault::UnlistedCommand(text("turn")))
    );
}

const SETTINGS: [&str; 2] = ["brightness", "haptics"];

const SET: Sources<'static> = Sources {
    settings: &SETTINGS,
    ..SOURCES
};

fn set() -> String {
    with(
        "settings = { none = \"The layer of a profile holds the knob's feel.\" }",
        "settings = { items = [\"brightness\"] }",
    )
    .replacen(
        "settings = { none = \"The link has no setting.\" }",
        "settings = { items = [\"haptics\", \"brightness\"] }",
        1,
    )
}

#[test]
fn a_settings_facet_names_the_settings_of_the_core() {
    assert_eq!(
        check(&set(), &SET, &BOARD),
        Ok(Coverage {
            implemented: 2,
            deferred: 2,
            portless: 1,
            cases: 2,
            simulated: 0,
            settings: 2,
            firmware: 1,
            placeholders: 1,
        })
    );
}

#[test]
fn a_settings_facet_names_settings_that_exist() {
    let registry = set().replacen("items = [\"brightness\"]", "items = [\"contrast\"]", 1);
    assert_eq!(
        check(&registry, &SET, &BOARD),
        Err(RegistryFault::UnknownSetting {
            peripheral: text("knob"),
            setting: text("contrast")
        })
    );
}

#[test]
fn every_setting_of_the_core_has_a_record() {
    let more = Sources {
        settings: &["brightness", "haptics", "rotation"],
        ..SOURCES
    };
    assert_eq!(
        check(&set(), &more, &BOARD),
        Err(RegistryFault::UnlistedSetting(text("rotation")))
    );
    assert_eq!(
        check(REGISTRY, &SET, &BOARD),
        Err(RegistryFault::UnlistedSetting(text("brightness")))
    );
}

#[test]
fn a_settings_facet_holds_items_and_no_other_key() {
    for facet in [
        "{ items = [] }",
        "{ items = [\"\"] }",
        "{ items = \"brightness\" }",
        "{ items = [1] }",
        "{ items = [\"brightness\"], none = \"The knob has one.\" }",
        "{ commands = [\"turn\"] }",
    ] {
        let registry = set().replacen("{ items = [\"brightness\"] }", facet, 1);
        assert_eq!(
            check(&registry, &SET, &BOARD),
            Err(RegistryFault::Facet {
                peripheral: text("knob"),
                facet: "settings"
            }),
            "{facet}"
        );
    }
    let registry = set().replacen(
        "diagnostics = { deferred = \"desk tools\" }",
        "diagnostics = { items = [\"brightness\"] }",
        1,
    );
    assert_eq!(
        check(&registry, &SET, &BOARD),
        Err(RegistryFault::Facet {
            peripheral: text("knob"),
            facet: "diagnostics"
        })
    );
}

const PAGES: [&str; 1] = ["bus"];

const PAGED: Sources<'static> = Sources {
    pages: &PAGES,
    ..SOURCES
};

fn paged() -> String {
    with(
        "diagnostics = { deferred = \"desk tools\" }",
        "diagnostics = { pages = [\"bus\"] }",
    )
}

#[test]
fn a_diagnostics_facet_names_the_pages_of_the_core() {
    assert!(check(&paged(), &PAGED, &BOARD).is_ok());
}

#[test]
fn a_diagnostics_facet_names_pages_that_exist() {
    let registry = paged().replacen("pages = [\"bus\"]", "pages = [\"dials\"]", 1);
    assert_eq!(
        check(&registry, &PAGED, &BOARD),
        Err(RegistryFault::UnknownPage {
            peripheral: text("knob"),
            page: text("dials")
        })
    );
}

#[test]
fn every_page_of_the_core_has_a_record() {
    assert_eq!(
        check(REGISTRY, &PAGED, &BOARD),
        Err(RegistryFault::UnlistedPage(text("bus")))
    );
}

#[test]
fn a_diagnostics_facet_holds_pages_and_no_other_key() {
    for facet in [
        "{ pages = [] }",
        "{ pages = [\"\"] }",
        "{ pages = \"bus\" }",
        "{ pages = [\"bus\"], none = \"The knob has one.\" }",
        "{ items = [\"bus\"] }",
    ] {
        let registry = paged().replacen("{ pages = [\"bus\"] }", facet, 1);
        assert_eq!(
            check(&registry, &PAGED, &BOARD),
            Err(RegistryFault::Facet {
                peripheral: text("knob"),
                facet: "diagnostics"
            }),
            "{facet}"
        );
    }
}

#[test]
fn a_simulator_facet_holds_a_name_and_no_other_key() {
    for facet in [
        "{ commands = [] }",
        "{ commands = [\"\"] }",
        "{ commands = \"turn\" }",
        "{ outputs = [1] }",
        "{ commands = [\"turn\"], deferred = \"simulator\" }",
        "{ commands = [\"turn\"], inputs = [\"turn\"] }",
    ] {
        let registry = simulated().replacen("{ commands = [\"turn\"] }", facet, 1);
        assert_eq!(
            check(&registry, &SIMULATED, &BOARD),
            Err(RegistryFault::Facet {
                peripheral: text("knob"),
                facet: "simulator"
            }),
            "{facet}"
        );
    }
    let registry = simulated().replacen(
        "diagnostics = { deferred = \"desk tools\" }",
        "diagnostics = { commands = [\"turn\"] }",
        1,
    );
    assert_eq!(
        check(&registry, &SIMULATED, &BOARD),
        Err(RegistryFault::Facet {
            peripheral: text("knob"),
            facet: "diagnostics"
        })
    );
}

#[test]
fn a_record_of_the_adapters_alone_states_its_reason() {
    let reason = "portless = \"Each bus device port shares the bus inside the firmware adapters.\"";
    assert_eq!(
        checked(&with(reason, "portless = \"\"")),
        Err(RegistryFault::MissingField {
            peripheral: text("shared bus"),
            field: "port",
        })
    );
    assert_eq!(
        checked(&with(reason, "portless = true")),
        Err(RegistryFault::MissingField {
            peripheral: text("shared bus"),
            field: "port",
        })
    );
    assert_eq!(
        checked(&with(&format!("{reason}\n"), "")),
        Err(RegistryFault::MissingField {
            peripheral: text("shared bus"),
            field: "port",
        })
    );
}

#[test]
fn a_registry_has_to_parse_and_hold_a_peripheral() {
    assert!(matches!(
        checked("[[peripheral"),
        Err(RegistryFault::Syntax(_))
    ));
    assert_eq!(checked(""), Err(RegistryFault::NoPeripheral));
    assert_eq!(
        checked("[[deferral]]\nname = \"simulator\"\nreason = \"later\"\n"),
        Err(RegistryFault::NoPeripheral)
    );
}

#[test]
fn each_field_of_a_record_is_required_while_the_others_hold() {
    for (line, field) in [
        ("port = \"KnobIo\"\n", "port"),
        ("fake = \"FakeKnob\"\n", "fake"),
        ("cases = [\"a_detent_sends_one_stroke\"]\n", "cases"),
        (
            "simulator = { deferred = \"simulator\" }\ndiagnostics = { deferred = \"desk tools\" }\nsettings = { none = \"The layer",
            "simulator",
        ),
    ] {
        let registry = if field == "simulator" {
            with(
                "simulator = { deferred = \"simulator\" }\ndiagnostics",
                "diagnostics",
            )
        } else {
            with(line, "")
        };
        assert_eq!(
            checked(&registry),
            Err(RegistryFault::MissingField {
                peripheral: text("knob"),
                field,
            }),
            "{field}"
        );
    }
    assert_eq!(
        checked(&with("name = \"knob\"\n", "")),
        Err(RegistryFault::MissingField {
            peripheral: text("record 1"),
            field: "name",
        })
    );
    assert_eq!(
        checked(&with("name = \"simulator\"\n", "")),
        Err(RegistryFault::MissingField {
            peripheral: text("deferral 1"),
            field: "name",
        })
    );
    assert_eq!(
        checked(&with(
            "reason = \"The simulator issue adds the host input of each peripheral.\"\n",
            ""
        )),
        Err(RegistryFault::MissingField {
            peripheral: text("simulator"),
            field: "reason",
        })
    );
    assert_eq!(
        checked(&with(
            "deferred = \"desk tools\"\n\n[[peripheral]]\nname = \"clock\"",
            "\n[[peripheral]]\nname = \"clock\""
        )),
        Err(RegistryFault::MissingField {
            peripheral: text("power"),
            field: "port",
        })
    );
}

#[test]
fn a_peripheral_name_appears_once() {
    assert_eq!(
        checked(&with("name = \"host link\"", "name = \"knob\"")),
        Err(RegistryFault::RepeatedPeripheral(text("knob")))
    );
}

#[test]
fn deferred_work_is_listed_and_every_listed_entry_is_used() {
    assert_eq!(
        checked(&with(
            "simulator = { deferred = \"simulator\" }\ndiagnostics = { deferred = \"desk tools\" }\nsettings = { none = \"The layer",
            "simulator = { deferred = \"host preview\" }\ndiagnostics = { deferred = \"desk tools\" }\nsettings = { none = \"The layer"
        )),
        Err(RegistryFault::UnknownDeferral {
            peripheral: text("knob"),
            deferral: text("host preview"),
        })
    );
    assert_eq!(
        checked(&with(
            "bus_device = \"power\"\ndeferred = \"desk tools\"",
            "bus_device = \"power\"\ndeferred = \"later\""
        )),
        Err(RegistryFault::UnknownDeferral {
            peripheral: text("power"),
            deferral: text("later"),
        })
    );
    let unused = format!(
        "{REGISTRY}\n[[deferral]]\nname = \"presets\"\nreason = \"The preset issue adds the settings pages.\"\n"
    );
    assert_eq!(
        checked(&unused),
        Err(RegistryFault::UnusedDeferral(text("presets")))
    );
}

#[test]
fn a_facet_states_deferred_work_or_a_reason() {
    for (from, to) in [
        (
            "settings = { none = \"The link has no setting.\" }",
            "settings = { none = \"\" }",
        ),
        (
            "settings = { none = \"The link has no setting.\" }",
            "settings = \"none\"",
        ),
        (
            "settings = { none = \"The link has no setting.\" }",
            "settings = { page = \"link\" }",
        ),
        (
            "settings = { none = \"The link has no setting.\" }",
            "settings = { none = \"The link has no setting.\", deferred = \"simulator\" }",
        ),
    ] {
        assert_eq!(
            checked(&with(from, to)),
            Err(RegistryFault::Facet {
                peripheral: text("host link"),
                facet: "settings",
            }),
            "{to}"
        );
    }
}

#[test]
fn a_record_names_items_that_exist() {
    assert_eq!(
        checked(&with("port = \"KnobIo\"", "port = \"DialIo\"")),
        Err(RegistryFault::UnknownPort {
            peripheral: text("knob"),
            port: text("DialIo"),
        })
    );
    assert_eq!(
        checked(&with("port = \"KnobIo\"", "port = \"Private\"")),
        Err(RegistryFault::UnknownPort {
            peripheral: text("knob"),
            port: text("Private"),
        })
    );
    assert_eq!(
        checked(&with("fake = \"FakeKnob\"", "fake = \"FakeDial\"")),
        Err(RegistryFault::UnknownFake {
            peripheral: text("knob"),
            fake: text("FakeDial"),
        })
    );
    assert_eq!(
        checked(&with("fake = \"FakeKnob\"", "fake = \"Orphan\"")),
        Err(RegistryFault::FakeWithoutPort {
            fake: text("Orphan"),
            port: text("KnobIo"),
        })
    );
    assert_eq!(
        checked(&with("fake = \"FakeKnob\"", "fake = \"FakeHid\"")),
        Err(RegistryFault::FakeWithoutPort {
            fake: text("FakeHid"),
            port: text("KnobIo"),
        })
    );
    assert_eq!(
        checked(&with(
            "cases = [\"a_detent_sends_one_stroke\"]",
            "cases = [\"a_detent_sends_two_strokes\"]"
        )),
        Err(RegistryFault::UnknownCase {
            peripheral: text("knob"),
            case: text("a_detent_sends_two_strokes"),
        })
    );
    assert_eq!(
        checked(&with(
            "cases = [\"a_detent_sends_one_stroke\"]",
            "cases = [\"helper\"]"
        )),
        Err(RegistryFault::UnknownCase {
            peripheral: text("knob"),
            case: text("helper"),
        })
    );
    assert_eq!(
        checked(&with(
            "cases = [\"a_detent_sends_one_stroke\"]",
            "cases = []"
        )),
        Err(RegistryFault::NoCase(text("knob")))
    );
}

#[test]
fn every_port_and_every_case_has_a_record() {
    let ports = format!("{PORTS}\npub trait KeysIo {{}}\n");
    assert_eq!(
        check(
            REGISTRY,
            &Sources {
                ports: &ports,
                ..SOURCES
            },
            &BOARD
        ),
        Err(RegistryFault::UnlistedPort(text("KeysIo")))
    );
    let fakes = format!("{FAKES}\npub struct Spare;\n\nimpl KnobIo for Spare {{}}\n");
    assert_eq!(
        check(
            REGISTRY,
            &Sources {
                fakes: &fakes,
                ..SOURCES
            },
            &BOARD
        ),
        Err(RegistryFault::UnlistedFake(text("Spare")))
    );
    let cases = format!("{CASES}\n#[test]\nfn a_key_changes_the_layer() {{}}\n");
    assert_eq!(
        check(
            REGISTRY,
            &Sources {
                cases: &cases,
                ..SOURCES
            },
            &BOARD
        ),
        Err(RegistryFault::UnlistedCase(text("a_key_changes_the_layer")))
    );
    let attributed =
        format!("{CASES}\n#[test]\n#[should_panic]\nfn a_stalled_task_stops_the_bench() {{}}\n");
    assert_eq!(
        check(
            REGISTRY,
            &Sources {
                cases: &attributed,
                ..SOURCES
            },
            &BOARD
        ),
        Err(RegistryFault::UnlistedCase(text(
            "a_stalled_task_stops_the_bench"
        )))
    );
}

#[test]
fn every_bus_device_of_the_board_has_a_record() {
    assert_eq!(
        check(
            REGISTRY,
            &SOURCES,
            &Board {
                bus_devices: &["power", "clock", "motion sensor"],
                ..BOARD
            }
        ),
        Err(RegistryFault::UnlistedBusDevice(text("motion sensor")))
    );
    assert_eq!(
        check(
            REGISTRY,
            &SOURCES,
            &Board {
                bus_devices: &["power"],
                ..BOARD
            }
        ),
        Err(RegistryFault::UnknownBusDevice {
            peripheral: text("clock"),
            device: text("clock"),
        })
    );
    assert_eq!(
        checked(&with("bus_device = \"clock\"", "bus_device = \"power\"")),
        Err(RegistryFault::UnlistedBusDevice(text("clock")))
    );
}

#[test]
fn every_wire_of_the_board_belongs_to_one_record() {
    assert_eq!(
        check(
            REGISTRY,
            &SOURCES,
            &Board {
                wires: &[
                    "knob clockwise",
                    "knob counterclockwise",
                    "clock interrupt",
                    "bus data",
                    "boot key"
                ],
                ..BOARD
            }
        ),
        Err(RegistryFault::UnlistedWire(text("boot key")))
    );
    assert_eq!(
        checked(&with(
            "wires = [\"clock interrupt\"]",
            "wires = [\"clock interrupt\", \"clock output\"]"
        )),
        Err(RegistryFault::UnknownWire {
            peripheral: text("clock"),
            wire: text("clock output"),
        })
    );
    assert_eq!(
        checked(&with(
            "wires = [\"clock interrupt\"]",
            "wires = [\"clock interrupt\", \"knob clockwise\"]"
        )),
        Err(RegistryFault::RepeatedWire(text("knob clockwise")))
    );
    assert_eq!(
        checked(&with("wires = [\"clock interrupt\"]\n", "")),
        Err(RegistryFault::UnlistedWire(text("clock interrupt")))
    );
    assert_eq!(
        checked(&with("wires = [\"clock interrupt\"]", "wires = [7]")),
        Err(RegistryFault::UnknownWire {
            peripheral: text("clock"),
            wire: text(""),
        })
    );
}

use std::path::Path;
use xtask::native::check_commands;

fn check(paths: &[&str]) -> Result<(), String> {
    let entries = paths
        .iter()
        .map(|file| serde_json::json!({"file":file, "command":format!("gcc -c {file}")}))
        .collect::<Vec<_>>();
    check_commands(
        &serde_json::Value::Array(entries).to_string(),
        Path::new("/idf/components"),
        Path::new("/out"),
    )
    .map(|_| ())
}

#[test]
fn native_sources_come_from_named_components_or_generated_startup_files() {
    assert!(
        check(&[
            "/idf/components/lwip/lwip/src/core/tcp.c",
            "/idf/components/esp_netif/lwip/esp_netif_lwip.c",
            "/idf/components/esp_wifi/esp32p4/esp_adapter.c",
            "/idf/components/bootloader/subproject/main/bootloader_start.c",
            "/out/main/main.c",
            "/out/build/project_elf_src_esp32p4.c",
            "/out/build/bootloader/project_elf_src_esp32p4.c"
        ])
        .is_ok()
    );
    for input in [
        "/external/components/lwip/driver.c",
        "/idf/components/unknown/driver.c",
        "/idf/components/esp_wifi/../mqtt/mqtt.c",
        "/idf/components/lwip/lwip/src/apps/sntp/sntp.c",
        "/idf/components/lwip/apps/sntp/sntp.c",
        "/idf/components/esp_netif/lwip/esp_netif_sntp.c",
        "/idf/components/tinyusb/device.c",
        "/idf/components/fatfs/src/ff.c",
        "/idf/components/mqtt/mqtt_client.c",
        "/out/build/other.c",
        "/out/managed_components/espressif__mqtt/mqtt_client.c",
        "/repo/firmware/components/knob_usb/driver.c",
    ] {
        assert!(check(&[input]).is_err(), "{input}");
    }
}
#[test]
fn absent_or_incomplete_command_lists_fail_closed() {
    for invalid in ["", "{}", "[]", "[{}]", "[{\"file\":false}]"] {
        assert!(
            check_commands(invalid, Path::new("/idf/components"), Path::new("/out")).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn bluetooth_needs_the_debug_component_to_build_but_does_not_link_it() {
    use xtask::firmware::forbidden_symbol;
    assert!(check(&["/idf/components/esp_gdbstub/src/gdbstub.c"]).is_ok());
    for symbol in [
        "esp_gdbstub_panic_handler",
        "gdbstub.c",
        "gdbstub_read_memory",
    ] {
        assert_eq!(forbidden_symbol([symbol], &[]), Some(symbol));
    }
}

#[test]
fn the_usb_driver_stops_at_the_physical_interface() {
    assert!(
        check(&[
            "/idf/components/usb/usb_phy.c",
            "/idf/components/esp_hw_support/usb_phy/usb_phy.c"
        ])
        .is_ok()
    );
    for file in [
        "usb_host.c",
        "hcd_dwc.c",
        "enum.c",
        "hub.c",
        "usbh.c",
        "usb_phy.c.extra",
    ] {
        assert!(check(&[&format!("/idf/components/usb/{file}")]).is_err());
    }
}

#[test]
fn the_preview_uses_the_same_rust_window_stack_on_desktop_targets() -> std::io::Result<()> {
    for platform in [
        "aarch64-apple-darwin",
        "x86_64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc",
    ] {
        let tree = std::process::Command::new(env!("CARGO"))
            .args([
                "tree",
                "--locked",
                "--package",
                "native-preview",
                "--edges",
                "normal,build",
                "--prefix",
                "none",
                "--target",
                platform,
            ])
            .output()?;
        assert!(
            tree.status.success(),
            "{}",
            String::from_utf8_lossy(&tree.stderr)
        );
        let text = String::from_utf8_lossy(&tree.stdout);
        let has = |name| {
            text.lines()
                .any(|line| line.split_whitespace().next() == Some(name))
        };
        assert!(!has("minifb"), "{platform} compiles native window code");
        assert!(has("winit") && has("softbuffer"), "{platform}");
    }
    Ok(())
}

use serde_json::{Value, json};
use xtask::native::packages;

fn graph() -> serde_json::Result<Value> {
    serde_json::from_str(
        r#"{
        "workspace_members": ["app"],
        "packages": [
            {"id":"app", "name":"knobctl", "version":"0.1.0", "links":null, "targets":[{"kind":["bin"]}]},
            {"id":"mid", "name":"transport", "version":"0.1.0", "links":null, "targets":[{"kind":["lib"]}]},
            {"id":"leaf", "name":"driver", "version":"0.1.0", "links":null, "targets":[{"kind":["lib"]}]}
        ],
        "resolve": {"nodes":[
            {"id":"app", "deps":[{"pkg":"mid","dep_kinds":[{"kind":null}]}], "features":[]},
            {"id":"mid", "deps":[{"pkg":"leaf","dep_kinds":[{"kind":"build"}]}], "features":[]},
            {"id":"leaf", "deps":[], "features":[]}
        ]}
    }"#,
    )
}

#[test]
fn every_build_script_and_native_link_in_the_product_graph_needs_a_record() -> serde_json::Result<()>
{
    let mut metadata = graph()?;
    let check_graph = |data: &Value| packages::check(data, &["knobctl"]);
    assert!(check_graph(&metadata).is_ok());
    metadata["packages"][2]["links"] = json!("network");
    assert!(check_graph(&metadata).is_err());
    metadata["packages"][2]["links"] = Value::Null;
    metadata["packages"][2]["targets"] =
        serde_json::from_str(r#"[{"kind":["lib"]},{"kind":["custom-build"]}]"#)?;
    assert!(check_graph(&metadata).is_err());
    metadata["resolve"]["nodes"][1]["deps"][0] =
        serde_json::from_str(r#"{"pkg":"leaf","dep_kinds":[{"kind":"dev"}]}"#)?;
    assert!(check_graph(&metadata).is_ok());
    metadata["resolve"]["nodes"][1]["deps"][0]["dep_kinds"] =
        serde_json::from_str(r#"[{"kind":"dev"},{"kind":null}]"#)?;
    assert!(check_graph(&metadata).is_err());
    Ok(())
}

fn metadata(platform: &str, firmware: bool) -> std::io::Result<Value> {
    use std::{io, process::Command};
    let mut cargo = Command::new(env!("CARGO"));
    cargo
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--filter-platform",
            platform,
        ]);
    if firmware {
        cargo.args(["--manifest-path", "firmware/Cargo.toml"]);
    }
    let output = cargo.output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[test]
fn locked_products_use_reviewed_build_scripts_and_native_links() -> std::io::Result<()> {
    for platform in [
        "aarch64-apple-darwin",
        "x86_64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc",
        "wasm32-unknown-unknown",
        "riscv32imafc-esp-espidf",
    ] {
        let firmware = platform.ends_with("espidf");
        let graph = metadata(platform, firmware)?;
        let products: &[&str] = match platform {
            "riscv32imafc-esp-espidf" => &["p4knob-firmware"],
            "wasm32-unknown-unknown" => &["preview-page"],
            _ => &["knobctl", "native-preview"],
        };
        packages::check(&graph, products)
            .map_err(|error| std::io::Error::other(format!("{platform}: {error}")))?;
    }
    Ok(())
}

#[test]
fn a_build_script_record_covers_one_version_and_link_name() -> serde_json::Result<()> {
    let mut data = graph()?;
    let check_driver = |data: &Value| packages::check(data, &["knobctl"]);
    data["packages"][2] = serde_json::from_str(
        r#"{
        "id":"leaf","name":"embassy-time-driver","version":"0.2.3","links":"embassy-time",
        "source":"registry+https://github.com/rust-lang/crates.io-index","targets":[{"kind":["custom-build"]}]
    }"#,
    )?;
    assert!(check_driver(&data).is_ok());
    data["packages"][2]["links"] = json!("different");
    assert!(check_driver(&data).is_err());
    data["packages"][2]["links"] = json!("embassy-time");
    data["packages"][2]["version"] = json!("0.2.4");
    assert!(check_driver(&data).is_err());
    data["packages"][2]["version"] = json!("0.2.3");
    data["packages"][2]["source"] = Value::Null;
    assert!(check_driver(&data).is_err());
    Ok(())
}

#[test]
fn a_transitive_compiler_must_have_a_reviewed_caller() -> std::io::Result<()> {
    let mut graph = metadata("x86_64-unknown-linux-gnu", false)?;
    let roots = ["native-preview"];
    let index = |name: &str| -> std::io::Result<usize> {
        let package = graph["packages"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|package| package["name"] == name)
            .ok_or_else(|| std::io::Error::other(name.to_owned()))?;
        graph["resolve"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .position(|node| node["id"] == package["id"])
            .ok_or_else(|| std::io::Error::other(name.to_owned()))
    };
    let wayland = index("wayland-backend")?;
    let client = index("wayland-client")?;
    let cc = index("cc")?;
    let sys = index("wayland-sys")?;
    let features = graph["resolve"]["nodes"][wayland]["features"].clone();
    graph["resolve"]["nodes"][wayland]["features"] =
        serde_json::from_str(r#"["log", "client_system", "dlopen"]"#)?;
    assert!(packages::check(&graph, &roots).is_err());
    graph["resolve"]["nodes"][wayland]["features"] = features;
    let dep = graph["resolve"]["nodes"][cc]["id"].clone();
    graph["resolve"]["nodes"][client]["deps"] =
        serde_json::from_str(r#"[{"pkg":null,"dep_kinds":[{"kind":"build"}]}]"#)?;
    graph["resolve"]["nodes"][client]["deps"][0]["pkg"] = dep;
    assert!(packages::check(&graph, &roots).is_err());
    graph["resolve"]["nodes"][client]["deps"] = serde_json::from_str(r#"[]"#)?;
    graph["resolve"]["nodes"][sys]["features"] = serde_json::from_str(r#"["client"]"#)?;
    assert!(packages::check(&graph, &roots).is_err());
    Ok(())
}

use xtask::native::link;

#[test]
fn linked_files_require_a_compiler_entry_or_a_platform_record() {
    let compiled =
        std::collections::BTreeSet::from(["usb_phy.c".to_owned(), "vectors.S".to_owned()]);
    let check_files = |names: &[&str]| link::check(&compiled, names.iter().copied());
    let known = [
        "usb_phy.c",
        "vectors.S.obj",
        "core.bb5195bea36636d-cgu.00",
        "3ag54y1jk51c4x208mpozfktc",
        "dtoa.c",
        "ieee80211.o",
    ];
    assert_eq!(check_files(&known), Ok(()));
    for name in [
        "unexpected.c",
        "foo.cc",
        "tusb.c.obj",
        "fake-cgu.0",
        "unknown.o",
        "../usb_phy.c",
        "libc.a",
        "vectors.S.o",
        "foo.s",
        "",
    ] {
        assert!(check_files(&["usb_phy.c", name]).is_err(), "{name}");
    }
    assert!(check_files(&[]).is_err());
    assert!(check_files(&["core.bb5195bea36636d-cgu.00"]).is_err());
}

#[test]
fn only_the_compiled_source_names_are_eligible_at_link_time() -> Result<(), String> {
    let inputs = check_commands(
        r#"[{"file":"/idf/components/usb/usb_phy.c","command":"gcc -c /idf/components/usb/usb_phy.c"},{"file":"/idf/components/hal/start.S","command":"gcc -c /idf/components/hal/start.S"}]"#,
        Path::new("/idf/components"),
        Path::new("/out"),
    )?.approved("754e19d7ec569d108d5944b215e858780420c58105eea0dd12264ce9cf477902")?;
    assert_eq!(
        link::check(&inputs, ["usb_phy.c", "start.S.obj"].into_iter()),
        Ok(())
    );
    assert!(link::check(&inputs, ["usb_phy.c", "other.c"].into_iter()).is_err());
    Ok(())
}

#[test]
fn an_anonymous_file_before_the_linker_symbols_is_a_marker() {
    use object::SymbolKind::{File, Unknown};
    let driver = (File, "usb_phy.c");
    let marker = (File, "");
    let rtc = (Unknown, "_rtc_code_end");
    assert_eq!(
        link::files([driver, marker, rtc].into_iter()),
        ["usb_phy.c"]
    );
    for other in [(Unknown, "_other"), (File, "_rtc_code_end")] {
        assert_eq!(link::files([driver, marker, other].into_iter())[1], "");
    }
    assert_eq!(link::files([driver, marker].into_iter()), ["usb_phy.c", ""]);
}

#[test]
fn compiler_commands_name_the_registered_translation_unit() {
    let check = |entry| {
        check_commands(
            &serde_json::Value::Array(vec![entry]).to_string(),
            Path::new("/idf/components"),
            Path::new("/out"),
        )
    };
    let file = "/idf/components/usb/usb_phy.c";
    for entry in [
        serde_json::json!({"file":file}),
        serde_json::json!({"file":file, "command":false}),
        serde_json::json!({"file":file, "command":"gcc -c /external/other.c"}),
        serde_json::json!({"file":file, "command":format!("gcc -c {file} /external/other.c")}),
        serde_json::json!({"file":file, "command":format!("gcc /external/other.S -c {file}")}),
        serde_json::json!({"file":file, "command":format!("gcc -c /external/other.cpp -c {file}")}),
    ] {
        assert!(check(entry.clone()).is_err(), "{entry}");
    }
    for input in [file.to_owned(), format!("\"{file}\"")] {
        let entry = serde_json::json!({"file": file, "command": format!("gcc -o usb_phy.c.obj -c {input}")});
        assert!(check(entry).is_ok());
    }
}

#[test]
fn a_registration_covers_the_complete_list_of_compile_inputs() -> Result<(), String> {
    const REVIEWED: &str = "de33ed2e858ea6c07e1f5d6c9b7e0c66b702ff435d69e9bb8438575fbf171215";
    let check_list = |root: &str, paths: &[&str]| {
        let rows = paths
            .iter()
            .map(|path| {
                let file = format!("{root}/{path}");
                serde_json::json!({"command":format!("gcc -c {file}"), "file":file})
            })
            .collect();
        check_commands(
            &Value::Array(rows).to_string(),
            &Path::new(root).join("components"),
            &Path::new(root).join("out"),
        )?
        .approved(REVIEWED)
    };
    let mut files = [
        "out/main/main.c",
        "components/usb/usb_phy.c",
        "components/hal/start.S",
    ];
    let approved = check_list("/checkout", &files)?;
    files.reverse();
    assert_eq!(check_list("/other", &files)?, approved);
    for changed in [
        vec![files[0], files[1]],
        vec![files[0], files[1], files[2], files[0]],
        vec![files[0], files[1], files[2], "components/lwip/another.c"],
        vec!["components/hal/other/start.S", files[1], files[2]],
    ] {
        assert!(check_list("/checkout", &changed).is_err(), "{changed:?}");
    }
    Ok(())
}

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn list(value: &Value) -> Result<&[Value], String> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "missing cargo metadata array".to_owned())
}

fn name(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .ok_or_else(|| "missing cargo metadata name".to_owned())
}

fn indexed(values: &Value) -> Result<BTreeMap<&str, &Value>, String> {
    let mut map = BTreeMap::new();
    for value in list(values)? {
        let id = name(&value["id"])?;
        if map.insert(id, value).is_some() {
            return Err(format!("duplicate package {id}"));
        }
    }
    Ok(map)
}

const SCRIPTS: &[&str] = &[
    "ahash@0.8.17",
    "anyhow@1.0.104",
    "bindgen@0.72.1",
    "camino@1.2.6",
    "clang-sys@1.9.1#clang",
    "crc32fast@1.5.5",
    "crossbeam-deque@0.8.8",
    "crossbeam-epoch@0.9.21",
    "crossbeam-utils@0.8.23",
    "defmt-macros@1.2.0",
    "defmt@1.2.0#defmt",
    "embassy-sync@0.8.0",
    "embassy-sync@0.9.0",
    "embassy-time-driver@0.2.2#embassy-time",
    "embassy-time-driver@0.2.3#embassy-time",
    "embassy-time-queue-utils@0.3.2#embassy-time-queue",
    "embassy-usb@0.7.0",
    "embedded-hal-async@1.0.0",
    "esp-idf-hal@0.47.0#esp_idf_hal",
    "esp-idf-svc@0.53.0#esp_idf_svc",
    "esp-idf-sys@0.38.1#esp_idf",
    "generic-array@0.14.7",
    "getrandom@0.4.3",
    "heapless@0.9.4",
    "libc@0.2.191",
    "nix@0.29.0",
    "num-traits@0.2.19",
    "objc-sys@0.3.5#objc_0_3",
    "objc2@0.6.5",
    "p4knob-firmware@0.1.0",
    "portable-atomic@1.15.0",
    "prettyplease@0.2.37#prettyplease02",
    "proc-macro2@1.0.107",
    "quote@1.0.47",
    "rustix@0.38.44",
    "rustix@1.1.6",
    "rustversion@1.0.23",
    "serde@1.0.230",
    "serde_core@1.0.230",
    "serde_json@1.0.157",
    "smithay-client-toolkit@0.19.2",
    "syn@1.0.109",
    "thiserror@1.0.69",
    "thiserror@2.0.21",
    "tiny-xlib@0.2.5",
    "uncased@0.9.10",
    "wasm-bindgen-shared@0.2.130#wasm_bindgen",
    "wasm-bindgen@0.2.130",
    "wayland-backend@0.3.17",
    "wayland-client@0.31.15",
    "wayland-sys@0.31.11",
    "windows_x86_64_msvc@0.52.6",
    "winit@0.30.13",
    "x11-dl@2.21.0",
    "zerocopy@0.8.66",
    "zmij@1.0.23",
];

fn registered(package: &Value) -> Result<(), String> {
    let mut build = false;
    for target in list(&package["targets"])? {
        if list(&target["kind"])?
            .iter()
            .any(|kind| kind == "custom-build")
        {
            build = true;
        }
    }
    if !build && package["links"].is_null() {
        return Ok(());
    }
    let package_name = name(&package["name"])?;
    let version = name(&package["version"])?;
    let mut key = format!("{package_name}@{version}");
    if !package["links"].is_null() {
        key.push('#');
        key.push_str(name(&package["links"])?);
    }
    let trusted = match package_name {
        "p4knob-firmware" | "esp-idf-hal" | "esp-idf-svc" => package["source"].is_null(),
        _ => package["source"] == "registry+https://github.com/rust-lang/crates.io-index",
    };
    if !trusted || !SCRIPTS.contains(&key.as_str()) {
        return Err(format!("unregistered build or native link for {key}"));
    }
    Ok(())
}

fn feature_set(package: &str, node: &Value) -> Result<(), String> {
    let features = list(&node["features"])?;
    let active = |feature: &str| features.iter().any(|name| name == feature);
    match package {
        "wayland-backend" if active("log") => Err("Wayland logging builds C shims".into()),
        "wayland-sys" | "tiny-xlib" if !active("dlopen") => {
            Err(format!("{package} must load system libraries dynamically"))
        }
        _ => Ok(()),
    }
}

fn compiler(parent: &str, child: &str, firmware: bool) -> Result<(), String> {
    let valid = match child {
        "cc" => {
            if firmware {
                parent == "cmake"
            } else {
                parent == "wayland-backend"
            }
        }
        "cmake" => firmware && matches!(parent, "embuild" | "esp-idf-sys"),
        "bindgen" => firmware && parent == "embuild",
        "pkg-config" => !firmware && matches!(parent, "tiny-xlib" | "x11-dl" | "wayland-sys"),
        _ => true,
    };
    if valid {
        Ok(())
    } else {
        Err(format!("unregistered dependency from {parent} to {child}"))
    }
}

pub fn check(metadata: &Value, roots: &[&str]) -> Result<(), String> {
    let packages = indexed(&metadata["packages"])?;
    let nodes = indexed(&metadata["resolve"]["nodes"])?;
    let members = list(&metadata["workspace_members"])?;
    let mut pending = Vec::new();
    for &root in roots {
        let Some(id) = members
            .iter()
            .filter_map(Value::as_str)
            .find(|id| packages.get(id).is_some_and(|p| p["name"] == root))
        else {
            return Err(format!("missing product {root}"));
        };
        pending.push(id);
    }
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let package = packages
            .get(id)
            .ok_or_else(|| format!("missing package {id}"))?;
        let node = nodes
            .get(id)
            .ok_or_else(|| format!("missing dependency graph for {id}"))?;
        registered(package)?;
        let parent = name(&package["name"])?;
        feature_set(parent, node)?;
        for dep in list(&node["deps"])? {
            let kinds = list(&dep["dep_kinds"])?;
            if kinds.iter().any(|kind| kind["kind"] != "dev") {
                let child = name(&dep["pkg"])?;
                let target = packages
                    .get(child)
                    .ok_or_else(|| format!("missing package {child}"))?;
                compiler(
                    parent,
                    name(&target["name"])?,
                    roots.contains(&"p4knob-firmware"),
                )?;
                pending.push(child);
            }
        }
    }
    Ok(())
}

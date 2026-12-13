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

fn registered(package: &Value) -> Result<(), String> {
    let build = list(&package["targets"])?
        .iter()
        .any(|target| target["kind"] == serde_json::json!(["custom-build"]));
    if build || !package["links"].is_null() {
        return Err(format!(
            "unregistered build or native link for {}",
            name(&package["name"])?
        ));
    }
    Ok(())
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
        for dep in list(&node["deps"])? {
            let kinds = list(&dep["dep_kinds"])?;
            if kinds.iter().any(|kind| kind["kind"] != "dev") {
                pending.push(name(&dep["pkg"])?);
            }
        }
    }
    Ok(())
}

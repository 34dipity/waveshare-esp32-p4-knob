use device_core::registry::DESK;
use device_preview::{replay::replay, script::parse};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../verification/fixtures");

fn files(extension: &str) -> io::Result<Vec<PathBuf>> {
    let mut paths: Vec<PathBuf> = fs::read_dir(FIXTURES)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<_>>()?;
    paths.retain(|path| path.extension().is_some_and(|found| found == extension));
    paths.sort();
    Ok(paths)
}

fn named(path: &Path, fault: &dyn std::fmt::Display) -> io::Error {
    io::Error::other(format!("{}: {fault}", path.display()))
}

#[test]
fn every_script_replays_to_its_recorded_log_with_a_frame() -> io::Result<()> {
    let scripts = files("events")?;
    assert!(scripts.len() >= 2, "the fixtures hold {scripts:?}");
    for script in scripts {
        let text = fs::read_to_string(&script)?;
        let steps = parse(&text).map_err(|fault| named(&script, &fault))?;
        let recording = replay(&DESK, &steps)?;
        let log = script.with_extension("log");
        let recorded = fs::read_to_string(&log).map_err(|error| named(&log, &error))?;
        assert!(
            recording.frame().is_ok(),
            "{} shows no frame",
            script.display()
        );
        assert_eq!(recording.log(), recorded, "{}", script.display());
    }
    Ok(())
}

#[test]
fn every_recorded_log_belongs_to_a_script() -> io::Result<()> {
    for log in files("log")? {
        assert!(
            log.with_extension("events").is_file(),
            "{} has no script",
            log.display()
        );
    }
    Ok(())
}

#[path = "build/radio.rs"]
mod radio;

use radio::Blob;
use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    embuild::espidf::sysenv::output();
    println!("cargo:rerun-if-env-changed=P4KNOB_VARIANT");
    let output = PathBuf::from(env::var("OUT_DIR").map_err(io::Error::other)?);
    let firmware = Blob::firmware(&env::var("P4KNOB_VARIANT").map_err(io::Error::other)?)
        .ok_or_else(|| io::Error::other("Unknown radio image"))?;
    for (name, blob) in [
        ("radio.bin", firmware),
        ("calibration.bin", Blob::Calibration),
    ] {
        fs::write(
            output.join(name),
            blob.decode(blob.source()).map_err(io::Error::other)?,
        )?;
    }
    Ok(())
}

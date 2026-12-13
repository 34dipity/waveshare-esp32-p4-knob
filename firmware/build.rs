#[path = "build/radio.rs"]
mod radio;

use radio::Blob;
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    embuild::espidf::sysenv::output();
    println!("cargo:rerun-if-env-changed=P4KNOB_VARIANT");
    let output = PathBuf::from(env::var("OUT_DIR")?);
    let firmware = Blob::firmware(&env::var("P4KNOB_VARIANT")?).ok_or("Unknown radio image")?;
    for (name, blob) in [
        ("radio.bin", firmware),
        ("calibration.bin", Blob::Calibration),
    ] {
        fs::write(output.join(name), blob.decode(blob.source())?)?;
    }
    Ok(())
}

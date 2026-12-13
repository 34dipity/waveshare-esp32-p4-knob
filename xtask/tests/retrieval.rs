use std::{env, fs, io, path::PathBuf, process};
use xtask::retrieval::{SettleFault, settle};

fn scratch(name: &str) -> io::Result<PathBuf> {
    let root = env::temp_dir().join(format!("p4knob-retrieval-{}-{name}", process::id()));
    if root.exists() {
        fs::remove_dir_all(&root)?;
    }
    fs::create_dir_all(&root)?;
    Ok(root)
}

fn digest_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

#[test]
fn a_retrieved_file_with_the_recorded_digest_moves_to_its_destination() -> io::Result<()> {
    let root = scratch("match")?;
    let partial = root.join("archive.partial");
    let destination = root.join("archive");
    fs::write(&partial, b"emulator")?;
    let recorded = digest_of(b"emulator");
    assert_eq!(settle(&partial, &destination, &recorded), Ok(()));
    assert_eq!(fs::read(&destination)?, b"emulator");
    assert!(!partial.exists(), "the partial file left its place");
    fs::remove_dir_all(root)
}

#[test]
fn a_retrieved_file_with_another_digest_leaves_nothing_behind() -> io::Result<()> {
    let root = scratch("mismatch")?;
    let partial = root.join("archive.partial");
    let destination = root.join("archive");
    fs::write(&partial, b"tampered")?;
    assert_eq!(
        settle(&partial, &destination, &digest_of(b"emulator")),
        Err(SettleFault::Mismatch {
            actual: digest_of(b"tampered")
        })
    );
    assert!(!partial.exists(), "the refused file leaves its place");
    assert!(!destination.exists(), "the destination stays empty");
    fs::remove_dir_all(root)
}

use sha2::{Digest, Sha256};
use std::{fmt, fs, path::Path};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettleFault {
    File(String),
    Mismatch { actual: String },
}

impl fmt::Display for SettleFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(error) => formatter.write_str(error),
            Self::Mismatch { actual } => write!(
                formatter,
                "retrieved bytes have sha256 {actual}, which differs from the record"
            ),
        }
    }
}

impl std::error::Error for SettleFault {}

pub fn settle(partial: &Path, destination: &Path, sha256: &str) -> Result<(), SettleFault> {
    let failed =
        |error: std::io::Error| SettleFault::File(format!("{}: {error}", partial.display()));
    let bytes = fs::read(partial).map_err(failed)?;
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != sha256 {
        fs::remove_file(partial).map_err(failed)?;
        return Err(SettleFault::Mismatch { actual });
    }
    fs::rename(partial, destination).map_err(failed)
}

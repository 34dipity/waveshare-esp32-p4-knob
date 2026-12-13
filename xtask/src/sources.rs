use std::{collections::BTreeSet, fmt};

pub const REQUIRED_FIELDS: [&str; 6] = [
    "url",
    "retrieved",
    "model",
    "revision",
    "license",
    "unverified",
];
pub const ASSET_FIELDS: [&str; 5] = ["url", "retrieved", "revision", "license", "role"];
pub const PRESERVED_DIRECTORY: &str = "upstream";
pub const SNAPSHOT_PREFIX: &str = "https://web.archive.org/web/";
const SNAPSHOT_TIMESTAMP_DIGITS: usize = 14;
const SHA256_HEX_DIGITS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preserved {
    local_file: String,
    sha256: String,
}

impl Preserved {
    pub fn local_file(&self) -> &str {
        &self.local_file
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsaved {
    file: String,
    sha256: String,
}

impl Unsaved {
    pub fn file(&self) -> &str {
        &self.file
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Bytes {
    Cited,
    Preserved(Preserved),
    Unsaved(Unsaved),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    url: String,
    bytes: Bytes,
}

impl Source {
    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn preserved(&self) -> Option<&Preserved> {
        match &self.bytes {
            Bytes::Preserved(file) => Some(file),
            Bytes::Cited | Bytes::Unsaved(_) => None,
        }
    }

    pub fn unsaved(&self) -> Option<&Unsaved> {
        match &self.bytes {
            Bytes::Unsaved(file) => Some(file),
            Bytes::Cited | Bytes::Preserved(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedFile {
    pub local_file: String,
    pub sha256: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InventoryFault {
    Syntax(String),
    NoSources,
    MissingField { record: usize, field: &'static str },
    FileWithoutDigest { record: usize },
    DigestWithoutFile { record: usize },
    MalformedDigest { record: usize },
    PathOutsidePreservedDirectory { record: usize },
    PathOutsideUnsavedDirectory { record: usize },
    TwoPlaces { record: usize },
    UnsavedAsset { record: usize },
    DuplicateFile { record: usize },
    MalformedSnapshot { record: usize },
}

impl fmt::Display for InventoryFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(detail) => {
                write!(formatter, "source inventory is not valid TOML: {detail}")
            }
            Self::NoSources => formatter.write_str("source inventory lists no [[source]] record"),
            Self::MissingField { record, field } => {
                write!(formatter, "source record {record} is missing {field}")
            }
            Self::FileWithoutDigest { record } => {
                write!(
                    formatter,
                    "source record {record} names a file without sha256"
                )
            }
            Self::DigestWithoutFile { record } => {
                write!(
                    formatter,
                    "source record {record} names sha256 without local_file or unsaved_file"
                )
            }
            Self::MalformedDigest { record } => write!(
                formatter,
                "source record {record} needs a sha256 of {SHA256_HEX_DIGITS} lowercase hexadecimal digits"
            ),
            Self::PathOutsidePreservedDirectory { record } => write!(
                formatter,
                "source record {record} needs a local_file below {PRESERVED_DIRECTORY}/ without traversal"
            ),
            Self::PathOutsideUnsavedDirectory { record } => write!(
                formatter,
                "source record {record} needs an unsaved_file that names a path without traversal"
            ),
            Self::TwoPlaces { record } => write!(
                formatter,
                "source record {record} names both local_file and unsaved_file"
            ),
            Self::UnsavedAsset { record } => write!(
                formatter,
                "asset record {record} names an unsaved_file, which no command retrieves"
            ),
            Self::DuplicateFile { record } => {
                write!(formatter, "source record {record} repeats an earlier file")
            }
            Self::MalformedSnapshot { record } => write!(
                formatter,
                "source record {record} needs a snapshot of the form {SNAPSHOT_PREFIX}<14 digits>/<address>"
            ),
        }
    }
}

impl std::error::Error for InventoryFault {}

#[derive(Debug, PartialEq, Eq)]
pub enum UnsavedFault {
    Absent { file: String },
    DigestMismatch { file: String, actual: String },
    Unlisted { file: String },
}

impl fmt::Display for UnsavedFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Absent { file } => write!(formatter, "unsaved source is absent: {file}"),
            Self::DigestMismatch { file, actual } => write!(
                formatter,
                "unsaved source {file} has sha256 {actual}, which differs from its record"
            ),
            Self::Unlisted { file } => {
                write!(formatter, "unsaved file has no source record: {file}")
            }
        }
    }
}

impl std::error::Error for UnsavedFault {}

#[derive(Debug, PartialEq, Eq)]
pub enum PreservationFault {
    Missing { local_file: String },
    DigestMismatch { local_file: String, actual: String },
    Unlisted { local_file: String },
}

impl fmt::Display for PreservationFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { local_file } => {
                write!(formatter, "preserved source is missing: {local_file}")
            }
            Self::DigestMismatch { local_file, actual } => write!(
                formatter,
                "preserved source {local_file} has sha256 {actual}, which differs from its record"
            ),
            Self::Unlisted { local_file } => {
                write!(
                    formatter,
                    "preserved file has no source record: {local_file}"
                )
            }
        }
    }
}

impl std::error::Error for PreservationFault {}

#[derive(Debug, PartialEq, Eq)]
pub struct Inventory {
    sources: Vec<Source>,
}

impl Inventory {
    pub fn parse_assets(text: &str) -> Result<Self, InventoryFault> {
        Self::parse_records(text, &ASSET_FIELDS, false)
    }

    pub fn parse(text: &str) -> Result<Self, InventoryFault> {
        Self::parse_records(text, &REQUIRED_FIELDS, true)
    }

    fn parse_records(
        text: &str,
        required: &[&'static str],
        retrieves_unsaved: bool,
    ) -> Result<Self, InventoryFault> {
        let table = text
            .parse::<toml::Table>()
            .map_err(|error| InventoryFault::Syntax(error.to_string()))?;
        let records = table
            .get("source")
            .and_then(toml::Value::as_array)
            .filter(|records| !records.is_empty())
            .ok_or(InventoryFault::NoSources)?;
        let mut sources = Vec::with_capacity(records.len());
        let mut preserved_files = BTreeSet::new();
        let mut unsaved_files = BTreeSet::new();
        for (record, value) in records.iter().enumerate() {
            for field in required {
                if text_field(value, field).is_none() {
                    return Err(InventoryFault::MissingField { record, field });
                }
            }
            let url = text_field(value, "url").ok_or(InventoryFault::MissingField {
                record,
                field: "url",
            })?;
            if !retrieves_unsaved && value.get("unsaved_file").is_some() {
                return Err(InventoryFault::UnsavedAsset { record });
            }
            let digest = |digest: &toml::Value| {
                digest
                    .as_str()
                    .filter(|digest| is_sha256(digest))
                    .map(str::to_owned)
                    .ok_or(InventoryFault::MalformedDigest { record })
            };
            let bytes = match (
                value.get("local_file"),
                value.get("unsaved_file"),
                value.get("sha256"),
            ) {
                (None, None, None) => Bytes::Cited,
                (Some(_), Some(_), _) => return Err(InventoryFault::TwoPlaces { record }),
                (Some(_), None, None) | (None, Some(_), None) => {
                    return Err(InventoryFault::FileWithoutDigest { record });
                }
                (None, None, Some(_)) => return Err(InventoryFault::DigestWithoutFile { record }),
                (Some(file), None, Some(sha256)) => {
                    let local_file = file
                        .as_str()
                        .filter(|path| inside_preserved_directory(path))
                        .ok_or(InventoryFault::PathOutsidePreservedDirectory { record })?;
                    let sha256 = digest(sha256)?;
                    if !preserved_files.insert(local_file) {
                        return Err(InventoryFault::DuplicateFile { record });
                    }
                    Bytes::Preserved(Preserved {
                        local_file: local_file.to_owned(),
                        sha256,
                    })
                }
                (None, Some(file), Some(sha256)) => {
                    let file = file
                        .as_str()
                        .filter(|path| is_descending_path(path))
                        .ok_or(InventoryFault::PathOutsideUnsavedDirectory { record })?;
                    let sha256 = digest(sha256)?;
                    if !unsaved_files.insert(file) {
                        return Err(InventoryFault::DuplicateFile { record });
                    }
                    Bytes::Unsaved(Unsaved {
                        file: file.to_owned(),
                        sha256,
                    })
                }
            };
            if value
                .get("snapshot")
                .is_some_and(|snapshot| !snapshot.as_str().is_some_and(is_snapshot))
            {
                return Err(InventoryFault::MalformedSnapshot { record });
            }
            sources.push(Source {
                url: url.to_owned(),
                bytes,
            });
        }
        Ok(Self { sources })
    }

    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    pub fn check_preserved(&self, observed: &[ObservedFile]) -> Result<(), PreservationFault> {
        for expected in self.sources.iter().filter_map(Source::preserved) {
            let found = observed
                .iter()
                .find(|file| file.local_file == expected.local_file)
                .ok_or_else(|| PreservationFault::Missing {
                    local_file: expected.local_file.clone(),
                })?;
            if found.sha256 != expected.sha256 {
                return Err(PreservationFault::DigestMismatch {
                    local_file: expected.local_file.clone(),
                    actual: found.sha256.clone(),
                });
            }
        }
        match observed.iter().find(|file| !self.lists(&file.local_file)) {
            Some(file) => Err(PreservationFault::Unlisted {
                local_file: file.local_file.clone(),
            }),
            None => Ok(()),
        }
    }

    pub fn retrievals<'a>(
        &'a self,
        observed: &'a [ObservedFile],
    ) -> impl Iterator<Item = &'a Source> + 'a {
        self.sources.iter().filter(move |source| {
            source.preserved().is_some_and(|expected| {
                !observed.iter().any(|file| {
                    file.local_file == expected.local_file && file.sha256 == expected.sha256
                })
            })
        })
    }

    pub fn check_unsaved(&self, observed: &[ObservedFile]) -> Result<(), UnsavedFault> {
        for expected in self.sources.iter().filter_map(Source::unsaved) {
            let found = observed
                .iter()
                .find(|file| file.local_file == expected.file)
                .ok_or_else(|| UnsavedFault::Absent {
                    file: expected.file.clone(),
                })?;
            if found.sha256 != expected.sha256 {
                return Err(UnsavedFault::DigestMismatch {
                    file: expected.file.clone(),
                    actual: found.sha256.clone(),
                });
            }
        }
        let listed = |file: &str| {
            self.sources
                .iter()
                .filter_map(Source::unsaved)
                .any(|expected| expected.file == file)
        };
        match observed.iter().find(|file| !listed(&file.local_file)) {
            Some(file) => Err(UnsavedFault::Unlisted {
                file: file.local_file.clone(),
            }),
            None => Ok(()),
        }
    }

    pub fn unsaved_retrievals<'a>(
        &'a self,
        observed: &'a [ObservedFile],
    ) -> impl Iterator<Item = &'a Source> + 'a {
        self.sources.iter().filter(move |source| {
            source.unsaved().is_some_and(|expected| {
                !observed
                    .iter()
                    .any(|file| file.local_file == expected.file && file.sha256 == expected.sha256)
            })
        })
    }

    fn lists(&self, local_file: &str) -> bool {
        self.sources
            .iter()
            .filter_map(Source::preserved)
            .any(|expected| expected.local_file == local_file)
    }
}

pub(crate) fn text_field<'a>(record: &'a toml::Value, field: &str) -> Option<&'a str> {
    record
        .get(field)
        .and_then(toml::Value::as_str)
        .filter(|text| !text.is_empty())
}

pub(crate) fn is_sha256(digest: &str) -> bool {
    digest.len() == SHA256_HEX_DIGITS
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(crate) fn is_snapshot(address: &str) -> bool {
    address
        .strip_prefix(SNAPSHOT_PREFIX)
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(timestamp, captured)| {
            timestamp.len() == SNAPSHOT_TIMESTAMP_DIGITS
                && timestamp.bytes().all(|byte| byte.is_ascii_digit())
                && (captured.starts_with("https://") || captured.starts_with("http://"))
        })
}

pub(crate) fn is_descending_path(path: &str) -> bool {
    !path.contains('\\')
        && path
            .split('/')
            .all(|component| !matches!(component, "" | "." | ".."))
}

fn inside_preserved_directory(path: &str) -> bool {
    let mut components = path.split('/');
    components.next() == Some(PRESERVED_DIRECTORY)
        && !path.contains('\\')
        && components.clone().next().is_some()
        && components.all(|component| !matches!(component, "" | "." | ".."))
}

use crate::sources::{
    Inventory, SNAPSHOT_PREFIX, is_descending_path, is_sha256, is_snapshot, text_field,
};
use std::{collections::BTreeSet, fmt};

pub const COPY_FIELDS: [&str; 10] = [
    "url",
    "title",
    "publisher",
    "retrieved",
    "model",
    "revision",
    "license",
    "unverified",
    "private_path",
    "sha256",
];
pub const HOME: &str = "~/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivateCopy {
    url: String,
    private_path: String,
    sha256: String,
    snapshot: Option<String>,
}

impl PrivateCopy {
    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn private_path(&self) -> &str {
        &self.private_path
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn snapshot(&self) -> Option<&str> {
        self.snapshot.as_deref()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum CopyFault {
    Syntax(String),
    MissingRoot,
    RootOutsideHome,
    NoCopies,
    MissingField { record: usize, field: &'static str },
    MalformedDigest { record: usize },
    InsecureAddress { record: usize },
    PathOutsideRoot { record: usize },
    SharedDirectory { record: usize },
    DuplicateAddress { record: usize },
    MalformedSnapshot { record: usize },
}

impl fmt::Display for CopyFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(detail) => write!(
                formatter,
                "private copy manifest is not valid TOML: {detail}"
            ),
            Self::MissingRoot => {
                formatter.write_str("private copy manifest names no [archive] root")
            }
            Self::RootOutsideHome => write!(
                formatter,
                "private copy manifest needs an archive root that starts with {HOME} and descends without traversal"
            ),
            Self::NoCopies => formatter.write_str("private copy manifest lists no [[copy]] record"),
            Self::MissingField { record, field } => {
                write!(formatter, "copy record {record} is missing {field}")
            }
            Self::MalformedDigest { record } => write!(
                formatter,
                "copy record {record} needs a sha256 of 64 lowercase hexadecimal digits"
            ),
            Self::InsecureAddress { record } => {
                write!(formatter, "copy record {record} needs an https address")
            }
            Self::PathOutsideRoot { record } => write!(
                formatter,
                "copy record {record} needs a private_path of one file in its own directory below the archive root"
            ),
            Self::SharedDirectory { record } => write!(
                formatter,
                "copy record {record} shares the directory of an earlier record"
            ),
            Self::DuplicateAddress { record } => {
                write!(formatter, "copy record {record} repeats an earlier address")
            }
            Self::MalformedSnapshot { record } => write!(
                formatter,
                "copy record {record} needs a snapshot of the form {SNAPSHOT_PREFIX}<14 digits>/<address>"
            ),
        }
    }
}

impl std::error::Error for CopyFault {}

#[derive(Debug, PartialEq, Eq)]
pub struct SharedSource {
    pub url: String,
}

impl fmt::Display for SharedSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "the source inventory and the private copy manifest both describe {}",
            self.url
        )
    }
}

impl std::error::Error for SharedSource {}

#[derive(Debug, PartialEq, Eq)]
pub struct PrivateCopies {
    root: String,
    copies: Vec<PrivateCopy>,
}

impl PrivateCopies {
    pub fn parse(text: &str) -> Result<Self, CopyFault> {
        let table = text
            .parse::<toml::Table>()
            .map_err(|error| CopyFault::Syntax(error.to_string()))?;
        let root = table
            .get("archive")
            .and_then(|archive| archive.get("root"))
            .and_then(toml::Value::as_str)
            .ok_or(CopyFault::MissingRoot)?;
        if !root.strip_prefix(HOME).is_some_and(is_descending_path) {
            return Err(CopyFault::RootOutsideHome);
        }
        let records = table
            .get("copy")
            .and_then(toml::Value::as_array)
            .filter(|records| !records.is_empty())
            .ok_or(CopyFault::NoCopies)?;
        let mut directories = BTreeSet::new();
        let mut addresses = BTreeSet::new();
        let mut copies = Vec::with_capacity(records.len());
        for (record, value) in records.iter().enumerate() {
            let field = |field: &'static str| {
                text_field(value, field).ok_or(CopyFault::MissingField { record, field })
            };
            for required in COPY_FIELDS {
                field(required)?;
            }
            let url = field("url")?;
            if !url.starts_with("https://") {
                return Err(CopyFault::InsecureAddress { record });
            }
            let sha256 = field("sha256")?;
            if !is_sha256(sha256) {
                return Err(CopyFault::MalformedDigest { record });
            }
            let private_path = field("private_path")?;
            let directory =
                directory_below(root, private_path).ok_or(CopyFault::PathOutsideRoot { record })?;
            if !directories.insert(directory) {
                return Err(CopyFault::SharedDirectory { record });
            }
            if !addresses.insert(url) {
                return Err(CopyFault::DuplicateAddress { record });
            }
            let snapshot = value
                .get("snapshot")
                .map(|snapshot| {
                    snapshot
                        .as_str()
                        .filter(|address| is_snapshot(address))
                        .map(str::to_owned)
                        .ok_or(CopyFault::MalformedSnapshot { record })
                })
                .transpose()?;
            copies.push(PrivateCopy {
                url: url.to_owned(),
                private_path: private_path.to_owned(),
                sha256: sha256.to_owned(),
                snapshot,
            });
        }
        Ok(Self {
            root: root.to_owned(),
            copies,
        })
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn copies(&self) -> &[PrivateCopy] {
        &self.copies
    }

    pub fn check_apart(&self, inventory: &Inventory) -> Result<(), SharedSource> {
        match self.copies.iter().find(|copy| {
            inventory
                .sources()
                .iter()
                .any(|source| source.url() == copy.url)
        }) {
            Some(copy) => Err(SharedSource {
                url: copy.url.clone(),
            }),
            None => Ok(()),
        }
    }
}

fn directory_below<'a>(root: &str, path: &'a str) -> Option<&'a str> {
    let (directory, file) = path
        .strip_prefix(root)?
        .strip_prefix('/')?
        .split_once('/')?;
    [directory, file]
        .iter()
        .all(|component| {
            !matches!(*component, "" | "." | "..")
                && !component.contains('/')
                && !component.contains('\\')
        })
        .then_some(directory)
}

use crate::assurance::{INVENTORY, Inventory, Suite, commands, inventory, is_commit, selection};
use sha2::{Digest, Sha256};
use std::{fmt, fs, io, path::Path};

pub const RECEIPTS: &str = "verification/receipts";
const RECEIPT_VERSION: i64 = 1;
const FUZZ: &str = "fuzz";
const CORE_LOCKFILE: &str = "Cargo.lock";
const FUZZ_LOCKFILE: &str = "fuzz/Cargo.lock";
const DEPENDENCY_TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];
const IMAGE_PREFIX: &str = "sha256:";
const SHA256_HEX_DIGITS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image(String);

impl Image {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        text.strip_prefix(IMAGE_PREFIX)
            .is_some_and(|digest| {
                digest.len() == SHA256_HEX_DIGITS
                    && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            .then(|| Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail,
}

impl Outcome {
    const ALL: [Self; 2] = [Self::Pass, Self::Fail];

    const fn word(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|outcome| outcome.word() == word)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tools {
    pub nightly: String,
    pub kani: String,
    pub cargo_mutants: String,
    pub cargo_fuzz: String,
}

impl Tools {
    #[must_use]
    pub fn of(inventory: &Inventory) -> Self {
        Self {
            nightly: inventory.nightly.clone(),
            kani: inventory.kani.clone(),
            cargo_mutants: inventory.cargo_mutants.clone(),
            cargo_fuzz: inventory.cargo_fuzz.clone(),
        }
    }

    fn fields(&self) -> [(&'static str, &str); 4] {
        [
            ("nightly", &self.nightly),
            ("kani", &self.kani),
            ("cargo_mutants", &self.cargo_mutants),
            ("cargo_fuzz", &self.cargo_fuzz),
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub suite: Suite,
    pub outcome: Outcome,
    pub image: Image,
    pub inventory_sha256: String,
    pub sources_sha256: String,
    pub containers: usize,
    pub tools: Tools,
    pub commit: Option<String>,
}

impl Receipt {
    #[must_use]
    pub fn text(&self) -> String {
        let name = self.suite.name();
        let quoted = |text: &str| toml::Value::String(text.to_owned()).to_string();
        let tools: String = self
            .tools
            .fields()
            .into_iter()
            .map(|(field, version)| format!("{field} = {}\n", quoted(version)))
            .collect();
        let commit = self
            .commit
            .as_deref()
            .map(|commit| format!("commit = {}\n", quoted(commit)))
            .unwrap_or_default();
        format!(
            "version = {RECEIPT_VERSION}\nsuite = {}\nresult = {}\nimage = {}\ninventory_sha256 = {}\nsources_sha256 = {}\ncontainers = {}\n{commit}\n[tools]\n{tools}",
            quoted(name),
            quoted(self.outcome.word()),
            quoted(self.image.as_str()),
            quoted(&self.inventory_sha256),
            quoted(&self.sources_sha256),
            self.containers,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutFault {
    pub path: String,
    pub reason: String,
}

impl fmt::Display for CheckoutFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.path, self.reason)
    }
}

fn fault(path: &str, reason: impl fmt::Display) -> CheckoutFault {
    CheckoutFault {
        path: path.to_owned(),
        reason: reason.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReceiptFault {
    Missing,
    Checkout(CheckoutFault),
    Syntax(String),
    Version(i64),
    Field(&'static str),
    Suite(Suite),
    Failed,
    Inventory { recorded: String, current: String },
    Sources { recorded: String, current: String },
    Tools,
    Containers { recorded: usize, current: usize },
    Base { recorded: String, current: String },
    Unreachable(String),
    History(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub suite: Suite,
    pub fault: ReceiptFault,
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.suite.name();
        match &self.fault {
            ReceiptFault::Missing => write!(
                formatter,
                "suite {name} has no receipt at {}",
                receipt_path(self.suite)
            )?,
            ReceiptFault::Checkout(fault) => {
                return write!(formatter, "suite {name} can't be checked: {fault}");
            }
            ReceiptFault::Syntax(message) => write!(
                formatter,
                "suite {name} has a receipt that isn't TOML: {message}"
            )?,
            ReceiptFault::Version(version) => write!(
                formatter,
                "suite {name} has a receipt of layout {version}, and the gate reads layout {RECEIPT_VERSION}"
            )?,
            ReceiptFault::Field(field) => write!(
                formatter,
                "suite {name} has a receipt without a valid `{field}`"
            )?,
            ReceiptFault::Suite(other) => write!(
                formatter,
                "suite {name} has the receipt of suite {}",
                other.name()
            )?,
            ReceiptFault::Failed => {
                write!(formatter, "suite {name} has the receipt of a failed run")?;
            }
            ReceiptFault::Inventory { recorded, current } => write!(
                formatter,
                "suite {name} ran over an inventory with the SHA-256 {recorded}, and the inventory now has {current}"
            )?,
            ReceiptFault::Sources { recorded, current } => write!(
                formatter,
                "suite {name} ran over covered files with the digest {recorded}, and their digest is now {current}"
            )?,
            ReceiptFault::Tools => write!(
                formatter,
                "suite {name} has a receipt with other tool versions than the inventory"
            )?,
            ReceiptFault::Containers { recorded, current } => write!(
                formatter,
                "suite {name} ran {recorded} containers, and the inventory gives it {current} commands"
            )?,
            ReceiptFault::Base { recorded, current } => write!(
                formatter,
                "suite {name} covered commit {recorded}, and the inventory names {current} as the base"
            )?,
            ReceiptFault::Unreachable(commit) => write!(
                formatter,
                "suite {name} covered commit {commit}, which the history of the checkout lacks"
            )?,
            ReceiptFault::History(reason) => write!(
                formatter,
                "suite {name} can't be compared with the history: {reason}"
            )?,
        }
        write!(formatter, "; run `mise x -- just {name}`")
    }
}

#[derive(Debug)]
pub enum RunFault<E> {
    Checkout(CheckoutFault),
    Command {
        index: usize,
        error: E,
        unwritten: Option<CheckoutFault>,
    },
    Changed,
    Write(CheckoutFault),
}

impl<E: fmt::Display> fmt::Display for RunFault<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Checkout(fault) => write!(formatter, "the checkout can't be read: {fault}"),
            Self::Command {
                index,
                error,
                unwritten: None,
            } => write!(
                formatter,
                "command {index} failed, and the receipt records the failure: {error}"
            ),
            Self::Command {
                index,
                error,
                unwritten: Some(fault),
            } => write!(
                formatter,
                "command {index} failed: {error}; the write of its failure receipt failed too: {fault}"
            ),
            Self::Changed => formatter.write_str(
                "the inventory or the covered files changed during the run, so the run wrote no receipt",
            ),
            Self::Write(fault) => write!(
                formatter,
                "every command passed, and the write of the receipt failed: {fault}"
            ),
        }
    }
}

#[must_use]
pub fn receipt_path(suite: Suite) -> String {
    format!("{RECEIPTS}/{}.toml", suite.name())
}

pub fn covered(
    root: &Path,
    suite: Suite,
    inventory: &Inventory,
) -> Result<Vec<String>, CheckoutFault> {
    let mut files = Vec::from([String::from("Cargo.toml")]);
    let config = ".cargo/config.toml";
    if root.join(config).is_file() {
        files.push(config.to_owned());
    }
    let mut roots = Vec::new();
    match suite {
        Suite::Proofs => roots.extend(
            inventory
                .core_harnesses
                .iter()
                .map(|name| format!("crates/{}", selection(name).0)),
        ),
        Suite::Mutations | Suite::Campaign => {
            for package in inventory.mutation_packages() {
                let directory = format!("crates/{package}");
                rust_files(root, &format!("{directory}/tests"), &mut files)?;
                roots.push(directory);
            }
        }
        Suite::Miri => {
            for name in &inventory.miri_tests {
                let (package, test) = selection(name);
                roots.push(format!("crates/{package}"));
                let target = format!("crates/{package}/tests/{test}");
                if root.join(&target).join("main.rs").is_file() {
                    rust_files(root, &target, &mut files)?;
                } else {
                    files.push(format!("{target}.rs"));
                }
            }
        }
        Suite::Fuzz => {
            roots.push(FUZZ.to_owned());
            files.extend(
                inventory
                    .fuzz_targets
                    .iter()
                    .map(|target| format!("{FUZZ}/fuzz_targets/{target}.rs")),
            );
        }
    }
    if packages(root, roots, &mut files)? {
        let lockfile = if suite == Suite::Fuzz {
            FUZZ_LOCKFILE
        } else {
            CORE_LOCKFILE
        };
        files.push(lockfile.to_owned());
    }
    embedded(root, &mut files)?;
    files.sort();
    files.dedup();
    Ok(files)
}

#[derive(Default)]
struct Embedded(Vec<Result<String, syn::Error>>);

impl<'ast> syn::visit::Visit<'ast> for Embedded {
    fn visit_macro(&mut self, call: &'ast syn::Macro) {
        if ["include", "include_str", "include_bytes"]
            .iter()
            .any(|name| call.path.is_ident(name))
        {
            self.0
                .push(call.parse_body::<syn::LitStr>().map(|text| text.value()));
        }
    }
}

fn embedded(root: &Path, files: &mut Vec<String>) -> Result<(), CheckoutFault> {
    use syn::visit::Visit;
    let mut index = 0;
    while let Some(file) = files.get(index).cloned() {
        index += 1;
        if !file.ends_with(".rs") {
            continue;
        }
        let text = fs::read_to_string(root.join(&file)).map_err(|error| fault(&file, error))?;
        if !text.contains("include") {
            continue;
        }
        let mut embedded = Embedded::default();
        embedded.visit_file(&syn::parse_file(&text).map_err(|error| fault(&file, error))?);
        let directory = file.rsplit_once('/').map_or("", |(path, _)| path);
        for relative in embedded.0 {
            let relative = relative.map_err(|error| fault(&file, error))?;
            let path = joined(directory, &relative)
                .ok_or_else(|| fault(&file, "embedded file leaves the checkout"))?;
            if !files.contains(&path) {
                files.push(path);
            }
        }
    }
    Ok(())
}

fn packages(
    root: &Path,
    mut pending: Vec<String>,
    files: &mut Vec<String>,
) -> Result<bool, CheckoutFault> {
    let mut seen: Vec<String> = Vec::new();
    let mut registry = false;
    while let Some(package) = pending.pop() {
        if seen.contains(&package) {
            continue;
        }
        let manifest = format!("{package}/Cargo.toml");
        let text =
            fs::read_to_string(root.join(&manifest)).map_err(|error| fault(&manifest, error))?;
        let table: toml::Table =
            toml::from_str(&text).map_err(|error| fault(&manifest, error.message()))?;
        for (name, dependency) in dependencies(&table) {
            match dependency_path(name, dependency).map_err(|reason| fault(&manifest, reason))? {
                Some(relative) => pending.push(joined(&package, relative).ok_or_else(|| {
                    fault(
                        &manifest,
                        format!("dependency `{name}` leaves the checkout"),
                    )
                })?),
                None => registry = true,
            }
        }
        files.push(manifest);
        let script = format!("{package}/build.rs");
        if root.join(&script).is_file() {
            files.push(script);
        }
        rust_files(root, &format!("{package}/src"), files)?;
        seen.push(package);
    }
    Ok(registry)
}

fn dependencies(manifest: &toml::Table) -> Vec<(&str, &toml::Value)> {
    let targets = manifest
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(|targets| targets.values().filter_map(toml::Value::as_table));
    std::iter::once(manifest)
        .chain(targets)
        .flat_map(|table| {
            DEPENDENCY_TABLES
                .iter()
                .filter_map(|name| table.get(*name).and_then(toml::Value::as_table))
        })
        .flat_map(|dependencies| {
            dependencies
                .iter()
                .map(|(name, dependency)| (name.as_str(), dependency))
        })
        .collect()
}

fn dependency_path<'a>(name: &str, dependency: &'a toml::Value) -> Result<Option<&'a str>, String> {
    let Some(fields) = dependency.as_table() else {
        return dependency
            .as_str()
            .map(|_| None)
            .ok_or_else(|| format!("dependency `{name}` is neither a version nor a table"));
    };
    if let Some(path) = fields.get("path") {
        return path
            .as_str()
            .map(Some)
            .ok_or_else(|| format!("the path of dependency `{name}` isn't text"));
    }
    if fields.contains_key("workspace") {
        return Err(format!(
            "dependency `{name}` takes its source from the workspace, which the covered files don't follow"
        ));
    }
    Ok(None)
}

fn joined(directory: &str, relative: &str) -> Option<String> {
    if relative.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = directory.split('/').collect();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn rust_files(root: &Path, directory: &str, files: &mut Vec<String>) -> Result<(), CheckoutFault> {
    let entries = match fs::read_dir(root.join(directory)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(fault(directory, error)),
    };
    for entry in entries {
        let entry = entry.map_err(|error| fault(directory, error))?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| fault(directory, "a file name isn't UTF-8"))?;
        let path = format!("{directory}/{name}");
        let kind = entry.file_type().map_err(|error| fault(&path, error))?;
        if kind.is_dir() {
            rust_files(root, &path, files)?;
        } else if !kind.is_file() {
            return Err(fault(
                &path,
                "a covered directory holds files and directories alone",
            ));
        } else if Path::new(name)
            .extension()
            .is_some_and(|extension| extension == "rs")
        {
            files.push(path);
        }
    }
    Ok(())
}

pub fn digest(root: &Path, paths: &[String]) -> Result<String, CheckoutFault> {
    let mut sorted: Vec<&String> = paths.iter().collect();
    sorted.sort();
    sorted.dedup();
    let mut hasher = Sha256::new();
    for path in sorted {
        let bytes = fs::read(root.join(path)).map_err(|error| fault(path, error))?;
        hasher.update(length(path.len()));
        hasher.update(path.as_bytes());
        hasher.update(length(bytes.len()));
        hasher.update(&bytes);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn length(count: usize) -> [u8; 8] {
    (count as u64).to_le_bytes()
}

fn is_sha256(text: &str) -> bool {
    text.len() == SHA256_HEX_DIGITS
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn parse(text: &str) -> Result<Receipt, ReceiptFault> {
    let table: toml::Table =
        toml::from_str(text).map_err(|error| ReceiptFault::Syntax(error.message().to_owned()))?;
    let version = table
        .get("version")
        .and_then(toml::Value::as_integer)
        .ok_or(ReceiptFault::Field("version"))?;
    if version != RECEIPT_VERSION {
        return Err(ReceiptFault::Version(version));
    }
    let text_of = |field: &'static str| {
        table
            .get(field)
            .and_then(toml::Value::as_str)
            .ok_or(ReceiptFault::Field(field))
    };
    let digest_of = |field: &'static str| {
        text_of(field).and_then(|digest| {
            is_sha256(digest)
                .then(|| digest.to_owned())
                .ok_or(ReceiptFault::Field(field))
        })
    };
    let suite =
        text_of("suite").and_then(|name| Suite::parse(name).ok_or(ReceiptFault::Field("suite")))?;
    let outcome = text_of("result")
        .and_then(|word| Outcome::parse(word).ok_or(ReceiptFault::Field("result")))?;
    let image = text_of("image")
        .and_then(|identity| Image::parse(identity).ok_or(ReceiptFault::Field("image")))?;
    let inventory_sha256 = digest_of("inventory_sha256")?;
    let sources_sha256 = digest_of("sources_sha256")?;
    let containers = table
        .get("containers")
        .and_then(toml::Value::as_integer)
        .and_then(|count| usize::try_from(count).ok())
        .filter(|count| *count > 0)
        .ok_or(ReceiptFault::Field("containers"))?;
    let tools = table.get("tools").and_then(toml::Value::as_table);
    let tool = |name: &str, field: &'static str| {
        tools
            .and_then(|tools| tools.get(name))
            .and_then(toml::Value::as_str)
            .filter(|version| !version.is_empty())
            .map(str::to_owned)
            .ok_or(ReceiptFault::Field(field))
    };
    let commit = match (suite, table.get("commit")) {
        (Suite::Campaign, Some(commit)) => Some(
            commit
                .as_str()
                .filter(|commit| is_commit(commit))
                .map(str::to_owned)
                .ok_or(ReceiptFault::Field("commit"))?,
        ),
        (Suite::Campaign, None) | (_, Some(_)) => return Err(ReceiptFault::Field("commit")),
        (_, None) => None,
    };
    Ok(Receipt {
        suite,
        outcome,
        image,
        inventory_sha256,
        sources_sha256,
        containers,
        tools: Tools {
            nightly: tool("nightly", "tools.nightly")?,
            kani: tool("kani", "tools.kani")?,
            cargo_mutants: tool("cargo_mutants", "tools.cargo_mutants")?,
            cargo_fuzz: tool("cargo_fuzz", "tools.cargo_fuzz")?,
        },
        commit,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Inputs {
    inventory: Inventory,
    inventory_sha256: String,
    sources_sha256: String,
}

fn inputs(root: &Path, suite: Suite) -> Result<Inputs, CheckoutFault> {
    let bytes = fs::read(root.join(INVENTORY)).map_err(|error| fault(INVENTORY, error))?;
    let text = std::str::from_utf8(&bytes).map_err(|error| fault(INVENTORY, error))?;
    let inventory = inventory(text).map_err(|error| fault(INVENTORY, format!("{error:?}")))?;
    let sources_sha256 = digest(root, &covered(root, suite, &inventory)?)?;
    Ok(Inputs {
        inventory_sha256: format!("{:x}", Sha256::digest(&bytes)),
        inventory,
        sources_sha256,
    })
}

pub fn check(root: &Path, suite: Suite) -> Result<Receipt, Refusal> {
    let refuse = |fault| Refusal { suite, fault };
    let receipt = passed_receipt(root, suite)?;
    let present = inputs(root, suite).map_err(|fault| refuse(ReceiptFault::Checkout(fault)))?;
    if receipt.inventory_sha256 != present.inventory_sha256 {
        return Err(refuse(ReceiptFault::Inventory {
            recorded: receipt.inventory_sha256,
            current: present.inventory_sha256,
        }));
    }
    if receipt.sources_sha256 != present.sources_sha256 {
        return Err(refuse(ReceiptFault::Sources {
            recorded: receipt.sources_sha256,
            current: present.sources_sha256,
        }));
    }
    if receipt.tools != Tools::of(&present.inventory) {
        return Err(refuse(ReceiptFault::Tools));
    }
    let count = commands(suite, &present.inventory).len();
    if receipt.containers != count {
        return Err(refuse(ReceiptFault::Containers {
            recorded: receipt.containers,
            current: count,
        }));
    }
    Ok(receipt)
}

pub trait History {
    fn contains(&self, commit: &str) -> Result<bool, String>;

    fn inventory_at(&self, commit: &str) -> Result<Vec<u8>, String>;
}

pub fn check_campaign(root: &Path, history: &impl History) -> Result<Receipt, Refusal> {
    let refuse = |fault| Refusal {
        suite: Suite::Campaign,
        fault,
    };
    let receipt = passed_receipt(root, Suite::Campaign)?;
    let present = inputs(root, Suite::Campaign)
        .map_err(|fault| refuse(ReceiptFault::Checkout(fault)))?
        .inventory;
    let commit = receipt
        .commit
        .clone()
        .ok_or_else(|| refuse(ReceiptFault::Field("commit")))?;
    if commit != present.mutation_base {
        return Err(refuse(ReceiptFault::Base {
            recorded: commit,
            current: present.mutation_base,
        }));
    }
    if !history
        .contains(&commit)
        .map_err(|reason| refuse(ReceiptFault::History(reason)))?
    {
        return Err(refuse(ReceiptFault::Unreachable(commit)));
    }
    let then = history
        .inventory_at(&commit)
        .map_err(|reason| refuse(ReceiptFault::History(reason)))?;
    let then = format!("{:x}", Sha256::digest(&then));
    if receipt.inventory_sha256 != then {
        return Err(refuse(ReceiptFault::Inventory {
            recorded: receipt.inventory_sha256,
            current: then,
        }));
    }
    if receipt.tools != Tools::of(&present) {
        return Err(refuse(ReceiptFault::Tools));
    }
    Ok(receipt)
}

fn passed_receipt(root: &Path, suite: Suite) -> Result<Receipt, Refusal> {
    let refuse = |fault| Refusal { suite, fault };
    let path = receipt_path(suite);
    let text = match fs::read_to_string(root.join(&path)) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(refuse(ReceiptFault::Missing));
        }
        Err(error) => return Err(refuse(ReceiptFault::Checkout(fault(&path, error)))),
    };
    let receipt = parse(&text).map_err(refuse)?;
    if receipt.suite != suite {
        return Err(refuse(ReceiptFault::Suite(receipt.suite)));
    }
    match receipt.outcome {
        Outcome::Pass => Ok(receipt),
        Outcome::Fail => Err(refuse(ReceiptFault::Failed)),
    }
}

pub fn run<E>(
    root: &Path,
    suite: Suite,
    image: &Image,
    commit: Option<String>,
    mut command: impl FnMut(usize, &str) -> Result<(), E>,
) -> Result<Receipt, RunFault<E>> {
    let before = inputs(root, suite).map_err(RunFault::Checkout)?;
    let count = commands(suite, &before.inventory).len();
    let receipt = |outcome, containers| Receipt {
        suite,
        outcome,
        image: image.clone(),
        inventory_sha256: before.inventory_sha256.clone(),
        sources_sha256: before.sources_sha256.clone(),
        containers,
        tools: Tools::of(&before.inventory),
        commit: commit.clone(),
    };
    for index in 0..count {
        if let Err(error) = command(index, &before.sources_sha256) {
            let unwritten = write(root, &receipt(Outcome::Fail, index + 1)).err();
            return Err(RunFault::Command {
                index,
                error,
                unwritten,
            });
        }
    }
    if inputs(root, suite).map_err(RunFault::Checkout)? != before {
        return Err(RunFault::Changed);
    }
    let passed = receipt(Outcome::Pass, count);
    write(root, &passed).map_err(RunFault::Write)?;
    Ok(passed)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewFault {
    Checkout(CheckoutFault),
    Covered { host: String, container: String },
}

impl fmt::Display for ViewFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Checkout(fault) => write!(formatter, "{fault}"),
            Self::Covered { host, container } => write!(
                formatter,
                "the container reads covered files with digest {container}, and the host hashed {host}"
            ),
        }
    }
}

pub fn compare(root: &Path, suite: Suite, host: &str) -> Result<(), ViewFault> {
    let container = inputs(root, suite)
        .map_err(ViewFault::Checkout)?
        .sources_sha256;
    if container == host {
        Ok(())
    } else {
        Err(ViewFault::Covered {
            host: host.to_owned(),
            container,
        })
    }
}

fn write(root: &Path, receipt: &Receipt) -> Result<(), CheckoutFault> {
    fs::create_dir_all(root.join(RECEIPTS)).map_err(|error| fault(RECEIPTS, error))?;
    let path = receipt_path(receipt.suite);
    fs::write(root.join(&path), receipt.text()).map_err(|error| fault(&path, error))
}

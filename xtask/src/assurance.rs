pub const INVENTORY: &str = "verification/inventory.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suite {
    Proofs,
    Mutations,
    Fuzz,
    Miri,
    Campaign,
}

impl Suite {
    pub const ALL: [Self; 4] = [Self::Proofs, Self::Mutations, Self::Fuzz, Self::Miri];
    pub const RUNNABLE: [Self; 5] = [
        Self::Proofs,
        Self::Mutations,
        Self::Fuzz,
        Self::Miri,
        Self::Campaign,
    ];

    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::RUNNABLE
            .into_iter()
            .find(|suite| suite.name() == name)
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Proofs => "proofs",
            Self::Mutations => "mutations",
            Self::Fuzz => "fuzz",
            Self::Miri => "miri",
            Self::Campaign => "campaign",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    pub nightly: String,
    pub kani: String,
    pub cargo_mutants: String,
    pub cargo_fuzz: String,
    pub fuzz_runs: u32,
    pub fuzz_seed: u32,
    pub core_harnesses: Vec<String>,
    pub mutation_files: Vec<String>,
    pub transition_files: Vec<String>,
    pub mutation_shards: u32,
    pub mutation_batches: std::collections::BTreeMap<String, u32>,
    pub mutation_base: String,
    pub fuzz_targets: Vec<String>,
    pub miri_tests: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryFault {
    Syntax(String),
    Version(i64),
    Missing(&'static str),
    Empty(&'static str),
    Value(&'static str),
    Unknown { kind: &'static str, name: String },
    Unlisted { kind: &'static str, name: String },
}

pub fn inventory(text: &str) -> Result<Inventory, InventoryFault> {
    let table: toml::Table =
        toml::from_str(text).map_err(|error| InventoryFault::Syntax(error.message().to_owned()))?;
    let version = table
        .get("version")
        .ok_or(InventoryFault::Missing("version"))?
        .as_integer()
        .ok_or(InventoryFault::Value("version"))?;
    if version != INVENTORY_VERSION {
        return Err(InventoryFault::Version(version));
    }
    let text_of = |field: &'static str| {
        table
            .get(field)
            .ok_or(InventoryFault::Missing(field))?
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
            .ok_or(InventoryFault::Value(field))
    };
    let count_of = |field: &'static str| {
        table
            .get(field)
            .ok_or(InventoryFault::Missing(field))?
            .as_integer()
            .and_then(|count| u32::try_from(count).ok())
            .ok_or(InventoryFault::Value(field))
    };
    let list_of = |field: &'static str| {
        let names = table
            .get(field)
            .ok_or(InventoryFault::Missing(field))?
            .as_array()
            .ok_or(InventoryFault::Value(field))?
            .iter()
            .map(|name| {
                name.as_str()
                    .map(str::to_owned)
                    .ok_or(InventoryFault::Value(field))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if names.is_empty() {
            return Err(InventoryFault::Empty(field));
        }
        Ok(names)
    };
    let list = Inventory {
        nightly: text_of("nightly")?,
        kani: text_of("kani")?,
        cargo_mutants: text_of("cargo_mutants")?,
        cargo_fuzz: text_of("cargo_fuzz")?,
        fuzz_runs: count_of("fuzz_runs")?,
        fuzz_seed: count_of("fuzz_seed")?,
        core_harnesses: list_of("core_harnesses")?,
        mutation_files: list_of("mutation_files")?,
        transition_files: if table.contains_key("transition_files") {
            list_of("transition_files")?
        } else {
            Vec::new()
        },
        mutation_batches: match table.get("mutation_batches") {
            None => std::collections::BTreeMap::new(),
            Some(value) => value
                .as_table()
                .ok_or(InventoryFault::Value("mutation_batches"))?
                .iter()
                .map(|(name, value)| {
                    let count = value
                        .as_integer()
                        .and_then(|n| u32::try_from(n).ok())
                        .filter(|n| *n > 0)
                        .ok_or(InventoryFault::Value("mutation_batches"))?;
                    Ok((name.clone(), count))
                })
                .collect::<Result<_, InventoryFault>>()?,
        },
        mutation_shards: count_of("mutation_shards").and_then(|shards| {
            (shards > 0)
                .then_some(shards)
                .ok_or(InventoryFault::Value("mutation_shards"))
        })?,
        mutation_base: text_of("mutation_base").and_then(|commit| {
            is_commit(&commit)
                .then_some(commit)
                .ok_or(InventoryFault::Value("mutation_base"))
        })?,
        fuzz_targets: list_of("fuzz_targets")?,
        miri_tests: list_of("miri_tests")?,
    };
    if !list
        .transition_files
        .iter()
        .all(|name| list.mutation_files.contains(name))
    {
        return Err(InventoryFault::Value("transition_files"));
    }
    let packages = list.mutation_packages();
    if !(packages.iter().copied().eq([CORE]) && !table.contains_key("mutation_batches"))
        && (packages.is_empty()
            || !packages
                .iter()
                .copied()
                .eq(list.mutation_batches.keys().map(String::as_str)))
    {
        return Err(InventoryFault::Value("mutation_batches"));
    }
    Ok(list)
}

const COMMIT_HEX_DIGITS: usize = 40;

#[must_use]
pub fn is_commit(text: &str) -> bool {
    text.len() == COMMIT_HEX_DIGITS
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[must_use]
pub fn build_arguments(inventory: &Inventory) -> Vec<String> {
    [
        ("NIGHTLY", &inventory.nightly),
        ("KANI_VERSION", &inventory.kani),
        ("CARGO_MUTANTS_VERSION", &inventory.cargo_mutants),
        ("CARGO_FUZZ_VERSION", &inventory.cargo_fuzz),
    ]
    .into_iter()
    .flat_map(|(name, value)| ["--build-arg".to_owned(), format!("{name}={value}")])
    .collect()
}

const INVENTORY_VERSION: i64 = 1;
const CORE: &str = "device-core";
const PROOF_MODULE: &str = "proofs";
const CORPUS_ROOT: &str = "/tmp/p4knob-corpus";
const MUTANTS_ROOT: &str = "target/mutants";
const MUTANT_TEST_SECONDS: &str = "60";

pub const MUTATION_DIFF: &str = "target/mutants/base.diff";

pub(crate) fn selection(name: &str) -> (&str, &str) {
    name.split_once("::").unwrap_or((CORE, name))
}

impl Inventory {
    pub(crate) fn mutation_packages(&self) -> std::collections::BTreeSet<&str> {
        self.mutation_files
            .iter()
            .filter_map(|file| {
                file.strip_prefix("crates/")?
                    .split_once("/src/")
                    .map(|(package, _)| package)
            })
            .collect()
    }
}

fn command(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

fn mutants(
    inventory: &Inventory,
    package: Option<&str>,
    selection: &[&str],
    output: &str,
) -> Vec<String> {
    let mut words = command(&["cargo", "mutants"]);
    for name in inventory.mutation_packages() {
        if package.is_none_or(|held| held == name) {
            words.extend(command(&["--package", name]));
        }
    }
    words.extend(command(&["--no-shuffle", "--gitignore", "true"]));
    if package.map_or_else(
        || inventory.mutation_packages().contains("device-runtime"),
        |name| name == "device-runtime",
    ) {
        words.extend(command(&["--profile", "mutation"]));
    }
    words.extend(command(selection));
    words.extend(command(&[
        "--minimum-test-timeout",
        MUTANT_TEST_SECONDS,
        "--output",
        output,
    ]));
    for file in &inventory.mutation_files {
        if package.is_none_or(|name| file.starts_with(&format!("crates/{name}/src/"))) {
            words.extend(["--file".to_owned(), file.clone()]);
        }
    }
    words
}

#[must_use]
pub const fn output_directories(suite: Suite) -> &'static [&'static str] {
    match suite {
        Suite::Mutations | Suite::Campaign => &[MUTANTS_ROOT],
        Suite::Proofs | Suite::Fuzz | Suite::Miri => &[],
    }
}

#[must_use]
pub fn commands(suite: Suite, inventory: &Inventory) -> Vec<Vec<String>> {
    let nightly = format!("+{}", inventory.nightly);
    match suite {
        Suite::Proofs => inventory
            .core_harnesses
            .iter()
            .map(|harness| {
                let (package, harness) = selection(harness);
                let qualified = format!("{PROOF_MODULE}::{harness}");
                command(&[
                    "cargo",
                    "kani",
                    "--package",
                    package,
                    "--harness",
                    &qualified,
                    "--exact",
                ])
            })
            .collect(),
        Suite::Mutations if !inventory.mutation_batches.is_empty() => inventory
            .mutation_batches
            .iter()
            .flat_map(|(package, count)| {
                (0..*count).map(move |n| {
                    let part = format!("{n}/{count}");
                    mutants(
                        inventory,
                        Some(package),
                        &[
                            "--in-diff",
                            MUTATION_DIFF,
                            "--shard",
                            &part,
                            "--sharding",
                            "round-robin",
                        ],
                        &format!("{MUTANTS_ROOT}/diff-{package}-{n}"),
                    )
                })
            })
            .collect(),
        Suite::Mutations => Vec::from([mutants(
            inventory,
            None,
            &["--in-diff", MUTATION_DIFF],
            &format!("{MUTANTS_ROOT}/diff"),
        )]),
        Suite::Campaign => (0..inventory.mutation_shards)
            .map(|shard| {
                let part = format!("{shard}/{}", inventory.mutation_shards);
                mutants(
                    inventory,
                    None,
                    &["--shard", &part, "--sharding", "round-robin"],
                    &format!("{MUTANTS_ROOT}/shard-{shard}"),
                )
            })
            .collect(),
        Suite::Fuzz => inventory
            .fuzz_targets
            .iter()
            .map(|target| {
                let corpus = format!("{CORPUS_ROOT}/{target}");
                let mut words = command(&[
                    "cargo",
                    &nightly,
                    "fuzz",
                    "run",
                    "--fuzz-dir",
                    "fuzz",
                    target,
                    &corpus,
                    "--",
                ]);
                words.push(format!("-runs={}", inventory.fuzz_runs));
                words.push(format!("-seed={}", inventory.fuzz_seed));
                words.push("-create_missing_dirs=1".to_owned());
                words
            })
            .collect(),
        Suite::Miri => inventory
            .miri_tests
            .iter()
            .map(|test| {
                let (package, test) = selection(test);
                command(&[
                    "cargo",
                    &nightly,
                    "miri",
                    "test",
                    "--package",
                    package,
                    "--test",
                    test,
                ])
            })
            .collect(),
    }
}

fn kani(path: &syn::Path, name: &str) -> bool {
    path.segments
        .iter()
        .map(|part| part.ident.to_string())
        .eq(["kani", name])
}

#[derive(Default)]
struct Reachability(bool);

impl<'ast> syn::visit::Visit<'ast> for Reachability {
    fn visit_macro(&mut self, call: &'ast syn::Macro) {
        self.0 |= kani(&call.path, "cover");
    }
}

#[must_use]
pub fn harnesses(text: &str) -> Vec<String> {
    use syn::visit::Visit;
    let mut names = Vec::new();
    let Ok(file) = syn::parse_file(text) else {
        return names;
    };
    for item in file.items {
        let syn::Item::Fn(function) = item else {
            continue;
        };
        if !function.attrs.iter().any(|attr| kani(attr.path(), "proof")) {
            continue;
        }
        let bounded = function.attrs.iter().any(|attr| {
            kani(attr.path(), "unwind")
                && attr
                    .parse_args::<syn::LitInt>()
                    .and_then(|bound| bound.base10_parse::<u32>())
                    .is_ok_and(|n| n > 0)
        });
        let mut coverage = Reachability::default();
        coverage.visit_block(&function.block);
        if !bounded || !coverage.0 {
            return Vec::new();
        }
        names.push(function.sig.ident.to_string());
    }
    names
}

#[derive(Debug, Clone, Copy)]
pub struct Sources<'a> {
    pub harnesses: &'a [&'a str],
    pub targets: &'a [&'a str],
    pub files: &'a [&'a str],
    pub tests: &'a [&'a str],
}

impl Sources<'_> {
    pub fn check(&self, inventory: &Inventory) -> Result<(), InventoryFault> {
        let missing = |kind: &'static str, listed: &[String], present: &[&str]| {
            listed
                .iter()
                .find(|name| !present.contains(&name.as_str()))
                .map_or(Ok(()), |name| {
                    Err(InventoryFault::Unknown {
                        kind,
                        name: name.clone(),
                    })
                })
        };
        let unlisted = |kind: &'static str, listed: &[String], present: &[&str]| {
            present
                .iter()
                .find(|name| !listed.iter().any(|listed| listed == *name))
                .map_or(Ok(()), |name| {
                    Err(InventoryFault::Unlisted {
                        kind,
                        name: (*name).to_owned(),
                    })
                })
        };
        missing("harness", &inventory.core_harnesses, self.harnesses)?;
        unlisted("harness", &inventory.core_harnesses, self.harnesses)?;
        missing("fuzz target", &inventory.fuzz_targets, self.targets)?;
        unlisted("fuzz target", &inventory.fuzz_targets, self.targets)?;
        missing("mutation file", &inventory.mutation_files, self.files)?;
        unlisted("mutation file", &inventory.mutation_files, self.files)?;
        missing("core test", &inventory.miri_tests, self.tests)
    }
}

#[must_use]
pub fn proved(report: &str) -> bool {
    let mut verdicts = report
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix("VERIFICATION:- "));
    let mut covers = report.lines().map(str::trim).filter_map(|line| {
        line.strip_prefix("** ")?
            .strip_suffix(" cover properties satisfied")
    });
    let Some((met, total)) = covers.next().and_then(|line| line.split_once(" of ")) else {
        return false;
    };
    met == total
        && met.parse::<u32>().is_ok_and(|n| n > 0)
        && covers.next().is_none()
        && verdicts.next() == Some("SUCCESSFUL")
        && verdicts.next().is_none()
}

impl Inventory {
    #[must_use]
    pub fn mutation_scope(&self) -> (Vec<&str>, Vec<&str>) {
        self.mutation_files
            .iter()
            .map(String::as_str)
            .partition(|file| self.transition_files.iter().any(|name| name == file))
    }
}

#[must_use]
pub fn whole_diff(file: &str, source: &str) -> String {
    let mut diff = format!(
        "--- /dev/null\n+++ b/{file}\n@@ -0,0 +1,{} @@\n",
        source.lines().count()
    );
    for line in source.lines() {
        diff.push('+');
        diff.push_str(line);
        diff.push('\n');
    }
    diff
}

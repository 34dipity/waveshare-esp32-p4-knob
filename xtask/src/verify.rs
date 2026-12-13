use crate::{TaskError, at, run};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use xtask::{
    assurance::{
        self, INVENTORY, Inventory, MUTATION_DIFF, Sources, Suite, build_arguments, commands,
        harnesses, is_commit,
    },
    receipts::{self, History, Image},
};

const DOCKERFILE: &str = "verification/Dockerfile";
const IMAGE_IDENTITY: &str = "target/verification-image.id";
const PACKAGES: [&str; 5] = [
    "device-core",
    "device-runtime",
    "device-sockets",
    "host-link",
    "p4knob-bsp",
];
const FUZZ_TARGETS: &str = "fuzz/fuzz_targets";
const COVERED_DIGEST: &str = "P4KNOB_COVERED_SHA256";
const MEMORY: &str = "2048m";
const PROCESSORS: &str = "2";
const PROCESSES: &str = "256";
const RUN_SECONDS: &str = "7200";

fn inventory() -> Result<Inventory, TaskError> {
    let text = fs::read_to_string(INVENTORY).map_err(|error| at(Path::new(INVENTORY), error))?;
    assurance::inventory(&text).map_err(|fault| TaskError(format!("{INVENTORY}: {fault:?}")))
}

fn stems(directory: &str) -> Result<Vec<String>, TaskError> {
    let path = Path::new(directory);
    let mut names = Vec::new();
    for entry in fs::read_dir(path).map_err(|error| at(path, error))? {
        let entry = entry.map_err(|error| at(path, error))?.path();
        if entry.extension().is_some_and(|extension| extension == "rs")
            && let Some(stem) = entry.file_stem().and_then(|stem| stem.to_str())
        {
            names.push(stem.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

fn names(names: &[String]) -> Vec<&str> {
    names.iter().map(String::as_str).collect()
}

fn rust_files(directory: &Path) -> Result<Vec<String>, TaskError> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).map_err(|error| at(directory, error))? {
        let path = entry.map_err(|error| at(directory, error))?.path();
        if path.is_dir() {
            files.extend(rust_files(&path)?);
        } else if path.extension().is_some_and(|extension| extension == "rs")
            && let Some(name) = path.to_str()
        {
            files.push(name.to_owned());
        }
    }
    files.sort();
    Ok(files)
}

pub fn check() -> Result<(), TaskError> {
    let inventory = inventory()?;
    let targets = stems(FUZZ_TARGETS)?;
    let mut proofs = Vec::new();
    let mut files = Vec::new();
    let mut tests = Vec::new();
    for package in PACKAGES {
        let qualify = |name: String| {
            if package == "device-core" {
                name
            } else {
                format!("{package}::{name}")
            }
        };
        let directory = format!("crates/{package}");
        let sources = Path::new(&directory).join("src");
        let module = sources.join("proofs.rs");
        if module.is_file() {
            let code = fs::read_to_string(&module).map_err(|error| at(&module, error))?;
            let local = harnesses(&code);
            if local.is_empty() {
                return Err(TaskError(format!(
                    "{} needs proof bounds and cover properties",
                    module.display()
                )));
            }
            proofs.extend(local.into_iter().map(qualify));
        }
        tests.extend(
            stems(&format!("{directory}/tests"))?
                .into_iter()
                .map(qualify),
        );
        files.extend(
            rust_files(&sources)?
                .into_iter()
                .filter(|file| Path::new(file) != module),
        );
    }

    Sources {
        harnesses: &names(&proofs),
        targets: &names(&targets),
        files: &names(&files),
        tests: &names(&tests),
    }
    .check(&inventory)
    .map_err(|fault| TaskError(format!("{INVENTORY}: {fault:?}")))?;
    println!(
        "Assurance inventory names {} proofs, {} fuzz targets, {} mutated files, and {} interpreted tests",
        inventory.core_harnesses.len(),
        inventory.fuzz_targets.len(),
        inventory.mutation_files.len(),
        inventory.miri_tests.len()
    );
    Ok(())
}

pub fn image() -> Result<(), TaskError> {
    let arguments = build_arguments(&inventory()?);
    fs::create_dir_all("target").map_err(|error| at(Path::new("target"), error))?;
    let mut words = Vec::from(["build", "--iidfile", IMAGE_IDENTITY, "--file", DOCKERFILE]);
    words.extend(arguments.iter().map(String::as_str));
    words.push("verification");
    run("docker", &words)?;
    let identity =
        fs::read_to_string(IMAGE_IDENTITY).map_err(|error| at(Path::new(IMAGE_IDENTITY), error))?;
    println!("Verification image: {}", identity.trim());
    Ok(())
}

pub fn bounded(suite: Suite) -> Result<(), TaskError> {
    check()?;
    let image = image_identity()?;
    for directory in assurance::output_directories(suite) {
        fs::create_dir_all(directory).map_err(|error| at(Path::new(directory), error))?;
    }
    let commit = match suite {
        Suite::Mutations => {
            write_mutation_diff(&inventory()?)?;
            None
        }
        Suite::Campaign => Some(campaign_commit()?),
        Suite::Proofs | Suite::Fuzz | Suite::Miri => None,
    };
    let receipt = receipts::run(Path::new("."), suite, &image, commit, |index, sources| {
        contained(suite, index, image.as_str(), sources)
    })
    .map_err(|fault| TaskError(format!("suite {}: {fault}", suite.name())))?;
    println!(
        "Suite {} passed in {} containers of {}, and {} records the pass",
        suite.name(),
        receipt.containers,
        image.as_str(),
        receipts::receipt_path(suite)
    );
    Ok(())
}

pub fn check_assurance() -> Result<(), TaskError> {
    let mut refusals = Vec::new();
    for suite in Suite::ALL {
        match receipts::check(Path::new("."), suite) {
            Ok(receipt) => println!(
                "Suite {} passed in {} containers of {} over the present inventory and covered files",
                suite.name(),
                receipt.containers,
                receipt.image.as_str()
            ),
            Err(refusal) => refusals.push(refusal.to_string()),
        }
    }
    match receipts::check_campaign(Path::new("."), &Git) {
        Ok(receipt) => println!(
            "Suite campaign passed in {} containers of {} at the base commit {}",
            receipt.containers,
            receipt.image.as_str(),
            receipt.commit.as_deref().unwrap_or_default()
        ),
        Err(refusal) => refusals.push(refusal.to_string()),
    }
    if refusals.is_empty() {
        Ok(())
    } else {
        Err(TaskError(refusals.join("\n")))
    }
}

fn git(arguments: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        .args(arguments)
        .output()
        .map_err(|error| format!("git: {error}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "git {}: {}",
            arguments.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn git_text(arguments: &[&str]) -> Result<String, TaskError> {
    let bytes = git(arguments).map_err(TaskError)?;
    String::from_utf8(bytes).map_err(|error| TaskError(format!("git {}: {error}", arguments[0])))
}

fn write_mutation_diff(inventory: &Inventory) -> Result<(), TaskError> {
    let mut command = Vec::from(["ls-files", "--others", "--exclude-standard", "--"]);
    command.extend(inventory.mutation_files.iter().map(String::as_str));
    let untracked = git_text(&command)?;
    if !untracked.trim().is_empty() {
        return Err(TaskError(format!(
            "add untracked mutation sources before checking changes:\n{}",
            untracked.trim_end()
        )));
    }
    let (whole, delta) = inventory.mutation_scope();
    let mut diff = String::new();
    if !delta.is_empty() {
        let mut words = Vec::from([
            "diff",
            "--no-color",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            &inventory.mutation_base,
            "--",
        ]);
        words.extend(delta);
        diff = git_text(&words)?;
    }
    for file in whole {
        let source = fs::read_to_string(file).map_err(|error| at(Path::new(file), error))?;
        diff.push_str(&assurance::whole_diff(file, &source));
    }
    fs::write(MUTATION_DIFF, diff).map_err(|error| at(Path::new(MUTATION_DIFF), error))
}

fn campaign_commit() -> Result<String, TaskError> {
    let files = receipts::covered(Path::new("."), Suite::Campaign, &inventory()?)
        .map_err(|error| TaskError(error.to_string()))?;
    let mut words = Vec::from([
        "status",
        "--porcelain",
        "--untracked-files=all",
        "--",
        INVENTORY,
    ]);
    words.extend(files.iter().map(String::as_str));
    let changed = git_text(&words)?;
    if !changed.trim().is_empty() {
        return Err(TaskError(format!(
            "a campaign covers a committed tree, and these paths differ from HEAD:\n{}",
            changed.trim_end()
        )));
    }
    let head = git_text(&["rev-parse", "HEAD"])?;
    let head = head.trim();
    is_commit(head)
        .then(|| head.to_owned())
        .ok_or_else(|| TaskError(format!("HEAD names no full commit: {head}")))
}

struct Git;

impl History for Git {
    fn contains(&self, commit: &str) -> Result<bool, String> {
        let status = Command::new("git")
            .args(["merge-base", "--is-ancestor", commit, "HEAD"])
            .output()
            .map_err(|error| format!("git: {error}"))?;
        match status.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(format!(
                "git merge-base: {}",
                String::from_utf8_lossy(&status.stderr).trim()
            )),
        }
    }

    fn inventory_at(&self, commit: &str) -> Result<Vec<u8>, String> {
        git(&["show", &format!("{commit}:{INVENTORY}")])
    }
}

fn image_identity() -> Result<Image, TaskError> {
    let identity = fs::read_to_string(IMAGE_IDENTITY).map_err(|_| {
        TaskError("no verification image; run `mise x -- just verification-image`".to_owned())
    })?;
    let image = identity.trim();
    Image::parse(image).ok_or_else(|| {
        TaskError(format!(
            "{IMAGE_IDENTITY} names no immutable image: {image}"
        ))
    })
}

fn contained(suite: Suite, index: usize, image: &str, sources: &str) -> Result<(), TaskError> {
    let index = index.to_string();
    let expected = format!("{COVERED_DIGEST}={sources}");
    let inner = [
        "env",
        "CARGO_TARGET_DIR=/tmp/p4knob-verification",
        if matches!(suite, Suite::Campaign | Suite::Mutations) {
            "CARGO_INCREMENTAL=1"
        } else {
            "CARGO_INCREMENTAL=0"
        },
        "CARGO_PROFILE_DEV_DEBUG=0",
        "CARGO_PROFILE_TEST_DEBUG=0",
        &expected,
        "cargo",
        "run",
        "--locked",
        "-p",
        "xtask",
        "--",
        "verify-container",
        suite.name(),
        &index,
    ];
    let policy = env::var_os("HOME")
        .map(PathBuf::from)
        .is_some_and(|home| home.join(".config/dotfiles/bounded-tools.toml").is_file());
    if policy {
        let mut words = Vec::from(["bounded", "run", "--image", image, "--project", ".", "--"]);
        words.extend(inner);
        return run("dotfiles", &words);
    }
    let project = env::current_dir().map_err(|error| TaskError(format!("project: {error}")))?;
    let mount = format!("type=bind,source={},target=/work", project.display());
    let mut words = Vec::from([
        "run",
        "--rm",
        "--init",
        "--memory",
        MEMORY,
        "--memory-swap",
        MEMORY,
        "--cpus",
        PROCESSORS,
        "--pids-limit",
        PROCESSES,
        "--mount",
        &mount,
        "--workdir",
        "/work",
        image,
        "timeout",
        RUN_SECONDS,
    ]);
    words.extend(inner);
    run("docker", &words)
}

pub fn inside(suite: Suite, index: usize) -> Result<(), TaskError> {
    match env::var(COVERED_DIGEST) {
        Ok(host) => {
            receipts::compare(Path::new("."), suite, &host)
                .map_err(|fault| TaskError(format!("suite {}: {fault}", suite.name())))?;
            println!("The container reads the covered files that the host hashed");
        }
        Err(_) => {
            println!("The container compares no covered files, because the host named no digest")
        }
    }
    let inventory = inventory()?;
    let all = commands(suite, &inventory);
    let command = all.get(index).ok_or_else(|| {
        TaskError(format!(
            "suite {} has {} commands and no command {index}",
            suite.name(),
            all.len()
        ))
    })?;
    let Some((program, arguments)) = command.split_first() else {
        return Err(TaskError(format!(
            "command {index} of suite {} is empty",
            suite.name()
        )));
    };
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    if suite == Suite::Proofs {
        let result = Command::new(program)
            .args(&arguments)
            .output()
            .map_err(|error| TaskError(format!("{program}: {error}")))?;
        let report = String::from_utf8_lossy(&result.stdout);
        if !result.status.success() || !assurance::proved(&report) {
            return Err(TaskError(format!(
                "proof {index} or its cover properties failed: {report}{}",
                String::from_utf8_lossy(&result.stderr)
            )));
        }
        println!(
            "{}\n{}",
            arguments.join(" "),
            report
                .rsplit_once("SUMMARY:")
                .map_or(&*report, |(_, summary)| summary)
        );
        return Ok(());
    }
    run(program, &arguments)
}

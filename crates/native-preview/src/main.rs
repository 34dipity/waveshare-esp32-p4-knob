use device_core::registry::DESK;
use device_preview::{
    plan::{Export, ExportFault, HELP, Plan, PlanFault},
    replay::replay,
    script::{self, ScriptFault, Step},
};
use std::{
    env, fmt, fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
};

mod browser;
mod window;

#[derive(Debug)]
enum Fault {
    Plan(PlanFault),
    File(PathBuf, io::Error),
    Script(PathBuf, ScriptFault),
    Export(ExportFault),
    Run(io::Error),
}

impl fmt::Display for Fault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plan(fault) => fault.fmt(formatter),
            Self::File(path, error) => write!(formatter, "{}: {error}", path.display()),
            Self::Script(path, fault) => write!(formatter, "{}: {fault}", path.display()),
            Self::Export(fault) => fault.fmt(formatter),
            Self::Run(error) => error.fmt(formatter),
        }
    }
}

fn steps(path: &Path) -> Result<Vec<Step>, Fault> {
    let text = fs::read_to_string(path).map_err(|error| Fault::File(path.to_owned(), error))?;
    script::parse(&text).map_err(|fault| Fault::Script(path.to_owned(), fault))
}

fn export(export: &Export) -> Result<(), Fault> {
    let recording = replay(&DESK, &steps(&export.script)?).map_err(Fault::Run)?;
    for (path, bytes) in export.files(&recording).map_err(Fault::Export)? {
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        if let Some(directory) = directory {
            fs::create_dir_all(directory)
                .map_err(|error| Fault::File(directory.to_owned(), error))?;
        }
        fs::write(path, bytes).map_err(|error| Fault::File(path.to_owned(), error))?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

fn run() -> Result<(), Fault> {
    match Plan::parse(env::args_os().skip(1)).map_err(Fault::Plan)? {
        Plan::Help => {
            println!("{HELP}");
            Ok(())
        }
        Plan::Export(plan) => export(&plan),
        Plan::Window {
            script,
            frames,
            serial,
            card,
        } => {
            let steps = script.as_deref().map(steps).transpose()?;
            window::show(
                &steps.unwrap_or_default(),
                frames,
                serial.as_deref(),
                card.as_deref(),
            )
            .map_err(Fault::Run)
        }
        Plan::Browser {
            address,
            script,
            serial,
            card,
        } => {
            let steps = script.as_deref().map(steps).transpose()?;
            browser::serve(
                address,
                &steps.unwrap_or_default(),
                serial.as_deref(),
                card.as_deref(),
            )
            .map_err(Fault::Run)
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(fault) => {
            eprintln!("error: {fault}");
            ExitCode::FAILURE
        }
    }
}

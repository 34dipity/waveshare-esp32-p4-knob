use device_preview::web::Page;
use std::{
    fs, io,
    path::Path,
    process::{self, Command},
};

fn run(command: &mut Command) -> io::Result<()> {
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{command:?} exited with {status}"
        )))
    }
}

pub fn build() -> io::Result<Page> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let target = root.join("target/preview-page");
    run(Command::new(env!("CARGO"))
        .current_dir(&root)
        .args([
            "build",
            "--locked",
            "--release",
            "-p",
            "preview-page",
            "--target",
            "wasm32-unknown-unknown",
            "--target-dir",
        ])
        .arg(&target))?;
    let site = target.join(format!("site-{}", process::id()));
    run(Command::new("wasm-bindgen")
        .args([
            "--target",
            "web",
            "--no-typescript",
            "--out-name",
            "page",
            "--out-dir",
        ])
        .arg(&site)
        .arg(target.join("wasm32-unknown-unknown/release/preview_page.wasm")))?;
    let mut script = fs::read_to_string(site.join("page.js"))?;
    let wasm = fs::read(site.join("page_bg.wasm"))?;
    fs::remove_dir_all(site)?;
    script.push_str("\nawait __wbg_init();\n");
    Ok(Page { script, wasm })
}

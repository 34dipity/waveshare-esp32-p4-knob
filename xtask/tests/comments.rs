use xtask::comments::violation;

#[test]
fn ordinary_comments_and_documentation_are_forbidden() {
    for (name, source) in [
        (
            "crates/device-core/src/lib.rs",
            "/// Describe the function.\nfn f() {}",
        ),
        ("firmware/src/lib.rs", "//! Device module."),
        ("xtask/tests/comments.rs", "let x = 3; // Value."),
        ("renderer.rs", "/* decorative */"),
        ("build.rs", "// SAFETY: unrelated rationale.\nunsafe {}"),
        (
            "firmware/src/ffi/ble.rs",
            "// SAFETY: unrelated rationale.\nfn safe() {}",
        ),
        ("firmware/src/ffi/card.rs", "// SAFETY: \nunsafe {}"),
        ("verification/vendor-trace/harness/card.c", "/* card */"),
        ("firmware/components/bindings.h", "// header"),
        ("firmware/sdkconfig.defaults", "# setting"),
        ("firmware/partitions.csv", "# table"),
        ("justfile", "# build"),
        ("verification/Dockerfile", "# build"),
        ("Cargo.toml", "[dependencies] # libraries"),
        (".github/workflows/check.yml", "name: CI # check"),
        ("page.css", "/* navigation */"),
        ("page.js", "// submit"),
        ("index.html", "<!-- menu -->"),
        ("device.rs", "\n\n    // explanation"),
    ] {
        assert_eq!(
            violation(name, source),
            Some(if name == "device.rs" { 3 } else { 1 }),
            "{name}: {source}"
        );
    }
}

#[test]
fn preserve_required_notices_safety_arguments_and_literal_data() {
    for (name, source) in [
        (
            "firmware/src/ffi/card.rs",
            "// SAFETY: The slot owns the buffer.\nlet result = unsafe { read() };",
        ),
        (
            "firmware/src/ffi/card.rs",
            "// SAFETY: Access follows the controller lock.\nunsafe impl Send for Host {}",
        ),
        ("build.rs", "// SPDX-License-Identifier: Apache-2.0"),
        (
            "verification/vendor-trace/driver.c",
            "/* Copyright 2024 Espressif Systems */",
        ),
        ("vendor/esp-extconn/src/extconn.c", "// upstream"),
        (
            ".agents/skills/waveshare-esp32-p4-knob/references/upstream/file.rs",
            "// upstream",
        ),
        (
            "firmware/sdkconfig.defaults",
            "# CONFIG_BT_DISABLED is not set",
        ),
        ("example.rs", r##"let x = r#"/* literal */ // text"#;"##),
        ("xtask/Cargo.toml", r##"name = "# literal""##),
        ("build.sh", "#!/bin/sh\nprintf '%s' '# literal'"),
        ("test.c", r#"char *url = "https://example.org";"#),
    ] {
        assert_eq!(violation(name, source), None, "{name}: {source}");
    }
}

#[test]
fn project_sources_contain_only_required_comments() -> std::io::Result<()> {
    use std::{fs, io, path::Path, process::Command};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let paths = Command::new("git")
        .args([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ])
        .current_dir(&root)
        .output()?;
    if !paths.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&paths.stderr)));
    }
    let mut checked = 0;
    let mut problems = Vec::new();
    for name in std::str::from_utf8(&paths.stdout)
        .map_err(io::Error::other)?
        .split_terminator('\0')
    {
        if xtask::comments::language(name).is_none() {
            continue;
        }
        let path = root.join(name);
        if !path.exists() {
            continue;
        }
        if let Some(line) = violation(name, &fs::read_to_string(path)?) {
            problems.push(format!("{name}:{line}"));
        }
        checked += 1;
    }
    assert!(checked > 0);
    assert!(
        problems.is_empty(),
        "Optional comment or invalid source in {} files\n{}",
        problems.len(),
        problems.join("\n")
    );
    Ok(())
}

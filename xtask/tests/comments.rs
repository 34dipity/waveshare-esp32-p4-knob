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

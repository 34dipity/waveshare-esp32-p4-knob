use xtask::page_style::{refused_markup, refused_script, refused_sheet};

const VALID: &str = "
/* The page keeps black on white. */
html { color: #000; background: #fff; font-size: 1.125rem; line-height: 1.75; }
button { color: black; background-color: white; border: 2px solid currentColor; min-block-size: 3rem; }
button:focus-visible { outline: 3px solid #000000; outline-offset: 2px; }
button[aria-pressed=\"true\"] { color: #FFF; background: #000; }
svg { fill: none; stroke: currentcolor; opacity: 1; box-shadow: none; }
";

#[test]
fn a_sheet_of_black_and_white_passes() {
    assert_eq!(refused_sheet(VALID), Vec::<String>::new());
}

#[test]
fn each_refused_style_names_its_declaration() {
    for (rule, declaration) in [
        ("p { color: #333; }", "color: #333"),
        ("p { color: gray; }", "color: gray"),
        (
            "p { background: rgb(0 0 0 / 50%); }",
            "background: rgb(0 0 0 / 50%)",
        ),
        (
            "p { background-color: transparent; }",
            "background-color: transparent",
        ),
        (
            "p { background-image: linear-gradient(#000, #fff); }",
            "background-image: linear-gradient(#000, #fff)",
        ),
        (
            "p { box-shadow: 0 0 2px #000; }",
            "box-shadow: 0 0 2px #000",
        ),
        (
            "p { text-shadow: 1px 1px #000; }",
            "text-shadow: 1px 1px #000",
        ),
        ("p { opacity: 0.5; }", "opacity: 0.5"),
        ("p { filter: blur(1px); }", "filter: blur(1px)"),
        (
            "p { backdrop-filter: blur(1px); }",
            "backdrop-filter: blur(1px)",
        ),
        (
            "p { mix-blend-mode: multiply; }",
            "mix-blend-mode: multiply",
        ),
        ("p { border: 1px solid #ccc; }", "border: 1px solid #ccc"),
    ] {
        assert_eq!(refused_sheet(rule), [declaration], "{rule}");
    }
}

#[test]
fn markup_and_script_keep_their_style_in_the_sheet() {
    let valid = "<button><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path fill=\"none\" stroke=\"currentColor\" d=\"M2 2h20\"/></svg>Turn</button>";
    assert_eq!(refused_markup(valid), Vec::<String>::new());
    assert_eq!(
        refused_markup("<p style=\"color: red\">x</p>"),
        ["style=\"color: red\""]
    );
    assert_eq!(
        refused_markup("<path fill=\"#888\" d=\"M0 0\"/>"),
        ["fill=\"#888\""]
    );
    assert_eq!(refused_script("panel.focus();"), Vec::<String>::new());
    assert_eq!(
        refused_script("panel.style.opacity = '0.5';"),
        ["panel.style.opacity = '0.5';"]
    );
}

#[test]
fn browser_code_comes_from_the_rust_module() {
    use xtask::page_style::refused_code;
    let module = r#"<script type="module" src="/page.js"></script>"#;
    assert!(refused_code(module).is_empty());
    assert!(!refused_code("").is_empty());
    for extra in [
        module,
        "<script>alert(1)</script>",
        "<ScRiPt src='/other.js'></sCrIpT>",
        "<p onclick='go()'>",
        "<input\noninput = \"go()\">",
        "<a href='javascript:go()'>",
    ] {
        assert!(
            !refused_code(&format!("{module}{extra}")).is_empty(),
            "{extra}"
        );
    }
}

#[test]
fn simulator_sources_have_no_script_files() -> std::io::Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates");
    let mut directories = ["preview", "native-preview", "preview-page"]
        .map(|name| root.join(name))
        .to_vec();
    while let Some(directory) = directories.pop() {
        for path in std::fs::read_dir(directory)? {
            let path = path?.path();
            if path.is_dir() {
                directories.push(path);
                continue;
            }
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            assert!(
                !matches!(
                    extension.as_str(),
                    "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "wasm"
                ),
                "{}",
                path.display()
            );
        }
    }
    Ok(())
}

#[test]
fn the_adapter_can_move_elements_and_use_the_sheet_colors() {
    for source in [
        r#"element.set_attribute("style", value)"#,
        r#"element.set_attribute("stroke", "green")"#,
        r#"element.set_attribute("fill", color)"#,
        r#"element.set_attribute(attribute, value)"#,
        r#"element.set_attribute("onload", code)"#,
        r#"element.set_inner_html(text)"#,
        r#"element.set_attribute("opacity", "0.7")"#,
        r#"element.style().set_property("background", "blue")"#,
    ] {
        let code = format!("fn change() {{\n{source};\n}}");
        assert!(!refused_script(&code).is_empty(), "{source}");
    }
    let code = r#"fn update() {
        tick.set_attribute("stroke", "currentColor");
        tick.set_attribute("y1", &y.to_string());
        log.set_text_content(Some(line));
    }"#;
    assert!(refused_script(code).is_empty());
}

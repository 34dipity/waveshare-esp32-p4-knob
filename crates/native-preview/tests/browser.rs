use native_preview::page::build;
use std::io;

#[test]
fn the_generated_module_starts_the_browser_adapter() -> io::Result<()> {
    let page = build()?;
    assert!(page.wasm.starts_with(b"\0asm\x01\0\0\0"));
    assert!(page.script.contains("page_bg.wasm"));
    assert!(page.script.contains("async function __wbg_init("));
    assert!(page.script.contains("wasm.__wbindgen_start()"));
    assert!(page.script.trim_end().ends_with("await __wbg_init();"));
    state_requests(&page);
    input_requests(&page);
    pointer_events(&page);
    Ok(())
}

fn state_requests(page: &device_preview::web::Page) {
    for value in [
        "/state?from=",
        "/frame.png?frame=",
        "Connected to the simulator.",
    ] {
        assert!(
            page.wasm
                .windows(value.len())
                .any(|bytes| bytes == value.as_bytes()),
            "the Rust module needs {value}"
        );
    }
    assert!(page.script.contains("fetch("));
    assert!(page.script.contains(".textContent"));
    assert!(page.script.contains("setTimeout("));
}

fn input_requests(page: &device_preview::web::Page) {
    for value in [
        "wheel",
        "keydown",
        "button[data-input]",
        "aria-pressed",
        "X-Knob-Input",
        "/input",
        "POST",
        "currentColor",
    ] {
        assert!(
            page.wasm
                .windows(value.len())
                .any(|bytes| bytes == value.as_bytes()),
            "the Rust module needs {value}"
        );
    }
    assert!(page.script.contains(".addEventListener("));
    assert!(page.script.contains(".preventDefault("));
    assert!(page.script.contains(".createElementNS("));
}

fn pointer_events(page: &device_preview::web::Page) {
    for value in [
        "pointerdown",
        "pointermove",
        "pointerup",
        "pointercancel",
        "lostpointercapture",
        "visibility",
        "lift",
    ] {
        assert!(
            page.wasm
                .windows(value.len())
                .any(|bytes| bytes == value.as_bytes()),
            "the Rust module needs {value}"
        );
    }
    assert!(page.script.contains(".setPointerCapture("));
    assert!(page.script.contains(".clearTimeout("));
    assert!(page.script.contains(".getBoundingClientRect("));
}

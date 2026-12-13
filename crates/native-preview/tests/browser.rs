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
    Ok(())
}

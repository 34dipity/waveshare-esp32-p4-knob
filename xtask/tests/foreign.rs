use xtask::foreign::{Coverage, ForeignFault, check};

const CHIP: &str = "\
#![expect(
    unsafe_code,
    reason = \"the framework reports chip identity through C alone\"
)]
use esp_idf_svc::sys;

pub fn read() -> u32 {
    let mut info = sys::esp_chip_info_t::default();
    // SAFETY: `info` stays valid for the call, which never says unsafe in this comment.
    unsafe { sys::esp_chip_info(&mut info) };
    // SAFETY: the function takes no arguments.
    unsafe { sys::esp_get_free_heap_size() }
}
";

const USB: &str = "\
#![expect(unsafe_code, reason = \"the USB component exposes its port through C alone\")]
use esp_idf_svc::sys::{self, esp};

pub fn start() -> Result<(), sys::EspError> {
    // SAFETY: the component copies nothing and takes no pointer.
    esp!(unsafe {
        sys::knob_usb_start()
    })
}
";

const MODULES: &str = "pub mod chip;\npub mod usb;\n";

const PROGRAM: &str = "\
fn main() {
    // The program holds no unsafe code, as this comment says.
    esp_idf_svc::sys::link_patches();
    let unsafe_code_is_a_word_inside_a_name = 1;
    println!(\"no unsafe here\");
}
";

const RECORD: &str = r#"
[[module]]
path = "firmware/src/ffi/chip.rs"
reason = "The framework reports chip identity and memory through C alone."
functions = ["esp_chip_info", "esp_get_free_heap_size"]

[[module]]
path = "firmware/src/ffi/usb.rs"
reason = "The USB component exposes its device port through C alone."
functions = ["knob_usb_start"]
"#;

fn sources<'a>(changed: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut sources = Vec::from([
        ("firmware/src/ffi/chip.rs", CHIP),
        ("firmware/src/ffi/usb.rs", USB),
        ("firmware/src/ffi/mod.rs", MODULES),
        ("firmware/src/bin/knob.rs", PROGRAM),
    ]);
    for (path, text) in changed {
        match sources.iter_mut().find(|(known, _)| known == path) {
            Some(source) => source.1 = text,
            None => sources.push((path, text)),
        }
    }
    sources
}

fn text(value: &str) -> String {
    value.to_owned()
}

#[test]
fn sources_that_match_their_record_pass() {
    assert_eq!(
        check(&sources(&[]), RECORD),
        Ok(Coverage {
            modules: 2,
            functions: 3
        })
    );
}

#[test]
fn unsafe_outside_the_foreign_directory_fails_with_its_line() {
    let program = format!(
        "{PROGRAM}\nfn peek() -> u8 {{\n    unsafe {{ core::ptr::read(0x10 as *const u8) }}\n}}\n"
    );
    assert_eq!(
        check(&sources(&[("firmware/src/bin/knob.rs", &program)]), RECORD),
        Err(ForeignFault::Outside {
            file: text("firmware/src/bin/knob.rs"),
            line: 9
        })
    );
    let declared = "pub unsafe fn raw() {}\n";
    assert_eq!(
        check(&sources(&[("firmware/src/board.rs", declared)]), RECORD),
        Err(ForeignFault::Outside {
            file: text("firmware/src/board.rs"),
            line: 1
        })
    );
}

#[test]
fn a_foreign_module_without_its_expectation_fails() {
    let bare = USB.replacen(
        "#![expect(unsafe_code, reason = \"the USB component exposes its port through C alone\")]\n",
        "",
        1,
    );
    assert_eq!(
        check(&sources(&[("firmware/src/ffi/usb.rs", &bare)]), RECORD),
        Err(ForeignFault::NoExpectation(text("firmware/src/ffi/usb.rs")))
    );
    let reasonless = USB.replacen(
        "#![expect(unsafe_code, reason = \"the USB component exposes its port through C alone\")]",
        "#![expect(unsafe_code)]",
        1,
    );
    assert_eq!(
        check(
            &sources(&[("firmware/src/ffi/usb.rs", &reasonless)]),
            RECORD
        ),
        Err(ForeignFault::NoExpectation(text("firmware/src/ffi/usb.rs")))
    );
}

#[test]
fn a_foreign_module_without_a_record_fails() {
    let radio = "#![expect(unsafe_code, reason = \"the radio starts through C alone\")]\nfn start() {\n    unsafe { sys::esp_extconn_init() };\n}\n";
    assert_eq!(
        check(&sources(&[("firmware/src/ffi/radio.rs", radio)]), RECORD),
        Err(ForeignFault::UnrecordedModule(text(
            "firmware/src/ffi/radio.rs"
        )))
    );
}

#[test]
fn a_record_of_a_module_without_unsafe_fails() {
    let record = format!(
        "{RECORD}\n[[module]]\npath = \"firmware/src/ffi/mod.rs\"\nreason = \"None.\"\nfunctions = [\"none\"]\n"
    );
    assert_eq!(
        check(&sources(&[]), &record),
        Err(ForeignFault::StaleModule(text("firmware/src/ffi/mod.rs")))
    );
    let record = format!(
        "{RECORD}\n[[module]]\npath = \"firmware/src/ffi/gone.rs\"\nreason = \"Gone.\"\nfunctions = [\"gone\"]\n"
    );
    assert_eq!(
        check(&sources(&[]), &record),
        Err(ForeignFault::StaleModule(text("firmware/src/ffi/gone.rs")))
    );
}

#[test]
fn every_call_has_a_record_and_every_recorded_call_happens() {
    let more = USB.replacen(
        "sys::knob_usb_start()",
        "sys::knob_usb_start(); sys::knob_usb_mounted()",
        1,
    );
    assert_eq!(
        check(&sources(&[("firmware/src/ffi/usb.rs", &more)]), RECORD),
        Err(ForeignFault::UnrecordedCall {
            module: text("firmware/src/ffi/usb.rs"),
            function: text("knob_usb_mounted")
        })
    );
    let record = RECORD.replacen(
        "functions = [\"knob_usb_start\"]",
        "functions = [\"knob_usb_start\", \"knob_usb_stop\"]",
        1,
    );
    assert_eq!(
        check(&sources(&[]), &record),
        Err(ForeignFault::StaleCall {
            module: text("firmware/src/ffi/usb.rs"),
            function: text("knob_usb_stop")
        })
    );
}

#[test]
fn a_record_names_its_path_its_reason_and_its_functions() {
    for (field, faulty) in [
        (
            "reason",
            RECORD.replacen(
                "reason = \"The USB component exposes its device port through C alone.\"\n",
                "",
                1,
            ),
        ),
        (
            "reason",
            RECORD.replacen(
                "reason = \"The USB component exposes its device port through C alone.\"",
                "reason = \"\"",
                1,
            ),
        ),
        (
            "functions",
            RECORD.replacen("functions = [\"knob_usb_start\"]\n", "", 1),
        ),
        (
            "functions",
            RECORD.replacen("functions = [\"knob_usb_start\"]", "functions = []", 1),
        ),
    ] {
        assert_eq!(
            check(&sources(&[]), &faulty),
            Err(ForeignFault::MissingField {
                module: text("firmware/src/ffi/usb.rs"),
                field
            }),
            "{faulty}"
        );
    }
    let pathless = RECORD.replacen("path = \"firmware/src/ffi/usb.rs\"\n", "", 1);
    assert_eq!(
        check(&sources(&[]), &pathless),
        Err(ForeignFault::MissingField {
            module: text("record 2"),
            field: "path"
        })
    );
    assert!(matches!(
        check(&sources(&[]), "[[module]\n"),
        Err(ForeignFault::Syntax(_))
    ));
}

#[test]
fn the_expectation_can_follow_a_license_and_must_explain_unsafe_code() {
    let path = "firmware/src/ffi/usb.rs";
    let licensed = format!("/* SPDX-License-Identifier: Apache-2.0 */\n{USB}");
    assert!(check(&sources(&[(path, &licensed)]), RECORD).is_ok());
    for invalid in [
        USB.replace("unsafe_code,", "unused, unsafe_code_like,"),
        USB.replace("the USB component exposes its port through C alone", " "),
        USB.replace("unsafe_code, reason", "unsafe_code, other_reason"),
    ] {
        assert_eq!(
            check(&sources(&[(path, &invalid)]), RECORD),
            Err(ForeignFault::NoExpectation(text(path)))
        );
    }
}

#[test]
fn the_boundary_tracks_calls_inside_macros_and_skips_text() {
    let path = "firmware/src/ffi/usb.rs";
    let split = USB.replace("sys::knob_usb_start()", "sys\n  :: knob_usb_start\n()");
    let contents = format!(
        "/* unsafe {{ sys::braced() }} */\n{split}\nconst TEXT: &str = r#\"sys::text()\"#;\n"
    );
    assert!(check(&sources(&[(path, &contents)]), RECORD).is_ok());
    let extra = split.replace("sys\n", "sys::other\n(); sys\n");
    assert_eq!(
        check(&sources(&[(path, &extra)]), RECORD),
        Err(ForeignFault::UnrecordedCall {
            module: text(path),
            function: text("other")
        })
    );
}

#[test]
fn raw_calls_and_foreign_entry_points_stay_in_adapters() {
    let path = "firmware/src/radio.rs";
    for code in [
        "fn start() {sys::bring_up();}",
        "extern \"C\" fn callback() {}",
        "fn start() { esp!(sys :: bring_up ()); }",
        "unsafe extern \"C\" {fn start();}",
    ] {
        assert_eq!(
            check(&sources(&[(path, code)]), RECORD),
            Err(ForeignFault::Outside {
                file: text(path),
                line: 1
            }),
            "{code}"
        );
    }
    let harmless = "/* unsafe fn start(){} */\nconst NOTES: &str = \"unsafe fn start\";";
    assert!(check(&sources(&[(path, harmless)]), RECORD).is_ok());
}

#[test]
fn each_foreign_entry_point_belongs_to_its_declaring_module() {
    let path = "firmware/src/ffi/usb.rs";
    let usb = format!("{USB}\nextern \"C\" fn notify() {{}}\n");
    let calls = sources(&[(path, &usb)]);
    let inventory = format!("{RECORD}\ncallbacks = [\"notify\"]\n");
    assert!(check(&calls, &inventory).is_ok());
    assert!(check(&calls, RECORD).is_err());
    assert!(check(&sources(&[]), &inventory).is_err());
    assert!(check(&calls, &inventory.replace("notify", "renamed")).is_err());
    assert!(
        check(
            &calls,
            &inventory.replace("notify\"", "notify\", \"notify\"")
        )
        .is_err()
    );
}

#[test]
fn the_inventory_covers_every_adapter() -> std::io::Result<()> {
    use std::{fs, path::Path};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let inventory = fs::read_to_string(root.join("verification/unsafe.toml"))?;
    let mut files = Vec::new();
    for entry in fs::read_dir(root.join("firmware/src/ffi"))? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "rs") {
            let name = path.strip_prefix(&root).map_err(std::io::Error::other)?;
            files.push((
                name.to_string_lossy().replace('\\', "/"),
                fs::read_to_string(&path)?,
            ));
        }
    }
    let sources = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect::<Vec<_>>();
    let checked = check(&sources, &inventory).map_err(std::io::Error::other)?;
    assert!(checked.modules > 0 && checked.functions > 0);
    Ok(())
}

#[test]
fn an_interrupt_must_register_the_declared_local_handler() {
    let path = "firmware/src/ffi/usb.rs";
    let usb = format!("{USB}\nextern \"C\" fn notify() {{}}\nextern \"C\" fn stop() {{}}\n");
    let inventory =
        format!("{RECORD}\ncallbacks = [\"notify\", \"stop\"]\ninterrupts = [\"notify\"]\n");
    for (registration, extra) in [
        ("let _ = Callbacks {on_alarm: Some(notify)};", false),
        (
            "unsafe {sys::esp_intr_alloc(0,0,Some(notify),context,handle)};",
            true,
        ),
    ] {
        let mut record = inventory.clone();
        if extra {
            record = record.replace(
                "[\"knob_usb_start\"]",
                "[\"knob_usb_start\", \"esp_intr_alloc\"]",
            );
        }
        let fixture = |code: &str| format!("{usb}\nfn hook() {{ {code} }}");
        assert!(check(&sources(&[(path, &fixture(registration))]), &record).is_ok());
        for wrong in ["Some(stop)", "None", "Some(other::notify)"] {
            let changed = fixture(&registration.replace("Some(notify)", wrong));
            assert!(
                check(&sources(&[(path, &changed)]), &record).is_err(),
                "{wrong}"
            );
        }
        let no_record = record.replace("interrupts = [\"notify\"]", "");
        assert!(check(&sources(&[(path, &fixture(registration))]), &no_record).is_err());
    }
}

#[test]
fn the_wireless_queue_is_free_while_the_bus_or_host_may_block() -> Result<(), syn::Error> {
    let file = syn::parse_file(include_str!("../../firmware/src/ffi/wireless.rs"))?;
    let mut checked = 0;
    for item in file.items {
        let syn::Item::Fn(function) = item else {
            continue;
        };
        if function.sig.ident != "transmit_hci" && function.sig.ident != "transmit_wifi" {
            continue;
        }
        checked += 1;
        for statement in function.block.stmts {
            if let syn::Stmt::Local(local) = statement
                && let Some(init) = local.init
                && let syn::Expr::Call(call) = init.expr.as_ref()
                && let syn::Expr::Path(path) = call.func.as_ref()
            {
                assert!(
                    !path.path.is_ident("pending"),
                    "the queue guard would span the transfer in {}",
                    function.sig.ident
                );
            }
        }
    }
    assert_eq!(checked, 2);
    Ok(())
}

#[test]
fn indirect_foreign_functions_need_records_for_their_adapters() {
    let path = "firmware/src/ffi/usb.rs";
    for value in [
        "Some(sys::transfer)",
        "esp_idf_sys::transfer",
        "register!(Some(esp_idf_svc::sys::transfer))",
        "(sys::transfer)(1)",
        "sys::transfer as Handler",
    ] {
        let source = format!("{USB}\nfn install() {{ let _dispatch = {value}; }}");
        let inputs = sources(&[(path, &source)]);
        assert_eq!(
            check(&inputs, RECORD),
            Err(ForeignFault::UnrecordedCall {
                module: text(path),
                function: text("transfer")
            }),
            "{value}"
        );
        let recorded = RECORD.replace("[\"knob_usb_start\"]", "[\"knob_usb_start\", \"transfer\"]");
        assert!(check(&inputs, &recorded).is_ok());
    }
    let external = "fn handler() { let _transfer = Some(sys::transfer); }";
    assert!(matches!(
        check(&sources(&[("firmware/src/io.rs", external)]), RECORD),
        Err(ForeignFault::Outside { line: 1, .. })
    ));
    let values = "fn handler(status: sys::esp_err_t) { let _error = sys::ESP_FAIL; let _mode = sys::gpio_mode_t_GPIO_MODE_OUTPUT; }";
    assert!(check(&sources(&[("firmware/src/io.rs", values)]), RECORD).is_ok());
}

#[test]
fn imports_must_keep_raw_calls_visible_to_the_registry() {
    let path = "firmware/src/ffi/usb.rs";
    for code in [
        "use esp_idf_svc::sys as raw; fn init() { raw::unlisted(); }",
        "use esp_idf_sys as raw; fn init() { raw::unlisted(); }",
        "use esp_idf_svc::{sys::{self as raw}}; fn init() { raw::unlisted(); }",
        "use esp_idf_svc::sys::*; fn init() { unlisted(); }",
        "use esp_idf_svc::sys::{esp, unlisted}; fn init() { unlisted(); }",
        "fn init() { use esp_idf_sys::{unlisted as call}; call(); }",
        "extern crate esp_idf_sys as raw; fn init() { raw::unlisted(); }",
    ] {
        let source = format!("{USB}\n{code}");
        assert!(
            check(&sources(&[(path, &source)]), RECORD).is_err(),
            "{code}"
        );
    }
    let valid =
        format!("{USB}\nuse esp_idf_svc::sys::{{ESP_FAIL, EspError, ESP_ERR_INVALID_ARG}};");
    assert!(check(&sources(&[(path, &valid)]), RECORD).is_ok());
}

#[test]
fn implicit_c_callbacks_and_foreign_declarations_cannot_bypass_the_table() {
    let path = "firmware/src/ffi/usb.rs";
    let implicit = format!("{USB}\nextern fn notify() {{}}");
    let recorded = format!("{RECORD}\ncallbacks=[\"notify\"]");
    let code = sources(&[(path, &implicit)]);
    assert_eq!(
        check(&code, RECORD),
        Err(ForeignFault::Names {
            module: text(path),
            field: "callbacks"
        })
    );
    assert!(check(&code, &recorded).is_ok());
    for external in [
        "unsafe extern \"C\" { fn unlisted(); }",
        "unsafe extern { static UNLISTED: u8; }",
    ] {
        let source = format!("{USB}\n{external}");
        assert!(
            check(&sources(&[(path, &source)]), RECORD).is_err(),
            "{external}"
        );
    }
}

#[test]
fn the_usb_service_yields_between_polls_even_with_a_ten_millisecond_tick() -> Result<(), syn::Error>
{
    use syn::{Expr, visit::Visit};
    #[derive(Default)]
    struct Polls {
        timers: usize,
        sleeps: usize,
    }
    impl<'ast> Visit<'ast> for Polls {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let Expr::Path(path) = call.func.as_ref()
                && path
                    .path
                    .segments
                    .last()
                    .is_some_and(|name| name.ident == "sleep")
            {
                self.sleeps += 1;
            }
            syn::visit::visit_expr_call(self, call);
        }
        fn visit_expr_await(&mut self, wait: &'ast syn::ExprAwait) {
            if let Expr::Call(call) = wait.base.as_ref()
                && let Expr::Path(path) = call.func.as_ref()
                && path
                    .path
                    .segments
                    .last()
                    .is_some_and(|name| name.ident == "after_millis")
                && let Some(Expr::Lit(interval)) = call.args.first()
                && let syn::Lit::Int(ms) = &interval.lit
                && ms.base10_digits() == "1"
            {
                self.timers += 1;
            }
            syn::visit::visit_expr_await(self, wait);
        }
    }
    let file = syn::parse_file(include_str!("../../firmware/src/ffi/usb.rs"))?;
    let mut polls = Polls::default();
    for item in &file.items {
        if let syn::Item::Fn(worker) = item
            && worker.sig.ident == "serve"
        {
            polls.visit_block(&worker.block);
        }
    }
    assert_eq!(polls.sleeps, 0, "a sub-tick sleep spins on the device");
    assert_eq!(polls.timers, 1);
    Ok(())
}

#[test]
fn serial_replies_and_update_activation_use_atomic_connection_samples() -> Result<(), syn::Error> {
    use syn::visit::Visit;
    #[derive(Default)]
    struct Samples(usize);
    impl<'ast> Visit<'ast> for Samples {
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            assert_ne!(call.method, "serial_open");
            assert_ne!(call.method, "serial_departures");
            if call.method == "serial_epoch" {
                self.0 += 1;
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let mut serial = Samples::default();
    for item in syn::parse_file(include_str!("../../firmware/src/serial.rs"))?.items {
        if let syn::Item::Impl(adapter) = item {
            for method in adapter.items {
                if let syn::ImplItem::Fn(method) = method
                    && method.sig.ident == "current"
                {
                    serial.visit_block(&method.block);
                }
            }
        }
    }
    assert_eq!(serial.0, 1);
    let mut update = Samples::default();
    update.visit_file(&syn::parse_file(include_str!(
        "../../firmware/src/update.rs"
    ))?);
    assert!(
        update.0 >= 2,
        "sample the connection before opening and before activation"
    );
    Ok(())
}

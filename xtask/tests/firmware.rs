use xtask::firmware::{
    ComponentInputs, FlashFault, Selection, Variant, components_manifest, flash_arguments,
    forbidden_symbol, framework_output, manifest_file_name, missing_symbols, swapped_buses,
    swapped_streams, unbound_pins, unhelped_outputs, unmet_setting,
};

#[test]
fn the_flash_recipe_writes_the_device_image_of_a_built_variant_to_a_named_port() {
    assert_eq!(
        flash_arguments("/dev/cu.usbmodem1101", "radio-a"),
        Ok(Vec::from([
            "write-bin".to_owned(),
            "--chip".to_owned(),
            "esp32p4".to_owned(),
            "--port".to_owned(),
            "/dev/cu.usbmodem1101".to_owned(),
            "--baud".to_owned(),
            "921600".to_owned(),
            "--skip-update-check".to_owned(),
            "--non-interactive".to_owned(),
            "0x0".to_owned(),
            "target/firmware/knob-radio-a.bin".to_owned(),
        ]))
    );
    for variant in ["radio-b", "idf61"] {
        assert!(
            flash_arguments("/dev/cu.usbmodem1101", variant).is_ok_and(|arguments| {
                arguments.last() == Some(&format!("target/firmware/knob-{variant}.bin"))
            }),
            "{variant}"
        );
    }
    assert_eq!(flash_arguments("", "radio-a"), Err(FlashFault::NoPort));
    assert_eq!(flash_arguments("  ", "radio-a"), Err(FlashFault::NoPort));
    assert_eq!(
        flash_arguments("--erase-all", "radio-a"),
        Err(FlashFault::NoPort),
        "a port that reads as an option of the flasher"
    );
    for misplaced in ["radio-a", "idf61", "emulator", "all"] {
        assert_eq!(
            flash_arguments(misplaced, "radio-a"),
            Err(FlashFault::VariantAsPort(misplaced.to_owned())),
            "a variant in the place of the port"
        );
    }
    for variant in ["emulator", "all", "radio-c", ""] {
        assert_eq!(
            flash_arguments("/dev/cu.usbmodem1101", variant),
            Err(FlashFault::UnknownVariant(variant.to_owned())),
            "{variant}"
        );
    }
}

#[test]
fn a_bus_driver_takes_the_data_wire_first_and_the_clock_wire_second() {
    let fine = "\
let bus = I2cDriver::new(
    peripherals.i2c1,
    wire!(pins.gpio7, BUS_DATA),
    wire!(pins.gpio8, BUS_CLOCK),
    &I2cConfig::new().baudrate(Hertz(bus::HERTZ)),
)?;
";
    assert_eq!(swapped_buses(fine), Vec::<usize>::new());
    let swapped = fine
        .replacen(
            "wire!(pins.gpio7, BUS_DATA)",
            "wire!(pins.gpio8, BUS_CLOCK)",
            1,
        )
        .replacen(
            "wire!(pins.gpio8, BUS_CLOCK),\n    &",
            "wire!(pins.gpio7, BUS_DATA),\n    &",
            1,
        );
    assert_eq!(swapped_buses(&swapped), [1]);
    let unnamed = fine.replacen("wire!(pins.gpio7, BUS_DATA)", "data", 1);
    assert_eq!(swapped_buses(&unnamed), [1]);
    let later = format!(
        "fn first() {{}}\n\n{}",
        fine.replacen("BUS_CLOCK", "BUS_DATA", 1)
    );
    assert_eq!(swapped_buses(&later), [3]);
    assert_eq!(
        swapped_buses("// I2cDriver::new(i2c, scl, sda, config) in a comment builds nothing.\n"),
        Vec::<usize>::new()
    );
}

#[test]
fn a_stream_driver_takes_the_wires_of_the_output_builder_in_its_order() {
    let fine = "\
let driver = I2sDriver::new_std_tx(
    peripherals.i2s1,
    &audio::format(),
    wire!(pins.gpio12, AUDIO_BIT_CLOCK),
    wire!(pins.gpio9, AUDIO_DATA_OUT),
    Some(wire!(pins.gpio13, AUDIO_MASTER_CLOCK)),
    wire!(pins.gpio10, AUDIO_WORD_SELECT),
);
";
    assert_eq!(swapped_streams(fine), Vec::<usize>::new());
    let swapped = fine
        .replacen(
            "wire!(pins.gpio12, AUDIO_BIT_CLOCK)",
            "wire!(pins.gpio10, AUDIO_WORD_SELECT)",
            1,
        )
        .replacen(
            "wire!(pins.gpio10, AUDIO_WORD_SELECT),\n);",
            "wire!(pins.gpio12, AUDIO_BIT_CLOCK),\n);",
            1,
        );
    assert_eq!(swapped_streams(&swapped), [1]);
    for (wire, other) in [
        ("AUDIO_BIT_CLOCK", "AUDIO_DATA_OUT"),
        ("AUDIO_DATA_OUT", "AUDIO_DATA_IN"),
        ("AUDIO_MASTER_CLOCK", "AUDIO_BIT_CLOCK"),
        ("AUDIO_WORD_SELECT", "AUDIO_MASTER_CLOCK"),
    ] {
        assert_eq!(
            swapped_streams(&fine.replacen(wire, other, 1)),
            [1],
            "{wire}"
        );
    }
    let unclocked = fine.replacen(
        "Some(wire!(pins.gpio13, AUDIO_MASTER_CLOCK))",
        "AnyIOPin::none()",
        1,
    );
    assert_eq!(swapped_streams(&unclocked), [1]);
    let bare = fine.replacen(
        "Some(wire!(pins.gpio13, AUDIO_MASTER_CLOCK))",
        "wire!(pins.gpio13, AUDIO_MASTER_CLOCK)",
        1,
    );
    assert_eq!(swapped_streams(&bare), [1]);
    let unnamed = fine.replacen("wire!(pins.gpio9, AUDIO_DATA_OUT)", "data", 1);
    assert_eq!(swapped_streams(&unnamed), [1]);
    let two_way = fine.replacen("new_std_tx", "new_std_bidir", 1);
    assert_eq!(
        swapped_streams(&two_way),
        [1],
        "another builder needs its own order"
    );
    let later = format!(
        "fn first() {{}}\n\n{}",
        fine.replacen("AUDIO_WORD_SELECT", "AUDIO_BIT_CLOCK", 1)
    );
    assert_eq!(swapped_streams(&later), [3]);
    assert_eq!(
        swapped_streams(
            "// I2sDriver::new_std_tx(i2s, format, ws, dout, mclk, bclk) in a comment builds nothing.\nuse hal::i2s::{I2sDriver, I2sTx};\n"
        ),
        Vec::<usize>::new()
    );
}

#[test]
fn a_stream_pair_takes_the_wires_of_the_pair_builder_in_its_order() {
    let fine = "\
let driver = I2sDriver::new_std_bidir(
    peripherals.i2s1,
    &audio::format(),
    wire!(pins.gpio12, AUDIO_BIT_CLOCK),
    wire!(pins.gpio11, AUDIO_DATA_IN),
    wire!(pins.gpio9, AUDIO_DATA_OUT),
    Some(wire!(pins.gpio13, AUDIO_MASTER_CLOCK)),
    wire!(pins.gpio10, AUDIO_WORD_SELECT),
);
";
    assert_eq!(swapped_streams(fine), Vec::<usize>::new());
    let tight = fine.replacen("AUDIO_WORD_SELECT),\n);", "AUDIO_WORD_SELECT)\n);", 1);
    assert_eq!(
        swapped_streams(&tight),
        Vec::<usize>::new(),
        "a call without a trailing comma"
    );
    let crossed = fine
        .replacen(
            "wire!(pins.gpio11, AUDIO_DATA_IN)",
            "wire!(pins.gpio9, AUDIO_DATA_OUT)",
            1,
        )
        .replacen(
            "wire!(pins.gpio9, AUDIO_DATA_OUT),\n    Some",
            "wire!(pins.gpio11, AUDIO_DATA_IN),\n    Some",
            1,
        );
    assert_eq!(
        swapped_streams(&crossed),
        [1],
        "the data in comes ahead of the data out"
    );
    for (wire, other) in [
        ("AUDIO_BIT_CLOCK", "AUDIO_WORD_SELECT"),
        ("AUDIO_DATA_IN", "AUDIO_BIT_CLOCK"),
        ("AUDIO_DATA_OUT", "AUDIO_MASTER_CLOCK"),
        ("AUDIO_MASTER_CLOCK", "AUDIO_DATA_IN"),
        ("AUDIO_WORD_SELECT", "AUDIO_DATA_OUT"),
    ] {
        assert_eq!(
            swapped_streams(&fine.replacen(wire, other, 1)),
            [1],
            "{wire}"
        );
    }
    let unclocked = fine.replacen(
        "Some(wire!(pins.gpio13, AUDIO_MASTER_CLOCK))",
        "AnyIOPin::none()",
        1,
    );
    assert_eq!(swapped_streams(&unclocked), [1]);
    let deaf = fine.replacen("    wire!(pins.gpio11, AUDIO_DATA_IN),\n", "", 1);
    assert_eq!(
        swapped_streams(&deaf),
        [1],
        "the pair builder takes the data in"
    );
}

#[test]
fn an_output_pin_outside_the_helper_is_reported_by_its_line() {
    let source = "\
let input = PinDriver::input(wire!(pins.gpio2, POWER_KEY), Pull::Up)?;
let motor = output(wire!(pins.gpio22, MOTOR_INPUTS[0]), MOTOR_INPUTS[0])?;
let reset = PinDriver::output(parts.reset)?;
let bus = PinDriver::input_output(wire!(pins.gpio7, BUS_DATA))?;
let drain = PinDriver::output_od(wire!(pins.gpio8, BUS_CLOCK))?;
// PinDriver::output(pin) in a comment builds nothing.
";
    assert_eq!(unhelped_outputs(source), [3, 4, 5]);
    assert_eq!(
        unhelped_outputs("let line = esp_idf_svc::hal::gpio::PinDriver::output(pin)?;\n"),
        [1]
    );
}

#[test]
fn a_pin_field_inside_the_wire_macro_is_bound() {
    for source in [
        "let bus = I2cDriver::new(bus, wire!(pins.gpio7, BUS_DATA), wire!(pins.gpio8, BUS_CLOCK))?;",
        "let reset = p4knob_bsp::wire!(pins.gpio29, PANEL_RESET).into();",
        "let pin = wire!(\n    pins.gpio35,\n    BOOT_KEY\n);",
        "let pin = wire!(peripherals.pins.gpio35, BOOT_KEY);",
        "let pin = wire! ( pins . gpio35 , BOOT_KEY );",
        "let pins = peripherals.pins;\nlet count = gpio_count();\nlet name = \"gpio\";",
        "",
    ] {
        assert_eq!(unbound_pins(source), Vec::<usize>::new(), "{source}");
    }
}

#[test]
fn a_pin_field_outside_the_wire_macro_is_reported_by_its_line() {
    for (source, lines) in [
        ("let pin = pins.gpio35;", Vec::from([1])),
        (
            "let pins = peripherals.pins;\n\nlet pin = pins.gpio35;",
            Vec::from([3]),
        ),
        ("let pin = peripherals.pins.gpio35;", Vec::from([1])),
        (
            "let pin = PinDriver::input(pins.gpio35, Pull::Up)?;",
            Vec::from([1]),
        ),
        ("let pin = wire!(BOOT_KEY, pins.gpio35);", Vec::from([1])),
        ("let pin = wired!(pins.gpio35, BOOT_KEY);", Vec::from([1])),
        ("let pin = wire(pins.gpio35, BOOT_KEY);", Vec::from([1])),
        ("let pin = wire![pins.gpio35, BOOT_KEY];", Vec::from([1])),
        (
            "let a = wire!(pins.gpio7, BUS_DATA);\nlet b = pins.gpio8;\nlet c = pins.gpio9;",
            Vec::from([2, 3]),
        ),
        (
            "let a = (wire!(pins.gpio7, BUS_DATA), pins.gpio8);",
            Vec::from([1]),
        ),
        ("let pin = pins\n    .gpio35;", Vec::from([2])),
        ("let Pins { gpio20, gpio21, .. } = pins;", Vec::from([1, 1])),
        (
            "let Pins {\n    gpio20: clockwise,\n    ..\n} = pins;",
            Vec::from([2]),
        ),
        ("let pin = wire!(gpio20, KNOB_CLOCKWISE);", Vec::from([1])),
        ("let pin = rewire!(pins.gpio35, BOOT_KEY);", Vec::from([1])),
    ] {
        assert_eq!(unbound_pins(source), lines, "{source}");
    }
}

const INPUTS: ComponentInputs<'static> = ComponentInputs {
    local: "/repo/firmware/components",
    bindings: "/repo/firmware/components/bindings.h",
};

#[test]
fn the_components_manifest_excludes_both_native_radio_drivers() -> Result<(), toml::de::Error> {
    {
        let source = components_manifest(&INPUTS);
        assert!(!source.contains("esp-extconn"), "{source}");
        let manifest = source.parse::<toml::Table>()?;
        let components = manifest["extra_components"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        assert_eq!(components.len(), 1);
        let local = &components[components.len() - 1];
        assert_eq!(local["bindings_header"].as_str(), Some(INPUTS.bindings));
        assert_eq!(local["component_dirs"][0].as_str(), Some(INPUTS.local));
    }
    Ok(())
}

#[test]
fn the_wifi_stack_can_read_the_address_through_the_rust_export() {
    assert_eq!(forbidden_symbol(["esp_extconn_get_mac"], &[]), None);
    assert_eq!(
        forbidden_symbol(["esp_extconn_get_mac_extra"], &[]),
        Some("esp_extconn_get_mac_extra")
    );
    assert_eq!(
        forbidden_symbol(["esp_extconn_get_mac"], &["esp_extconn_get_mac"]),
        Some("esp_extconn_get_mac")
    );
}

#[test]
fn the_manifest_name_changes_with_any_component_input() {
    let source: (&str, &[u8]) = ("knob_usb/knob_usb.c", b"start");
    let header: (&str, &[u8]) = ("bindings.h", b"include");
    let name = manifest_file_name(&[source, header]);
    assert!(name.starts_with("components-"));
    assert!(name.ends_with(".toml"));
    assert_eq!(manifest_file_name(&[source, header]), name);
    assert_eq!(manifest_file_name(&[header, source]), name);

    assert_ne!(
        manifest_file_name(&[("knob_usb/knob_usb.c", b"stop".as_slice()), header]),
        name
    );
    assert_ne!(
        manifest_file_name(&[("knob_usb/renamed.c", b"start".as_slice()), header]),
        name
    );
    assert_ne!(manifest_file_name(&[source]), name);
    assert_ne!(
        manifest_file_name(&[("ab", b"c".as_slice())]),
        manifest_file_name(&[("a", b"bc".as_slice())])
    );
    assert_ne!(
        manifest_file_name(&[("a", b"b".as_slice()), ("c", b"".as_slice())]),
        manifest_file_name(&[("a", b"".as_slice()), ("c", b"b".as_slice())])
    );
}

#[test]
fn every_variant_round_trips_through_its_name() {
    for variant in Variant::ALL {
        assert_eq!(Variant::parse(variant.name()), Some(variant));
    }
    assert_eq!(Variant::parse("radio"), None);
    assert_eq!(Variant::parse(""), None);
}

#[test]
fn a_selection_names_one_variant_or_all_of_them() {
    assert_eq!(Selection::parse("all"), Some(Selection::All));
    assert_eq!(
        Selection::parse("idf61"),
        Some(Selection::One(Variant::Idf61))
    );
    assert_eq!(Selection::parse("everything"), None);
    assert_eq!(Selection::All.variants(), Variant::ALL);
    assert_eq!(
        Selection::One(Variant::RadioB).variants(),
        [Variant::RadioB]
    );
}

#[test]
fn the_emulator_variant_stays_out_of_device_selections() {
    assert!(!Variant::ALL.contains(&Variant::Emulator));
    assert_eq!(Variant::parse("emulator"), None);
    assert_eq!(Selection::parse("emulator"), None);
    assert_eq!(Variant::Emulator.name(), "emulator");
    assert_eq!(Variant::Emulator.framework(), Variant::RadioA.framework());

    let device = Variant::RadioA.sdkconfig_defaults();
    let emulator = Variant::Emulator.sdkconfig_defaults();
    assert!(emulator.starts_with(device));
    assert_eq!(
        emulator.get(device.len()..),
        Some(["sdkconfig.defaults.emulator"].as_slice())
    );
}

#[test]
fn variants_keep_their_framework_release_and_board_defaults() {
    assert_eq!(Variant::RadioA.framework(), "v5.5.6");
    assert_eq!(Variant::RadioB.framework(), "v5.5.6");
    assert_eq!(Variant::Idf61.framework(), "v6.1");
    assert!(
        Variant::Idf61
            .sdkconfig_defaults()
            .starts_with(Variant::RadioA.sdkconfig_defaults())
    );
    assert_ne!(
        Variant::Idf61.sdkconfig_defaults(),
        Variant::RadioA.sdkconfig_defaults()
    );
}

#[test]
fn a_required_setting_must_be_present_with_its_value() {
    let sdkconfig =
        "# comment\nCONFIG_A=y\nCONFIG_PIN=18\nCONFIG_NAME=\"esp32\"\n# CONFIG_OFF is not set\n";
    let required = [
        ("CONFIG_A", "y"),
        ("CONFIG_PIN", "18"),
        ("CONFIG_NAME", "\"esp32\""),
    ];
    assert_eq!(unmet_setting(sdkconfig, &required), None);
    assert_eq!(
        unmet_setting(sdkconfig, &[("CONFIG_A", "y"), ("CONFIG_PIN", "19")]),
        Some(("CONFIG_PIN", "19"))
    );
    assert_eq!(
        unmet_setting(sdkconfig, &[("CONFIG_OFF", "y")]),
        Some(("CONFIG_OFF", "y"))
    );
    assert_eq!(
        unmet_setting(sdkconfig, &[("CONFIG_MISSING", "y")]),
        Some(("CONFIG_MISSING", "y"))
    );
    assert_eq!(
        unmet_setting("CONFIG_PIN=180\n", &[("CONFIG_PIN", "18")]),
        Some(("CONFIG_PIN", "18"))
    );
    assert_eq!(
        unmet_setting("CONFIG_PIN_EXTRA=18\n", &[("CONFIG_PIN", "18")]),
        Some(("CONFIG_PIN", "18"))
    );
}

#[test]
fn a_forbidden_symbol_is_reported_by_name() {
    let forbidden = Variant::RadioA.forbidden_symbols();
    assert_eq!(
        forbidden_symbol(["app_main", "esp_wifi_init"], forbidden),
        None
    );
    assert_eq!(
        forbidden_symbol(["app_main", "i2c_acquire_bus_handle"], forbidden),
        Some("i2c_acquire_bus_handle")
    );
    assert_eq!(
        forbidden_symbol(["esp_bt_controller_init_extra"], forbidden),
        None
    );
}

#[test]
fn every_missing_required_symbol_is_reported_in_order() {
    let required = ["esp_extconn_init", "knob_usb_start", "esp_wifi_init"];
    assert_eq!(
        missing_symbols(
            &[
                "main",
                "esp_wifi_init",
                "knob_usb_start",
                "esp_extconn_init"
            ],
            &required
        ),
        Vec::<&str>::new()
    );
    assert_eq!(
        missing_symbols(&["esp_extconn_init"], &required),
        ["knob_usb_start", "esp_wifi_init"]
    );
    assert_eq!(
        missing_symbols(
            &["knob_usb_start_extra", "esp_extconn_init", "esp_wifi_init"],
            &required
        ),
        ["knob_usb_start"]
    );
    assert_eq!(missing_symbols(&[], &required), required);
}

#[test]
fn all_frameworks_use_the_local_component_directory() {
    assert!(!components_manifest(&INPUTS).contains("remote_component"));
}

#[test]
fn the_broker_codec_and_client_live_in_rust() {
    for name in [
        "esp_mqtt_client_init",
        "esp_mqtt_task",
        "mqtt_msg_connect",
        "mqtt5_msg_connect",
    ] {
        assert_eq!(forbidden_symbol([name], &[]), Some(name));
    }
}

fn script_message(reason: &str, package: &str, out_dir: &str) -> String {
    format!(
        r#"{{"reason":"{reason}","package_id":"registry+https://github.com/rust-lang/crates.io-index#{package}","linked_libs":[],"linked_paths":[],"cfgs":["esp_idf_version_major=\"5\""],"env":[],"out_dir":"{out_dir}"}}"#
    )
}

#[test]
fn the_build_of_the_framework_names_its_output_directory_in_the_messages_of_cargo() {
    let current = "/repo/firmware/target/radio-a/release/build/esp-idf-sys/d81d6fbf184ecc43/out";
    assert_eq!(
        framework_output(&script_message(
            "build-script-executed",
            "esp-idf-sys@0.38.1",
            current
        ))
        .as_deref(),
        Some(current)
    );
    for line in [
        script_message("build-script-executed", "esp-idf-hal@0.47.0", "/other/out"),
        script_message("build-script-executed", "esp-idf-svc@0.53.0", "/other/out"),
        script_message("compiler-artifact", "esp-idf-sys@0.38.1", "/other/out"),
        r#"{"reason":"build-finished","success":true}"#.to_owned(),
        "warning: unused".to_owned(),
        String::new(),
    ] {
        assert_eq!(framework_output(&line).as_deref(), None, "{line}");
    }
}

#[test]
fn the_link_rejects_native_usb_classes_and_the_retired_device_task() {
    for entry in [
        "tusb_init",
        "tud_hid_n_report",
        "cdcd_init",
        "midid_init",
        "hidd_open",
        "knob_usb_start",
        "dcd_edpt_xfer",
    ] {
        assert_eq!(forbidden_symbol(["usb_new_phy", entry], &[]), Some(entry));
    }
    assert_eq!(
        forbidden_symbol(["usb_new_phy", "esp_intr_alloc"], &[]),
        None
    );
}

#[test]
fn bluetooth_input_symbols_remain_available_without_the_usb_stack() {
    let radio = [
        "hidd_conn_send_data",
        "hidd_check_config_done",
        "hidd_l2cif_data_ind",
    ];
    assert_eq!(forbidden_symbol(radio, &[]), None);
}

#[test]
fn each_device_image_uses_the_read_only_card_and_rust_radio_driver() {
    for symbol in [
        "ff_diskio_register_sdmmc",
        "esp_vfs_fat_sdmmc_mount",
        "f_mount",
        "f_mkfs",
        "knob_card_check",
        "esp_extconn_init",
        "esp_extconn_trans_bt_init",
        "esp_sip_write_mem",
        "__wrap_esp_extconn_boot",
        "__wrap_sd_pwr_ctrl_new_on_chip_ldo",
    ] {
        assert_eq!(
            forbidden_symbol(["sdmmc_host_init", symbol], &[]),
            Some(symbol)
        );
    }
    assert_eq!(
        forbidden_symbol(
            [
                "sdmmc_read_sectors",
                "sdmmc_io_wait_int",
                "esp_sip_txd_post",
                "sd_pwr_ctrl_new_on_chip_ldo"
            ],
            &[]
        ),
        None
    );
}

#[test]
fn the_motor_interrupt_runs_from_internal_instruction_memory() {
    use xtask::firmware::motor_interrupt;
    assert!(motor_interrupt([("p4knob_repair_clock", ".iram0.text")]));
    for section in [".flash.text", ".dram0.data", ".iram0.data", ""] {
        assert!(!motor_interrupt([("p4knob_repair_clock", section)]));
    }
    assert!(!motor_interrupt([(
        "p4knob_repair_clock_extra",
        ".iram0.text"
    )]));
    assert!(!motor_interrupt([]));
}
#[test]
fn both_images_exclude_the_retired_guard() {
    for name in [
        "knob_guard_init",
        "knob_guard_hold",
        "knob_guard_release",
        "knob_guard_repairs",
    ] {
        assert_eq!(forbidden_symbol([name], &[]), Some(name));
    }
}

#[test]
fn the_clock_interrupt_never_calls_into_flash_even_on_an_overflow() {
    use xtask::firmware::leaf_interrupt;
    let ret = [0x82, 0x80];
    assert!(leaf_interrupt(&ret));
    assert!(leaf_interrupt(&[
        1, 0, 0x13, 0x05, 0xef, 0, 0x67, 0x80, 0, 0
    ]));
    for op in [
        &[0x97, 0x30, 0x1a, 0xf8, 0xe7, 0x80, 0xc0, 0x78][..],
        &[0xef, 0, 0, 0],
        &[1, 0x20],
        &[0x82, 0x90],
        &[0x02, 0x85],
        &[0x67, 0, 0, 0],
        &[0x82],
        &[0xe7, 0x80],
        &[],
    ] {
        assert!(!leaf_interrupt(op), "{op:x?}");
    }
}

#[test]
fn final_images_exclude_native_time_clients() {
    for name in [
        "esp_sntp_init",
        "esp_netif_sntp_sync_wait",
        "sntp_sync_time",
        "sntp_request",
    ] {
        assert_eq!(forbidden_symbol([name], &[]), Some(name));
    }
    assert_eq!(
        forbidden_symbol(["lwip_socket", "esp_timer_start_once"], &[]),
        None
    );
}

#[test]
fn raw_gpio_configuration_and_split_builders_cannot_skip_the_output_helper() {
    for (source, expected) in [
        (
            "esp!(unsafe { sys::gpio_config(&config) })?;",
            Vec::from([1]),
        ),
        (
            "unsafe {\n sys::gpio_set_direction\n(pin, mode)\n}",
            Vec::from([2]),
        ),
        ("let configure = sys::gpio_config;", Vec::from([1])),
        (
            "unsafe { esp_idf_svc::sys::gpio_reset_pin(pin) };",
            Vec::from([1]),
        ),
        ("let pin = PinDriver :: output\n (enable)?;", Vec::from([1])),
        (
            "let pin = PinDriver::input_output_od(pin)?;",
            Vec::from([1]),
        ),
        ("let text = \"sys::gpio_config(&config)\";", Vec::new()),
        ("let config = sys::gpio_config_t::default();", Vec::new()),
        ("let enabled = output(enable, RADIO_ENABLE)?;", Vec::new()),
        ("sys::gpio_set_level(pin, 0);", Vec::new()),
    ] {
        assert_eq!(unhelped_outputs(source), expected, "{source}");
    }
}

#[test]
fn usb_interrupts_cannot_take_the_task_mutex() {
    for symbol in [
        "23CriticalSectionRawMutex15p4knob_firmware3ffi3usb4Port",
        "24embassy_usb_synopsys_otg12on_interrupt23CriticalSectionRawMutex",
        "23CriticalSectionRawMutex24embassy_usb_synopsys_otg16shared_raw_mutex",
    ] {
        assert_eq!(forbidden_symbol([symbol], &[]), Some(symbol));
    }
    for symbol in [
        "23CriticalSectionRawMutex15p4knob_firmware7sampler",
        "24embassy_usb_synopsys_otg12on_interrupt13InterruptLock",
        "13InterruptLock15p4knob_firmware3ffi3usb4Port",
    ] {
        assert_eq!(forbidden_symbol([symbol], &[]), None);
    }
}

#[test]
fn both_consoles_drain_output_and_buffer_incoming_bytes() {
    use xtask::firmware::TRANSPORT_SYMBOLS;
    let mut linked = TRANSPORT_SYMBOLS.to_vec();
    for symbol in [
        "uart_wait_tx_idle_polling",
        "uart_driver_install",
        "uart_read_bytes",
    ] {
        linked.retain(|item| *item != symbol);
        assert_eq!(missing_symbols(&linked, &TRANSPORT_SYMBOLS), [symbol]);
        linked.push(symbol);
        assert!(missing_symbols(&linked, &TRANSPORT_SYMBOLS).is_empty());
    }
}

#[test]
fn the_display_copier_needs_both_setup_and_release_on_idf61() {
    use xtask::firmware::{TRANSPORT_SYMBOLS, missing_driver_symbols};

    for variant in [Variant::RadioA, Variant::RadioB, Variant::Emulator] {
        assert!(missing_driver_symbols(&TRANSPORT_SYMBOLS, variant).is_empty());
    }
    let on = "esp_lcd_dpi_panel_enable_dma2d";
    let off = "esp_lcd_dpi_panel_disable_dma2d";
    for (present, absent) in [(on, off), (off, on)] {
        let mut linked = TRANSPORT_SYMBOLS.to_vec();
        linked.push("p4knob_start_secondary_scheduler");
        linked.push(present);
        assert_eq!(missing_driver_symbols(&linked, Variant::Idf61), [absent]);
        linked.push(absent);
        assert!(missing_driver_symbols(&linked, Variant::Idf61).is_empty());
    }
}

#[test]
fn idle_radio_interrupts_must_not_use_the_logging_wrapper_on_idf61() {
    let legacy = "sdmmc_host_io_int_wait";
    let direct = "sd_host_slot_wait_io_int";
    for variant in [Variant::RadioA, Variant::RadioB, Variant::Emulator] {
        assert_eq!(
            forbidden_symbol([legacy], variant.forbidden_symbols()),
            None
        );
    }
    let blocked = Variant::Idf61.forbidden_symbols();
    assert_eq!(forbidden_symbol([direct], blocked), None);
    assert_eq!(forbidden_symbol([legacy, direct], blocked), Some(legacy));
    assert_eq!(forbidden_symbol([direct, legacy], blocked), Some(legacy));
}

#[test]
fn the_secondary_core_must_reach_the_framework_scheduler_on_idf61() {
    use xtask::firmware::{TRANSPORT_SYMBOLS, missing_driver_symbols};

    let mut linked = TRANSPORT_SYMBOLS.to_vec();
    linked.extend([
        "esp_lcd_dpi_panel_enable_dma2d",
        "esp_lcd_dpi_panel_disable_dma2d",
    ]);
    let scheduler = "p4knob_start_secondary_scheduler";
    for variant in [Variant::RadioA, Variant::RadioB, Variant::Emulator] {
        assert!(missing_driver_symbols(&linked, variant).is_empty());
        assert_eq!(
            forbidden_symbol([scheduler], variant.forbidden_symbols()),
            Some(scheduler)
        );
    }
    assert_eq!(missing_driver_symbols(&linked, Variant::Idf61), [scheduler]);
    linked.push(scheduler);
    assert!(missing_driver_symbols(&linked, Variant::Idf61).is_empty());
    assert_eq!(
        forbidden_symbol([scheduler], Variant::Idf61.forbidden_symbols()),
        None
    );
}

#[test]
fn display_cleanup_handles_driver_failures() -> Result<(), std::io::Error> {
    use std::{env, fs, io, process::Command};
    use syn::spanned::Spanned;

    let source = include_str!("../../vendor/esp-idf-hal/src/lcd.rs");
    let mut methods = String::new();
    for item in syn::parse_file(source).map_err(io::Error::other)?.items {
        if let syn::Item::Struct(definition) = &item
            && (definition.ident == "DpiPanel" || definition.ident == "LcdDriver")
        {
            methods.push_str(&source[item.span().byte_range()]);
        }
        let syn::Item::Impl(block) = item else {
            continue;
        };
        let syn::Type::Path(ty) = &*block.self_ty else {
            continue;
        };
        if !ty
            .path
            .segments
            .last()
            .is_some_and(|part| part.ident == "LcdDriver")
        {
            continue;
        }
        for method in &block.items {
            if let syn::ImplItem::Fn(function) = method
                && ["drop", "close", "release", "create_dpi_panel"]
                    .iter()
                    .any(|name| function.sig.ident == *name)
            {
                let start = block.impl_token.span.byte_range().start;
                let end = block.brace_token.span.open().byte_range().end;
                methods.push_str(&source[start..end]);
                methods.push_str(&source[method.span().byte_range()]);
                methods.push_str("}\n");
            }
        }
    }
    let onboard = include_str!("../../firmware/src/bin/bringup/onboard.rs");
    for item in syn::parse_file(onboard).map_err(io::Error::other)?.items {
        if let syn::Item::Const(constant) = &item
            && constant.ident == "READ_POWER_MODE"
        {
            methods.push_str(&onboard[item.span().byte_range()]);
        }
        if let syn::Item::Impl(block) = item {
            for method in &block.items {
                if let syn::ImplItem::Fn(function) = method
                    && function.sig.ident == "display"
                {
                    methods.push_str("impl Onboard {");
                    methods.push_str(&onboard[method.span().byte_range()]);
                    methods.push_str("}\n");
                }
            }
        }
    }
    let dir = env::current_exe()?.with_file_name(format!("panel-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("driver.rs");
    fs::write(&path, methods)?;
    let test = dir.join(format!("cleanup{}", env::consts::EXE_SUFFIX));
    let build = Command::new("rustc")
        .env("PANEL_DRIVER", path)
        .args([
            "--edition=2021",
            "-Dwarnings",
            "--test",
            "--cfg",
            "esp_idf_version_at_least_6_0_0",
        ])
        .arg("tests/fixtures/display_panel.rs")
        .arg("-o")
        .arg(&test)
        .output()?;
    let result = if build.status.success() {
        Command::new(test).output()?
    } else {
        build
    };
    fs::remove_dir_all(dir)?;
    assert!(
        result.status.success(),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(())
}

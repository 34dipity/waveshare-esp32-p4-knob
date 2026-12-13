use device_core::{
    binding::{Action, Layer, Name, Page, Profile, SoftKey},
    diagnostics::Sheet,
    host::HostGauges,
    icon::Icon,
    registry::DESK,
    settings::{Home, Setting},
    system::{
        BluetoothRow, DeviceRow, Holdings, Radios, ReportHost, SettingsRow, SystemRow, SystemRows,
        ToolRow, ToolRows, WirelessRow, WirelessRows,
    },
    tools::Tool,
    wifi::Station,
};

fn plain() -> Option<Profile> {
    Profile::new(name("Plain"), &[Layer::new(name("Layer"))], &[], 0).ok()
}

#[test]
fn the_system_list_holds_the_settings_the_tools_and_the_device_in_that_order() {
    let plain = plain();
    assert!(plain.is_some());
    let Some(plain) = plain else { return };
    let rows = SystemRows::of(&plain, Radios::NONE, ReportHost::Present);
    assert_eq!(
        rows.as_slice(),
        [SystemRow::Settings, SystemRow::Tools, SystemRow::Device]
    );
    assert!(rows.as_slice().len() <= SystemRows::MOST);
    assert_eq!(SystemRows::MOST, 5, "a list holds five rows or fewer");
}

#[test]
fn the_system_list_of_the_built_in_profile_starts_with_the_key_row() {
    assert_eq!(
        SystemRows::of(&DESK, Radios::NONE, ReportHost::Present).as_slice(),
        [
            SystemRow::Keys,
            SystemRow::Settings,
            SystemRow::Tools,
            SystemRow::Device
        ]
    );
}

fn name(text: &str) -> Name {
    Name::new(text).unwrap_or_else(|| unreachable!("test names are valid"))
}

fn paged() -> Option<Profile> {
    let key = SoftKey::new(name("Key"), Icon::Keyboard, Action::None);
    let page = Page::new(name("Page"), &[key])?;
    Profile::new(name("Paged"), &[Layer::new(name("Layer"))], &[], 0)
        .ok()?
        .with_pages(&[page])
        .ok()
}

#[test]
fn the_system_list_leaves_out_the_key_row_while_no_host_takes_reports() {
    let paged = paged();
    assert!(paged.is_some());
    let Some(paged) = paged else { return };
    let rows = SystemRows::of(&paged, Radios::BOTH, ReportHost::Absent);
    assert_eq!(
        rows.as_slice(),
        [
            SystemRow::Settings,
            SystemRow::Tools,
            SystemRow::Device,
            SystemRow::Wireless
        ]
    );
}

#[test]
fn the_system_list_of_a_profile_with_pages_starts_with_the_key_row() {
    let paged = paged();
    assert!(paged.is_some());
    let Some(paged) = paged else { return };
    let rows = SystemRows::of(&paged, Radios::NONE, ReportHost::Present);
    assert_eq!(rows.position(SystemRow::Keys), Some(0));
    assert_eq!(
        rows.beside(SystemRow::Keys, true),
        Some(SystemRow::Settings)
    );
    assert_eq!(
        rows.beside(SystemRow::Settings, false),
        Some(SystemRow::Keys)
    );
    assert_eq!(rows.beside(SystemRow::Keys, false), None);

    let plain = plain();
    assert!(plain.is_some());
    let Some(plain) = plain else { return };
    let rows = SystemRows::of(&plain, Radios::NONE, ReportHost::Present);
    assert_eq!(rows.position(SystemRow::Keys), None);
    assert_eq!(rows.beside(SystemRow::Keys, true), None);
}

#[test]
fn a_board_with_a_radio_ends_the_system_list_with_the_wireless_row() {
    let plain = plain();
    let paged = paged();
    assert!(plain.is_some() && paged.is_some());
    let (Some(plain), Some(paged)) = (plain, paged) else {
        return;
    };
    assert_eq!(
        SystemRows::of(&plain, Radios::BOTH, ReportHost::Present).as_slice(),
        [
            SystemRow::Settings,
            SystemRow::Tools,
            SystemRow::Device,
            SystemRow::Wireless
        ]
    );
    assert_eq!(
        SystemRows::of(&paged, Radios::BOTH, ReportHost::Present).as_slice(),
        [
            SystemRow::Keys,
            SystemRow::Settings,
            SystemRow::Tools,
            SystemRow::Device,
            SystemRow::Wireless
        ],
        "the key row and the wireless row fill all five places"
    );
    assert_eq!(
        SystemRows::of(&paged, Radios::NONE, ReportHost::Present).position(SystemRow::Wireless),
        None,
        "a board without a radio offers no wireless row"
    );
}

const HELD: Holdings = Holdings {
    gauges: true,
    credentials: true,
};

#[test]
fn the_wireless_list_offers_the_wifi_row_once_the_store_keeps_credentials() {
    let unkept = Holdings {
        gauges: true,
        credentials: false,
    };
    assert_eq!(
        WirelessRows::of(Radios::BOTH, unkept).as_slice(),
        [WirelessRow::Bluetooth]
    );
    assert_eq!(
        WirelessRows::of(Radios::BOTH, HELD).as_slice(),
        [WirelessRow::Bluetooth, WirelessRow::Wifi]
    );
}

#[test]
fn the_tool_list_offers_the_gauges_row_once_a_host_gave_gauges() {
    let ungiven = Holdings {
        gauges: false,
        credentials: true,
    };
    assert_eq!(
        ToolRows::of(ungiven).as_slice(),
        [
            ToolRow::Tool(Tool::Clock),
            ToolRow::Timers,
            ToolRow::Tool(Tool::Alarm)
        ]
    );
    assert_eq!(ToolRows::of(HELD).as_slice(), ToolRow::ALL);
    assert_eq!(
        ToolRows::of(ungiven).beside(ToolRow::Tool(Tool::Alarm), true),
        None
    );
    let places = |holdings| ToolRow::ALL.map(|row| ToolRows::of(holdings).position(row));
    assert_eq!(places(HELD), [Some(0), Some(1), Some(2), Some(3)]);
    assert_eq!(
        places(ungiven),
        [Some(0), Some(1), Some(2), None],
        "a row that the list leaves out has no place"
    );
}

#[test]
fn the_holdings_follow_the_gauges_of_a_host_and_the_station() {
    assert_eq!(
        Holdings::of(HostGauges::Unset, Station::Unset),
        Holdings {
            gauges: false,
            credentials: false
        }
    );
    assert_eq!(
        Holdings::of(HostGauges::Unset, Station::Joining { failures: 0 }),
        Holdings {
            gauges: false,
            credentials: true
        }
    );
}

const BLUETOOTH_ALONE: Radios = Radios {
    bluetooth: true,
    wifi: false,
};
const WIFI_ALONE: Radios = Radios {
    bluetooth: false,
    wifi: true,
};

#[test]
fn a_board_with_either_radio_part_ends_the_system_list_with_the_wireless_row() {
    let paged = paged();
    assert!(paged.is_some());
    let Some(paged) = paged else { return };
    for (radios, wireless) in [
        (Radios::NONE, None),
        (BLUETOOTH_ALONE, Some(4)),
        (WIFI_ALONE, Some(4)),
        (Radios::BOTH, Some(4)),
    ] {
        assert_eq!(
            SystemRows::of(&paged, radios, ReportHost::Present).position(SystemRow::Wireless),
            wireless,
            "{radios:?}"
        );
    }
}

#[test]
fn the_wireless_list_holds_the_row_of_each_radio_part_that_the_board_holds_in_order() {
    for (radios, rows) in [
        (Radios::NONE, &[][..]),
        (BLUETOOTH_ALONE, &[WirelessRow::Bluetooth][..]),
        (WIFI_ALONE, &[WirelessRow::Wifi][..]),
        (
            Radios::BOTH,
            &[WirelessRow::Bluetooth, WirelessRow::Wifi][..],
        ),
    ] {
        assert_eq!(
            WirelessRows::of(radios, HELD).as_slice(),
            rows,
            "{radios:?}"
        );
    }
    let alone = WirelessRows::of(WIFI_ALONE, HELD);
    assert_eq!(alone.position(WirelessRow::Wifi), Some(0));
    assert_eq!(alone.position(WirelessRow::Bluetooth), None);
    assert_eq!(
        [true, false].map(|forward| alone.beside(WirelessRow::Wifi, forward)),
        [None, None],
        "a list of one row ends on both sides of it"
    );
    let both = WirelessRows::of(Radios::BOTH, HELD);
    assert_eq!(
        both.beside(WirelessRow::Bluetooth, true),
        Some(WirelessRow::Wifi)
    );
    assert_eq!(
        both.beside(WirelessRow::Wifi, false),
        Some(WirelessRow::Bluetooth)
    );
    assert_eq!(both.beside(WirelessRow::Wifi, true), None);
}

#[test]
fn the_wireless_list_holds_the_bluetooth_and_wifi_rows_and_the_bluetooth_list_holds_its_settings() {
    assert_eq!(
        WirelessRow::ALL.as_slice(),
        [WirelessRow::Bluetooth, WirelessRow::Wifi].as_slice()
    );
    assert_eq!(
        BluetoothRow::ALL.as_slice(),
        [
            BluetoothRow::Setting(Setting::RadioHost),
            BluetoothRow::Pair
        ]
        .as_slice()
    );
    assert!(
        Setting::BLUETOOTH
            .iter()
            .all(|setting| BluetoothRow::ALL.contains(&BluetoothRow::Setting(*setting)))
    );
    assert!(WirelessRow::ALL.len() <= SystemRows::MOST);
    assert!(BluetoothRow::ALL.len() <= SystemRows::MOST);
}

#[test]
fn a_row_names_its_place_and_its_neighbors_up_to_both_ends() {
    let plain = plain();
    assert!(plain.is_some());
    let Some(plain) = plain else { return };
    let rows = SystemRows::of(&plain, Radios::NONE, ReportHost::Present);
    assert_eq!(
        [SystemRow::Settings, SystemRow::Tools, SystemRow::Device].map(|row| rows.position(row)),
        [Some(0), Some(1), Some(2)]
    );
    assert_eq!(
        rows.beside(SystemRow::Settings, true),
        Some(SystemRow::Tools)
    );
    assert_eq!(rows.beside(SystemRow::Tools, true), Some(SystemRow::Device));
    assert_eq!(rows.beside(SystemRow::Device, true), None);
    assert_eq!(
        rows.beside(SystemRow::Device, false),
        Some(SystemRow::Tools)
    );
    assert_eq!(
        rows.beside(SystemRow::Tools, false),
        Some(SystemRow::Settings)
    );
    assert_eq!(rows.beside(SystemRow::Settings, false), None);
}

#[test]
fn the_settings_list_holds_the_display_group_and_each_setting_whose_home_it_is() {
    assert_eq!(
        SettingsRow::ALL,
        [
            SettingsRow::Display,
            SettingsRow::Setting(Setting::Haptics),
            SettingsRow::Setting(Setting::Sound)
        ]
    );
    for setting in Setting::ALL {
        assert_eq!(
            SettingsRow::ALL.contains(&SettingsRow::Setting(setting)),
            setting.home() == Home::Settings,
            "{setting:?}"
        );
    }
    assert!(SettingsRow::ALL.len() <= SystemRows::MOST);
}

#[test]
fn the_device_list_holds_the_battery_the_diagnostics_and_the_audio_microphones_and_program_pages() {
    assert_eq!(
        DeviceRow::ALL.as_slice(),
        [
            DeviceRow::Battery,
            DeviceRow::Diagnostics,
            DeviceRow::Audio,
            DeviceRow::Microphones,
            DeviceRow::Program
        ]
        .as_slice()
    );
    assert!(DeviceRow::ALL.len() <= SystemRows::MOST);
}

#[test]
fn the_diagnostics_list_holds_five_pages_or_fewer_and_every_other_page_has_a_row_elsewhere() {
    assert!(
        Sheet::LISTED.len() <= SystemRows::MOST,
        "the diagnostics list holds {} pages",
        Sheet::LISTED.len()
    );
    let unlisted: Vec<Sheet> = Sheet::ALL
        .into_iter()
        .filter(|page| !Sheet::LISTED.contains(page))
        .collect();
    assert_eq!(
        unlisted,
        [
            Sheet::Audio,
            Sheet::Microphones,
            Sheet::Program,
            Sheet::Wifi,
            Sheet::Gauges
        ],
        "the device list opens the first three pages, the wireless list the fourth, and the tool list the last one"
    );
    assert!(Sheet::LISTED.iter().all(|page| Sheet::ALL.contains(page)));
}

#[test]
fn the_tool_list_and_the_timers_list_hold_five_rows_or_fewer_and_reach_each_tool_once() {
    assert_eq!(
        ToolRow::ALL.as_slice(),
        [
            ToolRow::Tool(Tool::Clock),
            ToolRow::Timers,
            ToolRow::Tool(Tool::Alarm),
            ToolRow::Gauges
        ]
        .as_slice()
    );
    assert_eq!(
        Tool::TIMERS,
        [Tool::Countdown, Tool::Stopwatch, Tool::Focus]
    );
    for rows in [ToolRow::ALL.len(), Tool::TIMERS.len()] {
        assert!(rows <= SystemRows::MOST, "a list holds {rows} rows");
    }
    for tool in Tool::ALL {
        let ways = usize::from(ToolRow::ALL.contains(&ToolRow::Tool(tool)))
            + usize::from(Tool::TIMERS.contains(&tool));
        assert_eq!(ways, 1, "{tool:?}");
    }
}

#[test]
fn the_display_list_holds_five_rows_or_fewer() {
    assert!(
        Setting::DISPLAY.len() <= SystemRows::MOST,
        "the display list holds {} rows",
        Setting::DISPLAY.len()
    );
}

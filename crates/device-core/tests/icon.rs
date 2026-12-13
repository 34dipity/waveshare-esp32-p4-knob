use device_core::icon::Icon;

const RECORDED: [(Icon, u8); 40] = [
    (Icon::ArrowBack, 1),
    (Icon::BatteryFull, 2),
    (Icon::Bedtime, 3),
    (Icon::Bluetooth, 4),
    (Icon::Check, 5),
    (Icon::ContentCopy, 6),
    (Icon::ContentPaste, 7),
    (Icon::Info, 8),
    (Icon::Keyboard, 9),
    (Icon::LightMode, 10),
    (Icon::Lock, 11),
    (Icon::MicOff, 12),
    (Icon::PlayPause, 13),
    (Icon::Redo, 14),
    (Icon::ScreenRotation, 15),
    (Icon::SdCard, 38),
    (Icon::Settings, 16),
    (Icon::SwapVert, 17),
    (Icon::Timer, 18),
    (Icon::Undo, 19),
    (Icon::Usb, 20),
    (Icon::Vibration, 21),
    (Icon::VolumeUp, 22),
    (Icon::Wifi, 23),
    (Icon::SwapHoriz, 24),
    (Icon::Tab, 25),
    (Icon::ZoomIn, 26),
    (Icon::Apps, 27),
    (Icon::ContentCut, 28),
    (Icon::ArrowForward, 29),
    (Icon::KeyboardDoubleArrowLeft, 30),
    (Icon::KeyboardDoubleArrowRight, 31),
    (Icon::Build, 32),
    (Icon::HourglassTop, 33),
    (Icon::Schedule, 34),
    (Icon::Target, 35),
    (Icon::DisplaySettings, 36),
    (Icon::Alarm, 37),
    (Icon::Mic, 39),
    (Icon::Speed, 40),
];

#[test]
fn every_icon_keeps_the_code_that_stored_profiles_hold() {
    assert_eq!(RECORDED.len(), Icon::ALL.len());
    for (icon, code) in RECORDED {
        assert_eq!(icon.code(), code, "{icon:?}");
        assert_eq!(Icon::from_code(code), Some(icon), "{code}");
    }
    for icon in Icon::ALL {
        assert!(
            RECORDED.iter().any(|(recorded, _)| *recorded == icon),
            "{icon:?} has no recorded code"
        );
    }
}

#[test]
fn a_code_without_an_icon_names_none() {
    for code in 0..=u8::MAX {
        let recorded = RECORDED.iter().any(|(_, known)| *known == code);
        assert_eq!(Icon::from_code(code).is_some(), recorded, "{code}");
    }
}

#[test]
fn the_icon_list_holds_each_icon_once_in_the_order_of_their_names() {
    let names: Vec<&str> = Icon::ALL.iter().map(|icon| icon.name()).collect();
    assert!(
        names.is_sorted_by(|earlier, later| earlier < later),
        "{names:?}"
    );
}

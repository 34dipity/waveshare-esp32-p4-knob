use p4knob_bsp::console::{
    Command, CommandFault, HELP, LINE_CAPACITY, LineBuffer, LineFault, NETWORK_CAPACITY,
    PASSWORD_CAPACITY, SHORTEST_PASSWORD,
};

const PASSWORD: &str = "synthetic horse 9!";

fn lines(buffer: &mut LineBuffer, bytes: &[u8]) -> Vec<Result<String, LineFault>> {
    bytes
        .iter()
        .filter_map(|byte| buffer.push(*byte).map(|line| line.map(str::to_owned)))
        .collect()
}

fn ok(text: &str) -> Result<String, LineFault> {
    Ok(text.to_owned())
}

#[test]
fn a_line_end_completes_a_line() {
    let mut buffer = LineBuffer::new();
    assert_eq!(lines(&mut buffer, b"info"), []);
    assert_eq!(lines(&mut buffer, b"\n"), [ok("info")]);
    assert_eq!(
        lines(&mut buffer, b"wifi scan\rtimer\n"),
        [ok("wifi scan"), ok("timer")]
    );
    assert_eq!(lines(&mut buffer, b"info\r\n"), [ok("info"), ok("")]);
    assert_eq!(lines(&mut buffer, b"\n\n"), [ok(""), ok("")]);
}

#[test]
fn a_line_keeps_its_tabs_spaces_and_text_beyond_ascii() {
    let mut buffer = LineBuffer::new();
    let typed = "wifi join 居間の Wi-Fi \t pass word \n";
    assert_eq!(
        lines(&mut buffer, typed.as_bytes()),
        [ok("wifi join 居間の Wi-Fi \t pass word ")]
    );
}

#[test]
fn a_line_longer_than_the_buffer_is_dropped_whole() {
    let mut buffer = LineBuffer::new();
    let mut typed = vec![b'a'; LINE_CAPACITY];
    typed.push(b'\n');
    assert_eq!(lines(&mut buffer, &typed), [ok(&"a".repeat(LINE_CAPACITY))]);

    let mut typed = vec![b'a'; LINE_CAPACITY + 1];
    typed.push(b'\n');
    assert_eq!(lines(&mut buffer, &typed), [Err(LineFault::TooLong)]);
    let mut typed = vec![b'a'; 3 * LINE_CAPACITY];
    typed.extend_from_slice(b"\rinfo\n");
    assert_eq!(
        lines(&mut buffer, &typed),
        [Err(LineFault::TooLong), ok("info")]
    );
}

#[test]
fn a_line_that_is_not_text_is_dropped_whole() {
    let mut buffer = LineBuffer::new();
    assert_eq!(
        lines(&mut buffer, b"in\xFFfo\ninfo\n"),
        [Err(LineFault::NotText), ok("info")]
    );
    assert_eq!(lines(&mut buffer, b"\xE5\xB1\n"), [Err(LineFault::NotText)]);
}

#[test]
fn a_line_with_a_control_character_is_dropped_whole() {
    let mut buffer = LineBuffer::new();
    for control in (0x00..0x20).chain([0x7F]) {
        if b"\t\n\r".contains(&control) {
            continue;
        }
        assert_eq!(
            lines(&mut buffer, &[b'i', b'n', control, b'f', b'o', b'\n']),
            [Err(LineFault::Control)],
            "{control:#04x}"
        );
    }
    assert_eq!(lines(&mut buffer, b"info\n"), [ok("info")]);
    let mut typed = vec![b'a'; LINE_CAPACITY + 1];
    typed.extend_from_slice(b"\x08\n");
    assert_eq!(lines(&mut buffer, &typed), [Err(LineFault::TooLong)]);
}

#[test]
fn the_debug_form_of_a_line_buffer_shows_no_typed_byte() {
    let mut buffer = LineBuffer::new();
    assert_eq!(
        lines(
            &mut buffer,
            format!("wifi join home\t{PASSWORD}").as_bytes()
        ),
        []
    );
    let shown = format!("{buffer:?}");
    let digits: Vec<String> = PASSWORD.bytes().map(|byte| byte.to_string()).collect();
    assert!(!shown.contains(PASSWORD), "{shown}");
    assert!(!shown.contains(&digits.join(", ")), "{shown}");
    assert!(!shown.contains(&digits[..4].join(", ")), "{shown}");
    assert!(shown.contains("LineBuffer"), "{shown}");
}

#[test]
fn every_plain_command_has_one_spelling() {
    let commands = [
        ("", Command::Empty),
        ("info", Command::Info),
        ("timer", Command::Timer),
        ("restart", Command::Restart),
        ("i2c probe", Command::BusProbe),
        ("usb status", Command::UsbStatus),
        ("display probe", Command::DisplayProbe),
        ("card info", Command::CardInfo),
        ("audio clock", Command::AudioClock),
        ("ota slots", Command::OtaSlots),
        ("radio init", Command::RadioInit),
        ("wifi scan", Command::WifiScan),
        ("sntp sync", Command::SntpSync),
        ("bt scan", Command::BluetoothScan),
        ("ble hid", Command::LowEnergyHid),
        ("bt hid", Command::ClassicHid),
    ];
    for (line, command) in commands {
        assert_eq!(Command::parse(line), Ok(command), "{line}");
        assert_eq!(
            Command::parse(&format!("  {line} \t")),
            Ok(command),
            "{line}"
        );
        if !line.is_empty() {
            assert!(HELP.contains(line), "{line}");
            assert_eq!(
                Command::parse(&format!("{line}x")),
                Err(CommandFault::Unknown),
                "{line}"
            );
            assert_eq!(
                Command::parse(&line.to_uppercase()),
                Err(CommandFault::Unknown),
                "{line}"
            );
        }
    }
    assert_eq!(Command::parse("help"), Err(CommandFault::Unknown));
    assert_eq!(Command::parse("wifi"), Err(CommandFault::Unknown));
    assert_eq!(Command::parse("wifi join"), Err(CommandFault::Unknown));
    assert_eq!(Command::parse("mqtt"), Err(CommandFault::Unknown));
}

fn joined(line: &str) -> Result<(String, String), CommandFault> {
    if let Command::WifiJoin { network, password } = Command::parse(line)? {
        Ok((network.to_owned(), password.reveal().to_owned()))
    } else {
        Err(CommandFault::Unknown)
    }
}

fn pair(network: &str, password: &str) -> Result<(String, String), CommandFault> {
    Ok((network.to_owned(), password.to_owned()))
}

#[test]
fn a_join_passes_the_network_and_the_password_unchanged() {
    assert_eq!(
        joined(&format!("wifi join home\t{PASSWORD}")),
        pair("home", PASSWORD)
    );
    assert_eq!(
        joined("  wifi join  Home Network \t pass word  "),
        pair(" Home Network ", " pass word  ")
    );
    assert_eq!(
        joined("wifi join 居間\tp@ss\"w'ord\\ #1"),
        pair("居間", "p@ss\"w'ord\\ #1")
    );
    assert_eq!(
        joined("wifi join home\ttab\tinside"),
        pair("home", "tab\tinside")
    );
}

#[test]
fn a_join_without_a_password_names_an_open_network() {
    assert_eq!(joined("wifi join cafe"), pair("cafe", ""));
    assert_eq!(joined("wifi join cafe\t"), pair("cafe", ""));
    assert_eq!(joined("wifi join cafe "), pair("cafe ", ""));
}

#[test]
fn a_join_checks_the_lengths_of_its_parts() {
    let network = "n".repeat(NETWORK_CAPACITY);
    let password = "p".repeat(PASSWORD_CAPACITY);
    assert_eq!(
        joined(&format!("wifi join {network}\t{password}")),
        pair(&network, &password)
    );
    assert_eq!(
        joined(&format!("wifi join {network}n\t{password}")),
        Err(CommandFault::Network)
    );
    assert_eq!(
        joined(&format!("wifi join \t{password}")),
        Err(CommandFault::Network)
    );
    assert_eq!(joined("wifi join "), Err(CommandFault::Network));
    assert_eq!(
        joined(&format!("wifi join {network}\t{password}p")),
        Err(CommandFault::Password)
    );
    let shortest = "p".repeat(SHORTEST_PASSWORD);
    assert_eq!(
        joined(&format!("wifi join home\t{shortest}")),
        pair("home", &shortest)
    );
    assert_eq!(
        joined(&format!("wifi join home\t{}", &shortest[1..])),
        Err(CommandFault::Password)
    );
    assert_eq!(joined("wifi join home\tp"), Err(CommandFault::Password));
    assert_eq!(
        joined(&format!("wifi join {}\t{password}", "居".repeat(11))),
        Err(CommandFault::Network)
    );
    assert_eq!(
        joined(&format!("wifi join {}\t{password}", "居".repeat(10))),
        pair(&"居".repeat(10), &password)
    );
}

#[test]
fn a_broker_address_passes_unchanged_without_its_outer_spaces() {
    let address = format!("mqtts://desk:{PASSWORD}@broker.example:8883");
    let line = format!("mqtt  {address} ");
    let parsed = Command::parse(&line);
    assert!(
        matches!(parsed, Ok(Command::Broker(secret)) if secret.reveal() == address),
        "the broker address changed"
    );
    assert_eq!(Command::parse("mqtt "), Err(CommandFault::Broker));
    assert_eq!(Command::parse("mqtt   "), Err(CommandFault::Broker));
}

#[test]
fn the_debug_form_of_a_command_hides_each_secret() {
    let line = format!("wifi join home\t{PASSWORD}");
    let command = Command::parse(&line);
    let shown = format!("{command:?}");
    assert!(shown.contains("home"), "{shown}");
    assert!(!shown.contains(PASSWORD), "{shown}");
    assert!(!shown.contains("synthetic"), "{shown}");

    let line = format!("mqtt mqtts://desk:{PASSWORD}@broker.example");
    let shown = format!("{:?}", Command::parse(&line));
    assert!(shown.contains("Broker"), "{shown}");
    assert!(!shown.contains(PASSWORD), "{shown}");
    assert!(!shown.contains("broker.example"), "{shown}");

    let long = format!("wifi join home\t{}", PASSWORD.repeat(4));
    let shown = format!("{:?}", Command::parse(&long));
    assert_eq!(shown, "Err(Password)");
}

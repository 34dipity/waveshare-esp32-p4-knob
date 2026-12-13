use core::num::NonZeroU16;
use device_core::{
    broker::{self, AddressFault, Broker, Host, HostFault, PortFault, Secret, SecretFault},
    console::{Command, CommandFault, LINE_CAPACITY, LineBuffer, LineFault, Reply},
    diagnostics::{LinkCounters, TimeSync, WifiReading},
    mqtt::ClientPhase,
    wifi::{Credentials, Lengths, Passphrase, PassphraseFault, Ssid, SsidFault, Station},
};

fn protected(name: &str, passphrase: &str) -> Option<Command> {
    Some(Command::WifiJoin(Credentials::protected(
        Ssid::new(name.as_bytes()).ok()?,
        Passphrase::new(passphrase.as_bytes()).ok()?,
    )))
}

fn open(name: &str) -> Option<Command> {
    Some(Command::WifiJoin(Credentials::open(
        Ssid::new(name.as_bytes()).ok()?,
    )))
}

fn parses_as(line: &str, join: Option<Command>, note: &str) {
    assert!(join.is_some(), "the fixture of {note} is valid");
    assert_eq!(Command::parse(line).ok(), join, "{note}");
}

#[test]
fn every_plain_command_has_one_spelling() {
    for (line, command) in [
        ("", Command::Empty),
        ("   ", Command::Empty),
        ("help", Command::Help),
        ("info", Command::Info),
        ("wifi status", Command::WifiStatus),
        ("wifi forget", Command::WifiForget),
        ("  wifi status  ", Command::WifiStatus),
        ("broker forget", Command::BrokerForget),
        ("broker status", Command::BrokerStatus),
    ] {
        assert_eq!(Command::parse(line), Ok(command), "{line:?}");
    }
    for line in [
        "Help",
        "wifi",
        "wifi statuses",
        "restart",
        "wifi forget now",
        "broker",
        "brokers forget",
    ] {
        assert_eq!(Command::parse(line), Err(CommandFault::Unknown), "{line:?}");
    }
}

#[test]
fn a_join_takes_the_name_and_the_passphrase_that_a_tab_separates() {
    parses_as(
        "wifi join home net\tcorrect horse battery",
        protected("home net", "correct horse battery"),
        "a protected network",
    );
    parses_as(
        "wifi join cafe",
        open("cafe"),
        "a join without a tab, which names an open network",
    );
    parses_as(
        "wifi join home\t  spaced out ",
        protected("home", "  spaced out "),
        "a passphrase that keeps its spaces",
    );
}

#[test]
fn a_join_refuses_a_name_or_a_passphrase_that_the_core_refuses() {
    assert_eq!(
        Command::parse("wifi join \tsecret-passphrase"),
        Err(CommandFault::Name(SsidFault::Empty))
    );
    assert_eq!(
        Command::parse("wifi join abcdefghijklmnopqrstuvwxyz0123456"),
        Err(CommandFault::Name(SsidFault::Long))
    );
    assert_eq!(
        Command::parse("wifi join home\tshort"),
        Err(CommandFault::Passphrase(PassphraseFault::Short))
    );
    assert_eq!(
        Command::parse("wifi join home\t"),
        Err(CommandFault::Passphrase(PassphraseFault::Short)),
        "a tab without a passphrase names no open network"
    );
}

fn kept_broker(
    host: &str,
    port: u16,
    user: Option<&str>,
    password: Option<&str>,
) -> Option<Command> {
    let host = Host::new(host.as_bytes()).ok()?;
    let port = NonZeroU16::new(port)?;
    let secret = |text: &str| Secret::new(text.as_bytes()).ok();
    Some(Command::BrokerKeep(match (user, password) {
        (None, _) => Broker::anonymous(host, port),
        (Some(user), None) => Broker::with_user(host, port, secret(user)?),
        (Some(user), Some(password)) => {
            Broker::with_login(host, port, secret(user)?, secret(password)?)
        }
    }))
}

#[test]
fn a_broker_takes_an_address_with_a_user_and_a_password_that_tabs_separate() {
    parses_as(
        "broker homeassistant.local",
        kept_broker("homeassistant.local", broker::DEFAULT_PORT, None, None),
        "an address without a port or a user",
    );
    parses_as(
        "broker 10.0.0.2:8883\tknob",
        kept_broker("10.0.0.2", 8883, Some("knob"), None),
        "a user without a password",
    );
    parses_as(
        "broker  mqtt.local:1884 \tknob user\t correct horse ",
        kept_broker(
            "mqtt.local",
            1884,
            Some("knob user"),
            Some(" correct horse "),
        ),
        "an address between spaces, with a user and a password that keep theirs",
    );
    let longest = format!(
        "broker {}.{}:65535\t{}\t{}",
        "h".repeat(31),
        "h".repeat(32),
        "u".repeat(64),
        "p".repeat(64)
    );
    assert!(longest.len() <= LINE_CAPACITY, "{}", longest.len());
    assert!(
        matches!(Command::parse(&longest), Ok(Command::BrokerKeep(_))),
        "the longest broker line fits a console line"
    );
}

#[test]
fn a_broker_refuses_an_address_a_user_or_a_password_that_the_core_refuses() {
    for (line, fault) in [
        (
            "broker host_name",
            CommandFault::Address(AddressFault::Host(HostFault::Character)),
        ),
        (
            "broker \tknob",
            CommandFault::Address(AddressFault::Host(HostFault::Empty)),
        ),
        (
            "broker host:0",
            CommandFault::Address(AddressFault::Port(PortFault::Zero)),
        ),
        ("broker host\t", CommandFault::User(SecretFault::Empty)),
        (
            "broker host\tknob\t",
            CommandFault::Password(SecretFault::Empty),
        ),
        (
            "broker host\tknob\tpass\tword",
            CommandFault::Password(SecretFault::Character),
        ),
    ] {
        assert_eq!(Command::parse(line), Err(fault), "{line:?}");
    }
}

#[test]
fn no_debug_form_and_no_reply_shows_the_host_the_user_or_the_password_of_a_broker() {
    let command = Command::parse("broker secret-host.example\thidden-user\thidden-password");
    let shown = format!("{command:?}");
    let Ok(Command::BrokerKeep(kept)) = command else {
        unreachable!("the line names a broker that the core accepts: {shown}");
    };
    let reply = Reply::BrokerKept(kept.lengths()).to_string();
    for word in ["secret-host", "hidden-user", "hidden-password"] {
        assert!(!shown.contains(word), "{shown}");
        assert!(!reply.contains(word), "{reply}");
    }
}

#[test]
fn no_debug_form_and_no_reply_shows_a_byte_of_a_passphrase() {
    let line = "wifi join home\tcorrect horse battery";
    let command = Command::parse(line);
    assert!(
        !format!("{command:?}").contains("correct horse"),
        "{command:?}"
    );
    if let Ok(Command::WifiJoin(credentials)) = command {
        let kept = Reply::Kept(credentials.lengths()).to_string();
        assert!(!kept.contains("correct"), "{kept}");
        assert!(!kept.contains("home"), "{kept}");
    }
}

#[test]
fn each_reply_names_its_outcome_on_one_line() {
    for (reply, text) in [
        (
            Reply::Kept(Lengths {
                ssid: 4,
                passphrase: Some(21),
            }),
            "console wifi kept name=4 passphrase=21",
        ),
        (
            Reply::Kept(Lengths {
                ssid: 4,
                passphrase: None,
            }),
            "console wifi kept name=4 passphrase=open",
        ),
        (Reply::Forgotten, "console wifi forgot"),
        (Reply::StoreRefused, "console wifi store refused"),
        (
            Reply::Status(WifiReading {
                station: Station::Waiting { failures: 3 },
                time: TimeSync::Failed,
            }),
            "console wifi state=waiting failures=3 time=failed",
        ),
        (
            Reply::Status(WifiReading::START),
            "console wifi state=unset failures=0 time=unsynced",
        ),
        (
            Reply::Info {
                version: "0.1.0",
                slot: 2,
                link: LinkCounters {
                    frames: 12,
                    refused: 1,
                    departures: 3,
                },
                wifi: WifiReading {
                    station: Station::Up { failures: 2 },
                    time: TimeSync::Synced,
                },
            },
            "console info version=0.1.0 slot=2 frames=12 refused=1 departures=3 wifi=up time=synced",
        ),
        (
            Reply::Refused(CommandFault::Unknown),
            "console unknown command, and help lists the commands",
        ),
        (
            Reply::Refused(CommandFault::Name(SsidFault::Zero)),
            "console wifi refused the name: zero octet",
        ),
        (
            Reply::Refused(CommandFault::Passphrase(PassphraseFault::Character)),
            "console wifi refused the passphrase: character outside 32 to 126",
        ),
        (
            Reply::Dropped(LineFault::TooLong),
            "console line dropped: too long",
        ),
        (
            Reply::BrokerKept(broker::Lengths {
                host: 19,
                port: 1883,
                user: Some(4),
                password: Some(15),
            }),
            "console broker kept host=19 port=1883 user=4 password=15",
        ),
        (
            Reply::BrokerKept(broker::Lengths {
                host: 8,
                port: 8883,
                user: None,
                password: None,
            }),
            "console broker kept host=8 port=8883 user=none password=none",
        ),
        (Reply::BrokerForgotten, "console broker forgot"),
        (
            Reply::BrokerStatus(ClientPhase::Unset),
            "console broker state=unset",
        ),
        (
            Reply::BrokerStatus(ClientPhase::Parked),
            "console broker state=waiting",
        ),
        (
            Reply::BrokerStatus(ClientPhase::Connecting),
            "console broker state=connecting",
        ),
        (
            Reply::BrokerStatus(ClientPhase::Connected),
            "console broker state=connected",
        ),
        (Reply::BrokerStoreRefused, "console broker store refused"),
        (
            Reply::Refused(CommandFault::Address(AddressFault::Host(HostFault::Label))),
            "console broker refused the host: label that is empty, longer than 63 characters, or starts or ends with a hyphen",
        ),
        (
            Reply::Refused(CommandFault::Address(AddressFault::Port(PortFault::Large))),
            "console broker refused the port: larger than 65535",
        ),
        (
            Reply::Refused(CommandFault::User(SecretFault::Long)),
            "console broker refused the user: longer than 64 characters",
        ),
        (
            Reply::Refused(CommandFault::Password(SecretFault::Character)),
            "console broker refused the password: character outside 32 to 126",
        ),
        (
            Reply::Help,
            "console commands: help, info, wifi join NAME<TAB>PASSPHRASE, wifi join NAME, wifi forget, wifi status, broker HOST[:PORT][<TAB>USER[<TAB>PASSWORD]], broker forget, broker status",
        ),
    ] {
        let shown = reply.to_string();
        assert_eq!(shown, text);
        assert!(!shown.contains('\n'), "{shown}");
    }
}

#[test]
fn a_fed_line_reaches_its_handler_and_leaves_no_byte_behind() {
    let mut buffer = LineBuffer::new();
    let mut handled = Vec::new();
    for &byte in b"wifi join home\tcorrect horse battery\ninfo\n" {
        if let Some(length) = buffer.feed(byte, |line| line.map(str::len)) {
            handled.push(length);
            assert!(buffer.is_blank(), "a handled line leaves no typed byte");
        }
    }
    assert_eq!(handled, [Ok(36), Ok(4)]);
}

#[test]
fn a_wiped_buffer_holds_no_byte_of_its_last_line() {
    let mut buffer = LineBuffer::new();
    let mut completed = None;
    for &byte in b"wifi join home\tcorrect horse battery\n" {
        if let Some(line) = buffer.push(byte) {
            completed = Some(line.map(str::len));
        }
    }
    assert_eq!(completed, Some(Ok(36)));
    assert!(!buffer.is_blank(), "a completed line stays in the buffer");
    buffer.wipe();
    assert!(buffer.is_blank(), "the wipe leaves no typed byte");
}

#[test]
fn the_debug_form_of_a_line_shows_its_length_and_no_typed_byte() {
    let mut buffer = LineBuffer::new();
    for &byte in b"wifi join home\tsecret" {
        assert_eq!(buffer.push(byte), None);
    }
    assert_eq!(
        format!("{buffer:?}"),
        "LineBuffer { length: 21, fault: None, .. }"
    );
}

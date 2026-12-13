use core::num::NonZeroU16;
use device_core::{
    broker::{
        self, AddressFault, Broker, DEFAULT_PORT, Host, HostFault, Lengths, MAGIC, PortFault,
        RECORD_CAPACITY, Secret, SecretFault, address,
    },
    record::{RecordFault, crc32},
    wifi::{self, Credentials, Ssid},
};

fn host(text: &str) -> Host {
    Host::new(text.as_bytes()).unwrap_or_else(|fault| unreachable!("{text:?}: {fault:?}"))
}

fn secret(text: &str) -> Secret {
    Secret::new(text.as_bytes()).unwrap_or_else(|fault| unreachable!("{text:?}: {fault:?}"))
}

fn port(number: u16) -> NonZeroU16 {
    NonZeroU16::new(number).unwrap_or(NonZeroU16::MIN)
}

fn encoded(broker: &Broker) -> Result<Vec<u8>, RecordFault> {
    let mut out = [0; RECORD_CAPACITY];
    let length = broker::encode(broker, &mut out)?;
    Ok(out.get(..length).unwrap_or_default().to_vec())
}

#[test]
fn a_host_takes_names_and_addresses_of_letters_digits_hyphens_and_dots() {
    let longest_label = "a".repeat(63);
    let longest = format!("{}.{}", "b".repeat(31), "c".repeat(32));
    for text in [
        "homeassistant.local",
        "192.168.1.10",
        "a",
        "mqtt-broker.home.arpa",
        "0",
        longest_label.as_str(),
        longest.as_str(),
    ] {
        assert_eq!(
            Host::new(text.as_bytes()).map(|kept| kept.length()),
            Ok(u8::try_from(text.len()).unwrap_or(0)),
            "{text:?}"
        );
    }
}

#[test]
fn a_host_refuses_an_empty_name_a_long_name_and_each_text_outside_its_rule() {
    let long = format!("{}.{}", "b".repeat(32), "c".repeat(32));
    let long_label = "a".repeat(64);
    let cases: [(&[u8], HostFault); 13] = [
        (b"", HostFault::Empty),
        (long.as_bytes(), HostFault::Long),
        (long_label.as_bytes(), HostFault::Label),
        (b"host_name", HostFault::Character),
        (b"host name", HostFault::Character),
        (b"host:1883", HostFault::Character),
        ("ホスト".as_bytes(), HostFault::Character),
        (b"-host", HostFault::Label),
        (b"host-", HostFault::Label),
        (b"a..b", HostFault::Label),
        (b".a", HostFault::Label),
        (b"a.", HostFault::Label),
        (b"a.-b.c", HostFault::Label),
    ];
    for (text, fault) in cases {
        assert_eq!(
            Host::new(text).map(|kept| kept.length()),
            Err(fault),
            "{text:?}"
        );
    }
}

#[test]
fn an_address_takes_a_host_with_an_optional_port_from_1_to_65535() {
    let read = |text: &str| address(text).map(|(kept, port)| (kept.length(), port.get()));
    assert_eq!(read("broker.local"), Ok((12, DEFAULT_PORT)));
    assert_eq!(DEFAULT_PORT, 1883);
    assert_eq!(read("broker.local:1"), Ok((12, 1)));
    assert_eq!(read("10.0.0.2:65535"), Ok((8, 65535)));
    assert_eq!(read("10.0.0.2:08883"), Ok((8, 8883)));
    let cases: [(&str, AddressFault); 9] = [
        ("broker:", AddressFault::Port(PortFault::Digits)),
        ("broker:x", AddressFault::Port(PortFault::Digits)),
        ("broker:+1", AddressFault::Port(PortFault::Digits)),
        ("broker:-1", AddressFault::Port(PortFault::Digits)),
        ("broker:18 83", AddressFault::Port(PortFault::Digits)),
        ("broker:0", AddressFault::Port(PortFault::Zero)),
        ("broker:65536", AddressFault::Port(PortFault::Large)),
        (":1883", AddressFault::Host(HostFault::Empty)),
        ("broker:1883:1", AddressFault::Port(PortFault::Digits)),
    ];
    for (text, fault) in cases {
        assert_eq!(read(text), Err(fault), "{text:?}");
    }
}

#[test]
fn a_user_and_a_password_take_1_to_64_characters_from_32_to_126() {
    let longest = "~".repeat(64);
    for text in [" ", "a", "mqtt user", longest.as_str()] {
        assert_eq!(
            Secret::new(text.as_bytes()).map(|kept| kept.length()),
            Ok(u8::try_from(text.len()).unwrap_or(0)),
            "{text:?}"
        );
    }
    let long = "a".repeat(65);
    let cases: [(&[u8], SecretFault); 6] = [
        (b"", SecretFault::Empty),
        (long.as_bytes(), SecretFault::Long),
        (b"tab\there", SecretFault::Character),
        (b"bell\x07", SecretFault::Character),
        (b"\x7f", SecretFault::Character),
        ("pässword".as_bytes(), SecretFault::Character),
    ];
    for (text, fault) in cases {
        assert_eq!(
            Secret::new(text).map(|kept| kept.length()),
            Err(fault),
            "{text:?}"
        );
    }
}

fn longest_host() -> String {
    format!("{}.{}", "h".repeat(31), "h".repeat(32))
}

#[test]
fn a_broker_record_keeps_each_field_through_its_encoder_and_decoder() -> Result<(), RecordFault> {
    let brokers = [
        Broker::anonymous(host("broker.local"), port(1883)),
        Broker::with_user(host("10.0.0.2"), port(8883), secret("knob")),
        Broker::with_login(
            host(&longest_host()),
            port(65535),
            secret(&"u".repeat(64)),
            secret(&"p".repeat(64)),
        ),
    ];
    for kept in &brokers {
        let record = encoded(kept)?;
        assert!(record.starts_with(&MAGIC));
        assert!(record.len() <= RECORD_CAPACITY);
        assert_eq!(broker::decode(&record).as_ref(), Ok(kept));
    }
    let [anonymous, user, login] = &brokers;
    let revealed = login.reveal();
    assert_eq!(revealed.host, longest_host());
    assert_eq!(revealed.port, 65535);
    assert_eq!(revealed.user, Some("u".repeat(64).as_str()));
    assert_eq!(revealed.password, Some("p".repeat(64).as_str()));
    assert_eq!(user.reveal().password, None);
    assert_eq!(anonymous.reveal().user, None);
    assert_eq!(
        user.lengths(),
        Lengths {
            host: 8,
            port: 8883,
            user: Some(4),
            password: None,
        }
    );
    assert_eq!(
        encoded(login).map(|record| record.len()),
        Ok(RECORD_CAPACITY),
        "the longest fields fill the capacity"
    );
    Ok(())
}

fn sealed(parts: &[&[u8]]) -> Vec<u8> {
    let body = parts.concat();
    let mut record = Vec::from(MAGIC);
    record.push(broker::FORMAT);
    record.extend(u16::try_from(body.len()).unwrap_or(u16::MAX).to_le_bytes());
    record.extend(body);
    let check = crc32(record.get(MAGIC.len()..).unwrap_or_default());
    record.extend(check.to_le_bytes());
    record
}

#[test]
fn a_broker_record_refuses_a_damaged_envelope_and_each_field_outside_its_rule()
-> Result<(), RecordFault> {
    let good = sealed(&[&[4], b"host", &1883_u16.to_le_bytes(), &[0]]);
    assert!(
        broker::decode(&good).is_ok(),
        "the sealed test record holds"
    );
    let mut damaged = good.clone();
    if let Some(byte) = damaged.get_mut(9) {
        *byte ^= 0x01;
    }
    let mut credentials = [0; wifi::RECORD_CAPACITY];
    let network = Ssid::new(b"network").map_err(|_| RecordFault::Text)?;
    let length = wifi::encode(&Credentials::open(network), &mut credentials)?;
    let cases: [(Vec<u8>, RecordFault); 11] = [
        (Vec::new(), RecordFault::Truncated),
        (damaged, RecordFault::Checksum),
        (
            credentials.get(..length).unwrap_or_default().to_vec(),
            RecordFault::Magic,
        ),
        (
            sealed(&[&[0], &1883_u16.to_le_bytes(), &[0]]),
            RecordFault::Capacity,
        ),
        (
            sealed(&[&[4], b"ho_t", &1883_u16.to_le_bytes(), &[0]]),
            RecordFault::Text,
        ),
        (
            sealed(&[&[4], b"host", &0_u16.to_le_bytes(), &[0]]),
            RecordFault::Usage,
        ),
        (
            sealed(&[&[4], b"host", &1883_u16.to_le_bytes(), &[3]]),
            RecordFault::Tag(3),
        ),
        (
            sealed(&[&[4], b"host", &1883_u16.to_le_bytes(), &[1, 0]]),
            RecordFault::Capacity,
        ),
        (
            sealed(&[
                &[4],
                b"host",
                &1883_u16.to_le_bytes(),
                &[2, 1, b'u', 1, 0x7f],
            ]),
            RecordFault::Text,
        ),
        (
            sealed(&[&[4], b"host", &1883_u16.to_le_bytes(), &[0, 0]]),
            RecordFault::Leftover,
        ),
        (
            sealed(&[&[4], b"host", &1883_u16.to_le_bytes()]),
            RecordFault::Truncated,
        ),
    ];
    for (record, fault) in cases {
        assert_eq!(broker::decode(&record).err(), Some(fault), "{record:?}");
    }
    Ok(())
}

#[test]
fn no_debug_form_shows_the_host_the_user_or_the_password() {
    let kept = Broker::with_login(
        host("secret-host.example"),
        port(1883),
        secret("hidden-user"),
        secret("hidden-password"),
    );
    let shown = format!(
        "{kept:?} {:?} {:?} {:?}",
        host("secret-host.example"),
        secret("hidden-user"),
        kept.lengths()
    );
    for word in ["secret-host", "hidden-user", "hidden-password"] {
        assert!(!shown.contains(word), "{shown}");
    }
    assert!(shown.contains("19"), "the debug form shows the host length");
    assert_eq!(
        format!("{:?}", host("secret-host.example")),
        "Host { length: 19, .. }"
    );
    assert_eq!(
        format!("{:?}", secret("hidden-user")),
        "Secret { length: 11, .. }"
    );
    assert_eq!(
        format!("{kept:?}"),
        "Broker { host: Host { length: 19, .. }, port: 1883, user: Some(Secret { length: 11, .. }), password: Some(Secret { length: 15, .. }) }"
    );
}

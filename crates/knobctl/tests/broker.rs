use core::num::NonZeroU16;
use device_core::broker::{AddressFault, Broker, Host, HostFault, PortFault, Secret, SecretFault};
use knobctl::broker::{BrokerFault, Request, request};
use std::io::{self, BufRead, Read};

const PASSWORD: &[u8] = b"synthetic broker 7?";

struct Broken;

impl Read for Broken {
    fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("the input broke"))
    }
}

impl BufRead for Broken {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        Err(io::Error::other("the input broke"))
    }

    fn consume(&mut self, _amount: usize) {}
}

fn host() -> Host {
    Host::new(b"broker.home")
        .unwrap_or_else(|fault| unreachable!("the test host passes: {fault:?}"))
}

fn port(number: u16) -> NonZeroU16 {
    NonZeroU16::new(number).unwrap_or(NonZeroU16::MIN)
}

fn secret(bytes: &[u8]) -> Secret {
    Secret::new(bytes).unwrap_or_else(|fault| unreachable!("the test secrets pass: {fault:?}"))
}

#[test]
fn an_address_alone_keeps_a_broker_without_a_user_and_leaves_the_input_unread() {
    assert_eq!(
        request(&["broker.home"], Broken),
        Ok(Request::Keep(Broker::anonymous(host(), port(1883))))
    );
    assert_eq!(
        request(&["broker.home:8883"], Broken),
        Ok(Request::Keep(Broker::anonymous(host(), port(8883))))
    );
    assert_eq!(request(&["--forget"], Broken), Ok(Request::Forget));
    assert_eq!(
        request(&["broker.home", "--user", "knob", "--no-password"], Broken),
        Ok(Request::Keep(Broker::with_user(
            host(),
            port(1883),
            secret(b"knob")
        ))),
        "a user without a password leaves the input unread too"
    );
}

#[test]
fn a_user_takes_its_password_from_the_first_line_of_the_input() {
    for input in [
        "synthetic broker 7?\n",
        "synthetic broker 7?\r\n",
        "synthetic broker 7?",
        "synthetic broker 7?\nsecond line\n",
    ] {
        assert_eq!(
            request(&["broker.home:1884", "--user", "knob"], input.as_bytes()),
            Ok(Request::Keep(Broker::with_login(
                host(),
                port(1884),
                secret(b"knob"),
                secret(PASSWORD)
            ))),
            "{input:?}"
        );
    }
}

#[test]
fn words_outside_the_four_forms_are_a_fault_of_use() {
    let cases: [&[&str]; 9] = [
        &[],
        &["--forget", "broker.home"],
        &["broker.home", "more"],
        &["broker.home", "--user"],
        &["broker.home", "--no-password"],
        &["broker.home", "--user", "knob", "more"],
        &["--user", "knob"],
        &["--help"],
        &["broker.home", "--no-password", "--user", "knob"],
    ];
    for words in cases {
        assert_eq!(request(words, Broken), Err(BrokerFault::Usage), "{words:?}");
    }
}

#[test]
fn an_address_or_a_user_that_the_core_refuses_fails_before_the_input() {
    assert_eq!(
        request(&["broker_home"], Broken),
        Err(BrokerFault::Address(AddressFault::Host(
            HostFault::Character
        )))
    );
    assert_eq!(
        request(&["broker.home:0", "--user", "knob"], Broken),
        Err(BrokerFault::Address(AddressFault::Port(PortFault::Zero)))
    );
    let long = "u".repeat(65);
    assert_eq!(
        request(&["broker.home", "--user", &long], Broken),
        Err(BrokerFault::User(SecretFault::Long))
    );
}

#[test]
fn an_input_without_a_password_or_with_one_that_the_core_refuses_fails() {
    for input in ["", "\n", "\r\n"] {
        assert_eq!(
            request(&["broker.home", "--user", "knob"], input.as_bytes()),
            Err(BrokerFault::NoPassword),
            "{input:?}"
        );
    }
    assert_eq!(
        request(&["broker.home", "--user", "knob"], Broken),
        Err(BrokerFault::Input(io::ErrorKind::Other))
    );
    let long = [b'p'; 65];
    for (input, expected, length) in [
        (&long[..], SecretFault::Long, 65),
        (&b"synthetic\x7Fbroker\n"[..], SecretFault::Character, 16),
    ] {
        assert_eq!(
            request(&["broker.home", "--user", "knob"], input),
            Err(BrokerFault::Password {
                fault: expected,
                length
            }),
            "{expected:?}"
        );
    }
}

#[test]
fn no_fault_names_a_byte_of_the_password() {
    let input = b"synthetic\x7Fbroker\n";
    let refused = request(&["broker.home", "--user", "knob"], &input[..]);
    let shown = format!("{refused:?}");
    let told = refused
        .err()
        .map(|fault| fault.to_string())
        .unwrap_or_default();
    for text in [shown, told] {
        assert!(!text.contains("synthetic"), "{text}");
        assert!(!text.contains("broker.home"), "{text}");
    }
}

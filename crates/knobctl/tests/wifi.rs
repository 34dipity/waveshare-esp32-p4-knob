use device_core::wifi::{Credentials, Passphrase, PassphraseFault, Ssid, SsidFault};
use knobctl::wifi::{Request, WifiFault, request};
use std::io::{self, BufRead, Read};

const NETWORK: &str = "synthetic-net";
const PASSPHRASE: &[u8] = b"synthetic horse 9!";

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

fn ssid(name: &str) -> Ssid {
    Ssid::new(name.as_bytes())
        .unwrap_or_else(|fault| unreachable!("test names are valid: {fault:?}"))
}

fn protected(passphrase: &[u8]) -> Request {
    let passphrase = Passphrase::new(passphrase)
        .unwrap_or_else(|fault| unreachable!("test passphrases are valid: {fault:?}"));
    Request::Keep(Credentials::protected(ssid(NETWORK), passphrase))
}

#[test]
fn a_network_takes_its_passphrase_from_the_first_line_of_the_input() {
    for input in [
        "synthetic horse 9!\n",
        "synthetic horse 9!\r\n",
        "synthetic horse 9!",
        "synthetic horse 9!\nsecond line\n",
    ] {
        assert_eq!(
            request(&[NETWORK], input.as_bytes()),
            Ok(protected(PASSPHRASE)),
            "{input:?}"
        );
    }
    assert_eq!(
        request(&[NETWORK], &b"  synthetic horse 9! \r\n"[..]),
        Ok(protected(b"  synthetic horse 9! ")),
        "the spaces at both ends belong to the passphrase"
    );
    let key = [b'a'; 64];
    assert_eq!(
        request(&[NETWORK], [&key[..], b"\n"].concat().as_slice()),
        Ok(protected(&key))
    );
}

#[test]
fn an_open_network_and_a_forget_leave_the_input_unread() {
    assert_eq!(
        request(&["--open", NETWORK], Broken),
        Ok(Request::Keep(Credentials::open(ssid(NETWORK))))
    );
    assert_eq!(request(&["--forget"], Broken), Ok(Request::Forget));
}

#[test]
fn words_outside_the_three_forms_are_a_fault_of_use() {
    let cases: [&[&str]; 7] = [
        &[],
        &["--open"],
        &["--forget", NETWORK],
        &[NETWORK, "more"],
        &["--open", NETWORK, "more"],
        &["--help"],
        &["--forget", "--open"],
    ];
    for words in cases {
        assert_eq!(request(words, Broken), Err(WifiFault::Usage), "{words:?}");
    }
}

#[test]
fn a_network_name_that_the_core_refuses_fails_before_the_input() {
    let long = "n".repeat(33);
    assert_eq!(
        request(&[""], Broken),
        Err(WifiFault::Ssid(SsidFault::Empty))
    );
    assert_eq!(
        request(&[&long], Broken),
        Err(WifiFault::Ssid(SsidFault::Long))
    );
    assert_eq!(
        request(&["--open", &long], Broken),
        Err(WifiFault::Ssid(SsidFault::Long))
    );
}

#[test]
fn an_input_without_a_passphrase_or_with_one_that_the_core_refuses_fails() {
    for input in ["", "\n", "\r\n"] {
        assert_eq!(
            request(&[NETWORK], input.as_bytes()),
            Err(WifiFault::NoPassphrase),
            "{input:?}"
        );
    }
    assert_eq!(
        request(&[NETWORK], Broken),
        Err(WifiFault::Input(io::ErrorKind::Other))
    );
    let long = [b'p'; 65];
    let digits = [b'g'; 64];
    for (input, expected, length) in [
        (&b"seven!!\n"[..], PassphraseFault::Short, 7),
        (&long[..], PassphraseFault::Long, 65),
        (
            &b"synthetic\x7Fhorse 9!\n"[..],
            PassphraseFault::Character,
            18,
        ),
        (&digits[..], PassphraseFault::Digit, 64),
    ] {
        let refused = request(&[NETWORK], input);
        assert!(
            matches!(
                refused,
                Err(WifiFault::Passphrase { fault, length: counted, .. })
                    if fault == expected && counted == length
            ),
            "{expected:?}"
        );
    }
}

fn decimal(bytes: &[u8]) -> String {
    let numbers: Vec<String> = bytes.iter().map(u8::to_string).collect();
    numbers.join(", ")
}

fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn shown_forms() -> [String; 3] {
    let word = &PASSPHRASE[..9];
    [
        String::from_utf8_lossy(word).into_owned(),
        hexadecimal(word),
        decimal(word),
    ]
}

#[test]
fn no_fault_and_no_request_shows_the_passphrase() {
    let long = [PASSPHRASE, &[b'p'; 47]].concat();
    let digits = [&PASSPHRASE[..9], &[b'0'; 55]].concat();
    for input in [&b"synthetic\x7Fhorse 9!\n"[..], &long, &digits] {
        let refused = request(&[NETWORK], input);
        assert!(
            matches!(refused, Err(WifiFault::Passphrase { .. })),
            "{:?}",
            refused.as_ref().err().map(|fault| fault.to_string())
        );
        if let Err(fault) = refused {
            let shown = format!("{fault} {fault:?} {fault:#?}");
            for secret in shown_forms() {
                assert!(!shown.contains(&secret), "{shown}");
            }
        }
    }
    let kept = request(&[NETWORK], &b"synthetic horse 9!\n"[..]);
    let shown = format!("{kept:?} {kept:#?}");
    for secret in shown_forms() {
        assert!(!shown.contains(&secret), "{shown}");
    }
}

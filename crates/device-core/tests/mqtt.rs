use device_core::mqtt::{
    AVAILABLE, ClientPhase, Device, EVENT_CAPACITY, EventType, NodeFault, NodeId, NodeName, Room,
    STATUS_TOPIC, Session, SessionAsk, SessionEvent, Status, TOPIC_CAPACITY, UNAVAILABLE,
};

const NODE: &str = "knob-01";

const PAYLOAD: &str = r#"{"device":{"identifiers":["knob-01"],"name":"Desk knob","manufacturer":"Waveshare","model":"ESP32-P4-Knob-Touch-AMOLED-1.75","sw_version":"0.1.0"},"origin":{"name":"P4 knob firmware"},"availability_topic":"p4knob/knob-01/availability","components":{"dial":{"platform":"event","name":"Dial","unique_id":"knob-01_dial","state_topic":"p4knob/knob-01/dial","event_types":["clockwise","counterclockwise","tap"]}}}"#;

fn node(text: &str) -> NodeId<'_> {
    NodeId::new(text)
        .unwrap_or_else(|fault| unreachable!("{text} is a valid identifier: {fault:?}"))
}

fn device<'a>(name: &'a str, firmware: &'a str) -> Device<'a> {
    Device {
        node: node(NODE),
        name,
        firmware,
    }
}

fn payload(name: &str, firmware: &str) -> String {
    format!(
        r#"{{"device":{{"identifiers":["knob-01"],"name":"{name}","manufacturer":"Waveshare","model":"ESP32-P4-Knob-Touch-AMOLED-1.75","sw_version":"{firmware}"}},"origin":{{"name":"P4 knob firmware"}},"availability_topic":"p4knob/knob-01/availability","components":{{"dial":{{"platform":"event","name":"Dial","unique_id":"knob-01_dial","state_topic":"p4knob/knob-01/dial","event_types":["clockwise","counterclockwise","tap"]}}}}}}"#
    )
}

fn written(write: impl Fn(&mut [u8]) -> Result<usize, Room>) -> Result<String, Room> {
    let mut out = [0; 1024];
    let length = write(&mut out)?;
    let text = out
        .get(..length)
        .unwrap_or_else(|| unreachable!("a writer returns a length within its output"));
    Ok(String::from_utf8(text.to_vec())
        .unwrap_or_else(|error| unreachable!("a writer gives UTF-8 text: {error}")))
}

fn assert_room(expected: &str, write: impl Fn(&mut [u8]) -> Result<usize, Room>) {
    for length in 0..expected.len() {
        let mut out = vec![0; length];
        assert_eq!(
            write(&mut out),
            Err(Room),
            "an output of {length} bytes for {expected}"
        );
    }
    let mut out = vec![0; expected.len()];
    assert_eq!(write(&mut out), Ok(expected.len()), "{expected}");
    assert_eq!(out, expected.as_bytes(), "{expected}");
}

fn escaped(control: u8) -> String {
    match control {
        0x08 => "\\b".to_owned(),
        0x09 => "\\t".to_owned(),
        0x0A => "\\n".to_owned(),
        0x0C => "\\f".to_owned(),
        0x0D => "\\r".to_owned(),
        _ => format!("\\u{control:04x}"),
    }
}

#[test]
fn a_node_identifier_takes_the_topic_characters_of_home_assistant() {
    let longest = "a".repeat(NodeId::MOST);
    for text in [
        "a",
        "Z",
        "7",
        "_",
        "-",
        "Knob-01_desk",
        "0123456789",
        longest.as_str(),
    ] {
        assert_eq!(NodeId::new(text).map(NodeId::as_str), Ok(text), "{text}");
    }
}

#[test]
fn a_node_identifier_refuses_each_text_outside_the_topic_rule() {
    assert_eq!(NodeId::new(""), Err(NodeFault::Empty));
    let longer = "a".repeat(NodeId::MOST + 1);
    assert_eq!(NodeId::new(&longer), Err(NodeFault::Long));
    for (text, at) in [
        ("knob/01", 4),
        ("knob+", 4),
        ("knob#", 4),
        ("knob 01", 4),
        ("knob.01", 4),
        ("knob\"", 4),
        ("knob\n", 4),
        ("kn\u{f6}b", 2),
    ] {
        assert_eq!(
            NodeId::new(text),
            Err(NodeFault::Character { at }),
            "{text:?}"
        );
    }
}

#[test]
fn the_topics_put_the_node_between_their_fixed_levels() {
    let knob = node(NODE);
    assert_eq!(
        written(|out| knob.discovery_topic(out)).as_deref(),
        Ok("homeassistant/device/knob-01/config")
    );
    assert_eq!(
        written(|out| knob.state_topic(out)).as_deref(),
        Ok("p4knob/knob-01/dial")
    );
    assert_eq!(
        written(|out| knob.availability_topic(out)).as_deref(),
        Ok("p4knob/knob-01/availability")
    );
    assert_eq!(STATUS_TOPIC, "homeassistant/status");
    assert_eq!(
        (AVAILABLE, UNAVAILABLE),
        ("online", "offline"),
        "the defaults of an availability topic"
    );
}

#[test]
fn the_discovery_payload_announces_one_event_entity_with_every_dial_event() {
    assert_eq!(
        written(|out| device("Desk knob", "0.1.0").discovery_payload(out)).as_deref(),
        Ok(PAYLOAD)
    );
    assert_eq!(
        payload("Desk knob", "0.1.0"),
        PAYLOAD,
        "the template of the escape tests"
    );
}

#[test]
fn the_discovery_payload_escapes_what_a_json_string_has_to_escape() {
    assert_eq!(
        written(|out| device("Desk \"knob\" \\ /", "0.1.0\t").discovery_payload(out)),
        Ok(payload("Desk \\\"knob\\\" \\\\ /", "0.1.0\\t"))
    );
    for control in 0x00..=0x1F_u8 {
        let name = format!("a{}b", char::from(control));
        let expected = format!("a{}b", escaped(control));
        assert_eq!(
            written(|out| device(&name, "0.1.0").discovery_payload(out)),
            Ok(payload(&expected, "0.1.0")),
            "U+{control:04X}"
        );
    }
    let kept = "space \u{7f} \u{e9}\u{20ac}\u{1d11e}";
    assert_eq!(
        written(|out| device(kept, kept).discovery_payload(out)),
        Ok(payload(kept, kept)),
        "a space, U+007F, and characters of two, three, and four bytes stay unchanged"
    );
}

#[test]
fn each_event_payload_names_its_event_type() {
    let payloads = EventType::ALL.map(|event| written(|out| event.payload(out)));
    assert_eq!(
        payloads,
        [
            Ok(r#"{"event_type":"clockwise"}"#.to_owned()),
            Ok(r#"{"event_type":"counterclockwise"}"#.to_owned()),
            Ok(r#"{"event_type":"tap"}"#.to_owned()),
        ]
    );
}

#[test]
fn each_writer_takes_room_for_its_whole_text_or_refuses() {
    let knob = node(NODE);
    assert_room("homeassistant/device/knob-01/config", |out| {
        knob.discovery_topic(out)
    });
    assert_room("p4knob/knob-01/dial", |out| knob.state_topic(out));
    assert_room("p4knob/knob-01/availability", |out| {
        knob.availability_topic(out)
    });
    assert_room(&payload("\\\"\\u0000\\n", "\\\\"), |out| {
        device("\"\u{0}\n", "\\").discovery_payload(out)
    });
    assert_room(r#"{"event_type":"counterclockwise"}"#, |out| {
        EventType::Counterclockwise.payload(out)
    });
}

#[test]
fn the_capacities_hold_the_longest_topic_and_the_longest_event_payload_exactly() {
    let longest = "n".repeat(NodeId::MOST);
    let knob = node(&longest);
    let topics = [
        written(|out| knob.discovery_topic(out)),
        written(|out| knob.state_topic(out)),
        written(|out| knob.availability_topic(out)),
    ];
    assert_eq!(
        topics.iter().flatten().map(String::len).max(),
        Some(TOPIC_CAPACITY),
        "the discovery topic of the longest node fills the topic capacity"
    );
    let payloads = EventType::ALL.map(|event| written(|out| event.payload(out)));
    assert_eq!(
        payloads.iter().flatten().map(String::len).max(),
        Some(EVENT_CAPACITY),
        "the payload of a counterclockwise step fills the event capacity"
    );
}

#[test]
fn the_status_of_home_assistant_reads_its_two_payloads_alone() {
    assert_eq!(Status::parse(b"online"), Some(Status::Online));
    assert_eq!(Status::parse(b"offline"), Some(Status::Offline));
    for payload in [
        &b""[..],
        b"Online",
        b"ONLINE",
        b" online",
        b"online ",
        b"online\n",
        b"onlin",
        b"onlinee",
        b"offline\0",
        b"\xff",
        b"1",
    ] {
        assert_eq!(Status::parse(payload), None, "{}", payload.escape_ascii());
    }
}

#[test]
fn a_node_name_takes_the_last_three_bytes_of_the_chip_address_in_lowercase_hexadecimal() {
    let named = NodeName::of([0x24, 0x58, 0x7C, 0xA1, 0xB2, 0x0C]);
    assert_eq!(named.id().as_str(), "p4knob-a1b20c");
    assert_eq!(named.device(), "P4 knob a1b20c");
    assert_eq!(
        NodeName::of([0; 6]).id().as_str(),
        "p4knob-000000",
        "a zero address still names a node"
    );
    assert_eq!(NodeName::of([0xFF; 6]).id().as_str(), "p4knob-ffffff");
    assert!(
        NodeId::new(named.id().as_str()).is_ok(),
        "the name passes the topic rule of Home Assistant"
    );
}

fn played(from: Session, events: &[SessionEvent]) -> Vec<(ClientPhase, Option<SessionAsk>)> {
    let mut session = from;
    events
        .iter()
        .map(|event| {
            let (next, ask) = session.take(*event);
            session = next;
            (next.phase(), ask)
        })
        .collect()
}

#[test]
fn a_kept_broker_starts_a_client_once_the_link_comes_up_and_announces_at_each_connection() {
    assert_eq!(Session::START.phase(), ClientPhase::Unset);
    assert_eq!(
        played(
            Session::START,
            &[
                SessionEvent::Kept,
                SessionEvent::LinkUp,
                SessionEvent::Connected,
                SessionEvent::Disconnected,
                SessionEvent::Connected,
            ]
        ),
        [
            (ClientPhase::Parked, None),
            (ClientPhase::Connecting, Some(SessionAsk::Start)),
            (ClientPhase::Connected, Some(SessionAsk::Announce)),
            (ClientPhase::Connecting, None),
            (ClientPhase::Connected, Some(SessionAsk::Announce)),
        ]
    );
    assert_eq!(
        played(Session::START, &[SessionEvent::LinkUp, SessionEvent::Kept]),
        [
            (ClientPhase::Unset, None),
            (ClientPhase::Connecting, Some(SessionAsk::Start)),
        ],
        "a broker that a host keeps on an up link starts at once"
    );
}

#[test]
fn a_new_broker_restarts_the_client_and_a_forget_stops_it() {
    let connected = played_to(&[
        SessionEvent::LinkUp,
        SessionEvent::Kept,
        SessionEvent::Connected,
    ]);
    assert_eq!(
        played(
            connected,
            &[
                SessionEvent::Kept,
                SessionEvent::Kept,
                SessionEvent::Forgotten,
                SessionEvent::Forgotten,
                SessionEvent::Kept,
            ]
        ),
        [
            (ClientPhase::Connecting, Some(SessionAsk::Restart)),
            (ClientPhase::Connecting, Some(SessionAsk::Restart)),
            (ClientPhase::Unset, Some(SessionAsk::Stop)),
            (ClientPhase::Unset, None),
            (ClientPhase::Connecting, Some(SessionAsk::Start)),
        ],
        "the link stays up through a forget"
    );
}

#[test]
fn a_lost_link_keeps_the_client_and_home_assistant_asks_for_the_announcement_again() {
    let connected = played_to(&[
        SessionEvent::LinkUp,
        SessionEvent::Kept,
        SessionEvent::Connected,
    ]);
    assert_eq!(
        played(
            connected,
            &[
                SessionEvent::AssistantOnline,
                SessionEvent::LinkDown,
                SessionEvent::Disconnected,
                SessionEvent::AssistantOnline,
                SessionEvent::LinkUp,
                SessionEvent::Connected,
            ]
        ),
        [
            (ClientPhase::Connected, Some(SessionAsk::Announce)),
            (ClientPhase::Connected, None),
            (ClientPhase::Connecting, None),
            (ClientPhase::Connecting, None),
            (ClientPhase::Connecting, None),
            (ClientPhase::Connected, Some(SessionAsk::Announce)),
        ],
        "the client of the framework connects again on its own, so a lost link starts and stops nothing"
    );
    let parked = played_to(&[
        SessionEvent::Kept,
        SessionEvent::LinkUp,
        SessionEvent::LinkDown,
    ]);
    assert_eq!(
        parked.phase(),
        ClientPhase::Connecting,
        "a started client stays through a lost link"
    );
}

type Row = (
    &'static [SessionEvent],
    [(ClientPhase, Option<SessionAsk>); 7],
);

fn played_to(events: &[SessionEvent]) -> Session {
    events
        .iter()
        .fold(Session::START, |session, event| session.take(*event).0)
}

#[test]
fn every_phase_takes_every_event_by_the_table_of_the_session() {
    use SessionAsk::{Announce, Restart, Start, Stop};
    use SessionEvent::{
        AssistantOnline, Connected, Disconnected, Forgotten, Kept, LinkDown, LinkUp,
    };
    const EVENTS: [SessionEvent; 7] = [
        Kept,
        Forgotten,
        LinkUp,
        LinkDown,
        Connected,
        Disconnected,
        AssistantOnline,
    ];
    let rows: [Row; 6] = [
        (
            &[],
            [
                (ClientPhase::Parked, None),
                (ClientPhase::Unset, None),
                (ClientPhase::Unset, None),
                (ClientPhase::Unset, None),
                (ClientPhase::Unset, None),
                (ClientPhase::Unset, None),
                (ClientPhase::Unset, None),
            ],
        ),
        (
            &[LinkUp],
            [
                (ClientPhase::Connecting, Some(Start)),
                (ClientPhase::Unset, None),
                (ClientPhase::Unset, None),
                (ClientPhase::Unset, None),
                (ClientPhase::Unset, None),
                (ClientPhase::Unset, None),
                (ClientPhase::Unset, None),
            ],
        ),
        (
            &[Kept],
            [
                (ClientPhase::Parked, None),
                (ClientPhase::Unset, None),
                (ClientPhase::Connecting, Some(Start)),
                (ClientPhase::Parked, None),
                (ClientPhase::Parked, None),
                (ClientPhase::Parked, None),
                (ClientPhase::Parked, None),
            ],
        ),
        (
            &[LinkUp, Kept],
            [
                (ClientPhase::Connecting, Some(Restart)),
                (ClientPhase::Unset, Some(Stop)),
                (ClientPhase::Connecting, None),
                (ClientPhase::Connecting, None),
                (ClientPhase::Connected, Some(Announce)),
                (ClientPhase::Connecting, None),
                (ClientPhase::Connecting, None),
            ],
        ),
        (
            &[LinkUp, Kept, Connected],
            [
                (ClientPhase::Connecting, Some(Restart)),
                (ClientPhase::Unset, Some(Stop)),
                (ClientPhase::Connected, None),
                (ClientPhase::Connected, None),
                (ClientPhase::Connected, Some(Announce)),
                (ClientPhase::Connecting, None),
                (ClientPhase::Connected, Some(Announce)),
            ],
        ),
        (
            &[LinkUp, Kept, LinkDown],
            [
                (ClientPhase::Connecting, Some(Restart)),
                (ClientPhase::Unset, Some(Stop)),
                (ClientPhase::Connecting, None),
                (ClientPhase::Connecting, None),
                (ClientPhase::Connected, Some(Announce)),
                (ClientPhase::Connecting, None),
                (ClientPhase::Connecting, None),
            ],
        ),
    ];
    for (way, expected) in rows {
        let from = played_to(way);
        let taken: Vec<(ClientPhase, Option<SessionAsk>)> = EVENTS
            .iter()
            .map(|event| {
                let (next, ask) = from.take(*event);
                (next.phase(), ask)
            })
            .collect();
        assert_eq!(taken, expected, "from {way:?}");
    }
}

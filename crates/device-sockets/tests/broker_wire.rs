use device_sockets::broker_wire::{
    Connect, DISCONNECT, PING, Packet, acknowledge, connect, next, publish, remaining_length,
    subscribe,
};

#[test]
fn the_remaining_length_takes_the_bytes_of_the_table_of_the_specification() {
    for (length, bytes) in [
        (0, &[0x00][..]),
        (127, &[0x7F]),
        (128, &[0x80, 0x01]),
        (16_383, &[0xFF, 0x7F]),
        (16_384, &[0x80, 0x80, 0x01]),
        (2_097_151, &[0xFF, 0xFF, 0x7F]),
        (2_097_152, &[0x80, 0x80, 0x80, 0x01]),
        (268_435_455, &[0xFF, 0xFF, 0xFF, 0x7F]),
    ] {
        assert_eq!(remaining_length(length), bytes, "{length}");
    }
}

#[test]
fn a_connect_holds_a_clean_session_and_a_retained_will_at_quality_of_service_one() {
    let with_login = connect(&Connect {
        client: "c",
        will_topic: "w",
        will_payload: b"x",
        user: Some("u"),
        password: Some("p"),
        keep_alive: 60,
    });
    assert_eq!(
        with_login,
        [
            0x10, 25, 0, 4, b'M', b'Q', b'T', b'T', 4, 0xEE, 0, 60, 0, 1, b'c', 0, 1, b'w', 0, 1,
            b'x', 0, 1, b'u', 0, 1, b'p'
        ]
    );
    let anonymous = connect(&Connect {
        client: "c",
        will_topic: "w",
        will_payload: b"x",
        user: None,
        password: None,
        keep_alive: 60,
    });
    assert_eq!(
        anonymous.get(..12),
        Some(&[0x10, 19, 0, 4, b'M', b'Q', b'T', b'T', 4, 0x2E, 0, 60][..]),
        "a connect without a user sets neither login flag"
    );
}

#[test]
fn a_publish_holds_its_topic_its_identifier_at_quality_of_service_one_and_its_payload() {
    assert_eq!(
        publish("a/b", b"on", None, false),
        [0x30, 7, 0, 3, b'a', b'/', b'b', b'o', b'n']
    );
    assert_eq!(
        publish("a/b", b"on", Some(0x0102), true),
        [0x33, 9, 0, 3, b'a', b'/', b'b', 1, 2, b'o', b'n']
    );
    assert_eq!(
        subscribe(1, "s/t"),
        [0x82, 8, 0, 1, 0, 3, b's', b'/', b't', 0]
    );
    assert_eq!(acknowledge(0x0A0B), [0x40, 2, 0x0A, 0x0B]);
    assert_eq!((DISCONNECT, PING), ([0xE0, 0], [0xC0, 0]));
}

#[test]
fn the_reader_takes_whole_packets_and_waits_for_the_rest_of_a_cut_one() {
    let answer = [0x20, 2, 0, 0];
    let message = publish("homeassistant/status", b"online", Some(7), false);
    let both = [&answer[..], &message].concat();
    assert_eq!(next(&both), Some((Packet::ConnectAnswer { code: 0 }, 4)));
    let rest = both.get(4..).unwrap_or_default();
    assert_eq!(
        next(rest),
        Some((
            Packet::Message {
                topic: "homeassistant/status".to_owned(),
                payload: b"online".to_vec(),
                once: Some(7),
            },
            message.len()
        ))
    );
    assert_eq!(next(&message[..message.len() - 1]), None, "a cut packet");
    assert_eq!(next(&[]), None);
    assert_eq!(
        next(&[0x20, 2, 0, 5]),
        Some((Packet::ConnectAnswer { code: 5 }, 4)),
        "a refused connect keeps its code"
    );
    assert_eq!(
        next(&[0x90, 3, 0, 1, 0]),
        Some((
            Packet::Subscription {
                identifier: 1,
                granted: 0
            },
            5
        )),
        "an acknowledgement of a subscription"
    );
    let quiet = publish("t", b"x", None, true);
    assert_eq!(
        next(&quiet).map(|(packet, _)| packet),
        Some(Packet::Message {
            topic: "t".to_owned(),
            payload: b"x".to_vec(),
            once: None,
        })
    );
}

#[test]
fn malformed_frames_never_become_messages_or_successful_connections() {
    for invalid in [
        &[0x20, 2, 1, 0][..],
        &[0x21, 2, 0, 0],
        &[0x20, 1, 0],
        &[0x20, 2, 0, 6],
        &[0x20, 3, 0, 0, 0],
        &[0x30, 0],
        &[0x30, 2, 0, 0],
        &[0x30, 3, 0, 2, b'a'],
        &[0x30, 3, 0, 1, 0xff],
        &[0x30, 3, 0, 1, b'#'],
        &[0x30, 3, 0, 1, b'+'],
        &[0x30, 3, 0, 1, 0],
        &[0x32, 3, 0, 1, b't'],
        &[0x32, 4, 0, 1, b't', 0],
        &[0x32, 5, 0, 1, b't', 0, 0],
        &[0x36, 5, 0, 1, b't', 0, 1],
        &[0x38, 3, 0, 1, b't'],
        &[0x34, 5, 0, 1, b't', 0, 1],
        &[0xd0, 0x80, 0],
        &[0xd0, 0x80, 0x80, 0x80, 0x80],
        &[0xd0, 1, 0],
        &[0x40, 2, 0, 0],
        &[0x40, 3, 0, 1, 1],
        &[0x90, 3, 0, 1, 3],
        &[0x90, 3, 0, 0, 0],
        &[0x30, 0x81, 0x20],
        &[0x30, 0xff, 0xff, 0xff, 0x7f],
        &[0, 0],
        &[0xe0, 0],
    ] {
        assert_eq!(
            next(invalid),
            Some((Packet::Invalid, invalid.len())),
            "{invalid:x?}"
        );
    }
}

#[test]
fn every_prefix_of_a_valid_multibyte_packet_waits_for_more_data() {
    let data = [0xee; 250];
    let message = publish("t", &data, Some(7), true);
    for (i, _) in message.iter().enumerate() {
        assert_eq!(next(&message[..i]), None);
    }
    assert_eq!(
        next(&message),
        Some((
            Packet::Message {
                topic: "t".into(),
                payload: data.into(),
                once: Some(7)
            },
            message.len()
        ))
    );
}

#[test]
fn the_diagnostic_client_never_publishes_a_will() {
    let request = connect(&Connect {
        client: "c",
        will_topic: "",
        will_payload: &[],
        user: None,
        password: None,
        keep_alive: 120,
    });
    assert_eq!(
        request,
        [
            0x10, 13, 0, 4, b'M', b'Q', b'T', b'T', 4, 2, 0, 120, 0, 1, b'c'
        ]
    );
}

#[test]
fn answers_keep_the_operation_identifier_and_subscription_result() {
    assert_eq!(
        next(&[0x40, 2, 0xfc, 0xab]),
        Some((Packet::Acknowledged(0xfcab), 4))
    );
    assert_eq!(
        next(&[0x90, 3, 0, 9, 0x80]),
        Some((
            Packet::Subscription {
                identifier: 9,
                granted: 0x80
            },
            5
        ))
    );
    assert_eq!(next(&[0xd0, 0]), Some((Packet::Pong, 2)));
}

#[test]
fn a_remaining_length_fits_four_bytes_and_a_frame_fits_the_session() {
    for n in [268_435_456, usize::MAX] {
        assert!(remaining_length(n).is_empty());
    }
    for (id, overhead) in [(None, 3), (Some(42), 5)] {
        let payload = vec![9; 4096 - overhead];
        let packet = publish("t", &payload, id, false);
        assert_eq!(packet.len(), 4099);
        assert_eq!(
            next(&packet),
            Some((
                Packet::Message {
                    topic: "t".into(),
                    payload,
                    once: id
                },
                4099
            ))
        );
        assert!(publish("t", &vec![0; 4097 - overhead], id, false).is_empty());
    }
    assert_eq!(next(&[0x30, 0x81, 0x20]), Some((Packet::Invalid, 3)));
}

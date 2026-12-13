use device_core::mqtt::Status;
use device_sockets::{
    broker::{Event, Session},
    broker_wire::{self, Connect},
};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    time::Duration,
};

#[derive(Default)]
struct Socket {
    incoming: VecDeque<u8>,
    sent: Vec<u8>,
}
impl Read for Socket {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let first = self.incoming.pop_front().ok_or(io::ErrorKind::WouldBlock)?;
        out[0] = first;
        Ok(1)
    }
}
impl Write for Socket {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let written = data.len().min(3);
        self.sent.extend(&data[..written]);
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

const CONFIG: Connect<'static> = Connect {
    client: "knob",
    will_topic: "availability",
    will_payload: b"offline",
    user: Some("u"),
    password: Some("p"),
    keep_alive: 120,
};
const NOW: Duration = Duration::from_secs(10);

#[test]
fn connect_subscribe_and_acknowledge_with_a_single_byte_per_read() -> io::Result<()> {
    let mut socket = Socket::default();
    socket.incoming.extend([0x20, 2, 0, 0, 0x90, 3, 0, 1, 0]);
    socket
        .incoming
        .extend(broker_wire::publish("other", b"offline", Some(12), false));
    socket
        .incoming
        .extend(broker_wire::publish("status", b"unknown", None, false));
    socket
        .incoming
        .extend(broker_wire::publish("status", b"online", Some(13), true));
    let count = socket.incoming.len();
    let mut reports = Vec::new();
    {
        let mut session = Session::open(&mut socket, &CONFIG, "status", NOW)?;
        for _ in 0..count {
            if let Some(event) = session.poll(NOW)? {
                reports.push(event);
            }
        }
    }
    assert_eq!(
        reports,
        [Event::Connected, Event::Assistant(Status::Online)]
    );
    assert_eq!(
        socket.sent,
        [
            broker_wire::connect(&CONFIG),
            broker_wire::subscribe(1, "status"),
            broker_wire::acknowledge(12),
            broker_wire::acknowledge(13)
        ]
        .concat()
    );
    Ok(())
}

#[test]
fn the_subscription_and_connection_must_both_succeed() -> io::Result<()> {
    for answer in [
        &[0x20, 2, 0, 5][..],
        &[0x20, 2, 0, 0, 0x90, 3, 0, 2, 0],
        &[0x20, 2, 0, 0, 0x90, 3, 0, 1, 0x80],
        &[0x20, 2, 0, 0, 0x90, 3, 0, 1, 1],
        &[0x90, 3, 0, 1, 0],
        &[0x20, 2, 0, 0, 0x20, 2, 0, 0],
        &[0xf0, 0],
    ] {
        let socket = Socket {
            incoming: answer.iter().copied().collect(),
            ..Socket::default()
        };
        let mut client = Session::open(socket, &CONFIG, "status", NOW)?;
        let mut rejected = false;
        for _ in 0..answer.len() {
            match client.poll(NOW) {
                Ok(None) => {}
                Ok(Some(report)) => unreachable!("{report:?}"),
                Err(_) => {
                    rejected = true;
                    break;
                }
            }
        }
        assert!(rejected, "{answer:x?}");
    }
    Ok(())
}

fn diagnostic(socket: &mut Socket) -> io::Result<Session<&mut Socket>> {
    let config = Connect {
        client: "probe",
        will_topic: "",
        will_payload: &[],
        user: None,
        password: None,
        keep_alive: 120,
    };
    let mut client = Session::open(socket, &config, "", NOW)?;
    for _ in 0..3 {
        assert_eq!(client.poll(NOW)?, None);
    }
    assert_eq!(client.poll(NOW)?, Some(Event::Connected));
    Ok(client)
}

#[test]
fn a_missing_response_expires_the_session() -> io::Result<()> {
    let mut socket = Socket::default();
    let mut session = Session::open(&mut socket, &CONFIG, "status", NOW)?;
    assert_eq!(session.poll(NOW + Duration::from_secs(9))?, None);
    assert_eq!(
        session
            .poll(NOW + Duration::from_secs(10))
            .err()
            .map(|e| e.kind()),
        Some(io::ErrorKind::TimedOut)
    );
    socket.incoming.extend([0x20, 2, 0, 0]);
    let mut session = diagnostic(&mut socket)?;
    assert_eq!(session.poll(NOW + Duration::from_secs(60))?, None);
    assert_eq!(session.poll(NOW + Duration::from_secs(119))?, None);
    assert_eq!(
        session
            .poll(NOW + Duration::from_secs(120))
            .err()
            .map(|e| e.kind()),
        Some(io::ErrorKind::TimedOut)
    );
    assert!(socket.sent.ends_with(&broker_wire::PING));
    Ok(())
}

#[test]
fn a_ping_response_permits_the_next_ping() -> io::Result<()> {
    let mut socket = Socket::default();
    socket.incoming.extend([0x20, 2, 0, 0, 0xd0, 0]);
    let mut session = diagnostic(&mut socket)?;
    for seconds in [60, 61, 120] {
        assert_eq!(session.poll(NOW + Duration::from_secs(seconds))?, None);
    }
    assert!(socket.sent.ends_with(&[0xc0, 0, 0xc0, 0]));
    Ok(())
}

#[test]
fn publication_ids_require_matching_replies() -> io::Result<()> {
    let mut socket = Socket::default();
    socket
        .incoming
        .extend([0x20, 2, 0, 0, 0x40, 2, 0, 1, 0x40, 2, 0, 2]);
    let mut session = diagnostic(&mut socket)?;
    session.publish("t", b"first", true, true, NOW)?;
    session.publish("t", b"second", false, false, NOW)?;
    session.publish("t", b"third", true, false, NOW)?;
    for _ in 0..8 {
        assert_eq!(session.poll(NOW)?, None);
    }
    assert_eq!(session.poll(NOW + Duration::from_secs(10))?, None);
    session.disconnect()?;
    assert!(
        socket.sent.ends_with(
            &[
                broker_wire::publish("t", b"first", Some(1), true),
                broker_wire::publish("t", b"second", None, false),
                broker_wire::publish("t", b"third", Some(2), false),
                broker_wire::DISCONNECT.to_vec()
            ]
            .concat()
        )
    );
    Ok(())
}
#[test]
fn the_session_bounds_pending_replies_and_publication_bytes() -> io::Result<()> {
    let mut socket = Socket::default();
    let mut session = Session::open(&mut socket, &CONFIG, "status", NOW)?;
    assert!(session.publish("t", b"x", true, false, NOW).is_err());
    socket.incoming.extend([0x20, 2, 0, 0]);
    let mut session = diagnostic(&mut socket)?;
    for topic in ["", "wild/+", "wild/#", "a\0b"] {
        assert!(session.publish(topic, b"", false, false, NOW).is_err());
    }
    assert!(session.publish("t", &[0; 4094], false, false, NOW).is_err());
    for _ in 0..8 {
        session.publish("t", b"x", true, false, NOW)?;
    }
    assert_eq!(
        session
            .publish("t", b"x", true, false, NOW)
            .err()
            .map(|e| e.kind()),
        Some(io::ErrorKind::WouldBlock)
    );
    assert_eq!(
        session
            .poll(NOW + Duration::from_secs(10))
            .err()
            .map(|e| e.kind()),
        Some(io::ErrorKind::TimedOut)
    );
    Ok(())
}

#[test]
fn a_local_broker_receives_the_same_bytes_as_the_codec() -> io::Result<()> {
    use std::net::TcpListener;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let mut client = device_sockets::broker::connect(
        "127.0.0.1",
        listener.local_addr()?.port(),
        &CONFIG,
        "status",
        NOW,
    )?;
    let (mut peer, _) = listener.accept()?;
    peer.set_read_timeout(Some(Duration::from_secs(2)))?;
    let request = broker_wire::connect(&CONFIG);
    let mut wire = vec![0; request.len()];
    peer.read_exact(&mut wire)?;
    assert_eq!(wire, request);
    assert_eq!(client.poll(NOW)?, None);
    peer.write_all(&[0x20, 2, 0, 0, 0x90, 3, 0, 1, 0])?;
    assert_eq!(client.poll(NOW)?, None);
    assert_eq!(client.poll(NOW)?, Some(Event::Connected));
    peer.shutdown(std::net::Shutdown::Write)?;
    assert_eq!(
        client.poll(NOW).err().map(|e| e.kind()),
        Some(io::ErrorKind::UnexpectedEof)
    );
    Ok(())
}
#[test]
fn diagnostics_parse_plain_broker_urls_without_downgrading_secure_ones() -> io::Result<()> {
    use device_sockets::broker::diagnostic;
    for (url, user, password, port) in [
        ("mqtt://desk", None, None, 1883),
        (
            "mqtt://a%2Bz:ex%61mple@desk",
            Some("a+z"),
            Some("example"),
            1883,
        ),
        ("mqtt://me@desk:1890/", Some("me"), None, 1890),
        (
            "mqtt://me:example%40a@desk:1884",
            Some("me"),
            Some("example@a"),
            1884,
        ),
    ] {
        let answer = diagnostic(url).ok_or(io::ErrorKind::InvalidInput)?;
        let fields = answer.reveal();
        assert_eq!(
            (fields.host, fields.user, fields.password, fields.port),
            ("desk", user, password, port)
        );
        assert!(!format!("{answer:?}").contains("example"));
    }
    for url in [
        "mqtts://desk",
        "//desk",
        "mqtt://:1883",
        "mqtt://desk:0",
        "mqtt://desk/path",
        "mqtt://@desk",
        "mqtt://user:%x@desk",
        "mqtt://a@b@desk",
    ] {
        assert!(diagnostic(url).is_none(), "{url}");
    }
    Ok(())
}

#[test]
fn the_worker_reconnects_after_an_error_and_forgets_the_old_stream() -> io::Result<()> {
    use device_sockets::broker::Worker;
    let mut worker = Worker::default();
    let mut tries = 0;
    let mut dial = || {
        tries += 1;
        if tries == 1 {
            return Err(io::ErrorKind::ConnectionRefused.into());
        }
        let mut socket = Socket::default();
        socket.incoming.extend([0x20, 2, 0, 0, 0x90, 3, 0, 1, 0]);
        if tries == 2 {
            socket.incoming.extend([0x40, 2, 0, 9]);
        }
        Session::open(
            socket,
            &CONFIG,
            "status",
            NOW + Duration::from_secs(10 * (tries - 1)),
        )
    };
    assert_eq!(
        worker.poll(NOW, &mut dial).err().map(|e| e.kind()),
        Some(io::ErrorKind::ConnectionRefused)
    );
    assert_eq!(
        worker.poll(NOW + Duration::from_secs(9), || unreachable!())?,
        None
    );
    for delay in [10, 20] {
        let now = NOW + Duration::from_secs(delay);
        let mut events = Vec::new();
        for _ in 0..10 {
            if let Some(event) = worker.poll(now, &mut dial)? {
                events.push(event);
            }
        }
        assert_eq!(events, [Event::Connected]);
        if delay == 10 {
            worker.publish("t", b"online", true, false, now)?;
            let mut error = None;
            for _ in 0..4 {
                if let Err(e) = worker.poll(now, &mut dial) {
                    error = Some(e.kind());
                    break;
                }
            }
            assert_eq!(error, Some(io::ErrorKind::InvalidData));
            assert!(worker.publish("t", b"stale", false, false, now).is_err());
        }
    }
    assert_eq!(tries, 3);
    Ok(())
}

#[test]
fn a_clean_stop_delivers_offline_once_even_when_the_queue_missed_it() -> io::Result<()> {
    use device_sockets::broker::Worker;
    for queued in [false, true] {
        let mut socket = Socket::default();
        socket.incoming.extend([0x20, 2, 0, 0, 0x90, 3, 0, 1, 0]);
        let mut worker = Worker::default();
        worker.poll(NOW, || Session::open(&mut socket, &CONFIG, "status", NOW))?;
        for _ in 1..9 {
            worker.poll(NOW, || unreachable!())?;
        }
        worker.publish("availability", b"online", true, true, NOW)?;
        if queued {
            worker.publish("availability", b"offline", true, true, NOW)?;
        }
        worker.stop(NOW)?;
        assert_eq!(
            socket.sent,
            [
                broker_wire::connect(&CONFIG),
                broker_wire::subscribe(1, "status"),
                broker_wire::publish("availability", b"online", Some(1), true),
                broker_wire::publish("availability", b"offline", Some(2), true),
                broker_wire::DISCONNECT.to_vec()
            ]
            .concat()
        );
    }
    Ok(())
}

#[test]
fn every_handshake_frame_must_fit_before_opening_the_socket() -> io::Result<()> {
    let mut socket = Socket::default();
    let long = "s".repeat(4096);
    for (client, status) in [(long.as_str(), "status"), ("knob", &long[..4092])] {
        let config = Connect { client, ..CONFIG };
        assert_eq!(
            Session::open(&mut socket, &config, status, NOW)
                .err()
                .map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
        assert!(socket.sent.is_empty());
    }
    let _session = Session::open(&mut socket, &CONFIG, &long[..4091], NOW)?;
    Ok(())
}

#[test]
fn a_complete_publication_can_fill_the_last_available_byte() -> io::Result<()> {
    let mut socket = Socket::default();
    socket.incoming.extend([0x20, 2, 0, 0]);
    let mut session = diagnostic(&mut socket)?;
    for (once, capacity) in [(false, 4093), (true, 4091)] {
        session.publish("t", &vec![1; capacity], once, false, NOW)?;
        assert_eq!(
            session
                .publish("t", &vec![1; capacity + 1], once, false, NOW)
                .err()
                .map(|error| error.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
    }
    Ok(())
}

#[test]
fn publications_and_ping_replies_require_the_matching_state() -> io::Result<()> {
    for input in [
        broker_wire::publish("status", b"online", Some(2), false),
        Vec::from([0xd0, 0]),
    ] {
        let length = input.len();
        let mut socket = Socket {
            incoming: input.into(),
            sent: Vec::new(),
        };
        let mut session = Session::open(&mut socket, &CONFIG, "status", NOW)?;
        for _ in 1..length {
            assert_eq!(session.poll(NOW)?, None);
        }
        assert_eq!(
            session.poll(NOW).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidData)
        );
    }
    Ok(())
}

#[test]
fn a_connection_reset_reaches_the_worker() -> io::Result<()> {
    struct Reset;
    impl Read for Reset {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::ConnectionReset.into())
        }
    }
    impl Write for Reset {
        fn write(&mut self, packet: &[u8]) -> io::Result<usize> {
            Ok(packet.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut session = Session::open(Reset, &CONFIG, "status", NOW)?;
    assert_eq!(
        session.poll(NOW).err().map(|e| e.kind()),
        Some(io::ErrorKind::ConnectionReset)
    );
    Ok(())
}

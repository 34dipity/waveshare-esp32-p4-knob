use device_sockets::sntp::Query;
use std::time::Duration;

const TOKEN: u64 = 0x1_1244_a673;
const UNIX: u64 = 2_208_988_800;
const ROLLOVER: u64 = (1 << 32) - UNIX;

fn reply(instant: u64, fraction: u32) -> [u8; 48] {
    let mut data = [0; 48];
    data[0] = 0x24;
    data[1] = 1;
    data[24..32].copy_from_slice(&TOKEN.to_be_bytes());
    data[32..36].copy_from_slice(&(instant.wrapping_add(UNIX) as u32).to_be_bytes());
    data[36..40].copy_from_slice(&fraction.to_be_bytes());
    data.copy_within(32..40, 40);
    data
}

#[test]
fn ntp_eras_cover_the_unix_epoch_and_the_2036_rollover() {
    let Some(query) = Query::new(TOKEN) else {
        unreachable!()
    };
    let mut expected = [0; 48];
    expected[0] = 0x23;
    expected[40..].copy_from_slice(&TOKEN.to_be_bytes());
    assert_eq!(query.bytes(), &expected);
    for seconds in [
        0,
        1_798_236_384,
        ROLLOVER - 1,
        ROLLOVER,
        ROLLOVER + 1,
        4_000_000_000,
    ] {
        let data = reply(seconds, 0x8000_0000);
        assert_eq!(
            query.answer(&data),
            Some(Duration::new(seconds, 500_000_000))
        );
    }
    let cutoff = ROLLOVER + (1 << 31);
    assert_eq!(
        query.answer(&reply(cutoff - 1, 0)),
        Some(Duration::from_secs(cutoff - 1))
    );
    assert_eq!(query.answer(&reply(cutoff, 0)), None);
    let mut answer = reply(1_800_000_000, 0xffff_ffff);
    answer[0] = 0x5c;
    answer[1] = 15;
    assert_eq!(
        query.answer(&answer),
        Some(Duration::new(1_800_000_000, 999_999_999))
    );
}
#[test]
fn only_a_synchronized_unicast_server_can_answer_the_current_request() {
    assert!(Query::new(0).is_none());
    let Some(query) = Query::new(TOKEN) else {
        unreachable!()
    };
    let data = reply(1_800_000_000, 0);
    for n in 0..48 {
        assert_eq!(query.answer(&data[..n]), None);
    }
    for (byte, value) in [
        (0, 0xe4),
        (0, 0x23),
        (0, 0x25),
        (0, 0x14),
        (0, 0x2c),
        (1, 0),
        (1, 16),
        (1, 255),
        (24, 1),
        (31, 0),
    ] {
        let mut invalid = data;
        invalid[byte] = value;
        assert_eq!(query.answer(&invalid), None, "{byte} = {value:x}");
    }
    for at in [32, 40] {
        let mut invalid = data;
        invalid[at..at + 8].fill(0);
        assert_eq!(query.answer(&invalid), None);
    }
    assert!(query.answer(&reply(1, 0)).is_some());
    assert!(query.answer(&reply(ROLLOVER, 0)).is_none());
}

#[test]
fn the_socket_checks_the_peer_and_skips_an_earlier_answer() -> std::io::Result<()> {
    use std::{net::UdpSocket, thread, time::Instant};
    let address = "127.0.0.1";
    let server = UdpSocket::bind((address, 0))?;
    server.set_read_timeout(Some(Duration::from_secs(2)))?;
    let port = server.local_addr()?.port();
    let handle = thread::spawn(move || -> std::io::Result<()> {
        let mut data = [0; 64];
        let (n, peer) = server.recv_from(&mut data)?;
        assert_eq!(n, 48);
        assert_eq!(data[0], 0x23);
        assert_ne!(data[40..48], [0; 8]);
        let mut time = reply(1_725_000_000, 0x4000_0000);
        server.send_to(&time, peer)?;
        time[24..32].copy_from_slice(&data[40..48]);
        let other = UdpSocket::bind((address, 0))?;
        other.send_to(&time, peer)?;
        time[43] = time[43].wrapping_add(1);
        server.send_to(&time, peer)?;
        Ok(())
    });
    let started = Instant::now();
    let result = device_sockets::sntp::synchronize(
        &[(address, 0), (address, port)],
        Duration::from_secs(2),
        || started.elapsed(),
    )?;
    handle
        .join()
        .map_err(|_| std::io::Error::other("server thread"))??;
    assert_eq!(result, Duration::new(1_725_000_001, 250_000_000));
    Ok(())
}

#[test]
fn an_expired_budget_prevents_a_query() {
    let result =
        device_sockets::sntp::synchronize(&[("127.0.0.1", 123)], Duration::ZERO, || Duration::ZERO);
    assert_eq!(
        result.err().map(|e| e.kind()),
        Some(std::io::ErrorKind::TimedOut)
    );
}

use p4knob_bsp::sip::{Queue, Station, Traffic};

#[test]
fn the_host_supplies_the_missing_access_point_before_station_authentication() {
    let mut station = Station::default();
    let mut frame = [0u8; 24];
    let mac = [1, 2, 3, 4, 5, 6];
    frame[0] = 0xb0;
    frame[16..22].copy_from_slice(&mac);
    assert_eq!(station.before_auth(&frame, true), None);
    frame[4..10].copy_from_slice(&mac);
    assert_eq!(station.before_auth(&frame, false), None);
    assert_eq!(station.before_auth(&frame[..23], true), None);
    frame[0] = 0x80;
    assert_eq!(station.before_auth(&frame, true), None);
    frame[0] = 0xb0;
    let info = [1, 2, 3, 4, 5, 6, 1, 0, 0, 0, 0, 0, 0];
    assert_eq!(station.before_auth(&frame, true), Some(info));
    station.command(11, &info);
    assert_eq!(station.before_auth(&frame, true), None);
    station.command(11, &[0; 5]);
    assert_eq!(station.before_auth(&frame, true), None);
    station.command(11, &[0; 6]);
    assert_eq!(station.before_auth(&frame, true), Some(info));
}

#[test]
fn disconnect_retires_only_pending_data_configurations_and_scan_requests() {
    let mut station = Station::default();
    for (code, payload, want) in [
        (10, &[0, 0, 0][..], Queue::Tail),
        (23, &[0, 0], Queue::Tail),
        (23, &[0, 0, 1], Queue::Tail),
        (23, &[1, 2, 0], Queue::Disconnect),
        (29, &[], Queue::Head),
    ] {
        assert_eq!(station.command(code, payload), want);
    }
    for (kind, scan, retire) in [
        (1, 0, true),
        (2, 2, true),
        (3, 2, true),
        (2, 1, false),
        (2, 3, false),
        (4, 2, false),
    ] {
        assert_eq!(
            Traffic::Data {
                kind,
                callbacks: scan
            }
            .expires(),
            retire
        );
    }
    assert!(Traffic::Command(10).expires());
    assert!(!Traffic::Command(11).expires());
}

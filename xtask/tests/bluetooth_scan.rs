#[path = "../../firmware/src/bin/bringup/wireless/scan.rs"]
mod scan;

use scan::Scan;

#[test]
fn each_scan_counts_reports_for_its_own_window() {
    let scan = Scan::<u8, 2>::new();
    scan.record(0, -30);
    scan.start();
    scan.record(1, -57);
    scan.record(2, -73);
    scan.record(3, -52);
    let first = scan.finish();
    assert_eq!(first.peers, [Some((1, -57)), Some((2, -73))]);
    assert_eq!(first.reports, 3);
    assert_eq!(first.dropped, 1);

    scan.record(4, -61);
    let closed = scan.finish();
    assert_eq!(closed.peers, [None, None]);
    assert_eq!(closed.reports, 0);
    assert_eq!(closed.dropped, 0);

    scan.start();
    scan.record(3, -52);
    let second = scan.finish();
    assert_eq!(second.peers, [Some((3, -52)), None]);
    assert_eq!(second.reports, 1);
    assert_eq!(second.dropped, 0);
}

#[test]
fn repeated_reports_keep_the_strongest_signal_per_address_and_type() {
    let scan = Scan::<(u8, bool), 2>::new();
    scan.start();
    scan.record((1, false), -64);
    scan.record((1, false), -73);
    scan.record((1, true), -71);
    scan.record((2, false), -42);
    scan.record((1, true), -50);
    scan.record((2, false), -39);
    let results = scan.finish();
    assert_eq!(
        results.peers,
        [Some(((1, false), -64)), Some(((1, true), -50))]
    );
    assert_eq!(results.reports, 6);
    assert_eq!(results.dropped, 2);
}

#[test]
fn a_burst_from_one_peer_leaves_room_for_another_peer() {
    let scan = Scan::<u8, 2>::new();
    scan.start();
    for _ in 0..65_536 {
        scan.record(1, -81);
    }
    scan.record(2, -65);
    let results = scan.finish();
    assert_eq!(results.peers, [Some((1, -81)), Some((2, -65))]);
    assert_eq!(results.reports, 65_537);
    assert_eq!(results.dropped, 0);
}

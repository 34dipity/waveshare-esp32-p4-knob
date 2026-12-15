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

use p4knob_bsp::usb::{Event::*, Usb};

#[test]
fn configuration_counts_a_down_before_exposing_the_link() {
    let mut bus = Usb::default();
    assert!(!bus.ready());
    for epoch in 1..=3 {
        bus.event(Configured);
        assert!(bus.ready());
        assert_eq!(bus.counts().downs, epoch);
        bus.event(Reset);
        assert!(!bus.ready());
        bus.event(Resume);
        assert!(!bus.ready());
    }
}

#[test]
fn suspend_invalidates_the_link_and_reset_prevents_a_false_resume() {
    let mut bus = Usb::default();
    bus.event(Configured);
    bus.event(Suspend);
    assert!(!bus.ready());
    assert_eq!(bus.counts().downs, 2);
    bus.event(Resume);
    assert!(bus.ready());
    assert_eq!(bus.counts().downs, 2);
    bus.event(Suspend);
    bus.event(Reset);
    bus.event(Resume);
    assert!(!bus.ready());
    bus.event(Configured);
    bus.event(Detached);
    assert!(!bus.ready());
    assert_eq!(bus.counts().downs, 5);
}

fn connected() -> Usb {
    let mut bus = Usb::default();
    bus.event(Configured);
    bus
}

#[test]
fn a_current_report_leaves_once_and_waits_for_a_host_completion() {
    let mut bus = connected();
    assert!(bus.queue_report(2, &[1, 0], 1));
    let Some(report) = bus.offer() else {
        unreachable!()
    };
    assert_eq!(report.packet(), &[2, 1, 0]);
    bus.armed(report.token);
    assert_eq!(bus.offer(), None);
    assert_eq!(bus.counts().taken, 0);
    bus.complete(report.token, true);
    bus.complete(report.token, true);
    assert_eq!(bus.counts().taken, 1);
    assert_eq!(bus.counts().failed, 0);
}

#[test]
fn a_failed_transfer_counts_once_and_never_as_delivered() {
    let mut bus = connected();
    assert!(bus.queue_report(1, &[0; 8], 1));
    let Some(report) = bus.offer() else {
        unreachable!()
    };
    bus.armed(report.token);
    bus.complete(report.token, false);
    bus.complete(report.token, false);
    assert_eq!(bus.counts().failed, 1);
    assert_eq!(bus.counts().taken, 0);
}

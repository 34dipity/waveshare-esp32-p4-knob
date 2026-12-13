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

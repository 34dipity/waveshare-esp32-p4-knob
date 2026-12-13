use device_core::{
    hid::{RELEASES, Report, ReportId},
    link::{Generation, Transport, carrier, handover},
};

#[test]
fn the_usb_link_carries_the_reports_while_a_host_holds_it() {
    assert_eq!(carrier(true, false), Some(Transport::Usb));
    assert_eq!(
        carrier(true, true),
        Some(Transport::Usb),
        "the USB link comes first"
    );
}

#[test]
fn the_radio_link_carries_the_reports_without_a_usb_host() {
    assert_eq!(carrier(false, true), Some(Transport::Radio));
}

#[test]
fn no_link_carries_the_reports_without_a_host_on_either() {
    assert_eq!(carrier(false, false), None);
}

#[test]
fn a_link_that_stops_carrying_takes_the_releases_while_its_host_stays() {
    assert_eq!(
        handover(Some(Transport::Radio), true, true),
        Some(Transport::Radio),
        "the USB link took over from a radio host that stays"
    );
    assert_eq!(
        handover(Some(Transport::Usb), true, false),
        Some(Transport::Usb)
    );
}

#[test]
fn a_link_without_its_host_or_no_link_takes_no_releases() {
    assert_eq!(handover(Some(Transport::Radio), true, false), None);
    assert_eq!(handover(Some(Transport::Usb), false, true), None);
    assert_eq!(handover(None, true, true), None);
}

#[test]
fn the_releases_end_every_report_in_the_order_of_the_identifiers() {
    assert_eq!(RELEASES, ReportId::ALL.map(Report::released));
    assert!(RELEASES.iter().all(|report| report.is_released()));
}

#[test]
fn queued_input_belongs_to_the_generation_that_accepted_it() {
    for start in [0, 1, u32::MAX - 1, u32::MAX] {
        let mut current = Generation(start);
        let queued = current;
        assert_eq!(current.route(queued, None), None);
        for link in [Transport::Usb, Transport::Radio] {
            assert_eq!(current.route(current, Some(link)), Some(link));
            current.change();
            assert_eq!(current.route(queued, Some(link)), None);
            current.change();
            assert_eq!(current.route(queued, Some(link)), None);
        }
    }
}

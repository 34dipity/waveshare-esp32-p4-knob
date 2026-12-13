use host_link::message::Offset;
use knobctl::clock::sent_line;

#[test]
fn the_line_names_the_local_time_of_day_and_the_offset() {
    let tokyo = Offset::new(9 * 60);
    assert_eq!(
        tokyo.map(|offset| sent_line(1_796_083_200, offset)),
        Some("the device keeps 09:00:00 at UTC+09:00".to_owned())
    );
}

#[test]
fn a_negative_offset_wraps_the_time_of_day_back_into_the_day_before() {
    let newfoundland = Offset::new(-(3 * 60 + 30));
    assert_eq!(
        newfoundland.map(|offset| sent_line(1_796_083_200, offset)),
        Some("the device keeps 20:30:00 at UTC-03:30".to_owned())
    );
}

#[test]
fn universal_time_keeps_its_time_of_day() {
    assert_eq!(
        sent_line(1_796_083_200 + 3_661, Offset::UTC),
        "the device keeps 01:01:01 at UTC+00:00"
    );
}

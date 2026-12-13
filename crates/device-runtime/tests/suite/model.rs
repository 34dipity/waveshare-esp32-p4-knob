use cst9217::{Report, ReportFault, report};
use device_preview::board::Rig;

const TRACED_CONTACT: [u8; 10] = [0x06, 0x06, 0x12, 0x4C, 0x00, 0x01, 0xAB, 0x00, 0x00, 0x00];
const TRACED_RELEASE: [u8; 10] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xAB, 0x00, 0x00, 0x00];

#[test]
fn the_controller_model_writes_the_reports_of_the_publisher_trace() {
    let rig = Rig::new();
    rig.controller.place(Some((100, 300)));
    assert_eq!(rig.controller.report(), TRACED_CONTACT);
    rig.controller.place(None);
    assert_eq!(rig.controller.report(), TRACED_RELEASE);
}

#[test]
fn the_codec_reads_every_position_that_the_controller_model_writes() {
    let rig = Rig::new();
    for position in [
        (0, 0),
        (465, 0),
        (0, 465),
        (233, 233),
        (466, 1),
        (4095, 4095),
    ] {
        rig.controller.place(Some(position));
        assert_eq!(
            report(&rig.controller.report()),
            Ok(Report::Contact {
                x: position.0,
                y: position.1
            })
        );
    }
    rig.controller.garble(2);
    for _ in 0..2 {
        assert_eq!(
            report(&rig.controller.report()),
            Err(ReportFault::Acknowledge(0x00))
        );
    }
    assert!(report(&rig.controller.report()).is_ok());
}
